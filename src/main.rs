//! Thin shell: parse flags, pick a provider, store a snapshot, print a dump or run the TUI.
//! No business logic here.

use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;

use stash_tui::aggregate::{self, Range, RangeSummary};
use stash_tui::app::{Action, AppState, History, StateMeta};
use stash_tui::cli::{AuthCommand, Cli, Command, DbCommand};
use stash_tui::compact;
use stash_tui::dump::{self, DumpContext};
use stash_tui::errors::SyncError;
use stash_tui::hit::HitRegistry;
use stash_tui::icons::IconRuntime;
use stash_tui::model::{Game, PriceData, Snapshot, Source, StashData};
use stash_tui::providers::wealthy::{WealthyConfig, WealthyExileProvider};
use stash_tui::providers::{LoadRequest, MockProvider, for_source};
use stash_tui::store::Store;
use stash_tui::sync::{self, SyncConfig, SyncOutcome};
use stash_tui::{Clock, FakeClock, SystemClock, demo, logging, paths, terminal, tui};

fn main() -> ExitCode {
    // Keep the worker guard alive for the whole process.
    let _log_guard = logging::init();
    let cli = Cli::parse();

    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            // Before any TUI is entered (or after it has been restored), stderr is safe.
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// One read-only GET; no database path is even computed.
fn run_auth_login() -> Result<ExitCode> {
    println!("Log in at {}", stash_tui::login::LOGIN_URL);
    if stash_tui::login::open_login_page() {
        println!("Opened it in your browser.");
    } else {
        println!("Could not open a browser; open the URL manually.");
    }
    println!("Then save the cookie; the app re-reads it on the next sync:");
    println!("  python3 scripts/we_cookie.py --write   # Firefox");
    println!("  python3 scripts/we_cookie.py --paste   # any browser");
    println!("Check it with: stash-tui auth check");
    Ok(ExitCode::SUCCESS)
}

fn run_auth_check() -> Result<ExitCode> {
    let provider = WealthyExileProvider::new(WealthyConfig::new(Game::Poe1, false))?;
    let result = stash_tui::auth::check(&provider, &SystemClock);
    println!("{}", result.line());
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn run_db_compact(database: Option<&std::path::Path>, apply: bool) -> Result<ExitCode> {
    let path = match database {
        Some(path) => path.to_path_buf(),
        // Maintenance targets the real database by default; pass --db for anything else.
        None => paths::database_path(Source::Live, None)?,
    };
    if !path.exists() {
        bail!("database {} does not exist", path.display());
    }
    let before_size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    let now = SystemClock.now();
    let store = Store::open(&path)?;
    let plan = compact::plan(&store, now)?;

    println!("database: {}", path.display());
    println!("size_before_bytes: {before_size}");
    println!("snapshots: {}", plan.snapshots);
    println!(
        "detail: keep {} snapshots, drop {} snapshots ({} item rows)",
        plan.detail_keep, plan.detail_drop, plan.item_rows
    );
    if !apply {
        println!("dry run: pass --apply to compact");
        return Ok(ExitCode::SUCCESS);
    }
    if plan.item_rows == 0 {
        println!("nothing to compact");
        return Ok(ExitCode::SUCCESS);
    }

    drop(store);
    let backup = compact::backup_path(&path, now);
    std::fs::copy(&path, &backup).with_context(|| {
        format!(
            "could not back up {} to {}",
            path.display(),
            backup.display()
        )
    })?;
    println!("backup: {}", backup.display());

    let mut store = Store::open(&path)?;
    let deleted = compact::apply(&mut store, &plan)?;
    store.vacuum()?;
    let after_size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    println!("deleted_item_rows: {deleted}");
    println!("size_after_bytes: {after_size}");
    println!("compacted");
    Ok(ExitCode::SUCCESS)
}

fn run(cli: Cli) -> Result<ExitCode> {
    if matches!(
        cli.command,
        Some(Command::Auth {
            action: AuthCommand::Check
        })
    ) {
        return run_auth_check();
    }
    if matches!(
        cli.command,
        Some(Command::Auth {
            action: AuthCommand::Login
        })
    ) {
        return run_auth_login();
    }
    if let Some(Command::Db {
        action: DbCommand::Compact { apply },
    }) = cli.command.clone()
    {
        return run_db_compact(cli.db.as_deref(), apply);
    }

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
        let league = sync::effective_league(
            request.league.as_deref(),
            stash.league.as_deref(),
            request.league(),
        );
        let price_request = LoadRequest {
            league: Some(league.clone()),
            ..request.clone()
        };
        let prices = providers.prices.load_prices(&price_request)?;
        let mut store = Store::open(&database)?;
        if let Some(days) = cli.demo_history {
            let mock = MockProvider::with_options(cli.seed, cli.mock_divine_rate, cli.mock_items);
            demo::backfill(&mut store, &mock, &request, now, days)?;
        }
        let live = providers.stash.name() == "wealthy-exile";
        // Wealthy Exile observations are stamped with its own lastSynced.
        let snapshot_at = if live { stash.synced_at } else { stash.read_at };
        let snapshot = Snapshot {
            id: None,
            taken_at: snapshot_at,
            game,
            league: league.clone(),
            divine_rate_chaos: prices.chaos_per_divine,
            items: stash.items.clone(),
            tabs: stash.tabs.clone(),
            partial: false,
        };
        let (snapshot_id, note) = if live {
            match sync::write_snapshot_if_new(
                &mut store,
                &stash,
                &prices,
                snapshot_at,
                game,
                &league,
                false,
            )? {
                sync::SnapshotWrite::Written(id) => (id, None),
                sync::SnapshotWrite::AlreadyCurrent(id) => (
                    id,
                    Some(format!(
                        "no new data from Wealthy Exile since {}",
                        stash_tui::timefmt::format_utc(snapshot_at)
                    )),
                ),
            }
        } else {
            (store.save_snapshot(&snapshot)?, None)
        };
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
            snapshot_taken_at: snapshot_at,
            now: observed_at,
            summaries: &summaries,
            note: note.as_deref(),
        });
        let mut stdout = std::io::stdout();
        stdout.write_all(rendered.as_bytes())?;
        stdout.flush()?;
        return Ok(ExitCode::SUCCESS);
    }

    if !std::io::stdout().is_terminal() {
        bail!("stdout is not a terminal; use --dump for non-interactive output");
    }

    let mut store = Store::open(&database)?;
    if let Some(days) = cli.demo_history {
        let mock = MockProvider::with_options(cli.seed, cli.mock_divine_rate, cli.mock_items);
        demo::backfill(&mut store, &mock, &request, now, days)?;
    }

    let mut league = league;
    if request.league.is_none()
        && let Some(stored) = store.latest_league(game)?
    {
        league = stored;
    }
    let latest = store.latest_snapshot(game, &league)?;
    let (data, prices, synced_at, read_at, snapshot_id, league, initial_error) = match latest {
        Some(snapshot) => {
            let data = StashData {
                items: snapshot.items,
                tabs: snapshot.tabs,
                synced_at: snapshot.taken_at,
                read_at: snapshot.taken_at,
                league: Some(snapshot.league.clone()),
            };
            let prices = PriceData {
                chaos_per_divine: snapshot.divine_rate_chaos,
                prices: Default::default(),
            };
            let id = snapshot.id.unwrap_or(0);
            (
                data,
                prices,
                snapshot.taken_at,
                snapshot.taken_at,
                id,
                snapshot.league,
                None,
            )
        }
        None => match sync::run_sync(&sync_config, now, &SystemClock, None) {
            SyncOutcome::Success {
                snapshot_id,
                league,
                data,
                prices,
                ..
            } => {
                let (synced_at, read_at) = (data.synced_at, data.read_at);
                (data, prices, synced_at, read_at, snapshot_id, league, None)
            }
            SyncOutcome::NoNewData {
                snapshot_id,
                league,
                data,
                prices,
                taken_at,
                ..
            } => {
                let read_at = data.read_at;
                (data, prices, taken_at, read_at, snapshot_id, league, None)
            }
            SyncOutcome::Failed(error) => (
                StashData {
                    items: Vec::new(),
                    tabs: Vec::new(),
                    synced_at: now,
                    read_at: now,
                    league: Some(league.clone()),
                },
                PriceData {
                    chaos_per_divine: 1.0,
                    prices: Default::default(),
                },
                now,
                now,
                0,
                league.clone(),
                Some(error),
            ),
            SyncOutcome::Suspicious { .. } => (
                StashData {
                    items: Vec::new(),
                    tabs: Vec::new(),
                    synced_at: now,
                    read_at: now,
                    league: Some(league.clone()),
                },
                PriceData {
                    chaos_per_divine: 1.0,
                    prices: Default::default(),
                },
                now,
                now,
                0,
                league.clone(),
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
            read_at,
            now,
        },
    );
    if let Some(error) = initial_error {
        state.status_error = Some(error.status_text());
        if error == SyncError::AuthExpired {
            state.open_session_prompt("Wealthy Exile did not accept the saved cookie.");
        }
    }
    if sync_config.fault.is_some() {
        // Fault demos load the last good snapshot first, then trigger the failing sync.
        stash_tui::app::update(&mut state, Action::Sync);
    }

    let mut hits: HitRegistry<Action> = HitRegistry::new();
    // Query the graphics protocol before the alternate screen is entered.
    let mut icons = if cli.no_icons {
        IconRuntime::disabled()
    } else {
        IconRuntime::detect(paths::data_dir().map(|dir| dir.join("cache").join("icons")))
    };
    let mut session = terminal::Session::init().context("could not initialise the terminal")?;
    let result = tui::run(
        &mut session.terminal,
        &mut state,
        &mut hits,
        &mut icons,
        &store,
        sync_config,
    );
    // Restore the terminal before reporting any error to stderr.
    drop(session);
    result.context("TUI session failed")?;
    Ok(ExitCode::SUCCESS)
}
