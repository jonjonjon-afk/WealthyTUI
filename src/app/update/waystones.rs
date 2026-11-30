use super::super::*;

impl AppState {
    pub(super) fn handle_waystone_focus_search(&mut self) {
        commit_waystone_value(self);
        commit_waystone_number(self);
        self.waystone_search_focused = true;
        self.tablet_search_focused = false;
    }

    pub(super) fn handle_waystone_blur_search(&mut self) {
        self.waystone_search_focused = false;
    }

    pub(super) fn handle_waystone_search_input(&mut self, character: char) {
        self.waystone_search.push(character);
        self.waystone_scroll = 0;
    }

    pub(super) fn handle_waystone_search_backspace(&mut self) {
        self.waystone_search.pop();
        self.waystone_scroll = 0;
    }

    pub(super) fn handle_waystone_toggle_rarity(&mut self, rarity: crate::tablets::TabletRarity) {
        self.waystone_builder.rarities.toggle(rarity);
    }

    pub(super) fn handle_waystone_toggle_state(&mut self, kind: WaystoneState) {
        let current = match kind {
            WaystoneState::Corrupted => self.waystone_builder.state.corrupted,
            WaystoneState::Uncorrupted => self.waystone_builder.state.uncorrupted,
            WaystoneState::Delirious => self.waystone_builder.state.delirious,
        };
        match kind {
            WaystoneState::Corrupted => self.waystone_builder.state.corrupted = !current,
            WaystoneState::Uncorrupted => self.waystone_builder.state.uncorrupted = !current,
            WaystoneState::Delirious => self.waystone_builder.state.delirious = !current,
        }
    }

    pub(super) fn handle_waystone_toggle_round10(&mut self) {
        self.waystone_builder.round10 = !self.waystone_builder.round10
    }

    pub(super) fn handle_waystone_set_match(&mut self, mode: WaystoneMatch) {
        self.waystone_builder.wanted_match = mode;
    }

    pub(super) fn handle_waystone_set_target(&mut self, target: WaystoneTarget) {
        commit_waystone_value(self);
        self.waystone_target = target;
    }

    pub(super) fn handle_waystone_toggle_mod(&mut self, id: i64) {
        commit_waystone_value(self);
        match self.waystone_target {
            WaystoneTarget::Wanted => {
                if self.waystone_builder.is_wanted(id) {
                    self.waystone_builder.remove_wanted(id);
                } else {
                    self.waystone_builder.remove_unwanted(id);
                    self.waystone_builder.toggle_wanted(id);
                }
            }
            WaystoneTarget::Unwanted => {
                if self.waystone_builder.is_unwanted(id) {
                    self.waystone_builder.remove_unwanted(id);
                } else {
                    self.waystone_builder.remove_wanted(id);
                    self.waystone_builder.toggle_unwanted(id);
                }
            }
        }
        let still_selected = match self.waystone_target {
            WaystoneTarget::Wanted => self.waystone_builder.is_wanted(id),
            WaystoneTarget::Unwanted => self.waystone_builder.is_unwanted(id),
        };
        if !still_selected && self.waystone_value_focus == Some((self.waystone_target, id)) {
            self.waystone_value_focus = None;
            self.waystone_value_input.clear();
        }
    }

    pub(super) fn handle_waystone_focus_value(&mut self, id: i64) {
        commit_waystone_value(self);
        commit_waystone_number(self);
        let target = self.waystone_target;
        let selected = match target {
            WaystoneTarget::Wanted => self.waystone_builder.is_wanted(id),
            WaystoneTarget::Unwanted => self.waystone_builder.is_unwanted(id),
        };
        let has_range = self
            .waystone_catalog
            .as_ref()
            .and_then(|catalog| catalog.token(id))
            .is_some_and(|token| !token.ranges.is_empty());
        if selected && has_range {
            self.waystone_search_focused = false;
            self.waystone_value_input = match target {
                WaystoneTarget::Wanted => self.waystone_builder.wanted_value(id),
                WaystoneTarget::Unwanted => self.waystone_builder.unwanted_value(id),
            }
            .map(|value| value.to_string())
            .unwrap_or_default();
            self.waystone_value_focus = Some((target, id));
        }
    }

    pub(super) fn handle_waystone_value_input(&mut self, character: char) {
        if self.waystone_value_focus.is_some()
            && character.is_ascii_digit()
            && self.waystone_value_input.len() < 3
        {
            self.waystone_value_input.push(character);
        }
    }

    pub(super) fn handle_waystone_value_backspace(&mut self) {
        if self.waystone_value_focus.is_some() {
            self.waystone_value_input.pop();
        }
    }

    pub(super) fn handle_waystone_value_commit(&mut self) {
        commit_waystone_value(self);
    }

    pub(super) fn handle_waystone_value_cancel(&mut self) {
        self.waystone_value_focus = None;
        self.waystone_value_input.clear();
    }

    pub(super) fn handle_waystone_focus_number(&mut self, field: WaystoneNumberField) {
        commit_waystone_value(self);
        commit_waystone_number(self);
        self.waystone_search_focused = false;
        self.waystone_value_focus = None;
        self.waystone_number_input = waystone_stat(&self.waystone_builder, field).clone();
        self.waystone_number_focus = Some(field);
    }

    pub(super) fn handle_waystone_number_input(&mut self, character: char) {
        if self.waystone_number_focus.is_some()
            && character.is_ascii_digit()
            && self.waystone_number_input.len() < 3
        {
            self.waystone_number_input.push(character);
        }
    }

    pub(super) fn handle_waystone_number_backspace(&mut self) {
        if self.waystone_number_focus.is_some() {
            self.waystone_number_input.pop();
        }
    }

    pub(super) fn handle_waystone_number_commit(&mut self) {
        commit_waystone_number(self);
    }

    pub(super) fn handle_waystone_number_cancel(&mut self) {
        self.waystone_number_focus = None;
        self.waystone_number_input.clear();
    }

    pub(super) fn handle_waystone_tier_step(&mut self, field: WaystoneTierField, delta: i32) {
        let min = self.waystone_builder.tier_min as i32;
        let max = self.waystone_builder.tier_max as i32;
        match field {
            WaystoneTierField::Min => {
                self.waystone_builder.tier_min = (min + delta).clamp(1, max.max(1)) as u8;
            }
            WaystoneTierField::Max => {
                self.waystone_builder.tier_max = (max + delta).clamp(min.clamp(1, 16), 16) as u8;
            }
        }
    }

    pub(super) fn handle_waystone_revive_step(&mut self, field: WaystoneReviveField, delta: i32) {
        let min = self.waystone_builder.revives_min as i32;
        let max = self.waystone_builder.revives_max as i32;
        match field {
            WaystoneReviveField::Min => {
                self.waystone_builder.revives_min = (min + delta).clamp(0, max.max(0)) as u8;
            }
            WaystoneReviveField::Max => {
                self.waystone_builder.revives_max = (max + delta).clamp(min.max(0), 6) as u8;
            }
        }
    }

    pub(super) fn handle_waystone_clear(&mut self) {
        commit_waystone_value(self);
        commit_waystone_number(self);
        self.waystone_builder.reset();
        self.waystone_search.clear();
        self.waystone_search_focused = false;
        self.waystone_target = WaystoneTarget::Wanted;
        self.waystone_scroll = 0;
    }

    pub(super) fn handle_waystone_scroll_target(&mut self) {}

    pub(super) fn handle_waystone_scroll(&mut self, delta: i32) {
        let rows = self.visible_waystone_tokens().len();
        let max = rows.saturating_sub(self.waystone_list_rows.max(1));
        self.waystone_scroll = (self.waystone_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }
}
