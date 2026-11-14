//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::{Action, AppState, History, StateMeta};
use crate::hit::HitRegistry;
use crate::icons::IconRuntime;
use crate::login;
use crate::model::{Game, PriceData, StashData, Timestamp};
use crate::store::Store;
use crate::sync::{self, SyncConfig, SyncHandle, SyncOutcome, TICK};
use crate::zen::{self, LoginEvent, LoginHandle, ZenLoginConfig};
use crate::{Clock, credentials, input, ui};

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
        ("ggg", Game::Poe2) => {
            Some("The official GGG stash API is PoE1-only; --source mock has offline PoE2 data")
        }
        _ => None,
    }
}

/// Build a fresh state for the other game from the same database. If no snapshot exists, the state
/// starts empty and the caller triggers a sync with the new game.
fn state_for_game(store: &Store, previous: &AppState, game: Game, now: Timestamp) -> AppState {
    let league = store
        .latest_league(game)
        .ok()
        .flatten()
        .unwrap_or_else(|| game.default_league().to_owned());
    let latest = store.latest_snapshot(game, &league).ok().flatten();
    let (data, prices, snapshot_id, synced_at, read_at, league) = match latest {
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
                id,
                snapshot.taken_at,
                snapshot.taken_at,
                snapshot.league,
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
            },
            0,
            now,
            now,
            league,
        ),
    };
    let history = History {
        all: store.points(game, &league).unwrap_or_default(),
        by_tab: store.tab_points(game, &league).unwrap_or_default(),
    };
    let mut state = AppState::new(
        data,
        prices,
        history,
        StateMeta {
            source: previous.source.clone(),
            game,
            league,
            database: previous.database.clone(),
            snapshot_id,
            synced_at,
            read_at,
            now,
        },
    );
    state.site_sync = previous.site_sync;
    state.price_threshold = previous.price_threshold;
    let available: Vec<(String, String, String)> = state
        .data
        .tabs
        .iter()
        .map(|tab| (tab.id.clone(), tab.name.clone(), String::new()))
        .collect();
    let stored: Vec<String> = store
        .tracked_tabs(game, &state.league)
        .map(|tabs| tabs.into_iter().map(|tab| tab.id).collect())
        .unwrap_or_default();
    state.tracker = crate::tabs::TabTracker::from_tabs(&available, &stored);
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
            state.snapshot_id = match written {
                sync::SnapshotWrite::Written(id) | sync::SnapshotWrite::AlreadyCurrent(id) => id,
            };
            state.league = league.clone();
            let history = crate::app::History {
                all: store.points(game, &league).unwrap_or_default(),
                by_tab: store.tab_points(game, &league).unwrap_or_default(),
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

pub fn run(
    terminal: &mut DefaultTerminal,
    state: &mut AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    store: &mut Store,
    config: SyncConfig,
    login_config: ZenLoginConfig,
) -> io::Result<()> {
    let mut config = config;
    let mut handle: Option<SyncHandle> = None;
    let mut login_handle: Option<LoginHandle> = None;
    loop {
        icons.poll();
        load_pending_snapshot(state, &*store);

        if state.pending_tracker_save {
            state.pending_tracker_save = false;
            let tabs = state.tracker.to_stash_tabs();
            let game = state.game;
            let league = state.league.clone();
            match store.set_tracked_tabs(game, &league, &tabs) {
                Ok(()) => {
                    // The tracker is authoritative: an empty selection reads no tabs.
                    config.request.tabs = Some(tabs.iter().map(|tab| tab.id.clone()).collect());
                    let summary = state.tracker.summary();
                    state.set_message(
                        format!("Tracked tabs saved ({summary})"),
                        crate::SystemClock.now(),
                    );
                    if !state.syncing {
                        if tabs.is_empty() {
                            state.set_message(
                                "No tabs tracked — press T to choose tabs to read",
                                crate::SystemClock.now(),
                            );
                        } else {
                            state.pending_sync = true;
                            state.syncing = true;
                            state
                                .set_message("Syncing the tracked tabs…", crate::SystemClock.now());
                        }
                    }
                }
                Err(error) => {
                    state.status_error = Some(format!("Could not save tracked tabs: {error}"));
                }
            }
        }

        // Keep the tracker in step with the synced tab list and the stored selection. Runs after
        // a save so the just-saved choice is what stays visible.
        let available: Vec<(String, String, String)> = state
            .data
            .tabs
            .iter()
            .map(|tab| (tab.id.clone(), tab.name.clone(), String::new()))
            .collect();
        let differs = available.len() != state.tracker.tabs.len()
            || available
                .iter()
                .zip(state.tracker.tabs.iter())
                .any(|((id, name, _), tracked)| tracked.id != *id || tracked.name != *name);
        if differs {
            let stored: Vec<String> = store
                .tracked_tabs(state.game, &state.league)
                .map(|tabs| tabs.into_iter().map(|tab| tab.id).collect())
                .unwrap_or_default();
            let previous_cursor = state.tracker.cursor;
            state.tracker = crate::tabs::TabTracker::from_tabs(&available, &stored);
            state.tracker.cursor_to(previous_cursor);
        }

        if state.pending_settings {
            state.pending_settings = false;
            let value = state.price_threshold.map(|value| value.to_string());
            match store.set_setting(crate::app::PRICE_THRESHOLD_SETTING, value.as_deref()) {
                Ok(()) => config.price_threshold = state.price_threshold,
                Err(error) => {
                    state.status_error = Some(format!("Could not save settings: {error}"));
                }
            }
        }

        if let Some(game) = state.pending_game.take() {
            let now = crate::SystemClock.now();
            let new_state = state_for_game(&*store, state, game, now);
            let has_snapshot = new_state.snapshot_id != 0 || !new_state.data.items.is_empty();
            let league = new_state.league.clone();
            *state = new_state;
            config.request.game = game;
            config.request.league = None;
            config.league = league.clone();
            config.preloaded_stash = None;
            config.confirm_total = None;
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

        if state.pending_sync && handle.is_none() {
            state.pending_sync = false;
            let mut next = config.clone();
            next.confirm_total = state.suspicious.as_ref().map(|pending| pending.total_chaos);
            next.preloaded_stash = state.preloaded_stash.take();
            handle = Some(sync::start(next, crate::SystemClock.now()));
        }
        if let Some(finished) = handle.as_ref().and_then(|running| running.try_recv()) {
            if let Some(mut running) = handle.take() {
                running.cancel_and_join();
            }
            let now = crate::SystemClock.now();
            match finished {
                SyncOutcome::Success {
                    snapshot_id,
                    league,
                    data,
                    prices,
                    partial,
                    suspicious_confirmed,
                    price_stats,
                    provider_warning,
                } => {
                    let history = crate::app::History {
                        all: store
                            .points(config.request.game, &league)
                            .unwrap_or_default(),
                        by_tab: store
                            .tab_points(config.request.game, &league)
                            .unwrap_or_default(),
                    };
                    state.price_stats = price_stats;
                    state.provider_warning = provider_warning;
                    state.snapshot_id = snapshot_id;
                    state.league = league;
                    state.apply_sync_success(
                        data,
                        prices,
                        history,
                        now,
                        partial,
                        suspicious_confirmed,
                    );
                    if let Ok(size) = terminal.size() {
                        state.clamp_viewport(crate::ui::table_capacity(
                            state,
                            size.width,
                            size.height,
                        ));
                    }
                }
                SyncOutcome::NoNewData {
                    snapshot_id,
                    league,
                    data,
                    prices,
                    taken_at,
                    price_stats,
                    provider_warning,
                } => {
                    state.price_stats = price_stats;
                    state.provider_warning = provider_warning;
                    state.league = league;
                    state.apply_sync_no_new_data(data, prices, snapshot_id, taken_at, now);
                    if let Ok(size) = terminal.size() {
                        state.clamp_viewport(crate::ui::table_capacity(
                            state,
                            size.width,
                            size.height,
                        ));
                    }
                }
                SyncOutcome::Suspicious {
                    league,
                    data,
                    prices,
                    total_chaos,
                    previous_total_chaos,
                    taken_at,
                    price_stats,
                    provider_warning,
                } => state.apply_sync_suspicious(
                    crate::app::PendingSuspicion {
                        league,
                        data,
                        prices,
                        total_chaos,
                        previous_total_chaos,
                        taken_at,
                        price_stats,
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

        if state.accept_suspicious {
            let now = crate::SystemClock.now();
            match crate::store::Store::open(&config.database) {
                Ok(mut writer) => {
                    accept_pending_suspicion(state, &mut writer, now);
                }
                Err(error) => {
                    state.accept_suspicious = false;
                    state.status_error = Some(format!("Could not open the database: {error}"));
                }
            }
        }

        if state.login_requested && login_handle.is_none() {
            state.login_requested = false;
            login_handle = Some(zen::start(login_config.clone()));
        }
        if state.cancel_login_requested {
            if let Some(handle) = login_handle.as_ref() {
                handle.cancel();
            }
            state.cancel_login_requested = false;
        }
        if let Some(handle) = login_handle.as_ref() {
            let mut done = None;
            while let Some(event) = handle.try_recv() {
                match event {
                    LoginEvent::Phase(phase) => state.apply_login_phase(phase),
                    LoginEvent::Done(outcome) => {
                        done = Some(outcome);
                        break;
                    }
                }
            }
            if let Some(outcome) = done {
                if let Some(mut finished) = login_handle.take() {
                    finished.cancel_and_join();
                }
                let now = crate::SystemClock.now();
                state.apply_login_outcome(outcome, now);
            }
        }

        if state.clear_credentials_requested {
            state.clear_credentials_requested = false;
            let now = crate::SystemClock.now();
            match credentials::clear_default() {
                Ok(cleared) => {
                    let mut message = if cleared.removed.is_empty() {
                        "No saved Wealthy Exile session was found".to_owned()
                    } else {
                        format!(
                            "Cleared the saved Wealthy Exile session ({} file(s))",
                            cleared.removed.len()
                        )
                    };
                    if !cleared.env_vars.is_empty() {
                        message.push_str(&format!(
                            "; environment credentials are still set: {}",
                            cleared.env_vars.join(", ")
                        ));
                    }
                    state.session_prompt = None;
                    state.login = None;
                    state.set_message(message, now);
                }
                Err(error) => {
                    state.status_error =
                        Some(format!("Could not clear the saved session: {error}"));
                }
            }
        }

        if let Some(mode) = state.save_cookie_requested.take() {
            let now = crate::SystemClock.now();
            if login::cookie_helper_path().is_none() {
                state.status_error =
                    Some("scripts/we_cookie.py was not found; run the helper manually".to_owned());
            } else {
                crate::terminal::suspend(terminal)?;
                let result = login::run_cookie_helper(mode);
                crate::terminal::resume(terminal)?;
                match result {
                    Ok(status) if status.success() => {
                        state.session_prompt = None;
                        state.set_message("Cookie updated — retrying", now);
                        crate::app::update(state, Action::Sync);
                    }
                    Ok(_) => {
                        state.status_error =
                            Some("Cookie helper failed; check its output".to_owned());
                    }
                    Err(error) => {
                        state.status_error = Some(format!("Could not run cookie helper: {error}"));
                    }
                }
            }
        }

        state.now = crate::SystemClock.now();
        state.expire_status(state.now);
        if let Some(text) = state.pending_clipboard.take()
            && let Err(error) = crate::clipboard::copy(&text)
        {
            state.status_error = Some(format!("Could not copy to clipboard: {error}"));
        }
        if state.syncing || state.login_running() {
            state.spinner = state.spinner.wrapping_add(1);
        }

        terminal.draw(|frame| ui::render(state, hits, icons, frame))?;

        // Debug-build self-test for the panic hook: the PTY e2e script sets this to prove the
        // terminal (raw mode, alternate screen, mouse capture) is restored after a panic.
        #[cfg(debug_assertions)]
        if std::env::var_os("STASH_TUI_TEST_PANIC").is_some() {
            panic!("deliberate panic: terminal restore self-test (STASH_TUI_TEST_PANIC)");
        }

        if event::poll(TICK)? {
            match event::read()? {
                Event::Key(key) => {
                    if input::handle_key(state, key) {
                        if let Some(mut running) = handle.take() {
                            running.cancel_and_join();
                        }
                        if let Some(mut running) = login_handle.take() {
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
            },
            History::default(),
            StateMeta {
                source: "live".to_owned(),
                game: Game::Poe1,
                league: "Standard".to_owned(),
                database,
                snapshot_id: 0,
                synced_at: NOW,
                read_at: NOW,
                now: NOW,
            },
        )
    }

    #[test]
    fn unsupported_game_switch_has_a_clear_note() {
        assert!(unsupported_game_note("live", Game::Poe2).is_some());
        assert!(unsupported_game_note("poe1", Game::Poe2).is_some());
        assert!(unsupported_game_note("mock", Game::Poe2).is_none());
        assert!(unsupported_game_note("live", Game::Poe1).is_none());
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
        let prior = previous(path);
        let switched = state_for_game(&store, &prior, Game::Poe2, NOW + 2_000);
        assert_eq!(switched.game, Game::Poe2);
        assert_eq!(switched.league, "Forbidden Rites");
        assert!(switched.snapshot_id > 0);
        assert_eq!(switched.data.items[0].name, "PoE2 Orb");
        assert_eq!(switched.source, "live");
    }

    #[test]
    fn switching_to_a_game_without_data_starts_empty() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("switch-empty.sqlite3");
        let store = Store::open(&path).unwrap();
        let switched = state_for_game(&store, &previous(path), Game::Poe2, NOW);
        assert_eq!(switched.game, Game::Poe2);
        assert_eq!(switched.league, "Forbidden Rites");
        assert_eq!(switched.snapshot_id, 0);
        assert!(switched.data.items.is_empty());
    }
}
