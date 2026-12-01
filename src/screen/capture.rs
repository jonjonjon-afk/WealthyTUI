//! Screen capture behind a trait, so the vision code is testable without a terminal or a game.
//!
//! The real implementation uses two small system tools that are already present on the target
//! machine: `xdotool` to find the XWayland window and ImageMagick's `import` to read it with
//! `XGetImage`. No new Rust dependency is needed for this temporary source.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command;

use image::{ImageFormat, RgbImage};

/// Why a frame could not be captured.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    #[error("{0} is not installed; the screen source needs xdotool and ImageMagick's import")]
    ToolMissing(&'static str),
    #[error("no visible game window matched class {class:?} or title {title:?}")]
    NoWindow { class: String, title: String },
    #[error("the capture command failed: {0}")]
    Command(String),
    #[error("the capture could not be decoded: {0}")]
    Decode(String),
}

/// One source of game-window frames.
pub trait Capture: Send + Sync {
    fn capture(&self) -> Result<RgbImage, CaptureError>;

    /// A short label for logs/status (never a credential).
    fn label(&self) -> String;
}

/// A fixed image, used by tests and `--screen-fixture`.
#[derive(Debug, Clone)]
pub struct FixtureCapture {
    path: PathBuf,
}

impl FixtureCapture {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Capture for FixtureCapture {
    fn capture(&self) -> Result<RgbImage, CaptureError> {
        image::open(&self.path)
            .map(|image| image.to_rgb8())
            .map_err(|error| CaptureError::Decode(format!("{}: {error}", self.path.display())))
    }

    fn label(&self) -> String {
        format!("fixture:{}", self.path.display())
    }
}

/// An in-memory frame, used by unit tests.
#[derive(Debug, Clone)]
pub struct StaticCapture {
    frame: RgbImage,
}

impl StaticCapture {
    pub fn new(frame: RgbImage) -> Self {
        Self { frame }
    }
}

impl Capture for StaticCapture {
    fn capture(&self) -> Result<RgbImage, CaptureError> {
        Ok(self.frame.clone())
    }

    fn label(&self) -> String {
        "static".to_owned()
    }
}

/// The live Path of Exile 2 window under XWayland.
#[derive(Debug, Clone)]
pub struct GameWindowCapture {
    class: String,
    title: String,
}

impl Default for GameWindowCapture {
    fn default() -> Self {
        Self {
            class: "steam_app_2694490".to_owned(),
            title: "Path of Exile 2".to_owned(),
        }
    }
}

impl GameWindowCapture {
    pub fn new(class: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            title: title.into(),
        }
    }

    fn find_window(&self) -> Result<String, CaptureError> {
        let mut ids = self.search(&["--class", &self.class, "--name", &self.title]);
        if ids.is_empty() {
            ids = self.search(&["--class", &self.class]);
        }
        if ids.is_empty() {
            ids = self.search(&["--name", &self.title]);
        }
        if ids.is_empty() {
            return Err(CaptureError::NoWindow {
                class: self.class.clone(),
                title: self.title.clone(),
            });
        }
        let mut best: Option<(u64, String)> = None;
        for id in ids {
            let Some((width, height)) = self.geometry(&id) else {
                continue;
            };
            let area = u64::from(width) * u64::from(height);
            if best.as_ref().is_none_or(|(previous, _)| area > *previous) {
                best = Some((area, id));
            }
        }
        best.map(|(_, id)| id).ok_or(CaptureError::NoWindow {
            class: self.class.clone(),
            title: self.title.clone(),
        })
    }

    fn search(&self, arguments: &[&str]) -> Vec<String> {
        let output = match Command::new("xdotool")
            .arg("search")
            .arg("--onlyvisible")
            .args(arguments)
            .output()
        {
            Ok(output) => output,
            Err(error) if error.kind() == ErrorKind::NotFound => return Vec::new(),
            Err(_) => return Vec::new(),
        };
        if !output.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn geometry(&self, id: &str) -> Option<(u32, u32)> {
        let output = Command::new("xdotool")
            .args(["getwindowgeometry", "--shell", id])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut width = None;
        let mut height = None;
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("WIDTH=") {
                width = value.trim().parse().ok();
            } else if let Some(value) = line.strip_prefix("HEIGHT=") {
                height = value.trim().parse().ok();
            }
        }
        match (width, height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => Some((width, height)),
            _ => None,
        }
    }
}

impl Capture for GameWindowCapture {
    fn capture(&self) -> Result<RgbImage, CaptureError> {
        let window = self.find_window()?;
        let output = Command::new("import")
            .args(["-window", &window, "png:-"])
            .output()
            .map_err(|error| {
                if error.kind() == ErrorKind::NotFound {
                    CaptureError::ToolMissing("import")
                } else {
                    CaptureError::Command(error.to_string())
                }
            })?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(CaptureError::Command(if detail.is_empty() {
                format!("import exited with {}", output.status)
            } else {
                detail
            }));
        }
        image::load_from_memory_with_format(&output.stdout, ImageFormat::Png)
            .map(|image| image.to_rgb8())
            .map_err(|error| CaptureError::Decode(error.to_string()))
    }

    fn label(&self) -> String {
        format!("window:{}", self.title)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn static_capture_returns_the_frame() {
        let frame = RgbImage::from_pixel(2, 2, Rgb([1, 2, 3]));
        let capture = StaticCapture::new(frame.clone());
        assert_eq!(capture.capture().expect("frame"), frame);
        assert_eq!(capture.label(), "static");
    }

    #[test]
    fn fixture_capture_reads_a_png() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("frame.png");
        RgbImage::from_pixel(3, 4, Rgb([9, 8, 7]))
            .save(&path)
            .expect("save");
        let capture = FixtureCapture::new(path);
        let frame = capture.capture().expect("fixture");
        assert_eq!(frame.dimensions(), (3, 4));
        assert!(capture.label().contains("frame.png"));
    }
}
