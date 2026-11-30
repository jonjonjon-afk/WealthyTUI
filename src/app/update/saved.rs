use super::super::*;

impl AppState {
    pub(super) fn handle_toggle_saved_regex(&mut self) {
        if self.saved_regex_open {
            close_saved_regex(self);
        } else {
            self.saved_regex_open = true;
            self.saved_regex_naming = false;
            self.saved_regex_name_input.clear();
            self.saved_regex_draft = None;
            self.saved_regex_error = None;
            self.saved_regex_cursor = 0;
            self.saved_regex_scroll = 0;
            self.saved_regex_pending_load = true;
            self.saved_regex_loading = true;
        }
    }

    pub(super) fn handle_saved_regex_close(&mut self) {
        close_saved_regex(self);
    }

    pub(super) fn handle_saved_regex_retry(&mut self) {
        self.saved_regex_error = None;
        self.saved_regex_pending_load = true;
        self.saved_regex_loading = true;
    }

    pub(super) fn handle_saved_regex_begin_save(&mut self) {
        let Some((regex, _)) = self.current_regex() else {
            self.set_message("Regex data is still loading", self.now);
            return;
        };
        if regex.is_empty() {
            self.set_message("Build a regex before saving it", self.now);
            return;
        }
        self.saved_regex_draft = Some(regex);
        self.saved_regex_naming = true;
        self.saved_regex_name_input.clear();
    }

    pub(super) fn handle_saved_regex_name_input(&mut self, character: char) {
        if self.saved_regex_naming && self.saved_regex_name_input.chars().count() < 40 {
            self.saved_regex_name_input.push(character);
        }
    }

    pub(super) fn handle_saved_regex_name_backspace(&mut self) {
        if self.saved_regex_naming {
            self.saved_regex_name_input.pop();
        }
    }

    pub(super) fn handle_saved_regex_name_commit(&mut self) {
        if !self.saved_regex_naming {
            return;
        }
        let name = self.saved_regex_name_input.trim().to_owned();
        if name.is_empty() {
            self.set_message("Give the saved regex a name", self.now);
            return;
        }
        if let Some(regex) = self.saved_regex_draft.take() {
            self.saved_regex_pending_save = Some((name.clone(), regex));
            self.saved_regex_naming = false;
            self.saved_regex_name_input.clear();
            self.saved_regex_loading = true;
            self.set_message(format!("Saving '{name}'…"), self.now);
        }
    }

    pub(super) fn handle_saved_regex_name_cancel(&mut self) {
        self.saved_regex_naming = false;
        self.saved_regex_name_input.clear();
        self.saved_regex_draft = None;
    }

    pub(super) fn handle_saved_regex_move(&mut self, delta: i32) {
        if self.saved_regexes.is_empty() {
            return;
        }
        let last = self.saved_regexes.len() - 1;
        self.saved_regex_cursor =
            (self.saved_regex_cursor as i32 + delta).clamp(0, last as i32) as usize;
        clamp_saved_regex(self);
    }

    pub(super) fn handle_saved_regex_select(&mut self, index: usize) {
        if index < self.saved_regexes.len() {
            self.saved_regex_cursor = index;
            clamp_saved_regex(self);
        }
    }

    pub(super) fn handle_saved_regex_delete_cursor(&mut self) {
        if let Some(saved) = self.saved_regexes.get(self.saved_regex_cursor) {
            let id = saved.id;
            self.saved_regex_pending_delete = Some(id);
            self.saved_regex_loading = true;
            self.set_message("Deleting saved regex…", self.now);
        }
    }

    pub(super) fn handle_saved_regex_delete_row(&mut self, id: i64) {
        self.saved_regex_pending_delete = Some(id);
        self.saved_regex_loading = true;
        self.set_message("Deleting saved regex…", self.now);
    }

    pub(super) fn handle_saved_regex_copy_cursor(&mut self) {
        let id = self
            .saved_regexes
            .get(self.saved_regex_cursor)
            .map(|saved| saved.id);
        if let Some(id) = id {
            copy_saved_regex(self, id);
        }
    }

    pub(super) fn handle_saved_regex_copy_row(&mut self, id: i64) {
        copy_saved_regex(self, id);
    }

    pub(super) fn handle_saved_regex_scroll_target(&mut self) {}

    pub(super) fn handle_saved_regex_scroll(&mut self, delta: i32) {
        let max = self
            .saved_regexes
            .len()
            .saturating_sub(SAVED_REGEX_VISIBLE_ROWS.max(1));
        self.saved_regex_scroll =
            (self.saved_regex_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }
}
