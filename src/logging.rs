//! Logging to a file. Never to stdout/stderr: the TUI owns the screen.

use std::path::PathBuf;

use directories::ProjectDirs;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling;
use tracing_subscriber::EnvFilter;

/// Directory that holds the log file, if a platform data directory is available.
pub fn log_dir() -> Option<PathBuf> {
    ProjectDirs::from("", "", "wealthytui").map(|dirs| dirs.data_local_dir().join("logs"))
}

/// Initialise file logging.
///
/// Returns the worker guard; the caller must keep it alive for the lifetime of the process.
/// Returns `None` when logging could not be set up — the app still runs.
pub fn init() -> Option<WorkerGuard> {
    let dir = log_dir()?;
    // Losing the log must not stop the app.
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let appender = rolling::daily(&dir, "wealthytui.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let installed = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .try_init()
        .is_ok();
    installed.then_some(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_directory_is_under_a_data_directory() {
        if let Some(dir) = log_dir() {
            assert_eq!(
                dir.file_name(),
                Some(std::ffi::OsStr::new("logs")),
                "{}",
                dir.display()
            );
            assert!(
                dir.ancestors()
                    .any(|parent| parent.file_name() == Some(std::ffi::OsStr::new("wealthytui"))),
                "{}",
                dir.display()
            );
        }
    }
}
