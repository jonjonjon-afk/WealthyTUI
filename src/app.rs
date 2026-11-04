//! Application state and UI actions. `update` (M4) will consume actions; M3 only renders state.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::aggregate::{self, CategorySlice, Range, RangeSummary};
use crate::model::{Game, PriceData, SnapshotPoint, StashData, StashItem, StashTab, Timestamp};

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

/// Things a click can do. M3 registers them; M4 implements the state changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    SetChartMode(ChartMode),
    SetBreakdownMode(BreakdownMode),
    SetRange(Range),
    SetView(ViewMode),
    SelectTab(Option<String>),
    Sort(SortColumn),
    ToggleRow(String),
    ToggleAll,
    ScrollBy(i32),
    Sync,
    FocusSearch,
    OpenFilters,
    SelectSnapshot(i64),
}

/// Static metadata that comes from the sync/store rather than from the stash itself.
#[derive(Debug, Clone)]
pub struct StateMeta {
    pub source: String,
    pub game: Game,
    pub league: String,
    pub database: PathBuf,
    pub snapshot_id: i64,
    pub synced_at: Timestamp,
    pub now: Timestamp,
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub data: StashData,
    pub prices: PriceData,
    pub points: Vec<SnapshotPoint>,
    pub summaries: Vec<RangeSummary>,
    pub chart_mode: ChartMode,
    pub breakdown_mode: BreakdownMode,
    pub range: Range,
    pub view: ViewMode,
    pub sort: SortState,
    pub selected_tab: Option<String>,
    pub search: String,
    pub excluded: BTreeSet<String>,
    pub source: String,
    pub game: Game,
    pub league: String,
    pub database: PathBuf,
    pub snapshot_id: i64,
    pub synced_at: Timestamp,
    pub now: Timestamp,
    pub syncing: bool,
}

impl AppState {
    pub fn new(
        data: StashData,
        prices: PriceData,
        points: Vec<SnapshotPoint>,
        summaries: Vec<RangeSummary>,
        meta: StateMeta,
    ) -> Self {
        Self {
            data,
            prices,
            points,
            summaries,
            chart_mode: ChartMode::Total,
            breakdown_mode: BreakdownMode::Divines,
            range: Range::SevenDays,
            view: ViewMode::Tabs,
            sort: SortState::default(),
            selected_tab: None,
            search: String::new(),
            excluded: BTreeSet::new(),
            source: meta.source,
            game: meta.game,
            league: meta.league,
            database: meta.database,
            snapshot_id: meta.snapshot_id,
            synced_at: meta.synced_at,
            now: meta.now,
            syncing: false,
        }
    }

    pub fn summary(&self) -> Option<&RangeSummary> {
        self.summaries
            .iter()
            .find(|summary| summary.range == self.range)
    }

    /// Items after the tab filter, search and sort. The checkbox exclusions affect totals later,
    /// not which rows are listed.
    pub fn visible_items(&self) -> Vec<&StashItem> {
        let search = self.search.to_lowercase();
        let mut items: Vec<&StashItem> = self
            .data
            .items
            .iter()
            .filter(|item| match &self.selected_tab {
                Some(tab) => item.tab == *tab,
                None => true,
            })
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
            ordering.then_with(|| left.name.cmp(&right.name))
        });
        items
    }

    pub fn tabs(&self) -> &[StashTab] {
        &self.data.tabs
    }

    pub fn breakdown(&self) -> Vec<CategorySlice> {
        let items: Vec<StashItem> = self.visible_items().into_iter().cloned().collect();
        aggregate::breakdown(&items, self.prices.chaos_per_divine)
    }

    pub fn visible_total_chaos(&self) -> f64 {
        self.visible_items()
            .into_iter()
            .filter(|item| !self.excluded.contains(&item.name))
            .map(|item| item.total_chaos())
            .sum()
    }

    pub fn visible_total_divines(&self) -> Option<f64> {
        crate::money::to_divines(self.visible_total_chaos(), self.prices.chaos_per_divine)
    }

    pub fn is_excluded(&self, name: &str) -> bool {
        self.excluded.contains(name)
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

    fn state() -> AppState {
        let data = StashData {
            items: vec![
                item("Chaos Orb", "$$$", 10, 1.0),
                item("Divine Orb", "$$$", 1, 394.0),
                item("Scroll of Wisdom", "dump", 20, 0.2),
            ],
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
        };
        AppState::new(
            data,
            PriceData {
                chaos_per_divine: 394.0,
            },
            vec![],
            vec![],
            StateMeta {
                source: "mock".to_owned(),
                game: Game::Poe1,
                league: "Allflame".to_owned(),
                database: PathBuf::from("/tmp/x.sqlite3"),
                snapshot_id: 1,
                synced_at: 0,
                now: 0,
            },
        )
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
    fn tab_filter_and_search_narrow_the_rows() {
        let mut state = state();
        state.selected_tab = Some("dump".to_owned());
        assert_eq!(state.visible_items().len(), 1);
        state.selected_tab = None;
        state.search = "orb".to_owned();
        assert_eq!(state.visible_items().len(), 2);
    }

    #[test]
    fn excluding_a_row_removes_it_from_the_total() {
        let mut state = state();
        let before = state.visible_total_chaos();
        state.excluded.insert("Divine Orb".to_owned());
        assert_eq!(before - state.visible_total_chaos(), 394.0);
    }
}
