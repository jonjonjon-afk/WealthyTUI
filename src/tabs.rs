//! Tracked stash tabs: which tabs a sync reads, stored per game and league.
//!
//! The official API returns the tab list in one request, so the UI can always show every tab while
//! a sync only reads the tracked ones. An empty tracked set means "read no tabs": the user chooses
//! what to sync (up to [`MAX_TRACKED_TABS`]) and the sync never reads the whole league by accident.

use std::collections::BTreeSet;

use crate::model::{Game, StashTab};
use crate::store::MAX_TRACKED_TABS;

/// One tab offered by the provider, before the user has decided to track it.
///
/// This is the same information the tab chips use, including the provider colour, so the tracker can
/// render a tab exactly like the rest of the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableTab {
    pub id: String,
    pub name: String,
    /// Provider tab type (`CurrencyStash`, `Folder`, …).
    pub kind: String,
    /// Provider colour (`#rrggbb`), when one is known.
    pub colour: Option<String>,
}

impl AvailableTab {
    /// Build an entry from the tab list tuple used by the providers and tests.
    pub fn new(id: impl Into<String>, name: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            colour: None,
        }
    }

    /// Build an entry from a stored/synced tab, keeping its colour and type hint.
    pub fn from_stash_tab(tab: &StashTab) -> Self {
        Self {
            id: tab.id.clone(),
            name: tab.name.clone(),
            kind: tab.kind.clone().unwrap_or_default(),
            colour: tab.colour.clone(),
        }
    }
}

/// What the tracker needs to know about one tab of the league.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedTab {
    /// Stable provider id supplied by the tab list.
    pub id: String,
    pub name: String,
    /// Provider tab type (`CurrencyStash`, `Folder`, …), shown as a hint.
    pub kind: String,
    /// Provider colour (`#rrggbb`), so the tracker row matches the tab chips and item table.
    pub colour: Option<String>,
    /// Position in the stash tab list.
    pub index: usize,
    pub tracked: bool,
}

impl TrackedTab {
    pub fn label(&self) -> String {
        format!("[{}] {}", if self.tracked { 'x' } else { ' ' }, self.name)
    }
}

/// Tabs the tracker hides when "remove-only" filtering is on. They still count as tracked.
const REMOVE_ONLY: &str = "(Remove-only)";

/// The tabs a user can choose from, and which of them are tracked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabTracker {
    /// Tabs currently shown in the list.
    pub tabs: Vec<TrackedTab>,
    /// Remove-only tabs moved out of `tabs` while the filter is on. Their tracked state is kept.
    pub hidden: Vec<TrackedTab>,
    /// Cursor row in the visible list.
    pub cursor: usize,
    /// First visible row.
    pub scroll: usize,
    /// Hide `(Remove-only)` tabs. Standard league has hundreds of them; other leagues have none.
    pub hide_remove_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackError {
    /// The tracker already holds [`MAX_TRACKED_TABS`] tabs.
    Full,
    /// Every tracked tab was removed (an empty set is valid; it means "all tabs").
    Cleared,
}

impl TabTracker {
    /// Build the tracker from the league's tabs and the ids that are currently tracked.
    ///
    /// Remove-only tabs start hidden: they make up most of a long-standing Standard stash and are
    /// rarely what a user tracks. Pressing `h` (or clicking the toggle) shows them again.
    pub fn from_tabs(available: &[(String, String, String)], tracked_ids: &[String]) -> Self {
        let available: Vec<AvailableTab> = available
            .iter()
            .map(|(id, name, kind)| AvailableTab::new(id, name, kind))
            .collect();
        Self::from_available(&available, tracked_ids)
    }

    /// Same as [`Self::from_tabs`] for provider entries that also carry a colour.
    pub fn from_available(available: &[AvailableTab], tracked_ids: &[String]) -> Self {
        let tracked: BTreeSet<&str> = tracked_ids.iter().map(String::as_str).collect();
        let mut tracker = Self {
            tabs: available
                .iter()
                .enumerate()
                .map(|(index, tab)| TrackedTab {
                    tracked: tracked.contains(tab.id.as_str()),
                    id: tab.id.clone(),
                    name: tab.name.clone(),
                    kind: tab.kind.clone(),
                    colour: tab.colour.clone(),
                    index,
                })
                .collect(),
            hidden: Vec::new(),
            cursor: 0,
            scroll: 0,
            hide_remove_only: true,
        };
        tracker.apply_remove_only_filter();
        tracker
    }

    /// Every tab, visible and hidden.
    fn all(&self) -> impl Iterator<Item = &TrackedTab> {
        self.tabs.iter().chain(self.hidden.iter())
    }

    pub fn tracked_count(&self) -> usize {
        self.all().filter(|tab| tab.tracked).count()
    }

    /// Tracked tab ids in stash order. Empty means "read every tab".
    pub fn tracked_ids(&self) -> Vec<String> {
        let mut ids: Vec<(usize, String)> = self
            .all()
            .filter(|tab| tab.tracked)
            .map(|tab| (tab.index, tab.id.clone()))
            .collect();
        ids.sort_by_key(|(index, _)| *index);
        ids.into_iter().map(|(_, id)| id).collect()
    }

    /// The tracked tab names, for the status bar.
    pub fn tracked_names(&self) -> Vec<String> {
        self.all()
            .filter(|tab| tab.tracked)
            .map(|tab| tab.name.clone())
            .collect()
    }

    pub fn is_tracked(&self, id: &str) -> bool {
        self.all().any(|tab| tab.id == id && tab.tracked)
    }

    pub fn hidden_count(&self) -> usize {
        self.hidden.len()
    }

    /// Toggle the remove-only filter and move the matching tabs between `tabs` and `hidden`.
    pub fn set_hide_remove_only(&mut self, hide: bool) {
        if self.hide_remove_only == hide {
            return;
        }
        self.hide_remove_only = hide;
        self.apply_remove_only_filter();
    }

    pub fn toggle_remove_only(&mut self) {
        self.set_hide_remove_only(!self.hide_remove_only);
    }

    fn apply_remove_only_filter(&mut self) {
        if self.hide_remove_only {
            let (hidden, kept): (Vec<TrackedTab>, Vec<TrackedTab>) = std::mem::take(&mut self.tabs)
                .into_iter()
                .partition(|tab| tab.name.contains(REMOVE_ONLY));
            self.tabs = kept;
            self.hidden = hidden;
        } else if !self.hidden.is_empty() {
            let mut all: Vec<TrackedTab> = std::mem::take(&mut self.tabs);
            all.append(&mut self.hidden);
            all.sort_by_key(|tab| tab.index);
            self.tabs = all;
        }
        self.cursor = self.cursor.min(self.tabs.len().saturating_sub(1));
        self.scroll = self.scroll.min(self.tabs.len().saturating_sub(1));
    }

    /// Toggle the tab at `index`. Returns an error when the cap is reached.
    pub fn toggle(&mut self, index: usize) -> Option<TrackError> {
        let tracked_count = self.tracked_count();
        let tab = self.tabs.get_mut(index)?;
        if tab.tracked {
            tab.tracked = false;
            return None;
        }
        if tracked_count >= MAX_TRACKED_TABS {
            return Some(TrackError::Full);
        }
        tab.tracked = true;
        None
    }

    pub fn toggle_cursor(&mut self) -> Option<TrackError> {
        self.toggle(self.cursor)
    }

    /// Toggle a tab by its id (used by the tab chips).
    pub fn toggle_id(&mut self, id: &str) -> Option<TrackError> {
        let index = self.tabs.iter().position(|tab| tab.id == id)?;
        self.toggle(index)
    }

    pub fn clear(&mut self) -> Option<TrackError> {
        for tab in self.tabs.iter_mut().chain(self.hidden.iter_mut()) {
            tab.tracked = false;
        }
        Some(TrackError::Cleared)
    }

    /// The saved selection as snapshot tabs, ready for the store.
    pub fn to_stash_tabs(&self) -> Vec<StashTab> {
        let mut tabs: Vec<&TrackedTab> = self.all().filter(|tab| tab.tracked).collect();
        tabs.sort_by_key(|tab| tab.index);
        tabs.into_iter()
            .map(|tab| StashTab {
                id: tab.id.clone(),
                name: tab.name.clone(),
                colour: tab.colour.clone(),
                position: tab.index as u32,
                item_count: 0,
                total_chaos: 0.0,
                stale: false,
                kind: Some(tab.kind.clone()).filter(|kind| !kind.is_empty()),
            })
            .collect()
    }

    /// One-line summary used by the popup title and the tab row.
    pub fn summary(&self) -> String {
        match self.tracked_count() {
            0 => "Nothing tracked".to_owned(),
            count => format!("{count}/{MAX_TRACKED_TABS} tracked"),
        }
    }

    /// Scroll the visible list without moving the cursor out of view.
    pub fn scroll_by(&mut self, delta: i32, visible: usize) {
        let visible = visible.max(1);
        let max = self.tabs.len().saturating_sub(visible) as i32;
        self.scroll = (self.scroll as i32 + delta).clamp(0, max) as usize;
        if self.cursor < self.scroll {
            self.cursor = self.scroll;
        } else if self.cursor >= self.scroll + visible {
            self.cursor = self.scroll + visible - 1;
        }
    }

    /// Move the cursor, clamped to the list.
    pub fn move_cursor(&mut self, delta: i32) {
        if self.tabs.is_empty() {
            self.cursor = 0;
            return;
        }
        let last = (self.tabs.len() - 1) as i32;
        self.cursor = (self.cursor as i32 + delta).clamp(0, last) as usize;
    }

    pub fn cursor_to(&mut self, index: usize) {
        if !self.tabs.is_empty() {
            self.cursor = index.min(self.tabs.len() - 1);
        }
    }

    /// Keep the cursor inside the visible rows.
    pub fn clamp_scroll(&mut self, visible: usize) {
        let visible = visible.max(1);
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + visible {
            self.scroll = self.cursor + 1 - visible;
        }
        let max_scroll = self.tabs.len().saturating_sub(visible);
        self.scroll = self.scroll.min(max_scroll);
    }
}

/// Load the tracker for a league. `available` comes from the provider's tab list.
pub fn load(
    store: &crate::store::Store,
    game: Game,
    league: &str,
    available: &[(String, String, String)],
) -> Result<TabTracker, crate::store::StoreError> {
    let tracked = store.tracked_tabs(game, league)?;
    let ids: Vec<String> = tracked.into_iter().map(|tab| tab.id).collect();
    Ok(TabTracker::from_tabs(available, &ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn available() -> Vec<(String, String, String)> {
        vec![
            ("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned()),
            ("b".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
            ("c".to_owned(), "stuff".to_owned(), "Folder".to_owned()),
        ]
    }

    #[test]
    fn nothing_tracked_means_no_tabs() {
        let tracker = TabTracker::from_tabs(&available(), &[]);
        assert_eq!(tracker.tracked_count(), 0);
        assert!(tracker.tracked_ids().is_empty());
        assert_eq!(tracker.summary(), "Nothing tracked");
    }

    #[test]
    fn toggling_marks_tabs_and_respects_the_cap() {
        let mut tracker = TabTracker::from_tabs(&available(), &["b".to_owned()]);
        assert!(tracker.is_tracked("b"));
        assert_eq!(tracker.summary(), "1/10 tracked");
        tracker.toggle(0);
        assert_eq!(tracker.tracked_ids(), vec!["a", "b"]);
        tracker.toggle_cursor();
        assert!(!tracker.is_tracked("a"), "the cursor was on 'a'");

        let mut many: Vec<(String, String, String)> = (0..12)
            .map(|index| {
                (
                    format!("t{index}"),
                    format!("Tab {index}"),
                    "NormalStash".to_owned(),
                )
            })
            .collect();
        many.truncate(12);
        let mut tracker = TabTracker::from_tabs(&many, &[]);
        for index in 0..10 {
            assert_eq!(tracker.toggle(index), None);
        }
        assert_eq!(tracker.toggle(10), Some(TrackError::Full));
        assert_eq!(tracker.tracked_count(), 10);
        assert_eq!(
            tracker.tabs.len(),
            12,
            "tracking tabs must never remove the rest of the list"
        );
        assert_eq!(tracker.toggle(0), None, "untracking is always allowed");
    }

    #[test]
    fn toggling_a_chip_by_id_works_and_clear_removes_everything() {
        let mut tracker = TabTracker::from_tabs(&available(), &[]);
        assert_eq!(tracker.toggle_id("c"), None);
        assert!(tracker.is_tracked("c"));
        assert_eq!(tracker.toggle_id("missing"), None);
        assert_eq!(tracker.clear(), Some(TrackError::Cleared));
        assert_eq!(tracker.tracked_count(), 0);
    }

    #[test]
    fn available_tabs_keep_the_provider_colour() {
        let available = vec![
            AvailableTab {
                colour: Some("#ff0000".to_owned()),
                ..AvailableTab::new("a", "$$$", "CurrencyStash")
            },
            AvailableTab::new("b", "Maps", "MapStash"),
        ];
        let tracker = TabTracker::from_available(&available, &[]);
        assert_eq!(tracker.tabs[0].colour.as_deref(), Some("#ff0000"));
        assert_eq!(tracker.tabs[1].colour, None);
        let mut tracker = tracker;
        tracker.toggle(0);
        let saved = tracker.to_stash_tabs();
        assert_eq!(saved[0].colour.as_deref(), Some("#ff0000"));
    }

    #[test]
    fn the_selection_round_trips_through_the_store() {
        let dir = TempDir::new().unwrap();
        let mut store = crate::store::Store::open(&dir.path().join("t.sqlite3")).unwrap();
        let mut tracker = TabTracker::from_tabs(&available(), &[]);
        tracker.toggle(0);
        tracker.toggle(2);
        let tabs = tracker.to_stash_tabs();
        store
            .set_tracked_tabs(Game::Poe1, "Standard", &tabs)
            .unwrap();
        let reloaded = load(&store, Game::Poe1, "Standard", &available()).unwrap();
        assert_eq!(reloaded.tracked_ids(), vec!["a", "c"]);
        assert_eq!(reloaded.summary(), "2/10 tracked");
    }

    #[test]
    fn the_cursor_and_scroll_stay_inside_the_list() {
        let many: Vec<(String, String, String)> = (0..20)
            .map(|index| {
                (
                    format!("t{index}"),
                    "Tab".to_owned(),
                    "NormalStash".to_owned(),
                )
            })
            .collect();
        let mut tracker = TabTracker::from_tabs(&many, &[]);
        tracker.move_cursor(-5);
        assert_eq!(tracker.cursor, 0);
        tracker.move_cursor(100);
        assert_eq!(tracker.cursor, 19);
        tracker.clamp_scroll(5);
        assert_eq!(tracker.scroll, 15);
        tracker.move_cursor(-100);
        tracker.clamp_scroll(5);
        assert_eq!(tracker.scroll, 0);
        tracker.cursor_to(7);
        tracker.clamp_scroll(5);
        assert_eq!(tracker.scroll, 3);
    }
}

#[cfg(test)]
mod remove_only_tests {
    use super::*;

    fn tabs() -> Vec<(String, String, String)> {
        vec![
            (
                "a".to_owned(),
                "Currency".to_owned(),
                "CurrencyStash".to_owned(),
            ),
            (
                "b".to_owned(),
                "Old (Remove-only)".to_owned(),
                "NormalStash".to_owned(),
            ),
            ("c".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
        ]
    }

    #[test]
    fn remove_only_tabs_start_hidden_and_can_be_shown_again() {
        let mut tracker = TabTracker::from_tabs(&tabs(), &[]);
        assert_eq!(tracker.tabs.len(), 2);
        assert_eq!(tracker.hidden_count(), 1);
        assert!(
            tracker
                .tabs
                .iter()
                .all(|tab| !tab.name.contains("Remove-only"))
        );

        tracker.toggle_remove_only();
        assert_eq!(tracker.tabs.len(), 3);
        assert_eq!(tracker.hidden_count(), 0);
        assert_eq!(
            tracker
                .tabs
                .iter()
                .map(|tab| tab.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"],
            "showing keeps stash order"
        );
    }

    #[test]
    fn a_tracked_remove_only_tab_stays_tracked_while_hidden() {
        let mut tracker = TabTracker::from_tabs(&tabs(), &["b".to_owned()]);
        assert_eq!(tracker.tracked_count(), 1);
        assert_eq!(tracker.tracked_ids(), vec!["b"]);
        assert_eq!(tracker.to_stash_tabs().len(), 1);
        tracker.clear();
        assert_eq!(tracker.tracked_count(), 0);
    }

    #[test]
    fn scrolling_moves_the_window_and_keeps_the_cursor_visible() {
        let many: Vec<(String, String, String)> = (0..30)
            .map(|index| {
                (
                    format!("t{index}"),
                    format!("Tab {index}"),
                    "NormalStash".to_owned(),
                )
            })
            .collect();
        let mut tracker = TabTracker::from_tabs(&many, &[]);
        tracker.scroll_by(10, 5);
        assert_eq!(tracker.scroll, 10);
        assert_eq!(tracker.cursor, 10);
        tracker.scroll_by(-4, 5);
        assert_eq!(tracker.scroll, 6);
        assert_eq!(tracker.cursor, 10, "the cursor was still inside the window");
        tracker.scroll_by(1000, 5);
        assert_eq!(tracker.scroll, 25);
        assert_eq!(
            tracker.cursor, 25,
            "scrolling past the end keeps the cursor at the top"
        );
    }
}
