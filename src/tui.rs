//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::{Action, AppState};
use crate::hit::HitRegistry;
use crate::{input, ui};

pub fn run(
    terminal: &mut DefaultTerminal,
    state: &mut AppState,
    hits: &mut HitRegistry<Action>,
) -> io::Result<()> {
    loop {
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
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
}
