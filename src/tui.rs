//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::{Action, AppState};
use crate::hit::HitRegistry;
use crate::store::Store;
use crate::{input, ui};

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
) -> io::Result<()> {
    loop {
        load_pending_snapshot(state, store);
        terminal.draw(|frame| ui::render(state, hits, frame))?;

        // Debug-build self-test for the panic hook: the PTY e2e script sets this to prove the
        // terminal (raw mode, alternate screen, mouse capture) is restored after a panic.
        #[cfg(debug_assertions)]
        if std::env::var_os("STASH_TUI_TEST_PANIC").is_some() {
            panic!("deliberate panic: terminal restore self-test (STASH_TUI_TEST_PANIC)");
        }

        match event::read()? {
            Event::Key(key) => {
                if input::handle_key(state, key) {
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
