//! Typed failures for the temporary screen source.

/// Why a screen read could not produce a Currency stash.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScreenError {
    #[error(
        "the game window is too small ({width}x{height}); the screen reader is calibrated for 2560x1440 at 100% UI scale"
    )]
    TooSmall { width: u32, height: u32 },
    #[error("the Currency stash tab is not visible (layout match {recall}%)")]
    NotVisible { recall: u8 },
    #[error("the stash grid did not match the Currency layout")]
    LayoutMismatch,
    #[error("no Currency stack counts could be read")]
    NoCounts,
    #[error("the screen assets could not be loaded: {0}")]
    Assets(String),
}
