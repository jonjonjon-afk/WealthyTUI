use super::super::*;

impl AppState {
    pub(super) fn handle_poe1_toggle_vendor(&mut self, toggle: Poe1VendorToggle) {
        self.poe1_vendor_builder.toggle(toggle);
    }

    pub(super) fn handle_poe1_toggle_gem(&mut self, id: i64) {
        self.poe1_gems_builder.toggle(id);
    }

    pub(super) fn handle_poe1_toggle_gems_level(&mut self) {
        self.poe1_gems_builder.level_enabled = !self.poe1_gems_builder.level_enabled;
    }

    pub(super) fn handle_poe1_toggle_gems_quality(&mut self) {
        self.poe1_gems_builder.quality_enabled = !self.poe1_gems_builder.quality_enabled;
    }

    pub(super) fn handle_poe1_toggle_gems_skills(&mut self) {
        self.poe1_gems_builder.show_skills = !self.poe1_gems_builder.show_skills;
        self.poe1_gems_scroll = 0;
    }

    pub(super) fn handle_poe1_toggle_gems_supports(&mut self) {
        self.poe1_gems_builder.show_supports = !self.poe1_gems_builder.show_supports;
        self.poe1_gems_scroll = 0;
    }

    pub(super) fn handle_poe1_set_gems_support_type(&mut self, kind: GemsSupportType) {
        self.poe1_gems_builder.support_type = kind;
        self.poe1_gems_scroll = 0;
    }

    pub(super) fn handle_poe1_focus_number(&mut self, field: Poe1NumberField) {
        commit_poe1_number(self);
        self.poe1_number_input = poe1_number_value(self, field);
        self.poe1_number_focus = Some(field);
    }

    pub(super) fn handle_poe1_number_input(&mut self, character: char) {
        if self.poe1_number_focus.is_some()
            && character.is_ascii_digit()
            && self.poe1_number_input.len() < 3
        {
            self.poe1_number_input.push(character);
        }
    }

    pub(super) fn handle_poe1_number_backspace(&mut self) {
        if self.poe1_number_focus.is_some() {
            self.poe1_number_input.pop();
        }
    }

    pub(super) fn handle_poe1_number_commit(&mut self) {
        commit_poe1_number(self);
    }

    pub(super) fn handle_poe1_number_cancel(&mut self) {
        self.poe1_number_focus = None;
        self.poe1_number_input.clear();
    }

    pub(super) fn handle_poe1_toggle_map_bad(&mut self, id: i64) {
        self.poe1_map_builder.toggle_bad(id);
    }

    pub(super) fn handle_poe1_toggle_map_good(&mut self, id: i64) {
        self.poe1_map_builder.toggle_good(id);
    }

    pub(super) fn handle_poe1_toggle_map_all_good(&mut self) {
        self.poe1_map_builder.all_good_mods = !self.poe1_map_builder.all_good_mods;
    }

    pub(super) fn handle_poe1_toggle_map_nightmare(&mut self) {
        self.poe1_map_builder.display_nightmare_mods =
            !self.poe1_map_builder.display_nightmare_mods;
        self.poe1_maps_bad_scroll = 0;
        self.poe1_maps_good_scroll = 0;
    }

    pub(super) fn handle_poe1_toggle_map_rarity(&mut self, kind: MapRarityKind) {
        let rarity = &mut self.poe1_map_builder.rarity;
        match kind {
            MapRarityKind::Normal => rarity.normal = !rarity.normal,
            MapRarityKind::Magic => rarity.magic = !rarity.magic,
            MapRarityKind::Rare => rarity.rare = !rarity.rare,
        }
    }

    pub(super) fn handle_poe1_toggle_map_rarity_include(&mut self) {
        self.poe1_map_builder.rarity.include = !self.poe1_map_builder.rarity.include;
    }

    pub(super) fn handle_poe1_toggle_map_corrupted(&mut self) {
        let state_filter = &mut self.poe1_map_builder.corrupted;
        state_filter.enabled = !state_filter.enabled;
    }

    pub(super) fn handle_poe1_toggle_map_corrupted_include(&mut self) {
        self.poe1_map_builder.corrupted.include = !self.poe1_map_builder.corrupted.include;
    }

    pub(super) fn handle_poe1_toggle_map_unidentified(&mut self) {
        let state_filter = &mut self.poe1_map_builder.unidentified;
        state_filter.enabled = !state_filter.enabled;
    }

    pub(super) fn handle_poe1_toggle_map_unidentified_include(&mut self) {
        self.poe1_map_builder.unidentified.include = !self.poe1_map_builder.unidentified.include;
    }

    pub(super) fn handle_poe1_toggle_map_any_yield(&mut self) {
        self.poe1_map_builder.any_yield = !self.poe1_map_builder.any_yield;
    }

    pub(super) fn handle_poe1_toggle_map_any_quality(&mut self) {
        self.poe1_map_builder.any_quality = !self.poe1_map_builder.any_quality;
    }

    pub(super) fn handle_poe1_toggle_map_optimize_quantity(&mut self) {
        self.poe1_map_builder.optimize_quantity = !self.poe1_map_builder.optimize_quantity;
    }

    pub(super) fn handle_poe1_toggle_map_optimize_pack_size(&mut self) {
        self.poe1_map_builder.optimize_pack_size = !self.poe1_map_builder.optimize_pack_size;
    }

    pub(super) fn handle_poe1_toggle_map_optimize_quality(&mut self) {
        self.poe1_map_builder.optimize_quality = !self.poe1_map_builder.optimize_quality;
    }

    pub(super) fn handle_poe1_toggle_map_types_in_regex(&mut self) {
        self.poe1_map_builder.map_types_in_regex = !self.poe1_map_builder.map_types_in_regex;
    }

    pub(super) fn handle_poe1_toggle_map_type(&mut self, kind: MapType) {
        let state_type = self.poe1_map_builder.map_types.state_mut(kind);
        state_type.enabled = !state_type.enabled;
    }

    pub(super) fn handle_poe1_toggle_map_type_include(&mut self, kind: MapType) {
        let state_type = self.poe1_map_builder.map_types.state_mut(kind);
        state_type.include = !state_type.include;
    }

    pub(super) fn handle_poe1_focus_gems_search(&mut self) {
        commit_poe1_number(self);
        self.poe1_gems_search_focused = true;
        self.poe1_maps_search_focused = false;
    }

    pub(super) fn handle_poe1_blur_gems_search(&mut self) {
        self.poe1_gems_search_focused = false;
    }

    pub(super) fn handle_poe1_gems_search_input(&mut self, character: char) {
        self.poe1_gems_search.push(character);
        self.poe1_gems_scroll = 0;
    }

    pub(super) fn handle_poe1_gems_search_backspace(&mut self) {
        self.poe1_gems_search.pop();
        self.poe1_gems_scroll = 0;
    }

    pub(super) fn handle_poe1_focus_maps_search(&mut self) {
        commit_poe1_number(self);
        self.poe1_maps_search_focused = true;
        self.poe1_gems_search_focused = false;
    }

    pub(super) fn handle_poe1_blur_maps_search(&mut self) {
        self.poe1_maps_search_focused = false;
    }

    pub(super) fn handle_poe1_maps_search_input(&mut self, character: char) {
        self.poe1_maps_search.push(character);
        self.poe1_maps_bad_scroll = 0;
        self.poe1_maps_good_scroll = 0;
    }

    pub(super) fn handle_poe1_maps_search_backspace(&mut self) {
        self.poe1_maps_search.pop();
        self.poe1_maps_bad_scroll = 0;
        self.poe1_maps_good_scroll = 0;
    }

    pub(super) fn handle_poe1_gems_scroll_target(&mut self) {}

    pub(super) fn handle_poe1_gems_scroll(&mut self, delta: i32) {
        let columns = self.poe1_gems_columns.max(1);
        let max = self
            .visible_poe1_gems()
            .len()
            .saturating_sub(self.poe1_gems_list_rows.max(1) * columns);
        self.poe1_gems_scroll =
            (self.poe1_gems_scroll as i32 + delta * columns as i32).clamp(0, max as i32) as usize;
    }

    pub(super) fn handle_poe1_maps_bad_scroll_target(&mut self) {}

    pub(super) fn handle_poe1_maps_bad_scroll(&mut self, delta: i32) {
        let max = self
            .visible_poe1_map_bad()
            .len()
            .saturating_sub(self.poe1_maps_list_rows.max(1));
        self.poe1_maps_bad_scroll =
            (self.poe1_maps_bad_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }

    pub(super) fn handle_poe1_maps_good_scroll_target(&mut self) {}

    pub(super) fn handle_poe1_maps_good_scroll(&mut self, delta: i32) {
        let max = self
            .visible_poe1_map_good()
            .len()
            .saturating_sub(self.poe1_maps_list_rows.max(1));
        self.poe1_maps_good_scroll =
            (self.poe1_maps_good_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }

    pub(super) fn handle_poe1_vendor_scroll_target(&mut self) {}

    pub(super) fn handle_poe1_vendor_scroll(&mut self, delta: i32) {
        let rows = crate::poe1_vendor::POE1_VENDOR_COLUMNS
            .iter()
            .map(|column| column.len())
            .max()
            .unwrap_or(0);
        let max = rows.saturating_sub(self.poe1_vendor_list_rows.max(1));
        self.poe1_vendor_scroll =
            (self.poe1_vendor_scroll as i32 + delta).clamp(0, max as i32) as usize;
    }

    pub(super) fn handle_poe1_clear(&mut self) {
        commit_poe1_number(self);
        match self.regex_mode {
            RegexMode::Poe1Vendor => {
                self.poe1_vendor_builder.reset();
                self.poe1_vendor_scroll = 0;
                self.poe1_number_focus = None;
                self.poe1_number_input.clear();
            }
            RegexMode::Poe1Gems => {
                self.poe1_gems_builder.reset();
                self.poe1_gems_search.clear();
                self.poe1_gems_search_focused = false;
                self.poe1_gems_scroll = 0;
            }
            RegexMode::Poe1MapMods => {
                self.poe1_map_builder.reset();
                self.poe1_maps_search.clear();
                self.poe1_maps_search_focused = false;
                self.poe1_maps_bad_scroll = 0;
                self.poe1_maps_good_scroll = 0;
            }
            _ => {}
        }
    }
}
