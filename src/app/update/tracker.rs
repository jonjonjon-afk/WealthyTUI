use super::super::*;

impl AppState {
    pub(super) fn handle_toggle_tab_tracker(&mut self) {
        if self.is_historical() {
            self.set_message("Tracking is disabled while viewing a snapshot", self.now);
        } else {
            self.tracker_open = !self.tracker_open;
            self.search_focused = false;
            if self.tracker_open {
                self.filters_open = false;
                self.settings_open = false;
                self.regex_open = false;
                self.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
                // A tracker built from a synced snapshot only knows the tracked tabs. Fetch
                // the league's full list when this session has not read it yet; after a fetch
                // (or within the same session) the list is already complete.
                if !self.tracker_fetched && !self.tracker_loading {
                    self.tracker_refresh_requested = true;
                }
            } else {
                self.league_picker_open = false;
            }
        }
    }

    pub(super) fn handle_tracker_move(&mut self, delta: i32) {
        self.tracker.move_cursor(delta);
        // The popup clamps to its real list height when it draws; this keeps the cursor sane
        // between frames.
        self.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
    }

    pub(super) fn handle_tracker_toggle_cursor(&mut self) {
        match self.tracker.toggle_cursor() {
            Some(crate::tabs::TrackError::Full) => {
                self.set_message(TRACKER_FULL_MESSAGE, self.now);
            }
            Some(crate::tabs::TrackError::Cleared) => {}
            None => {}
        }
    }

    pub(super) fn handle_tracker_toggle_row(&mut self, index: usize) {
        self.tracker.cursor_to(index);
        self.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
        if let Some(crate::tabs::TrackError::Full) = self.tracker.toggle(index) {
            self.set_message(TRACKER_FULL_MESSAGE, self.now);
        }
    }

    pub(super) fn handle_tracker_clear(&mut self) {
        self.tracker.clear();
        self.set_message("Tracking cleared — syncs read no tabs now", self.now);
    }

    pub(super) fn handle_tracker_save(&mut self) {
        if self.tracker_open {
            self.pending_tracker_save = true;
            self.tracker_open = false;
            let summary = self.tracker.summary();
            self.set_message(format!("Saving tracked tabs ({summary})…"), self.now);
        }
    }

    pub(super) fn handle_tracker_refresh(&mut self) {
        self.tracker_refresh_requested = true;
        self.set_message("Reading your leagues and tabs…", self.now);
    }

    pub(super) fn handle_toggle_league_picker(&mut self) {
        if !self.tracker_open {
            return;
        }
        self.league_picker_open = !self.league_picker_open;
        if self.league_picker_open {
            self.league_cursor = self
                .leagues
                .iter()
                .position(|league| league.id == self.league)
                .unwrap_or(0);
            self.league_scroll = self
                .league_cursor
                .saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS.saturating_sub(1));
            if self.leagues.is_empty() && !self.tracker_loading {
                self.tracker_refresh_requested = true;
                self.set_message("Reading your leagues…", self.now);
            }
        }
    }

    pub(super) fn handle_tracker_close_league_picker(&mut self) {
        self.league_picker_open = false;
    }

    pub(super) fn handle_tracker_league_move(&mut self, delta: i32) {
        if self.leagues.is_empty() {
            self.league_cursor = 0;
        } else {
            let last = (self.leagues.len() - 1) as i32;
            self.league_cursor = (self.league_cursor as i32 + delta).clamp(0, last) as usize;
        }
        clamp_league_picker_scroll(self);
    }

    pub(super) fn handle_tracker_league_choose_cursor(&mut self) {
        if let Some(league) = self.leagues.get(self.league_cursor).cloned() {
            choose_league(self, league.id);
        }
    }

    pub(super) fn handle_tracker_league_scroll(&mut self, delta: i32) {
        let max = self
            .leagues
            .len()
            .saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS) as i32;
        self.league_scroll = (self.league_scroll as i32 + delta).clamp(0, max) as usize;
    }

    pub(super) fn handle_tracker_league_scroll_target(&mut self) {}

    pub(super) fn handle_tracker_toggle_remove_only(&mut self) {
        self.tracker.toggle_remove_only();
        let message = if self.tracker.hide_remove_only {
            format!(
                "Hiding {} remove-only tab(s) — use the popup button to show them",
                self.tracker.hidden_count()
            )
        } else {
            "Showing remove-only tabs".to_owned()
        };
        self.set_message(message, self.now);
        self.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
    }

    pub(super) fn handle_tracker_scroll(&mut self, delta: i32) {
        self.tracker.scroll_by(delta, TRACKER_VISIBLE_ROWS);
    }

    pub(super) fn handle_tracker_scroll_target(&mut self) {}

    pub(super) fn handle_tracker_select_league(&mut self, league: String) {
        choose_league(self, league);
    }
}
