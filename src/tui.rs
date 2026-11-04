//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::{Action, AppState};
use crate::hit::HitRegistry;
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

pub fn run(
    terminal: &mut DefaultTerminal,
    state: &mut AppState,
    hits: &mut HitRegistry<Action>,
    store: &Store,
    config: SyncConfig,
) -> io::Result<()> {
    let mut handle: Option<SyncHandle> = None;
    loop {
        load_pending_snapshot(state, store);

        if state.pending_sync && handle.is_none() {
            state.pending_sync = false;
            handle = Some(sync::start(config.clone(), crate::SystemClock.now()));
        }
        if let Some(finished) = handle.as_ref().and_then(|running| running.try_recv()) {
            if let Some(mut running) = handle.take() {
                running.cancel_and_join();
            }
            let now = crate::SystemClock.now();
            match finished {
                SyncOutcome::Success {
                    data,
                    prices,
                    partial,
                    ..
                } => {
                    let history = crate::app::History {
                        all: store
                            .points(config.request.game, &config.league)
                            .unwrap_or_default(),
                        by_tab: store
                            .tab_points(config.request.game, &config.league)
                            .unwrap_or_default(),
                    };
                    state.apply_sync_success(data, prices, history, now, partial);
                    if let Ok(size) = terminal.size() {
                        state.clamp_viewport(crate::ui::table_capacity(
                            state,
                            size.width,
                            size.height,
                        ));
                    }
                }
                SyncOutcome::Failed(error) => state.apply_sync_failure(error, now),
                SyncOutcome::Cancelled => state.syncing = false,
            }
        }

        state.now = crate::SystemClock.now();
        state.expire_status(state.now);
        if state.syncing {
            state.spinner = state.spinner.wrapping_add(1);
        }

        terminal.draw(|frame| ui::render(state, hits, frame))?;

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
