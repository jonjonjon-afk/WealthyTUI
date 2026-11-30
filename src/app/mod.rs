//! Application state, actions, and the pure `update` function.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::aggregate::{self, CategorySlice, Range, RangeSummary, summarize};
use crate::errors::SyncError;
use crate::model::{
    Game, PriceData, Snapshot, SnapshotPoint, StashData, StashItem, StashTab, Timestamp,
};
use crate::poe1_gems::{GemsSupportType, Poe1GemsBuilder};
use crate::poe1_maps::{MapType, Poe1MapBuilder};
use crate::poe1_vendor::{Poe1VendorBuilder, Poe1VendorToggle};
use crate::regex::RegexMode;
use crate::sync::{STATUS_MESSAGE_TTL, SyncThrottle};
use crate::vendor::{VendorBuilder, VendorCondition, VendorToggle};
use crate::waystones::{WaystoneBuilder, WaystoneMatch};

/// A numeric text field on one of the PoE 1 regex pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poe1NumberField {
    VendorSpecRed,
    VendorSpecGreen,
    VendorSpecBlue,
    GemLevelMin,
    GemLevelMax,
    GemQualityMin,
    GemQualityMax,
    MapQuantity,
    MapPackSize,
    MapItemRarity,
    MapCurrency,
    MapScarab,
    MapDivination,
    MapDropChance,
    MapQualityRegular,
    MapQualityPackSize,
    MapQualityRarity,
    MapQualityCurrency,
    MapQualityDivination,
    MapQualityScarab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapRarityKind {
    Normal,
    Magic,
    Rare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartMode {
    #[default]
    Total,
    Hourly,
}

impl ChartMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Total => "Total",
            Self::Hourly => "Hourly",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaystoneTarget {
    #[default]
    Wanted,
    Unwanted,
}

impl WaystoneTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wanted => "Wanted",
            Self::Unwanted => "Unwanted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaystoneState {
    Corrupted,
    Uncorrupted,
    Delirious,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaystoneNumberField {
    ItemRarity,
    PackSize,
    MonsterRarity,
    MonsterEffectiveness,
    WaystoneDropChance,
}

impl WaystoneNumberField {
    pub fn label(self) -> &'static str {
        match self {
            Self::ItemRarity => "Item rarity",
            Self::PackSize => "Pack size",
            Self::MonsterRarity => "Monster rarity",
            Self::MonsterEffectiveness => "Monster effectiveness",
            Self::WaystoneDropChance => "Waystone drop chance",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaystoneTierField {
    Min,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaystoneReviveField {
    Min,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorNumberField {
    ItemLevelMin,
    ItemLevelMax,
    CharacterLevelMin,
    CharacterLevelMax,
}

impl VendorNumberField {
    pub fn label(self) -> &'static str {
        match self {
            Self::ItemLevelMin => "iLvl min",
            Self::ItemLevelMax => "iLvl max",
            Self::CharacterLevelMin => "cLvl min",
            Self::CharacterLevelMax => "cLvl max",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BreakdownMode {
    #[default]
    Divines,
    Percentage,
}

impl BreakdownMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Divines => "Divines",
            Self::Percentage => "Percentage",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Tabs,
    Snapshots,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tabs => "Tabs",
            Self::Snapshots => "Snapshots",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Tab,
    Quantity,
    Price,
    Total,
}

impl SortColumn {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Tab => "Tab",
            Self::Quantity => "Qty",
            Self::Price => "Price",
            Self::Total => "Total",
        }
    }

    pub fn numeric(self) -> bool {
        !matches!(self, Self::Name | Self::Tab)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortState {
    pub column: SortColumn,
    pub descending: bool,
}

impl Default for SortState {
    fn default() -> Self {
        Self {
            column: SortColumn::Total,
            descending: true,
        }
    }
}

/// The filter popup's values. Empty text means "no minimum".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filters {
    pub min_total_chaos: f64,
    pub category: Option<String>,
    pub tab: Option<String>,
    pub min_input: String,
}

impl Filters {
    pub fn is_active(&self) -> bool {
        self.min_total_chaos > 0.0 || self.category.is_some() || self.tab.is_some()
    }

    pub fn clear(&mut self) {
        self.min_total_chaos = 0.0;
        self.category = None;
        self.tab = None;
        self.min_input.clear();
    }

    /// Parse the editable minimum. Invalid input simply means "no minimum" until it parses.
    pub fn commit_min(&mut self) {
        self.min_total_chaos = self
            .min_input
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(0.0);
    }
}

/// All-history points, both stash-wide and per tab, plus quantity-based hourly gains.
#[derive(Debug, Clone, Default)]
pub struct History {
    pub all: Vec<SnapshotPoint>,
    pub by_tab: BTreeMap<String, Vec<SnapshotPoint>>,
    pub gains: crate::store::HourlyGains,
}

/// SQLite key for the user's minimum stack value (chaos) override.
pub const PRICE_THRESHOLD_SETTING: &str = "price-threshold";

/// A chart column under the mouse: the column index and the time/value readout to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartHover {
    pub column: u16,
    /// Row within the chart plot, so the tooltip can follow the cursor vertically too.
    pub row: u16,
    pub text: String,
}

/// The price-history chart's hover readout. Separate from [`ChartHover`] because the popup is
/// modal and its chart has different data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryHover {
    pub column: u16,
    /// Row within the chart plot, so the tooltip can follow the cursor vertically too.
    pub row: u16,
    pub text: String,
}

/// The tab chip under the mouse. `None` is the `All` chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipHover {
    pub tab: Option<String>,
}

/// A popup price-history load. The generation is compared when the worker replies, so a late
/// response for a previous item can never replace the current popup.
#[derive(Debug, Clone)]
pub struct PriceHistoryPopup {
    pub request: crate::history::HistoryRequest,
    pub generation: u64,
    pub phase: HistoryPhase,
}

#[derive(Debug, Clone)]
pub enum HistoryPhase {
    Loading,
    Loaded(crate::history::PriceHistory),
    Failed(String),
}

impl HistoryPhase {
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }
}

/// Five minutes, matching the provider cache. Reopening the same item within this window does not
/// even spawn a worker.
pub const HISTORY_CACHE_TTL_MS: Timestamp = 300_000;

/// One readable line for the popup. History failures are deliberately separate from the global
/// status bar and never affect the last good snapshot.
pub fn history_error_text(error: &crate::providers::ProviderError, item: &str) -> String {
    use crate::providers::ProviderError;
    match error {
        ProviderError::NoHistory { .. } => {
            format!("No poe.ninja price history for {item}")
        }
        ProviderError::RateLimited {
            retry_after_secs, ..
        } => format!("poe.ninja rate-limited us; try again in {retry_after_secs}s"),
        ProviderError::Timeout { .. } => {
            "poe.ninja timed out while loading price history".to_owned()
        }
        ProviderError::Server { status, .. } => {
            format!("poe.ninja market error (HTTP {status})")
        }
        ProviderError::Malformed { .. } => "Could not read poe.ninja price history".to_owned(),
        ProviderError::Unavailable { detail, .. } => {
            format!("Price history unavailable: {detail}")
        }
        other => format!("Could not load price history: {other}"),
    }
}

/// Things a click or key can do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Quit,
    SetChartMode(ChartMode),
    SetBreakdownMode(BreakdownMode),
    /// Mouse moved onto (`Some`) or off (`None`) a Breakdown icon.
    HoverBreakdown(Option<String>),
    /// Mouse moved onto (`Some`) or off (`None`) a tab chip.
    HoverChip(Option<ChipHover>),
    /// Mouse moved onto (`Some`) or off (`None`) a chart column.
    HoverChart(Option<ChartHover>),
    /// Mouse moved onto (`Some`) or off (`None`) the price-history chart.
    HoverPriceHistory(Option<HistoryHover>),
    /// Clicking a Breakdown icon: show every item in that category. Clicking the same
    /// category again clears the filter.
    FilterByCategory(String),
    SetRange(Range),
    SetView(ViewMode),
    SelectTab(Option<String>),
    CycleTab(i32),
    Sort(SortColumn),
    CycleSort,
    ReverseSort,
    ToggleRow(String, String),
    AcceptSuspicious,
    ToggleAll,
    MoveCursor(i32),
    ToggleCursor,
    /// Clicking a row: select it and request a clipboard copy of its item name.
    SelectRow(usize),
    /// Right-clicking a row: show poe.ninja price history for that item.
    OpenPriceHistory(usize),
    ClosePriceHistory,
    RetryPriceHistory,
    /// Absorbs clicks on the popup surface so they do not close it.
    HistoryNoop,
    ScrollBy(i32),
    ScrollTop,
    ScrollBottom,
    /// Marker registered on the table background so wheel events can find it.
    ScrollTarget,
    Sync,
    FocusSearch,
    BlurSearch,
    SearchInput(char),
    SearchBackspace,
    ToggleFilters,
    /// Open/close the tab tracker popup.
    ToggleTabTracker,
    /// Open/close the PoE 2 tablet regex builder.
    ToggleRegex,
    /// Open the detected newer GitHub release in the browser.
    OpenUpdatePage,
    RegexClose,
    /// Retry a failed regex-data load.
    RegexRetry,
    /// Force a fresh fetch even when a cached catalog exists.
    RegexRefresh,
    TabletFocusSearch,
    TabletBlurSearch,
    TabletSearchInput(char),
    TabletSearchBackspace,
    /// Filter the list by a data tag; `None` shows every tag.
    TabletSetTag(Option<String>),
    TabletToggleRarity(crate::tablets::TabletRarity),
    TabletToggleType(crate::tablets::TabletType),
    TabletToggleAffix(i64),
    TabletSetMatchAll(bool),
    TabletToggleRound10,
    /// Move the minimum-uses stepper (`-1` down, `+1` up); `None` means off.
    TabletUsesStep(i32),
    /// Focus an affix's roll-value input.
    TabletFocusValue(i64),
    TabletValueInput(char),
    TabletValueBackspace,
    TabletValueCommit,
    TabletValueCancel,
    TabletClear,
    RegexCopy,
    /// Mouse wheel over the tablet list.
    TabletScrollTarget,
    TabletScroll(i32),
    /// Switch the popup between Tablets, Waystones and Vendor.
    SetRegexMode(RegexMode),
    WaystoneFocusSearch,
    WaystoneBlurSearch,
    WaystoneSearchInput(char),
    WaystoneSearchBackspace,
    WaystoneToggleRarity(crate::tablets::TabletRarity),
    WaystoneToggleState(WaystoneState),
    WaystoneToggleRound10,
    WaystoneSetMatch(WaystoneMatch),
    WaystoneSetTarget(WaystoneTarget),
    WaystoneToggleMod(i64),
    WaystoneFocusValue(i64),
    WaystoneValueInput(char),
    WaystoneValueBackspace,
    WaystoneValueCommit,
    WaystoneValueCancel,
    WaystoneFocusNumber(WaystoneNumberField),
    WaystoneNumberInput(char),
    WaystoneNumberBackspace,
    WaystoneNumberCommit,
    WaystoneNumberCancel,
    WaystoneTierStep(WaystoneTierField, i32),
    WaystoneReviveStep(WaystoneReviveField, i32),
    WaystoneClear,
    /// Mouse wheel over the waystone list.
    WaystoneScrollTarget,
    WaystoneScroll(i32),
    VendorToggle(VendorToggle),
    VendorSetCondition(VendorCondition),
    VendorSelectGroup(usize),
    VendorAddGroup,
    VendorRemoveGroup,
    VendorFocusLevel(VendorNumberField),
    VendorLevelInput(char),
    VendorLevelBackspace,
    VendorLevelCommit,
    VendorLevelCancel,
    VendorFocusSearch,
    VendorBlurSearch,
    VendorSearchInput(char),
    VendorSearchBackspace,
    VendorClear,
    /// Mouse wheel over the vendor condition list.
    VendorScrollTarget,
    VendorScroll(i32),
    /// PoE 1 vendor toggles and the three specific-link colour inputs.
    Poe1ToggleVendor(Poe1VendorToggle),
    /// PoE 1 gem selection, ranges and list filters.
    Poe1ToggleGem(i64),
    Poe1ToggleGemsLevel,
    Poe1ToggleGemsQuality,
    Poe1ToggleGemsSkills,
    Poe1ToggleGemsSupports,
    Poe1SetGemsSupportType(GemsSupportType),
    Poe1FocusNumber(Poe1NumberField),
    Poe1NumberInput(char),
    Poe1NumberBackspace,
    Poe1NumberCommit,
    Poe1NumberCancel,
    /// PoE 1 map mods and filters.
    Poe1ToggleMapBad(i64),
    Poe1ToggleMapGood(i64),
    Poe1ToggleMapAllGood,
    Poe1ToggleMapNightmare,
    Poe1ToggleMapRarity(MapRarityKind),
    Poe1ToggleMapRarityInclude,
    Poe1ToggleMapCorrupted,
    Poe1ToggleMapCorruptedInclude,
    Poe1ToggleMapUnidentified,
    Poe1ToggleMapUnidentifiedInclude,
    Poe1ToggleMapAnyYield,
    Poe1ToggleMapAnyQuality,
    Poe1ToggleMapOptimizeQuantity,
    Poe1ToggleMapOptimizePackSize,
    Poe1ToggleMapOptimizeQuality,
    Poe1ToggleMapTypesInRegex,
    Poe1ToggleMapType(MapType),
    Poe1ToggleMapTypeInclude(MapType),
    Poe1FocusGemsSearch,
    Poe1BlurGemsSearch,
    Poe1GemsSearchInput(char),
    Poe1GemsSearchBackspace,
    Poe1FocusMapsSearch,
    Poe1BlurMapsSearch,
    Poe1MapsSearchInput(char),
    Poe1MapsSearchBackspace,
    Poe1GemsScrollTarget,
    Poe1GemsScroll(i32),
    Poe1MapsBadScrollTarget,
    Poe1MapsBadScroll(i32),
    Poe1MapsGoodScrollTarget,
    Poe1MapsGoodScroll(i32),
    Poe1VendorScrollTarget,
    Poe1VendorScroll(i32),
    Poe1Clear,
    /// The named-regex list attached to the current game.
    ToggleSavedRegex,
    SavedRegexClose,
    SavedRegexRetry,
    SavedRegexBeginSave,
    SavedRegexNameInput(char),
    SavedRegexNameBackspace,
    SavedRegexNameCommit,
    SavedRegexNameCancel,
    SavedRegexMove(i32),
    SavedRegexSelect(usize),
    SavedRegexDeleteCursor,
    SavedRegexDeleteRow(i64),
    SavedRegexCopyCursor,
    SavedRegexCopyRow(i64),
    SavedRegexScrollTarget,
    SavedRegexScroll(i32),
    /// Absorbs clicks on the popup surface so they do not close it.
    RegexNoop,
    /// Move the tab tracker cursor or scroll it.
    TrackerMove(i32),
    TrackerToggleCursor,
    /// Toggle one row of the tracker list by index (mouse).
    TrackerToggleRow(usize),
    TrackerClear,
    TrackerSave,
    /// Ask the I/O loop to fetch the account's leagues and the current league's tab list.
    TrackerRefresh,
    /// Switch the session to a league by id (the tab list follows).
    TrackerSelectLeague(String),
    /// Open/close the league picker popup attached to the tracker.
    ToggleLeaguePicker,
    TrackerCloseLeaguePicker,
    /// Move the league picker cursor or scroll its list.
    TrackerLeagueMove(i32),
    /// Choose the league under the picker cursor (Enter).
    TrackerLeagueChooseCursor,
    /// Mouse wheel over the league picker.
    TrackerLeagueScrollTarget,
    TrackerLeagueScroll(i32),
    /// Toggle the "(Remove-only)" filter in the tracker.
    TrackerToggleRemoveOnly,
    /// Mouse wheel over the tracker list.
    TrackerScrollTarget,
    TrackerScroll(i32),
    ToggleSettings,
    SettingsInput(char),
    SettingsBackspace,
    SaveSettings,
    ClearThreshold,
    FilterMinInput(char),
    FilterMinBackspace,
    CycleFilterCategory(i32),
    CycleFilterTab(i32),
    ClearFilters,
    SelectSnapshot(i64),
    ExitSnapshot,
    SetGame(Game),
    /// Show the sign-in hint (the Wealthy Exile browser prompt is archived).
    OpenSessionPrompt,
}

/// Static metadata that comes from the sync/store rather than from the stash itself.
/// The stash/price view built from one persisted snapshot. Shared by startup and by the game
/// switcher so both paths unpack the same fields in the same order.
pub struct SnapshotState {
    pub data: StashData,
    pub prices: PriceData,
    pub snapshot_id: Option<i64>,
    pub synced_at: Timestamp,
    pub read_at: Timestamp,
    pub league: String,
}

pub fn snapshot_state(snapshot: Snapshot) -> SnapshotState {
    let data = StashData {
        items: snapshot.items,
        tabs: snapshot.tabs,
        synced_at: snapshot.taken_at,
        read_at: snapshot.taken_at,
        league: Some(snapshot.league.clone()),
    };
    let prices = PriceData {
        chaos_per_divine: snapshot.divine_rate_chaos,
        prices: Default::default(),
        history: Default::default(),
    };
    SnapshotState {
        data,
        prices,
        snapshot_id: snapshot.id,
        synced_at: snapshot.taken_at,
        read_at: snapshot.taken_at,
        league: snapshot.league,
    }
}

#[derive(Debug, Clone)]
pub struct StateMeta {
    pub source: String,
    pub game: Game,
    pub league: String,
    pub database: PathBuf,
    pub snapshot_id: Option<i64>,
    /// Wealthy Exile's `lastSynced` (or the mock observation time).
    pub synced_at: Timestamp,
    /// When this process last read the provider.
    pub read_at: Timestamp,
    pub now: Timestamp,
}

#[derive(Debug, Clone)]
pub struct PendingSuspicion {
    pub league: String,
    pub data: StashData,
    pub prices: PriceData,
    pub total_chaos: f64,
    pub previous_total_chaos: f64,
    pub taken_at: Timestamp,
    pub provider_warning: Option<String>,
}

/// Rows the tracker list shows at once (the popup scrolls beyond this).
pub const TRACKER_VISIBLE_ROWS: usize = 12;
/// Tablet rows the popup scrolls by (the renderer clamps to its real height).
pub const TABLET_VISIBLE_ROWS: usize = 18;
/// Waystone rows the popup scrolls by (the renderer clamps to its real height).
pub const WAYSTONE_VISIBLE_ROWS: usize = 14;
/// Vendor condition rows the popup scrolls by (the renderer clamps to its real height).
pub const VENDOR_VISIBLE_ROWS: usize = 18;
/// How long the regex popup footer shows its copy confirmation.
pub const REGEX_COPY_FLASH_MS: i64 = 2_500;
/// Saved-regex rows shown at once in the saved list popup.
pub const SAVED_REGEX_VISIBLE_ROWS: usize = 8;
/// Leagues the picker shows at once (the popup scrolls beyond this).
pub const LEAGUE_PICKER_VISIBLE_ROWS: usize = 12;
/// Status text when the user tries to track an eleventh tab.
pub const TRACKER_FULL_MESSAGE: &str = "At most 10 tabs can be tracked — untick one first";

#[derive(Debug, Clone)]
pub struct AppState {
    pub data: StashData,
    pub prices: PriceData,
    pub history: History,
    /// Open price-history popup, if any.
    pub price_history: Option<PriceHistoryPopup>,
    /// Request waiting for the I/O loop to fetch it.
    pub pending_history: Option<crate::history::HistoryRequest>,
    /// Successful history responses kept for five minutes.
    pub history_cache: BTreeMap<String, (Timestamp, crate::history::PriceHistory)>,
    /// Strictly increasing, so a late worker reply cannot replace a newer popup.
    pub history_generation: u64,
    /// The PoE 2 tablet builder popup and its cached catalog.
    pub regex_open: bool,
    pub tablet_catalog: Option<crate::tablets::TabletCatalog>,
    pub waystone_catalog: Option<crate::tablets::TabletCatalog>,
    pub tablet_builder: crate::tablets::TabletBuilder,
    pub tablet_loading: bool,
    pub tablet_error: Option<String>,
    pub tablet_stale: bool,
    /// The catalogs came from a local folder or the bundled synthetic fixture.
    pub tablet_local: bool,
    /// Set by the UI; the I/O loop performs the load and clears it.
    pub tablet_pending_load: bool,
    /// Use `refresh` instead of the cache-first `load` for the next request.
    pub tablet_force_refresh: bool,
    pub tablet_search: String,
    pub tablet_search_focused: bool,
    pub tablet_tag: Option<String>,
    pub tablet_scroll: usize,
    pub tablet_value_focus: Option<i64>,
    pub tablet_value_input: String,
    /// When the footer copy confirmation expires, and how many characters were copied.
    pub regex_copy_until: Option<Timestamp>,
    pub regex_copy_chars: Option<usize>,
    /// Real visible list heights, refreshed from the terminal layout by the TUI loop.
    pub tablet_list_rows: usize,
    pub waystone_list_rows: usize,
    pub vendor_list_rows: usize,
    pub vendor_total_lines: usize,
    /// Which regex mode the popup is showing.
    pub regex_mode: RegexMode,
    /// Named regexes for the current game, and the save/delete state.
    pub saved_regex_open: bool,
    pub saved_regexes: Vec<crate::store::SavedRegex>,
    pub saved_regex_loading: bool,
    pub saved_regex_error: Option<String>,
    pub saved_regex_cursor: usize,
    pub saved_regex_scroll: usize,
    pub saved_regex_naming: bool,
    pub saved_regex_name_input: String,
    pub saved_regex_draft: Option<String>,
    pub saved_regex_pending_load: bool,
    pub saved_regex_pending_save: Option<(String, String)>,
    pub saved_regex_pending_delete: Option<i64>,
    /// A newer GitHub release, when the launch check found one.
    pub update_available: Option<crate::update::LatestRelease>,
    pub pending_update_check: bool,
    pub pending_update_open: Option<String>,
    /// The PoE 2 waystone builder and its cached catalog.
    pub waystone_builder: WaystoneBuilder,
    pub waystone_search: String,
    pub waystone_search_focused: bool,
    pub waystone_scroll: usize,
    pub waystone_target: WaystoneTarget,
    pub waystone_value_focus: Option<(WaystoneTarget, i64)>,
    pub waystone_value_input: String,
    pub waystone_number_focus: Option<WaystoneNumberField>,
    pub waystone_number_input: String,
    pub vendor_builder: VendorBuilder,
    pub vendor_number_focus: Option<VendorNumberField>,
    pub vendor_number_input: String,
    pub vendor_search: String,
    pub vendor_search_focused: bool,
    pub vendor_scroll: usize,
    /// The PoE 1 Vendor/Gems/Map-mod pages and their catalogs.
    pub poe1_gems_catalog: Option<crate::poe1_gems::GemsCatalog>,
    pub poe1_map_catalog: Option<crate::poe1_maps::MapCatalog>,
    pub poe1_vendor_builder: Poe1VendorBuilder,
    pub poe1_gems_builder: Poe1GemsBuilder,
    pub poe1_map_builder: Poe1MapBuilder,
    pub poe1_gems_search: String,
    pub poe1_gems_search_focused: bool,
    pub poe1_maps_search: String,
    pub poe1_maps_search_focused: bool,
    pub poe1_gems_scroll: usize,
    pub poe1_maps_bad_scroll: usize,
    pub poe1_maps_good_scroll: usize,
    pub poe1_vendor_scroll: usize,
    pub poe1_number_focus: Option<Poe1NumberField>,
    pub poe1_number_input: String,
    pub poe1_gems_list_rows: usize,
    pub poe1_gems_columns: usize,
    pub poe1_maps_list_rows: usize,
    pub poe1_vendor_list_rows: usize,
    pub summaries: Vec<RangeSummary>,
    pub tab_summaries: BTreeMap<String, Vec<RangeSummary>>,
    pub chart_mode: ChartMode,
    pub breakdown_mode: BreakdownMode,
    pub range: Range,
    pub view: ViewMode,
    pub sort: SortState,
    pub selected_tab: Option<String>,
    pub search: String,
    pub search_focused: bool,
    pub filters: Filters,
    pub filters_open: bool,
    pub excluded: BTreeSet<(String, String)>,
    pub scroll: usize,
    pub row_cursor: usize,
    /// Category whose Breakdown icon the mouse is currently over, if any.
    pub hovered_breakdown: Option<String>,
    /// Tab chip whose value tooltip is currently shown, if any.
    pub hovered_chip: Option<ChipHover>,
    /// Chart column under the mouse, if any.
    pub hovered_chart: Option<ChartHover>,
    /// Price-history chart column under the mouse, if any.
    pub hovered_history: Option<HistoryHover>,
    /// Tabs the user can track for this league and which are selected. Rebuilt when the synced tab
    /// list changes.
    pub tracker: crate::tabs::TabTracker,
    pub tracker_open: bool,
    /// Set after Save so the I/O loop persists the selection and starts a sync.
    pub pending_tracker_save: bool,
    /// The account's leagues, fetched by the tracker (empty until the first fetch).
    pub leagues: Vec<crate::providers::ggg::LeagueOption>,
    /// A tab-list / league fetch is in flight.
    pub tracker_loading: bool,
    /// The tab list came from the provider's own fetch (not from a snapshot); keep it.
    pub tracker_fetched: bool,
    /// Set by the tracker; the I/O loop performs the fetch and clears it.
    pub tracker_refresh_requested: bool,
    /// A league chosen in the tracker; the I/O loop switches the session and reloads the list.
    pub pending_league: Option<String>,
    /// The league picker popup is open over the tracker.
    pub league_picker_open: bool,
    /// Cursor row and first visible row in the league picker.
    pub league_cursor: usize,
    pub league_scroll: usize,
    /// Minimum stack value in chaos. Items below it are dropped after pricing on the next sync.
    pub price_threshold: Option<f64>,
    /// Set after Save/Clear so the I/O loop persists the value and updates the sync config.
    pub pending_settings: bool,
    pub settings_open: bool,
    pub settings_input: String,
    pub settings_error: Option<String>,
    /// Item name waiting for the I/O loop to send an OSC 52 clipboard sequence.
    pub pending_clipboard: Option<String>,
    pub selected_snapshot: Option<i64>,
    pub pending_snapshot: Option<i64>,
    /// A game switch requested by the UI; resolves in `tui::run` because it reads the store.
    pub pending_game: Option<Game>,
    pub historical: Option<Snapshot>,
    pub status_error: Option<String>,
    pub status_message: Option<String>,
    pub status_message_until: Option<Timestamp>,
    pub sync_throttle: SyncThrottle,
    pub pending_sync: bool,
    pub suspicious: Option<PendingSuspicion>,
    pub accept_suspicious: bool,
    pub preloaded_stash: Option<StashData>,
    pub provider_warning: Option<String>,
    pub source: String,
    pub game: Game,
    pub league: String,
    /// Manual Sync on a live source also triggers Wealthy Exile's own site sync unless
    /// `--no-site-sync` was passed.
    pub site_sync: bool,
    pub database: PathBuf,
    pub snapshot_id: Option<i64>,
    /// Wealthy Exile's `lastSynced` (or the mock observation time).
    pub synced_at: Timestamp,
    /// When this process last read the provider.
    pub read_at: Timestamp,
    pub now: Timestamp,
    pub syncing: bool,
    pub spinner: u8,
}

impl AppState {
    pub fn new(data: StashData, prices: PriceData, history: History, meta: StateMeta) -> Self {
        let summaries = Range::ALL
            .iter()
            .map(|range| summarize(&history.all, *range, meta.now))
            .collect();
        let tab_summaries = history
            .by_tab
            .iter()
            .map(|(tab, points)| {
                let summaries = Range::ALL
                    .iter()
                    .map(|range| summarize(points, *range, meta.now))
                    .collect();
                (tab.clone(), summaries)
            })
            .collect();
        Self {
            data,
            prices,
            history,
            price_history: None,
            pending_history: None,
            history_cache: BTreeMap::new(),
            history_generation: 0,
            regex_open: false,
            tablet_catalog: None,
            waystone_catalog: None,
            tablet_builder: crate::tablets::TabletBuilder::default(),
            tablet_loading: false,
            tablet_error: None,
            tablet_stale: false,
            tablet_local: false,
            tablet_pending_load: false,
            tablet_force_refresh: false,
            tablet_search: String::new(),
            tablet_search_focused: false,
            tablet_tag: None,
            tablet_scroll: 0,
            tablet_value_focus: None,
            tablet_value_input: String::new(),
            regex_copy_until: None,
            regex_copy_chars: None,
            tablet_list_rows: TABLET_VISIBLE_ROWS,
            waystone_list_rows: WAYSTONE_VISIBLE_ROWS,
            vendor_list_rows: VENDOR_VISIBLE_ROWS,
            vendor_total_lines: 0,
            regex_mode: RegexMode::default_for_game(meta.game),
            saved_regex_open: false,
            saved_regexes: Vec::new(),
            saved_regex_loading: false,
            saved_regex_error: None,
            saved_regex_cursor: 0,
            saved_regex_scroll: 0,
            saved_regex_naming: false,
            saved_regex_name_input: String::new(),
            saved_regex_draft: None,
            saved_regex_pending_load: false,
            saved_regex_pending_save: None,
            saved_regex_pending_delete: None,
            update_available: None,
            pending_update_check: false,
            pending_update_open: None,
            waystone_builder: WaystoneBuilder::default(),
            waystone_search: String::new(),
            waystone_search_focused: false,
            waystone_scroll: 0,
            waystone_target: WaystoneTarget::Wanted,
            waystone_value_focus: None,
            waystone_value_input: String::new(),
            waystone_number_focus: None,
            waystone_number_input: String::new(),
            vendor_builder: VendorBuilder::default(),
            vendor_number_focus: None,
            vendor_number_input: String::new(),
            vendor_search: String::new(),
            vendor_search_focused: false,
            vendor_scroll: 0,
            poe1_gems_catalog: None,
            poe1_map_catalog: None,
            poe1_vendor_builder: Poe1VendorBuilder::default(),
            poe1_gems_builder: Poe1GemsBuilder::default(),
            poe1_map_builder: Poe1MapBuilder::default(),
            poe1_gems_search: String::new(),
            poe1_gems_search_focused: false,
            poe1_maps_search: String::new(),
            poe1_maps_search_focused: false,
            poe1_gems_scroll: 0,
            poe1_maps_bad_scroll: 0,
            poe1_maps_good_scroll: 0,
            poe1_vendor_scroll: 0,
            poe1_number_focus: None,
            poe1_number_input: String::new(),
            poe1_gems_list_rows: 12,
            poe1_gems_columns: 1,
            poe1_maps_list_rows: 12,
            poe1_vendor_list_rows: 12,
            summaries,
            tab_summaries,
            chart_mode: ChartMode::Total,
            breakdown_mode: BreakdownMode::Divines,
            range: Range::SevenDays,
            view: ViewMode::Tabs,
            sort: SortState::default(),
            selected_tab: None,
            search: String::new(),
            search_focused: false,
            filters: Filters::default(),
            filters_open: false,
            excluded: BTreeSet::new(),
            scroll: 0,
            row_cursor: 0,
            hovered_breakdown: None,
            hovered_chip: None,
            hovered_chart: None,
            hovered_history: None,
            tracker: crate::tabs::TabTracker::default(),
            tracker_open: false,
            pending_tracker_save: false,
            leagues: Vec::new(),
            tracker_loading: false,
            tracker_fetched: false,
            tracker_refresh_requested: false,
            pending_league: None,
            league_picker_open: false,
            league_cursor: 0,
            league_scroll: 0,
            price_threshold: None,
            pending_settings: false,
            settings_open: false,
            settings_input: String::new(),
            settings_error: None,
            pending_clipboard: None,
            selected_snapshot: None,
            pending_snapshot: None,
            pending_game: None,
            historical: None,
            status_error: None,
            status_message: None,
            status_message_until: None,
            sync_throttle: SyncThrottle::default(),
            pending_sync: false,
            suspicious: None,
            accept_suspicious: false,
            preloaded_stash: None,
            provider_warning: None,
            source: meta.source,
            game: meta.game,
            league: meta.league,
            site_sync: false,
            database: meta.database,
            snapshot_id: meta.snapshot_id,
            synced_at: meta.synced_at,
            read_at: meta.read_at,
            now: meta.now,
            syncing: false,
            spinner: 0,
        }
    }

    /// Apply a worker reply. A reply for a closed or replaced popup is ignored.
    pub fn apply_history_result(
        &mut self,
        generation: u64,
        result: Result<crate::history::PriceHistory, crate::providers::ProviderError>,
    ) {
        let Some(popup) = self.price_history.as_mut() else {
            return;
        };
        if popup.generation != generation {
            return;
        }
        match result {
            Ok(history) => {
                self.history_cache
                    .insert(popup.request.cache_key(), (self.now, history.clone()));
                popup.phase = HistoryPhase::Loaded(history);
            }
            Err(error) => {
                popup.phase =
                    HistoryPhase::Failed(history_error_text(&error, &popup.request.item_name));
            }
        }
    }

    pub fn history_loading(&self) -> bool {
        self.price_history
            .as_ref()
            .is_some_and(|popup| popup.phase.is_loading())
    }

    /// The tab filter in effect: the popup wins over the chip when both are set.
    pub fn active_tab(&self) -> Option<&str> {
        self.filters.tab.as_deref().or(self.selected_tab.as_deref())
    }

    pub fn is_historical(&self) -> bool {
        self.historical.is_some()
    }

    pub fn view_items(&self) -> &[StashItem] {
        match &self.historical {
            Some(snapshot) => &snapshot.items,
            None => &self.data.items,
        }
    }

    pub fn view_tabs(&self) -> &[StashTab] {
        match &self.historical {
            Some(snapshot) => &snapshot.tabs,
            None => &self.data.tabs,
        }
    }

    pub fn view_rate(&self) -> f64 {
        match &self.historical {
            Some(snapshot) => snapshot.divine_rate_chaos,
            None => self.prices.chaos_per_divine,
        }
    }

    pub fn sync_enabled(&self) -> bool {
        !self.is_historical()
    }

    /// Show a snapshot loaded from SQLite. The live data stays untouched for the way back.
    pub fn show_snapshot(&mut self, snapshot: Snapshot) {
        self.selected_snapshot = snapshot.id;
        self.historical = Some(snapshot);
        self.view = ViewMode::Tabs;
        self.selected_tab = None;
        self.search.clear();
        self.search_focused = false;
        self.filters.clear();
        self.filters_open = false;
        self.excluded.clear();
        self.scroll = 0;
        self.row_cursor = 0;
        self.hovered_chart = None;
        self.status_message = None;
        self.status_message_until = None;
        self.status_error = None;
    }

    pub fn exit_snapshot(&mut self) {
        self.historical = None;
        self.selected_snapshot = None;
        self.selected_tab = None;
        self.scroll = 0;
        self.row_cursor = 0;
        self.hovered_chart = None;
        self.set_message("Back to live data", self.now);
    }

    /// Points used by the chart and range summary for the current tab selection.
    pub fn series(&self) -> &[SnapshotPoint] {
        if self.is_historical() {
            return &[];
        }
        match self.active_tab() {
            Some(tab) => self
                .history
                .by_tab
                .get(tab)
                .map(Vec::as_slice)
                .unwrap_or(&self.history.all),
            None => &self.history.all,
        }
    }

    pub fn summary(&self) -> Option<&RangeSummary> {
        if self.is_historical() {
            return None;
        }
        let summaries = match self.active_tab() {
            Some(tab) => self.tab_summaries.get(tab).unwrap_or(&self.summaries),
            None => &self.summaries,
        };
        summaries.iter().find(|summary| summary.range == self.range)
    }

    /// Items after every table filter. Checkbox exclusions affect totals, not row visibility.
    pub fn visible_items(&self) -> Vec<&StashItem> {
        let search = self.search.to_lowercase();
        let tab = self.active_tab();
        let mut items: Vec<&StashItem> = self
            .view_items()
            .iter()
            .filter(|item| match tab {
                Some(tab) => item.tab == tab,
                None => true,
            })
            .filter(|item| match &self.filters.category {
                Some(category) => item.category == *category,
                None => true,
            })
            .filter(|item| item.total_chaos() >= self.filters.min_total_chaos)
            .filter(|item| search.is_empty() || item.name.to_lowercase().contains(&search))
            .collect();

        items.sort_by(|left, right| {
            let ordering = match self.sort.column {
                SortColumn::Name => left.name.cmp(&right.name),
                SortColumn::Tab => left.tab.cmp(&right.tab),
                SortColumn::Quantity => left.quantity.cmp(&right.quantity),
                SortColumn::Price => left.unit_price_chaos.total_cmp(&right.unit_price_chaos),
                SortColumn::Total => left.total_chaos().total_cmp(&right.total_chaos()),
            };
            let ordering = if self.sort.descending {
                ordering.reverse()
            } else {
                ordering
            };
            // Deterministic tie-break: name ascending regardless of the primary direction.
            ordering.then_with(|| left.name.cmp(&right.name))
        });
        items
    }

    pub fn tabs(&self) -> &[StashTab] {
        self.view_tabs()
    }

    /// Tablet rows after the search, tag filter and selected tablet types.
    pub fn visible_tablet_tokens(&self) -> Vec<&crate::tablets::TabletToken> {
        match &self.tablet_catalog {
            Some(catalog) => catalog.visible_for(
                &self.tablet_search,
                self.tablet_tag.as_deref(),
                self.tablet_builder.types,
            ),
            None => Vec::new(),
        }
    }

    /// Waystone rows after the search filter, sorted by display text.
    pub fn visible_waystone_tokens(&self) -> Vec<&crate::tablets::TabletToken> {
        match &self.waystone_catalog {
            Some(catalog) => catalog.visible(&self.waystone_search, None),
            None => Vec::new(),
        }
    }

    /// PoE 1 gem rows after the search and type filters.
    pub fn visible_poe1_gems(&self) -> Vec<&crate::poe1_gems::GemToken> {
        match &self.poe1_gems_catalog {
            Some(catalog) => catalog
                .visible(
                    &self.poe1_gems_search,
                    self.poe1_gems_builder.show_skills,
                    self.poe1_gems_builder.show_supports,
                    self.poe1_gems_builder.support_type == GemsSupportType::Awakened,
                )
                .into_iter()
                // poe.re still carries old/internal gem entries that are not real current gems.
                // They have no poedb icon, so hide them rather than showing a placeholder row.
                .filter(|token| crate::poe1_gem_icons::icon_url(&token.raw_text).is_some())
                .collect(),
            None => Vec::new(),
        }
    }

    /// PoE 1 map mods for the "I don't want these" column.
    pub fn visible_poe1_map_bad(&self) -> Vec<&crate::poe1_maps::MapToken> {
        match &self.poe1_map_catalog {
            Some(catalog) => catalog.visible(
                &self.poe1_maps_search,
                self.poe1_map_builder.display_nightmare_mods,
                true,
            ),
            None => Vec::new(),
        }
    }

    /// PoE 1 map mods for the "I want these" column.
    pub fn visible_poe1_map_good(&self) -> Vec<&crate::poe1_maps::MapToken> {
        match &self.poe1_map_catalog {
            Some(catalog) => catalog.visible(
                &self.poe1_maps_search,
                self.poe1_map_builder.display_nightmare_mods,
                false,
            ),
            None => Vec::new(),
        }
    }

    /// Display text for a PoE 1 numeric field, used by the renderer.
    pub fn poe1_number_text(&self, field: Poe1NumberField) -> String {
        poe1_number_value(self, field)
    }

    /// The regex for the page that is currently open, plus the label used in status messages.
    pub fn current_regex(&self) -> Option<(String, &'static str)> {
        match self.regex_mode {
            RegexMode::Tablets => self
                .tablet_catalog
                .as_ref()
                .map(|catalog| (self.tablet_builder.build_regex(catalog), "tablet")),
            RegexMode::Waystones => self
                .waystone_catalog
                .as_ref()
                .map(|catalog| (self.waystone_builder.build_regex(catalog), "waystone")),
            RegexMode::Vendor => Some((self.vendor_builder.build_regex(), "vendor")),
            RegexMode::Poe1Vendor => Some((self.poe1_vendor_builder.build_regex(), "vendor")),
            RegexMode::Poe1Gems => self
                .poe1_gems_catalog
                .as_ref()
                .map(|catalog| (self.poe1_gems_builder.build_regex(catalog), "gem")),
            RegexMode::Poe1MapMods => self
                .poe1_map_catalog
                .as_ref()
                .map(|catalog| (self.poe1_map_builder.build_regex(catalog), "map mod")),
        }
    }

    /// The number of characters to show in the footer copy confirmation, if it has not expired.
    pub fn regex_copy_flash(&self) -> Option<usize> {
        let until = self.regex_copy_until?;
        (self.now < until)
            .then_some(self.regex_copy_chars?)
            .filter(|chars| *chars > 0)
    }

    /// Clamp every regex list to its real visible height.
    pub fn clamp_regex_scroll(&mut self) {
        let tablet_rows = self.visible_tablet_tokens().len();
        self.tablet_scroll = self
            .tablet_scroll
            .min(tablet_rows.saturating_sub(self.tablet_list_rows.max(1)));
        let waystone_rows = self.visible_waystone_tokens().len();
        self.waystone_scroll = self
            .waystone_scroll
            .min(waystone_rows.saturating_sub(self.waystone_list_rows.max(1)));
        self.vendor_scroll = self.vendor_scroll.min(
            self.vendor_total_lines
                .saturating_sub(self.vendor_list_rows.max(1)),
        );
        let gems = self.visible_poe1_gems().len();
        let gem_slots = self.poe1_gems_list_rows.max(1) * self.poe1_gems_columns.max(1);
        self.poe1_gems_scroll = self.poe1_gems_scroll.min(gems.saturating_sub(gem_slots));
        let bad = self.visible_poe1_map_bad().len();
        self.poe1_maps_bad_scroll = self
            .poe1_maps_bad_scroll
            .min(bad.saturating_sub(self.poe1_maps_list_rows.max(1)));
        let good = self.visible_poe1_map_good().len();
        self.poe1_maps_good_scroll = self
            .poe1_maps_good_scroll
            .min(good.saturating_sub(self.poe1_maps_list_rows.max(1)));
        let vendor_rows = crate::poe1_vendor::POE1_VENDOR_COLUMNS
            .iter()
            .map(|column| column.len())
            .max()
            .unwrap_or(0);
        self.poe1_vendor_scroll = self
            .poe1_vendor_scroll
            .min(vendor_rows.saturating_sub(self.poe1_vendor_list_rows.max(1)));
    }

    /// Apply a finished regex-data load. This is called from the I/O loop only.
    pub fn apply_regex_result(
        &mut self,
        result: Result<crate::providers::tablets::RegexLoad, crate::providers::ProviderError>,
    ) {
        self.tablet_loading = false;
        self.tablet_force_refresh = false;
        match result {
            Ok(load) => {
                self.tablet_catalog = load.tablets;
                self.waystone_catalog = load.waystones;
                self.poe1_gems_catalog = load.gems;
                self.poe1_map_catalog = load.maps;
                self.tablet_stale = load.stale;
                self.tablet_local = load.local;
                self.tablet_error = None;
            }
            Err(error) => {
                self.tablet_error = Some(format!("Could not load regex data: {error}"));
            }
        }
    }

    /// Apply a finished saved-regex list load.
    pub fn apply_saved_regexes(
        &mut self,
        result: Result<Vec<crate::store::SavedRegex>, crate::store::StoreError>,
    ) {
        self.saved_regex_loading = false;
        match result {
            Ok(list) => {
                self.saved_regexes = list;
                self.saved_regex_error = None;
            }
            Err(error) => {
                self.saved_regex_error = Some(format!("Could not load saved regexes: {error}"));
            }
        }
        clamp_saved_regex(self);
    }

    /// Apply the background release check. A failure only logs; the UI simply has no button.
    pub fn apply_update_result(
        &mut self,
        result: Result<Option<crate::update::LatestRelease>, crate::update::UpdateError>,
    ) {
        self.pending_update_check = false;
        match result {
            Ok(Some(release)) => self.update_available = Some(release),
            Ok(None) => self.update_available = None,
            Err(error) => {
                tracing::warn!(%error, "GitHub release check failed");
                self.update_available = None;
            }
        }
    }

    pub fn categories(&self) -> Vec<String> {
        let mut categories: Vec<String> = self
            .view_items()
            .iter()
            .map(|item| item.category.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        categories.sort();
        categories
    }

    pub fn breakdown(&self) -> Vec<CategorySlice> {
        let items: Vec<StashItem> = self
            .visible_items()
            .into_iter()
            .filter(|item| !self.is_excluded(&item.name, &item.tab))
            .cloned()
            .collect();
        aggregate::breakdown(&items, self.view_rate())
    }

    pub fn visible_total_chaos(&self) -> f64 {
        self.visible_items()
            .into_iter()
            .filter(|item| !self.is_excluded(&item.name, &item.tab))
            .map(|item| item.total_chaos())
            .sum()
    }

    pub fn visible_total_divines(&self) -> Option<f64> {
        crate::money::to_divines(self.visible_total_chaos(), self.view_rate())
    }

    pub fn is_excluded(&self, name: &str, tab: &str) -> bool {
        self.excluded.contains(&(name.to_owned(), tab.to_owned()))
    }

    pub fn set_message(&mut self, message: impl Into<String>, now: Timestamp) {
        self.status_message = Some(message.into());
        self.status_message_until = Some(now + STATUS_MESSAGE_TTL.as_millis() as i64);
    }

    pub fn expire_status(&mut self, now: Timestamp) {
        if self.status_message_until.is_some_and(|until| until <= now) {
            self.status_message = None;
            self.status_message_until = None;
        }
    }

    fn set_history(&mut self, history: History, now: Timestamp) {
        self.summaries = Range::ALL
            .iter()
            .map(|range| summarize(&history.all, *range, now))
            .collect();
        self.tab_summaries = history
            .by_tab
            .iter()
            .map(|(tab, points)| {
                let summaries = Range::ALL
                    .iter()
                    .map(|range| summarize(points, *range, now))
                    .collect();
                (tab.clone(), summaries)
            })
            .collect();
        self.history = history;
        self.now = now;
    }

    pub fn apply_sync_success(
        &mut self,
        data: StashData,
        prices: PriceData,
        history: History,
        now: Timestamp,
        partial: Option<SyncError>,
        suspicious_confirmed: bool,
    ) {
        self.synced_at = data.synced_at;
        self.read_at = data.read_at;
        self.data = data;
        self.prices = prices;
        self.hovered_chart = None;
        self.set_history(history, now);
        self.syncing = false;
        self.pending_sync = false;
        self.suspicious = None;
        self.accept_suspicious = false;
        self.status_error = None;
        self.sync_throttle.record_success(now);
        if suspicious_confirmed {
            self.set_message("Suspicious result confirmed by a second sync", now);
        } else if let Some(partial) = partial {
            self.set_message(partial.status_text(), now);
        } else if self.is_live() {
            self.set_message("Stash synced just now", now);
        } else {
            self.set_message("Synced just now", now);
        }
        if let Some(tab) = &self.selected_tab
            && !self
                .data
                .tabs
                .iter()
                .any(|candidate| candidate.name == *tab)
        {
            self.selected_tab = None;
        }
    }

    /// A live read that matched the stored `lastSynced`: refresh the view, write nothing.
    pub fn apply_sync_no_new_data(
        &mut self,
        data: StashData,
        prices: PriceData,
        snapshot_id: i64,
        taken_at: Timestamp,
        now: Timestamp,
    ) {
        self.synced_at = taken_at;
        self.read_at = data.read_at;
        self.snapshot_id = Some(snapshot_id);
        self.data = data;
        self.prices = prices;
        self.hovered_chart = None;
        self.now = now;
        self.syncing = false;
        self.pending_sync = false;
        self.suspicious = None;
        self.accept_suspicious = false;
        self.status_error = None;
        self.sync_throttle.record_success(now);
        self.set_message(
            format!(
                "no new data since {} (the stash has not changed)",
                crate::timefmt::format_utc(taken_at)
            ),
            now,
        );
    }

    /// True for a live source that reads a real account (the official API). The archived Wealthy
    /// Exile source also counted; it is no longer reachable.
    pub fn is_live(&self) -> bool {
        self.source == "live" || self.source == "ggg"
    }

    pub fn apply_sync_suspicious(&mut self, pending: PendingSuspicion, now: Timestamp) {
        self.syncing = false;
        self.pending_sync = false;
        self.now = now;
        self.league = pending.league.clone();
        let total_chaos = pending.total_chaos;
        let previous_total_chaos = pending.previous_total_chaos;
        self.suspicious = Some(pending);
        self.status_error = None;
        self.set_message(
            format!(
                "Suspicious result held ({} vs previous {}) — click [Accept suspicious]",
                crate::money::format_value(total_chaos, 1.0),
                crate::money::format_value(previous_total_chaos, 1.0)
            ),
            now,
        );
    }

    pub fn apply_sync_failure(&mut self, error: SyncError, now: Timestamp) {
        self.syncing = false;
        self.pending_sync = false;
        self.now = now;
        self.status_error = Some(error.status_text());
        self.status_message = None;
        self.status_message_until = None;
        if error == SyncError::AuthExpired {
            // The archived Wealthy Exile flow is not reachable any more; the official source is
            // the only live one, so this always points at the OAuth login.
            self.status_error =
                Some("Path of Exile login required — run `wealthytui auth oauth login`".to_owned());
        }
        self.sync_throttle.record_error(&error, now);
        if error != SyncError::AuthExpired {
            self.sync_throttle.record_attempt(now);
        }
    }

    /// Clamp scroll/cursor after a resize or a filter change. `capacity` is the number of visible
    /// table rows.
    pub fn clamp_viewport(&mut self, capacity: usize) {
        let len = self.visible_items().len();
        if len == 0 {
            self.scroll = 0;
            self.row_cursor = 0;
            return;
        }
        let capacity = capacity.max(1);
        let max_scroll = len.saturating_sub(capacity);
        self.scroll = self.scroll.min(max_scroll);
        self.row_cursor = self.row_cursor.min(len - 1);
        if self.row_cursor < self.scroll {
            self.scroll = self.row_cursor;
        } else if self.row_cursor >= self.scroll + capacity {
            self.scroll = self.row_cursor + 1 - capacity;
        }
        self.scroll = self.scroll.min(max_scroll);
    }

    /// True when the current totals are narrowed by search/exclusions/filters (history is not).
    pub fn selection_narrowed(&self) -> bool {
        !self.search.is_empty() || !self.excluded.is_empty() || self.filters.is_active()
    }
}

/// Choose a league from the picker: switch the session, or explain why nothing changed.
fn choose_league(state: &mut AppState, league: String) {
    state.league_picker_open = false;
    if state.tracker_loading {
        state.set_message("Still reading the tab list…", state.now);
    } else if league == state.league && !state.tracker.tabs.is_empty() {
        state.set_message(format!("Already showing {league}"), state.now);
    } else {
        state.pending_league = Some(league);
    }
}

/// Keep the league picker cursor visible in its list.
pub(crate) fn clamp_league_picker_scroll(state: &mut AppState) {
    let len = state.leagues.len();
    if len == 0 {
        state.league_cursor = 0;
        state.league_scroll = 0;
        return;
    }
    state.league_cursor = state.league_cursor.min(len - 1);
    let max_scroll = len.saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS);
    state.league_scroll = state.league_scroll.min(max_scroll);
    if state.league_cursor < state.league_scroll {
        state.league_scroll = state.league_cursor;
    } else if state.league_cursor >= state.league_scroll + LEAGUE_PICKER_VISIBLE_ROWS {
        state.league_scroll = state.league_cursor + 1 - LEAGUE_PICKER_VISIBLE_ROWS;
    }
    state.league_scroll = state.league_scroll.min(max_scroll);
}

fn next_choice<T: Clone + PartialEq>(
    choices: &[Option<T>],
    current: Option<&T>,
    delta: i32,
) -> Option<T> {
    if choices.is_empty() {
        return None;
    }
    let current_index = choices
        .iter()
        .position(|choice| choice.as_ref() == current)
        .unwrap_or(0);
    let len = choices.len() as i32;
    let next = (current_index as i32 + delta).rem_euclid(len) as usize;
    choices[next].clone()
}

/// Pure state transition. No I/O, no time reads.
/// Commit the inline roll-value editor, if one is open.
fn commit_tablet_value(state: &mut AppState) {
    let Some(id) = state.tablet_value_focus.take() else {
        return;
    };
    let input = state.tablet_value_input.trim().to_owned();
    state.tablet_value_input.clear();
    if input.is_empty() {
        if let Some(selection) = state.tablet_builder.selection_mut(id) {
            selection.value = None;
        }
        return;
    }
    match input.parse::<u32>() {
        Ok(value) if value <= 999 => {
            if let Some(selection) = state.tablet_builder.selection_mut(id) {
                selection.value = Some(value);
            }
        }
        Ok(_) => state.set_message("Tablet roll values must be 0-999", state.now),
        Err(_) => state.set_message("Tablet roll values must be numbers", state.now),
    }
}

fn waystone_stat(builder: &WaystoneBuilder, field: WaystoneNumberField) -> &String {
    match field {
        WaystoneNumberField::ItemRarity => &builder.stats.item_rarity,
        WaystoneNumberField::PackSize => &builder.stats.pack_size,
        WaystoneNumberField::MonsterRarity => &builder.stats.monster_rarity,
        WaystoneNumberField::MonsterEffectiveness => &builder.stats.monster_effectiveness,
        WaystoneNumberField::WaystoneDropChance => &builder.stats.waystone_drop_chance,
    }
}

fn waystone_stat_mut(builder: &mut WaystoneBuilder, field: WaystoneNumberField) -> &mut String {
    match field {
        WaystoneNumberField::ItemRarity => &mut builder.stats.item_rarity,
        WaystoneNumberField::PackSize => &mut builder.stats.pack_size,
        WaystoneNumberField::MonsterRarity => &mut builder.stats.monster_rarity,
        WaystoneNumberField::MonsterEffectiveness => &mut builder.stats.monster_effectiveness,
        WaystoneNumberField::WaystoneDropChance => &mut builder.stats.waystone_drop_chance,
    }
}

/// Commit the waystone modifier roll-value editor, if one is open.
fn commit_waystone_value(state: &mut AppState) {
    let Some((target, id)) = state.waystone_value_focus.take() else {
        return;
    };
    let input = state.waystone_value_input.trim().to_owned();
    state.waystone_value_input.clear();
    if input.is_empty() {
        let selection = match target {
            WaystoneTarget::Wanted => state.waystone_builder.wanted_mut(id),
            WaystoneTarget::Unwanted => state.waystone_builder.unwanted_mut(id),
        };
        if let Some(selection) = selection {
            selection.value = None;
        }
        return;
    }
    match input.parse::<u32>() {
        Ok(value) if value <= 999 => {
            let selection = match target {
                WaystoneTarget::Wanted => state.waystone_builder.wanted_mut(id),
                WaystoneTarget::Unwanted => state.waystone_builder.unwanted_mut(id),
            };
            if let Some(selection) = selection {
                selection.value = Some(value);
            }
        }
        Ok(_) => state.set_message("Waystone roll values must be 0-999", state.now),
        Err(_) => state.set_message("Waystone roll values must be numbers", state.now),
    }
}

/// Commit the focused numeric yield field.
fn commit_waystone_number(state: &mut AppState) {
    let Some(field) = state.waystone_number_focus.take() else {
        return;
    };
    let input = state.waystone_number_input.trim().to_owned();
    state.waystone_number_input.clear();
    if input.is_empty() {
        waystone_stat_mut(&mut state.waystone_builder, field).clear();
        return;
    }
    match input.parse::<u32>() {
        Ok(value) if value <= 999 => {
            *waystone_stat_mut(&mut state.waystone_builder, field) = value.to_string();
        }
        Ok(_) => state.set_message("Waystone values must be 0-999", state.now),
        Err(_) => state.set_message("Waystone values must be numbers", state.now),
    }
}

fn vendor_level(builder: &VendorBuilder, field: VendorNumberField) -> u8 {
    let group = builder.selected_group();
    match field {
        VendorNumberField::ItemLevelMin => group.item_level_min,
        VendorNumberField::ItemLevelMax => group.item_level_max,
        VendorNumberField::CharacterLevelMin => group.character_level_min,
        VendorNumberField::CharacterLevelMax => group.character_level_max,
    }
}

fn set_vendor_level(builder: &mut VendorBuilder, field: VendorNumberField, value: u8) {
    let group = builder.selected_group_mut();
    match field {
        VendorNumberField::ItemLevelMin => group.item_level_min = value,
        VendorNumberField::ItemLevelMax => group.item_level_max = value,
        VendorNumberField::CharacterLevelMin => group.character_level_min = value,
        VendorNumberField::CharacterLevelMax => group.character_level_max = value,
    }
}

/// Commit the focused vendor level field.
fn commit_vendor_level(state: &mut AppState) {
    let Some(field) = state.vendor_number_focus.take() else {
        return;
    };
    let input = state.vendor_number_input.trim().to_owned();
    state.vendor_number_input.clear();
    if input.is_empty() {
        set_vendor_level(&mut state.vendor_builder, field, 0);
        return;
    }
    match input.parse::<u8>() {
        Ok(value) if value <= 99 => set_vendor_level(&mut state.vendor_builder, field, value),
        Ok(_) => state.set_message("Vendor levels must be 0-99", state.now),
        Err(_) => state.set_message("Vendor levels must be numbers", state.now),
    }
}

fn close_saved_regex(state: &mut AppState) {
    state.saved_regex_open = false;
    state.saved_regex_naming = false;
    state.saved_regex_name_input.clear();
    state.saved_regex_draft = None;
}

fn clamp_saved_regex(state: &mut AppState) {
    let last = state.saved_regexes.len().saturating_sub(1);
    state.saved_regex_cursor = state.saved_regex_cursor.min(last);
    let rows = SAVED_REGEX_VISIBLE_ROWS.max(1);
    let max = state.saved_regexes.len().saturating_sub(rows);
    state.saved_regex_scroll = state.saved_regex_scroll.min(max);
    if state.saved_regex_cursor < state.saved_regex_scroll {
        state.saved_regex_scroll = state.saved_regex_cursor;
    } else if state.saved_regex_cursor >= state.saved_regex_scroll + rows {
        state.saved_regex_scroll = state.saved_regex_cursor + 1 - rows;
    }
}

fn copy_saved_regex(state: &mut AppState, id: i64) {
    let Some(regex) = state
        .saved_regexes
        .iter()
        .find(|saved| saved.id == id)
        .map(|saved| saved.regex.clone())
    else {
        state.set_message("That saved regex is no longer in the list", state.now);
        return;
    };
    copy_regex_text(state, &regex, "saved");
}

fn copy_regex_text(state: &mut AppState, regex: &str, label: &str) {
    let length = regex.chars().count();
    state.pending_clipboard = Some(regex.to_owned());
    state.regex_copy_until = Some(state.now.saturating_add(REGEX_COPY_FLASH_MS));
    state.regex_copy_chars = Some(length);
    if length > crate::tablets::MAX_REGEX_LEN {
        state.set_message(
            format!(
                "Copied {length} chars — over the {} limit",
                crate::tablets::MAX_REGEX_LEN
            ),
            state.now,
        );
    } else {
        state.set_message(format!("Copied {label} regex ({length} chars)"), state.now);
    }
}

/// Commit every inline editor, whichever regex page is open.
fn commit_regex_editors(state: &mut AppState) {
    commit_tablet_value(state);
    commit_waystone_value(state);
    commit_waystone_number(state);
    commit_vendor_level(state);
    commit_poe1_number(state);
}

fn regex_data_missing(state: &AppState) -> bool {
    match state.regex_mode {
        RegexMode::Vendor | RegexMode::Poe1Vendor => false,
        RegexMode::Poe1Gems => state.poe1_gems_catalog.is_none(),
        RegexMode::Poe1MapMods => state.poe1_map_catalog.is_none(),
        RegexMode::Tablets | RegexMode::Waystones => {
            state.tablet_catalog.is_none() || state.waystone_catalog.is_none()
        }
    }
}

fn begin_regex_load(state: &mut AppState, force: bool) {
    if state.tablet_loading {
        return;
    }
    state.tablet_pending_load = true;
    state.tablet_force_refresh = force;
    state.tablet_loading = true;
    state.set_message(
        if force {
            "Refreshing regex data from poe.re…"
        } else {
            "Loading regex data from poe.re…"
        },
        state.now,
    );
}

fn poe1_number_value(state: &AppState, field: Poe1NumberField) -> String {
    let vendor = &state.poe1_vendor_builder;
    let gems = &state.poe1_gems_builder;
    let map = &state.poe1_map_builder;
    let value = match field {
        Poe1NumberField::VendorSpecRed => vendor.spec_colour('r'),
        Poe1NumberField::VendorSpecGreen => vendor.spec_colour('g'),
        Poe1NumberField::VendorSpecBlue => vendor.spec_colour('b'),
        Poe1NumberField::GemLevelMin => return gems.level_min.clone(),
        Poe1NumberField::GemLevelMax => return gems.level_max.clone(),
        Poe1NumberField::GemQualityMin => return gems.quality_min.clone(),
        Poe1NumberField::GemQualityMax => return gems.quality_max.clone(),
        Poe1NumberField::MapQuantity => return map.quantity.clone(),
        Poe1NumberField::MapPackSize => return map.pack_size.clone(),
        Poe1NumberField::MapItemRarity => return map.item_rarity.clone(),
        Poe1NumberField::MapCurrency => return map.currency.clone(),
        Poe1NumberField::MapScarab => return map.scarab.clone(),
        Poe1NumberField::MapDivination => return map.divination.clone(),
        Poe1NumberField::MapDropChance => return map.map_drop_chance.clone(),
        Poe1NumberField::MapQualityRegular => return map.quality.regular.clone(),
        Poe1NumberField::MapQualityPackSize => return map.quality.pack_size.clone(),
        Poe1NumberField::MapQualityRarity => return map.quality.rarity.clone(),
        Poe1NumberField::MapQualityCurrency => return map.quality.currency.clone(),
        Poe1NumberField::MapQualityDivination => return map.quality.divination.clone(),
        Poe1NumberField::MapQualityScarab => return map.quality.scarab.clone(),
    };
    value.map(|value| value.to_string()).unwrap_or_default()
}

fn clamped_number(text: &str, min: u32, max: u32) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    text.parse::<u32>()
        .map(|value| value.clamp(min, max).to_string())
        .unwrap_or_default()
}

fn set_poe1_number(state: &mut AppState, field: Poe1NumberField, text: &str) {
    match field {
        Poe1NumberField::VendorSpecRed => {
            let value = text.trim().parse::<u8>().ok().filter(|value| *value > 0);
            state.poe1_vendor_builder.set_spec_colour('r', value);
        }
        Poe1NumberField::VendorSpecGreen => {
            let value = text.trim().parse::<u8>().ok().filter(|value| *value > 0);
            state.poe1_vendor_builder.set_spec_colour('g', value);
        }
        Poe1NumberField::VendorSpecBlue => {
            let value = text.trim().parse::<u8>().ok().filter(|value| *value > 0);
            state.poe1_vendor_builder.set_spec_colour('b', value);
        }
        Poe1NumberField::GemLevelMin => {
            state.poe1_gems_builder.level_min = clamped_number(text, 1, 21);
        }
        Poe1NumberField::GemLevelMax => {
            state.poe1_gems_builder.level_max = clamped_number(text, 1, 21);
        }
        Poe1NumberField::GemQualityMin => {
            state.poe1_gems_builder.quality_min = clamped_number(text, 0, 23);
        }
        Poe1NumberField::GemQualityMax => {
            state.poe1_gems_builder.quality_max = clamped_number(text, 0, 23);
        }
        Poe1NumberField::MapQuantity => {
            state.poe1_map_builder.quantity = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapPackSize => {
            state.poe1_map_builder.pack_size = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapItemRarity => {
            state.poe1_map_builder.item_rarity = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapCurrency => {
            state.poe1_map_builder.currency = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapScarab => {
            state.poe1_map_builder.scarab = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapDivination => {
            state.poe1_map_builder.divination = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapDropChance => {
            state.poe1_map_builder.map_drop_chance = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapQualityRegular => {
            state.poe1_map_builder.quality.regular = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapQualityPackSize => {
            state.poe1_map_builder.quality.pack_size = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapQualityRarity => {
            state.poe1_map_builder.quality.rarity = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapQualityCurrency => {
            state.poe1_map_builder.quality.currency = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapQualityDivination => {
            state.poe1_map_builder.quality.divination = clamped_number(text, 0, 999);
        }
        Poe1NumberField::MapQualityScarab => {
            state.poe1_map_builder.quality.scarab = clamped_number(text, 0, 999);
        }
    }
}

fn commit_poe1_number(state: &mut AppState) {
    let Some(field) = state.poe1_number_focus.take() else {
        return;
    };
    let text = state.poe1_number_input.trim().to_owned();
    state.poe1_number_input.clear();
    set_poe1_number(state, field, &text);
}

pub fn update(state: &mut AppState, action: Action) {
    match action {
        Action::Quit | Action::ScrollTarget => {}
        Action::SetChartMode(mode) => {
            state.chart_mode = mode;
            state.hovered_chart = None;
        }
        Action::SetBreakdownMode(mode) => state.breakdown_mode = mode,
        Action::HoverBreakdown(category) => state.hovered_breakdown = category,
        Action::HoverChip(chip) => state.hovered_chip = chip,
        Action::HoverChart(hover) => state.hovered_chart = hover,
        Action::HoverPriceHistory(hover) => state.hovered_history = hover,
        Action::FilterByCategory(category) => {
            if state.filters.category.as_deref() == Some(category.as_str()) {
                state.filters.category = None;
                state.set_message("Showing all categories", state.now);
            } else {
                // "Every tracked item of that sort" means dropping the other narrowings:
                // tab chip, search text, minimum value and tab filter.
                state.filters.clear();
                state.filters.category = Some(category.clone());
                state.set_message(format!("Showing {category}"), state.now);
            }
            state.selected_tab = None;
            state.search.clear();
            state.search_focused = false;
            state.view = ViewMode::Tabs;
            state.scroll = 0;
            state.row_cursor = 0;
        }
        Action::SetRange(range) => {
            state.range = range;
            state.hovered_chart = None;
        }
        Action::SetView(view) => {
            state.view = view;
            state.scroll = 0;
            state.hovered_chart = None;
        }
        Action::SelectTab(tab) => {
            state.selected_tab = tab;
            state.filters.tab = None;
            state.scroll = 0;
            state.row_cursor = 0;
            state.hovered_chart = None;
        }
        Action::CycleTab(delta) => {
            let mut choices: Vec<Option<String>> = vec![None];
            choices.extend(state.data.tabs.iter().map(|tab| Some(tab.name.clone())));
            let next = next_choice(&choices, state.selected_tab.as_ref(), delta);
            state.selected_tab = next;
            state.filters.tab = None;
            state.scroll = 0;
            state.row_cursor = 0;
            state.hovered_chart = None;
        }
        Action::Sort(column) => {
            if state.sort.column == column {
                state.sort.descending = !state.sort.descending;
            } else {
                state.sort = SortState {
                    column,
                    descending: column.numeric(),
                };
            }
        }
        Action::CycleSort => {
            let next = match state.sort.column {
                SortColumn::Name => SortColumn::Tab,
                SortColumn::Tab => SortColumn::Quantity,
                SortColumn::Quantity => SortColumn::Price,
                SortColumn::Price => SortColumn::Total,
                SortColumn::Total => SortColumn::Name,
            };
            state.sort = SortState {
                column: next,
                descending: next.numeric(),
            };
        }
        Action::ReverseSort => state.sort.descending = !state.sort.descending,
        Action::ToggleRow(name, tab) => {
            let key = (name, tab);
            if !state.excluded.remove(&key) {
                state.excluded.insert(key);
            }
        }
        Action::ToggleAll => {
            let visible: Vec<(String, String)> = state
                .visible_items()
                .iter()
                .map(|item| (item.name.clone(), item.tab.clone()))
                .collect();
            let all_included = visible.iter().all(|key| !state.excluded.contains(key));
            for key in visible {
                if all_included {
                    state.excluded.insert(key);
                } else {
                    state.excluded.remove(&key);
                }
            }
        }
        Action::MoveCursor(delta) => {
            if state.view == ViewMode::Snapshots {
                let mut points: Vec<SnapshotPoint> = state
                    .series()
                    .iter()
                    .filter(|point| point.taken_at <= state.now)
                    .cloned()
                    .collect();
                points.sort_by_key(|point| point.taken_at);
                if points.is_empty() {
                    state.selected_snapshot = None;
                } else {
                    let current = state
                        .selected_snapshot
                        .and_then(|id| points.iter().position(|point| point.id == id))
                        .unwrap_or(points.len() - 1);
                    let next = (current as i32 + delta).clamp(0, points.len() as i32 - 1) as usize;
                    state.selected_snapshot = Some(points[next].id);
                }
                return;
            }
            let len = state.visible_items().len();
            if len == 0 {
                state.row_cursor = 0;
            } else {
                let current = state.row_cursor as i32 + delta;
                state.row_cursor = current.clamp(0, len as i32 - 1) as usize;
                if state.row_cursor >= state.scroll + 10 {
                    state.scroll = state.row_cursor.saturating_sub(9);
                } else if state.row_cursor < state.scroll {
                    state.scroll = state.row_cursor;
                }
            }
        }
        Action::ToggleCursor => {
            if let Some(item) = state.visible_items().get(state.row_cursor) {
                update(
                    state,
                    Action::ToggleRow(item.name.clone(), item.tab.clone()),
                );
            }
        }
        Action::SelectRow(index) => {
            state.row_cursor = index;
            if let Some(item) = state.visible_items().get(index) {
                let name = item.name.clone();
                state.pending_clipboard = Some(name.clone());
                state.set_message(format!("Copied {name}"), state.now);
            }
        }
        Action::OpenPriceHistory(index) => {
            let items = state.visible_items();
            let Some(item) = items.get(index) else {
                return;
            };
            let league = state
                .historical
                .as_ref()
                .map(|snapshot| snapshot.league.clone())
                .unwrap_or_else(|| state.league.clone());
            let request = crate::history::HistoryRequest {
                game: state.game,
                league,
                item_name: item.name.clone(),
                category: item.category.clone(),
                unit_price_chaos: item.unit_price_chaos,
                chaos_per_divine: state.view_rate(),
                now: state.now,
                reference: state.prices.history_for(&item.name).cloned(),
            };
            state.history_generation = state.history_generation.wrapping_add(1);
            state.hovered_history = None;
            let generation = state.history_generation;
            let key = request.cache_key();
            let cached = state
                .history_cache
                .get(&key)
                .filter(|(fetched_at, _)| {
                    state.now.saturating_sub(*fetched_at) < HISTORY_CACHE_TTL_MS
                })
                .map(|(_, history)| history.clone());
            state.pending_history = None;
            if let Some(history) = cached {
                state.price_history = Some(PriceHistoryPopup {
                    request,
                    generation,
                    phase: HistoryPhase::Loaded(history),
                });
            } else {
                state.pending_history = Some(request.clone());
                state.price_history = Some(PriceHistoryPopup {
                    request,
                    generation,
                    phase: HistoryPhase::Loading,
                });
            }
        }
        Action::ClosePriceHistory => {
            state.price_history = None;
            state.pending_history = None;
            state.hovered_history = None;
        }
        Action::RetryPriceHistory => {
            let Some(popup) = state.price_history.as_ref() else {
                return;
            };
            state.history_generation = state.history_generation.wrapping_add(1);
            state.hovered_history = None;
            let generation = state.history_generation;
            let request = popup.request.clone();
            state.price_history = Some(PriceHistoryPopup {
                request: request.clone(),
                generation,
                phase: HistoryPhase::Loading,
            });
            state.pending_history = Some(request);
        }
        Action::ScrollBy(delta) => {
            let len = state.visible_items().len();
            let next = state.scroll as i32 + delta;
            state.scroll = next.clamp(0, len.saturating_sub(1) as i32) as usize;
        }
        Action::ScrollTop => state.scroll = 0,
        Action::ScrollBottom => {
            state.scroll = state.visible_items().len().saturating_sub(1);
        }
        Action::FocusSearch => {
            state.search_focused = true;
            state.filters_open = false;
        }
        Action::BlurSearch => state.search_focused = false,
        Action::SearchInput(character) => {
            state.search.push(character);
            state.scroll = 0;
            state.row_cursor = 0;
        }
        Action::SearchBackspace => {
            state.search.pop();
            state.scroll = 0;
            state.row_cursor = 0;
        }
        Action::ToggleFilters => {
            state.filters_open = !state.filters_open;
            state.search_focused = false;
            if state.filters_open {
                state.settings_open = false;
                state.tracker_open = false;
                state.league_picker_open = false;
                state.regex_open = false;
                state.filters.min_input = if state.filters.min_total_chaos > 0.0 {
                    format!("{}", state.filters.min_total_chaos)
                } else {
                    String::new()
                };
            }
        }
        Action::ToggleTabTracker => {
            if state.is_historical() {
                state.set_message("Tracking is disabled while viewing a snapshot", state.now);
            } else {
                state.tracker_open = !state.tracker_open;
                state.search_focused = false;
                if state.tracker_open {
                    state.filters_open = false;
                    state.settings_open = false;
                    state.regex_open = false;
                    state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
                    // A tracker built from a synced snapshot only knows the tracked tabs. Fetch
                    // the league's full list when this session has not read it yet; after a fetch
                    // (or within the same session) the list is already complete.
                    if !state.tracker_fetched && !state.tracker_loading {
                        state.tracker_refresh_requested = true;
                    }
                } else {
                    state.league_picker_open = false;
                }
            }
        }
        Action::ToggleRegex => {
            if state.regex_open {
                commit_regex_editors(state);
                close_saved_regex(state);
                state.regex_open = false;
            } else {
                state.regex_open = true;
                state.search_focused = false;
                state.filters_open = false;
                state.settings_open = false;
                state.tracker_open = false;
                state.league_picker_open = false;
                if !RegexMode::for_game(state.game).contains(&state.regex_mode) {
                    state.regex_mode = RegexMode::default_for_game(state.game);
                }
                if regex_data_missing(state) {
                    begin_regex_load(state, false);
                }
            }
        }
        Action::RegexClose => {
            commit_regex_editors(state);
            close_saved_regex(state);
            state.regex_open = false;
        }
        Action::RegexRetry => {
            if state.tablet_loading {
                return;
            }
            state.tablet_error = None;
            begin_regex_load(state, false);
        }
        Action::RegexRefresh => {
            if state.tablet_loading {
                return;
            }
            state.tablet_error = None;
            begin_regex_load(state, true);
        }
        Action::TabletFocusSearch => {
            commit_tablet_value(state);
            state.tablet_search_focused = true;
        }
        Action::TabletBlurSearch => state.tablet_search_focused = false,
        Action::TabletSearchInput(character) => {
            state.tablet_search.push(character);
            state.tablet_scroll = 0;
        }
        Action::TabletSearchBackspace => {
            state.tablet_search.pop();
            state.tablet_scroll = 0;
        }
        Action::TabletSetTag(tag) => {
            state.tablet_tag = tag;
            state.tablet_scroll = 0;
        }
        Action::TabletToggleRarity(rarity) => state.tablet_builder.rarities.toggle(rarity),
        Action::TabletToggleType(kind) => {
            state.tablet_builder.types.toggle(kind);
            state.tablet_scroll = 0;
        }
        Action::TabletToggleAffix(id) => {
            commit_tablet_value(state);
            state.tablet_builder.toggle_affix(id);
            if !state.tablet_builder.is_selected(id) && state.tablet_value_focus == Some(id) {
                state.tablet_value_focus = None;
                state.tablet_value_input.clear();
            }
        }
        Action::TabletSetMatchAll(all) => state.tablet_builder.match_all = all,
        Action::TabletToggleRound10 => state.tablet_builder.round10 = !state.tablet_builder.round10,
        Action::TabletUsesStep(delta) => {
            state.tablet_builder.min_uses = match (state.tablet_builder.min_uses, delta.signum()) {
                (None, 1) => Some(1),
                (None, _) => Some(18),
                (Some(1), -1) => None,
                (Some(18), 1) => None,
                (Some(value), 1) => Some((value + 1).min(18)),
                (Some(value), -1) => Some(value.saturating_sub(1).max(1)),
                (Some(value), _) => Some(value),
            };
        }
        Action::TabletFocusValue(id) => {
            commit_tablet_value(state);
            let has_range = state
                .tablet_catalog
                .as_ref()
                .and_then(|catalog| catalog.token(id))
                .is_some_and(|token| !token.ranges.is_empty());
            if has_range && state.tablet_builder.is_selected(id) {
                state.tablet_search_focused = false;
                state.tablet_value_input = state
                    .tablet_builder
                    .selection_mut(id)
                    .and_then(|selection| selection.value)
                    .map(|value| value.to_string())
                    .unwrap_or_default();
                state.tablet_value_focus = Some(id);
            }
        }
        Action::TabletValueInput(character) => {
            if state.tablet_value_focus.is_some()
                && character.is_ascii_digit()
                && state.tablet_value_input.len() < 3
            {
                state.tablet_value_input.push(character);
            }
        }
        Action::TabletValueBackspace => {
            if state.tablet_value_focus.is_some() {
                state.tablet_value_input.pop();
            }
        }
        Action::TabletValueCommit => commit_tablet_value(state),
        Action::TabletValueCancel => {
            state.tablet_value_focus = None;
            state.tablet_value_input.clear();
        }
        Action::TabletClear => {
            commit_tablet_value(state);
            state.tablet_builder.reset();
            state.tablet_search.clear();
            state.tablet_search_focused = false;
            state.tablet_tag = None;
            state.tablet_scroll = 0;
        }
        Action::SetRegexMode(mode) => {
            commit_regex_editors(state);
            close_saved_regex(state);
            if !RegexMode::for_game(state.game).contains(&mode) {
                return;
            }
            state.regex_mode = mode;
            state.tablet_search_focused = false;
            state.waystone_search_focused = false;
            state.vendor_search_focused = false;
            state.poe1_gems_search_focused = false;
            state.poe1_maps_search_focused = false;
            if regex_data_missing(state) {
                begin_regex_load(state, false);
            }
        }
        Action::WaystoneFocusSearch => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            state.waystone_search_focused = true;
            state.tablet_search_focused = false;
        }
        Action::WaystoneBlurSearch => state.waystone_search_focused = false,
        Action::WaystoneSearchInput(character) => {
            state.waystone_search.push(character);
            state.waystone_scroll = 0;
        }
        Action::WaystoneSearchBackspace => {
            state.waystone_search.pop();
            state.waystone_scroll = 0;
        }
        Action::WaystoneToggleRarity(rarity) => state.waystone_builder.rarities.toggle(rarity),
        Action::WaystoneToggleState(kind) => {
            let current = match kind {
                WaystoneState::Corrupted => state.waystone_builder.state.corrupted,
                WaystoneState::Uncorrupted => state.waystone_builder.state.uncorrupted,
                WaystoneState::Delirious => state.waystone_builder.state.delirious,
            };
            match kind {
                WaystoneState::Corrupted => state.waystone_builder.state.corrupted = !current,
                WaystoneState::Uncorrupted => state.waystone_builder.state.uncorrupted = !current,
                WaystoneState::Delirious => state.waystone_builder.state.delirious = !current,
            }
        }
        Action::WaystoneToggleRound10 => {
            state.waystone_builder.round10 = !state.waystone_builder.round10
        }
        Action::WaystoneSetMatch(mode) => state.waystone_builder.wanted_match = mode,
        Action::WaystoneSetTarget(target) => {
            commit_waystone_value(state);
            state.waystone_target = target;
        }
        Action::WaystoneToggleMod(id) => {
            commit_waystone_value(state);
            match state.waystone_target {
                WaystoneTarget::Wanted => {
                    if state.waystone_builder.is_wanted(id) {
                        state.waystone_builder.remove_wanted(id);
                    } else {
                        state.waystone_builder.remove_unwanted(id);
                        state.waystone_builder.toggle_wanted(id);
                    }
                }
                WaystoneTarget::Unwanted => {
                    if state.waystone_builder.is_unwanted(id) {
                        state.waystone_builder.remove_unwanted(id);
                    } else {
                        state.waystone_builder.remove_wanted(id);
                        state.waystone_builder.toggle_unwanted(id);
                    }
                }
            }
            let still_selected = match state.waystone_target {
                WaystoneTarget::Wanted => state.waystone_builder.is_wanted(id),
                WaystoneTarget::Unwanted => state.waystone_builder.is_unwanted(id),
            };
            if !still_selected && state.waystone_value_focus == Some((state.waystone_target, id)) {
                state.waystone_value_focus = None;
                state.waystone_value_input.clear();
            }
        }
        Action::WaystoneFocusValue(id) => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            let target = state.waystone_target;
            let selected = match target {
                WaystoneTarget::Wanted => state.waystone_builder.is_wanted(id),
                WaystoneTarget::Unwanted => state.waystone_builder.is_unwanted(id),
            };
            let has_range = state
                .waystone_catalog
                .as_ref()
                .and_then(|catalog| catalog.token(id))
                .is_some_and(|token| !token.ranges.is_empty());
            if selected && has_range {
                state.waystone_search_focused = false;
                state.waystone_value_input = match target {
                    WaystoneTarget::Wanted => state.waystone_builder.wanted_value(id),
                    WaystoneTarget::Unwanted => state.waystone_builder.unwanted_value(id),
                }
                .map(|value| value.to_string())
                .unwrap_or_default();
                state.waystone_value_focus = Some((target, id));
            }
        }
        Action::WaystoneValueInput(character) => {
            if state.waystone_value_focus.is_some()
                && character.is_ascii_digit()
                && state.waystone_value_input.len() < 3
            {
                state.waystone_value_input.push(character);
            }
        }
        Action::WaystoneValueBackspace => {
            if state.waystone_value_focus.is_some() {
                state.waystone_value_input.pop();
            }
        }
        Action::WaystoneValueCommit => commit_waystone_value(state),
        Action::WaystoneValueCancel => {
            state.waystone_value_focus = None;
            state.waystone_value_input.clear();
        }
        Action::WaystoneFocusNumber(field) => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            state.waystone_search_focused = false;
            state.waystone_value_focus = None;
            state.waystone_number_input = waystone_stat(&state.waystone_builder, field).clone();
            state.waystone_number_focus = Some(field);
        }
        Action::WaystoneNumberInput(character) => {
            if state.waystone_number_focus.is_some()
                && character.is_ascii_digit()
                && state.waystone_number_input.len() < 3
            {
                state.waystone_number_input.push(character);
            }
        }
        Action::WaystoneNumberBackspace => {
            if state.waystone_number_focus.is_some() {
                state.waystone_number_input.pop();
            }
        }
        Action::WaystoneNumberCommit => commit_waystone_number(state),
        Action::WaystoneNumberCancel => {
            state.waystone_number_focus = None;
            state.waystone_number_input.clear();
        }
        Action::WaystoneTierStep(field, delta) => {
            let min = state.waystone_builder.tier_min as i32;
            let max = state.waystone_builder.tier_max as i32;
            match field {
                WaystoneTierField::Min => {
                    state.waystone_builder.tier_min = (min + delta).clamp(1, max.max(1)) as u8;
                }
                WaystoneTierField::Max => {
                    state.waystone_builder.tier_max =
                        (max + delta).clamp(min.clamp(1, 16), 16) as u8;
                }
            }
        }
        Action::WaystoneReviveStep(field, delta) => {
            let min = state.waystone_builder.revives_min as i32;
            let max = state.waystone_builder.revives_max as i32;
            match field {
                WaystoneReviveField::Min => {
                    state.waystone_builder.revives_min = (min + delta).clamp(0, max.max(0)) as u8;
                }
                WaystoneReviveField::Max => {
                    state.waystone_builder.revives_max = (max + delta).clamp(min.max(0), 6) as u8;
                }
            }
        }
        Action::WaystoneClear => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            state.waystone_builder.reset();
            state.waystone_search.clear();
            state.waystone_search_focused = false;
            state.waystone_target = WaystoneTarget::Wanted;
            state.waystone_scroll = 0;
        }
        Action::WaystoneScrollTarget => {}
        Action::WaystoneScroll(delta) => {
            let rows = state.visible_waystone_tokens().len();
            let max = rows.saturating_sub(state.waystone_list_rows.max(1));
            state.waystone_scroll =
                (state.waystone_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::VendorToggle(toggle) => {
            let selected = toggle.is_set(state.vendor_builder.selected_group());
            toggle.set(state.vendor_builder.selected_group_mut(), !selected);
        }
        Action::VendorSetCondition(condition) => {
            state.vendor_builder.selected_group_mut().condition = condition;
        }
        Action::VendorSelectGroup(index) => {
            commit_vendor_level(state);
            state.vendor_builder.select(index);
            state.vendor_scroll = 0;
        }
        Action::VendorAddGroup => {
            commit_vendor_level(state);
            state.vendor_builder.add_group();
            state.vendor_scroll = 0;
        }
        Action::VendorRemoveGroup => {
            commit_vendor_level(state);
            state.vendor_builder.remove_group();
            state.vendor_scroll = 0;
        }
        Action::VendorFocusLevel(field) => {
            commit_vendor_level(state);
            let value = vendor_level(&state.vendor_builder, field);
            state.vendor_number_input = if value == 0 {
                String::new()
            } else {
                value.to_string()
            };
            state.vendor_number_focus = Some(field);
        }
        Action::VendorLevelInput(character) => {
            if state.vendor_number_focus.is_some()
                && character.is_ascii_digit()
                && state.vendor_number_input.len() < 2
            {
                state.vendor_number_input.push(character);
            }
        }
        Action::VendorLevelBackspace => {
            if state.vendor_number_focus.is_some() {
                state.vendor_number_input.pop();
            }
        }
        Action::VendorLevelCommit => commit_vendor_level(state),
        Action::VendorLevelCancel => {
            state.vendor_number_focus = None;
            state.vendor_number_input.clear();
        }
        Action::VendorFocusSearch => {
            commit_vendor_level(state);
            state.vendor_number_focus = None;
            state.vendor_search_focused = true;
        }
        Action::VendorBlurSearch => state.vendor_search_focused = false,
        Action::VendorSearchInput(character) => {
            state.vendor_search.push(character);
            state.vendor_scroll = 0;
        }
        Action::VendorSearchBackspace => {
            state.vendor_search.pop();
            state.vendor_scroll = 0;
        }
        Action::VendorClear => {
            commit_vendor_level(state);
            state.vendor_builder.reset();
            state.vendor_number_focus = None;
            state.vendor_number_input.clear();
            state.vendor_search.clear();
            state.vendor_search_focused = false;
            state.vendor_scroll = 0;
        }
        Action::VendorScrollTarget => {}
        Action::VendorScroll(delta) => {
            let max = state
                .vendor_total_lines
                .saturating_sub(state.vendor_list_rows.max(1));
            state.vendor_scroll =
                (state.vendor_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1ToggleVendor(toggle) => state.poe1_vendor_builder.toggle(toggle),
        Action::Poe1ToggleGem(id) => {
            state.poe1_gems_builder.toggle(id);
        }
        Action::Poe1ToggleGemsLevel => {
            state.poe1_gems_builder.level_enabled = !state.poe1_gems_builder.level_enabled;
        }
        Action::Poe1ToggleGemsQuality => {
            state.poe1_gems_builder.quality_enabled = !state.poe1_gems_builder.quality_enabled;
        }
        Action::Poe1ToggleGemsSkills => {
            state.poe1_gems_builder.show_skills = !state.poe1_gems_builder.show_skills;
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1ToggleGemsSupports => {
            state.poe1_gems_builder.show_supports = !state.poe1_gems_builder.show_supports;
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1SetGemsSupportType(kind) => {
            state.poe1_gems_builder.support_type = kind;
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1FocusNumber(field) => {
            commit_poe1_number(state);
            state.poe1_number_input = poe1_number_value(state, field);
            state.poe1_number_focus = Some(field);
        }
        Action::Poe1NumberInput(character) => {
            if state.poe1_number_focus.is_some()
                && character.is_ascii_digit()
                && state.poe1_number_input.len() < 3
            {
                state.poe1_number_input.push(character);
            }
        }
        Action::Poe1NumberBackspace => {
            if state.poe1_number_focus.is_some() {
                state.poe1_number_input.pop();
            }
        }
        Action::Poe1NumberCommit => commit_poe1_number(state),
        Action::Poe1NumberCancel => {
            state.poe1_number_focus = None;
            state.poe1_number_input.clear();
        }
        Action::Poe1ToggleMapBad(id) => {
            state.poe1_map_builder.toggle_bad(id);
        }
        Action::Poe1ToggleMapGood(id) => {
            state.poe1_map_builder.toggle_good(id);
        }
        Action::Poe1ToggleMapAllGood => {
            state.poe1_map_builder.all_good_mods = !state.poe1_map_builder.all_good_mods;
        }
        Action::Poe1ToggleMapNightmare => {
            state.poe1_map_builder.display_nightmare_mods =
                !state.poe1_map_builder.display_nightmare_mods;
            state.poe1_maps_bad_scroll = 0;
            state.poe1_maps_good_scroll = 0;
        }
        Action::Poe1ToggleMapRarity(kind) => {
            let rarity = &mut state.poe1_map_builder.rarity;
            match kind {
                MapRarityKind::Normal => rarity.normal = !rarity.normal,
                MapRarityKind::Magic => rarity.magic = !rarity.magic,
                MapRarityKind::Rare => rarity.rare = !rarity.rare,
            }
        }
        Action::Poe1ToggleMapRarityInclude => {
            state.poe1_map_builder.rarity.include = !state.poe1_map_builder.rarity.include;
        }
        Action::Poe1ToggleMapCorrupted => {
            let state_filter = &mut state.poe1_map_builder.corrupted;
            state_filter.enabled = !state_filter.enabled;
        }
        Action::Poe1ToggleMapCorruptedInclude => {
            state.poe1_map_builder.corrupted.include = !state.poe1_map_builder.corrupted.include;
        }
        Action::Poe1ToggleMapUnidentified => {
            let state_filter = &mut state.poe1_map_builder.unidentified;
            state_filter.enabled = !state_filter.enabled;
        }
        Action::Poe1ToggleMapUnidentifiedInclude => {
            state.poe1_map_builder.unidentified.include =
                !state.poe1_map_builder.unidentified.include;
        }
        Action::Poe1ToggleMapAnyYield => {
            state.poe1_map_builder.any_yield = !state.poe1_map_builder.any_yield;
        }
        Action::Poe1ToggleMapAnyQuality => {
            state.poe1_map_builder.any_quality = !state.poe1_map_builder.any_quality;
        }
        Action::Poe1ToggleMapOptimizeQuantity => {
            state.poe1_map_builder.optimize_quantity = !state.poe1_map_builder.optimize_quantity;
        }
        Action::Poe1ToggleMapOptimizePackSize => {
            state.poe1_map_builder.optimize_pack_size = !state.poe1_map_builder.optimize_pack_size;
        }
        Action::Poe1ToggleMapOptimizeQuality => {
            state.poe1_map_builder.optimize_quality = !state.poe1_map_builder.optimize_quality;
        }
        Action::Poe1ToggleMapTypesInRegex => {
            state.poe1_map_builder.map_types_in_regex = !state.poe1_map_builder.map_types_in_regex;
        }
        Action::Poe1ToggleMapType(kind) => {
            let state_type = state.poe1_map_builder.map_types.state_mut(kind);
            state_type.enabled = !state_type.enabled;
        }
        Action::Poe1ToggleMapTypeInclude(kind) => {
            let state_type = state.poe1_map_builder.map_types.state_mut(kind);
            state_type.include = !state_type.include;
        }
        Action::Poe1FocusGemsSearch => {
            commit_poe1_number(state);
            state.poe1_gems_search_focused = true;
            state.poe1_maps_search_focused = false;
        }
        Action::Poe1BlurGemsSearch => state.poe1_gems_search_focused = false,
        Action::Poe1GemsSearchInput(character) => {
            state.poe1_gems_search.push(character);
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1GemsSearchBackspace => {
            state.poe1_gems_search.pop();
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1FocusMapsSearch => {
            commit_poe1_number(state);
            state.poe1_maps_search_focused = true;
            state.poe1_gems_search_focused = false;
        }
        Action::Poe1BlurMapsSearch => state.poe1_maps_search_focused = false,
        Action::Poe1MapsSearchInput(character) => {
            state.poe1_maps_search.push(character);
            state.poe1_maps_bad_scroll = 0;
            state.poe1_maps_good_scroll = 0;
        }
        Action::Poe1MapsSearchBackspace => {
            state.poe1_maps_search.pop();
            state.poe1_maps_bad_scroll = 0;
            state.poe1_maps_good_scroll = 0;
        }
        Action::Poe1GemsScrollTarget => {}
        Action::Poe1GemsScroll(delta) => {
            let columns = state.poe1_gems_columns.max(1);
            let max = state
                .visible_poe1_gems()
                .len()
                .saturating_sub(state.poe1_gems_list_rows.max(1) * columns);
            state.poe1_gems_scroll = (state.poe1_gems_scroll as i32 + delta * columns as i32)
                .clamp(0, max as i32) as usize;
        }
        Action::Poe1MapsBadScrollTarget => {}
        Action::Poe1MapsBadScroll(delta) => {
            let max = state
                .visible_poe1_map_bad()
                .len()
                .saturating_sub(state.poe1_maps_list_rows.max(1));
            state.poe1_maps_bad_scroll =
                (state.poe1_maps_bad_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1MapsGoodScrollTarget => {}
        Action::Poe1MapsGoodScroll(delta) => {
            let max = state
                .visible_poe1_map_good()
                .len()
                .saturating_sub(state.poe1_maps_list_rows.max(1));
            state.poe1_maps_good_scroll =
                (state.poe1_maps_good_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1VendorScrollTarget => {}
        Action::Poe1VendorScroll(delta) => {
            let rows = crate::poe1_vendor::POE1_VENDOR_COLUMNS
                .iter()
                .map(|column| column.len())
                .max()
                .unwrap_or(0);
            let max = rows.saturating_sub(state.poe1_vendor_list_rows.max(1));
            state.poe1_vendor_scroll =
                (state.poe1_vendor_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1Clear => {
            commit_poe1_number(state);
            match state.regex_mode {
                RegexMode::Poe1Vendor => {
                    state.poe1_vendor_builder.reset();
                    state.poe1_vendor_scroll = 0;
                    state.poe1_number_focus = None;
                    state.poe1_number_input.clear();
                }
                RegexMode::Poe1Gems => {
                    state.poe1_gems_builder.reset();
                    state.poe1_gems_search.clear();
                    state.poe1_gems_search_focused = false;
                    state.poe1_gems_scroll = 0;
                }
                RegexMode::Poe1MapMods => {
                    state.poe1_map_builder.reset();
                    state.poe1_maps_search.clear();
                    state.poe1_maps_search_focused = false;
                    state.poe1_maps_bad_scroll = 0;
                    state.poe1_maps_good_scroll = 0;
                }
                _ => {}
            }
        }
        Action::ToggleSavedRegex => {
            if state.saved_regex_open {
                close_saved_regex(state);
            } else {
                state.saved_regex_open = true;
                state.saved_regex_naming = false;
                state.saved_regex_name_input.clear();
                state.saved_regex_draft = None;
                state.saved_regex_error = None;
                state.saved_regex_cursor = 0;
                state.saved_regex_scroll = 0;
                state.saved_regex_pending_load = true;
                state.saved_regex_loading = true;
            }
        }
        Action::SavedRegexClose => close_saved_regex(state),
        Action::SavedRegexRetry => {
            state.saved_regex_error = None;
            state.saved_regex_pending_load = true;
            state.saved_regex_loading = true;
        }
        Action::SavedRegexBeginSave => {
            let Some((regex, _)) = state.current_regex() else {
                state.set_message("Regex data is still loading", state.now);
                return;
            };
            if regex.is_empty() {
                state.set_message("Build a regex before saving it", state.now);
                return;
            }
            state.saved_regex_draft = Some(regex);
            state.saved_regex_naming = true;
            state.saved_regex_name_input.clear();
        }
        Action::SavedRegexNameInput(character) => {
            if state.saved_regex_naming && state.saved_regex_name_input.chars().count() < 40 {
                state.saved_regex_name_input.push(character);
            }
        }
        Action::SavedRegexNameBackspace => {
            if state.saved_regex_naming {
                state.saved_regex_name_input.pop();
            }
        }
        Action::SavedRegexNameCommit => {
            if !state.saved_regex_naming {
                return;
            }
            let name = state.saved_regex_name_input.trim().to_owned();
            if name.is_empty() {
                state.set_message("Give the saved regex a name", state.now);
                return;
            }
            if let Some(regex) = state.saved_regex_draft.take() {
                state.saved_regex_pending_save = Some((name.clone(), regex));
                state.saved_regex_naming = false;
                state.saved_regex_name_input.clear();
                state.saved_regex_loading = true;
                state.set_message(format!("Saving '{name}'…"), state.now);
            }
        }
        Action::SavedRegexNameCancel => {
            state.saved_regex_naming = false;
            state.saved_regex_name_input.clear();
            state.saved_regex_draft = None;
        }
        Action::SavedRegexMove(delta) => {
            if state.saved_regexes.is_empty() {
                return;
            }
            let last = state.saved_regexes.len() - 1;
            state.saved_regex_cursor =
                (state.saved_regex_cursor as i32 + delta).clamp(0, last as i32) as usize;
            clamp_saved_regex(state);
        }
        Action::SavedRegexSelect(index) => {
            if index < state.saved_regexes.len() {
                state.saved_regex_cursor = index;
                clamp_saved_regex(state);
            }
        }
        Action::SavedRegexDeleteCursor => {
            if let Some(saved) = state.saved_regexes.get(state.saved_regex_cursor) {
                let id = saved.id;
                state.saved_regex_pending_delete = Some(id);
                state.saved_regex_loading = true;
                state.set_message("Deleting saved regex…", state.now);
            }
        }
        Action::SavedRegexDeleteRow(id) => {
            state.saved_regex_pending_delete = Some(id);
            state.saved_regex_loading = true;
            state.set_message("Deleting saved regex…", state.now);
        }
        Action::SavedRegexCopyCursor => {
            let id = state
                .saved_regexes
                .get(state.saved_regex_cursor)
                .map(|saved| saved.id);
            if let Some(id) = id {
                copy_saved_regex(state, id);
            }
        }
        Action::SavedRegexCopyRow(id) => copy_saved_regex(state, id),
        Action::SavedRegexScrollTarget => {}
        Action::SavedRegexScroll(delta) => {
            let max = state
                .saved_regexes
                .len()
                .saturating_sub(SAVED_REGEX_VISIBLE_ROWS.max(1));
            state.saved_regex_scroll =
                (state.saved_regex_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::OpenUpdatePage => {
            if let Some(release) = &state.update_available {
                state.pending_update_open = Some(release.url().to_owned());
                state.set_message("Opening the latest release…", state.now);
            }
        }
        Action::RegexCopy => {
            commit_regex_editors(state);
            match state.current_regex() {
                Some((regex, label)) if !regex.is_empty() => {
                    copy_regex_text(state, &regex, label);
                }
                Some((_, label)) => {
                    state.regex_copy_until = None;
                    state.regex_copy_chars = None;
                    state.set_message(
                        format!("Choose at least one {label} filter or modifier first"),
                        state.now,
                    );
                }
                None => {
                    state.set_message("Regex data is still loading", state.now);
                }
            }
        }
        Action::TabletScrollTarget => {}
        Action::TabletScroll(delta) => {
            let rows = state.visible_tablet_tokens().len();
            let max = rows.saturating_sub(state.tablet_list_rows.max(1));
            state.tablet_scroll =
                (state.tablet_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::RegexNoop => {}
        Action::TrackerMove(delta) => {
            state.tracker.move_cursor(delta);
            // The popup clamps to its real list height when it draws; this keeps the cursor sane
            // between frames.
            state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
        }
        Action::TrackerToggleCursor => match state.tracker.toggle_cursor() {
            Some(crate::tabs::TrackError::Full) => {
                state.set_message(TRACKER_FULL_MESSAGE, state.now);
            }
            Some(crate::tabs::TrackError::Cleared) => {}
            None => {}
        },
        Action::TrackerToggleRow(index) => {
            state.tracker.cursor_to(index);
            state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
            if let Some(crate::tabs::TrackError::Full) = state.tracker.toggle(index) {
                state.set_message(TRACKER_FULL_MESSAGE, state.now);
            }
        }
        Action::TrackerClear => {
            state.tracker.clear();
            state.set_message("Tracking cleared — syncs read no tabs now", state.now);
        }
        Action::TrackerSave => {
            if state.tracker_open {
                state.pending_tracker_save = true;
                state.tracker_open = false;
                let summary = state.tracker.summary();
                state.set_message(format!("Saving tracked tabs ({summary})…"), state.now);
            }
        }
        Action::TrackerRefresh => {
            state.tracker_refresh_requested = true;
            state.set_message("Reading your leagues and tabs…", state.now);
        }
        Action::ToggleLeaguePicker => {
            if !state.tracker_open {
                return;
            }
            state.league_picker_open = !state.league_picker_open;
            if state.league_picker_open {
                state.league_cursor = state
                    .leagues
                    .iter()
                    .position(|league| league.id == state.league)
                    .unwrap_or(0);
                state.league_scroll = state
                    .league_cursor
                    .saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS.saturating_sub(1));
                if state.leagues.is_empty() && !state.tracker_loading {
                    state.tracker_refresh_requested = true;
                    state.set_message("Reading your leagues…", state.now);
                }
            }
        }
        Action::TrackerCloseLeaguePicker => state.league_picker_open = false,
        Action::TrackerLeagueMove(delta) => {
            if state.leagues.is_empty() {
                state.league_cursor = 0;
            } else {
                let last = (state.leagues.len() - 1) as i32;
                state.league_cursor = (state.league_cursor as i32 + delta).clamp(0, last) as usize;
            }
            clamp_league_picker_scroll(state);
        }
        Action::TrackerLeagueChooseCursor => {
            if let Some(league) = state.leagues.get(state.league_cursor).cloned() {
                choose_league(state, league.id);
            }
        }
        Action::TrackerLeagueScroll(delta) => {
            let max = state
                .leagues
                .len()
                .saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS) as i32;
            state.league_scroll = (state.league_scroll as i32 + delta).clamp(0, max) as usize;
        }
        // Registered only so wheel events can find the league picker.
        Action::TrackerLeagueScrollTarget => {}
        Action::TrackerToggleRemoveOnly => {
            state.tracker.toggle_remove_only();
            let message = if state.tracker.hide_remove_only {
                format!(
                    "Hiding {} remove-only tab(s) — use the popup button to show them",
                    state.tracker.hidden_count()
                )
            } else {
                "Showing remove-only tabs".to_owned()
            };
            state.set_message(message, state.now);
            state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
        }
        Action::TrackerScroll(delta) => {
            state.tracker.scroll_by(delta, TRACKER_VISIBLE_ROWS);
        }
        // Registered only so wheel events can find the tracker list.
        Action::TrackerScrollTarget => {}
        Action::TrackerSelectLeague(league) => choose_league(state, league),
        Action::ToggleSettings => {
            state.settings_open = !state.settings_open;
            state.search_focused = false;
            if state.settings_open {
                state.filters_open = false;
                state.tracker_open = false;
                state.league_picker_open = false;
                state.regex_open = false;
                state.settings_input = state
                    .price_threshold
                    .map(|value| format!("{value}"))
                    .unwrap_or_default();
                state.settings_error = None;
            }
        }
        Action::SettingsInput(character) => {
            if state.settings_input.len() < 12 {
                state.settings_input.push(character);
                state.settings_error = None;
            }
        }
        Action::SettingsBackspace => {
            state.settings_input.pop();
            state.settings_error = None;
        }
        Action::SaveSettings => {
            let text = state.settings_input.trim().to_owned();
            if text.is_empty() {
                state.price_threshold = None;
            } else {
                match text.parse::<f64>() {
                    Ok(value) if value.is_finite() && value >= 0.0 => {
                        state.price_threshold = Some(value);
                    }
                    _ => {
                        state.settings_error =
                            Some("Enter a number of chaos ≥ 0, or leave it blank".to_owned());
                        return;
                    }
                }
            }
            state.pending_settings = true;
            state.settings_open = false;
            let message = match state.price_threshold {
                Some(value) => {
                    format!("Price threshold set to {value} chaos — applies on next Sync")
                }
                None => "Price threshold cleared — every item is included again".to_owned(),
            };
            state.set_message(message, state.now);
        }
        Action::ClearThreshold => {
            state.settings_input.clear();
            state.price_threshold = None;
            state.settings_error = None;
            state.pending_settings = true;
            state.set_message(
                "Price threshold cleared — every item is included again",
                state.now,
            );
        }
        Action::FilterMinInput(character) => {
            if state.filters.min_input.len() < 12 {
                state.filters.min_input.push(character);
                state.filters.commit_min();
            }
        }
        Action::FilterMinBackspace => {
            state.filters.min_input.pop();
            state.filters.commit_min();
        }
        Action::CycleFilterCategory(delta) => {
            let mut choices: Vec<Option<String>> = vec![None];
            choices.extend(state.categories().into_iter().map(Some));
            state.filters.category = next_choice(&choices, state.filters.category.as_ref(), delta);
            state.scroll = 0;
        }
        Action::CycleFilterTab(delta) => {
            let mut choices: Vec<Option<String>> = vec![None];
            choices.extend(state.data.tabs.iter().map(|tab| Some(tab.name.clone())));
            state.filters.tab = next_choice(&choices, state.filters.tab.as_ref(), delta);
            state.scroll = 0;
        }
        Action::ClearFilters => {
            state.filters.clear();
            state.scroll = 0;
        }
        Action::AcceptSuspicious => {
            if state.suspicious.is_some() {
                state.accept_suspicious = true;
                state.set_message("Accepting suspicious result…", state.now);
            } else {
                state.set_message("No suspicious result to accept", state.now);
            }
        }
        Action::SelectSnapshot(id) => {
            state.pending_snapshot = Some(id);
            state.set_message(format!("Loading snapshot {id}…"), state.now);
        }
        Action::ExitSnapshot => state.exit_snapshot(),
        Action::SetGame(game) => {
            if state.game == game {
                state.set_message(format!("Already showing {}", game.as_str()), state.now);
            } else if state.syncing {
                state.set_message("Wait for the current sync to finish", state.now);
            } else {
                state.pending_game = Some(game);
                state.set_message(
                    format!("Switching to {}…", game.as_str().to_uppercase()),
                    state.now,
                );
            }
        }
        Action::HistoryNoop => {}
        Action::OpenSessionPrompt => {
            // The Wealthy Exile browser prompt is archived; only the official source is live.
            state.set_message(
                "Run `wealthytui auth oauth login` to sign in to Path of Exile",
                state.now,
            );
        }
        Action::Sync => {
            if state.is_historical() {
                state.set_message("Sync is disabled while viewing a snapshot", state.now);
            } else if state.syncing {
                state.set_message("A sync is already running", state.now);
            } else {
                let site_sync = state.is_live() && state.site_sync;
                match state.sync_throttle.check_read(state.now) {
                    Err(error) => state.set_message(error.status_text(), state.now),
                    Ok(()) => {
                        if site_sync {
                            if let Err(error) = state.sync_throttle.check_post(state.now) {
                                let message = match error {
                                    SyncError::ThrottledLocal { wait } => {
                                        format!("Next site sync in {wait}s")
                                    }
                                    other => other.status_text(),
                                };
                                state.set_message(message, state.now);
                                return;
                            }
                            // Record the write before starting; the site's own server enforces
                            // its full cooldown as well.
                            state.sync_throttle.record_post(state.now);
                        }
                        state.pending_sync = true;
                        state.syncing = true;
                        state.status_error = None;
                        let message = if site_sync {
                            "Triggering a stash sync…"
                        } else if state.is_live() {
                            "Reading the stash…"
                        } else {
                            "Syncing…"
                        };
                        state.set_message(message, state.now);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PriceData;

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

    #[test]
    fn snapshot_state_unpacks_the_header_items_and_league() {
        let view = snapshot_state(Snapshot {
            id: Some(7),
            taken_at: 1_234,
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            divine_rate_chaos: 400.0,
            items: vec![item("Chaos Orb", "Currency Stash", 10, 1.0)],
            tabs: vec![StashTab {
                id: "currency-stash".to_owned(),
                name: "Currency Stash".to_owned(),
                colour: None,
                position: 0,
                item_count: 1,
                total_chaos: 10.0,
                stale: false,
                kind: None,
            }],
            partial: false,
        });
        assert_eq!(view.snapshot_id, Some(7));
        assert_eq!(view.synced_at, 1_234);
        assert_eq!(view.read_at, 1_234);
        assert_eq!(view.league, "Forbidden Rites");
        assert_eq!(view.data.league.as_deref(), Some("Forbidden Rites"));
        assert_eq!(view.data.items.len(), 1);
        assert_eq!(view.data.tabs.len(), 1);
        assert_eq!(view.prices.chaos_per_divine, 400.0);
    }

    fn state() -> AppState {
        let data = StashData {
            items: vec![
                item("Chaos Orb", "Currency Stash", 10, 1.0),
                item("Divine Orb", "Currency Stash", 1, 394.0),
                item("Scroll of Wisdom", "Misc Stash", 20, 0.2),
            ],
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
            league: None,
        };
        AppState::new(
            data,
            PriceData {
                chaos_per_divine: 394.0,
                prices: Default::default(),
                history: Default::default(),
            },
            History::default(),
            StateMeta {
                source: "mock".to_owned(),
                game: Game::Poe1,
                league: "Standard".to_owned(),
                database: PathBuf::from("/tmp/x.sqlite3"),
                snapshot_id: Some(1),
                synced_at: 0,
                read_at: 0,
                now: 0,
            },
        )
    }

    #[test]
    fn clicking_a_row_selects_it_and_requests_a_name_copy() {
        let mut state = state();
        let name = state.visible_items()[1].name.clone();
        update(&mut state, Action::SelectRow(1));
        assert_eq!(state.row_cursor, 1);
        assert_eq!(state.pending_clipboard.as_deref(), Some(name.as_str()));
        let expected = format!("Copied {name}");
        assert_eq!(state.status_message.as_deref(), Some(expected.as_str()));

        state.pending_clipboard = None;
        update(&mut state, Action::SelectRow(999));
        assert_eq!(state.pending_clipboard, None);
    }

    #[test]
    fn default_sort_is_total_descending() {
        let state = state();
        let names: Vec<&str> = state
            .visible_items()
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, ["Divine Orb", "Chaos Orb", "Scroll of Wisdom"]);
    }

    #[test]
    fn equal_sort_keys_break_ties_by_name_ascending() {
        let mut state = state();
        state.data.items = vec![
            item("Zeta", "Currency Stash", 1, 10.0),
            item("Alpha", "Currency Stash", 1, 10.0),
            item("Beta", "Currency Stash", 1, 10.0),
        ];
        // Total descending, ties by name ascending.
        let names: Vec<&str> = state
            .visible_items()
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, ["Alpha", "Beta", "Zeta"]);

        // Reversing the primary direction must not reverse the tie-break.
        state.sort.descending = false;
        let names: Vec<&str> = state
            .visible_items()
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, ["Alpha", "Beta", "Zeta"]);
    }

    #[test]
    fn tab_filter_and_search_narrow_the_rows() {
        let mut state = state();
        state.selected_tab = Some("Misc Stash".to_owned());
        assert_eq!(state.visible_items().len(), 1);
        state.selected_tab = None;
        state.search = "orb".to_owned();
        assert_eq!(state.visible_items().len(), 2);
    }

    #[test]
    fn excluding_a_row_removes_it_from_the_total_and_breakdown() {
        let mut state = state();
        let before = state.visible_total_chaos();
        state
            .excluded
            .insert(("Divine Orb".to_owned(), "Currency Stash".to_owned()));
        assert_eq!(before - state.visible_total_chaos(), 394.0);
        let breakdown_total: f64 = state.breakdown().iter().map(|slice| slice.chaos).sum();
        assert!((breakdown_total - state.visible_total_chaos()).abs() < 1e-9);
    }

    #[test]
    fn settings_edit_and_save_the_price_threshold() {
        let mut state = state();
        state.price_threshold = Some(2.0);
        update(&mut state, Action::ToggleSettings);
        assert!(state.settings_open);
        assert_eq!(state.settings_input, "2");

        update(&mut state, Action::SettingsBackspace);
        update(&mut state, Action::SettingsInput('1'));
        update(&mut state, Action::SettingsInput('.'));
        update(&mut state, Action::SettingsInput('5'));
        update(&mut state, Action::SaveSettings);

        assert!(!state.settings_open);
        assert_eq!(state.price_threshold, Some(1.5));
        assert!(state.pending_settings);
        assert!(
            state
                .status_message
                .as_deref()
                .unwrap_or_default()
                .contains("applies on next Sync")
        );

        update(&mut state, Action::ToggleSettings);
        update(&mut state, Action::ClearThreshold);
        assert_eq!(state.price_threshold, None);
        assert!(state.pending_settings);
    }

    #[test]
    fn an_invalid_threshold_keeps_the_popup_open() {
        let mut state = state();
        update(&mut state, Action::ToggleSettings);
        state.settings_input = ".".to_owned();
        update(&mut state, Action::SaveSettings);
        assert!(state.settings_open);
        assert!(state.settings_error.is_some());
        assert_eq!(state.price_threshold, None);
        assert!(!state.pending_settings);
    }

    #[test]
    fn filters_apply_minimum_category_and_tab() {
        let mut state = state();
        state.filters.min_input = "5".to_owned();
        state.filters.commit_min();
        assert_eq!(
            state.visible_items().len(),
            2,
            "Chaos (10c) and Divine (394c)"
        );
        state.filters.category = Some("Currency".to_owned());
        assert_eq!(state.visible_items().len(), 2);
        state.filters.tab = Some("Misc Stash".to_owned());
        assert_eq!(state.visible_items().len(), 0);
    }

    #[test]
    fn clicking_a_breakdown_icon_shows_every_item_of_that_category() {
        let mut state = state();
        state.selected_tab = Some("Misc Stash".to_owned());
        state.search = "chaos".to_owned();
        state.filters.min_total_chaos = 10.0;
        state.view = ViewMode::Snapshots;

        update(&mut state, Action::FilterByCategory("Currency".to_owned()));

        assert_eq!(state.filters.category.as_deref(), Some("Currency"));
        assert_eq!(state.selected_tab, None);
        assert!(state.search.is_empty());
        assert_eq!(state.filters.min_total_chaos, 0.0);
        assert_eq!(state.view, ViewMode::Tabs);
        assert_eq!(state.status_message.as_deref(), Some("Showing Currency"));
        let names: Vec<&str> = state
            .visible_items()
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, ["Divine Orb", "Chaos Orb", "Scroll of Wisdom"]);

        // Clicking the same icon again clears the filter.
        update(&mut state, Action::FilterByCategory("Currency".to_owned()));
        assert_eq!(state.filters.category, None);
        assert_eq!(
            state.status_message.as_deref(),
            Some("Showing all categories")
        );
    }

    #[test]
    fn a_second_sync_press_is_a_noop_and_throttle_shows_a_countdown() {
        let mut state = state();
        state.now = 1_800_000_000_000;
        state.syncing = true;
        update(&mut state, Action::Sync);
        assert!(!state.pending_sync);
        assert!(
            state
                .status_message
                .as_deref()
                .unwrap_or_default()
                .contains("already running")
        );
        state.syncing = false;
        state.sync_throttle.record_success(state.now);
        update(&mut state, Action::Sync);
        assert!(!state.pending_sync);
        assert_eq!(state.status_message.as_deref(), Some("Next sync in 10s"));
    }

    #[test]
    fn status_messages_expire_after_the_named_ttl() {
        let mut state = state();
        state.now = 1_800_000_000_000;
        state.set_message("hello", state.now);
        state.expire_status(state.now + 1_000);
        assert_eq!(state.status_message.as_deref(), Some("hello"));
        state.expire_status(state.now + crate::sync::STATUS_MESSAGE_TTL.as_millis() as i64 + 1);
        assert_eq!(state.status_message, None);
    }

    #[test]
    fn the_game_toggle_requests_a_switch_and_blocks_during_a_sync() {
        let mut switched = state();
        switched.now = 1_800_000_000_000;
        update(&mut switched, Action::SetGame(Game::Poe2));
        assert_eq!(switched.pending_game, Some(Game::Poe2));
        assert!(
            switched
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Switching"))
        );

        let mut blocked = state();
        blocked.syncing = true;
        update(&mut blocked, Action::SetGame(Game::Poe2));
        assert_eq!(blocked.pending_game, None);
        assert!(
            blocked
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Wait"))
        );
    }

    #[test]
    fn a_live_success_reports_completion() {
        let mut state = state();
        state.source = "live".to_owned();
        state.site_sync = true;
        state.provider_warning = None;
        let data = state.data.clone();
        let prices = state.prices.clone();
        state.apply_sync_success(data, prices, History::default(), state.now, None, false);
        assert_eq!(
            state.status_message.as_deref(),
            Some("Stash synced just now")
        );
    }

    #[test]
    fn a_live_sync_says_it_is_reading_the_stash() {
        let mut state = state();
        state.source = "live".to_owned();
        state.now = 1_800_000_000_000;
        update(&mut state, Action::Sync);
        assert_eq!(state.status_message.as_deref(), Some("Reading the stash…"));
        assert!(state.pending_sync);
    }

    #[test]
    fn no_new_data_reports_the_last_sync_time_without_changing_totals() {
        let mut state = state();
        state.source = "live".to_owned();
        let now = 1_800_000_000_000;
        let before = state.visible_total_divines();
        let data = state.data.clone();
        let prices = state.prices.clone();
        state.apply_sync_no_new_data(data, prices, 7, now - 3_600_000, now);
        assert_eq!(
            state.status_message.as_deref(),
            Some("no new data since 2027-01-15 07:00 (the stash has not changed)")
        );
        assert_eq!(state.visible_total_divines(), before);
        assert_eq!(state.snapshot_id, Some(7));
        assert_eq!(state.synced_at, now - 3_600_000);
    }

    #[test]
    fn applying_a_success_preserves_selection_and_updates_history() {
        let mut state = state();
        state.selected_tab = Some("Currency Stash".to_owned());
        state.data.tabs = vec![StashTab {
            id: "currency".to_owned(),
            name: "Currency Stash".to_owned(),
            colour: None,
            position: 0,
            item_count: 2,
            total_chaos: 404.0,
            stale: false,
            kind: None,
        }];
        state.search = "orb".to_owned();
        state.sort = SortState {
            column: SortColumn::Name,
            descending: false,
        };
        state.scroll = 1;
        state
            .excluded
            .insert(("Divine Orb".to_owned(), "Currency Stash".to_owned()));
        state.syncing = true;
        state.now = 1_800_000_000_000;

        let data = state.data.clone();
        let prices = state.prices.clone();
        let history = History::default();
        state.scroll = 100;
        state.apply_sync_success(data, prices, history, state.now, None, false);
        state.clamp_viewport(2);
        assert!(state.scroll <= 1, "scroll must clamp after a sync");

        assert_eq!(state.selected_tab.as_deref(), Some("Currency Stash"));
        assert_eq!(state.search, "orb");
        assert!(state.is_excluded("Divine Orb", "Currency Stash"));
        assert_eq!(state.sort.column, SortColumn::Name);
        assert!(!state.syncing);
        assert_eq!(state.status_message.as_deref(), Some("Synced just now"));
        assert!(state.status_error.is_none());
    }

    #[test]
    fn a_failed_sync_keeps_the_last_good_data_and_shows_the_typed_error() {
        let mut state = state();
        let before = state.data.clone();
        state.syncing = true;
        state.now = 1_800_000_000_000;
        state.apply_sync_failure(SyncError::AuthExpired, state.now);
        assert_eq!(state.data, before);
        assert!(!state.syncing);
        assert_eq!(
            state.status_error.as_deref(),
            Some("Path of Exile login required — run `wealthytui auth oauth login`")
        );
    }

    #[test]
    fn a_failed_sync_still_throttles_the_next_read() {
        let mut state = state();
        state.now = 1_800_000_000_000;
        state.apply_sync_failure(SyncError::Timeout, state.now);
        update(&mut state, Action::Sync);
        assert!(!state.pending_sync);
        assert_eq!(state.status_message.as_deref(), Some("Next sync in 10s"));
    }

    #[test]
    fn auth_expired_does_not_start_the_read_throttle() {
        let mut state = state();
        state.now = 1_800_000_000_000;
        state.apply_sync_failure(SyncError::AuthExpired, state.now);
        update(&mut state, Action::Sync);
        assert!(
            state.pending_sync,
            "an auth fix must be retryable immediately"
        );
        assert!(state.syncing);
    }

    #[test]
    fn a_suspicious_result_is_held_and_can_be_accepted() {
        let mut state = state();
        state.now = 1_800_000_000_000;
        let data = state.data.clone();
        let prices = state.prices.clone();
        state.apply_sync_suspicious(
            PendingSuspicion {
                league: state.league.clone(),
                data,
                prices,
                total_chaos: 10.0,
                previous_total_chaos: 1_000.0,
                taken_at: state.now,
                provider_warning: None,
            },
            state.now,
        );
        assert!(state.suspicious.is_some());
        assert!(!state.syncing);
        assert!(
            state
                .status_message
                .as_deref()
                .unwrap_or_default()
                .contains("Accept suspicious")
        );
        update(&mut state, Action::AcceptSuspicious);
        assert!(state.accept_suspicious);
        assert!(state.suspicious.is_some());
    }

    #[test]
    fn a_partial_sync_sets_the_readable_partial_message() {
        let mut state = state();
        state.now = 1_800_000_000_000;
        let data = state.data.clone();
        let prices = state.prices.clone();
        state.apply_sync_success(
            data,
            prices,
            History::default(),
            state.now,
            Some(SyncError::PartialTabs {
                ok: 11,
                failed: vec!["Gem Stash".to_owned()],
            }),
            false,
        );
        assert_eq!(
            state.status_message.as_deref(),
            Some("11/12 tabs synced (Gem Stash stale)")
        );
    }

    #[test]
    fn shrink_while_scrolled_clamps_scroll_and_cursor() {
        let mut state = state();
        state.scroll = 100;
        state.row_cursor = 100;
        state.clamp_viewport(2);
        let len = state.visible_items().len();
        assert!(state.scroll <= len.saturating_sub(2));
        assert!(state.row_cursor < len);
        assert!(state.row_cursor >= state.scroll);
        assert!(state.row_cursor < state.scroll + 2);
    }

    #[test]
    fn snapshot_view_uses_historical_items_and_disables_sync() {
        let mut state = state();
        let snapshot = Snapshot {
            id: Some(99),
            taken_at: 1_700_000_000_000,
            game: Game::Poe1,
            league: "Standard".to_owned(),
            divine_rate_chaos: 100.0,
            items: vec![item("Historical Orb", "Historical Stash", 2, 50.0)],
            tabs: vec![StashTab {
                id: "historical".to_owned(),
                name: "Historical Stash".to_owned(),
                colour: None,
                position: 0,
                item_count: 1,
                total_chaos: 100.0,
                stale: false,
                kind: None,
            }],
            partial: false,
        };
        state.show_snapshot(snapshot);
        assert!(state.is_historical());
        assert_eq!(state.view_rate(), 100.0);
        assert_eq!(state.visible_items()[0].name, "Historical Orb");
        assert_eq!(state.tabs()[0].name, "Historical Stash");
        assert_eq!(state.visible_total_chaos(), 100.0);
        assert_eq!(state.visible_total_divines(), Some(1.0));
        assert!(state.summary().is_none());
        assert!(!state.sync_enabled());

        update(&mut state, Action::Sync);
        assert!(
            state
                .status_message
                .as_deref()
                .unwrap_or_default()
                .contains("disabled")
        );

        update(&mut state, Action::ExitSnapshot);
        assert!(!state.is_historical());
        assert_eq!(state.visible_items()[0].name, "Divine Orb");
    }

    #[test]
    fn right_click_prices_history_opens_the_row_and_requests_it() {
        let mut state = state();
        update(&mut state, Action::OpenPriceHistory(1));
        let popup = state.price_history.as_ref().expect("popup");
        assert_eq!(popup.request.item_name, "Chaos Orb");
        assert_eq!(popup.request.game, Game::Poe1);
        assert_eq!(popup.request.league, "Standard");
        assert!(popup.phase.is_loading());
        assert_eq!(
            state
                .pending_history
                .as_ref()
                .map(|request| request.item_name.as_str()),
            Some("Chaos Orb")
        );
    }

    #[test]
    fn history_results_apply_only_to_the_current_generation() {
        let mut state = state();
        update(&mut state, Action::OpenPriceHistory(0));
        let popup = state.price_history.as_ref().unwrap();
        let generation = popup.generation;
        let request = popup.request.clone();
        let history = crate::history::synthetic_history(&request);

        state.apply_history_result(generation.wrapping_sub(1), Ok(history.clone()));
        assert!(state.price_history.as_ref().unwrap().phase.is_loading());
        state.apply_history_result(generation, Ok(history));
        assert!(matches!(
            state.price_history.as_ref().unwrap().phase,
            HistoryPhase::Loaded(_)
        ));
        assert!(state.history_cache.contains_key(&request.cache_key()));
    }

    #[test]
    fn a_cached_history_opens_without_a_pending_request() {
        let mut state = state();
        update(&mut state, Action::OpenPriceHistory(0));
        let request = state.pending_history.clone().unwrap();
        let history = crate::history::synthetic_history(&request);
        state
            .history_cache
            .insert(request.cache_key(), (state.now, history));
        update(&mut state, Action::ClosePriceHistory);
        assert!(state.price_history.is_none());

        update(&mut state, Action::OpenPriceHistory(0));
        assert!(state.pending_history.is_none());
        assert!(matches!(
            state.price_history.as_ref().unwrap().phase,
            HistoryPhase::Loaded(_)
        ));
    }

    #[test]
    fn stale_cache_entries_are_ignored() {
        let mut state = state();
        update(&mut state, Action::OpenPriceHistory(0));
        let request = state.pending_history.clone().unwrap();
        let history = crate::history::synthetic_history(&request);
        state.history_cache.insert(
            request.cache_key(),
            (state.now - HISTORY_CACHE_TTL_MS - 1, history),
        );
        update(&mut state, Action::ClosePriceHistory);
        update(&mut state, Action::OpenPriceHistory(0));
        assert!(state.pending_history.is_some());
        assert!(state.price_history.as_ref().unwrap().phase.is_loading());
    }

    #[test]
    fn retry_and_close_manage_the_pending_request() {
        let mut state = state();
        update(&mut state, Action::OpenPriceHistory(0));
        let generation = state.price_history.as_ref().unwrap().generation;
        state.apply_history_result(
            generation,
            Err(crate::providers::ProviderError::NoHistory {
                provider: "poe.ninja",
            }),
        );
        let message = match &state.price_history.as_ref().unwrap().phase {
            HistoryPhase::Failed(message) => message.clone(),
            _ => panic!("expected a failure"),
        };
        assert!(message.contains("No poe.ninja price history"), "{message}");

        update(&mut state, Action::RetryPriceHistory);
        assert!(state.price_history.as_ref().unwrap().phase.is_loading());
        assert!(state.pending_history.is_some());
        let retry_generation = state.price_history.as_ref().unwrap().generation;
        assert_ne!(retry_generation, generation);

        update(&mut state, Action::ClosePriceHistory);
        assert!(state.price_history.is_none());
        assert!(state.pending_history.is_none());
    }

    #[test]
    fn history_uses_the_snapshot_league_and_base_name_metadata() {
        let mut state = state();
        state.league = "Covens".to_owned();
        state.data.items.push(StashItem {
            name: "Thunderstorm - 20/0".to_owned(),
            tab: "Gem Stash".to_owned(),
            category: "Skill Gems".to_owned(),
            quantity: 1,
            unit_price_chaos: 8.0,
            icon_url: None,
        });
        state.prices.history.insert(
            "thunderstorm".to_owned(),
            crate::model::PriceHistoryRef {
                market: crate::model::PriceHistoryMarket::Poe1Item {
                    details_id: "thunderstorm-20-20".to_owned(),
                    type_name: "SkillGem".to_owned(),
                },
                icon_url: None,
            },
        );
        let index = state
            .visible_items()
            .iter()
            .position(|item| item.name == "Thunderstorm - 20/0")
            .unwrap();
        update(&mut state, Action::OpenPriceHistory(index));
        let request = state.pending_history.as_ref().unwrap();
        assert_eq!(request.league, "Covens");
        assert!(matches!(
            request.reference.as_ref().unwrap().market,
            crate::model::PriceHistoryMarket::Poe1Item { .. }
        ));
    }

    #[test]
    fn actions_change_state_without_io() {
        let mut state = state();
        update(&mut state, Action::SetRange(Range::OneDay));
        assert_eq!(state.range, Range::OneDay);
        update(&mut state, Action::CycleSort);
        assert_eq!(state.sort.column, SortColumn::Name);
        update(&mut state, Action::ReverseSort);
        update(
            &mut state,
            Action::ToggleRow("Divine Orb".to_owned(), "Currency Stash".to_owned()),
        );
        assert!(state.is_excluded("Divine Orb", "Currency Stash"));
        update(&mut state, Action::ToggleAll);
        assert!(
            state
                .visible_items()
                .iter()
                .all(|item| !state.is_excluded(&item.name, &item.tab)),
            "a partial selection selects all first"
        );
        update(&mut state, Action::ToggleAll);
        assert!(
            state
                .visible_items()
                .iter()
                .all(|item| state.is_excluded(&item.name, &item.tab))
        );
    }

    fn tablet_catalog() -> crate::tablets::TabletCatalog {
        crate::tablets::TabletCatalog::from_json(
            "0.5.5.10",
            "cd8569b",
            include_str!("../../tests/fixtures/tablets/poe2re_tablets_synthetic.json"),
        )
        .unwrap()
    }

    fn tablet_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe2;
        state.regex_mode = RegexMode::Tablets;
        state.tablet_catalog = Some(tablet_catalog());
        state
    }

    #[test]
    fn opening_the_tablet_builder_starts_one_load_and_closes_other_popups() {
        let mut state = state();
        state.game = Game::Poe2;
        state.regex_mode = RegexMode::Tablets;
        state.filters_open = true;
        update(&mut state, Action::ToggleRegex);
        assert!(state.regex_open);
        assert!(!state.filters_open);
        assert!(state.tablet_pending_load);
        assert!(state.tablet_loading);
        update(&mut state, Action::ToggleRegex);
        assert!(!state.regex_open);
    }

    #[test]
    fn tablet_controls_build_the_expected_regex() {
        let mut state = tablet_state();
        update(
            &mut state,
            Action::TabletToggleRarity(crate::tablets::TabletRarity::Rare),
        );
        update(
            &mut state,
            Action::TabletToggleType(crate::tablets::TabletType::Ritual),
        );
        update(&mut state, Action::TabletUsesStep(1)); // off -> 1
        for _ in 0..8 {
            update(&mut state, Action::TabletUsesStep(1)); // -> 9
        }
        update(&mut state, Action::TabletUsesStep(1)); // -> 10
        update(&mut state, Action::TabletToggleAffix(-2044629037));
        let regex = state
            .tablet_builder
            .build_regex(state.tablet_catalog.as_ref().unwrap());
        assert_eq!(regex, "\"y: r\" \"(tual)\" \"(1[0-8]) us\" \"rity$\"");
        update(&mut state, Action::TabletSetMatchAll(true));
        update(&mut state, Action::TabletClear);
        assert!(state.tablet_builder == crate::tablets::TabletBuilder::default());
        assert!(state.tablet_search.is_empty());
        assert!(state.tablet_tag.is_none());
    }

    #[test]
    fn tablet_search_and_tag_filter_narrow_the_list() {
        let mut state = tablet_state();
        assert_eq!(state.visible_tablet_tokens().len(), 10);
        update(&mut state, Action::TabletSearchInput('r'));
        update(&mut state, Action::TabletSearchInput('i'));
        update(&mut state, Action::TabletSearchInput('t'));
        update(&mut state, Action::TabletSearchInput('u'));
        update(&mut state, Action::TabletSearchInput('a'));
        update(&mut state, Action::TabletSearchInput('l'));
        assert_eq!(state.visible_tablet_tokens().len(), 1);
        update(&mut state, Action::TabletSearchBackspace);
        update(&mut state, Action::TabletBlurSearch);
        while !state.tablet_search.is_empty() {
            update(&mut state, Action::TabletSearchBackspace);
        }
        update(&mut state, Action::TabletSetTag(Some("abyss".to_owned())));
        assert_eq!(state.visible_tablet_tokens().len(), 1);
        update(&mut state, Action::TabletSetTag(None));
        assert_eq!(state.visible_tablet_tokens().len(), 10);
    }

    #[test]
    fn tablet_value_editor_commits_and_clears() {
        let mut state = tablet_state();
        update(&mut state, Action::TabletToggleAffix(-2044629037));
        update(&mut state, Action::TabletFocusValue(-2044629037));
        assert_eq!(state.tablet_value_focus, Some(-2044629037));
        update(&mut state, Action::TabletValueInput('1'));
        update(&mut state, Action::TabletValueInput('5'));
        update(&mut state, Action::TabletValueCommit);
        assert_eq!(state.tablet_builder.value(-2044629037), Some(15));
        assert!(state.tablet_value_focus.is_none());
        let regex = state
            .tablet_builder
            .build_regex(state.tablet_catalog.as_ref().unwrap());
        assert_eq!(regex, "\"(1[5-9]|20)\\(.*rity$\"");

        update(&mut state, Action::TabletFocusValue(-2044629037));
        update(&mut state, Action::TabletValueBackspace);
        update(&mut state, Action::TabletValueBackspace);
        update(&mut state, Action::TabletValueCommit);
        assert_eq!(state.tablet_builder.value(-2044629037), None);
    }

    #[test]
    fn tablet_copy_requests_the_clipboard_and_reports_the_length() {
        let mut state = tablet_state();
        update(&mut state, Action::TabletToggleAffix(-2044629037));
        update(&mut state, Action::RegexCopy);
        assert_eq!(state.pending_clipboard.as_deref(), Some("\"rity$\""));
        assert!(state.regex_copy_flash().is_some());
        assert_eq!(state.regex_copy_chars, Some(7));
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Copied tablet regex"))
        );
        state.now += super::REGEX_COPY_FLASH_MS + 1;
        assert!(state.regex_copy_flash().is_none());
        update(&mut state, Action::TabletClear);
        update(&mut state, Action::RegexCopy);
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Choose at least one"))
        );
    }

    #[test]
    fn tablet_scroll_clamps_to_the_filtered_list() {
        let mut state = tablet_state();
        let mut catalog = tablet_catalog();
        let base = catalog.tokens[0].clone();
        catalog.tokens.clear();
        for id in 0..40 {
            let mut token = base.clone();
            token.id = id;
            token.name = format!("Modifier|{id:02}");
            catalog.tokens.push(token);
        }
        state.tablet_catalog = Some(catalog);
        update(&mut state, Action::TabletScroll(-3));
        assert_eq!(state.tablet_scroll, 0);
        update(&mut state, Action::TabletScroll(1000));
        assert_eq!(state.tablet_scroll, 40 - super::TABLET_VISIBLE_ROWS);
    }

    fn waystone_catalog() -> crate::tablets::TabletCatalog {
        crate::tablets::TabletCatalog::from_json(
            "0.5.5.10",
            "cd8569b",
            include_str!("../../tests/fixtures/tablets/poe2re_waystones_synthetic.json"),
        )
        .unwrap()
    }

    fn waystone_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe2;
        state.waystone_catalog = Some(waystone_catalog());
        state.regex_open = true;
        state.regex_mode = crate::regex::RegexMode::Waystones;
        state
    }

    #[test]
    fn waystone_controls_build_the_expected_regex() {
        let mut state = waystone_state();
        update(
            &mut state,
            Action::WaystoneToggleRarity(crate::tablets::TabletRarity::Rare),
        );
        update(
            &mut state,
            Action::WaystoneTierStep(super::WaystoneTierField::Min, 4),
        ); // 1 -> 5
        update(
            &mut state,
            Action::WaystoneTierStep(super::WaystoneTierField::Max, -6),
        ); // 16 -> 10
        update(
            &mut state,
            Action::WaystoneReviveStep(super::WaystoneReviveField::Min, 1),
        );
        update(
            &mut state,
            Action::WaystoneReviveStep(super::WaystoneReviveField::Max, -4),
        );
        update(
            &mut state,
            Action::WaystoneToggleState(super::WaystoneState::Delirious),
        );
        let id = state
            .waystone_catalog
            .as_ref()
            .unwrap()
            .tokens
            .iter()
            .find(|token| token.regex == "tak")
            .unwrap()
            .id;
        update(&mut state, Action::WaystoneToggleMod(id));
        update(
            &mut state,
            Action::WaystoneFocusNumber(super::WaystoneNumberField::ItemRarity),
        );
        update(&mut state, Action::WaystoneNumberInput('8'));
        update(&mut state, Action::WaystoneNumberInput('0'));
        update(&mut state, Action::WaystoneNumberCommit);
        let regex = state
            .waystone_builder
            .build_regex(state.waystone_catalog.as_ref().unwrap());
        assert_eq!(
            regex,
            "\"y: r\" \"er r [5-9]\\)|10\\)\" \"le: [12]\" \"tak\" delir \"m rar.*([8-9].|\\d..)%\""
        );
        update(&mut state, Action::RegexCopy);
        assert_eq!(state.pending_clipboard.as_deref(), Some(regex.as_str()));
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Copied waystone regex"))
        );
    }

    #[test]
    fn waystone_wanted_and_unwanted_are_exclusive_and_values_work() {
        let mut state = waystone_state();
        let tak = state
            .waystone_catalog
            .as_ref()
            .unwrap()
            .tokens
            .iter()
            .find(|token| token.regex == "tak")
            .unwrap()
            .id;
        let gn = state
            .waystone_catalog
            .as_ref()
            .unwrap()
            .tokens
            .iter()
            .find(|token| token.regex == "gn")
            .unwrap()
            .id;
        update(&mut state, Action::WaystoneToggleMod(tak));
        assert!(state.waystone_builder.is_wanted(tak));
        update(&mut state, Action::WaystoneFocusValue(tak));
        update(&mut state, Action::WaystoneValueInput('2'));
        update(&mut state, Action::WaystoneValueInput('0'));
        update(&mut state, Action::WaystoneValueCommit);
        assert_eq!(state.waystone_builder.wanted_value(tak), Some(20));
        update(
            &mut state,
            Action::WaystoneSetTarget(super::WaystoneTarget::Unwanted),
        );
        update(&mut state, Action::WaystoneToggleMod(tak));
        assert!(!state.waystone_builder.is_wanted(tak));
        assert!(state.waystone_builder.is_unwanted(tak));
        update(&mut state, Action::WaystoneToggleMod(gn));
        assert!(state.waystone_builder.is_unwanted(gn));
        update(&mut state, Action::WaystoneToggleMod(gn));
        assert!(!state.waystone_builder.is_unwanted(gn));
    }

    #[test]
    fn waystone_numeric_fields_commit_and_clear() {
        let mut state = waystone_state();
        update(
            &mut state,
            Action::WaystoneFocusNumber(super::WaystoneNumberField::PackSize),
        );
        update(&mut state, Action::WaystoneNumberInput('2'));
        update(&mut state, Action::WaystoneNumberInput('5'));
        update(&mut state, Action::WaystoneNumberCommit);
        assert_eq!(state.waystone_builder.stats.pack_size, "25");
        update(
            &mut state,
            Action::WaystoneFocusNumber(super::WaystoneNumberField::PackSize),
        );
        update(&mut state, Action::WaystoneNumberBackspace);
        update(&mut state, Action::WaystoneNumberBackspace);
        update(&mut state, Action::WaystoneNumberCommit);
        assert!(state.waystone_builder.stats.pack_size.is_empty());
    }

    #[test]
    fn switching_modes_keeps_each_builder() {
        let mut state = waystone_state();
        state.tablet_catalog = Some(tablet_catalog());
        update(
            &mut state,
            Action::TabletToggleRarity(crate::tablets::TabletRarity::Rare),
        );
        update(
            &mut state,
            Action::SetRegexMode(crate::regex::RegexMode::Tablets),
        );
        assert_eq!(state.regex_mode, crate::regex::RegexMode::Tablets);
        assert_eq!(
            state
                .tablet_builder
                .build_regex(state.tablet_catalog.as_ref().unwrap()),
            "\"y: r\""
        );
        update(
            &mut state,
            Action::SetRegexMode(crate::regex::RegexMode::Waystones),
        );
        assert_eq!(
            state
                .waystone_builder
                .build_regex(state.waystone_catalog.as_ref().unwrap()),
            ""
        );
    }

    fn vendor_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe2;
        state.regex_open = true;
        state.regex_mode = crate::regex::RegexMode::Vendor;
        state
    }

    #[test]
    fn vendor_groups_build_and_switch_conditions() {
        let mut state = vendor_state();
        for toggle in [
            crate::vendor::VendorToggle::Quality,
            crate::vendor::VendorToggle::Rare,
            crate::vendor::VendorToggle::FireRes,
            crate::vendor::VendorToggle::Physical,
            crate::vendor::VendorToggle::Rings,
        ] {
            update(&mut state, Action::VendorToggle(toggle));
        }
        for (field, digit) in [
            (super::VendorNumberField::ItemLevelMin, '1'),
            (super::VendorNumberField::ItemLevelMin, '0'),
            (super::VendorNumberField::ItemLevelMax, '2'),
            (super::VendorNumberField::ItemLevelMax, '0'),
        ] {
            update(&mut state, Action::VendorFocusLevel(field));
            update(&mut state, Action::VendorLevelInput(digit));
            update(&mut state, Action::VendorLevelCommit);
        }
        assert_eq!(
            state.vendor_builder.build_regex(),
            "\"y: \\+|y: r|m level: (1\\d|20)\\b|re res|ph.*da|s: ri\""
        );
        update(
            &mut state,
            Action::VendorSetCondition(crate::vendor::VendorCondition::And),
        );
        assert_eq!(
            state.vendor_builder.build_regex(),
            "\"y: \\+\" \"y: r\" \"m level: (1\\d|20)\\b\" \"re res\" \"ph.*da\" \"s: ri\""
        );
        update(&mut state, Action::RegexCopy);
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Copied vendor regex"))
        );
    }

    #[test]
    fn vendor_groups_can_be_added_removed_and_selected() {
        let mut state = vendor_state();
        update(
            &mut state,
            Action::VendorToggle(crate::vendor::VendorToggle::Rare),
        );
        update(&mut state, Action::VendorAddGroup);
        assert_eq!(state.vendor_builder.groups.len(), 2);
        assert_eq!(state.vendor_builder.selected, 1);
        update(
            &mut state,
            Action::VendorSetCondition(crate::vendor::VendorCondition::And),
        );
        update(
            &mut state,
            Action::VendorToggle(crate::vendor::VendorToggle::Quality),
        );
        update(
            &mut state,
            Action::VendorToggle(crate::vendor::VendorToggle::Rings),
        );
        assert_eq!(
            state.vendor_builder.build_regex(),
            "\"y: r\" \"y: \\+\" \"s: ri\""
        );
        update(&mut state, Action::VendorSelectGroup(0));
        assert_eq!(state.vendor_builder.selected, 0);
        update(&mut state, Action::VendorRemoveGroup);
        assert_eq!(state.vendor_builder.groups.len(), 1);
        assert_eq!(state.vendor_builder.build_regex(), "\"y: \\+\" \"s: ri\"");
        update(&mut state, Action::VendorRemoveGroup);
        assert_eq!(state.vendor_builder.groups.len(), 1);
        assert_eq!(state.vendor_builder.build_regex(), "");
    }

    #[test]
    fn vendor_level_fields_commit_and_clear() {
        let mut state = vendor_state();
        update(
            &mut state,
            Action::VendorFocusLevel(super::VendorNumberField::CharacterLevelMax),
        );
        update(&mut state, Action::VendorLevelInput('9'));
        update(&mut state, Action::VendorLevelInput('9'));
        update(&mut state, Action::VendorLevelCommit);
        assert_eq!(
            state.vendor_builder.selected_group().character_level_max,
            99
        );
        update(
            &mut state,
            Action::VendorFocusLevel(super::VendorNumberField::CharacterLevelMax),
        );
        update(&mut state, Action::VendorLevelBackspace);
        update(&mut state, Action::VendorLevelBackspace);
        update(&mut state, Action::VendorLevelCommit);
        assert_eq!(state.vendor_builder.selected_group().character_level_max, 0);
    }

    #[test]
    fn regex_refresh_requests_a_forced_reload() {
        let mut state = state();
        state.regex_open = true;
        state.tablet_catalog = Some(tablet_catalog());
        state.tablet_pending_load = false;
        update(&mut state, Action::RegexRefresh);
        assert!(state.tablet_pending_load);
        assert!(state.tablet_force_refresh);
        assert!(state.tablet_loading);
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Refreshing regex data"))
        );
    }

    fn many_token_catalog(kind: &str) -> crate::tablets::TabletCatalog {
        let mut catalog = if kind == "waystone" {
            crate::tablets::TabletCatalog::from_json(
                "0.5.5.10",
                "cd8569b",
                include_str!("../../tests/fixtures/tablets/poe2re_waystones_synthetic.json"),
            )
            .unwrap()
        } else {
            tablet_catalog()
        };
        let base = catalog.tokens[0].clone();
        catalog.tokens.clear();
        for id in 0..60 {
            let mut token = base.clone();
            token.id = id;
            token.name = format!("Modifier|{id:02}");
            catalog.tokens.push(token);
        }
        catalog
    }

    #[test]
    fn scrolling_up_after_the_real_bottom_moves_immediately() {
        let mut state = tablet_state();
        state.tablet_catalog = Some(many_token_catalog("tablet"));
        let bounds = crate::ui::regex_scroll_bounds(&state, 110, 100);
        assert!(bounds.tablet_rows > 0);
        state.tablet_list_rows = bounds.tablet_rows;
        let max = 60usize.saturating_sub(bounds.tablet_rows);
        update(&mut state, Action::TabletScroll(1000));
        assert_eq!(state.tablet_scroll, max);
        update(&mut state, Action::TabletScroll(-3));
        assert_eq!(state.tablet_scroll, max.saturating_sub(3));

        let mut state = waystone_state();
        state.waystone_catalog = Some(many_token_catalog("waystone"));
        let bounds = crate::ui::regex_scroll_bounds(&state, 110, 100);
        state.waystone_list_rows = bounds.waystone_rows;
        let max = 60usize.saturating_sub(bounds.waystone_rows);
        update(&mut state, Action::WaystoneScroll(1000));
        assert_eq!(state.waystone_scroll, max);
        update(&mut state, Action::WaystoneScroll(-3));
        assert_eq!(state.waystone_scroll, max.saturating_sub(3));

        let mut state = vendor_state();
        let bounds = crate::ui::regex_scroll_bounds(&state, 110, 100);
        state.vendor_list_rows = bounds.vendor_rows;
        state.vendor_total_lines = bounds.vendor_total;
        let max = bounds.vendor_total.saturating_sub(bounds.vendor_rows);
        update(&mut state, Action::VendorScroll(1000));
        assert_eq!(state.vendor_scroll, max);
        update(&mut state, Action::VendorScroll(-3));
        assert_eq!(state.vendor_scroll, max.saturating_sub(3));
    }
    fn poe1_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe1;
        state.regex_mode = RegexMode::Poe1Gems;
        state.poe1_gems_catalog = Some(
            crate::poe1_gems::GemsCatalog::from_json(
                "3.30.0.4.3",
                "17bc109",
                include_str!("../../tests/fixtures/tablets/poe1re_gems_synthetic.json"),
            )
            .unwrap(),
        );
        state.poe1_map_catalog = Some(
            crate::poe1_maps::MapCatalog::from_json(
                "3.30.0.4.3",
                "17bc109",
                include_str!("../../tests/fixtures/tablets/poe1re_maps_synthetic.json"),
            )
            .unwrap(),
        );
        state.regex_open = true;
        state
    }

    #[test]
    fn poe1_defaults_to_the_vendor_page_and_does_not_load_for_it() {
        let mut state = state();
        assert_eq!(state.game, Game::Poe1);
        assert_eq!(state.regex_mode, RegexMode::Poe1Vendor);
        update(&mut state, Action::ToggleRegex);
        assert!(state.regex_open);
        assert!(!state.tablet_pending_load);
    }

    #[test]
    fn opening_the_poe1_gems_page_starts_a_load() {
        let mut state = state();
        state.regex_mode = RegexMode::Poe1Vendor;
        update(&mut state, Action::ToggleRegex);
        update(&mut state, Action::SetRegexMode(RegexMode::Poe1Gems));
        assert!(state.tablet_pending_load);
        assert!(state.tablet_loading);
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("poe.re"))
        );
    }

    #[test]
    fn poe1_vendor_controls_and_copy_work() {
        let mut state = poe1_state();
        state.regex_mode = RegexMode::Poe1Vendor;
        update(
            &mut state,
            Action::Poe1ToggleVendor(crate::poe1_vendor::Poe1VendorToggle::Rrr),
        );
        update(
            &mut state,
            Action::Poe1ToggleVendor(crate::poe1_vendor::Poe1VendorToggle::AnySixSocket),
        );
        assert_eq!(
            state.poe1_vendor_builder.build_regex(),
            "\"(\\w[ -]){5}\\w|r-r-r\""
        );
        update(&mut state, Action::RegexCopy);
        assert_eq!(
            state.pending_clipboard.as_deref(),
            Some("\"(\\w[ -]){5}\\w|r-r-r\"")
        );
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Copied vendor regex"))
        );
    }

    #[test]
    fn poe1_gems_select_level_and_copy() {
        let mut state = poe1_state();
        update(&mut state, Action::Poe1ToggleGem(1));
        update(&mut state, Action::Poe1ToggleGem(2));
        update(&mut state, Action::Poe1ToggleGemsLevel);
        update(
            &mut state,
            Action::Poe1FocusNumber(Poe1NumberField::GemLevelMin),
        );
        update(&mut state, Action::Poe1NumberBackspace);
        update(&mut state, Action::Poe1NumberInput('5'));
        update(&mut state, Action::Poe1NumberCommit);
        update(&mut state, Action::RegexCopy);
        assert_eq!(
            state.pending_clipboard.as_deref(),
            Some("\"nel s|^sacrifice s\" \"level: ([5-9]|1.|2[0-1])\"")
        );
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Copied gem regex"))
        );
    }

    #[test]
    fn poe1_map_mods_and_copy_work() {
        let mut state = poe1_state();
        state.regex_mode = RegexMode::Poe1MapMods;
        update(&mut state, Action::Poe1ToggleMapGood(2));
        update(&mut state, Action::Poe1ToggleMapBad(3));
        update(
            &mut state,
            Action::Poe1ToggleMapRarity(MapRarityKind::Magic),
        );
        update(
            &mut state,
            Action::Poe1ToggleMapRarity(MapRarityKind::Normal),
        );
        update(&mut state, Action::Poe1ToggleMapRarity(MapRarityKind::Rare));
        update(&mut state, Action::RegexCopy);
        assert_eq!(
            state.pending_clipboard.as_deref(),
            Some("\"!urie\" \"ied p\"")
        );
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Copied map mod regex"))
        );
    }

    #[test]
    fn poe1_clear_resets_only_the_active_page() {
        let mut state = poe1_state();
        update(&mut state, Action::Poe1ToggleGem(1));
        update(&mut state, Action::Poe1ToggleGemsLevel);
        update(&mut state, Action::Poe1ToggleMapBad(1));
        update(
            &mut state,
            Action::Poe1ToggleVendor(crate::poe1_vendor::Poe1VendorToggle::Rrr),
        );
        state.regex_mode = RegexMode::Poe1Gems;
        update(&mut state, Action::Poe1Clear);
        assert_eq!(
            state.poe1_gems_builder,
            crate::poe1_gems::Poe1GemsBuilder::default()
        );
        assert!(state.poe1_gems_search.is_empty());
        assert!(
            state
                .poe1_vendor_builder
                .is_set(crate::poe1_vendor::Poe1VendorToggle::Rrr),
            "vendor page must be untouched"
        );
        assert!(
            state.poe1_map_builder.is_bad(1),
            "map page must be untouched"
        );
    }
    #[test]
    fn gem_tokens_without_icons_are_hidden() {
        let mut state = poe1_state();
        state.poe1_gems_catalog = Some(
            crate::poe1_gems::GemsCatalog::from_json(
                "test",
                "test",
                r#"{"tokens":[
                    {"id":1,"regex":"cle","rawText":"Cleave","generalizedText":"^cleave$","options":{"c":"r"}},
                    {"id":2,"regex":"wa","rawText":"Wand Mastery","generalizedText":"^wand mastery$","options":{"c":"w"}}
                ]}"#,
            )
            .unwrap(),
        );
        state.regex_mode = RegexMode::Poe1Gems;
        let visible = state.visible_poe1_gems();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].raw_text, "Cleave");
        assert!(!visible.iter().any(|token| token.raw_text == "Wand Mastery"));
    }
    #[test]
    fn saved_regex_requires_a_non_empty_regex() {
        let mut state = state();
        update(&mut state, Action::ToggleSavedRegex);
        update(&mut state, Action::SavedRegexBeginSave);
        assert!(!state.saved_regex_naming);
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("Build a regex")),
            "status: {:?}",
            state.status_message
        );
    }

    #[test]
    fn saving_a_regex_records_a_pending_save_and_delete() {
        let mut state = tablet_state();
        update(&mut state, Action::TabletToggleAffix(-2044629037));
        update(&mut state, Action::ToggleSavedRegex);
        assert!(state.saved_regex_open);
        assert!(state.saved_regex_pending_load);
        update(&mut state, Action::SavedRegexBeginSave);
        assert!(state.saved_regex_naming);
        for character in "Farm".chars() {
            update(&mut state, Action::SavedRegexNameInput(character));
        }
        update(&mut state, Action::SavedRegexNameCommit);
        assert_eq!(
            state.saved_regex_pending_save,
            Some(("Farm".to_owned(), "\"rity$\"".to_owned()))
        );
        assert!(!state.saved_regex_naming);

        let saved = crate::store::SavedRegex {
            id: 7,
            game: Game::Poe2,
            name: "Farm".to_owned(),
            regex: "\"rity$\"".to_owned(),
            created_at: 1,
        };
        state.apply_saved_regexes(Ok(vec![saved]));
        assert_eq!(state.saved_regexes.len(), 1);
        update(&mut state, Action::SavedRegexCopyRow(7));
        assert_eq!(state.pending_clipboard.as_deref(), Some("\"rity$\""));
        update(&mut state, Action::SavedRegexDeleteRow(7));
        assert_eq!(state.saved_regex_pending_delete, Some(7));
    }

    #[test]
    fn saved_regex_naming_can_be_cancelled() {
        let mut state = tablet_state();
        update(&mut state, Action::TabletToggleAffix(-2044629037));
        update(&mut state, Action::ToggleSavedRegex);
        update(&mut state, Action::SavedRegexBeginSave);
        update(&mut state, Action::SavedRegexNameInput('x'));
        update(&mut state, Action::SavedRegexNameCancel);
        assert!(!state.saved_regex_naming);
        assert!(state.saved_regex_name_input.is_empty());
        assert!(state.saved_regex_draft.is_none());
    }
    #[test]
    fn opening_the_update_button_requests_the_release_url() {
        let mut state = state();
        state.update_available = Some(crate::update::LatestRelease {
            tag_name: "v9.9.9".to_owned(),
            html_url: "https://example.test/release".to_owned(),
        });
        update(&mut state, Action::OpenUpdatePage);
        assert_eq!(
            state.pending_update_open.as_deref(),
            Some("https://example.test/release")
        );
    }

    #[test]
    fn applying_an_update_check_sets_or_clears_the_button() {
        let mut state = state();
        state.pending_update_check = true;
        state.apply_update_result(Ok(Some(crate::update::LatestRelease {
            tag_name: "v9.9.9".to_owned(),
            html_url: "https://example.test/release".to_owned(),
        })));
        assert!(state.update_available.is_some());
        assert!(!state.pending_update_check);

        state.apply_update_result(Ok(None));
        assert!(state.update_available.is_none());
    }
}
