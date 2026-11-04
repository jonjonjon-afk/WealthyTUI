//! Thin shell: parse flags, pick a provider, store a snapshot, print a dump or run the TUI.
//! No business logic here.

use std::io::{IsTerminal, Write};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;

use stash_tui::aggregate::{self, Range, RangeSummary};
use stash_tui::app::{Action, AppState, History, StateMeta};
use stash_tui::cli::Cli;
use stash_tui::dump::{self, DumpContext};
use stash_tui::hit::HitRegistry;
use stash_tui::model::{Game, Snapshot, Source};
use stash_tui::providers::{LoadRequest, MockProvider, for_source};
use stash_tui::store::Store;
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

    // Build the provider before touching the database: an unavailable source must not create a
    // database file (especially not the live one).
    let providers = for_source(source, cli.seed, cli.mock_divine_rate, cli.mock_items)?;

    let wall_now = SystemClock.now();
    // Demo timestamps are aligned so the current snapshot replaces the last backfilled one.
    let now = if cli.demo_history.is_some() {
        demo::align(wall_now)
    } else {
        wall_now
    };
    let clock: Box<dyn Clock> = if cli.demo_history.is_some() {
        Box::new(FakeClock::new(now))
    } else {
        Box::new(SystemClock)
    };

    let stash = providers.stash.load_stash(&request, clock.as_ref())?;
    let prices = providers.prices.load_prices(&request)?;

    // One database per source unless --db overrides it. Mock data can never land in live.sqlite3.
    let database = paths::database_path(source, cli.db.as_deref())?;
    let mut store = Store::open(&database)?;

    if let Some(days) = cli.demo_history {
        let mock = MockProvider::with_rate(cli.seed, cli.mock_divine_rate);
        let written = demo::backfill(&mut store, &mock, &request, now, days)?;
        tracing::info!(written, days, "backfilled demo history");
    }

    let snapshot = Snapshot {
        id: None,
        taken_at: stash.read_at,
        game,
        league: request.league().to_owned(),
        divine_rate_chaos: prices.chaos_per_divine,
        items: stash.items.clone(),
        tabs: stash.tabs.clone(),
    };
    let snapshot_id = store.save_snapshot(&snapshot)?;
    let points = store.points(game, request.league())?;
    let tab_points = store.tab_points(game, request.league())?;
    let observed_at = stash.read_at;
    let synced_at = stash.synced_at;
    let summaries: Vec<RangeSummary> = Range::ALL
        .iter()
        .map(|range| aggregate::summarize(&points, *range, observed_at))
        .collect();

    tracing::info!(
        items = stash.items.len(),
        tabs = stash.tabs.len(),
        chaos_per_divine = prices.chaos_per_divine,
        database = %database.display(),
        snapshot_id,
        stored_snapshots = points.len(),
        "stored snapshot"
    );

    if cli.dump {
        let rendered = dump::render(&DumpContext {
            data: &stash,
            chaos_per_divine: prices.chaos_per_divine,
            source: providers.stash.name(),
            game,
            league: request.league(),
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

    let mut state = AppState::new(
        stash,
        prices,
        History {
            all: points,
            by_tab: tab_points,
        },
        StateMeta {
            source: providers.stash.name().to_owned(),
            game,
            league: request.league().to_owned(),
            database,
            snapshot_id,
            synced_at,
            now: observed_at,
        },
    );
    let mut hits: HitRegistry<Action> = HitRegistry::new();
    let mut session = terminal::Session::init().context("could not initialise the terminal")?;
    let result = tui::run(&mut session.terminal, &mut state, &mut hits, &store);
    // Restore the terminal before reporting any error to stderr.
    drop(session);
    result.context("TUI session failed")
}
