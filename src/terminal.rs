//! Terminal lifecycle: raw mode, alternate screen, mouse capture, and restoration on drop/panic.
//!
//! Ratatui installs its own panic hook that restores raw mode and the alternate screen. Mouse
//! capture is not part of that hook, so this module wraps ratatui's hook with one that disables
//! mouse capture first. [`Session`] is a drop guard for the normal exit path.

use std::io::{self, stdout};
use std::panic::{self, PanicHookInfo};
use std::sync::Once;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{EnterAlternateScreen, enable_raw_mode};

static PANIC_HOOK: Once = Once::new();

/// An initialised terminal. Dropping it restores the terminal.
pub struct Session {
    pub terminal: DefaultTerminal,
}

impl Session {
    /// Enter raw mode, the alternate screen, and enable mouse capture.
    pub fn init() -> io::Result<Self> {
        // Installs ratatui's panic hook (raw mode + alternate screen) and enters the TUI state.
        let terminal = ratatui::try_init()?;
        if let Err(error) = execute!(stdout(), EnableMouseCapture) {
            // Do not leave the terminal broken if mouse capture is unsupported.
            let _ = ratatui::try_restore();
            return Err(error);
        }
        install_panic_hook();
        tracing::debug!("terminal initialised (raw mode, alternate screen, mouse capture)");
        Ok(Self { terminal })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = execute!(stdout(), DisableMouseCapture);
        let _ = ratatui::try_restore();
        tracing::debug!("terminal restored");
    }
}

/// Leave the TUI so an interactive child process (the cookie helper) can use the terminal.
/// The panic hook and mouse capture are restored by [`resume`].
pub fn suspend(terminal: &mut DefaultTerminal) -> io::Result<()> {
    let _ = terminal;
    execute!(stdout(), DisableMouseCapture)?;
    ratatui::try_restore()
}

/// Re-enter the alternate screen/raw mode after [`suspend`].
pub fn resume(terminal: &mut DefaultTerminal) -> io::Result<()> {
    enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen)?;
    execute!(stdout(), EnableMouseCapture)?;
    terminal.clear()?;
    terminal.hide_cursor()?;
    Ok(())
}

/// Wrap ratatui's panic hook so mouse capture is disabled before its restore runs.
fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info: &PanicHookInfo<'_>| {
            let _ = execute!(stdout(), DisableMouseCapture);
            previous(info);
        }));
    });
}
