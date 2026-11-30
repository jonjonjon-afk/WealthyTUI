use super::*;

mod table;

pub fn update(state: &mut AppState, action: Action) {
    match action {
        Action::Quit | Action::ScrollTarget => {}
        Action::SetChartMode(mode) => state.handle_set_chart_mode(mode),
        Action::SetBreakdownMode(mode) => state.handle_set_breakdown_mode(mode),
        Action::HoverBreakdown(category) => state.handle_hover_breakdown(category),
        Action::HoverChip(chip) => state.handle_hover_chip(chip),
        Action::HoverChart(hover) => state.handle_hover_chart(hover),
        Action::HoverPriceHistory(hover) => state.handle_hover_price_history(hover),
        Action::FilterByCategory(category) => state.handle_filter_by_category(category),
        Action::SetRange(range) => state.handle_set_range(range),
        Action::SetView(view) => state.handle_set_view(view),
        Action::SelectTab(tab) => state.handle_select_tab(tab),
        Action::CycleTab(delta) => state.handle_cycle_tab(delta),
        Action::Sort(column) => state.handle_sort(column),
        Action::CycleSort => state.handle_cycle_sort(),
        Action::ReverseSort => state.handle_reverse_sort(),
        Action::ToggleRow(name, tab) => state.handle_toggle_row(name, tab),
        Action::ToggleAll => state.handle_toggle_all(),
        Action::MoveCursor(delta) => state.handle_move_cursor(delta),
        Action::ToggleCursor => state.handle_toggle_cursor(),
        Action::SelectRow(index) => state.handle_select_row(index),
        Action::OpenPriceHistory(index) => state.handle_open_price_history(index),
        Action::ClosePriceHistory => state.handle_close_price_history(),
        Action::RetryPriceHistory => state.handle_retry_price_history(),
        Action::ScrollBy(delta) => state.handle_scroll_by(delta),
        Action::ScrollTop => state.handle_scroll_top(),
        Action::ScrollBottom => state.handle_scroll_bottom(),
        Action::FocusSearch => state.handle_focus_search(),
        Action::BlurSearch => state.handle_blur_search(),
        Action::SearchInput(character) => state.handle_search_input(character),
        Action::SearchBackspace => state.handle_search_backspace(),
        Action::ToggleFilters => state.handle_toggle_filters(),
        Action::ToggleTabTracker => {
            if state.is_historical() {
                state.set_message("Tracking is disabled while viewing a snapshot", state.now);
            } else {
                state.tracker_open = !state.tracker_open;
                state.search_focused = false;
                if state.tracker_open {
                    state.filters_open = false;
                    state.settings_open = false;
                    state.regex_open = false;
                    state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
                    // A tracker built from a synced snapshot only knows the tracked tabs. Fetch
                    // the league's full list when this session has not read it yet; after a fetch
                    // (or within the same session) the list is already complete.
                    if !state.tracker_fetched && !state.tracker_loading {
                        state.tracker_refresh_requested = true;
                    }
                } else {
                    state.league_picker_open = false;
                }
            }
        }
        Action::ToggleRegex => {
            if state.regex_open {
                commit_regex_editors(state);
                close_saved_regex(state);
                state.regex_open = false;
            } else {
                state.regex_open = true;
                state.search_focused = false;
                state.filters_open = false;
                state.settings_open = false;
                state.tracker_open = false;
                state.league_picker_open = false;
                if !RegexMode::for_game(state.game).contains(&state.regex_mode) {
                    state.regex_mode = RegexMode::default_for_game(state.game);
                }
                if regex_data_missing(state) {
                    begin_regex_load(state, false);
                }
            }
        }
        Action::RegexClose => {
            commit_regex_editors(state);
            close_saved_regex(state);
            state.regex_open = false;
        }
        Action::RegexRetry => {
            if state.tablet_loading {
                return;
            }
            state.tablet_error = None;
            begin_regex_load(state, false);
        }
        Action::RegexRefresh => {
            if state.tablet_loading {
                return;
            }
            state.tablet_error = None;
            begin_regex_load(state, true);
        }
        Action::TabletFocusSearch => {
            commit_tablet_value(state);
            state.tablet_search_focused = true;
        }
        Action::TabletBlurSearch => state.tablet_search_focused = false,
        Action::TabletSearchInput(character) => {
            state.tablet_search.push(character);
            state.tablet_scroll = 0;
        }
        Action::TabletSearchBackspace => {
            state.tablet_search.pop();
            state.tablet_scroll = 0;
        }
        Action::TabletSetTag(tag) => {
            state.tablet_tag = tag;
            state.tablet_scroll = 0;
        }
        Action::TabletToggleRarity(rarity) => state.tablet_builder.rarities.toggle(rarity),
        Action::TabletToggleType(kind) => {
            state.tablet_builder.types.toggle(kind);
            state.tablet_scroll = 0;
        }
        Action::TabletToggleAffix(id) => {
            commit_tablet_value(state);
            state.tablet_builder.toggle_affix(id);
            if !state.tablet_builder.is_selected(id) && state.tablet_value_focus == Some(id) {
                state.tablet_value_focus = None;
                state.tablet_value_input.clear();
            }
        }
        Action::TabletSetMatchAll(all) => state.tablet_builder.match_all = all,
        Action::TabletToggleRound10 => state.tablet_builder.round10 = !state.tablet_builder.round10,
        Action::TabletUsesStep(delta) => {
            state.tablet_builder.min_uses = match (state.tablet_builder.min_uses, delta.signum()) {
                (None, 1) => Some(1),
                (None, _) => Some(18),
                (Some(1), -1) => None,
                (Some(18), 1) => None,
                (Some(value), 1) => Some((value + 1).min(18)),
                (Some(value), -1) => Some(value.saturating_sub(1).max(1)),
                (Some(value), _) => Some(value),
            };
        }
        Action::TabletFocusValue(id) => {
            commit_tablet_value(state);
            let has_range = state
                .tablet_catalog
                .as_ref()
                .and_then(|catalog| catalog.token(id))
                .is_some_and(|token| !token.ranges.is_empty());
            if has_range && state.tablet_builder.is_selected(id) {
                state.tablet_search_focused = false;
                state.tablet_value_input = state
                    .tablet_builder
                    .selection_mut(id)
                    .and_then(|selection| selection.value)
                    .map(|value| value.to_string())
                    .unwrap_or_default();
                state.tablet_value_focus = Some(id);
            }
        }
        Action::TabletValueInput(character) => {
            if state.tablet_value_focus.is_some()
                && character.is_ascii_digit()
                && state.tablet_value_input.len() < 3
            {
                state.tablet_value_input.push(character);
            }
        }
        Action::TabletValueBackspace => {
            if state.tablet_value_focus.is_some() {
                state.tablet_value_input.pop();
            }
        }
        Action::TabletValueCommit => commit_tablet_value(state),
        Action::TabletValueCancel => {
            state.tablet_value_focus = None;
            state.tablet_value_input.clear();
        }
        Action::TabletClear => {
            commit_tablet_value(state);
            state.tablet_builder.reset();
            state.tablet_search.clear();
            state.tablet_search_focused = false;
            state.tablet_tag = None;
            state.tablet_scroll = 0;
        }
        Action::SetRegexMode(mode) => {
            commit_regex_editors(state);
            close_saved_regex(state);
            if !RegexMode::for_game(state.game).contains(&mode) {
                return;
            }
            state.regex_mode = mode;
            state.tablet_search_focused = false;
            state.waystone_search_focused = false;
            state.vendor_search_focused = false;
            state.poe1_gems_search_focused = false;
            state.poe1_maps_search_focused = false;
            if regex_data_missing(state) {
                begin_regex_load(state, false);
            }
        }
        Action::WaystoneFocusSearch => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            state.waystone_search_focused = true;
            state.tablet_search_focused = false;
        }
        Action::WaystoneBlurSearch => state.waystone_search_focused = false,
        Action::WaystoneSearchInput(character) => {
            state.waystone_search.push(character);
            state.waystone_scroll = 0;
        }
        Action::WaystoneSearchBackspace => {
            state.waystone_search.pop();
            state.waystone_scroll = 0;
        }
        Action::WaystoneToggleRarity(rarity) => state.waystone_builder.rarities.toggle(rarity),
        Action::WaystoneToggleState(kind) => {
            let current = match kind {
                WaystoneState::Corrupted => state.waystone_builder.state.corrupted,
                WaystoneState::Uncorrupted => state.waystone_builder.state.uncorrupted,
                WaystoneState::Delirious => state.waystone_builder.state.delirious,
            };
            match kind {
                WaystoneState::Corrupted => state.waystone_builder.state.corrupted = !current,
                WaystoneState::Uncorrupted => state.waystone_builder.state.uncorrupted = !current,
                WaystoneState::Delirious => state.waystone_builder.state.delirious = !current,
            }
        }
        Action::WaystoneToggleRound10 => {
            state.waystone_builder.round10 = !state.waystone_builder.round10
        }
        Action::WaystoneSetMatch(mode) => state.waystone_builder.wanted_match = mode,
        Action::WaystoneSetTarget(target) => {
            commit_waystone_value(state);
            state.waystone_target = target;
        }
        Action::WaystoneToggleMod(id) => {
            commit_waystone_value(state);
            match state.waystone_target {
                WaystoneTarget::Wanted => {
                    if state.waystone_builder.is_wanted(id) {
                        state.waystone_builder.remove_wanted(id);
                    } else {
                        state.waystone_builder.remove_unwanted(id);
                        state.waystone_builder.toggle_wanted(id);
                    }
                }
                WaystoneTarget::Unwanted => {
                    if state.waystone_builder.is_unwanted(id) {
                        state.waystone_builder.remove_unwanted(id);
                    } else {
                        state.waystone_builder.remove_wanted(id);
                        state.waystone_builder.toggle_unwanted(id);
                    }
                }
            }
            let still_selected = match state.waystone_target {
                WaystoneTarget::Wanted => state.waystone_builder.is_wanted(id),
                WaystoneTarget::Unwanted => state.waystone_builder.is_unwanted(id),
            };
            if !still_selected && state.waystone_value_focus == Some((state.waystone_target, id)) {
                state.waystone_value_focus = None;
                state.waystone_value_input.clear();
            }
        }
        Action::WaystoneFocusValue(id) => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            let target = state.waystone_target;
            let selected = match target {
                WaystoneTarget::Wanted => state.waystone_builder.is_wanted(id),
                WaystoneTarget::Unwanted => state.waystone_builder.is_unwanted(id),
            };
            let has_range = state
                .waystone_catalog
                .as_ref()
                .and_then(|catalog| catalog.token(id))
                .is_some_and(|token| !token.ranges.is_empty());
            if selected && has_range {
                state.waystone_search_focused = false;
                state.waystone_value_input = match target {
                    WaystoneTarget::Wanted => state.waystone_builder.wanted_value(id),
                    WaystoneTarget::Unwanted => state.waystone_builder.unwanted_value(id),
                }
                .map(|value| value.to_string())
                .unwrap_or_default();
                state.waystone_value_focus = Some((target, id));
            }
        }
        Action::WaystoneValueInput(character) => {
            if state.waystone_value_focus.is_some()
                && character.is_ascii_digit()
                && state.waystone_value_input.len() < 3
            {
                state.waystone_value_input.push(character);
            }
        }
        Action::WaystoneValueBackspace => {
            if state.waystone_value_focus.is_some() {
                state.waystone_value_input.pop();
            }
        }
        Action::WaystoneValueCommit => commit_waystone_value(state),
        Action::WaystoneValueCancel => {
            state.waystone_value_focus = None;
            state.waystone_value_input.clear();
        }
        Action::WaystoneFocusNumber(field) => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            state.waystone_search_focused = false;
            state.waystone_value_focus = None;
            state.waystone_number_input = waystone_stat(&state.waystone_builder, field).clone();
            state.waystone_number_focus = Some(field);
        }
        Action::WaystoneNumberInput(character) => {
            if state.waystone_number_focus.is_some()
                && character.is_ascii_digit()
                && state.waystone_number_input.len() < 3
            {
                state.waystone_number_input.push(character);
            }
        }
        Action::WaystoneNumberBackspace => {
            if state.waystone_number_focus.is_some() {
                state.waystone_number_input.pop();
            }
        }
        Action::WaystoneNumberCommit => commit_waystone_number(state),
        Action::WaystoneNumberCancel => {
            state.waystone_number_focus = None;
            state.waystone_number_input.clear();
        }
        Action::WaystoneTierStep(field, delta) => {
            let min = state.waystone_builder.tier_min as i32;
            let max = state.waystone_builder.tier_max as i32;
            match field {
                WaystoneTierField::Min => {
                    state.waystone_builder.tier_min = (min + delta).clamp(1, max.max(1)) as u8;
                }
                WaystoneTierField::Max => {
                    state.waystone_builder.tier_max =
                        (max + delta).clamp(min.clamp(1, 16), 16) as u8;
                }
            }
        }
        Action::WaystoneReviveStep(field, delta) => {
            let min = state.waystone_builder.revives_min as i32;
            let max = state.waystone_builder.revives_max as i32;
            match field {
                WaystoneReviveField::Min => {
                    state.waystone_builder.revives_min = (min + delta).clamp(0, max.max(0)) as u8;
                }
                WaystoneReviveField::Max => {
                    state.waystone_builder.revives_max = (max + delta).clamp(min.max(0), 6) as u8;
                }
            }
        }
        Action::WaystoneClear => {
            commit_waystone_value(state);
            commit_waystone_number(state);
            state.waystone_builder.reset();
            state.waystone_search.clear();
            state.waystone_search_focused = false;
            state.waystone_target = WaystoneTarget::Wanted;
            state.waystone_scroll = 0;
        }
        Action::WaystoneScrollTarget => {}
        Action::WaystoneScroll(delta) => {
            let rows = state.visible_waystone_tokens().len();
            let max = rows.saturating_sub(state.waystone_list_rows.max(1));
            state.waystone_scroll =
                (state.waystone_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::VendorToggle(toggle) => {
            let selected = toggle.is_set(state.vendor_builder.selected_group());
            toggle.set(state.vendor_builder.selected_group_mut(), !selected);
        }
        Action::VendorSetCondition(condition) => {
            state.vendor_builder.selected_group_mut().condition = condition;
        }
        Action::VendorSelectGroup(index) => {
            commit_vendor_level(state);
            state.vendor_builder.select(index);
            state.vendor_scroll = 0;
        }
        Action::VendorAddGroup => {
            commit_vendor_level(state);
            state.vendor_builder.add_group();
            state.vendor_scroll = 0;
        }
        Action::VendorRemoveGroup => {
            commit_vendor_level(state);
            state.vendor_builder.remove_group();
            state.vendor_scroll = 0;
        }
        Action::VendorFocusLevel(field) => {
            commit_vendor_level(state);
            let value = vendor_level(&state.vendor_builder, field);
            state.vendor_number_input = if value == 0 {
                String::new()
            } else {
                value.to_string()
            };
            state.vendor_number_focus = Some(field);
        }
        Action::VendorLevelInput(character) => {
            if state.vendor_number_focus.is_some()
                && character.is_ascii_digit()
                && state.vendor_number_input.len() < 2
            {
                state.vendor_number_input.push(character);
            }
        }
        Action::VendorLevelBackspace => {
            if state.vendor_number_focus.is_some() {
                state.vendor_number_input.pop();
            }
        }
        Action::VendorLevelCommit => commit_vendor_level(state),
        Action::VendorLevelCancel => {
            state.vendor_number_focus = None;
            state.vendor_number_input.clear();
        }
        Action::VendorFocusSearch => {
            commit_vendor_level(state);
            state.vendor_number_focus = None;
            state.vendor_search_focused = true;
        }
        Action::VendorBlurSearch => state.vendor_search_focused = false,
        Action::VendorSearchInput(character) => {
            state.vendor_search.push(character);
            state.vendor_scroll = 0;
        }
        Action::VendorSearchBackspace => {
            state.vendor_search.pop();
            state.vendor_scroll = 0;
        }
        Action::VendorClear => {
            commit_vendor_level(state);
            state.vendor_builder.reset();
            state.vendor_number_focus = None;
            state.vendor_number_input.clear();
            state.vendor_search.clear();
            state.vendor_search_focused = false;
            state.vendor_scroll = 0;
        }
        Action::VendorScrollTarget => {}
        Action::VendorScroll(delta) => {
            let max = state
                .vendor_total_lines
                .saturating_sub(state.vendor_list_rows.max(1));
            state.vendor_scroll =
                (state.vendor_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1ToggleVendor(toggle) => state.poe1_vendor_builder.toggle(toggle),
        Action::Poe1ToggleGem(id) => {
            state.poe1_gems_builder.toggle(id);
        }
        Action::Poe1ToggleGemsLevel => {
            state.poe1_gems_builder.level_enabled = !state.poe1_gems_builder.level_enabled;
        }
        Action::Poe1ToggleGemsQuality => {
            state.poe1_gems_builder.quality_enabled = !state.poe1_gems_builder.quality_enabled;
        }
        Action::Poe1ToggleGemsSkills => {
            state.poe1_gems_builder.show_skills = !state.poe1_gems_builder.show_skills;
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1ToggleGemsSupports => {
            state.poe1_gems_builder.show_supports = !state.poe1_gems_builder.show_supports;
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1SetGemsSupportType(kind) => {
            state.poe1_gems_builder.support_type = kind;
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1FocusNumber(field) => {
            commit_poe1_number(state);
            state.poe1_number_input = poe1_number_value(state, field);
            state.poe1_number_focus = Some(field);
        }
        Action::Poe1NumberInput(character) => {
            if state.poe1_number_focus.is_some()
                && character.is_ascii_digit()
                && state.poe1_number_input.len() < 3
            {
                state.poe1_number_input.push(character);
            }
        }
        Action::Poe1NumberBackspace => {
            if state.poe1_number_focus.is_some() {
                state.poe1_number_input.pop();
            }
        }
        Action::Poe1NumberCommit => commit_poe1_number(state),
        Action::Poe1NumberCancel => {
            state.poe1_number_focus = None;
            state.poe1_number_input.clear();
        }
        Action::Poe1ToggleMapBad(id) => {
            state.poe1_map_builder.toggle_bad(id);
        }
        Action::Poe1ToggleMapGood(id) => {
            state.poe1_map_builder.toggle_good(id);
        }
        Action::Poe1ToggleMapAllGood => {
            state.poe1_map_builder.all_good_mods = !state.poe1_map_builder.all_good_mods;
        }
        Action::Poe1ToggleMapNightmare => {
            state.poe1_map_builder.display_nightmare_mods =
                !state.poe1_map_builder.display_nightmare_mods;
            state.poe1_maps_bad_scroll = 0;
            state.poe1_maps_good_scroll = 0;
        }
        Action::Poe1ToggleMapRarity(kind) => {
            let rarity = &mut state.poe1_map_builder.rarity;
            match kind {
                MapRarityKind::Normal => rarity.normal = !rarity.normal,
                MapRarityKind::Magic => rarity.magic = !rarity.magic,
                MapRarityKind::Rare => rarity.rare = !rarity.rare,
            }
        }
        Action::Poe1ToggleMapRarityInclude => {
            state.poe1_map_builder.rarity.include = !state.poe1_map_builder.rarity.include;
        }
        Action::Poe1ToggleMapCorrupted => {
            let state_filter = &mut state.poe1_map_builder.corrupted;
            state_filter.enabled = !state_filter.enabled;
        }
        Action::Poe1ToggleMapCorruptedInclude => {
            state.poe1_map_builder.corrupted.include = !state.poe1_map_builder.corrupted.include;
        }
        Action::Poe1ToggleMapUnidentified => {
            let state_filter = &mut state.poe1_map_builder.unidentified;
            state_filter.enabled = !state_filter.enabled;
        }
        Action::Poe1ToggleMapUnidentifiedInclude => {
            state.poe1_map_builder.unidentified.include =
                !state.poe1_map_builder.unidentified.include;
        }
        Action::Poe1ToggleMapAnyYield => {
            state.poe1_map_builder.any_yield = !state.poe1_map_builder.any_yield;
        }
        Action::Poe1ToggleMapAnyQuality => {
            state.poe1_map_builder.any_quality = !state.poe1_map_builder.any_quality;
        }
        Action::Poe1ToggleMapOptimizeQuantity => {
            state.poe1_map_builder.optimize_quantity = !state.poe1_map_builder.optimize_quantity;
        }
        Action::Poe1ToggleMapOptimizePackSize => {
            state.poe1_map_builder.optimize_pack_size = !state.poe1_map_builder.optimize_pack_size;
        }
        Action::Poe1ToggleMapOptimizeQuality => {
            state.poe1_map_builder.optimize_quality = !state.poe1_map_builder.optimize_quality;
        }
        Action::Poe1ToggleMapTypesInRegex => {
            state.poe1_map_builder.map_types_in_regex = !state.poe1_map_builder.map_types_in_regex;
        }
        Action::Poe1ToggleMapType(kind) => {
            let state_type = state.poe1_map_builder.map_types.state_mut(kind);
            state_type.enabled = !state_type.enabled;
        }
        Action::Poe1ToggleMapTypeInclude(kind) => {
            let state_type = state.poe1_map_builder.map_types.state_mut(kind);
            state_type.include = !state_type.include;
        }
        Action::Poe1FocusGemsSearch => {
            commit_poe1_number(state);
            state.poe1_gems_search_focused = true;
            state.poe1_maps_search_focused = false;
        }
        Action::Poe1BlurGemsSearch => state.poe1_gems_search_focused = false,
        Action::Poe1GemsSearchInput(character) => {
            state.poe1_gems_search.push(character);
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1GemsSearchBackspace => {
            state.poe1_gems_search.pop();
            state.poe1_gems_scroll = 0;
        }
        Action::Poe1FocusMapsSearch => {
            commit_poe1_number(state);
            state.poe1_maps_search_focused = true;
            state.poe1_gems_search_focused = false;
        }
        Action::Poe1BlurMapsSearch => state.poe1_maps_search_focused = false,
        Action::Poe1MapsSearchInput(character) => {
            state.poe1_maps_search.push(character);
            state.poe1_maps_bad_scroll = 0;
            state.poe1_maps_good_scroll = 0;
        }
        Action::Poe1MapsSearchBackspace => {
            state.poe1_maps_search.pop();
            state.poe1_maps_bad_scroll = 0;
            state.poe1_maps_good_scroll = 0;
        }
        Action::Poe1GemsScrollTarget => {}
        Action::Poe1GemsScroll(delta) => {
            let columns = state.poe1_gems_columns.max(1);
            let max = state
                .visible_poe1_gems()
                .len()
                .saturating_sub(state.poe1_gems_list_rows.max(1) * columns);
            state.poe1_gems_scroll = (state.poe1_gems_scroll as i32 + delta * columns as i32)
                .clamp(0, max as i32) as usize;
        }
        Action::Poe1MapsBadScrollTarget => {}
        Action::Poe1MapsBadScroll(delta) => {
            let max = state
                .visible_poe1_map_bad()
                .len()
                .saturating_sub(state.poe1_maps_list_rows.max(1));
            state.poe1_maps_bad_scroll =
                (state.poe1_maps_bad_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1MapsGoodScrollTarget => {}
        Action::Poe1MapsGoodScroll(delta) => {
            let max = state
                .visible_poe1_map_good()
                .len()
                .saturating_sub(state.poe1_maps_list_rows.max(1));
            state.poe1_maps_good_scroll =
                (state.poe1_maps_good_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1VendorScrollTarget => {}
        Action::Poe1VendorScroll(delta) => {
            let rows = crate::poe1_vendor::POE1_VENDOR_COLUMNS
                .iter()
                .map(|column| column.len())
                .max()
                .unwrap_or(0);
            let max = rows.saturating_sub(state.poe1_vendor_list_rows.max(1));
            state.poe1_vendor_scroll =
                (state.poe1_vendor_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::Poe1Clear => {
            commit_poe1_number(state);
            match state.regex_mode {
                RegexMode::Poe1Vendor => {
                    state.poe1_vendor_builder.reset();
                    state.poe1_vendor_scroll = 0;
                    state.poe1_number_focus = None;
                    state.poe1_number_input.clear();
                }
                RegexMode::Poe1Gems => {
                    state.poe1_gems_builder.reset();
                    state.poe1_gems_search.clear();
                    state.poe1_gems_search_focused = false;
                    state.poe1_gems_scroll = 0;
                }
                RegexMode::Poe1MapMods => {
                    state.poe1_map_builder.reset();
                    state.poe1_maps_search.clear();
                    state.poe1_maps_search_focused = false;
                    state.poe1_maps_bad_scroll = 0;
                    state.poe1_maps_good_scroll = 0;
                }
                _ => {}
            }
        }
        Action::ToggleSavedRegex => {
            if state.saved_regex_open {
                close_saved_regex(state);
            } else {
                state.saved_regex_open = true;
                state.saved_regex_naming = false;
                state.saved_regex_name_input.clear();
                state.saved_regex_draft = None;
                state.saved_regex_error = None;
                state.saved_regex_cursor = 0;
                state.saved_regex_scroll = 0;
                state.saved_regex_pending_load = true;
                state.saved_regex_loading = true;
            }
        }
        Action::SavedRegexClose => close_saved_regex(state),
        Action::SavedRegexRetry => {
            state.saved_regex_error = None;
            state.saved_regex_pending_load = true;
            state.saved_regex_loading = true;
        }
        Action::SavedRegexBeginSave => {
            let Some((regex, _)) = state.current_regex() else {
                state.set_message("Regex data is still loading", state.now);
                return;
            };
            if regex.is_empty() {
                state.set_message("Build a regex before saving it", state.now);
                return;
            }
            state.saved_regex_draft = Some(regex);
            state.saved_regex_naming = true;
            state.saved_regex_name_input.clear();
        }
        Action::SavedRegexNameInput(character) => {
            if state.saved_regex_naming && state.saved_regex_name_input.chars().count() < 40 {
                state.saved_regex_name_input.push(character);
            }
        }
        Action::SavedRegexNameBackspace => {
            if state.saved_regex_naming {
                state.saved_regex_name_input.pop();
            }
        }
        Action::SavedRegexNameCommit => {
            if !state.saved_regex_naming {
                return;
            }
            let name = state.saved_regex_name_input.trim().to_owned();
            if name.is_empty() {
                state.set_message("Give the saved regex a name", state.now);
                return;
            }
            if let Some(regex) = state.saved_regex_draft.take() {
                state.saved_regex_pending_save = Some((name.clone(), regex));
                state.saved_regex_naming = false;
                state.saved_regex_name_input.clear();
                state.saved_regex_loading = true;
                state.set_message(format!("Saving '{name}'…"), state.now);
            }
        }
        Action::SavedRegexNameCancel => {
            state.saved_regex_naming = false;
            state.saved_regex_name_input.clear();
            state.saved_regex_draft = None;
        }
        Action::SavedRegexMove(delta) => {
            if state.saved_regexes.is_empty() {
                return;
            }
            let last = state.saved_regexes.len() - 1;
            state.saved_regex_cursor =
                (state.saved_regex_cursor as i32 + delta).clamp(0, last as i32) as usize;
            clamp_saved_regex(state);
        }
        Action::SavedRegexSelect(index) => {
            if index < state.saved_regexes.len() {
                state.saved_regex_cursor = index;
                clamp_saved_regex(state);
            }
        }
        Action::SavedRegexDeleteCursor => {
            if let Some(saved) = state.saved_regexes.get(state.saved_regex_cursor) {
                let id = saved.id;
                state.saved_regex_pending_delete = Some(id);
                state.saved_regex_loading = true;
                state.set_message("Deleting saved regex…", state.now);
            }
        }
        Action::SavedRegexDeleteRow(id) => {
            state.saved_regex_pending_delete = Some(id);
            state.saved_regex_loading = true;
            state.set_message("Deleting saved regex…", state.now);
        }
        Action::SavedRegexCopyCursor => {
            let id = state
                .saved_regexes
                .get(state.saved_regex_cursor)
                .map(|saved| saved.id);
            if let Some(id) = id {
                copy_saved_regex(state, id);
            }
        }
        Action::SavedRegexCopyRow(id) => copy_saved_regex(state, id),
        Action::SavedRegexScrollTarget => {}
        Action::SavedRegexScroll(delta) => {
            let max = state
                .saved_regexes
                .len()
                .saturating_sub(SAVED_REGEX_VISIBLE_ROWS.max(1));
            state.saved_regex_scroll =
                (state.saved_regex_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::OpenUpdatePage => {
            if let Some(release) = &state.update_available {
                state.pending_update_open = Some(release.url().to_owned());
                state.set_message("Opening the latest release…", state.now);
            }
        }
        Action::RegexCopy => {
            commit_regex_editors(state);
            match state.current_regex() {
                Some((regex, label)) if !regex.is_empty() => {
                    copy_regex_text(state, &regex, label);
                }
                Some((_, label)) => {
                    state.regex_copy_until = None;
                    state.regex_copy_chars = None;
                    state.set_message(
                        format!("Choose at least one {label} filter or modifier first"),
                        state.now,
                    );
                }
                None => {
                    state.set_message("Regex data is still loading", state.now);
                }
            }
        }
        Action::TabletScrollTarget => {}
        Action::TabletScroll(delta) => {
            let rows = state.visible_tablet_tokens().len();
            let max = rows.saturating_sub(state.tablet_list_rows.max(1));
            state.tablet_scroll =
                (state.tablet_scroll as i32 + delta).clamp(0, max as i32) as usize;
        }
        Action::RegexNoop => {}
        Action::TrackerMove(delta) => {
            state.tracker.move_cursor(delta);
            // The popup clamps to its real list height when it draws; this keeps the cursor sane
            // between frames.
            state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
        }
        Action::TrackerToggleCursor => match state.tracker.toggle_cursor() {
            Some(crate::tabs::TrackError::Full) => {
                state.set_message(TRACKER_FULL_MESSAGE, state.now);
            }
            Some(crate::tabs::TrackError::Cleared) => {}
            None => {}
        },
        Action::TrackerToggleRow(index) => {
            state.tracker.cursor_to(index);
            state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
            if let Some(crate::tabs::TrackError::Full) = state.tracker.toggle(index) {
                state.set_message(TRACKER_FULL_MESSAGE, state.now);
            }
        }
        Action::TrackerClear => {
            state.tracker.clear();
            state.set_message("Tracking cleared — syncs read no tabs now", state.now);
        }
        Action::TrackerSave => {
            if state.tracker_open {
                state.pending_tracker_save = true;
                state.tracker_open = false;
                let summary = state.tracker.summary();
                state.set_message(format!("Saving tracked tabs ({summary})…"), state.now);
            }
        }
        Action::TrackerRefresh => {
            state.tracker_refresh_requested = true;
            state.set_message("Reading your leagues and tabs…", state.now);
        }
        Action::ToggleLeaguePicker => {
            if !state.tracker_open {
                return;
            }
            state.league_picker_open = !state.league_picker_open;
            if state.league_picker_open {
                state.league_cursor = state
                    .leagues
                    .iter()
                    .position(|league| league.id == state.league)
                    .unwrap_or(0);
                state.league_scroll = state
                    .league_cursor
                    .saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS.saturating_sub(1));
                if state.leagues.is_empty() && !state.tracker_loading {
                    state.tracker_refresh_requested = true;
                    state.set_message("Reading your leagues…", state.now);
                }
            }
        }
        Action::TrackerCloseLeaguePicker => state.league_picker_open = false,
        Action::TrackerLeagueMove(delta) => {
            if state.leagues.is_empty() {
                state.league_cursor = 0;
            } else {
                let last = (state.leagues.len() - 1) as i32;
                state.league_cursor = (state.league_cursor as i32 + delta).clamp(0, last) as usize;
            }
            clamp_league_picker_scroll(state);
        }
        Action::TrackerLeagueChooseCursor => {
            if let Some(league) = state.leagues.get(state.league_cursor).cloned() {
                choose_league(state, league.id);
            }
        }
        Action::TrackerLeagueScroll(delta) => {
            let max = state
                .leagues
                .len()
                .saturating_sub(LEAGUE_PICKER_VISIBLE_ROWS) as i32;
            state.league_scroll = (state.league_scroll as i32 + delta).clamp(0, max) as usize;
        }
        // Registered only so wheel events can find the league picker.
        Action::TrackerLeagueScrollTarget => {}
        Action::TrackerToggleRemoveOnly => {
            state.tracker.toggle_remove_only();
            let message = if state.tracker.hide_remove_only {
                format!(
                    "Hiding {} remove-only tab(s) — use the popup button to show them",
                    state.tracker.hidden_count()
                )
            } else {
                "Showing remove-only tabs".to_owned()
            };
            state.set_message(message, state.now);
            state.tracker.clamp_scroll(TRACKER_VISIBLE_ROWS);
        }
        Action::TrackerScroll(delta) => {
            state.tracker.scroll_by(delta, TRACKER_VISIBLE_ROWS);
        }
        // Registered only so wheel events can find the tracker list.
        Action::TrackerScrollTarget => {}
        Action::TrackerSelectLeague(league) => choose_league(state, league),
        Action::ToggleSettings => {
            state.settings_open = !state.settings_open;
            state.search_focused = false;
            if state.settings_open {
                state.filters_open = false;
                state.tracker_open = false;
                state.league_picker_open = false;
                state.regex_open = false;
                state.settings_input = state
                    .price_threshold
                    .map(|value| format!("{value}"))
                    .unwrap_or_default();
                state.settings_error = None;
            }
        }
        Action::SettingsInput(character) => {
            if state.settings_input.len() < 12 {
                state.settings_input.push(character);
                state.settings_error = None;
            }
        }
        Action::SettingsBackspace => {
            state.settings_input.pop();
            state.settings_error = None;
        }
        Action::SaveSettings => {
            let text = state.settings_input.trim().to_owned();
            if text.is_empty() {
                state.price_threshold = None;
            } else {
                match text.parse::<f64>() {
                    Ok(value) if value.is_finite() && value >= 0.0 => {
                        state.price_threshold = Some(value);
                    }
                    _ => {
                        state.settings_error =
                            Some("Enter a number of chaos ≥ 0, or leave it blank".to_owned());
                        return;
                    }
                }
            }
            state.pending_settings = true;
            state.settings_open = false;
            let message = match state.price_threshold {
                Some(value) => {
                    format!("Price threshold set to {value} chaos — applies on next Sync")
                }
                None => "Price threshold cleared — every item is included again".to_owned(),
            };
            state.set_message(message, state.now);
        }
        Action::ClearThreshold => {
            state.settings_input.clear();
            state.price_threshold = None;
            state.settings_error = None;
            state.pending_settings = true;
            state.set_message(
                "Price threshold cleared — every item is included again",
                state.now,
            );
        }
        Action::FilterMinInput(character) => {
            if state.filters.min_input.len() < 12 {
                state.filters.min_input.push(character);
                state.filters.commit_min();
            }
        }
        Action::FilterMinBackspace => {
            state.filters.min_input.pop();
            state.filters.commit_min();
        }
        Action::CycleFilterCategory(delta) => {
            let mut choices: Vec<Option<String>> = vec![None];
            choices.extend(state.categories().into_iter().map(Some));
            state.filters.category = next_choice(&choices, state.filters.category.as_ref(), delta);
            state.scroll = 0;
        }
        Action::CycleFilterTab(delta) => {
            let mut choices: Vec<Option<String>> = vec![None];
            choices.extend(state.data.tabs.iter().map(|tab| Some(tab.name.clone())));
            state.filters.tab = next_choice(&choices, state.filters.tab.as_ref(), delta);
            state.scroll = 0;
        }
        Action::ClearFilters => {
            state.filters.clear();
            state.scroll = 0;
        }
        Action::AcceptSuspicious => {
            if state.suspicious.is_some() {
                state.accept_suspicious = true;
                state.set_message("Accepting suspicious result…", state.now);
            } else {
                state.set_message("No suspicious result to accept", state.now);
            }
        }
        Action::SelectSnapshot(id) => {
            state.pending_snapshot = Some(id);
            state.set_message(format!("Loading snapshot {id}…"), state.now);
        }
        Action::ExitSnapshot => state.exit_snapshot(),
        Action::SetGame(game) => {
            if state.game == game {
                state.set_message(format!("Already showing {}", game.as_str()), state.now);
            } else if state.syncing {
                state.set_message("Wait for the current sync to finish", state.now);
            } else {
                state.pending_game = Some(game);
                state.set_message(
                    format!("Switching to {}…", game.as_str().to_uppercase()),
                    state.now,
                );
            }
        }
        Action::HistoryNoop => state.handle_history_noop(),
        Action::OpenSessionPrompt => {
            // The Wealthy Exile browser prompt is archived; only the official source is live.
            state.set_message(
                "Run `wealthytui auth oauth login` to sign in to Path of Exile",
                state.now,
            );
        }
        Action::Sync => {
            if state.is_historical() {
                state.set_message("Sync is disabled while viewing a snapshot", state.now);
            } else if state.syncing {
                state.set_message("A sync is already running", state.now);
            } else {
                let site_sync = state.is_live() && state.site_sync;
                match state.sync_throttle.check_read(state.now) {
                    Err(error) => state.set_message(error.status_text(), state.now),
                    Ok(()) => {
                        if site_sync {
                            if let Err(error) = state.sync_throttle.check_post(state.now) {
                                let message = match error {
                                    SyncError::ThrottledLocal { wait } => {
                                        format!("Next site sync in {wait}s")
                                    }
                                    other => other.status_text(),
                                };
                                state.set_message(message, state.now);
                                return;
                            }
                            // Record the write before starting; the site's own server enforces
                            // its full cooldown as well.
                            state.sync_throttle.record_post(state.now);
                        }
                        state.pending_sync = true;
                        state.syncing = true;
                        state.status_error = None;
                        let message = if site_sync {
                            "Triggering a stash sync…"
                        } else if state.is_live() {
                            "Reading the stash…"
                        } else {
                            "Syncing…"
                        };
                        state.set_message(message, state.now);
                    }
                }
            }
        }
    }
}
