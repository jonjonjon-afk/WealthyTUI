use super::super::*;

impl AppState {
    pub(super) fn handle_toggle_regex(&mut self) {
        if self.regex_open {
            commit_regex_editors(self);
            close_saved_regex(self);
            self.regex_open = false;
        } else {
            self.regex_open = true;
            self.search_focused = false;
            self.filters_open = false;
            self.settings_open = false;
            self.tracker_open = false;
            self.league_picker_open = false;
            if !RegexMode::for_game(self.game).contains(&self.regex_mode) {
                self.regex_mode = RegexMode::default_for_game(self.game);
            }
            if regex_data_missing(self) {
                begin_regex_load(self, false);
            }
        }
    }

    pub(super) fn handle_regex_close(&mut self) {
        commit_regex_editors(self);
        close_saved_regex(self);
        self.regex_open = false;
    }

    pub(super) fn handle_regex_retry(&mut self) {
        if self.tablet_loading {
            return;
        }
        self.tablet_error = None;
        begin_regex_load(self, false);
    }

    pub(super) fn handle_regex_refresh(&mut self) {
        if self.tablet_loading {
            return;
        }
        self.tablet_error = None;
        begin_regex_load(self, true);
    }

    pub(super) fn handle_set_regex_mode(&mut self, mode: RegexMode) {
        commit_regex_editors(self);
        close_saved_regex(self);
        if !RegexMode::for_game(self.game).contains(&mode) {
            return;
        }
        self.regex_mode = mode;
        self.tablet_search_focused = false;
        self.waystone_search_focused = false;
        self.vendor_search_focused = false;
        self.poe1_gems_search_focused = false;
        self.poe1_maps_search_focused = false;
        if regex_data_missing(self) {
            begin_regex_load(self, false);
        }
    }

    pub(super) fn handle_regex_copy(&mut self) {
        commit_regex_editors(self);
        match self.current_regex() {
            Some((regex, label)) if !regex.is_empty() => {
                copy_regex_text(self, &regex, label);
            }
            Some((_, label)) => {
                self.regex_copy_until = None;
                self.regex_copy_chars = None;
                self.set_message(
                    format!("Choose at least one {label} filter or modifier first"),
                    self.now,
                );
            }
            None => {
                self.set_message("Regex data is still loading", self.now);
            }
        }
    }

    pub(super) fn handle_regex_noop(&mut self) {}
}
