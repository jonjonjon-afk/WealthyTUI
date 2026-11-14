//! Tracked stash tabs: which tabs a sync reads, stored per game and league.
//!
//! The official API returns the tab list in one request, so the UI can always show every tab while
//! a sync only reads the tracked ones. An empty tracked set means "read no tabs": the user chooses
//! what to sync (up to [`MAX_TRACKED_TABS`]) and the sync never reads the whole league by accident.

use std::collections::BTreeSet;

use crate::model::{Game, StashTab};
use crate::store::MAX_TRACKED_TABS;

/// What the tracker needs to know about one tab of the league.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedTab {
    /// Stable provider id supplied by the tab list.
    pub id: String,
    pub name: String,
    /// Provider tab type (`CurrencyStash`, `Folder`, …), shown as a hint.
    pub kind: String,
    /// Position in the stash tab list.
    pub index: usize,
    pub tracked: bool,
}

impl TrackedTab {
    pub fn label(&self) -> String {
        format!("[{}] {}", if self.tracked { 'x' } else { ' ' }, self.name)
    }
}

/// The tabs a user can choose from, and which of them are tracked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabTracker {
    pub tabs: Vec<TrackedTab>,
    /// Cursor row in the list.
    pub cursor: usize,
    /// First visible row.
    pub scroll: usize,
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
    pub fn from_tabs(available: &[(String, String, String)], tracked_ids: &[String]) -> Self {
        let tracked: BTreeSet<&str> = tracked_ids.iter().map(String::as_str).collect();
        Self {
            tabs: available
                .iter()
                .enumerate()
                .map(|(index, (id, name, kind))| TrackedTab {
                    tracked: tracked.contains(id.as_str()),
                    id: id.clone(),
                    name: name.clone(),
                    kind: kind.clone(),
                    index,
                })
                .collect(),
            cursor: 0,
            scroll: 0,
        }
    }

    pub fn tracked_count(&self) -> usize {
        self.tabs.iter().filter(|tab| tab.tracked).count()
    }

    /// Tracked tab ids in stash order. Empty means "read every tab".
    pub fn tracked_ids(&self) -> Vec<String> {
        self.tabs
            .iter()
            .filter(|tab| tab.tracked)
            .map(|tab| tab.id.clone())
            .collect()
    }

    /// The tracked tab names, for the status bar.
    pub fn tracked_names(&self) -> Vec<String> {
        self.tabs
            .iter()
            .filter(|tab| tab.tracked)
            .map(|tab| tab.name.clone())
            .collect()
    }

    pub fn is_tracked(&self, id: &str) -> bool {
        self.tabs.iter().any(|tab| tab.id == id && tab.tracked)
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
        for tab in &mut self.tabs {
            tab.tracked = false;
        }
        Some(TrackError::Cleared)
    }

    /// The saved selection as snapshot tabs, ready for the store.
    pub fn to_stash_tabs(&self) -> Vec<StashTab> {
        self.tabs
            .iter()
            .filter(|tab| tab.tracked)
            .map(|tab| StashTab {
                id: tab.id.clone(),
                name: tab.name.clone(),
                colour: None,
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
