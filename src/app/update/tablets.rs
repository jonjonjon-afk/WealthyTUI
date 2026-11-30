use super::super::*;

impl AppState {
    pub(super) fn handle_tablet_focus_search(&mut self) {
        commit_tablet_value(self);
        self.tablet_search_focused = true;
    }

    pub(super) fn handle_tablet_blur_search(&mut self) {
        self.tablet_search_focused = false;
    }

    pub(super) fn handle_tablet_search_input(&mut self, character: char) {
        self.tablet_search.push(character);
        self.tablet_scroll = 0;
    }

    pub(super) fn handle_tablet_search_backspace(&mut self) {
        self.tablet_search.pop();
        self.tablet_scroll = 0;
    }

    pub(super) fn handle_tablet_set_tag(&mut self, tag: Option<String>) {
        self.tablet_tag = tag;
        self.tablet_scroll = 0;
    }

    pub(super) fn handle_tablet_toggle_rarity(&mut self, rarity: crate::tablets::TabletRarity) {
        self.tablet_builder.rarities.toggle(rarity);
    }

    pub(super) fn handle_tablet_toggle_type(&mut self, kind: crate::tablets::TabletType) {
        self.tablet_builder.types.toggle(kind);
        self.tablet_scroll = 0;
    }

    pub(super) fn handle_tablet_toggle_affix(&mut self, id: i64) {
        commit_tablet_value(self);
        self.tablet_builder.toggle_affix(id);
        if !self.tablet_builder.is_selected(id) && self.tablet_value_focus == Some(id) {
            self.tablet_value_focus = None;
            self.tablet_value_input.clear();
        }
    }

    pub(super) fn handle_tablet_set_match_all(&mut self, all: bool) {
        self.tablet_builder.match_all = all;
    }

    pub(super) fn handle_tablet_toggle_round10(&mut self) {
        self.tablet_builder.round10 = !self.tablet_builder.round10;
    }

    pub(super) fn handle_tablet_uses_step(&mut self, delta: i32) {
        self.tablet_builder.min_uses = match (self.tablet_builder.min_uses, delta.signum()) {
            (None, 1) => Some(1),
            (None, _) => Some(18),
            (Some(1), -1) => None,
            (Some(18), 1) => None,
            (Some(value), 1) => Some((value + 1).min(18)),
            (Some(value), -1) => Some(value.saturating_sub(1).max(1)),
            (Some(value), _) => Some(value),
        };
    }

    pub(super) fn handle_tablet_focus_value(&mut self, id: i64) {
        commit_tablet_value(self);
        let has_range = self
            .tablet_catalog
            .as_ref()
            .and_then(|catalog| catalog.token(id))
            .is_some_and(|token| !token.ranges.is_empty());
        if has_range && self.tablet_builder.is_selected(id) {
            self.tablet_search_focused = false;
            self.tablet_value_input = self
                .tablet_builder
                .selection_mut(id)
                .and_then(|selection| selection.value)
                .map(|value| value.to_string())
                .unwrap_or_default();
            self.tablet_value_focus = Some(id);
        }
    }

    pub(super) fn handle_tablet_value_input(&mut self, character: char) {
        if self.tablet_value_focus.is_some()
            && character.is_ascii_digit()
            && self.tablet_value_input.len() < 3
        {
            self.tablet_value_input.push(character);
        }
    }

    pub(super) fn handle_tablet_value_backspace(&mut self) {
        if self.tablet_value_focus.is_some() {
            self.tablet_value_input.pop();
        }
    }

    pub(super) fn handle_tablet_value_commit(&mut self) {
        commit_tablet_value(self);
    }

    pub(super) fn handle_tablet_value_cancel(&mut self) {
        self.tablet_value_focus = None;
        self.tablet_value_input.clear();
    }

    pub(super) fn handle_tablet_clear(&mut self) {
        commit_tablet_value(self);
        self.tablet_builder.reset();
        self.tablet_search.clear();
        self.tablet_search_focused = false;
        self.tablet_tag = None;
        self.tablet_scroll = 0;
    }

    pub(super) fn handle_tablet_scroll_target(&mut self) {}

    pub(super) fn handle_tablet_scroll(&mut self, delta: i32) {
        let rows = self.visible_tablet_tokens().len();
        let max = rows.saturating_sub(self.tablet_list_rows.max(1));
        self.tablet_scroll = (self.tablet_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }
}
