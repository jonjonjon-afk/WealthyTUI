//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::{Action, AppState, History, StateMeta};
use crate::hit::HitRegistry;
use crate::icons::IconRuntime;
use crate::model::{Game, PriceData, Source, StashData, Timestamp};
use crate::store::Store;
use crate::sync::{self, SyncConfig, SyncHandle, SyncOutcome, TICK};
use crate::{Clock, input, ui};

/// What the tracker worker reports back: the account's leagues, the current one, and the tab list
/// of the league it read.
struct ProviderList {
    leagues: Vec<crate::providers::ggg::LeagueOption>,
    current: String,
    list: crate::providers::ggg::TabList,
}

type TrackerResult = Result<ProviderList, crate::providers::ProviderError>;

/// One background price-history request. The generation makes a late reply harmless.
struct HistoryCompleted {
    generation: u64,
    result: Result<crate::history::PriceHistory, crate::providers::ProviderError>,
}

struct HistoryHandle {
    receiver: std::sync::mpsc::Receiver<HistoryCompleted>,
}

impl HistoryHandle {
    fn try_recv(&self) -> Option<HistoryCompleted> {
        match self.receiver.try_recv() {
            Ok(completed) => Some(completed),
            Err(std::sync::mpsc::TryRecvError::Empty)
            | Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

type UpdateResult = Result<Option<crate::update::LatestRelease>, crate::update::UpdateError>;

struct UpdateHandle {
    receiver: std::sync::mpsc::Receiver<UpdateResult>,
}

impl UpdateHandle {
    fn try_recv(&self) -> Option<UpdateResult> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty)
            | Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

type TabletResult = Result<crate::providers::tablets::RegexLoad, crate::providers::ProviderError>;

struct TabletHandle {
    receiver: std::sync::mpsc::Receiver<TabletResult>,
}

impl TabletHandle {
    fn try_recv(&self) -> Option<TabletResult> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty)
            | Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

fn tracker_channel() -> (
    std::sync::mpsc::Sender<TrackerResult>,
    std::sync::mpsc::Receiver<TrackerResult>,
) {
    std::sync::mpsc::channel()
}

/// Put a freshly fetched tab list into the tracker, keeping the stored selection.
fn apply_tab_list(
    state: &mut AppState,
    leagues: Vec<crate::providers::ggg::LeagueOption>,
    current: String,
    list: crate::providers::ggg::TabList,
    tracked: &[String],
) {
    state.leagues = leagues;
    state.league = list.league.clone();
    crate::app::clamp_league_picker_scroll(state);
    let cursor = state.tracker.cursor;
    state.tracker = crate::tabs::TabTracker::from_available(&list.tabs, tracked);
    state.tracker.cursor_to(cursor);
    state.tracker.clamp_scroll(crate::app::TRACKER_VISIBLE_ROWS);
    // The provider may report a different current league; keep it for the league picker.
    if state.pending_league.as_deref() == Some(current.as_str()) {
        state.pending_league = None;
    }
}

/// Load a snapshot selected in the UI directly from SQLite (no background plumbing).
pub fn load_pending_snapshot(state: &mut AppState, store: &Store) {
    let Some(id) = state.pending_snapshot.take() else {
        return;
    };
    match store.load_snapshot(id) {
        Ok(Some(snapshot)) => state.show_snapshot(snapshot),
        Ok(None) => state.status_error = Some(format!("Snapshot {id} is not in the database")),
        Err(error) => state.status_error = Some(format!("Could not load snapshot: {error}")),
    }
}

fn unsupported_game_note(source: &str, game: Game) -> Option<&'static str> {
    match (source, game) {
        ("live", Game::Poe2) => {
            Some("Wealthy Exile's live provider does not expose PoE2 stashes yet")
        }
        ("poe1", Game::Poe2) => Some("The poe1 fixture is PoE1-only; use --source mock for PoE2"),
        _ => None,
    }
}

/// Make the next sync use the league and tracked tabs currently shown in the UI.
///
/// `config` can lag behind the UI after a league switch or a tracker refresh; deriving both from
/// `AppState` here prevents a manual sync from reading a different league (for example the
/// account's current league) than the one displayed.
fn sync_config_for_state(config: &SyncConfig, state: &AppState) -> SyncConfig {
    let mut next = config.clone();
    next.league = state.league.clone();
    next.request.league = Some(state.league.clone());
    if next.request.tabs.is_some() {
        next.request.tabs = Some(state.tracker.tracked_ids());
    }
    next
}

/// Resolve a game switch through the temporary PoE 2 routing:
/// `(Ggg, Poe2) → Public` and `(Public, Poe1) → Ggg`. Mock/poe1/live keep their source.
fn switch_route(current_source: &str, requested: Game) -> (Source, Game) {
    let source = Source::parse(current_source).unwrap_or(Source::Ggg);
    let routed = source.routed(requested);
    let game = if routed == Source::Public {
        Game::Poe2
    } else {
        requested
    };
    (routed, game)
}

fn database_for_source(
    source: Source,
    override_path: Option<&std::path::Path>,
    fallback: &std::path::Path,
) -> std::path::PathBuf {
    crate::paths::database_path(source, override_path).unwrap_or_else(|_| fallback.to_path_buf())
}

/// Build a fresh state for the other game/source from the target database. If no snapshot exists,
/// the state starts empty and the caller triggers a sync with the new game.
fn state_for_game(
    store: &Store,
    previous: &AppState,
    game: Game,
    now: Timestamp,
    source: Source,
    database: std::path::PathBuf,
) -> AppState {
    let mut load_error = None;
    let league = match store.latest_league(game) {
        Ok(Some(league)) => league,
        Ok(None) => game.default_league().to_owned(),
        Err(error) => {
            tracing::warn!(%error, "could not read the latest league");
            load_error = Some(format!("Could not load saved data: {error}"));
            game.default_league().to_owned()
        }
    };
    let latest = match store.latest_snapshot(game, &league) {
        Ok(latest) => latest,
        Err(error) => {
            tracing::warn!(%error, "could not load the latest snapshot");
            if load_error.is_none() {
                load_error = Some(format!("Could not load saved data: {error}"));
            }
            None
        }
    };
    let (data, mut prices, snapshot_id, synced_at, read_at, league) = match latest {
        Some(snapshot) => {
            let view = crate::app::snapshot_state(snapshot);
            (
                view.data,
                view.prices,
                view.snapshot_id,
                view.synced_at,
                view.read_at,
                view.league,
            )
        }
        None => (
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
                history: Default::default(),
                categories: Default::default(),
            },
            None,
            now,
            now,
            league,
        ),
    };
    prices.history = store
        .price_history_refs(game, &league)
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not load price history references");
            if load_error.is_none() {
                load_error = Some(format!("Could not load saved data: {error}"));
            }
            Default::default()
        });
    if prices.history.is_empty()
        && matches!(source, Source::Ggg | Source::Public)
        && !data.items.is_empty()
    {
        let provider = crate::providers::poeninja::PoeNinjaProvider::new(game, None);
        prices.history = provider.cached_history_refs(&data.items);
    }
    let history = History {
        all: store.points(game, &league).unwrap_or_else(|error| {
            tracing::warn!(%error, "could not load saved points");
            if load_error.is_none() {
                load_error = Some(format!("Could not load saved data: {error}"));
            }
            Vec::new()
        }),
        by_tab: store.tab_points(game, &league).unwrap_or_else(|error| {
            tracing::warn!(%error, "could not load saved tab points");
            if load_error.is_none() {
                load_error = Some(format!("Could not load saved data: {error}"));
            }
            Default::default()
        }),
        gains: store.hourly_gains(game, &league).unwrap_or_else(|error| {
            tracing::warn!(%error, "could not load saved hourly gains");
            if load_error.is_none() {
                load_error = Some(format!("Could not load saved data: {error}"));
            }
            Default::default()
        }),
    };
    let mut state = AppState::new(
        data,
        prices,
        history,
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
    state.site_sync = previous.site_sync;
    state.price_threshold = previous.price_threshold;
    state.public_account = previous.public_account.clone();
    state.public_markers = previous.public_markers.clone();
    let available: Vec<crate::tabs::AvailableTab> = state
        .data
        .tabs
        .iter()
        .map(crate::tabs::AvailableTab::from_stash_tab)
        .collect();
    let stored: Vec<String> = store
        .tracked_tabs(game, &state.league)
        .map(|tabs| tabs.into_iter().map(|tab| tab.id).collect())
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "could not load tracked tabs");
            if load_error.is_none() {
                load_error = Some(format!("Could not load saved data: {error}"));
            }
            Vec::new()
        });
    state.tracker = crate::tabs::TabTracker::from_available(&available, &stored);
    state.status_error = load_error;
    state
}

/// Write the held suspicious snapshot and update the UI. Used by the manual accept button/key.
pub fn accept_pending_suspicion(state: &mut AppState, store: &mut Store, now: Timestamp) -> bool {
    let Some(pending) = state.suspicious.clone() else {
        state.accept_suspicious = false;
        return false;
    };
    let game = state.game;
    let league = pending.league.clone();
    match sync::write_snapshot_if_new(
        store,
        &pending.data,
        &pending.prices,
        pending.taken_at,
        game,
        &league,
        false,
    ) {
        Ok(written) => {
            state.snapshot_id = Some(match written {
                sync::SnapshotWrite::Written(id) | sync::SnapshotWrite::AlreadyCurrent(id) => id,
            });
            state.league = league.clone();
            let history = crate::app::History {
                all: store.points(game, &league).unwrap_or_default(),
                by_tab: store.tab_points(game, &league).unwrap_or_default(),
                gains: store.hourly_gains(game, &league).unwrap_or_default(),
            };
            state.apply_sync_success(pending.data, pending.prices, history, now, None, false);
            state.set_message("Suspicious result accepted manually", now);
            true
        }
        Err(error) => {
            state.accept_suspicious = false;
            state.status_error = Some(format!("Could not accept suspicious result: {error}"));
            false
        }
    }
}

/// Background work in flight between frames, plus the sync configuration it mutates.
struct Workers {
    config: SyncConfig,
    sync: Option<SyncHandle>,
    history: Option<HistoryHandle>,
    tablet: Option<TabletHandle>,
    update: Option<UpdateHandle>,
    tracker_tx: std::sync::mpsc::Sender<TrackerResult>,
    tracker_rx: std::sync::mpsc::Receiver<TrackerResult>,
    pending_refresh_league: Option<String>,
}

impl Workers {
    fn new(config: SyncConfig) -> Self {
        let (tracker_tx, tracker_rx) = tracker_channel();
        Self {
            config,
            sync: None,
            history: None,
            tablet: None,
            update: None,
            tracker_tx,
            tracker_rx,
            pending_refresh_league: None,
        }
    }
}

fn refresh_layout(terminal: &DefaultTerminal, state: &mut AppState) {
    if let Ok(size) = terminal.size() {
        let bounds = crate::ui::regex_scroll_bounds(state, size.width, size.height);
        state.tablet_list_rows = bounds.tablet_rows.max(1);
        state.waystone_list_rows = bounds.waystone_rows.max(1);
        state.vendor_list_rows = bounds.vendor_rows.max(1);
        state.vendor_total_lines = bounds.vendor_total.max(1);
        state.poe1_gems_list_rows = bounds.poe1_gems_rows.max(1);
        state.poe1_gems_columns = bounds.poe1_gems_columns.max(1);
        state.poe1_maps_list_rows = bounds.poe1_maps_rows.max(1);
        state.poe1_vendor_list_rows = bounds.poe1_vendor_rows.max(1);
        state.clamp_regex_scroll();
    }
}

fn start_league_switch(state: &mut AppState, workers: &mut Workers, league: String) {
    state.set_message(format!("Reading {league} tabs…"), crate::SystemClock.now());
    state.tracker_refresh_requested = true;
    workers.pending_refresh_league = Some(league);
}

fn poll_tracker(workers: &mut Workers, state: &mut AppState, store: &Store) {
    // The tracker's tab list and league list come from the provider, not from a sync, so a
    // fresh database can choose tabs before anything is tracked.
    if state.tracker_refresh_requested {
        state.tracker_refresh_requested = false;
        state.tracker_loading = true;
        let ggg = workers.config.ggg.clone();
        let public = workers.config.public.clone();
        let source = workers.config.source;
        let game = state.game;
        let leagues = state.leagues.clone();
        let available_tabs: Vec<crate::tabs::AvailableTab> = state
            .data
            .tabs
            .iter()
            .map(crate::tabs::AvailableTab::from_stash_tab)
            .collect();
        let league = match workers.pending_refresh_league.take() {
            Some(league) => {
                workers.config.league = league.clone();
                workers.config.request.league = Some(league.clone());
                Some(league)
            }
            // An explicit --league (already in the sync config) wins over the stored league.
            None if !leagues.is_empty() => Some(state.league.clone()),
            None if source == Source::Public => {
                workers.config.request.league.clone().or_else(|| {
                    (state.snapshot_id.is_some() || !state.data.items.is_empty())
                        .then(|| state.league.clone())
                })
            }
            None => workers
                .config
                .request
                .league
                .clone()
                .or_else(|| Some(state.league.clone())),
        };
        let tx = workers.tracker_tx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                if source == Source::Public {
                    let provider = crate::providers::PublicProvider::new(public)?;
                    let leagues = provider.leagues()?;
                    let current =
                        leagues
                            .first()
                            .map(|league| league.id.clone())
                            .ok_or_else(|| crate::providers::ProviderError::Malformed {
                                provider: "public-trade",
                                detail: "trade2 returned no Path of Exile 2 leagues".to_owned(),
                            })?;
                    let league_id = league.unwrap_or_else(|| current.clone());
                    Ok(ProviderList {
                        leagues,
                        current,
                        list: crate::providers::ggg::TabList {
                            league: league_id,
                            tabs: available_tabs,
                        },
                    })
                } else {
                    let provider = crate::providers::GggProvider::new(ggg)?;
                    let now = crate::SystemClock.now();
                    let (leagues, current) = provider.leagues(game, now)?;
                    let list = provider.tab_list(game, league.as_deref(), now)?;
                    Ok(ProviderList {
                        leagues,
                        current,
                        list,
                    })
                }
            })();
            let _ = tx.send(result);
        });
    }
    if let Ok(result) = workers.tracker_rx.try_recv() {
        state.tracker_loading = false;
        match result {
            Ok(ProviderList {
                leagues,
                current,
                list,
            }) => {
                // Mark the fetch done before touching the tracker, so the synced-tab step
                // below cannot overwrite the fresh list in the same iteration.
                state.tracker_loading = false;
                state.tracker_fetched = true;
                let tracked = store
                    .tracked_tabs(state.game, &list.league)
                    .map(|tabs| tabs.into_iter().map(|tab| tab.id).collect::<Vec<_>>())
                    .unwrap_or_default();
                let read_league = list.league.clone();
                apply_tab_list(state, leagues, current, list, &tracked);
                // Follow the league the list belongs to, so saving tracks the right tabs.
                workers.config.league = read_league;
                workers.config.request.league = None;
                state.set_message(
                    format!(
                        "{} — {} tabs, {}",
                        state.league,
                        state.tracker.tabs.len(),
                        state.tracker.summary()
                    ),
                    crate::SystemClock.now(),
                );
            }
            Err(error) => {
                tracing::warn!(%error, "tracker tab list failed");
                let error = crate::errors::SyncError::in_context(&state.source, error.into());
                state.status_error =
                    Some(format!("Could not read your tabs: {}", error.status_text()));
            }
        }
    }
}

fn save_tracked_tabs(state: &mut AppState, store: &mut Store, workers: &mut Workers) {
    if state.pending_tracker_save {
        state.pending_tracker_save = false;
        let tabs = state.tracker.to_stash_tabs();
        let game = state.game;
        let league = state.league.clone();
        match store.set_tracked_tabs(game, &league, &tabs) {
            Ok(()) => {
                // The tracker is authoritative, and its league is the one the user is
                // looking at: pin both on the sync config so the next sync reads exactly
                // these tabs in this league.
                workers.config.league = league.clone();
                workers.config.request.league = Some(league.clone());
                workers.config.request.tabs = Some(tabs.iter().map(|tab| tab.id.clone()).collect());
                let summary = state.tracker.summary();
                state.set_message(
                    format!("Tracked tabs saved ({summary})"),
                    crate::SystemClock.now(),
                );
                if !state.syncing {
                    if tabs.is_empty() {
                        state.set_message(
                            "No tabs tracked — press k to choose tabs to read",
                            crate::SystemClock.now(),
                        );
                    } else {
                        state.pending_sync = true;
                        state.syncing = true;
                        state.set_message("Syncing the tracked tabs…", crate::SystemClock.now());
                    }
                }
            }
            Err(error) => {
                state.status_error = Some(format!("Could not save tracked tabs: {error}"));
            }
        }
    }
}

fn sync_tracker_with_data(state: &mut AppState, store: &Store) {
    // Keep the tracker in step with the synced tab list and the stored selection. Runs after
    // a save so the just-saved choice is what stays visible. Skipped while the tracker's own
    // fetch is in flight: the synced snapshot has no tabs on a fresh database and would wipe
    // the list the fetch just returned.
    // A successful tracker fetch is authoritative until the next sync replaces it: the synced
    // snapshot has no tab list on a fresh database, so the two would fight every frame.
    if state.tracker_loading || state.tracker_fetched {
        // leave the tracker list alone
    } else {
        let available: Vec<crate::tabs::AvailableTab> = state
            .data
            .tabs
            .iter()
            .map(crate::tabs::AvailableTab::from_stash_tab)
            .collect();
        let differs = available.len() != state.tracker.tabs.len()
            || available
                .iter()
                .zip(state.tracker.tabs.iter())
                .any(|(tab, tracked)| {
                    tracked.id != tab.id || tracked.name != tab.name || tracked.colour != tab.colour
                });
        if differs {
            let stored: Vec<String> = store
                .tracked_tabs(state.game, &state.league)
                .map(|tabs| tabs.into_iter().map(|tab| tab.id).collect())
                .unwrap_or_default();
            let previous_cursor = state.tracker.cursor;
            state.tracker = crate::tabs::TabTracker::from_available(&available, &stored);
            state.tracker.cursor_to(previous_cursor);
        }
    }
}

fn save_settings(state: &mut AppState, store: &Store, workers: &mut Workers) {
    if state.pending_settings {
        state.pending_settings = false;
        let value = state.price_threshold.map(|value| value.to_string());
        match store.set_setting(crate::app::PRICE_THRESHOLD_SETTING, value.as_deref()) {
            Ok(()) => workers.config.price_threshold = state.price_threshold,
            Err(error) => {
                state.status_error = Some(format!("Could not save settings: {error}"));
            }
        }
    }
}

fn save_public_settings(state: &mut AppState, store: &Store, workers: &mut Workers) {
    if state.pending_public_settings {
        state.pending_public_settings = false;
        let markers = match crate::providers::public::parse_markers(state.public_markers.trim()) {
            Ok(markers) => markers,
            Err(error) => {
                state.status_error = Some(format!(
                    "Public markers are invalid ({error}); open [Public] and Save again"
                ));
                return;
            }
        };
        match crate::providers::PublicSettings::save(store, &state.public_account, &markers) {
            Ok(()) => {
                state.public_markers = crate::providers::public::format_markers(&markers);
                workers.config.public.account = state.public_account.trim().to_owned();
                workers.config.public.markers = markers;
            }
            Err(error) => {
                state.status_error = Some(format!("Could not save Public settings: {error}"));
            }
        }
    }
}

fn switch_game(state: &mut AppState, store: &mut Store, workers: &mut Workers) {
    if let Some(requested) = state.pending_game.take() {
        let now = crate::SystemClock.now();
        let (source, game) = switch_route(&state.source, requested);
        let database = database_for_source(
            source,
            workers.config.database_override.as_deref(),
            &state.database,
        );
        if database != state.database {
            match Store::open(&database) {
                Ok(opened) => *store = opened,
                Err(error) => {
                    state.status_error = Some(format!(
                        "Could not open the {} database: {error}",
                        source.as_str()
                    ));
                    return;
                }
            }
        }
        let mut new_state = state_for_game(store, state, game, now, source, database.clone());
        if source == Source::Public {
            match crate::providers::PublicSettings::load(store) {
                Ok(loaded) => {
                    new_state.public_account = loaded.settings.account.clone();
                    new_state.public_markers =
                        crate::providers::public::format_markers(&loaded.settings.markers);
                    workers.config.public.account = loaded.settings.account;
                    workers.config.public.markers = loaded.settings.markers;
                    if let Some(warning) = loaded.warning {
                        new_state.status_error = Some(warning);
                    }
                }
                Err(error) => {
                    new_state.status_error =
                        Some(format!("Could not read Public settings: {error}"));
                }
            }
        }
        let has_snapshot = new_state.snapshot_id.is_some() || !new_state.data.items.is_empty();
        let league = new_state.league.clone();
        let update_available = state.update_available.clone();
        let pending_update_check = state.pending_update_check;
        *state = new_state;
        state.update_available = update_available;
        state.pending_update_check = pending_update_check;
        workers.config.source = source;
        workers.config.database = database;
        workers.config.request.game = game;
        workers.config.request.league = None;
        workers.config.league = league.clone();
        workers.config.preloaded_stash = None;
        workers.config.confirm_total = None;
        if has_snapshot {
            state.set_message(
                format!("Showing {} — {league}", game.as_str().to_uppercase()),
                now,
            );
        } else if let Some(note) = unsupported_game_note(&state.source, game) {
            state.set_message(note, now);
        } else {
            state.pending_sync = true;
            state.syncing = true;
            state.set_message(format!("Loading {}…", game.as_str().to_uppercase()), now);
        }
    }
}

fn poll_history(workers: &mut Workers, state: &mut AppState) {
    // One price-history request at a time. A newer right-click waits in `pending_history`
    // until the current worker replies; its generation decides whether the reply still applies.
    if workers.history.is_none()
        && let Some(request) = state.pending_history.take()
    {
        let generation = state
            .price_history
            .as_ref()
            .map(|popup| popup.generation)
            .unwrap_or(0);
        let source = workers.config.source;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let provider = crate::providers::history_for_source(source, request.game);
            let result = provider.load_history(&request);
            let _ = sender.send(HistoryCompleted { generation, result });
        });
        workers.history = Some(HistoryHandle { receiver });
    }
    if let Some(completed) = workers.history.as_ref().and_then(HistoryHandle::try_recv) {
        workers.history = None;
        state.apply_history_result(completed.generation, completed.result);
    }
}

fn poll_tablets(workers: &mut Workers, state: &mut AppState) {
    // One tablet-catalog request at a time. The provider caches aggressively, so opening the
    // popup again after a success does not hit the network.
    if workers.tablet.is_none() && state.tablet_pending_load {
        state.tablet_pending_load = false;
        let source = workers.config.source;
        let game = state.game;
        let data_dir = workers.config.regex_data.clone();
        let force = state.tablet_force_refresh;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result =
                crate::providers::tablets::for_source_with_data(source, game, data_dir.as_deref())
                    .and_then(|source| {
                        let now = crate::SystemClock.now();
                        if force {
                            source.refresh(now)
                        } else {
                            source.load(now)
                        }
                    });
            let _ = sender.send(result);
        });
        workers.tablet = Some(TabletHandle { receiver });
    }
    if let Some(result) = workers.tablet.as_ref().and_then(TabletHandle::try_recv) {
        workers.tablet = None;
        state.apply_regex_result(result);
    }
}

fn poll_update(workers: &mut Workers, state: &mut AppState) {
    if workers.update.is_none() && state.pending_update_check {
        state.pending_update_check = false;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(crate::update::check_for_update());
        });
        workers.update = Some(UpdateHandle { receiver });
    }
    if let Some(result) = workers.update.as_ref().and_then(UpdateHandle::try_recv) {
        workers.update = None;
        state.apply_update_result(result);
    }
}

fn open_pending_update(state: &mut AppState) {
    if let Some(url) = state.pending_update_open.take() {
        let now = crate::SystemClock.now();
        match crate::oauth::open_in_browser(&url) {
            Ok(()) => state.set_message("Opened the latest release in your browser", now),
            Err(error) => {
                state.status_error = Some(format!("Could not open the release page: {error}"));
            }
        }
    }
}

fn saved_regex_io(state: &mut AppState, store: &mut Store) {
    // Saved regexes live in the same SQLite database; these operations are tiny, so they run
    // on the UI thread after the user commits a name or presses Delete.
    if state.saved_regex_pending_load {
        state.saved_regex_pending_load = false;
        state.saved_regex_loading = true;
        let result = store.saved_regexes(state.game);
        state.apply_saved_regexes(result);
    }
    if let Some((name, regex)) = state.saved_regex_pending_save.take() {
        let now = crate::SystemClock.now();
        match store.save_regex(state.game, &name, &regex, now) {
            Ok(_) => {
                let result = store.saved_regexes(state.game);
                state.apply_saved_regexes(result);
                state.set_message(format!("Saved '{name}'"), now);
            }
            Err(error) => {
                state.saved_regex_loading = false;
                state.saved_regex_error = Some(format!("Could not save regex: {error}"));
            }
        }
    }
    if let Some(id) = state.saved_regex_pending_delete.take() {
        let now = crate::SystemClock.now();
        match store.delete_saved_regex(id) {
            Ok(()) => {
                let result = store.saved_regexes(state.game);
                state.apply_saved_regexes(result);
                state.set_message("Deleted saved regex", now);
            }
            Err(error) => {
                state.saved_regex_loading = false;
                state.saved_regex_error = Some(format!("Could not delete regex: {error}"));
            }
        }
    }
}

fn accept_suspicion(state: &mut AppState, workers: &Workers) {
    if state.accept_suspicious {
        let now = crate::SystemClock.now();
        match crate::store::Store::open(&workers.config.database) {
            Ok(mut writer) => {
                accept_pending_suspicion(state, &mut writer, now);
            }
            Err(error) => {
                state.accept_suspicious = false;
                state.status_error = Some(format!("Could not open the database: {error}"));
            }
        }
    }
}

fn end_frame(state: &mut AppState) {
    state.now = crate::SystemClock.now();
    state.expire_status(state.now);
    if let Some(text) = state.pending_clipboard.take()
        && let Err(error) = crate::clipboard::copy(&text)
    {
        state.status_error = Some(format!("Could not copy to clipboard: {error}"));
    }
    if state.syncing || state.history_loading() {
        state.spinner = state.spinner.wrapping_add(1);
    }
}

fn apply_sync_outcome(
    terminal: &DefaultTerminal,
    state: &mut AppState,
    store: &Store,
    game: Game,
    finished: SyncOutcome,
    now: Timestamp,
) {
    match finished {
        SyncOutcome::Success {
            snapshot_id,
            league,
            data,
            prices,
            partial,
            suspicious_confirmed,
            provider_warning,
        } => {
            let history = crate::app::History {
                all: store.points(game, &league).unwrap_or_default(),
                by_tab: store.tab_points(game, &league).unwrap_or_default(),
                gains: store.hourly_gains(game, &league).unwrap_or_default(),
            };
            state.provider_warning = provider_warning;
            state.snapshot_id = Some(snapshot_id);
            state.league = league;
            state.apply_sync_success(data, prices, history, now, partial, suspicious_confirmed);
            if let Ok(size) = terminal.size() {
                state.clamp_viewport(crate::ui::table_capacity(state, size.width, size.height));
            }
        }
        SyncOutcome::NoNewData {
            snapshot_id,
            league,
            data,
            prices,
            taken_at,
            provider_warning,
        } => {
            state.provider_warning = provider_warning;
            state.league = league;
            state.apply_sync_no_new_data(data, prices, snapshot_id, taken_at, now);
            if let Ok(size) = terminal.size() {
                state.clamp_viewport(crate::ui::table_capacity(state, size.width, size.height));
            }
        }
        SyncOutcome::Suspicious {
            league,
            data,
            prices,
            total_chaos,
            previous_total_chaos,
            taken_at,
            provider_warning,
        } => state.apply_sync_suspicious(
            crate::app::PendingSuspicion {
                league,
                data,
                prices,
                total_chaos,
                previous_total_chaos,
                taken_at,
                provider_warning,
            },
            now,
        ),
        SyncOutcome::Failed(error) => {
            let error = crate::errors::SyncError::in_context(&state.source, error);
            state.apply_sync_failure(error, now)
        }
        SyncOutcome::Cancelled => state.syncing = false,
    }
}

fn poll_sync(
    workers: &mut Workers,
    terminal: &DefaultTerminal,
    state: &mut AppState,
    store: &Store,
) {
    if state.pending_sync && workers.sync.is_none() {
        state.pending_sync = false;
        let mut next = sync_config_for_state(&workers.config, state);
        next.confirm_total = state.suspicious.as_ref().map(|pending| pending.total_chaos);
        next.preloaded_stash = state.preloaded_stash.take();
        workers.sync = Some(sync::start(next, crate::SystemClock.now()));
    }
    if let Some(finished) = workers.sync.as_ref().and_then(|running| running.try_recv()) {
        if let Some(mut running) = workers.sync.take() {
            running.cancel_and_join();
        }
        let now = crate::SystemClock.now();
        let game = workers.config.request.game;
        apply_sync_outcome(terminal, state, store, game, finished, now);
    }
}

pub fn run(
    terminal: &mut DefaultTerminal,
    state: &mut AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    store: &mut Store,
    config: SyncConfig,
) -> io::Result<()> {
    let mut workers = Workers::new(config);
    loop {
        icons.poll();
        refresh_layout(terminal, state);
        load_pending_snapshot(state, &*store);

        // A league chosen in the tracker: switch the session and read that league's tab list.
        if let Some(league) = state.pending_league.take() {
            start_league_switch(state, &mut workers, league);
        }
        poll_tracker(&mut workers, state, store);
        save_tracked_tabs(state, store, &mut workers);
        sync_tracker_with_data(state, store);
        save_settings(state, store, &mut workers);
        save_public_settings(state, store, &mut workers);
        switch_game(state, &mut *store, &mut workers);
        poll_history(&mut workers, state);
        poll_tablets(&mut workers, state);
        poll_update(&mut workers, state);
        open_pending_update(state);
        saved_regex_io(state, store);

        poll_sync(&mut workers, terminal, state, store);

        accept_suspicion(state, &workers);
        end_frame(state);

        terminal.draw(|frame| ui::render(state, hits, icons, frame))?;

        // Debug-build self-test for the panic hook: the PTY e2e script sets this to prove the
        // terminal (raw mode, alternate screen, mouse capture) is restored after a panic.
        #[cfg(debug_assertions)]
        if std::env::var_os("WEALTHYTUI_TEST_PANIC").is_some() {
            panic!("deliberate panic: terminal restore self-test (WEALTHYTUI_TEST_PANIC)");
        }

        if event::poll(TICK)? {
            match event::read()? {
                Event::Key(key) => {
                    if input::handle_key(state, key) {
                        if let Some(mut running) = workers.sync.take() {
                            running.cancel_and_join();
                        }
                        return Ok(());
                    }
                }
                Event::Mouse(mouse) => {
                    input::handle_mouse(state, mouse, hits);
                }
                Event::Resize(width, height) => {
                    state.clamp_viewport(crate::ui::table_capacity(state, width, height));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Snapshot, StashItem, StashTab};
    use tempfile::TempDir;

    const NOW: Timestamp = 1_800_000_000_000;

    fn item(name: &str, tab: &str) -> StashItem {
        StashItem {
            name: name.to_owned(),
            tab: tab.to_owned(),
            category: "Currency".to_owned(),
            quantity: 1,
            unit_price_chaos: 10.0,
            icon_url: None,
        }
    }

    fn tab(name: &str) -> StashTab {
        StashTab {
            id: name.to_owned(),
            name: name.to_owned(),
            colour: None,
            position: 0,
            item_count: 1,
            total_chaos: 10.0,
            stale: false,
            kind: None,
        }
    }

    fn previous(database: std::path::PathBuf) -> AppState {
        AppState::new(
            StashData {
                items: Vec::new(),
                tabs: Vec::new(),
                synced_at: NOW,
                read_at: NOW,
                league: Some("Standard".to_owned()),
            },
            PriceData {
                chaos_per_divine: 1.0,
                prices: Default::default(),
                history: Default::default(),
                categories: Default::default(),
            },
            History::default(),
            StateMeta {
                source: "live".to_owned(),
                game: Game::Poe1,
                league: "Standard".to_owned(),
                database,
                snapshot_id: None,
                synced_at: NOW,
                read_at: NOW,
                now: NOW,
            },
        )
    }

    #[test]
    fn a_sync_uses_the_league_and_tabs_currently_displayed() {
        let dir = TempDir::new().unwrap();
        let mut state = previous(dir.path().join("displayed.sqlite3"));
        state.league = "Standard".to_owned();
        state.tracker = crate::tabs::TabTracker::from_tabs(
            &[
                ("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned()),
                ("b".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
            ],
            &["b".to_owned()],
        );
        let config = SyncConfig {
            source: crate::model::Source::Ggg,
            request: crate::providers::LoadRequest {
                game: Game::Poe1,
                league: Some("Covens".to_owned()),
                seed: 0,
                tabs: Some(vec!["old-tab".to_owned()]),
            },
            database: state.database.clone(),
            database_override: None,
            league: "Covens".to_owned(),
            fault: None,
            delay: std::time::Duration::ZERO,
            mock_rate: None,
            mock_items: 28,
            confirm_total: None,
            allow_sync_post: false,
            price_threshold: None,
            preloaded_stash: None,
            cancel: None,
            ggg: crate::providers::GggConfig::default(),
            public: crate::providers::PublicConfig::default(),
            regex_data: None,
        };
        let next = sync_config_for_state(&config, &state);
        assert_eq!(next.league, "Standard");
        assert_eq!(next.request.league.as_deref(), Some("Standard"));
        assert_eq!(next.request.tabs, Some(vec!["b".to_owned()]));
    }

    #[test]
    fn unsupported_game_switch_has_a_clear_note() {
        assert!(unsupported_game_note("live", Game::Poe2).is_some());
        assert!(unsupported_game_note("poe1", Game::Poe2).is_some());
        assert!(unsupported_game_note("mock", Game::Poe2).is_none());
        assert!(unsupported_game_note("live", Game::Poe1).is_none());
        assert!(
            unsupported_game_note("ggg", Game::Poe2).is_none(),
            "the official source must attempt the PoE2 realm instead of refusing locally"
        );
    }

    #[test]
    fn switching_game_loads_that_games_latest_snapshot() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("switch.sqlite3");
        let mut store = Store::open(&path).unwrap();
        for (game, league, name, taken_at) in [
            (Game::Poe1, "Standard", "PoE1 Orb", NOW),
            (Game::Poe2, "Forbidden Rites", "PoE2 Orb", NOW + 1_000),
        ] {
            store
                .save_snapshot(&Snapshot {
                    id: None,
                    taken_at,
                    game,
                    league: league.to_owned(),
                    divine_rate_chaos: 400.0,
                    items: vec![item(name, "Currency")],
                    tabs: vec![tab("Currency")],
                    partial: false,
                })
                .unwrap();
        }
        let prior = previous(path.clone());
        let switched = state_for_game(&store, &prior, Game::Poe2, NOW + 2_000, Source::Live, path);
        assert_eq!(switched.game, Game::Poe2);
        assert_eq!(switched.league, "Forbidden Rites");
        assert!(switched.snapshot_id.is_some());
        assert_eq!(switched.data.items[0].name, "PoE2 Orb");
        assert_eq!(switched.source, "live");
    }

    #[test]
    fn public_settings_are_persisted_and_reloaded_after_restart() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("public.sqlite3");
        let store = Store::open(&path).unwrap();
        let mut state = previous(path.clone());
        state.source = "public".to_owned();
        state.public_account = "Example#1234".to_owned();
        state.public_markers = "99:exalted, 2:mirror".to_owned();
        state.pending_public_settings = true;
        let mut workers = Workers::new(switch_config(path.clone()));
        save_public_settings(&mut state, &store, &mut workers);
        assert!(!state.pending_public_settings);
        assert_eq!(workers.config.public.account, "Example#1234");
        assert_eq!(
            workers.config.public.markers,
            vec![
                crate::trade2::Marker::new(99.0, "exalted"),
                crate::trade2::Marker::new(2.0, "mirror")
            ]
        );
        drop(store);
        let reopened = Store::open(&path).unwrap();
        let loaded = crate::providers::PublicSettings::load(&reopened).unwrap();
        assert_eq!(loaded.settings.account, "Example#1234");
        assert_eq!(
            loaded.settings.markers,
            vec![
                crate::trade2::Marker::new(99.0, "exalted"),
                crate::trade2::Marker::new(2.0, "mirror")
            ]
        );
        assert_eq!(loaded.warning, None);
    }

    #[test]
    fn game_switch_routes_ggg_poe2_to_public_and_public_poe1_to_ggg() {
        assert_eq!(
            switch_route("ggg", Game::Poe2),
            (Source::Public, Game::Poe2)
        );
        assert_eq!(
            switch_route("public", Game::Poe1),
            (Source::Ggg, Game::Poe1)
        );
        assert_eq!(
            switch_route("public", Game::Poe2),
            (Source::Public, Game::Poe2)
        );
        assert_eq!(switch_route("mock", Game::Poe2), (Source::Mock, Game::Poe2));
        assert_eq!(switch_route("poe1", Game::Poe1), (Source::Poe1, Game::Poe1));
        let dir = TempDir::new().unwrap();
        let fallback = dir.path().join("fallback.sqlite3");
        let public = database_for_source(Source::Public, None, &fallback);
        assert_eq!(public.file_name().unwrap(), "public.sqlite3");
        let ggg = database_for_source(Source::Ggg, None, &fallback);
        assert_eq!(ggg.file_name().unwrap(), "ggg.sqlite3");
        assert_eq!(
            database_for_source(Source::Public, Some(&fallback), &ggg),
            fallback,
            "an explicit --db override is kept"
        );
    }

    fn switch_config(database: std::path::PathBuf) -> SyncConfig {
        SyncConfig {
            source: Source::Ggg,
            request: crate::providers::LoadRequest {
                game: Game::Poe1,
                league: Some("Standard".to_owned()),
                seed: 0,
                tabs: None,
            },
            database: database.clone(),
            database_override: Some(database),
            league: "Standard".to_owned(),
            fault: None,
            delay: std::time::Duration::ZERO,
            mock_rate: None,
            mock_items: 28,
            confirm_total: None,
            allow_sync_post: false,
            price_threshold: None,
            preloaded_stash: None,
            cancel: None,
            ggg: crate::providers::GggConfig::default(),
            public: crate::providers::PublicConfig::default(),
            regex_data: None,
        }
    }

    #[test]
    fn switching_to_poe2_loads_the_public_snapshot_and_does_not_start_a_sync() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("public.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .save_snapshot(&Snapshot {
                id: None,
                taken_at: NOW,
                game: Game::Poe2,
                league: "Conquerors of Wraeclast".to_owned(),
                divine_rate_chaos: 10.0,
                items: vec![item("Divine Orb", "Currency")],
                tabs: vec![tab("Currency")],
                partial: false,
            })
            .unwrap();
        let mut state = previous(dir.path().join("ggg.sqlite3"));
        state.source = "ggg".to_owned();
        state.game = Game::Poe1;
        state.league = "Standard".to_owned();
        state.pending_game = Some(Game::Poe2);
        let mut workers = Workers::new(switch_config(path.clone()));
        switch_game(&mut state, &mut store, &mut workers);
        assert_eq!(state.source, "public");
        assert_eq!(state.game, Game::Poe2);
        assert_eq!(state.league, "Conquerors of Wraeclast");
        assert_eq!(state.database, path);
        assert!(state.snapshot_id.is_some());
        assert!(
            !state.pending_sync,
            "an existing snapshot is shown immediately"
        );
        assert!(!state.syncing);
        assert_eq!(workers.config.source, Source::Public);
        assert_eq!(workers.config.request.game, Game::Poe2);
        assert_eq!(workers.config.database, path);
        assert_eq!(
            workers.config.request.league, None,
            "a game switch forgets the previous game's league pin"
        );
    }

    #[test]
    fn switching_to_an_empty_public_database_starts_a_sync() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("public.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let mut state = previous(dir.path().join("ggg.sqlite3"));
        state.source = "ggg".to_owned();
        state.game = Game::Poe1;
        state.pending_game = Some(Game::Poe2);
        let mut workers = Workers::new(switch_config(path.clone()));
        switch_game(&mut state, &mut store, &mut workers);
        assert_eq!(state.source, "public");
        assert_eq!(state.game, Game::Poe2);
        assert_eq!(state.database, path);
        assert!(state.pending_sync);
        assert!(state.syncing);
        assert_eq!(state.snapshot_id, None);
    }

    #[test]
    fn switching_game_restores_price_history_refs() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("switch-history.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .save_snapshot(&Snapshot {
                id: None,
                taken_at: NOW,
                game: Game::Poe2,
                league: "Forbidden Rites".to_owned(),
                divine_rate_chaos: 400.0,
                items: vec![item("PoE2 Orb", "Currency")],
                tabs: vec![tab("Currency")],
                partial: false,
            })
            .unwrap();
        let mut refs = std::collections::BTreeMap::new();
        refs.insert(
            "poe2-orb".to_owned(),
            crate::model::PriceHistoryRef {
                market: crate::model::PriceHistoryMarket::Exchange {
                    details_id: "poe2-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                icon_url: None,
            },
        );
        store
            .replace_price_history_refs(Game::Poe2, "Forbidden Rites", &refs)
            .unwrap();
        let switched = state_for_game(
            &store,
            &previous(path.clone()),
            Game::Poe2,
            NOW,
            Source::Public,
            path,
        );
        assert_eq!(
            switched.prices.history_for("PoE2 Orb").unwrap().market,
            crate::model::PriceHistoryMarket::Exchange {
                details_id: "poe2-orb".to_owned(),
                type_name: "Currency".to_owned(),
            }
        );
    }

    #[test]
    fn switching_to_a_game_without_data_starts_empty() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("switch-empty.sqlite3");
        let store = Store::open(&path).unwrap();
        let switched = state_for_game(
            &store,
            &previous(path.clone()),
            Game::Poe2,
            NOW,
            Source::Public,
            path,
        );
        assert_eq!(switched.game, Game::Poe2);
        assert_eq!(switched.league, "Forbidden Rites");
        assert_eq!(switched.source, "public");
        assert_eq!(switched.snapshot_id, None);
        assert!(switched.data.items.is_empty());
    }

    #[test]
    fn a_broken_database_is_surfaced_instead_of_showing_an_empty_stash() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("switch-broken.sqlite3");
        let store = Store::open(&path).unwrap();
        {
            let connection = rusqlite::Connection::open(&path).unwrap();
            connection.execute_batch("DROP TABLE snapshots;").unwrap();
        }
        let switched = state_for_game(
            &store,
            &previous(path.clone()),
            Game::Poe2,
            NOW,
            Source::Ggg,
            path,
        );
        let error = switched
            .status_error
            .expect("a broken snapshot table must surface an error");
        assert!(error.contains("Could not load saved data"), "{error}");
    }
}
