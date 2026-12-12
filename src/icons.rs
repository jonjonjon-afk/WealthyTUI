//! Lazy, bounded icon loading for the item table.
//!
//! The Kitty graphics protocol is queried once, before the alternate screen, by
//! [`IconRuntime::detect`]. Only hosts seen in real price data are allowed and only `https` URLs are
//! fetched: the official item CDN (`web.poecdn.com`) for PoE 1 and poe.ninja's asset host
//! (`assets.poe.ninja`) for PoE 2. No credentials are attached. Fetches, decoding, resizing and
//! protocol encoding happen on four worker threads; the UI thread only sends URLs for visible rows
//! and renders finished protocols. Failures fall back to a coloured glyph for that row.

use std::collections::{HashMap, HashSet, VecDeque, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Rect, Size};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};
use ratatui_image::Image;
use ratatui_image::Resize;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::Protocol;

pub const ALLOWED_ICON_HOSTS: &[&str] = &["web.poecdn.com", "assets.poe.ninja"];
pub const ICON_CONCURRENCY: usize = 4;
pub const MAX_IN_FLIGHT: usize = 8;
pub const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
/// Width of the one-row table icon. Breakdown icons scale this by their row height.
pub const ICON_WIDTH: u16 = 2;
pub const USER_AGENT: &str = "wealthytui/0.1 (local Path of Exile wealth viewer)";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(8);

/// Cells reserved for one icon. Images are encoded per size, so the table's 2×1 icon and the
/// Breakdown's larger icons can coexist in the same runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IconSize {
    pub width: u16,
    pub height: u16,
}

impl IconSize {
    pub const fn new(width: u16, height: u16) -> Self {
        Self { width, height }
    }

    /// The default one-row icon: two columns, one row.
    pub const fn row() -> Self {
        Self::new(ICON_WIDTH, 1)
    }

    /// A height-scaled icon that keeps the terminal's roughly 2:1 cell aspect.
    pub const fn scaled(height: u16) -> Self {
        Self::new(ICON_WIDTH * height, height)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct IconKey {
    url: String,
    width: u16,
    height: u16,
}

impl IconKey {
    fn new(url: &str, size: IconSize) -> Self {
        Self {
            url: url.to_owned(),
            width: size.width,
            height: size.height,
        }
    }
}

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
    key: IconKey,
}

enum IconResult {
    Ready { key: IconKey, protocol: Protocol },
    Failed { key: IconKey, reason: String },
}

pub struct IconRuntime {
    show_column: bool,
    allow_images: bool,
    picker: Option<Picker>,
    protocols: HashMap<IconKey, Protocol>,
    failed: HashSet<IconKey>,
    loading: HashSet<IconKey>,
    job_txs: Vec<Sender<IconJob>>,
    next_worker: usize,
    result_rx: Option<Receiver<IconResult>>,
    /// Rects where an image was rendered last frame; cleared at the start of the next frame.
    drawn: Vec<Rect>,
    /// Popups covering part of the screen. Icons under them fall back to glyphs so an image is
    /// never painted over a popup's text.
    blocked: Vec<Rect>,
    /// Raw-byte cache location, used to decide whether a start-up prefetch still has work.
    cache_dir: Option<PathBuf>,
    /// URLs waiting for a worker. Visible icons jump the queue via `ensure_visible_sized`.
    prefetch_queue: VecDeque<IconKey>,
    prefetch_queued: HashSet<IconKey>,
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
            blocked: Vec::new(),
            cache_dir: None,
            prefetch_queue: VecDeque::new(),
            prefetch_queued: HashSet::new(),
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
            blocked: Vec::new(),
            cache_dir,
            prefetch_queue: VecDeque::new(),
            prefetch_queued: HashSet::new(),
        }
    }

    /// An icon column with glyph fallback only. Tests use this; production unsupported terminals use
    /// [`Self::disabled`] to preserve the historical layout.
    pub fn glyph_column() -> Self {
        let mut runtime = Self::disabled();
        runtime.show_column = true;
        runtime
    }

    /// Preload a finished one-row protocol. Public for tests and for future protocol caching.
    #[doc(hidden)]
    pub fn cache_protocol(&mut self, url: impl Into<String>, protocol: Protocol) {
        self.cache_protocol_sized(url, IconSize::row(), protocol);
    }

    /// Preload a finished protocol for an explicit icon size.
    #[doc(hidden)]
    pub fn cache_protocol_sized(
        &mut self,
        url: impl Into<String>,
        size: IconSize,
        protocol: Protocol,
    ) {
        self.show_column = true;
        let url: String = url.into();
        self.protocols.insert(IconKey::new(&url, size), protocol);
    }

    pub fn show_column(&self) -> bool {
        self.show_column
    }

    /// Whether this runtime can actually paint images. `glyph_column` and `disabled` return false,
    /// even though `show_column` is true for the former.
    pub fn images_available(&self) -> bool {
        self.allow_images && self.picker.is_some()
    }

    /// Whether a protocol has already been encoded for `key` at `size`.
    pub fn has_protocol(&self, key: &str, size: IconSize) -> bool {
        self.protocols.contains_key(&IconKey::new(key, size))
    }

    /// Register a locally composed image (for example vendored socket art) for a cell size.
    ///
    /// This runs on the calling thread and is meant for small, precomputed art before the popup is
    /// first drawn. It returns `false` when the terminal cannot draw images or encoding failed.
    pub fn register_image(
        &mut self,
        key: impl Into<String>,
        image: image::DynamicImage,
        size: IconSize,
    ) -> bool {
        let Some(picker) = self.picker.as_ref() else {
            return false;
        };
        let key = IconKey::new(&key.into(), size);
        if self.protocols.contains_key(&key) {
            return true;
        }
        match picker.new_protocol(image, Size::new(size.width, size.height), Resize::Fit(None)) {
            Ok(protocol) => {
                self.protocols.insert(key, protocol);
                true
            }
            Err(error) => {
                tracing::warn!(error = %error, url = %key.url, "local icon could not be encoded");
                self.failed.insert(key);
                false
            }
        }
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
    pub fn begin_frame(&mut self, frame: &mut Frame<'_>, blocked: &[Rect]) {
        for rect in self.drawn.drain(..) {
            frame.render_widget(Clear, rect);
        }
        self.blocked.clear();
        self.blocked.extend_from_slice(blocked);
    }

    /// Receive finished protocols. Call once per UI tick.
    pub fn poll(&mut self) {
        let Some(receiver) = &self.result_rx else {
            return;
        };
        loop {
            match receiver.try_recv() {
                Ok(IconResult::Ready { key, protocol }) => {
                    self.loading.remove(&key);
                    self.protocols.insert(key, protocol);
                }
                Ok(IconResult::Failed { key, reason }) => {
                    self.loading.remove(&key);
                    tracing::debug!(url = %key.url, reason = %reason, "icon fallback to glyph");
                    self.failed.insert(key);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        self.pump_prefetch();
    }

    /// Ask the workers for one-row icons for the rows currently on screen.
    pub fn ensure_visible<'a>(&mut self, urls: impl Iterator<Item = &'a str>) {
        self.ensure_visible_sized(urls, IconSize::row());
    }

    /// Ask the workers for icons of a specific size. The protocol cache is keyed by URL and size,
    /// so a large Breakdown icon does not evict the table's one-row icon for the same URL.
    pub fn ensure_visible_sized<'a>(
        &mut self,
        urls: impl Iterator<Item = &'a str>,
        size: IconSize,
    ) {
        if !self.show_column || self.job_txs.is_empty() {
            return;
        }
        for url in urls {
            let key = IconKey::new(url, size);
            if self.protocols.contains_key(&key)
                || self.failed.contains(&key)
                || self.loading.contains(&key)
            {
                continue;
            }
            if self.loading.len() >= MAX_IN_FLIGHT {
                break;
            }
            if !is_allowed_icon_url(url) {
                self.failed.insert(key);
                continue;
            }
            self.dispatch(key);
        }
    }

    /// Send one already-validated icon to a worker and remember whether it is in flight.
    fn dispatch(&mut self, key: IconKey) {
        let worker = self.next_worker % self.job_txs.len();
        self.next_worker = self.next_worker.wrapping_add(1);
        if self.job_txs[worker]
            .send(IconJob { key: key.clone() })
            .is_ok()
        {
            self.loading.insert(key);
        } else {
            self.failed.insert(key);
        }
    }

    /// Queue icons that are not in the raw-byte cache yet. Used at start-up to fill the cache
    /// before the regex popup opens; already-cached URLs are skipped, so later launches do no
    /// background work.
    pub fn prefetch<'a>(&mut self, urls: impl Iterator<Item = &'a str>, size: IconSize) {
        let Some(cache_dir) = self.cache_dir.clone() else {
            return;
        };
        if !self.show_column || self.job_txs.is_empty() {
            return;
        }
        for url in urls {
            if !is_allowed_icon_url(url) {
                continue;
            }
            if cache_path(&cache_dir, url).exists() {
                continue;
            }
            let key = IconKey::new(url, size);
            if self.protocols.contains_key(&key)
                || self.failed.contains(&key)
                || self.loading.contains(&key)
                || self.prefetch_queued.contains(&key)
            {
                continue;
            }
            self.prefetch_queued.insert(key.clone());
            self.prefetch_queue.push_back(key);
        }
        self.pump_prefetch();
    }

    fn pump_prefetch(&mut self) {
        const PREFETCH_IN_FLIGHT: usize = 4;
        if !self.show_column || self.job_txs.is_empty() {
            return;
        }
        while self.loading.len() < PREFETCH_IN_FLIGHT {
            let Some(key) = self.prefetch_queue.pop_front() else {
                break;
            };
            self.prefetch_queued.remove(&key);
            if self.protocols.contains_key(&key)
                || self.failed.contains(&key)
                || self.loading.contains(&key)
            {
                continue;
            }
            if !is_allowed_icon_url(&key.url) {
                self.failed.insert(key);
                continue;
            }
            self.dispatch(key);
        }
    }

    /// Draw an image if ready, otherwise a coloured glyph. The caller must have cleared the area in
    /// the row text (the icon rect is not part of the text line).
    pub fn draw(&mut self, frame: &mut Frame<'_>, rect: Rect, url: Option<&str>, colour: Color) {
        let fallback = if url.is_some() { "◆" } else { "" };
        self.draw_sized(frame, rect, url, colour, fallback, IconSize::row());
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
        self.draw_sized(frame, rect, url, colour, fallback, IconSize::row());
    }

    /// Draw a multi-cell icon. Images must have been encoded for `size`; otherwise a block-art
    /// fallback fills the same area.
    pub fn draw_sized(
        &mut self,
        frame: &mut Frame<'_>,
        rect: Rect,
        url: Option<&str>,
        colour: Color,
        fallback: &str,
        size: IconSize,
    ) {
        self.draw_sized_inner(
            frame,
            rect,
            IconPaint {
                url,
                colour,
                fallback,
                size,
                force: false,
            },
        );
    }

    /// Draw inside a popup: the regex builder is itself an image host, so its own icons must
    /// ignore the popup block that keeps table images behind popup text.
    pub fn draw_sized_forced(
        &mut self,
        frame: &mut Frame<'_>,
        rect: Rect,
        url: Option<&str>,
        colour: Color,
        fallback: &str,
        size: IconSize,
    ) {
        self.draw_sized_inner(
            frame,
            rect,
            IconPaint {
                url,
                colour,
                fallback,
                size,
                force: true,
            },
        );
    }

    fn draw_sized_inner(&mut self, frame: &mut Frame<'_>, rect: Rect, paint: IconPaint<'_>) {
        let IconPaint {
            url,
            colour,
            fallback,
            size,
            force,
        } = paint;
        if size.width == 0
            || size.height == 0
            || rect.width < size.width
            || rect.height < size.height
        {
            return;
        }
        let rect = Rect::new(rect.x, rect.y, size.width, size.height);
        let blocked = self.blocked.iter().any(|popup| overlaps(*popup, rect));
        if self.allow_images
            && (force || !blocked)
            && let Some(url) = url
            && let Some(protocol) = self.protocols.get(&IconKey::new(url, size))
        {
            frame.render_widget(Image::new(protocol).allow_clipping(true), rect);
            self.drawn.push(rect);
            return;
        }
        frame.render_widget(
            Paragraph::new(glyph_lines(fallback, size)).style(Style::default().fg(colour)),
            rect,
        );
    }
}

struct IconPaint<'a> {
    url: Option<&'a str>,
    colour: Color,
    fallback: &'a str,
    size: IconSize,
    force: bool,
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x.saturating_add(b.width)
        && b.x < a.x.saturating_add(a.width)
        && a.y < b.y.saturating_add(b.height)
        && b.y < a.y.saturating_add(a.height)
}

fn glyph_lines(text: &str, size: IconSize) -> Vec<Line<'static>> {
    if size.height <= 1 {
        return vec![Line::from(crate::text::pad_display(
            text,
            size.width as usize,
        ))];
    }
    if size.width < 4 {
        let mut lines = vec![Line::from(""); size.height as usize];
        let middle = size.height as usize / 2;
        lines[middle] = Line::from(centre_line(text, size.width as usize));
        return lines;
    }
    let inner = size.width as usize - 2;
    let top = format!("╭{}╮", "─".repeat(inner));
    let middle = format!("│{}│", centre_line(text, inner));
    let mut lines = Vec::with_capacity(size.height as usize);
    lines.push(Line::from(top));
    if size.height == 2 {
        lines.push(Line::from(middle));
    } else {
        for _ in 1..size.height.saturating_sub(1) {
            lines.push(Line::from(middle.clone()));
        }
        lines.push(Line::from(format!("╰{}╯", "─".repeat(inner))));
    }
    lines
}

fn centre_line(text: &str, width: usize) -> String {
    let width = width.max(1);
    let text = crate::text::truncate_display(text, width);
    let used = crate::text::display_width(&text);
    let left = width.saturating_sub(used) / 2;
    let right = width.saturating_sub(used + left);
    format!("{}{}{}", " ".repeat(left), text, " ".repeat(right))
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
        let result = fetch_bytes(&client, &job.key.url, cache_dir.as_deref()).and_then(|bytes| {
            let image = image::load_from_memory(&bytes)
                .map_err(|error| IconError::Decode(error.to_string()))?;
            let image = merge_gem_icon(&job.key.url, image);
            let protocol = picker
                .new_protocol(
                    image,
                    Size::new(job.key.width, job.key.height),
                    Resize::Fit(None),
                )
                .map_err(|error| IconError::Encode(error.to_string()))?;
            Ok(protocol)
        });
        let message = match result {
            Ok(protocol) => IconResult::Ready {
                key: job.key,
                protocol,
            },
            Err(error) => IconResult::Failed {
                key: job.key,
                reason: format!("worker {index}: {error}"),
            },
        };
        let _ = results.send(message);
    }
}

/// Active skill-gem art on the official CDN is a 3:1 composite: the skill art on the left and the
/// gem orb on the right. The in-game icon is the skill art layered over the orb. Support-gem art is
/// already square. Merge the two outer tiles so each gem gets its own icon instead of the generic
/// red/blue/green orb.
fn merge_gem_icon(url: &str, image: image::DynamicImage) -> image::DynamicImage {
    if !url.contains("/2DItems/Gems/") {
        return image;
    }
    let (width, height) = (image.width(), image.height());
    if height == 0 || width != height.saturating_mul(3) {
        return image;
    }
    let skill = image.crop_imm(0, 0, height, height).to_rgba8();
    let orb = image.crop_imm(height * 2, 0, height, height).to_rgba8();
    let mut merged = orb;
    image::imageops::overlay(&mut merged, &skill, 0, 0);
    image::DynamicImage::ImageRgba8(merged)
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
        assert!(is_allowed_icon_url(
            "https://web.poecdn.com/image/Art/2DItems/Gems/Cleave.png"
        ));
        assert!(is_allowed_icon_url(
            "https://assets.poe.ninja/poe2/items/stackablecurrency/currencyrerollrare.webp"
        ));
        assert!(!is_allowed_icon_url("http://web.poecdn.com/x.png"));
        assert!(!is_allowed_icon_url("https://example.com/x.png"));
        assert!(!is_allowed_icon_url("https://web.poecdn.com.evil/x.png"));
        assert!(!is_allowed_icon_url("https://assets.poe.ninja.evil/x.webp"));
        assert!(!is_allowed_icon_url("not a url"));
    }

    #[test]
    #[ignore = "live network; run with make live-smoke"]
    fn real_poe2_ninja_icon_downloads_and_decodes() {
        let client = reqwest::blocking::Client::builder()
            .timeout(TOTAL_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .unwrap();
        let url = "https://assets.poe.ninja/poe2/items/stackablecurrency/currencyrerollrare.webp";
        let bytes = fetch_bytes(&client, url, None).unwrap();
        let image = image::load_from_memory(&bytes).expect("decode webp");
        assert!(image.width() > 0 && image.height() > 0);
    }

    #[test]
    #[ignore = "live network; run with make live-smoke"]
    fn real_official_gem_icon_downloads() {
        let client = reqwest::blocking::Client::builder()
            .timeout(TOTAL_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .unwrap();
        let url = "https://web.poecdn.com/image/Art/2DItems/Gems/Cleave.png";
        let bytes = fetch_bytes(&client, url, None).unwrap();
        assert!(bytes.len() > 100);
        assert!(bytes.starts_with(b"\x89PNG"), "expected a PNG image");
        let image = image::load_from_memory(&bytes).unwrap();
        assert_eq!((image.width(), image.height()), (234, 78));
        let merged = merge_gem_icon(url, image);
        assert_eq!((merged.width(), merged.height()), (78, 78));
    }

    #[test]
    fn active_gem_composites_merge_skill_art_over_the_orb() {
        let mut wide = image::RgbaImage::new(234, 78);
        wide.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        wide.put_pixel(233, 0, image::Rgba([0, 0, 255, 255]));
        let merged = merge_gem_icon(
            "https://web.poecdn.com/image/Art/2DItems/Gems/Cleave.png",
            image::DynamicImage::ImageRgba8(wide),
        );
        assert_eq!((merged.width(), merged.height()), (78, 78));
        let pixels = merged.to_rgba8();
        assert_eq!(pixels.get_pixel(0, 0), &image::Rgba([255, 0, 0, 255]));
        assert_eq!(pixels.get_pixel(77, 0), &image::Rgba([0, 0, 255, 255]));

        let square = image::DynamicImage::ImageRgba8(image::RgbaImage::new(78, 78));
        let same = merge_gem_icon(
            "https://web.poecdn.com/image/Art/2DItems/Gems/Support/DivineSentinelSupport.png",
            square,
        );
        assert_eq!((same.width(), same.height()), (78, 78));
    }

    #[test]
    fn prefetch_skips_urls_already_in_the_byte_cache() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://web.poecdn.com/image/Art/2DItems/Gems/Cleave.png";
        std::fs::create_dir_all(dir.path()).unwrap();
        std::fs::write(cache_path(dir.path(), url), b"cached").unwrap();
        let mut runtime =
            IconRuntime::with_picker(Picker::halfblocks(), Some(dir.path().to_path_buf()));
        runtime.prefetch(std::iter::once(url), IconSize::row());
        assert!(runtime.prefetch_queue.is_empty());
        assert!(runtime.loading.is_empty());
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
    fn large_glyph_fallbacks_fill_the_whole_icon_area() {
        let size = IconSize::scaled(3);
        assert_eq!(size.width, 6);
        assert_eq!(size.height, 3);
        let lines = glyph_lines("◉", size);
        assert_eq!(lines.len(), 3);
        let text = |line: &Line<'_>| -> String {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        };
        for line in &lines {
            assert_eq!(crate::text::display_width(&text(line)), 6);
        }
        assert!(text(&lines[1]).contains('◉'));
    }

    #[test]
    fn protocols_are_cached_per_icon_size() {
        let image = image::RgbaImage::from_pixel(2, 1, image::Rgba([200, 30, 30, 255]));
        let protocol_for = |size: IconSize| {
            Picker::halfblocks()
                .new_protocol(
                    image::DynamicImage::ImageRgba8(image.clone()),
                    Size::new(size.width, size.height),
                    Resize::Fit(None),
                )
                .expect("protocol")
        };
        let url = "https://web.poecdn.com/size-test.png";
        let mut runtime = IconRuntime::with_picker(Picker::halfblocks(), None);
        runtime.cache_protocol(url, protocol_for(IconSize::row()));
        runtime.cache_protocol_sized(url, IconSize::scaled(3), protocol_for(IconSize::scaled(3)));
        assert_eq!(runtime.protocol_count(), 2);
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
    fn a_popup_blocks_images_only_where_it_overlaps() {
        assert!(overlaps(
            ratatui::layout::Rect::new(0, 0, 10, 10),
            ratatui::layout::Rect::new(5, 5, 10, 10)
        ));
        assert!(!overlaps(
            ratatui::layout::Rect::new(0, 0, 10, 10),
            ratatui::layout::Rect::new(10, 0, 5, 5)
        ));
    }

    #[test]
    fn a_blocked_icon_falls_back_to_its_glyph() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let picker = Picker::halfblocks();
        let protocol = picker
            .new_protocol(
                image::DynamicImage::new_rgba8(2, 2),
                Size::new(2, 1),
                Resize::Fit(None),
            )
            .expect("tiny protocol");
        let url = "https://web.poecdn.com/blocked.png";
        let size = IconSize::new(2, 1);
        let mut runtime = IconRuntime::with_picker(picker, None);
        runtime.cache_protocol_sized(url, size, protocol);

        let backend = TestBackend::new(20, 5);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                runtime.begin_frame(frame, &[ratatui::layout::Rect::new(0, 0, 10, 5)]);
                runtime.draw_sized(
                    frame,
                    ratatui::layout::Rect::new(1, 1, 2, 1),
                    Some(url),
                    Color::White,
                    "X",
                    size,
                );
            })
            .unwrap();
        assert!(runtime.drawn_rects().is_empty(), "image under the popup");

        terminal
            .draw(|frame| {
                runtime.begin_frame(frame, &[]);
                runtime.draw_sized(
                    frame,
                    ratatui::layout::Rect::new(1, 1, 2, 1),
                    Some(url),
                    Color::White,
                    "X",
                    size,
                );
            })
            .unwrap();
        assert_eq!(runtime.drawn_rects().len(), 1, "image outside the popup");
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
