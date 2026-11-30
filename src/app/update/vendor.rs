use super::super::*;

impl AppState {
    pub(super) fn handle_vendor_toggle(&mut self, toggle: VendorToggle) {
        let selected = toggle.is_set(self.vendor_builder.selected_group());
        toggle.set(self.vendor_builder.selected_group_mut(), !selected);
    }

    pub(super) fn handle_vendor_set_condition(&mut self, condition: VendorCondition) {
        self.vendor_builder.selected_group_mut().condition = condition;
    }

    pub(super) fn handle_vendor_select_group(&mut self, index: usize) {
        commit_vendor_level(self);
        self.vendor_builder.select(index);
        self.vendor_scroll = 0;
    }

    pub(super) fn handle_vendor_add_group(&mut self) {
        commit_vendor_level(self);
        self.vendor_builder.add_group();
        self.vendor_scroll = 0;
    }

    pub(super) fn handle_vendor_remove_group(&mut self) {
        commit_vendor_level(self);
        self.vendor_builder.remove_group();
        self.vendor_scroll = 0;
    }

    pub(super) fn handle_vendor_focus_level(&mut self, field: VendorNumberField) {
        commit_vendor_level(self);
        let value = vendor_level(&self.vendor_builder, field);
        self.vendor_number_input = if value == 0 {
            String::new()
        } else {
            value.to_string()
        };
        self.vendor_number_focus = Some(field);
    }

    pub(super) fn handle_vendor_level_input(&mut self, character: char) {
        if self.vendor_number_focus.is_some()
            && character.is_ascii_digit()
            && self.vendor_number_input.len() < 2
        {
            self.vendor_number_input.push(character);
        }
    }

    pub(super) fn handle_vendor_level_backspace(&mut self) {
        if self.vendor_number_focus.is_some() {
            self.vendor_number_input.pop();
        }
    }

    pub(super) fn handle_vendor_level_commit(&mut self) {
        commit_vendor_level(self);
    }

    pub(super) fn handle_vendor_level_cancel(&mut self) {
        self.vendor_number_focus = None;
        self.vendor_number_input.clear();
    }

    pub(super) fn handle_vendor_focus_search(&mut self) {
        commit_vendor_level(self);
        self.vendor_number_focus = None;
        self.vendor_search_focused = true;
    }

    pub(super) fn handle_vendor_blur_search(&mut self) {
        self.vendor_search_focused = false;
    }

    pub(super) fn handle_vendor_search_input(&mut self, character: char) {
        self.vendor_search.push(character);
        self.vendor_scroll = 0;
    }

    pub(super) fn handle_vendor_search_backspace(&mut self) {
        self.vendor_search.pop();
        self.vendor_scroll = 0;
    }

    pub(super) fn handle_vendor_clear(&mut self) {
        commit_vendor_level(self);
        self.vendor_builder.reset();
        self.vendor_number_focus = None;
        self.vendor_number_input.clear();
        self.vendor_search.clear();
        self.vendor_search_focused = false;
        self.vendor_scroll = 0;
    }

    pub(super) fn handle_vendor_scroll_target(&mut self) {}

    pub(super) fn handle_vendor_scroll(&mut self, delta: i32) {
        let max = self
            .vendor_total_lines
            .saturating_sub(self.vendor_list_rows.max(1));
        self.vendor_scroll = (self.vendor_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }
}
