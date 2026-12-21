use super::super::*;

impl AppState {
    pub(super) fn handle_toggle_settings(&mut self) {
        self.settings_open = !self.settings_open;
        self.search_focused = false;
        if self.settings_open {
            self.filters_open = false;
            self.tracker_open = false;
            self.league_picker_open = false;
            self.regex_open = false;
            self.settings_input = self
                .price_threshold
                .map(|value| format!("{value}"))
                .unwrap_or_default();
            self.settings_error = None;
        }
    }

    pub(super) fn handle_settings_input(&mut self, character: char) {
        if self.settings_input.len() < 12 {
            self.settings_input.push(character);
            self.settings_error = None;
        }
    }

    pub(super) fn handle_settings_backspace(&mut self) {
        self.settings_input.pop();
        self.settings_error = None;
    }

    pub(super) fn handle_save_settings(&mut self) {
        let text = self.settings_input.trim().to_owned();
        if text.is_empty() {
            self.price_threshold = None;
        } else {
            match text.parse::<f64>() {
                Ok(value) if value.is_finite() && value >= 0.0 => {
                    self.price_threshold = Some(value);
                }
                _ => {
                    self.settings_error =
                        Some("Enter a number of chaos ≥ 0, or leave it blank".to_owned());
                    return;
                }
            }
        }
        self.pending_settings = true;
        self.settings_open = false;
        let message = match self.price_threshold {
            Some(value) => {
                format!("Price threshold set to {value} chaos — applies on next Sync")
            }
            None => "Price threshold cleared — every item is included again".to_owned(),
        };
        self.set_message(message, self.now);
    }

    pub(super) fn handle_clear_threshold(&mut self) {
        self.settings_input.clear();
        self.price_threshold = None;
        self.settings_error = None;
        self.pending_settings = true;
        self.set_message(
            "Price threshold cleared — every item is included again",
            self.now,
        );
    }

    pub(super) fn handle_toggle_public_config(&mut self) {
        self.public_config_open = !self.public_config_open;
        self.search_focused = false;
        if self.public_config_open {
            self.settings_open = false;
            self.filters_open = false;
            self.tracker_open = false;
            self.league_picker_open = false;
            self.regex_open = false;
            self.public_account_input = self.public_account.clone();
            self.public_markers_input = self.public_markers.clone();
            self.public_config_error = None;
            self.public_config_focus = Some(PublicConfigField::Account);
        } else {
            self.public_config_focus = None;
            self.public_config_error = None;
        }
    }

    pub(super) fn handle_public_account_input(&mut self, character: char) {
        if self.public_config_focus == Some(PublicConfigField::Account)
            && self.public_account_input.len() < 48
            && !character.is_control()
        {
            self.public_account_input.push(character);
            self.public_config_error = None;
        }
    }

    pub(super) fn handle_public_account_backspace(&mut self) {
        if self.public_config_focus == Some(PublicConfigField::Account) {
            self.public_account_input.pop();
            self.public_config_error = None;
        }
    }

    pub(super) fn handle_public_markers_input(&mut self, character: char) {
        if self.public_config_focus == Some(PublicConfigField::Markers)
            && self.public_markers_input.len() < 200
            && !character.is_control()
        {
            self.public_markers_input.push(character);
            self.public_config_error = None;
        }
    }

    pub(super) fn handle_public_markers_backspace(&mut self) {
        if self.public_config_focus == Some(PublicConfigField::Markers) {
            self.public_markers_input.pop();
            self.public_config_error = None;
        }
    }

    pub(super) fn handle_save_public_config(&mut self) {
        let account = self.public_account_input.trim().to_owned();
        if !crate::providers::public::valid_account_handle(&account) {
            self.public_config_error =
                Some("Enter an account handle like Name#1234 (or use Clear)".to_owned());
            return;
        }
        let markers = match crate::providers::public::parse_markers(&self.public_markers_input) {
            Ok(markers) => markers,
            Err(error) => {
                self.public_config_error = Some(error);
                return;
            }
        };
        self.public_account = account;
        self.public_markers = crate::providers::public::format_markers(&markers);
        self.pending_public_settings = true;
        self.public_config_open = false;
        self.public_config_focus = None;
        self.public_config_error = None;
        self.set_message(
            format!(
                "Public settings saved ({}, markers {}) — applies on next Sync",
                self.public_account, self.public_markers
            ),
            self.now,
        );
    }

    pub(super) fn handle_clear_public_config(&mut self) {
        self.public_account.clear();
        self.public_markers = DEFAULT_PUBLIC_MARKER.to_owned();
        self.public_account_input.clear();
        self.public_markers_input = DEFAULT_PUBLIC_MARKER.to_owned();
        self.public_config_error = None;
        self.pending_public_settings = true;
        self.set_message(
            "Public settings cleared — default marker 1:mirror",
            self.now,
        );
    }

    pub(super) fn handle_filter_min_input(&mut self, character: char) {
        if self.filters.min_input.len() < 12 {
            self.filters.min_input.push(character);
            self.filters.commit_min();
        }
    }

    pub(super) fn handle_filter_min_backspace(&mut self) {
        self.filters.min_input.pop();
        self.filters.commit_min();
    }

    pub(super) fn handle_cycle_filter_category(&mut self, delta: i32) {
        let mut choices: Vec<Option<String>> = vec![None];
        choices.extend(self.categories().into_iter().map(Some));
        self.filters.category = next_choice(&choices, self.filters.category.as_ref(), delta);
        self.scroll = 0;
    }

    pub(super) fn handle_cycle_filter_tab(&mut self, delta: i32) {
        let mut choices: Vec<Option<String>> = vec![None];
        choices.extend(self.data.tabs.iter().map(|tab| Some(tab.name.clone())));
        self.filters.tab = next_choice(&choices, self.filters.tab.as_ref(), delta);
        self.scroll = 0;
    }

    pub(super) fn handle_clear_filters(&mut self) {
        self.filters.clear();
        self.scroll = 0;
    }
}
