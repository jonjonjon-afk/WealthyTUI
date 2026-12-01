//! Background sync engine, throttles and data-integrity guards.
//!
//! The UI never blocks: [`start`] runs a worker thread and reports a [`SyncOutcome`] over a channel.
//! A failed, empty or suspicious result writes no snapshot; partial results carry stale tabs forward.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::clock::{Clock, SystemClock};
use crate::errors::SyncError;
use crate::model::{
    Game, PriceData, Snapshot, SnapshotPoint, Source, StashData, StashTab, Timestamp,
};
use crate::providers::{LoadRequest, ScreenConfig, for_source};
use crate::store::Store;

pub const READ_THROTTLE: Duration = Duration::from_secs(10);
pub const REAL_SYNC_THROTTLE: Duration = Duration::from_secs(300);
pub const STATUS_MESSAGE_TTL: Duration = Duration::from_secs(8);
pub const BACKOFF_BASE: Duration = Duration::from_secs(5);
pub const BACKOFF_MAX: Duration = Duration::from_secs(300);
pub const TICK: Duration = Duration::from_millis(100);
pub const SUSPICIOUS_DROP_FRACTION: f64 = 0.90;
/// A second sync confirms a held suspicious result when its total is within this fraction.
pub const SUSPICIOUS_CONFIRM_TOLERANCE: f64 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Auth,
    RateLimit,
    Timeout,
    Malformed,
    Partial,
    Empty,
}

#[derive(Debug, Clone)]
pub struct SyncConfig {
    pub source: Source,
    pub request: LoadRequest,
    pub database: PathBuf,
    pub league: String,
    pub fault: Option<Fault>,
    pub delay: Duration,
    pub mock_rate: Option<f64>,
    pub mock_items: usize,
    /// Total of a held suspicious result. A matching next sync confirms and writes it.
    pub confirm_total: Option<f64>,
    pub allow_sync_post: bool,
    /// Minimum stack value in chaos. Items below it are dropped after pricing on every source.
    pub price_threshold: Option<f64>,
    /// Stash data already read by the Zen login validation. When present, the worker skips the
    /// `/stash` request and uses this data, so login + first sync stay within one read.
    pub preloaded_stash: Option<StashData>,
    /// Shared with the worker; used to interrupt a long site-sync wait.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Official GGG OAuth source configuration. Ignored by the other sources.
    pub ggg: crate::providers::GggConfig,
    /// Optional folder with tablet.json/waystone.json for a fully offline regex builder.
    pub regex_data: Option<std::path::PathBuf>,
    /// Capture settings for the temporary screen source.
    pub screen: ScreenConfig,
}

#[derive(Debug)]
pub enum SyncOutcome {
    Success {
        snapshot_id: i64,
        league: String,
        data: StashData,
        prices: PriceData,
        /// Present when the snapshot was written with carried-forward stale tabs.
        partial: Option<SyncError>,
        /// True when a held suspicious result was confirmed by this second sync.
        suspicious_confirmed: bool,
        provider_warning: Option<String>,
    },
    /// Wealthy Exile's `lastSynced` is not newer than the stored snapshot. No row is written.
    NoNewData {
        snapshot_id: i64,
        league: String,
        data: StashData,
        prices: PriceData,
        taken_at: Timestamp,
        provider_warning: Option<String>,
    },
    /// Held in memory only. Never written until confirmed or manually accepted.
    Suspicious {
        league: String,
        data: StashData,
        prices: PriceData,
        total_chaos: f64,
        previous_total_chaos: f64,
        taken_at: Timestamp,
        provider_warning: Option<String>,
    },
    Failed(SyncError),
    Cancelled,
}

pub fn within_confirm_tolerance(first: f64, second: f64) -> bool {
    if first == 0.0 || second == 0.0 {
        return first == second;
    }
    ((first - second).abs() / first.abs().max(second.abs())) <= SUSPICIOUS_CONFIRM_TOLERANCE
}

/// Per-process sync throttles. All times are injected (no wall-clock reads here).
#[derive(Debug, Clone, Default)]
pub struct SyncThrottle {
    last_read: Option<Timestamp>,
    last_post: Option<Timestamp>,
    retry_at: Option<Timestamp>,
    backoff_step: u32,
}

impl SyncThrottle {
    pub fn check_read(&self, now: Timestamp) -> Result<(), SyncError> {
        let mut blocked_until = self
            .last_read
            .map(|last| last + READ_THROTTLE.as_millis() as i64);
        if let Some(retry) = self.retry_at {
            blocked_until = Some(blocked_until.map_or(retry, |current| current.max(retry)));
        }
        if let Some(until) = blocked_until
            && now < until
        {
            return Err(SyncError::ThrottledLocal {
                wait: wait_seconds(until - now),
            });
        }
        Ok(())
    }

    pub fn check_post(&self, now: Timestamp) -> Result<(), SyncError> {
        if let Some(last) = self.last_post
            && now < last + REAL_SYNC_THROTTLE.as_millis() as i64
        {
            return Err(SyncError::ThrottledLocal {
                wait: wait_seconds(last + REAL_SYNC_THROTTLE.as_millis() as i64 - now),
            });
        }
        Ok(())
    }

    pub fn record_success(&mut self, now: Timestamp) {
        self.last_read = Some(now);
        self.retry_at = None;
        self.backoff_step = 0;
    }

    pub fn record_post(&mut self, now: Timestamp) {
        self.last_post = Some(now);
    }

    /// Record an attempted read that failed; it still counts towards the read throttle.
    pub fn record_attempt(&mut self, now: Timestamp) {
        self.last_read = Some(now);
    }

    /// Backoff for rate limits/5xx; auth and malformed results are never retried automatically.
    pub fn record_error(&mut self, error: &SyncError, now: Timestamp) {
        match error {
            SyncError::RateLimited { retry_after } => {
                self.retry_at = Some(now + i64::try_from(*retry_after).unwrap_or(60) * 1_000);
            }
            SyncError::Server(_) | SyncError::Market(_) | SyncError::ApiServer(_) => {
                let factor = 1u64 << self.backoff_step.min(6);
                let delay = (BACKOFF_BASE * factor as u32).min(BACKOFF_MAX);
                self.retry_at = Some(now + delay.as_millis() as i64);
                self.backoff_step = self.backoff_step.saturating_add(1);
            }
            SyncError::AuthExpired
            | SyncError::Timeout
            | SyncError::Malformed(_)
            | SyncError::Forbidden(_)
            | SyncError::NoTrackedTabs
            | SyncError::Empty
            | SyncError::PartialTabs { .. }
            | SyncError::Unavailable
            | SyncError::UnavailableDetail(_)
            | SyncError::ThrottledLocal { .. }
            | SyncError::Suspicious => {}
        }
    }

    pub fn next_read_in(&self, now: Timestamp) -> Option<u64> {
        let mut until = self
            .last_read
            .map(|last| last + READ_THROTTLE.as_millis() as i64);
        if let Some(retry) = self.retry_at {
            until = Some(until.map_or(retry, |current| current.max(retry)));
        }
        until
            .map(|value| wait_seconds(value - now))
            .filter(|wait| *wait > 0)
    }

    pub fn last_read(&self) -> Option<Timestamp> {
        self.last_read
    }
}

fn wait_seconds(delta_ms: i64) -> u64 {
    if delta_ms <= 0 {
        0
    } else {
        (delta_ms as u64).div_ceil(1_000)
    }
}

/// A total below 10 % of the previous snapshot is treated as a broken result, not wealth loss.
pub fn is_suspicious(previous_total_chaos: f64, new_total_chaos: f64) -> bool {
    previous_total_chaos > 0.0
        && (new_total_chaos <= 0.0
            || new_total_chaos < previous_total_chaos * (1.0 - SUSPICIOUS_DROP_FRACTION))
}

/// Carry failed tabs' items forward from the previous snapshot and mark them stale.
pub fn carry_forward(
    previous: Option<&Snapshot>,
    fresh: StashData,
    failed_tabs: &[String],
) -> StashData {
    let failed: std::collections::BTreeSet<&str> = failed_tabs.iter().map(String::as_str).collect();
    let mut items: Vec<_> = fresh
        .items
        .into_iter()
        .filter(|item| !failed.contains(item.tab.as_str()))
        .collect();
    let mut tabs: Vec<StashTab> = fresh
        .tabs
        .into_iter()
        .map(|mut tab| {
            if failed.contains(tab.name.as_str()) {
                tab.stale = true;
            }
            tab
        })
        .collect();
    if let Some(previous) = previous {
        for item in &previous.items {
            if failed.contains(item.tab.as_str()) {
                items.push(item.clone());
            }
        }
        for tab in &previous.tabs {
            if failed.contains(tab.name.as_str())
                && !tabs.iter().any(|current| current.name == tab.name)
            {
                let mut stale = tab.clone();
                stale.stale = true;
                tabs.push(stale);
            }
        }
    }
    StashData {
        items,
        tabs,
        synced_at: fresh.synced_at,
        read_at: fresh.read_at,
        league: None,
    }
}

fn total_chaos(data: &StashData) -> f64 {
    data.items.iter().map(|item| item.total_chaos()).sum()
}

pub fn apply_prices(data: &mut StashData, prices: &PriceData) {
    for item in &mut data.items {
        let direct = crate::providers::poeninja::normalise(&item.name);
        let base = item.name.split(" - ").next().unwrap_or(&item.name);
        let found = prices.prices.get(&direct).or_else(|| {
            prices
                .prices
                .get(&crate::providers::poeninja::normalise(base))
        });
        if let Some(price) = found
            && *price > 0.0
        {
            item.unit_price_chaos = *price;
        }
        if item.icon_url.is_none()
            && let Some(reference) = prices.history_for(&item.name)
        {
            item.icon_url = reference.icon_url.clone();
        }
    }
}

/// Drop items whose whole stack is worth less than `threshold` chaos.
///
/// The official API has no site-side threshold: every item is returned. Applying the user's
/// threshold here gives the same effect as the old `priceThresholdPerStack` without relying on
/// Wealthy Exile, and it also works for the mock and fixture sources. Returns how many rows were
/// removed. Tab item counts are updated so the stored snapshot stays internally consistent.
pub fn apply_threshold(data: &mut StashData, threshold: f64) -> usize {
    if !threshold.is_finite() || threshold <= 0.0 {
        return 0;
    }
    let before = data.items.len();
    data.items.retain(|item| item.total_chaos() >= threshold);
    let removed = before - data.items.len();
    if removed > 0 {
        for tab in &mut data.tabs {
            tab.item_count = data
                .items
                .iter()
                .filter(|item| item.tab == tab.name)
                .count() as u64;
        }
    }
    removed
}

/// Write a snapshot in one transaction. Shared by the worker and manual acceptance.
///
/// `taken_at` is the observation time: Wealthy Exile's `lastSynced` for the live source, the read
/// time for mock/poe1 fixture data.
/// Optional flags for one snapshot write.
#[derive(Debug, Clone, Copy, Default)]
pub struct SnapshotExtras<'a> {
    /// Some tabs were carried forward stale, or a count was unreadable.
    pub partial: bool,
    /// Tabs first sighted in this snapshot; their holdings are a baseline, not a gain.
    pub baseline_tabs: &'a [String],
}

pub fn write_snapshot(
    store: &mut Store,
    data: &StashData,
    prices: &PriceData,
    taken_at: Timestamp,
    game: Game,
    league: &str,
    extras: SnapshotExtras<'_>,
) -> Result<i64, crate::store::StoreError> {
    let id = store.save_snapshot(&Snapshot {
        id: None,
        taken_at,
        game,
        league: league.to_owned(),
        divine_rate_chaos: prices.chaos_per_divine,
        items: data.items.clone(),
        tabs: data.tabs.clone(),
        partial: extras.partial,
    })?;
    if !extras.baseline_tabs.is_empty()
        && let Err(error) = store.save_baseline_tabs(id, extras.baseline_tabs)
    {
        tracing::warn!(%error, "could not store screen baseline tabs");
    }
    // Metadata only; a failure here must not invalidate a written snapshot.
    if let Err(error) = store.replace_price_history_refs(game, league, &prices.history) {
        tracing::warn!(%error, "could not store price-history metadata");
    }
    Ok(id)
}

/// What happened when an observation was offered to the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotWrite {
    Written(i64),
    /// The observation is not newer than the stored snapshot; nothing was written.
    AlreadyCurrent(i64),
}

/// Write only when `taken_at` is strictly newer than the latest stored snapshot.
pub fn write_snapshot_if_new(
    store: &mut Store,
    data: &StashData,
    prices: &PriceData,
    taken_at: Timestamp,
    game: Game,
    league: &str,
    partial: bool,
) -> Result<SnapshotWrite, crate::store::StoreError> {
    if let Some(latest) = store.latest_point(game, league)?
        && taken_at <= latest.taken_at
    {
        if let Err(error) = store.replace_price_history_refs(game, league, &prices.history) {
            tracing::warn!(%error, "could not store price-history metadata");
        }
        return Ok(SnapshotWrite::AlreadyCurrent(latest.id));
    }
    write_snapshot(
        store,
        data,
        prices,
        taken_at,
        game,
        league,
        SnapshotExtras {
            partial,
            baseline_tabs: &[],
        },
    )
    .map(SnapshotWrite::Written)
}

/// `--league` wins, then the league the stash provider reports, then the game default.
pub fn effective_league(requested: Option<&str>, reported: Option<&str>, fallback: &str) -> String {
    requested.or(reported).unwrap_or(fallback).to_owned()
}

/// Wealthy Exile observations are stamped with its own `lastSynced`; other sources read now.
fn observation_time(provider_name: &str, data: &StashData, now: Timestamp) -> Timestamp {
    if provider_name == "wealthy-exile" {
        data.synced_at
    } else {
        now
    }
}

/// The merged observation produced by one screen sync.
pub struct ScreenMerge {
    pub data: StashData,
    /// Tabs seen for the first time in this sync; their holding size is a baseline, not a gain.
    pub baseline_tabs: Vec<String>,
    /// Tabs carried forward from the previous snapshot because this sync read a different tab.
    pub stale_tabs: Vec<String>,
}

/// Fold the one tab the screen source just read into the previous snapshot.
///
/// The read tab replaces its previous version; every other tab keeps its items and is marked
/// stale. The new tab's `position` (set from the layout order) keeps the chips stable.
pub fn merge_screen(previous: Option<&Snapshot>, data: StashData) -> ScreenMerge {
    let Some(previous) = previous else {
        return ScreenMerge {
            data,
            baseline_tabs: Vec::new(),
            stale_tabs: Vec::new(),
        };
    };
    let Some(new_tab) = data.tabs.first().cloned() else {
        return ScreenMerge {
            data,
            baseline_tabs: Vec::new(),
            stale_tabs: Vec::new(),
        };
    };
    let new_name = new_tab.name.clone();

    let mut items: Vec<_> = previous
        .items
        .iter()
        .filter(|item| item.tab != new_name)
        .cloned()
        .collect();
    items.extend(data.items.iter().cloned());

    let mut tabs = Vec::new();
    let mut stale_tabs = Vec::new();
    for tab in &previous.tabs {
        if tab.name == new_name {
            continue;
        }
        let mut tab = tab.clone();
        tab.stale = true;
        stale_tabs.push(tab.name.clone());
        tabs.push(tab);
    }
    let mut new_tab = new_tab;
    new_tab.stale = false;
    tabs.push(new_tab);
    tabs.sort_by_key(|tab| tab.position);
    for tab in &mut tabs {
        tab.item_count = items.iter().filter(|item| item.tab == tab.name).count() as u64;
    }

    let baseline_tabs = if previous.tabs.iter().any(|tab| tab.name == new_name) {
        Vec::new()
    } else {
        vec![new_name]
    };

    ScreenMerge {
        data: StashData {
            items,
            tabs,
            ..data
        },
        baseline_tabs,
        stale_tabs,
    }
}

/// Run one sync. Pure enough to test: the clock and "now" are injected and the store path is explicit.
pub fn run_sync(
    config: &SyncConfig,
    now: Timestamp,
    clock: &dyn Clock,
    cancel: Option<&AtomicBool>,
) -> SyncOutcome {
    if let Some(fault) = config.fault {
        match fault {
            Fault::Auth => return SyncOutcome::Failed(SyncError::AuthExpired),
            Fault::RateLimit => {
                return SyncOutcome::Failed(SyncError::RateLimited { retry_after: 42 });
            }
            Fault::Timeout => return SyncOutcome::Failed(SyncError::Timeout),
            Fault::Malformed => {
                return SyncOutcome::Failed(SyncError::Malformed(
                    "mock malformed response".to_owned(),
                ));
            }
            Fault::Empty => return SyncOutcome::Failed(SyncError::Empty),
            Fault::Partial => {}
        }
    }

    // Delay in small steps so quit/cancel stays prompt.
    let mut remaining = config.delay;
    while !remaining.is_zero() {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return SyncOutcome::Cancelled;
        }
        let step = remaining.min(Duration::from_millis(50));
        thread::sleep(step);
        remaining -= step;
    }
    if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
        return SyncOutcome::Cancelled;
    }

    if config.source == Source::Live {
        // Re-read every sync; a fixed cookie is picked up on the next attempt.
        let missing = match crate::oauth::default_token_path() {
            Some(path) => matches!(crate::oauth::load_tokens(&path), Ok(None)),
            None => true,
        };
        if missing {
            return SyncOutcome::Failed(SyncError::AuthExpired);
        }
    }

    let providers = match for_source(
        config.source,
        config.request.seed,
        config.mock_rate,
        config.mock_items,
        config.request.game,
        config.allow_sync_post,
        config.price_threshold,
        config.cancel.clone(),
        config.ggg.clone(),
        config.screen.clone(),
    ) {
        Ok(providers) => providers,
        Err(error) => return SyncOutcome::Failed(error_to_sync_error(error)),
    };
    let preloaded = config.preloaded_stash.is_some();
    let data: StashData = match config.preloaded_stash.clone() {
        Some(data) => data,
        None => match providers.stash.load_stash(&config.request, clock) {
            Ok(data) => data,
            Err(crate::providers::ProviderError::Cancelled { .. }) => {
                return SyncOutcome::Cancelled;
            }
            Err(error) => return SyncOutcome::Failed(error_to_sync_error(error)),
        },
    };
    let league = effective_league(
        config.request.league.as_deref(),
        data.league.as_deref(),
        &config.league,
    );
    let price_request = LoadRequest {
        league: Some(league.clone()),
        tabs: None,
        ..config.request.clone()
    };
    let prices = match providers.prices.load_prices(&price_request) {
        Ok(prices) => prices,
        Err(error) => return SyncOutcome::Failed(error_to_sync_error(error)),
    };

    let mut store = match Store::open(&config.database) {
        Ok(store) => store,
        Err(_) => return SyncOutcome::Failed(SyncError::Unavailable),
    };
    let previous = match store.latest_snapshot(config.request.game, &league) {
        Ok(previous) => previous,
        Err(_) => return SyncOutcome::Failed(SyncError::Unavailable),
    };

    // The screen source reads one tab at a time. Merge it into the last snapshot so the other
    // tabs stay visible; they are marked stale until read again. A tab seen for the first time
    // is recorded as a baseline so its holdings are not counted as a gain.
    let mut baseline_tabs = Vec::new();
    let mut stale_tabs = Vec::new();
    let mut data = data;
    if config.source == Source::Screen {
        let merged = merge_screen(previous.as_ref(), data);
        data = merged.data;
        baseline_tabs = merged.baseline_tabs;
        stale_tabs = merged.stale_tabs;
    }
    if data.items.is_empty() {
        return SyncOutcome::Failed(SyncError::Empty);
    }
    let provider_name = providers.stash.name();
    apply_prices(&mut data, &prices);
    if let Some(threshold) = config.price_threshold {
        apply_threshold(&mut data, threshold);
        if data.items.is_empty() {
            return SyncOutcome::Failed(SyncError::Empty);
        }
    }
    let provider_warning = if preloaded {
        None
    } else {
        providers.stash.warning()
    };
    let taken_at = observation_time(provider_name, &data, now);

    let previous_total = previous.as_ref().map(|snapshot| {
        snapshot
            .items
            .iter()
            .map(|item| item.total_chaos())
            .sum::<f64>()
    });
    let new_total = total_chaos(&data);
    let mut suspicious_confirmed = false;
    if config.source != Source::Screen
        && let Some(previous_total) = previous_total
        && is_suspicious(previous_total, new_total)
    {
        let confirmed = config
            .confirm_total
            .is_some_and(|pending| within_confirm_tolerance(pending, new_total));
        if !confirmed {
            return SyncOutcome::Suspicious {
                league: league.clone(),
                data,
                prices,
                total_chaos: new_total,
                previous_total_chaos: previous_total,
                taken_at,
                provider_warning: provider_warning.clone(),
            };
        }
        suspicious_confirmed = true;
    }

    let mut partial = None;
    if config.fault == Some(Fault::Partial) {
        let failed_tab = data
            .tabs
            .iter()
            .rev()
            .find(|tab| tab.item_count > 0)
            .map(|tab| tab.name.clone());
        if let Some(failed) = failed_tab {
            data = carry_forward(previous.as_ref(), data, std::slice::from_ref(&failed));
            let ok = data.tabs.len().saturating_sub(1);
            partial = Some(SyncError::PartialTabs {
                ok,
                failed: vec![failed],
            });
        }
    } else if !stale_tabs.is_empty() {
        let ok = data.tabs.len().saturating_sub(stale_tabs.len());
        partial = Some(SyncError::PartialTabs {
            ok,
            failed: stale_tabs.clone(),
        });
    }
    let partial_flag =
        partial.is_some() || (config.source == Source::Screen && provider_warning.is_some());

    let write = if provider_name == "wealthy-exile" {
        write_snapshot_if_new(
            &mut store,
            &data,
            &prices,
            taken_at,
            config.request.game,
            &league,
            partial_flag,
        )
    } else {
        write_snapshot(
            &mut store,
            &data,
            &prices,
            taken_at,
            config.request.game,
            &league,
            SnapshotExtras {
                partial: partial_flag,
                baseline_tabs: &baseline_tabs,
            },
        )
        .map(SnapshotWrite::Written)
    };
    match write {
        Ok(SnapshotWrite::Written(snapshot_id)) => SyncOutcome::Success {
            snapshot_id,
            league,
            data,
            prices,
            partial,
            suspicious_confirmed,
            provider_warning,
        },
        Ok(SnapshotWrite::AlreadyCurrent(snapshot_id)) => SyncOutcome::NoNewData {
            snapshot_id,
            league,
            data,
            prices,
            taken_at,
            provider_warning,
        },
        Err(_) => SyncOutcome::Failed(SyncError::Unavailable),
    }
}

fn error_to_sync_error(error: crate::providers::ProviderError) -> SyncError {
    error.into()
}

impl From<crate::providers::ProviderError> for SyncError {
    fn from(error: crate::providers::ProviderError) -> Self {
        use crate::providers::ProviderError;
        match error {
            ProviderError::NotImplemented { .. } => SyncError::Unavailable,
            ProviderError::Unavailable { detail, .. } => SyncError::UnavailableDetail(detail),
            ProviderError::Malformed { detail, .. } => SyncError::Malformed(detail),
            ProviderError::Empty { .. } => SyncError::Empty,
            ProviderError::NoHistory { .. } => SyncError::Unavailable,
            ProviderError::NoTrackedTabs { .. } => SyncError::NoTrackedTabs,
            ProviderError::SessionExpired { .. } => SyncError::AuthExpired,
            ProviderError::RateLimited {
                retry_after_secs, ..
            } => SyncError::RateLimited {
                retry_after: retry_after_secs,
            },
            ProviderError::Timeout { .. } => SyncError::Timeout,
            ProviderError::Server {
                provider: "poe.ninja",
                status,
            } => SyncError::Market(status),
            ProviderError::Server {
                provider: "pathofexile",
                status,
            } => SyncError::ApiServer(status),
            ProviderError::Server { status, .. } => SyncError::Server(status),
            ProviderError::Forbidden { detail, .. } => SyncError::Forbidden(detail),
            ProviderError::Cancelled { .. } => SyncError::Unavailable,
        }
    }
}

/// A running background sync. Dropping it does not kill the worker; call [`Self::cancel_and_join`]
/// on quit so a transaction cannot be left half-written.
pub struct SyncHandle {
    receiver: Receiver<SyncOutcome>,
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl SyncHandle {
    pub fn try_recv(&self) -> Option<SyncOutcome> {
        match self.receiver.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => None,
        }
    }

    pub fn cancel_and_join(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub fn start(config: SyncConfig, now: Timestamp) -> SyncHandle {
    let (sender, receiver) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let thread_cancel = Arc::clone(&cancel);
    let mut config = config;
    config.cancel = Some(Arc::clone(&cancel));
    let join = thread::spawn(move || {
        let outcome = run_sync(&config, now, &SystemClock, Some(&thread_cancel));
        let _ = sender.send(outcome);
    });
    SyncHandle {
        receiver,
        cancel,
        join: Some(join),
    }
}

/// The last snapshot's points for one game/league, for rebuilding the UI after a sync.
pub fn snapshot_points(store: &Store, game: Game, league: &str) -> Vec<SnapshotPoint> {
    store.points(game, league).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::{Range, summarize};
    use crate::clock::FakeClock;
    use crate::model::{Game, PriceHistoryMarket, PriceHistoryRef, Snapshot, StashItem};
    use crate::providers::StashProvider;
    use crate::providers::mock::MockProvider;
    use crate::store::Store;
    use tempfile::TempDir;

    const NOW: Timestamp = 1_800_000_000_000;

    fn item(name: &str, tab: &str, quantity: u64, price: f64) -> StashItem {
        StashItem {
            name: name.to_owned(),
            tab: tab.to_owned(),
            category: "Currency".to_owned(),
            quantity,
            unit_price_chaos: price,
            icon_url: None,
        }
    }

    fn snapshot(taken_at: Timestamp, items: Vec<StashItem>, rate: f64) -> Snapshot {
        let mut tabs: Vec<StashTab> = Vec::new();
        for item in &items {
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.name == item.tab) {
                tab.item_count += 1;
                tab.total_chaos += item.total_chaos();
            } else {
                tabs.push(StashTab {
                    id: item.tab.clone(),
                    name: item.tab.clone(),
                    colour: None,
                    position: tabs.len() as u32,
                    item_count: 1,
                    total_chaos: item.total_chaos(),
                    stale: false,
                    kind: None,
                });
            }
        }
        Snapshot {
            id: None,
            taken_at,
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            divine_rate_chaos: rate,
            items,
            tabs,
            partial: false,
        }
    }

    fn config(database: PathBuf, fault: Option<Fault>) -> SyncConfig {
        SyncConfig {
            source: Source::Mock,
            request: LoadRequest {
                game: Game::Poe2,
                league: None,
                seed: 1337,
                tabs: None,
            },
            database,
            league: "Forbidden Rites".to_owned(),
            fault,
            delay: Duration::ZERO,
            mock_rate: Some(394.0),
            mock_items: 28,
            confirm_total: None,
            allow_sync_post: false,
            price_threshold: None,
            preloaded_stash: None,
            cancel: None,
            ggg: crate::providers::GggConfig::default(),
            regex_data: None,
            screen: ScreenConfig::default(),
        }
    }

    #[test]
    fn a_preloaded_stash_is_used_without_the_provider() {
        let dir = TempDir::new().unwrap();
        let mut cfg = config(dir.path().join("preloaded.sqlite3"), None);
        let preloaded = StashData {
            items: vec![item("Preloaded Orb", "Currency", 2, 5.0)],
            tabs: vec![StashTab {
                id: "1".to_owned(),
                name: "Currency".to_owned(),
                colour: None,
                position: 0,
                item_count: 2,
                total_chaos: 10.0,
                stale: false,
                kind: None,
            }],
            synced_at: NOW,
            read_at: NOW,
            league: Some("Forbidden Rites".to_owned()),
        };
        cfg.preloaded_stash = Some(preloaded);
        let clock = FakeClock::new(NOW);
        match run_sync(&cfg, NOW, &clock, None) {
            SyncOutcome::Success { data, .. } => {
                assert_eq!(data.items.len(), 1);
                assert_eq!(data.items[0].name, "Preloaded Orb");
                assert!(data.items.iter().all(|item| item.name != "Chaos Orb"));
            }
            other => panic!("expected a success from the preloaded data, got {other:?}"),
        }
    }

    #[test]
    fn the_threshold_drops_low_value_stacks_after_pricing() {
        let mut data = StashData {
            items: vec![
                item("Cheap", "Currency", 1, 1.0),
                item("Valuable", "Currency", 4, 20.0),
            ],
            tabs: vec![StashTab {
                id: "currency".to_owned(),
                name: "Currency".to_owned(),
                colour: None,
                position: 0,
                item_count: 2,
                total_chaos: 81.0,
                stale: false,
                kind: None,
            }],
            synced_at: NOW,
            read_at: NOW,
            league: Some("Forbidden Rites".to_owned()),
        };
        assert_eq!(apply_threshold(&mut data, 50.0), 1);
        assert_eq!(data.items.len(), 1);
        assert_eq!(data.items[0].name, "Valuable");
        assert_eq!(data.tabs[0].item_count, 1);
        assert_eq!(apply_threshold(&mut data, 0.0), 0, "zero is a no-op");
    }

    #[test]
    fn a_sync_applies_the_threshold_to_the_official_shaped_data() {
        let dir = TempDir::new().unwrap();
        let mut cfg = config(dir.path().join("threshold.sqlite3"), None);
        cfg.price_threshold = Some(100.0);
        let clock = FakeClock::new(NOW);
        match run_sync(&cfg, NOW, &clock, None) {
            SyncOutcome::Success { data, .. } => {
                assert!(!data.items.is_empty(), "some mock stacks clear 100c");
                assert!(
                    data.items.iter().all(|item| item.total_chaos() >= 100.0),
                    "every remaining stack is at or above the threshold"
                );
                assert!(
                    data.items.len() < 28,
                    "the threshold removed the cheap mock rows"
                );
            }
            other => panic!("expected a thresholded sync, got {other:?}"),
        }
    }

    #[test]
    fn read_throttle_is_ten_seconds() {
        let mut throttle = SyncThrottle::default();
        assert!(throttle.check_read(NOW).is_ok());
        throttle.record_success(NOW);
        assert_eq!(
            throttle.check_read(NOW + 9_000),
            Err(SyncError::ThrottledLocal { wait: 1 })
        );
        assert!(throttle.check_read(NOW + 10_000).is_ok());
        assert_eq!(throttle.next_read_in(NOW + 3_000), Some(7));
    }

    #[test]
    fn real_post_throttle_is_five_minutes() {
        let mut throttle = SyncThrottle::default();
        throttle.record_post(NOW);
        assert_eq!(
            throttle.check_post(NOW + 299_000),
            Err(SyncError::ThrottledLocal { wait: 1 })
        );
        assert!(throttle.check_post(NOW + 300_000).is_ok());
    }

    #[test]
    fn rate_limit_honours_retry_after_and_server_backs_off() {
        let mut throttle = SyncThrottle::default();
        throttle.record_error(&SyncError::RateLimited { retry_after: 42 }, NOW);
        assert_eq!(
            throttle.check_read(NOW + 41_000),
            Err(SyncError::ThrottledLocal { wait: 1 })
        );
        assert!(throttle.check_read(NOW + 42_000).is_ok());

        let mut server = SyncThrottle::default();
        server.record_error(&SyncError::Server(503), NOW);
        assert_eq!(server.next_read_in(NOW), Some(5));
        server.record_error(&SyncError::Server(503), NOW);
        assert_eq!(server.next_read_in(NOW), Some(10));

        let mut auth = SyncThrottle::default();
        auth.record_error(&SyncError::AuthExpired, NOW);
        assert_eq!(
            auth.next_read_in(NOW),
            None,
            "auth errors are not auto-retried"
        );
    }

    #[test]
    fn suspicious_drop_is_ten_percent_of_the_previous_total() {
        assert!(!is_suspicious(100.0, 10.0));
        assert!(is_suspicious(100.0, 9.99));
        assert!(is_suspicious(100.0, 0.0));
        assert!(!is_suspicious(0.0, 0.0));
    }

    #[test]
    fn partial_carry_forward_keeps_failed_tab_items_and_marks_them_stale() {
        let previous = snapshot(
            NOW - 60_000,
            vec![
                item("Old A", "Gem Stash", 2, 10.0),
                item("Old B", "Currency Stash", 1, 10.0),
            ],
            10.0,
        );
        let fresh = StashData {
            items: vec![
                item("New A", "Gem Stash", 1, 10.0),
                item("New B", "Currency Stash", 3, 10.0),
            ],
            tabs: vec![
                StashTab {
                    id: "gem".into(),
                    name: "Gem Stash".into(),
                    colour: None,
                    position: 0,
                    item_count: 1,
                    total_chaos: 10.0,
                    stale: false,
                    kind: None,
                },
                StashTab {
                    id: "currency".into(),
                    name: "Currency Stash".into(),
                    colour: None,
                    position: 1,
                    item_count: 1,
                    total_chaos: 30.0,
                    stale: false,
                    kind: None,
                },
            ],
            synced_at: NOW,
            read_at: NOW,
            league: None,
        };
        let carried = carry_forward(Some(&previous), fresh, &["Gem Stash".to_owned()]);
        assert!(carried.items.iter().any(|item| item.name == "Old A"));
        assert!(!carried.items.iter().any(|item| item.name == "New A"));
        assert!(
            carried
                .tabs
                .iter()
                .find(|tab| tab.name == "Gem Stash")
                .unwrap()
                .stale
        );
        assert!(
            !carried
                .tabs
                .iter()
                .find(|tab| tab.name == "Currency Stash")
                .unwrap()
                .stale
        );
    }

    #[test]
    fn failed_and_empty_syncs_write_no_snapshot() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sync.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .save_snapshot(&snapshot(
                NOW - 60_000,
                vec![item("A", "Tab", 10, 10.0)],
                10.0,
            ))
            .unwrap();
        drop(store);

        for fault in [Fault::Auth, Fault::Empty] {
            let before = Store::open(&path)
                .unwrap()
                .points(Game::Poe2, "Forbidden Rites")
                .unwrap();
            let before_summary = summarize(&before, Range::OneDay, NOW);
            let outcome = run_sync(
                &config(path.clone(), Some(fault)),
                NOW,
                &FakeClock::new(NOW),
                None,
            );
            assert!(matches!(outcome, SyncOutcome::Failed(_)));
            let store = Store::open(&path).unwrap();
            let after = store.points(Game::Poe2, "Forbidden Rites").unwrap();
            assert_eq!(after, before, "failed/empty sync must not change history");
            assert_eq!(
                summarize(&after, Range::OneDay, NOW),
                before_summary,
                "d/h must be unaffected"
            );
        }
    }

    #[test]
    fn every_fault_maps_to_its_typed_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("faults.sqlite3");
        let clock = FakeClock::new(NOW);
        for (fault, expected) in [
            (Fault::Auth, SyncError::AuthExpired),
            (Fault::RateLimit, SyncError::RateLimited { retry_after: 42 }),
            (Fault::Timeout, SyncError::Timeout),
            (
                Fault::Malformed,
                SyncError::Malformed("mock malformed response".to_owned()),
            ),
            (Fault::Empty, SyncError::Empty),
        ] {
            let outcome = run_sync(&config(path.clone(), Some(fault)), NOW, &clock, None);
            match outcome {
                SyncOutcome::Failed(error) => assert_eq!(error, expected, "{fault:?}"),
                other => panic!("{fault:?} -> {other:?}"),
            }
        }
        match run_sync(&config(path, Some(Fault::Partial)), NOW, &clock, None) {
            SyncOutcome::Success {
                partial: Some(SyncError::PartialTabs { failed, .. }),
                ..
            } => {
                assert!(!failed.is_empty());
            }
            other => panic!("partial -> {other:?}"),
        }
    }

    #[test]
    fn duplicate_live_observations_do_not_change_divines_per_hour() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("duplicates.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let older = snapshot(
            NOW - 2 * 3_600_000,
            vec![item("Divine Orb", "Currency Stash", 5, 400.0)],
            400.0,
        );
        let latest = snapshot(
            NOW - 3_600_000,
            vec![item("Divine Orb", "Currency Stash", 6, 400.0)],
            400.0,
        );
        store.save_snapshots(&[older, latest.clone()]).unwrap();

        let clock = FakeClock::new(NOW);
        let before = summarize(
            &store.points(Game::Poe2, "Forbidden Rites").unwrap(),
            Range::SevenDays,
            clock.now(),
        );
        assert!(before.divines_per_hour.is_some());

        let data = StashData {
            items: latest.items.clone(),
            tabs: latest.tabs.clone(),
            synced_at: latest.taken_at,
            read_at: clock.now(),
            league: None,
        };
        let prices = PriceData {
            chaos_per_divine: 400.0,
            prices: Default::default(),
            history: Default::default(),
        };
        // Re-read the same lastSynced one hour later.
        clock.advance(3_600_000);
        let write = write_snapshot_if_new(
            &mut store,
            &data,
            &prices,
            data.synced_at,
            Game::Poe2,
            "Forbidden Rites",
            false,
        )
        .unwrap();
        assert!(matches!(write, SnapshotWrite::AlreadyCurrent(id) if id == 2));

        let after = summarize(
            &store.points(Game::Poe2, "Forbidden Rites").unwrap(),
            Range::SevenDays,
            clock.now(),
        );
        assert_eq!(before.divines_per_hour, after.divines_per_hour);
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
            2,
            "a duplicate read must not add a snapshot"
        );
    }

    #[test]
    fn poe_ninja_server_errors_are_labelled_as_market_errors() {
        let error: SyncError = crate::providers::ProviderError::Server {
            provider: "poe.ninja",
            status: 500,
        }
        .into();
        assert_eq!(error.status_text(), "poe.ninja market error (HTTP 500)");
        let stash: SyncError = crate::providers::ProviderError::Server {
            provider: "wealthy-exile",
            status: 500,
        }
        .into();
        assert_eq!(stash.status_text(), "Wealthy Exile server error (HTTP 500)");
    }

    #[test]
    fn the_stash_league_wins_unless_the_cli_overrides_it() {
        assert_eq!(
            effective_league(None, Some("TestLeague"), "Standard"),
            "TestLeague"
        );
        assert_eq!(
            effective_league(Some("Override"), Some("TestLeague"), "Standard"),
            "Override"
        );
        assert_eq!(effective_league(None, None, "Standard"), "Standard");
    }

    #[test]
    fn wealthy_observations_use_last_synced_while_mock_uses_now() {
        let data = StashData {
            items: vec![item("Divine Orb", "Currency Stash", 1, 400.0)],
            tabs: vec![],
            synced_at: NOW - 600_000,
            read_at: NOW,
            league: None,
        };
        assert_eq!(observation_time("wealthy-exile", &data, NOW), NOW - 600_000);
        assert_eq!(observation_time("mock", &data, NOW), NOW);
        assert_eq!(observation_time("poe1", &data, NOW), NOW);
    }

    #[test]
    fn poe_ninja_prices_override_matching_items() {
        let mut data = StashData {
            items: vec![
                item("Divine Orb", "Currency Stash", 1, 1.0),
                item("Thunderstorm - 20/0", "Gem Stash", 1, 1.0),
                item("Unknown Thing", "Tab", 1, 2.0),
            ],
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
            league: None,
        };
        let mut prices = PriceData {
            chaos_per_divine: 399.0,
            prices: Default::default(),
            history: Default::default(),
        };
        prices.prices.insert("divine-orb".to_owned(), 399.0);
        prices.prices.insert("thunderstorm".to_owned(), 5.0);
        apply_prices(&mut data, &prices);
        assert_eq!(data.items[0].unit_price_chaos, 399.0);
        assert_eq!(
            data.items[1].unit_price_chaos, 5.0,
            "gem level/quality suffix falls back to base"
        );
        assert_eq!(
            data.items[2].unit_price_chaos, 2.0,
            "unknown item keeps its price"
        );
    }

    #[test]
    fn missing_item_icons_come_from_price_history() {
        let mut data = StashData {
            items: vec![item("Divine Orb", "Currency", 1, 0.0)],
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
            league: None,
        };
        data.items[0].icon_url = None;
        let mut prices = PriceData {
            chaos_per_divine: 399.0,
            prices: Default::default(),
            history: Default::default(),
        };
        prices.prices.insert("divine-orb".to_owned(), 399.0);
        prices.history.insert(
            "divine-orb".to_owned(),
            PriceHistoryRef {
                market: PriceHistoryMarket::Exchange {
                    details_id: "divine-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                icon_url: Some("https://web.poecdn.com/divine.png".to_owned()),
            },
        );
        apply_prices(&mut data, &prices);
        assert_eq!(
            data.items[0].icon_url.as_deref(),
            Some("https://web.poecdn.com/divine.png")
        );
    }

    #[test]
    fn suspicious_results_are_held_until_confirmed_or_accepted() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("suspicious.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .save_snapshot(&snapshot(
                NOW - 60_000,
                vec![item("A", "Tab", 10_000, 100.0)],
                10.0,
            ))
            .unwrap();
        drop(store);
        let clock = FakeClock::new(NOW);

        let first = run_sync(&config(path.clone(), None), NOW, &clock, None);
        let held_total = match first {
            SyncOutcome::Suspicious { total_chaos, .. } => total_chaos,
            other => panic!("expected held suspicious, got {other:?}"),
        };
        assert_eq!(
            Store::open(&path)
                .unwrap()
                .points(Game::Poe2, "Forbidden Rites")
                .unwrap()
                .len(),
            1,
            "held result must not be written"
        );

        let mut outside = config(path.clone(), None);
        outside.confirm_total = Some(held_total * 2.0);
        assert!(matches!(
            run_sync(&outside, NOW, &clock, None),
            SyncOutcome::Suspicious { .. }
        ));

        let mut confirm = config(path.clone(), None);
        confirm.confirm_total = Some(held_total);
        match run_sync(&confirm, NOW, &clock, None) {
            SyncOutcome::Success {
                suspicious_confirmed,
                ..
            } => assert!(suspicious_confirmed),
            other => panic!("expected confirmation, got {other:?}"),
        }
        assert_eq!(
            Store::open(&path)
                .unwrap()
                .points(Game::Poe2, "Forbidden Rites")
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn a_suspicious_result_writes_nothing() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sync.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .save_snapshot(&snapshot(
                NOW - 60_000,
                vec![item("A", "Tab", 10_000, 100.0)],
                10.0,
            ))
            .unwrap();
        drop(store);
        let mut config = config(path.clone(), None);
        let clock = FakeClock::new(NOW);
        let provider = MockProvider::with_options(1337, Some(394.0), 1);
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1337,
            tabs: None,
        };
        let data = provider.load_stash(&request, &clock).unwrap();
        let new_total: f64 = data.items.iter().map(|item| item.total_chaos()).sum();
        assert!(is_suspicious(1_000_000.0, new_total));
        config.fault = None;
        let outcome = run_sync(&config, NOW, &clock, None);
        // The mock's total is far below 10 000, so this must be held, not written.
        assert!(matches!(outcome, SyncOutcome::Suspicious { .. }));
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
            1
        );
    }

    #[test]
    fn partial_sync_writes_once_and_does_not_dip_the_total() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sync.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let previous = snapshot(NOW - 60_000, vec![item("A", "Tab", 1000, 10.0)], 10.0);
        store.save_snapshot(&previous).unwrap();
        drop(store);

        let outcome = run_sync(
            &config(path.clone(), Some(Fault::Partial)),
            NOW,
            &FakeClock::new(NOW),
            None,
        );
        match outcome {
            SyncOutcome::Success {
                partial: Some(SyncError::PartialTabs { failed, .. }),
                ..
            } => {
                assert!(!failed.is_empty());
            }
            other => panic!("expected partial success, got {other:?}"),
        }
        let store = Store::open(&path).unwrap();
        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(points.len(), 2);
        assert!(points[1].total_chaos > 0.0);
        assert!(
            points[1].total_chaos >= points[0].total_chaos,
            "partial sync must not dip"
        );
        let latest = store
            .latest_snapshot(Game::Poe2, "Forbidden Rites")
            .unwrap()
            .unwrap();
        assert!(latest.partial);
        assert!(latest.tabs.iter().any(|tab| tab.stale));
    }

    #[test]
    fn a_snapshot_write_persists_price_history_metadata() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sync.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let mut prices = PriceData {
            chaos_per_divine: 400.0,
            prices: Default::default(),
            history: Default::default(),
        };
        prices.history.insert(
            "divine-orb".to_owned(),
            PriceHistoryRef {
                market: PriceHistoryMarket::Exchange {
                    details_id: "divine-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                icon_url: None,
            },
        );
        let data = StashData {
            items: vec![item("Divine Orb", "Currency Stash", 1, 400.0)],
            tabs: Vec::new(),
            synced_at: NOW,
            read_at: NOW,
            league: None,
        };
        write_snapshot(
            &mut store,
            &data,
            &prices,
            NOW,
            Game::Poe2,
            "Forbidden Rites",
            SnapshotExtras::default(),
        )
        .unwrap();
        assert_eq!(
            store
                .price_history_refs(Game::Poe2, "Forbidden Rites")
                .unwrap(),
            prices.history
        );
    }

    #[test]
    fn a_screen_merge_carries_unseen_tabs_forward_and_marks_them_stale() {
        let previous = snapshot(
            NOW - 60_000,
            vec![
                item("Chaos Orb", "Currency", 10, 1.0),
                item("Glacial Rune", "Runes", 3, 5.0),
            ],
            10.0,
        );
        let mut previous = previous;
        previous.tabs[0].position = 0;
        previous.tabs[1].position = 5;

        let mut essence_tab = previous.tabs[0].clone();
        essence_tab.id = "socketables_essence".to_owned();
        essence_tab.name = "Essence".to_owned();
        essence_tab.position = 2;
        essence_tab.item_count = 0;
        essence_tab.total_chaos = 0.0;
        let data = StashData {
            items: vec![item("Perfect Essence of Ice", "Essence", 5, 10.0)],
            tabs: vec![essence_tab],
            synced_at: NOW,
            read_at: NOW,
            league: Some("Forbidden Rites".to_owned()),
        };

        let merged = merge_screen(Some(&previous), data);
        assert_eq!(merged.baseline_tabs, vec!["Essence".to_owned()]);
        assert_eq!(
            merged.stale_tabs,
            vec!["Currency".to_owned(), "Runes".to_owned()]
        );
        let names: Vec<&str> = merged
            .data
            .tabs
            .iter()
            .map(|tab| tab.name.as_str())
            .collect();
        assert_eq!(names, ["Currency", "Essence", "Runes"]);
        assert!(merged.data.tabs[0].stale && merged.data.tabs[2].stale);
        assert!(!merged.data.tabs[1].stale);
        assert_eq!(merged.data.tabs[1].item_count, 1);
        assert_eq!(merged.data.items.len(), 3);
        assert!(
            merged
                .data
                .items
                .iter()
                .any(|item| item.name == "Glacial Rune" && item.tab == "Runes")
        );
        assert!(
            merged
                .data
                .items
                .iter()
                .any(|item| item.name == "Chaos Orb" && item.tab == "Currency")
        );
    }

    #[test]
    fn re_reading_a_known_tab_is_not_a_baseline() {
        let mut previous = snapshot(
            NOW - 60_000,
            vec![
                item("Chaos Orb", "Currency", 10, 1.0),
                item("Glacial Rune", "Runes", 3, 5.0),
            ],
            10.0,
        );
        previous.tabs[0].position = 0;
        previous.tabs[1].position = 5;
        let mut currency_tab = previous.tabs[0].clone();
        currency_tab.item_count = 1;
        let data = StashData {
            items: vec![item("Chaos Orb", "Currency", 12, 1.0)],
            tabs: vec![currency_tab],
            synced_at: NOW,
            read_at: NOW,
            league: Some("Forbidden Rites".to_owned()),
        };

        let merged = merge_screen(Some(&previous), data);
        assert!(merged.baseline_tabs.is_empty());
        assert_eq!(merged.stale_tabs, vec!["Runes".to_owned()]);
        assert_eq!(merged.data.items.len(), 2);
        assert!(
            merged
                .data
                .items
                .iter()
                .any(|item| item.name == "Chaos Orb" && item.quantity == 12)
        );
    }

    #[test]
    fn the_first_screen_snapshot_has_no_baseline_or_stale_tabs() {
        let data = StashData {
            items: vec![item("Chaos Orb", "Currency", 1, 1.0)],
            tabs: vec![StashTab {
                id: "currency".to_owned(),
                name: "Currency".to_owned(),
                colour: None,
                position: 0,
                item_count: 1,
                total_chaos: 1.0,
                stale: false,
                kind: None,
            }],
            synced_at: NOW,
            read_at: NOW,
            league: None,
        };
        let merged = merge_screen(None, data);
        assert!(merged.baseline_tabs.is_empty());
        assert!(merged.stale_tabs.is_empty());
        assert_eq!(merged.data.items.len(), 1);
    }

    #[test]
    fn cancel_during_delay_writes_nothing_and_returns_promptly() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("sync.sqlite3");
        let mut store = Store::open(&path).unwrap();
        store
            .save_snapshot(&snapshot(
                NOW - 60_000,
                vec![item("A", "Tab", 10, 10.0)],
                10.0,
            ))
            .unwrap();
        drop(store);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let mut config = config(path.clone(), None);
        config.delay = Duration::from_secs(5);
        let started = std::time::Instant::now();
        let join = thread::spawn(move || run_sync(&config, NOW, &FakeClock::new(NOW), Some(&flag)));
        thread::sleep(Duration::from_millis(120));
        cancel.store(true, Ordering::SeqCst);
        let outcome = join.join().unwrap();
        assert!(matches!(outcome, SyncOutcome::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(2));
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
            1
        );
    }
}
