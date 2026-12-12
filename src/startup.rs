//! Launch pipeline for the TUI and `--dump` paths.
//!
//! `Launch::prepare` validates the flags and builds the provider/sync configuration once.
//! `Launch::run` then either renders one dump or loads the first view and hands the state to
//! `tui::run`. Rendering and input handling live elsewhere.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use wealthytui::aggregate::{self, Range, RangeSummary};
use wealthytui::app::{Action, AppState, History, StateMeta};
use wealthytui::cli::Cli;
use wealthytui::dump::{self, DumpContext};
use wealthytui::hit::HitRegistry;
use wealthytui::icons::IconRuntime;
use wealthytui::model::{Game, PriceData, Snapshot, Source, StashData, Timestamp};
use wealthytui::providers::ggg::{GggConfig, GggProvider};
use wealthytui::providers::{LoadRequest, MockProvider, ProviderError, ScreenConfig, for_source};
use wealthytui::store::Store;
use wealthytui::sync::{self, SyncConfig, SyncOutcome};
use wealthytui::{Clock, FakeClock, SystemClock, demo, paths, terminal, tui};

use crate::{ensure_tui_login, oauth_contact, oauth_contact_path, oauth_token_path};

/// Everything both launch paths need, resolved once from the CLI and the on-disk state.
pub(crate) struct Launch {
    cli: Cli,
    game: Game,
    source: Source,
    ggg: GggConfig,
    request: LoadRequest,
    database: PathBuf,
    league: String,
    site_sync: bool,
    now: Timestamp,
    sync_config: SyncConfig,
    screen: ScreenConfig,
}

/// Until GGG exposes the official PoE2 stash realm, asking for the official source on PoE2 uses
/// the local screen source. PoE1 keeps the official API. This is the one routing hook to remove
/// when the API lands.
fn resolve_source(source: Source, game: Game) -> Source {
    if source == Source::Ggg && game == Game::Poe2 {
        Source::Screen
    } else {
        source
    }
}

/// The screen source reads PoE2 layouts, so it always uses the PoE2 realm regardless of the
/// global `--game` default. Other sources keep the requested game.
fn resolve_game(source: Source, requested: Game) -> Game {
    if source == Source::Screen {
        Game::Poe2
    } else {
        requested
    }
}

/// The first view shown by the TUI: a stored snapshot or the result of the initial sync.
struct InitialView {
    data: StashData,
    prices: PriceData,
    synced_at: Timestamp,
    read_at: Timestamp,
    snapshot_id: Option<i64>,
    league: String,
    error: Option<wealthytui::errors::SyncError>,
}

impl Launch {
    /// Validate the flags and build the provider, database and sync configuration.
    pub(crate) fn prepare(cli: Cli) -> Result<Self> {
        let requested_game = Game::from(cli.game);
        let source = resolve_source(Source::from(cli.source), requested_game);
        let game = resolve_game(source, requested_game);
        let mut oauth_config = wealthytui::oauth::OAuthConfig::new(
            oauth_contact(cli.oauth_contact.clone()).unwrap_or_default(),
        );
        oauth_config.client_id = cli.oauth_client_id.clone();
        let ggg = if source == Source::Ggg {
            GggConfig::new(oauth_config)?
        } else {
            // Non-GGG sources must keep working even when no config directory is resolvable.
            GggConfig {
                oauth: oauth_config,
                ..GggConfig::default()
            }
        };
        let request = LoadRequest {
            game,
            league: cli.league.clone(),
            seed: cli.seed,
            tabs: None,
        };

        if cli.demo_history.is_some() && source != Source::Mock {
            bail!("--demo-history only works with --source mock");
        }
        if cli.mock_divine_rate.is_some() && source != Source::Mock {
            bail!("--mock-divine-rate only works with --source mock");
        }
        if cli.mock_items != wealthytui::providers::mock::DEFAULT_MOCK_ITEMS
            && source != Source::Mock
        {
            bail!("--mock-items only works with --source mock");
        }
        // The site-sync flag only ever applied to Wealthy Exile.
        if cli.no_site_sync && source != Source::Live {
            bail!("--no-site-sync only applies to --source live");
        }
        if (cli.screen_fixture.is_some()
            || cli.screen_window.is_some()
            || cli.screen_debug.is_some())
            && source != Source::Screen
        {
            bail!(
                "--screen-fixture, --screen-window and --screen-debug only apply to --source screen"
            );
        }
        let screen = ScreenConfig {
            fixture: cli.screen_fixture.clone(),
            window: cli.screen_window.clone(),
            debug: cli.screen_debug.clone(),
        };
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
            "starting wealthytui"
        );

        let wall_now = SystemClock.now();
        let now = if cli.demo_history.is_some() {
            demo::align(wall_now)
        } else {
            wall_now
        };
        let database = paths::database_path(source, cli.db.as_deref())?;
        let league = request.league().to_owned();
        let site_sync = !cli.no_site_sync;

        // Tracked tabs are per game and league. The saved league is only known after the database
        // exists for the TUI path; the dump path resolves it from the provider below.
        let mut request = request;
        if let Some(tabs) = tracked_tab_filter(
            &database,
            source,
            game,
            request.league.as_deref(),
            cli.all_tabs,
        )? {
            request.tabs = Some(tabs);
        }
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
            allow_sync_post: site_sync,
            price_threshold: None,
            preloaded_stash: None,
            cancel: None,
            ggg: ggg.clone(),
            regex_data: cli.regex_data.clone(),
            screen: screen.clone(),
        };

        Ok(Self {
            cli,
            game,
            source,
            ggg,
            request,
            database,
            league,
            site_sync,
            now,
            sync_config,
            screen,
        })
    }

    pub(crate) fn run(self) -> Result<ExitCode> {
        if self.cli.dump {
            run_dump(&self)
        } else {
            run_tui(self)
        }
    }
}

/// The tab ids a sync should read, from the saved tracker.
///
/// `None` means "read every tab": `--all-tabs`, or a non-official source. On the official source
/// the tracker is authoritative, so an empty selection is `Some(vec![])` and reads **no** tabs —
/// the user has to choose tabs in the tracker first. A league that is not explicit uses the most
/// recent stored snapshot's league so the selection follows what the UI shows.
fn tracked_tab_filter(
    database: &std::path::Path,
    source: Source,
    game: Game,
    requested_league: Option<&str>,
    all_tabs: bool,
) -> Result<Option<Vec<String>>, anyhow::Error> {
    if all_tabs || source != Source::Ggg {
        return Ok(None);
    }
    if !database.exists() {
        // Fresh database: nothing has been tracked yet. `None` reads every tab, which on a large
        // account is hundreds of requests; the official provider answers an empty filter with the
        // tab list only (one request) and `NoTrackedTabs`, so the tracker can be filled.
        return Ok(Some(Vec::new()));
    }
    let store = Store::open(database)?;
    let league = match requested_league {
        Some(league) => league.to_owned(),
        None => match store.latest_league(game)? {
            Some(league) => league,
            // No snapshot yet: the league is unknown, so nothing can be tracked for it.
            None => return Ok(Some(Vec::new())),
        },
    };
    Ok(Some(
        store
            .tracked_tabs(game, &league)?
            .into_iter()
            .map(|tab| tab.id)
            .collect(),
    ))
}

/// The tracked ids for this exact league, for both the first sync and the tracker.
fn keep_tracker_selection(
    database: &std::path::Path,
    source: Source,
    game: Game,
    league: &str,
) -> Result<Option<Vec<String>>, anyhow::Error> {
    if source != Source::Ggg {
        return Ok(None);
    }
    if !database.exists() {
        return Ok(Some(Vec::new()));
    }
    let store = Store::open(database)?;
    Ok(Some(
        store
            .tracked_tabs(game, league)?
            .into_iter()
            .map(|tab| tab.id)
            .collect(),
    ))
}

fn run_dump(setup: &Launch) -> Result<ExitCode> {
    // The non-interactive dump path stays read-only; only a manual TUI Sync triggers the site's
    // full sync.
    let providers = for_source(
        setup.source,
        setup.cli.seed,
        setup.cli.mock_divine_rate,
        setup.cli.mock_items,
        setup.game,
        false,
        None,
        None,
        setup.ggg.clone(),
        setup.screen.clone(),
    )?;
    let clock: Box<dyn Clock> = if setup.cli.demo_history.is_some() {
        Box::new(FakeClock::new(setup.now))
    } else {
        Box::new(SystemClock)
    };
    let mut stash = match providers.stash.load_stash(&setup.request, clock.as_ref()) {
        Ok(stash) => stash,
        Err(ProviderError::NoTrackedTabs { .. }) => return print_no_tracked_tabs(setup),
        Err(ProviderError::SessionExpired { .. }) if setup.source == Source::Ggg => {
            return Err(anyhow::anyhow!(
                "official GGG login required; run `wealthytui auth oauth login`"
            ));
        }
        Err(other) => return Err(anyhow::Error::from(other)),
    };
    let league = sync::effective_league(
        setup.request.league.as_deref(),
        stash.league.as_deref(),
        setup.request.league(),
    );
    let price_request = LoadRequest {
        league: Some(league.clone()),
        tabs: None,
        ..setup.request.clone()
    };
    let prices = providers.prices.load_prices(&price_request)?;
    let mut store = Store::open(&setup.database)?;
    let mut baseline_tabs = Vec::new();
    let mut stale_tabs = Vec::new();
    if setup.source == Source::Screen {
        // Mirror the TUI sync: read one tab, merge it into the last snapshot, keep the others.
        let previous = store.latest_snapshot(setup.game, &league)?;
        let merged = sync::merge_screen(previous.as_ref(), stash);
        stash = merged.data;
        baseline_tabs = merged.baseline_tabs;
        stale_tabs = merged.stale_tabs;
    }
    if matches!(setup.source, Source::Screen | Source::Ggg) {
        // These providers report quantities and let the sync path attach poe.ninja prices.
        sync::apply_prices(&mut stash, &prices);
    }
    if let Some(days) = setup.cli.demo_history {
        let mock = MockProvider::with_options(
            setup.cli.seed,
            setup.cli.mock_divine_rate,
            setup.cli.mock_items,
        );
        demo::backfill(&mut store, &mock, &setup.request, setup.now, days)?;
    }
    // Wealthy Exile observations are stamped with its own lastSynced.
    let live = providers.stash.name() == "wealthy-exile";
    let snapshot_at = if live { stash.synced_at } else { stash.read_at };
    let (snapshot_id, note) = record_snapshot(
        &mut store,
        &stash,
        &prices,
        live,
        SnapshotTarget {
            game: setup.game,
            league: &league,
            taken_at: snapshot_at,
        },
        sync::SnapshotExtras {
            partial: !stale_tabs.is_empty(),
            baseline_tabs: &baseline_tabs,
        },
    )?;
    let points = store.points(setup.game, &league)?;
    let observed_at = stash.read_at;
    let summaries: Vec<RangeSummary> = Range::ALL
        .iter()
        .map(|range| aggregate::summarize(&points, *range, observed_at))
        .collect();
    let rendered = dump::render(&DumpContext {
        data: &stash,
        chaos_per_divine: prices.chaos_per_divine,
        source: providers.stash.name(),
        game: setup.game,
        league: &league,
        database: &setup.database,
        snapshot_id,
        snapshot_taken_at: snapshot_at,
        now: observed_at,
        summaries: &summaries,
        note: note.as_deref(),
    });
    let mut stdout = std::io::stdout();
    stdout.write_all(rendered.as_bytes())?;
    stdout.flush()?;
    Ok(ExitCode::SUCCESS)
}

/// Nothing is tracked yet, so the provider only read the tab list. Print it and stop: a dump of
/// "no tabs" would be misleading.
fn print_no_tracked_tabs(setup: &Launch) -> Result<ExitCode> {
    let provider = GggProvider::new(setup.ggg.clone())?;
    let list = provider.tab_list(
        setup.game,
        setup.request.league.as_deref(),
        SystemClock.now(),
    )?;
    let mut out = String::new();
    out.push_str(&format!(
        "league={} tabs={} — nothing tracked yet\n",
        list.league,
        list.tabs.len()
    ));
    for tab in &list.tabs {
        out.push_str(&format!("  {:<12} {:<40} {}\n", tab.id, tab.name, tab.kind));
    }
    out.push_str("track up to 10 tabs in the app or with `wealthytui tabs`\n");
    print!("{out}");
    Ok(ExitCode::SUCCESS)
}

/// Persist one dump observation and return its id plus an optional "nothing new" note.
struct SnapshotTarget<'a> {
    game: Game,
    league: &'a str,
    taken_at: Timestamp,
}

fn record_snapshot(
    store: &mut Store,
    stash: &StashData,
    prices: &PriceData,
    live: bool,
    target: SnapshotTarget<'_>,
    extras: sync::SnapshotExtras<'_>,
) -> Result<(i64, Option<String>)> {
    if live {
        return Ok(
            match sync::write_snapshot_if_new(
                store,
                stash,
                prices,
                target.taken_at,
                target.game,
                target.league,
                extras.partial,
            )? {
                sync::SnapshotWrite::Written(id) => (id, None),
                sync::SnapshotWrite::AlreadyCurrent(id) => (
                    id,
                    Some(format!(
                        "no new data from Wealthy Exile since {}",
                        wealthytui::timefmt::format_utc(target.taken_at)
                    )),
                ),
            },
        );
    }
    let id = sync::write_snapshot(
        store,
        stash,
        prices,
        target.taken_at,
        target.game,
        target.league,
        extras,
    )?;
    Ok((id, None))
}

fn run_tui(mut setup: Launch) -> Result<ExitCode> {
    if !std::io::stdout().is_terminal() {
        bail!("stdout is not a terminal; use --dump for non-interactive output");
    }

    // First launch (or an invalid saved session) should just open the GGG consent page instead of
    // asking the user to know the `auth oauth login` subcommand.
    let mut login_config = setup.ggg.oauth.clone();
    let token_path = oauth_token_path()?;
    let contact_path = oauth_contact_path()?;
    ensure_tui_login(
        setup.source,
        &mut login_config,
        oauth_contact(setup.cli.oauth_contact.clone()),
        &token_path,
        &contact_path,
        wealthytui::oauth::DEFAULT_CONTACT,
        setup.cli.login_timeout,
    )?;

    let mut store = Store::open(&setup.database)?;
    let price_threshold = store
        .setting(wealthytui::app::PRICE_THRESHOLD_SETTING)?
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0);
    setup.sync_config.price_threshold = price_threshold;
    if let Some(days) = setup.cli.demo_history {
        let mock = MockProvider::with_options(
            setup.cli.seed,
            setup.cli.mock_divine_rate,
            setup.cli.mock_items,
        );
        demo::backfill(&mut store, &mock, &setup.request, setup.now, days)?;
    }

    if setup.request.league.is_none()
        && let Some(stored) = store.latest_league(setup.game)?
    {
        setup.league = stored;
    }
    // Loading existing data at startup must not trigger a site sync; only the manual Sync action
    // does that.
    let initial_config = SyncConfig {
        allow_sync_post: false,
        ..setup.sync_config.clone()
    };
    // An explicit --league stays authoritative for both the tracker and the first sync.
    setup.sync_config.request.tabs =
        keep_tracker_selection(&setup.database, setup.source, setup.game, &setup.league)?;
    let latest = store.latest_snapshot(setup.game, &setup.league)?;
    let mut view = load_initial_view(&initial_config, latest, setup.now, setup.league.clone())?;
    restore_price_history(
        &mut store,
        &mut view.prices,
        setup.game,
        &view.league,
        setup.source,
        &view.data,
    )?;
    let (tracker, stored_tracks) = seed_tracker(&store, &view.data, setup.game, &view.league)?;
    let had_initial_error = view.error.is_some();
    let mut state = build_state(&store, &setup, view, tracker, price_threshold)?;

    if setup.sync_config.fault.is_some() {
        // Fault demos load the last good snapshot first, then trigger the failing sync.
        wealthytui::app::update(&mut state, Action::Sync);
    }
    if setup.source == Source::Ggg && stored_tracks.is_empty() {
        // Nothing tracked yet: open the tracker straight away so the first thing the user sees is
        // "pick your tabs" (the TUI loop fetches the league and tab list).
        state.tracker_open = true;
        state.tracker_refresh_requested = true;
        if had_initial_error {
            // The start-up sync could not read anything, but the tracker may still be able to
            // list the tabs (for example right after a fresh login). Keep the reason visible
            // inside the popup instead of as an error that hides it.
            state.status_message = Some("No tabs tracked yet — choose up to 10 below".to_owned());
        }
    }

    state.pending_update_check =
        !setup.cli.no_update_check && std::env::var_os("WEALTHYTUI_NO_UPDATE_CHECK").is_none();

    let mut hits: HitRegistry<Action> = HitRegistry::new();
    // Query the graphics protocol before the alternate screen is entered.
    let mut icons = if setup.cli.no_icons {
        IconRuntime::disabled()
    } else {
        IconRuntime::detect(paths::data_dir().map(|dir| dir.join("cache").join("icons")))
    };
    if state.game == Game::Poe1 {
        icons.prefetch(
            wealthytui::poe1_gem_icons::all_urls(),
            wealthytui::icons::IconSize::row(),
        );
    }
    // Vendor socket chains are local, precomposed art; warm them before the popup opens.
    wealthytui::poe1_socket_icons::preload(&mut icons);
    let mut session = terminal::Session::init().context("could not initialise the terminal")?;
    let result = tui::run(
        &mut session.terminal,
        &mut state,
        &mut hits,
        &mut icons,
        &mut store,
        setup.sync_config,
    );
    // Restore the terminal before reporting any error to stderr.
    drop(session);
    result.context("TUI session failed")?;
    Ok(ExitCode::SUCCESS)
}

/// Load the last stored snapshot, or run the first sync when the database has nothing yet.
fn load_initial_view(
    config: &SyncConfig,
    latest: Option<Snapshot>,
    now: Timestamp,
    league: String,
) -> Result<InitialView> {
    if latest.is_none() && config.source == Source::Screen {
        // Manual only: do not capture at launch. The first `s` reads the Currency tab.
        return Ok(empty_view(now, league));
    }
    let view = match latest {
        Some(snapshot) => {
            let view = wealthytui::app::snapshot_state(snapshot);
            InitialView {
                data: view.data,
                prices: view.prices,
                synced_at: view.synced_at,
                read_at: view.read_at,
                snapshot_id: view.snapshot_id,
                league: view.league,
                error: None,
            }
        }
        None => match sync::run_sync(config, now, &SystemClock, None) {
            SyncOutcome::Success {
                snapshot_id,
                league,
                data,
                prices,
                ..
            } => {
                let (synced_at, read_at) = (data.synced_at, data.read_at);
                InitialView {
                    data,
                    prices,
                    synced_at,
                    read_at,
                    snapshot_id: Some(snapshot_id),
                    league,
                    error: None,
                }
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
                InitialView {
                    data,
                    prices,
                    synced_at: taken_at,
                    read_at,
                    snapshot_id: Some(snapshot_id),
                    league,
                    error: None,
                }
            }
            SyncOutcome::Failed(error) => failed_view(now, league, error),
            SyncOutcome::Suspicious { .. } => {
                failed_view(now, league, wealthytui::errors::SyncError::Suspicious)
            }
            SyncOutcome::Cancelled => bail!("initial sync was cancelled"),
        },
    };
    Ok(view)
}

fn empty_view(now: Timestamp, league: String) -> InitialView {
    InitialView {
        data: StashData {
            items: Vec::new(),
            tabs: Vec::new(),
            synced_at: now,
            read_at: now,
            league: Some(league.clone()),
        },
        prices: PriceData {
            chaos_per_divine: 1.0,
            prices: Default::default(),
            history: Default::default(),
        },
        synced_at: now,
        read_at: now,
        snapshot_id: None,
        league,
        error: None,
    }
}

fn failed_view(
    now: Timestamp,
    league: String,
    error: wealthytui::errors::SyncError,
) -> InitialView {
    InitialView {
        data: StashData {
            items: Vec::new(),
            tabs: Vec::new(),
            synced_at: now,
            read_at: now,
            league: Some(league.clone()),
        },
        prices: PriceData {
            chaos_per_divine: 1.0,
            prices: Default::default(),
            history: Default::default(),
        },
        synced_at: now,
        read_at: now,
        snapshot_id: None,
        league,
        error: Some(error),
    }
}

/// Restore the poe.ninja history locations saved with the last sync; the popup must still work
/// after a restart without re-reading every overview.
fn restore_price_history(
    store: &mut Store,
    prices: &mut PriceData,
    game: Game,
    league: &str,
    source: Source,
    data: &StashData,
) -> Result<()> {
    prices.history = store.price_history_refs(game, league).unwrap_or_default();
    if prices.history.is_empty()
        && matches!(source, Source::Ggg | Source::Screen)
        && !data.items.is_empty()
    {
        // Upgrade bridge: a snapshot written before history metadata existed can still use the
        // overview responses already cached on disk. This is local-only and one-time; the next
        // sync writes fresh refs.
        let provider = wealthytui::providers::poeninja::PoeNinjaProvider::new(game, None);
        prices.history = provider.cached_history_refs(&data.items);
        if !prices.history.is_empty()
            && let Err(error) = store.replace_price_history_refs(game, league, &prices.history)
        {
            tracing::warn!(%error, "could not store recovered price-history metadata");
        }
    }
    Ok(())
}

/// Seed the tracker from the stored selection and the tabs in the current data, so the popup
/// works before the first sync with an explicit league.
fn seed_tracker(
    store: &Store,
    data: &StashData,
    game: Game,
    league: &str,
) -> Result<(wealthytui::tabs::TabTracker, Vec<String>)> {
    let available: Vec<wealthytui::tabs::AvailableTab> = data
        .tabs
        .iter()
        .map(wealthytui::tabs::AvailableTab::from_stash_tab)
        .collect();
    let stored_tracks: Vec<String> = store
        .tracked_tabs(game, league)?
        .into_iter()
        .map(|tab| tab.id)
        .collect();
    let tracker = wealthytui::tabs::TabTracker::from_available(&available, &stored_tracks);
    Ok((tracker, stored_tracks))
}

fn build_state(
    store: &Store,
    setup: &Launch,
    view: InitialView,
    tracker: wealthytui::tabs::TabTracker,
    price_threshold: Option<f64>,
) -> Result<AppState> {
    let points: Vec<_> = store.points(setup.game, &view.league)?;
    let tab_points = store.tab_points(setup.game, &view.league)?;
    let gains = store.hourly_gains(setup.game, &view.league)?;
    let mut state = AppState::new(
        view.data,
        view.prices,
        History {
            all: points,
            by_tab: tab_points,
            gains,
        },
        StateMeta {
            source: setup.source.as_str().to_owned(),
            game: setup.game,
            league: view.league,
            database: setup.database.clone(),
            snapshot_id: view.snapshot_id,
            synced_at: view.synced_at,
            read_at: view.read_at,
            now: setup.now,
        },
    );
    state.site_sync = setup.site_sync;
    state.price_threshold = price_threshold;
    state.tracker = tracker;
    if setup.source == Source::Screen && state.data.items.is_empty() && state.status_error.is_none()
    {
        state.status_message = Some("No data yet — open the Currency tab and press s".to_owned());
        state.status_message_until = None;
    }
    if let Some(error) = view.error {
        state.status_error = Some(error.status_text());
        if error == wealthytui::errors::SyncError::AuthExpired {
            // Only the official source is live now.
            state.status_error =
                Some("Path of Exile login required — run `wealthytui auth oauth login`".to_owned());
        }
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_source_always_uses_poe2() {
        assert_eq!(resolve_game(Source::Screen, Game::Poe1), Game::Poe2);
        assert_eq!(resolve_game(Source::Screen, Game::Poe2), Game::Poe2);
        assert_eq!(resolve_game(Source::Ggg, Game::Poe1), Game::Poe1);
    }

    #[test]
    fn official_poe2_routes_to_the_screen_source() {
        assert_eq!(resolve_source(Source::Ggg, Game::Poe2), Source::Screen);
        assert_eq!(resolve_source(Source::Ggg, Game::Poe1), Source::Ggg);
        assert_eq!(resolve_source(Source::Mock, Game::Poe2), Source::Mock);
        assert_eq!(resolve_source(Source::Poe1, Game::Poe2), Source::Poe1);
    }
}
