//! TUI event loop. Milestone 3 only draws and quits; Milestone 4 adds `update`.

use std::io;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

use crate::app::{Action, AppState};
use crate::hit::HitRegistry;
use crate::ui;

pub fn run(
    terminal: &mut DefaultTerminal,
    state: &AppState,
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
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                let quit = matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
                    || (key.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(key.code, KeyCode::Char('c')));
                if quit {
                    return Ok(());
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
}
