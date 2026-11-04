//! Thin shell: parse flags, pick a provider, store a snapshot, print a dump or run the TUI.
//! No business logic here.

use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;

use stash_tui::aggregate::{self, Range, RangeSummary};
use stash_tui::app::{Action, AppState, History, StateMeta};
use stash_tui::cli::Cli;
use stash_tui::dump::{self, DumpContext};
use stash_tui::errors::SyncError;
use stash_tui::hit::HitRegistry;
use stash_tui::model::{Game, PriceData, Snapshot, Source, StashData};
use stash_tui::providers::{LoadRequest, MockProvider, for_source};
use stash_tui::store::Store;
use stash_tui::sync::{self, SyncConfig, SyncOutcome};
use stash_tui::{Clock, FakeClock, SystemClock, demo, logging, paths, terminal, tui};

fn main() -> ExitCode {
    // Keep the worker guard alive for the whole process.
    let _log_guard = logging::init();
    let cli = Cli::parse();

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Before any TUI is entered (or after it has been restored), stderr is safe.
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let game = Game::from(cli.game);
    let source = Source::from(cli.source);
    let request = LoadRequest {
        game,
        league: cli.league.clone(),
        seed: cli.seed,
    };

    if cli.demo_history.is_some() && source != Source::Mock {
        bail!("--demo-history only works with --source mock");
    }
    if cli.mock_divine_rate.is_some() && source != Source::Mock {
        bail!("--mock-divine-rate only works with --source mock");
    }
    if cli.mock_items != stash_tui::providers::mock::DEFAULT_MOCK_ITEMS && source != Source::Mock {
        bail!("--mock-items only works with --source mock");
    }
    if cli
        .db
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        bail!("--db must not be empty");
    }

    tracing::info!(
        game = %game,
        source = %source,
        league = request.league(),
        seed = cli.seed,
        dump = cli.dump,
        demo_history = ?cli.demo_history,
        mock_divine_rate = ?cli.mock_divine_rate,
        db = ?cli.db,
        inject_fault = ?cli.inject_fault,
        no_icons = cli.no_icons,
        "starting stash-tui"
    );

    let wall_now = SystemClock.now();
    let now = if cli.demo_history.is_some() {
        demo::align(wall_now)
    } else {
        wall_now
    };
    let database = paths::database_path(source, cli.db.as_deref())?;
    let league = request.league().to_owned();
    let sync_config = SyncConfig {
        source,
        request: request.clone(),
        database: database.clone(),
        league: league.clone(),
        fault: cli.inject_fault.map(|fault| fault.fault()),
        delay: Duration::from_secs_f64(cli.mock_sync_delay),
        mock_rate: cli.mock_divine_rate,
        mock_items: cli.mock_items,
        confirm_total: None,
        allow_sync_post: cli.allow_sync_post,
    };

    if cli.dump {
        // Keep the non-interactive dump path synchronous and provider-first, so a failed live
        // source cannot create a database.
        let providers = for_source(
            source,
            cli.seed,
            cli.mock_divine_rate,
            cli.mock_items,
            game,
            cli.allow_sync_post,
        )?;
        let clock: Box<dyn Clock> = if cli.demo_history.is_some() {
            Box::new(FakeClock::new(now))
        } else {
            Box::new(SystemClock)
        };
        let stash = providers.stash.load_stash(&request, clock.as_ref())?;
        let prices = providers.prices.load_prices(&request)?;
        let mut store = Store::open(&database)?;
        if let Some(days) = cli.demo_history {
            let mock = MockProvider::with_options(cli.seed, cli.mock_divine_rate, cli.mock_items);
            demo::backfill(&mut store, &mock, &request, now, days)?;
        }
        let snapshot = Snapshot {
            id: None,
            taken_at: stash.read_at,
            game,
            league: league.clone(),
            divine_rate_chaos: prices.chaos_per_divine,
            items: stash.items.clone(),
            tabs: stash.tabs.clone(),
            partial: false,
        };
        let snapshot_id = store.save_snapshot(&snapshot)?;
        let points = store.points(game, &league)?;
        let observed_at = stash.read_at;
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| aggregate::summarize(&points, *range, observed_at))
            .collect();
        let rendered = dump::render(&DumpContext {
            data: &stash,
            chaos_per_divine: prices.chaos_per_divine,
            source: providers.stash.name(),
            game,
            league: &league,
            database: &database,
            snapshot_id,
            now: observed_at,
            summaries: &summaries,
        });
        let mut stdout = std::io::stdout();
        stdout.write_all(rendered.as_bytes())?;
        stdout.flush()?;
        return Ok(());
    }

    if !std::io::stdout().is_terminal() {
        bail!("stdout is not a terminal; use --dump for non-interactive output");
    }

    let mut store = Store::open(&database)?;
    if let Some(days) = cli.demo_history {
        let mock = MockProvider::with_options(cli.seed, cli.mock_divine_rate, cli.mock_items);
        demo::backfill(&mut store, &mock, &request, now, days)?;
    }

    let latest = store.latest_snapshot(game, &league)?;
    let (data, prices, synced_at, snapshot_id, initial_error) = match latest {
        Some(snapshot) => {
            let data = StashData {
                items: snapshot.items,
                tabs: snapshot.tabs,
                synced_at: snapshot.taken_at,
                read_at: snapshot.taken_at,
            };
            let prices = PriceData {
                chaos_per_divine: snapshot.divine_rate_chaos,
                prices: Default::default(),
            };
            let id = snapshot.id.unwrap_or(0);
            (data, prices, snapshot.taken_at, id, None)
        }
        None => match sync::run_sync(&sync_config, now, &SystemClock, None) {
            SyncOutcome::Success {
                snapshot_id,
                data,
                prices,
                ..
            } => (data, prices, now, snapshot_id, None),
            SyncOutcome::Failed(error) => (
                StashData {
                    items: Vec::new(),
                    tabs: Vec::new(),
                    synced_at: now,
                    read_at: now,
                },
                PriceData {
                    chaos_per_divine: 1.0,
                    prices: Default::default(),
                },
                now,
                0,
                Some(error),
            ),
            SyncOutcome::Suspicious { .. } => (
                StashData {
                    items: Vec::new(),
                    tabs: Vec::new(),
                    synced_at: now,
                    read_at: now,
                },
                PriceData {
                    chaos_per_divine: 1.0,
                    prices: Default::default(),
                },
                now,
                0,
                Some(SyncError::Suspicious),
            ),
            SyncOutcome::Cancelled => bail!("initial sync was cancelled"),
        },
    };

    let points: Vec<_> = store.points(game, &league)?;
    let tab_points = store.tab_points(game, &league)?;
    let mut state = AppState::new(
        data,
        prices,
        History {
            all: points,
            by_tab: tab_points,
        },
        StateMeta {
            source: source.as_str().to_owned(),
            game,
            league,
            database,
            snapshot_id,
            synced_at,
            now,
        },
    );
    if let Some(error) = initial_error {
        state.status_error = Some(error.status_text());
    }
    if sync_config.fault.is_some() {
        // Fault demos load the last good snapshot first, then trigger the failing sync.
        stash_tui::app::update(&mut state, Action::Sync);
    }

    let mut hits: HitRegistry<Action> = HitRegistry::new();
    let mut session = terminal::Session::init().context("could not initialise the terminal")?;
    let result = tui::run(
        &mut session.terminal,
        &mut state,
        &mut hits,
        &store,
        sync_config,
    );
    // Restore the terminal before reporting any error to stderr.
    drop(session);
    result.context("TUI session failed")
}
