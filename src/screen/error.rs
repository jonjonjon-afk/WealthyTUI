//! Typed failures for the temporary screen source.

/// Why a screen read could not produce a stash tab.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScreenError {
    #[error(
        "the game window is too small ({width}x{height}); the screen reader is calibrated for 2560x1440 at 100% UI scale"
    )]
    TooSmall { width: u32, height: u32 },
    #[error(
        "unsupported game window size {width}x{height}; the screen reader supports 2560x1440 (2K) and 3840x2160 (4K) at 100% UI scale"
    )]
    UnsupportedScale { width: u32, height: u32 },
    #[error("no supported fixed stash tab is visible (layout match {recall}%)")]
    NotVisible { recall: u8 },
    #[error(
        "the stash grid matches more than one layout about equally ({first} and {second}, {recall}%)"
    )]
    AmbiguousLayout {
        first: String,
        second: String,
        recall: u8,
    },
    #[error("the stash grid did not match any supported fixed layout")]
    LayoutMismatch,
    #[error("no stack counts could be read from the open tab")]
    NoCounts,
    #[error("the screen assets could not be loaded: {0}")]
    Assets(String),
}
