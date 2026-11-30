use super::*;

mod poe1;
mod regex;
mod saved;
mod table;
mod tablets;
mod vendor;
mod waystones;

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
        Action::ToggleRegex => state.handle_toggle_regex(),
        Action::RegexClose => state.handle_regex_close(),
        Action::RegexRetry => state.handle_regex_retry(),
        Action::RegexRefresh => state.handle_regex_refresh(),
        Action::TabletFocusSearch => state.handle_tablet_focus_search(),
        Action::TabletBlurSearch => state.handle_tablet_blur_search(),
        Action::TabletSearchInput(character) => state.handle_tablet_search_input(character),
        Action::TabletSearchBackspace => state.handle_tablet_search_backspace(),
        Action::TabletSetTag(tag) => state.handle_tablet_set_tag(tag),
        Action::TabletToggleRarity(rarity) => state.handle_tablet_toggle_rarity(rarity),
        Action::TabletToggleType(kind) => state.handle_tablet_toggle_type(kind),
        Action::TabletToggleAffix(id) => state.handle_tablet_toggle_affix(id),
        Action::TabletSetMatchAll(all) => state.handle_tablet_set_match_all(all),
        Action::TabletToggleRound10 => state.handle_tablet_toggle_round10(),
        Action::TabletUsesStep(delta) => state.handle_tablet_uses_step(delta),
        Action::TabletFocusValue(id) => state.handle_tablet_focus_value(id),
        Action::TabletValueInput(character) => state.handle_tablet_value_input(character),
        Action::TabletValueBackspace => state.handle_tablet_value_backspace(),
        Action::TabletValueCommit => state.handle_tablet_value_commit(),
        Action::TabletValueCancel => state.handle_tablet_value_cancel(),
        Action::TabletClear => state.handle_tablet_clear(),
        Action::SetRegexMode(mode) => state.handle_set_regex_mode(mode),
        Action::WaystoneFocusSearch => state.handle_waystone_focus_search(),
        Action::WaystoneBlurSearch => state.handle_waystone_blur_search(),
        Action::WaystoneSearchInput(character) => state.handle_waystone_search_input(character),
        Action::WaystoneSearchBackspace => state.handle_waystone_search_backspace(),
        Action::WaystoneToggleRarity(rarity) => state.handle_waystone_toggle_rarity(rarity),
        Action::WaystoneToggleState(kind) => state.handle_waystone_toggle_state(kind),
        Action::WaystoneToggleRound10 => state.handle_waystone_toggle_round10(),
        Action::WaystoneSetMatch(mode) => state.handle_waystone_set_match(mode),
        Action::WaystoneSetTarget(target) => state.handle_waystone_set_target(target),
        Action::WaystoneToggleMod(id) => state.handle_waystone_toggle_mod(id),
        Action::WaystoneFocusValue(id) => state.handle_waystone_focus_value(id),
        Action::WaystoneValueInput(character) => state.handle_waystone_value_input(character),
        Action::WaystoneValueBackspace => state.handle_waystone_value_backspace(),
        Action::WaystoneValueCommit => state.handle_waystone_value_commit(),
        Action::WaystoneValueCancel => state.handle_waystone_value_cancel(),
        Action::WaystoneFocusNumber(field) => state.handle_waystone_focus_number(field),
        Action::WaystoneNumberInput(character) => state.handle_waystone_number_input(character),
        Action::WaystoneNumberBackspace => state.handle_waystone_number_backspace(),
        Action::WaystoneNumberCommit => state.handle_waystone_number_commit(),
        Action::WaystoneNumberCancel => state.handle_waystone_number_cancel(),
        Action::WaystoneTierStep(field, delta) => state.handle_waystone_tier_step(field, delta),
        Action::WaystoneReviveStep(field, delta) => state.handle_waystone_revive_step(field, delta),
        Action::WaystoneClear => state.handle_waystone_clear(),
        Action::WaystoneScrollTarget => state.handle_waystone_scroll_target(),
        Action::WaystoneScroll(delta) => state.handle_waystone_scroll(delta),
        Action::VendorToggle(toggle) => state.handle_vendor_toggle(toggle),
        Action::VendorSetCondition(condition) => state.handle_vendor_set_condition(condition),
        Action::VendorSelectGroup(index) => state.handle_vendor_select_group(index),
        Action::VendorAddGroup => state.handle_vendor_add_group(),
        Action::VendorRemoveGroup => state.handle_vendor_remove_group(),
        Action::VendorFocusLevel(field) => state.handle_vendor_focus_level(field),
        Action::VendorLevelInput(character) => state.handle_vendor_level_input(character),
        Action::VendorLevelBackspace => state.handle_vendor_level_backspace(),
        Action::VendorLevelCommit => state.handle_vendor_level_commit(),
        Action::VendorLevelCancel => state.handle_vendor_level_cancel(),
        Action::VendorFocusSearch => state.handle_vendor_focus_search(),
        Action::VendorBlurSearch => state.handle_vendor_blur_search(),
        Action::VendorSearchInput(character) => state.handle_vendor_search_input(character),
        Action::VendorSearchBackspace => state.handle_vendor_search_backspace(),
        Action::VendorClear => state.handle_vendor_clear(),
        Action::VendorScrollTarget => state.handle_vendor_scroll_target(),
        Action::VendorScroll(delta) => state.handle_vendor_scroll(delta),
        Action::Poe1ToggleVendor(toggle) => state.handle_poe1_toggle_vendor(toggle),
        Action::Poe1ToggleGem(id) => state.handle_poe1_toggle_gem(id),
        Action::Poe1ToggleGemsLevel => state.handle_poe1_toggle_gems_level(),
        Action::Poe1ToggleGemsQuality => state.handle_poe1_toggle_gems_quality(),
        Action::Poe1ToggleGemsSkills => state.handle_poe1_toggle_gems_skills(),
        Action::Poe1ToggleGemsSupports => state.handle_poe1_toggle_gems_supports(),
        Action::Poe1SetGemsSupportType(kind) => state.handle_poe1_set_gems_support_type(kind),
        Action::Poe1FocusNumber(field) => state.handle_poe1_focus_number(field),
        Action::Poe1NumberInput(character) => state.handle_poe1_number_input(character),
        Action::Poe1NumberBackspace => state.handle_poe1_number_backspace(),
        Action::Poe1NumberCommit => state.handle_poe1_number_commit(),
        Action::Poe1NumberCancel => state.handle_poe1_number_cancel(),
        Action::Poe1ToggleMapBad(id) => state.handle_poe1_toggle_map_bad(id),
        Action::Poe1ToggleMapGood(id) => state.handle_poe1_toggle_map_good(id),
        Action::Poe1ToggleMapAllGood => state.handle_poe1_toggle_map_all_good(),
        Action::Poe1ToggleMapNightmare => state.handle_poe1_toggle_map_nightmare(),
        Action::Poe1ToggleMapRarity(kind) => state.handle_poe1_toggle_map_rarity(kind),
        Action::Poe1ToggleMapRarityInclude => state.handle_poe1_toggle_map_rarity_include(),
        Action::Poe1ToggleMapCorrupted => state.handle_poe1_toggle_map_corrupted(),
        Action::Poe1ToggleMapCorruptedInclude => state.handle_poe1_toggle_map_corrupted_include(),
        Action::Poe1ToggleMapUnidentified => state.handle_poe1_toggle_map_unidentified(),
        Action::Poe1ToggleMapUnidentifiedInclude => {
            state.handle_poe1_toggle_map_unidentified_include()
        }
        Action::Poe1ToggleMapAnyYield => state.handle_poe1_toggle_map_any_yield(),
        Action::Poe1ToggleMapAnyQuality => state.handle_poe1_toggle_map_any_quality(),
        Action::Poe1ToggleMapOptimizeQuantity => state.handle_poe1_toggle_map_optimize_quantity(),
        Action::Poe1ToggleMapOptimizePackSize => state.handle_poe1_toggle_map_optimize_pack_size(),
        Action::Poe1ToggleMapOptimizeQuality => state.handle_poe1_toggle_map_optimize_quality(),
        Action::Poe1ToggleMapTypesInRegex => state.handle_poe1_toggle_map_types_in_regex(),
        Action::Poe1ToggleMapType(kind) => state.handle_poe1_toggle_map_type(kind),
        Action::Poe1ToggleMapTypeInclude(kind) => state.handle_poe1_toggle_map_type_include(kind),
        Action::Poe1FocusGemsSearch => state.handle_poe1_focus_gems_search(),
        Action::Poe1BlurGemsSearch => state.handle_poe1_blur_gems_search(),
        Action::Poe1GemsSearchInput(character) => state.handle_poe1_gems_search_input(character),
        Action::Poe1GemsSearchBackspace => state.handle_poe1_gems_search_backspace(),
        Action::Poe1FocusMapsSearch => state.handle_poe1_focus_maps_search(),
        Action::Poe1BlurMapsSearch => state.handle_poe1_blur_maps_search(),
        Action::Poe1MapsSearchInput(character) => state.handle_poe1_maps_search_input(character),
        Action::Poe1MapsSearchBackspace => state.handle_poe1_maps_search_backspace(),
        Action::Poe1GemsScrollTarget => state.handle_poe1_gems_scroll_target(),
        Action::Poe1GemsScroll(delta) => state.handle_poe1_gems_scroll(delta),
        Action::Poe1MapsBadScrollTarget => state.handle_poe1_maps_bad_scroll_target(),
        Action::Poe1MapsBadScroll(delta) => state.handle_poe1_maps_bad_scroll(delta),
        Action::Poe1MapsGoodScrollTarget => state.handle_poe1_maps_good_scroll_target(),
        Action::Poe1MapsGoodScroll(delta) => state.handle_poe1_maps_good_scroll(delta),
        Action::Poe1VendorScrollTarget => state.handle_poe1_vendor_scroll_target(),
        Action::Poe1VendorScroll(delta) => state.handle_poe1_vendor_scroll(delta),
        Action::Poe1Clear => state.handle_poe1_clear(),
        Action::ToggleSavedRegex => state.handle_toggle_saved_regex(),
        Action::SavedRegexClose => state.handle_saved_regex_close(),
        Action::SavedRegexRetry => state.handle_saved_regex_retry(),
        Action::SavedRegexBeginSave => state.handle_saved_regex_begin_save(),
        Action::SavedRegexNameInput(character) => state.handle_saved_regex_name_input(character),
        Action::SavedRegexNameBackspace => state.handle_saved_regex_name_backspace(),
        Action::SavedRegexNameCommit => state.handle_saved_regex_name_commit(),
        Action::SavedRegexNameCancel => state.handle_saved_regex_name_cancel(),
        Action::SavedRegexMove(delta) => state.handle_saved_regex_move(delta),
        Action::SavedRegexSelect(index) => state.handle_saved_regex_select(index),
        Action::SavedRegexDeleteCursor => state.handle_saved_regex_delete_cursor(),
        Action::SavedRegexDeleteRow(id) => state.handle_saved_regex_delete_row(id),
        Action::SavedRegexCopyCursor => state.handle_saved_regex_copy_cursor(),
        Action::SavedRegexCopyRow(id) => state.handle_saved_regex_copy_row(id),
        Action::SavedRegexScrollTarget => state.handle_saved_regex_scroll_target(),
        Action::SavedRegexScroll(delta) => state.handle_saved_regex_scroll(delta),
        Action::OpenUpdatePage => {
            if let Some(release) = &state.update_available {
                state.pending_update_open = Some(release.url().to_owned());
                state.set_message("Opening the latest release…", state.now);
            }
        }
        Action::RegexCopy => state.handle_regex_copy(),
        Action::TabletScrollTarget => state.handle_tablet_scroll_target(),
        Action::TabletScroll(delta) => state.handle_tablet_scroll(delta),
        Action::RegexNoop => state.handle_regex_noop(),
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
