//! Lazy, bounded icon loading for the item table.
//!
//! The Kitty graphics protocol is queried once, before the alternate screen, by
//! [`IconRuntime::detect`]. Only hosts seen in the real capture are allowed and only `https` URLs are
//! fetched. No credentials are attached. Fetches, decoding, resizing and protocol encoding happen on
//! four worker threads; the UI thread only sends URLs for visible rows and renders finished
//! protocols. Failures fall back to a coloured glyph for that row.

use std::collections::{HashMap, HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Rect, Size};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Clear, Paragraph};
use ratatui_image::Image;
use ratatui_image::Resize;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::Protocol;

pub const ALLOWED_ICON_HOSTS: &[&str] = &["web.poecdn.com"];
pub const ICON_CONCURRENCY: usize = 4;
pub const MAX_IN_FLIGHT: usize = 8;
pub const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
pub const ICON_WIDTH: u16 = 2;
pub const USER_AGENT: &str = "stash-tui/0.1 (local Path of Exile wealth viewer)";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, thiserror::Error)]
pub enum IconError {
    #[error("only https icon URLs are allowed")]
    NotHttps,
    #[error("icon host is not allowlisted")]
    HostNotAllowed,
    #[error("icon is larger than {MAX_ICON_BYTES} bytes")]
    TooLarge,
    #[error("icon request failed: {0}")]
    Http(String),
    #[error("icon could not be decoded: {0}")]
    Decode(String),
    #[error("icon could not be encoded: {0}")]
    Encode(String),
    #[error("icon cache error: {0}")]
    Cache(String),
}

struct IconJob {
    url: String,
}

enum IconResult {
    Ready { url: String, protocol: Protocol },
    Failed { url: String, reason: String },
}

pub struct IconRuntime {
    show_column: bool,
    allow_images: bool,
    picker: Option<Picker>,
    protocols: HashMap<String, Protocol>,
    failed: HashSet<String>,
    loading: HashSet<String>,
    job_txs: Vec<Sender<IconJob>>,
    next_worker: usize,
    result_rx: Option<Receiver<IconResult>>,
    /// Rects where an image was rendered last frame; cleared at the start of the next frame.
    drawn: Vec<Rect>,
}

impl std::fmt::Debug for IconRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IconRuntime")
            .field("show_column", &self.show_column)
            .field("protocols", &self.protocols.len())
            .field("failed", &self.failed.len())
            .field("loading", &self.loading.len())
            .finish()
    }
}

impl Drop for IconRuntime {
    fn drop(&mut self) {
        // Closing every sender lets the workers leave their recv loops. Do not join: a worker may be
        // in a network timeout, and quitting must stay prompt.
        self.job_txs.clear();
    }
}

impl IconRuntime {
    /// No icon column: the historical text layout, used for `--no-icons` and unsupported terminals.
    pub fn disabled() -> Self {
        Self {
            show_column: false,
            allow_images: false,
            picker: None,
            protocols: HashMap::new(),
            failed: HashSet::new(),
            loading: HashSet::new(),
            job_txs: Vec::new(),
            next_worker: 0,
            result_rx: None,
            drawn: Vec::new(),
        }
    }

    /// Query the terminal once, before entering the alternate screen.
    pub fn detect(cache_dir: Option<PathBuf>) -> Self {
        if std::env::var_os("TMUX").is_some() {
            tracing::info!("tmux detected; using coloured glyphs instead of terminal images");
            return Self::disabled();
        }
        if !graphics_terminal_likely() {
            tracing::info!("terminal does not advertise graphics; using coloured glyphs");
            return Self::disabled();
        }
        match Picker::from_query_stdio() {
            Ok(picker)
                if !matches!(
                    picker.protocol_type(),
                    ProtocolType::Halfblocks // text fallback, not graphics
                ) =>
            {
                tracing::info!(
                    protocol = ?picker.protocol_type(),
                    "terminal image protocol detected"
                );
                Self::with_picker(picker, cache_dir)
            }
            Ok(picker) => {
                tracing::info!(
                    protocol = ?picker.protocol_type(),
                    "no graphics protocol; using coloured glyphs"
                );
                Self::disabled()
            }
            Err(error) => {
                tracing::warn!(error = %error, "image protocol query failed; using coloured glyphs");
                Self::disabled()
            }
        }
    }

    /// Start four loader/encoder workers with a known picker. Used by `detect` and by tests.
    pub fn with_picker(picker: Picker, cache_dir: Option<PathBuf>) -> Self {
        let (result_tx, result_rx) = channel();
        let mut job_txs = Vec::with_capacity(ICON_CONCURRENCY);
        for index in 0..ICON_CONCURRENCY {
            let (job_tx, job_rx) = channel();
            job_txs.push(job_tx);
            let worker_picker = picker.clone();
            let worker_cache = cache_dir.clone();
            let worker_results = result_tx.clone();
            std::thread::spawn(move || {
                worker_loop(index, job_rx, worker_results, worker_picker, worker_cache);
            });
        }
        Self {
            show_column: true,
            allow_images: true,
            picker: Some(picker),
            protocols: HashMap::new(),
            failed: HashSet::new(),
            loading: HashSet::new(),
            job_txs,
            next_worker: 0,
            result_rx: Some(result_rx),
            drawn: Vec::new(),
        }
    }

    /// An icon column with glyph fallback only. Tests use this; production unsupported terminals use
    /// [`Self::disabled`] to preserve the historical layout.
    pub fn glyph_column() -> Self {
        let mut runtime = Self::disabled();
        runtime.show_column = true;
        runtime
    }

    /// Preload a finished protocol. Public for tests and for future protocol caching.
    #[doc(hidden)]
    pub fn cache_protocol(&mut self, url: impl Into<String>, protocol: Protocol) {
        self.show_column = true;
        self.protocols.insert(url.into(), protocol);
    }

    pub fn show_column(&self) -> bool {
        self.show_column
    }

    pub fn protocol_type(&self) -> Option<ProtocolType> {
        self.picker.as_ref().map(Picker::protocol_type)
    }

    pub fn protocol_count(&self) -> usize {
        self.protocols.len()
    }

    pub fn drawn_rects(&self) -> &[Rect] {
        &self.drawn
    }

    pub fn loading_count(&self) -> usize {
        self.loading.len()
    }

    pub fn failed_count(&self) -> usize {
        self.failed.len()
    }

    pub fn worker_count(&self) -> usize {
        self.job_txs.len()
    }

    /// Clear last frame's image cells before drawing. This removes Kitty placeholders on scroll,
    /// resize, mode changes and when a popup hides the table.
    pub fn begin_frame(&mut self, frame: &mut Frame<'_>, allow_images: bool) {
        for rect in self.drawn.drain(..) {
            frame.render_widget(Clear, rect);
        }
        self.allow_images = allow_images;
    }

    /// Receive finished protocols. Call once per UI tick.
    pub fn poll(&mut self) {
        let Some(receiver) = &self.result_rx else {
            return;
        };
        loop {
            match receiver.try_recv() {
                Ok(IconResult::Ready { url, protocol }) => {
                    self.loading.remove(&url);
                    self.protocols.insert(url, protocol);
                }
                Ok(IconResult::Failed { url, reason }) => {
                    self.loading.remove(&url);
                    tracing::debug!(url = %url, reason = %reason, "icon fallback to glyph");
                    self.failed.insert(url);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
    }

    /// Ask the workers for icons for the rows currently on screen.
    pub fn ensure_visible<'a>(&mut self, urls: impl Iterator<Item = &'a str>) {
        if !self.show_column || self.job_txs.is_empty() {
            return;
        }
        for url in urls {
            if self.protocols.contains_key(url)
                || self.failed.contains(url)
                || self.loading.contains(url)
            {
                continue;
            }
            if self.loading.len() >= MAX_IN_FLIGHT {
                break;
            }
            if !is_allowed_icon_url(url) {
                self.failed.insert(url.to_owned());
                continue;
            }
            let worker = self.next_worker % self.job_txs.len();
            self.next_worker = self.next_worker.wrapping_add(1);
            if self.job_txs[worker]
                .send(IconJob {
                    url: url.to_owned(),
                })
                .is_ok()
            {
                self.loading.insert(url.to_owned());
            } else {
                self.failed.insert(url.to_owned());
            }
        }
    }

    /// Draw an image if ready, otherwise a coloured glyph. The caller must have cleared the area in
    /// the row text (the icon rect is not part of the text line).
    pub fn draw(&mut self, frame: &mut Frame<'_>, rect: Rect, url: Option<&str>, colour: Color) {
        let fallback = if url.is_some() { "◆" } else { "" };
        self.draw_with_fallback(frame, rect, url, colour, fallback);
    }

    /// Like [`Self::draw`], but the text fallback can be category-specific (used by the breakdown).
    /// Images still win when the terminal supports them.
    pub fn draw_with_fallback(
        &mut self,
        frame: &mut Frame<'_>,
        rect: Rect,
        url: Option<&str>,
        colour: Color,
        fallback: &str,
    ) {
        if rect.width < ICON_WIDTH || rect.height == 0 {
            return;
        }
        let rect = Rect::new(rect.x, rect.y, ICON_WIDTH, 1);
        if self.allow_images
            && let Some(url) = url
            && let Some(protocol) = self.protocols.get(url)
        {
            frame.render_widget(Image::new(protocol).allow_clipping(true), rect);
            self.drawn.push(rect);
            return;
        }
        let glyph = crate::text::pad_display(fallback, ICON_WIDTH as usize);
        frame.render_widget(
            Paragraph::new(glyph).style(Style::default().fg(colour)),
            rect,
        );
    }
}

/// A two-column glyph stand-in for a category icon. Used when images are unavailable and for
/// terminals where a real item image is not loaded yet.
pub fn category_glyph(category: &str) -> &'static str {
    let category = category.to_ascii_lowercase();
    match category.as_str() {
        "currency" => "◉",
        "fragments" => "⬡",
        "divination cards" | "divination card" => "▭",
        "essences" => "⚗",
        "delirium orbs" | "delirium orb" => "◍",
        "skill gems" | "support gems" | "uncut gems" => "◆",
        "maps" | "unique maps" => "⌗",
        "unique weapons" | "unique weapon" => "⚔",
        "unique armours" | "unique armour" => "▣",
        "unique accessories" | "unique accessory" => "◎",
        "scarabs" => "❖",
        "tablets" => "▦",
        "allflame embers" => "✹",
        "enshrouding crystals" => "◈",
        "other" => "∑",
        _ => "◇",
    }
}

/// Colour for a category icon or placeholder glyph.
pub fn category_colour(category: &str) -> Color {
    let category = category.to_ascii_lowercase();
    match category.as_str() {
        "currency" | "allflame embers" => Color::Yellow,
        "fragments" | "scarabs" | "essences" => Color::Green,
        "divination cards" | "divination card" => Color::Magenta,
        "delirium orbs" | "delirium orb" => Color::LightCyan,
        "skill gems" | "support gems" | "uncut gems" => Color::Cyan,
        "maps" | "unique maps" | "tablets" => Color::Red,
        "unique weapons" | "unique weapon" => Color::LightRed,
        "unique armours" | "unique armour" => Color::LightBlue,
        "unique accessories" | "unique accessory" => Color::LightMagenta,
        "enshrouding crystals" => Color::LightCyan,
        _ => Color::Gray,
    }
}

/// Querying the terminal reads escape-sequence replies from stdin; only do it when the environment
/// says a graphics terminal is likely. This keeps plain terminals, PTY tests and CI from blocking
/// or swallowing the first keypress.
fn graphics_terminal_likely() -> bool {
    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let program = std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    std::env::var_os("KITTY_WINDOW_ID").is_some()
        || term.contains("kitty")
        || term.contains("wezterm")
        || term.contains("ghostty")
        || term.contains("sixel")
        || program.contains("wezterm")
        || program.contains("iterm")
        || program.contains("ghostty")
}

pub fn is_allowed_icon_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    ALLOWED_ICON_HOSTS
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

fn worker_loop(
    index: usize,
    receiver: Receiver<IconJob>,
    results: Sender<IconResult>,
    picker: Picker,
    cache_dir: Option<PathBuf>,
) {
    let client = match reqwest::blocking::Client::builder()
        .timeout(TOTAL_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(USER_AGENT)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = %error, "icon HTTP client could not be built");
            return;
        }
    };
    while let Ok(job) = receiver.recv() {
        let result = fetch_bytes(&client, &job.url, cache_dir.as_deref()).and_then(|bytes| {
            let image = image::load_from_memory(&bytes)
                .map_err(|error| IconError::Decode(error.to_string()))?;
            let protocol = picker
                .new_protocol(image, Size::new(ICON_WIDTH, 1), Resize::Fit(None))
                .map_err(|error| IconError::Encode(error.to_string()))?;
            Ok(protocol)
        });
        let message = match result {
            Ok(protocol) => IconResult::Ready {
                url: job.url,
                protocol,
            },
            Err(error) => IconResult::Failed {
                url: job.url,
                reason: format!("worker {index}: {error}"),
            },
        };
        let _ = results.send(message);
    }
}

fn fetch_bytes(
    client: &reqwest::blocking::Client,
    url: &str,
    cache_dir: Option<&Path>,
) -> Result<Vec<u8>, IconError> {
    fetch_bytes_inner(client, url, cache_dir, false, ALLOWED_ICON_HOSTS)
}

fn fetch_bytes_inner(
    client: &reqwest::blocking::Client,
    url: &str,
    cache_dir: Option<&Path>,
    allow_http: bool,
    hosts: &[&str],
) -> Result<Vec<u8>, IconError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| IconError::HostNotAllowed)?;
    if (!allow_http && parsed.scheme() != "https") || !matches!(parsed.scheme(), "http" | "https") {
        return Err(IconError::NotHttps);
    }
    let Some(host) = parsed.host_str() else {
        return Err(IconError::HostNotAllowed);
    };
    if !hosts
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
    {
        return Err(IconError::HostNotAllowed);
    }
    if let Some(cache_dir) = cache_dir {
        let path = cache_path(cache_dir, url);
        if let Ok(bytes) = std::fs::read(&path)
            && !bytes.is_empty()
            && bytes.len() as u64 <= MAX_ICON_BYTES
        {
            return Ok(bytes);
        }
    }

    let response = client
        .get(url)
        .header("Accept", "image/png,image/webp,image/jpeg;q=0.8")
        .send()
        .map_err(|error| IconError::Http(error.to_string()))?;
    if !response.status().is_success() {
        return Err(IconError::Http(format!("HTTP {}", response.status())));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_ICON_BYTES)
    {
        return Err(IconError::TooLarge);
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_ICON_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| IconError::Http(error.to_string()))?;
    if bytes.len() as u64 > MAX_ICON_BYTES {
        return Err(IconError::TooLarge);
    }
    if let Some(cache_dir) = cache_dir {
        write_cache(cache_dir, url, &bytes)?;
    }
    Ok(bytes)
}

fn cache_path(cache_dir: &Path, url: &str) -> PathBuf {
    cache_dir.join(format!("{}.img", url_hash(url)))
}

fn write_cache(cache_dir: &Path, url: &str, bytes: &[u8]) -> Result<(), IconError> {
    std::fs::create_dir_all(cache_dir).map_err(|error| IconError::Cache(error.to_string()))?;
    let path = cache_path(cache_dir, url);
    let temporary = cache_dir.join(format!("{}.tmp", url_hash(url)));
    std::fs::write(&temporary, bytes).map_err(|error| IconError::Cache(error.to_string()))?;
    std::fs::rename(&temporary, &path).map_err(|error| IconError::Cache(error.to_string()))
}

/// Two independent 64-bit hashes: a cache key, not a security boundary.
pub fn url_hash(url: &str) -> String {
    let mut first = DefaultHasher::new();
    url.hash(&mut first);
    let mut second = DefaultHasher::new();
    0x9e37_79b9_7f4a_7c15u64.hash(&mut second);
    url.hash(&mut second);
    format!("{:016x}{:016x}", first.finish(), second.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn tiny_png() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(2, 1, image::Rgba([200, 30, 30, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn only_https_allowlisted_hosts_are_accepted() {
        assert!(is_allowed_icon_url(
            "https://web.poecdn.com/gen/image/x.png"
        ));
        assert!(!is_allowed_icon_url("http://web.poecdn.com/x.png"));
        assert!(!is_allowed_icon_url("https://example.com/x.png"));
        assert!(!is_allowed_icon_url("https://web.poecdn.com.evil/x.png"));
        assert!(!is_allowed_icon_url("not a url"));
    }

    #[test]
    fn category_icons_are_distinct_and_fit_the_icon_column() {
        let categories = [
            "Currency",
            "Fragments",
            "Divination cards",
            "Essences",
            "Delirium Orbs",
            "Skill Gems",
            "Maps",
            "Unique weapons",
            "Unique Armours",
            "Unique Accessories",
            "Scarabs",
            "Tablets",
        ];
        let mut seen = std::collections::BTreeSet::new();
        for category in categories {
            let glyph = category_glyph(category);
            assert!(
                crate::text::display_width(glyph) <= ICON_WIDTH as usize,
                "{category}: {glyph}"
            );
            assert!(seen.insert(glyph), "{category} shares {glyph}");
        }
        assert_eq!(
            category_glyph("Divination Cards"),
            category_glyph("divination cards")
        );
        assert_eq!(category_glyph("Other"), "∑");
    }

    #[test]
    fn category_colours_ignore_provider_capitalisation() {
        assert_eq!(
            category_colour("Unique weapons"),
            category_colour("Unique Weapons")
        );
        assert_eq!(category_colour("Divination cards"), Color::Magenta);
    }

    #[test]
    fn cache_keys_are_stable_and_distinct() {
        assert_eq!(
            url_hash("https://web.poecdn.com/a"),
            url_hash("https://web.poecdn.com/a")
        );
        assert_ne!(
            url_hash("https://web.poecdn.com/a"),
            url_hash("https://web.poecdn.com/b")
        );
    }

    #[test]
    fn the_pool_is_four_workers_and_rejects_disallowed_urls_without_fetching() {
        let mut runtime = IconRuntime::with_picker(Picker::halfblocks(), None);
        assert_eq!(runtime.worker_count(), ICON_CONCURRENCY);
        runtime.ensure_visible(
            [
                "http://web.poecdn.com/x.png",
                "https://example.com/x.png",
                "https://web.poecdn.com.evil/x.png",
            ]
            .into_iter(),
        );
        assert_eq!(runtime.failed_count(), 3);
        assert_eq!(runtime.loading_count(), 0);
        assert_eq!(runtime.protocol_count(), 0);
    }

    #[test]
    fn fetching_caches_bytes_and_sends_no_credentials() {
        use std::sync::{Arc, Mutex};
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let png = tiny_png();
        let seen_headers = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&seen_headers);
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .and(path("/icon.png"))
                    .respond_with(ResponseTemplate::new(200).set_body_bytes(png))
                    .mount(&server)
                    .await;
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            let requests = runtime.block_on(server.received_requests()).unwrap();
            let headers: Vec<String> = requests
                .iter()
                .flat_map(|request| {
                    request
                        .headers
                        .iter()
                        .map(|(name, _)| name.as_str().to_owned())
                        .collect::<Vec<_>>()
                })
                .collect();
            *seen.lock().unwrap() = headers;
        });
        let uri = ready_rx.recv().unwrap();
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .unwrap();
        let bytes = fetch_bytes_inner(
            &client,
            &format!("{uri}/icon.png"),
            Some(dir.path()),
            true,
            &["127.0.0.1"],
        )
        .unwrap();
        assert_eq!(bytes, tiny_png());
        assert!(
            fetch_bytes_inner(
                &client,
                &format!("{uri}/icon.png"),
                Some(dir.path()),
                true,
                &["127.0.0.1"],
            )
            .is_ok()
        );
        let cached = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(cached, 1, "one cached body per URL");
        let _ = stop_tx.send(());
        handle.join().unwrap();
        let headers = seen_headers.lock().unwrap();
        assert!(
            !headers
                .iter()
                .any(|name| name.eq_ignore_ascii_case("cookie"))
        );
        assert!(
            !headers
                .iter()
                .any(|name| name.eq_ignore_ascii_case("authorization"))
        );
    }
}
