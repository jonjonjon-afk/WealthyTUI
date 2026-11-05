//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::{Action, AppState};
use crate::hit::HitRegistry;
use crate::icons::IconRuntime;
use crate::login;
use crate::model::Timestamp;
use crate::store::Store;
use crate::sync::{self, SyncConfig, SyncHandle, SyncOutcome, TICK};
use crate::{Clock, input, ui};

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
    store: &Store,
    config: SyncConfig,
) -> io::Result<()> {
    let mut handle: Option<SyncHandle> = None;
    loop {
        icons.poll();
        load_pending_snapshot(state, store);

        if state.pending_sync && handle.is_none() {
            state.pending_sync = false;
            let mut next = config.clone();
            next.confirm_total = state.suspicious.as_ref().map(|pending| pending.total_chaos);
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
                SyncOutcome::Failed(error) => state.apply_sync_failure(error, now),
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

        if state.open_login_requested {
            state.open_login_requested = false;
            let now = crate::SystemClock.now();
            if login::open_login_page() {
                state.set_message("Opened wealthyexile.com/stash in your browser", now);
            } else {
                state.status_error = Some(
                    "Could not open a browser; visit https://wealthyexile.com/stash".to_owned(),
                );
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
        if state.syncing {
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
