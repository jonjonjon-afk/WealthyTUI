//! Event → Action translation. No state changes here; `app::update` does that.

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::app::{Action, AppState};
use crate::hit::HitRegistry;

/// Handle a key. Returns `true` when the app should quit.
///
/// The TUI is mouse-first: `/` (search), `s` (sync) and `q` (quit) are the only global shortcuts.
/// Text fields still accept typing/backspace, and the search field uses Esc/Enter to leave. Popups
/// and the tracker are controlled by clicking their buttons.
pub fn handle_key(state: &mut AppState, key: KeyEvent) -> bool {
    if key.kind != KeyEventKind::Press {
        return false;
    }
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    if control && key.code == KeyCode::Char('c') {
        return true;
    }

    // The price-history popup is modal. Only Esc closes it; every other key is swallowed so `q`
    // does not quit and `s` does not sync while the user is reading.
    if state.price_history.is_some() {
        if key.code == KeyCode::Esc {
            crate::app::update(state, Action::ClosePriceHistory);
        }
        return false;
    }

    // The saved-regex popup sits above the regex builder. Its name field takes text; otherwise
    // arrows move, Enter copies and Delete removes the selected saved regex.
    if state.saved_regex_open {
        if state.saved_regex_naming {
            let action = match key.code {
                KeyCode::Esc => Some(Action::SavedRegexNameCancel),
                KeyCode::Enter => Some(Action::SavedRegexNameCommit),
                KeyCode::Backspace => Some(Action::SavedRegexNameBackspace),
                KeyCode::Char(character) if !control => {
                    Some(Action::SavedRegexNameInput(character))
                }
                _ => None,
            };
            if let Some(action) = action {
                crate::app::update(state, action);
            }
            return false;
        }
        let action = match key.code {
            KeyCode::Esc => Some(Action::SavedRegexClose),
            KeyCode::Up => Some(Action::SavedRegexMove(-1)),
            KeyCode::Down => Some(Action::SavedRegexMove(1)),
            KeyCode::Enter => Some(Action::SavedRegexCopyCursor),
            KeyCode::Delete => Some(Action::SavedRegexDeleteCursor),
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    // The regex builder is modal. Its text fields take keys; Esc leaves the field first and
    // closes the popup on the next press. `q` and `s` never leak through.
    if state.regex_open {
        let search_focused = match state.regex_mode {
            crate::regex::RegexMode::Tablets => state.tablet_search_focused,
            crate::regex::RegexMode::Waystones => state.waystone_search_focused,
            crate::regex::RegexMode::Vendor => state.vendor_search_focused,
            crate::regex::RegexMode::Poe1Vendor => false,
            crate::regex::RegexMode::Poe1Gems => state.poe1_gems_search_focused,
            crate::regex::RegexMode::Poe1MapMods => state.poe1_maps_search_focused,
        };
        if key.code == KeyCode::Char('/') && !search_focused {
            let action = match state.regex_mode {
                crate::regex::RegexMode::Tablets => Some(Action::TabletFocusSearch),
                crate::regex::RegexMode::Waystones => Some(Action::WaystoneFocusSearch),
                crate::regex::RegexMode::Vendor => Some(Action::VendorFocusSearch),
                crate::regex::RegexMode::Poe1Vendor => None,
                crate::regex::RegexMode::Poe1Gems => Some(Action::Poe1FocusGemsSearch),
                crate::regex::RegexMode::Poe1MapMods => Some(Action::Poe1FocusMapsSearch),
            };
            if let Some(action) = action {
                crate::app::update(state, action);
            }
            return false;
        }
        if state.poe1_number_focus.is_some() {
            let action = match key.code {
                KeyCode::Esc => Some(Action::Poe1NumberCancel),
                KeyCode::Enter => Some(Action::Poe1NumberCommit),
                KeyCode::Backspace => Some(Action::Poe1NumberBackspace),
                KeyCode::Char(character) if character.is_ascii_digit() => {
                    Some(Action::Poe1NumberInput(character))
                }
                _ => None,
            };
            if let Some(action) = action {
                crate::app::update(state, action);
            }
            return false;
        }
        match state.regex_mode {
            crate::regex::RegexMode::Tablets => {
                if state.tablet_value_focus.is_some() {
                    let action = match key.code {
                        KeyCode::Esc => Some(Action::TabletValueCancel),
                        KeyCode::Enter => Some(Action::TabletValueCommit),
                        KeyCode::Backspace => Some(Action::TabletValueBackspace),
                        KeyCode::Char(character) if character.is_ascii_digit() => {
                            Some(Action::TabletValueInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
                if state.tablet_search_focused {
                    let action = match key.code {
                        KeyCode::Esc | KeyCode::Enter => Some(Action::TabletBlurSearch),
                        KeyCode::Backspace => Some(Action::TabletSearchBackspace),
                        KeyCode::Char(character) if !control => {
                            Some(Action::TabletSearchInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
            }
            crate::regex::RegexMode::Waystones => {
                if state.waystone_number_focus.is_some() {
                    let action = match key.code {
                        KeyCode::Esc => Some(Action::WaystoneNumberCancel),
                        KeyCode::Enter => Some(Action::WaystoneNumberCommit),
                        KeyCode::Backspace => Some(Action::WaystoneNumberBackspace),
                        KeyCode::Char(character) if character.is_ascii_digit() => {
                            Some(Action::WaystoneNumberInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
                if state.waystone_value_focus.is_some() {
                    let action = match key.code {
                        KeyCode::Esc => Some(Action::WaystoneValueCancel),
                        KeyCode::Enter => Some(Action::WaystoneValueCommit),
                        KeyCode::Backspace => Some(Action::WaystoneValueBackspace),
                        KeyCode::Char(character) if character.is_ascii_digit() => {
                            Some(Action::WaystoneValueInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
                if state.waystone_search_focused {
                    let action = match key.code {
                        KeyCode::Esc | KeyCode::Enter => Some(Action::WaystoneBlurSearch),
                        KeyCode::Backspace => Some(Action::WaystoneSearchBackspace),
                        KeyCode::Char(character) if !control => {
                            Some(Action::WaystoneSearchInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
            }
            crate::regex::RegexMode::Vendor => {
                if state.vendor_search_focused {
                    let action = match key.code {
                        KeyCode::Esc | KeyCode::Enter => Some(Action::VendorBlurSearch),
                        KeyCode::Backspace => Some(Action::VendorSearchBackspace),
                        KeyCode::Char(character) if !control => {
                            Some(Action::VendorSearchInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
                if state.vendor_number_focus.is_some() {
                    let action = match key.code {
                        KeyCode::Esc => Some(Action::VendorLevelCancel),
                        KeyCode::Enter => Some(Action::VendorLevelCommit),
                        KeyCode::Backspace => Some(Action::VendorLevelBackspace),
                        KeyCode::Char(character) if character.is_ascii_digit() => {
                            Some(Action::VendorLevelInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
            }
            crate::regex::RegexMode::Poe1Vendor => {}
            crate::regex::RegexMode::Poe1Gems => {
                if state.poe1_gems_search_focused {
                    let action = match key.code {
                        KeyCode::Esc | KeyCode::Enter => Some(Action::Poe1BlurGemsSearch),
                        KeyCode::Backspace => Some(Action::Poe1GemsSearchBackspace),
                        KeyCode::Char(character) if !control => {
                            Some(Action::Poe1GemsSearchInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
            }
            crate::regex::RegexMode::Poe1MapMods => {
                if state.poe1_maps_search_focused {
                    let action = match key.code {
                        KeyCode::Esc | KeyCode::Enter => Some(Action::Poe1BlurMapsSearch),
                        KeyCode::Backspace => Some(Action::Poe1MapsSearchBackspace),
                        KeyCode::Char(character) if !control => {
                            Some(Action::Poe1MapsSearchInput(character))
                        }
                        _ => None,
                    };
                    if let Some(action) = action {
                        crate::app::update(state, action);
                    }
                    return false;
                }
            }
        }
        if key.code == KeyCode::Esc {
            crate::app::update(state, Action::RegexClose);
        }
        return false;
    }

    // The Public-source configuration modal is mouse-first; its focused field takes text and Esc
    // closes the popup without letting q/s leak through.
    if state.public_config_open {
        if key.code == KeyCode::Esc {
            crate::app::update(state, Action::PublicConfigClose);
            return false;
        }
        let action = match state.public_config_focus {
            Some(crate::app::PublicConfigField::Account) => match key.code {
                KeyCode::Backspace => Some(Action::PublicAccountBackspace),
                KeyCode::Char(character) if !control => Some(Action::PublicAccountInput(character)),
                _ => None,
            },
            Some(crate::app::PublicConfigField::Markers) => match key.code {
                KeyCode::Backspace => Some(Action::PublicMarkersBackspace),
                KeyCode::Char(character) if !control => Some(Action::PublicMarkersInput(character)),
                _ => None,
            },
            None => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    // Search is the one editable global control, so it keeps normal text-field keys.
    if state.search_focused {
        let action = match key.code {
            KeyCode::Esc | KeyCode::Enter => Some(Action::BlurSearch),
            KeyCode::Backspace => Some(Action::SearchBackspace),
            KeyCode::Char(character) if !control => Some(Action::SearchInput(character)),
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    // Threshold and filter fields accept digits and backspace. Everything else in those popups is
    // mouse-driven.
    if state.settings_open {
        if key.code == KeyCode::Esc {
            crate::app::update(state, Action::ToggleSettings);
            return false;
        }
        let action = match key.code {
            KeyCode::Backspace => Some(Action::SettingsBackspace),
            KeyCode::Char(character) if character.is_ascii_digit() || character == '.' => {
                Some(Action::SettingsInput(character))
            }
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }
    if state.filters_open {
        if key.code == KeyCode::Esc {
            crate::app::update(state, Action::ToggleFilters);
            return false;
        }
        let action = match key.code {
            KeyCode::Backspace => Some(Action::FilterMinBackspace),
            KeyCode::Char(character) if character.is_ascii_digit() || character == '.' => {
                Some(Action::FilterMinInput(character))
            }
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    // The tracker is mouse-driven apart from Esc, which closes the nested picker first.
    if state.tracker_open || state.league_picker_open {
        if key.code == KeyCode::Esc {
            if state.league_picker_open {
                crate::app::update(state, Action::TrackerCloseLeaguePicker);
            } else {
                crate::app::update(state, Action::ToggleTabTracker);
            }
        }
        return false;
    }

    let action = match key.code {
        KeyCode::Char('q') => return true,
        KeyCode::Char('/') => Some(Action::FocusSearch),
        KeyCode::Char('s') => Some(Action::Sync),
        _ => None,
    };
    if let Some(action) = action {
        crate::app::update(state, action);
    }
    false
}

/// Handle a mouse event through the hit registry.
pub fn handle_mouse(state: &mut AppState, mouse: MouseEvent, hits: &HitRegistry<Action>) -> bool {
    let action = hits.find(mouse.column, mouse.row).cloned();
    let hovered = match &action {
        Some(Action::HoverBreakdown(category)) => category.clone(),
        _ => None,
    };
    if state.hovered_breakdown != hovered {
        crate::app::update(state, Action::HoverBreakdown(hovered));
    }
    let hovered_chip = match &action {
        Some(Action::HoverChip(chip)) => chip.clone(),
        _ => None,
    };
    if state.hovered_chip != hovered_chip {
        crate::app::update(state, Action::HoverChip(hovered_chip));
    }
    let hovered_chart = match &action {
        Some(Action::HoverChart(hover)) => hover.clone(),
        _ => None,
    };
    if state.hovered_chart != hovered_chart {
        crate::app::update(state, Action::HoverChart(hovered_chart));
    }
    let hovered_history = match &action {
        Some(Action::HoverPriceHistory(hover)) => hover.clone(),
        _ => None,
    };
    if state.hovered_history != hovered_history {
        crate::app::update(state, Action::HoverPriceHistory(hovered_history));
    }
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(action) = action
                && action != Action::ScrollTarget
            {
                // Breakdown icons and chips are registered as hover targets; clicking one
                // performs its primary action.
                let action = match action {
                    Action::HoverBreakdown(Some(category)) => Action::FilterByCategory(category),
                    Action::HoverChip(Some(chip)) => Action::SelectTab(chip.tab),
                    other => other,
                };
                crate::app::update(state, action);
            }
        }
        MouseEventKind::Down(MouseButton::Right) => {
            // A row is registered as SelectRow; the checkbox keeps its own control and is a no-op
            // for right-click. Popups register their own topmost actions, so right-clicking over
            // one never reaches a row behind it.
            if let Some(Action::SelectRow(index)) = action {
                crate::app::update(state, Action::OpenPriceHistory(index));
            }
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(
                mouse.column,
                mouse.row,
                &Action::TrackerLeagueScrollTarget,
            ) =>
        {
            crate::app::update(state, Action::TrackerLeagueScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(
                mouse.column,
                mouse.row,
                &Action::TrackerLeagueScrollTarget,
            ) =>
        {
            crate::app::update(state, Action::TrackerLeagueScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::TrackerScrollTarget) =>
        {
            crate::app::update(state, Action::TrackerScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::TrackerScrollTarget) =>
        {
            crate::app::update(state, Action::TrackerScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::VendorScrollTarget) =>
        {
            crate::app::update(state, Action::VendorScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::VendorScrollTarget) =>
        {
            crate::app::update(state, Action::VendorScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1VendorScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1VendorScroll(1));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1VendorScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1VendorScroll(-1));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1GemsScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1GemsScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1GemsScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1GemsScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1MapsBadScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1MapsBadScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1MapsBadScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1MapsBadScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1MapsGoodScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1MapsGoodScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::Poe1MapsGoodScrollTarget) =>
        {
            crate::app::update(state, Action::Poe1MapsGoodScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::WaystoneScrollTarget) =>
        {
            crate::app::update(state, Action::WaystoneScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::WaystoneScrollTarget) =>
        {
            crate::app::update(state, Action::WaystoneScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::TabletScrollTarget) =>
        {
            crate::app::update(state, Action::TabletScroll(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::TabletScrollTarget) =>
        {
            crate::app::update(state, Action::TabletScroll(-3));
        }
        MouseEventKind::ScrollDown
            if hits.contains_action(mouse.column, mouse.row, &Action::ScrollTarget) =>
        {
            crate::app::update(state, Action::ScrollBy(3));
        }
        MouseEventKind::ScrollUp
            if hits.contains_action(mouse.column, mouse.row, &Action::ScrollTarget) =>
        {
            crate::app::update(state, Action::ScrollBy(-3));
        }
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::StateMeta;
    use crate::model::{Game, PriceData, StashData, StashItem};
    use crate::{Clock, FakeClock};
    use std::path::PathBuf;

    fn state() -> AppState {
        let items = vec![
            StashItem {
                name: "Divine Orb".to_owned(),
                tab: "Currency Stash".to_owned(),
                category: "Currency".to_owned(),
                quantity: 1,
                unit_price_chaos: 394.0,
                icon_url: None,
            },
            StashItem {
                name: "Chaos Orb".to_owned(),
                tab: "Currency Stash".to_owned(),
                category: "Currency".to_owned(),
                quantity: 10,
                unit_price_chaos: 1.0,
                icon_url: None,
            },
        ];
        let tabs = vec![
            crate::model::StashTab {
                id: "currency".to_owned(),
                name: "Currency Stash".to_owned(),
                colour: None,
                position: 0,
                item_count: 2,
                total_chaos: 404.0,
                stale: false,
                kind: None,
            },
            crate::model::StashTab {
                id: "gem".to_owned(),
                name: "Gem Stash".to_owned(),
                colour: None,
                position: 1,
                item_count: 0,
                total_chaos: 0.0,
                stale: false,
                kind: None,
            },
        ];
        let clock = FakeClock::new(1_800_000_000_000);
        AppState::new(
            StashData {
                items,
                tabs,
                synced_at: 0,
                read_at: clock.now(),
                league: None,
            },
            PriceData {
                chaos_per_divine: 394.0,
                prices: Default::default(),
                history: Default::default(),
                categories: Default::default(),
            },
            crate::app::History::default(),
            StateMeta {
                source: "mock".to_owned(),
                game: Game::Poe2,
                league: "Forbidden Rites".to_owned(),
                database: PathBuf::from("/tmp/test.sqlite3"),
                snapshot_id: Some(1),
                synced_at: clock.now(),
                read_at: clock.now(),
                now: clock.now(),
            },
        )
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn only_search_sync_and_quit_are_global_shortcuts() {
        let mut state = state();
        let before = (
            state.range,
            state.chart_mode,
            state.breakdown_mode,
            state.view,
            state.sort,
            state.selected_tab.clone(),
            state.excluded.clone(),
            state.scroll,
            state.row_cursor,
            state.game,
            state.pending_game,
            state.tracker_open,
            state.filters_open,
            state.settings_open,
        );

        for code in [
            KeyCode::Esc,
            KeyCode::Char('f'),
            KeyCode::Char('t'),
            KeyCode::Char('k'),
            KeyCode::Char('m'),
            KeyCode::Char('b'),
            KeyCode::Char('v'),
            KeyCode::Char('1'),
            KeyCode::Char('2'),
            KeyCode::Char('3'),
            KeyCode::Char('4'),
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Char('o'),
            KeyCode::Char('r'),
            KeyCode::Char('c'),
            KeyCode::Char('g'),
            KeyCode::Char('L'),
            KeyCode::Char('y'),
            KeyCode::Char('a'),
            KeyCode::Down,
            KeyCode::Up,
            KeyCode::Char(' '),
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::Home,
            KeyCode::End,
        ] {
            assert!(
                !handle_key(&mut state, key(code)),
                "{code:?} must not quit the app"
            );
        }
        assert_eq!(state.range, before.0);
        assert_eq!(state.chart_mode, before.1);
        assert_eq!(state.breakdown_mode, before.2);
        assert_eq!(state.view, before.3);
        assert_eq!(state.sort, before.4);
        assert_eq!(state.selected_tab, before.5);
        assert_eq!(state.excluded, before.6);
        assert_eq!(state.scroll, before.7);
        assert_eq!(state.row_cursor, before.8);
        assert_eq!(state.game, before.9);
        assert_eq!(state.pending_game, before.10);
        assert_eq!(state.tracker_open, before.11);
        assert_eq!(state.filters_open, before.12);
        assert_eq!(state.settings_open, before.13);
        assert!(
            handle_key(&mut state, key(KeyCode::Char('q'))),
            "q quits the app"
        );

        handle_key(&mut state, key(KeyCode::Char('/')));
        assert!(state.search_focused);
        handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.search_focused, "Esc still leaves the search field");

        handle_key(&mut state, key(KeyCode::Char('s')));
        assert!(state.pending_sync && state.syncing, "s starts a sync");
    }

    #[test]
    fn control_c_quits_from_every_view() {
        let ctrl_c = || KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        let mut state = state();
        assert!(
            handle_key(&mut state, ctrl_c()),
            "Ctrl+C quits from the main view"
        );
        state.filters_open = true;
        assert!(
            handle_key(&mut state, ctrl_c()),
            "Ctrl+C quits with a popup open"
        );
        state.regex_open = true;
        assert!(
            handle_key(&mut state, ctrl_c()),
            "Ctrl+C quits with the regex popup open"
        );
        state.regex_open = false;
        state.public_config_open = true;
        assert!(
            handle_key(&mut state, ctrl_c()),
            "Ctrl+C quits with the Public config popup open"
        );
        assert!(
            !handle_key(&mut state, key(KeyCode::Char('c'))),
            "a plain c is not a quit shortcut"
        );
    }

    #[test]
    fn public_config_modal_focuses_fields_swallows_globals_and_escapes() {
        let mut state = state();
        state.public_config_open = true;
        state.public_config_focus = Some(crate::app::PublicConfigField::Account);
        state.public_account_input.clear();
        for character in "Example#1234".chars() {
            assert!(!handle_key(&mut state, key(KeyCode::Char(character))));
        }
        assert_eq!(state.public_account_input, "Example#1234");
        assert!(!state.pending_sync, "q and s do not leak through the modal");
        assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
        assert!(!state.pending_sync);

        state.public_config_focus = Some(crate::app::PublicConfigField::Markers);
        state.public_markers_input.clear();
        for character in "2:divine, 3:mirror".chars() {
            handle_key(&mut state, key(KeyCode::Char(character)));
        }
        handle_key(&mut state, key(KeyCode::Backspace));
        handle_key(&mut state, key(KeyCode::Char('r')));
        assert_eq!(state.public_markers_input, "2:divine, 3:mirror");
        assert!(state.public_config_open);

        handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.public_config_open);
        assert_eq!(state.public_config_focus, None);
    }

    #[test]
    fn search_typing_and_escape_work() {
        let mut state = state();
        handle_key(&mut state, key(KeyCode::Char('/')));
        assert!(state.search_focused);
        for character in "divine".chars() {
            handle_key(&mut state, key(KeyCode::Char(character)));
        }
        assert_eq!(state.search, "divine");
        handle_key(&mut state, key(KeyCode::Backspace));
        assert_eq!(state.search, "divin");
        handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.search_focused);
        assert!(
            !handle_key(&mut state, key(KeyCode::Esc)),
            "Esc no longer quits once search is blurred"
        );
    }

    #[test]
    fn search_focus_captures_q_s_and_digits_without_actions() {
        let mut state = state();
        let range = state.range;
        let message = state.status_message.clone();
        handle_key(&mut state, key(KeyCode::Char('/')));
        for character in "qs12".chars() {
            assert!(!handle_key(&mut state, key(KeyCode::Char(character))));
        }
        assert_eq!(state.search, "qs12");
        assert_eq!(state.range, range);
        assert_eq!(state.status_message, message);
        assert!(state.search_focused);
    }

    #[test]
    fn zero_based_boundaries_first_last_and_one_outside() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(0, 0, 110, 100),
            Action::SetRange(crate::aggregate::Range::OneDay),
        );
        for (column, row, expected) in [
            (0, 0, true),
            (109, 99, true),
            (110, 99, false),
            (109, 100, false),
        ] {
            state.range = crate::aggregate::Range::SevenDays;
            let mouse = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            handle_mouse(&mut state, mouse, &hits);
            let changed = state.range == crate::aggregate::Range::OneDay;
            assert_eq!(changed, expected, "cell ({column},{row})");
        }
    }

    #[test]
    fn right_clicking_a_row_opens_price_history_and_left_click_still_copies() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(ratatui::layout::Rect::new(1, 1, 8, 1), Action::SelectRow(1));
        let right = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 2,
            row: 1,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, right, &hits);
        let popup = state.price_history.as_ref().expect("popup");
        assert_eq!(popup.request.item_name, "Chaos Orb");
        assert!(
            state.pending_clipboard.is_none(),
            "right-click does not copy"
        );

        state.price_history = None;
        state.pending_history = None;
        let left = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            ..right
        };
        handle_mouse(&mut state, left, &hits);
        assert!(state.price_history.is_none());
        assert_eq!(state.pending_clipboard.as_deref(), Some("Chaos Orb"));
    }

    #[test]
    fn right_clicking_a_checkbox_or_empty_space_is_a_noop() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(1, 1, 3, 1),
            Action::ToggleRow("Chaos Orb".to_owned(), "Currency Stash".to_owned()),
        );
        let right = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 2,
            row: 1,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, right, &hits);
        assert!(state.price_history.is_none());
        assert!(!state.is_excluded("Chaos Orb", "Currency Stash"));

        let empty = MouseEvent {
            column: 30,
            ..right
        };
        handle_mouse(&mut state, empty, &hits);
        assert!(state.price_history.is_none());
    }

    #[test]
    fn escape_closes_the_history_popup_and_swallows_other_keys() {
        let mut state = state();
        handle_mouse(
            &mut state,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Right),
                column: 1,
                row: 1,
                modifiers: KeyModifiers::NONE,
            },
            &{
                let mut hits = crate::hit::HitRegistry::new();
                hits.push(ratatui::layout::Rect::new(1, 1, 8, 1), Action::SelectRow(0));
                hits
            },
        );
        assert!(state.price_history.is_some());
        assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
        assert!(state.price_history.is_some(), "q is swallowed by the popup");
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(state.price_history.is_none());
    }

    #[test]
    fn right_and_middle_clicks_are_ignored() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(1, 1, 5, 1),
            Action::SetRange(crate::aggregate::Range::OneDay),
        );
        for button in [MouseButton::Right, MouseButton::Middle] {
            let mouse = MouseEvent {
                kind: MouseEventKind::Down(button),
                column: 2,
                row: 1,
                modifiers: KeyModifiers::NONE,
            };
            handle_mouse(&mut state, mouse, &hits);
            assert_eq!(
                state.range,
                crate::aggregate::Range::SevenDays,
                "{button:?}"
            );
        }
    }

    #[test]
    fn moving_over_a_breakdown_icon_sets_and_clears_the_hover() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(3, 4, 2, 1),
            Action::HoverBreakdown(Some("Divination Cards".to_owned())),
        );
        let moved = |column, row| MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, moved(3, 4), &hits);
        assert_eq!(state.hovered_breakdown.as_deref(), Some("Divination Cards"));
        handle_mouse(&mut state, moved(10, 4), &hits);
        assert_eq!(state.hovered_breakdown, None);
    }

    #[test]
    fn clicking_a_breakdown_icon_filters_its_category() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(3, 4, 4, 2),
            Action::HoverBreakdown(Some("Currency".to_owned())),
        );
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 4,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, click, &hits);
        assert_eq!(state.filters.category.as_deref(), Some("Currency"));
        assert_eq!(state.visible_items().len(), 2);

        handle_mouse(&mut state, click, &hits);
        assert_eq!(state.filters.category, None);
    }

    fn tablet_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe2;
        state.tablet_catalog = Some(
            crate::tablets::TabletCatalog::from_json(
                "0.5.5.10",
                "cd8569b",
                include_str!("../tests/fixtures/tablets/poe2re_tablets_synthetic.json"),
            )
            .unwrap(),
        );
        state
    }

    #[test]
    fn escape_closes_the_tablet_builder_and_q_and_s_do_not_leak() {
        let mut state = tablet_state();
        state.regex_open = true;
        assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('s'))));
        assert!(state.regex_open);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.regex_open);
    }

    #[test]
    fn tablet_search_only_takes_text_when_it_is_focused() {
        let mut state = tablet_state();
        state.regex_open = true;
        assert!(!handle_key(&mut state, key(KeyCode::Char('a'))));
        assert!(state.tablet_search.is_empty());
        crate::app::update(&mut state, Action::TabletFocusSearch);
        assert!(!handle_key(&mut state, key(KeyCode::Char('a'))));
        assert_eq!(state.tablet_search, "a");
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(state.regex_open);
        assert!(!state.tablet_search_focused);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.regex_open);
    }

    #[test]
    fn tablet_value_editor_accepts_digits_and_enter() {
        let mut state = tablet_state();
        state.regex_open = true;
        crate::app::update(&mut state, Action::TabletToggleAffix(-2044629037));
        crate::app::update(&mut state, Action::TabletFocusValue(-2044629037));
        assert!(!handle_key(&mut state, key(KeyCode::Char('1'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('5'))));
        assert!(!handle_key(&mut state, key(KeyCode::Enter)));
        assert_eq!(state.tablet_builder.value(-2044629037), Some(15));
        assert!(state.tablet_value_focus.is_none());
    }

    #[test]
    fn clicking_the_tablets_button_and_a_modifier_updates_the_builder() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(10, 10, 9, 1),
            Action::ToggleRegex,
        );
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 11,
            row: 10,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, click, &hits);
        assert!(state.regex_open);
        assert!(state.tablet_pending_load);

        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(4, 20, 40, 1),
            Action::TabletToggleAffix(-2044629037),
        );
        let row_click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 20,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, row_click, &hits);
        assert!(state.tablet_builder.is_selected(-2044629037));
    }

    #[test]
    fn tablet_wheel_scrolls_the_filtered_list() {
        let mut state = tablet_state();
        let mut catalog = state.tablet_catalog.clone().unwrap();
        let base = catalog.tokens[0].clone();
        catalog.tokens.clear();
        for id in 0..40 {
            let mut token = base.clone();
            token.id = id;
            token.name = format!("Modifier|{id:02}");
            catalog.tokens.push(token);
        }
        state.tablet_catalog = Some(catalog);
        state.regex_open = true;
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(4, 20, 40, 10),
            Action::TabletScrollTarget,
        );
        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 5,
            row: 21,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, wheel, &hits);
        assert_eq!(state.tablet_scroll, 3);
    }

    fn waystone_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe2;
        state.waystone_catalog = Some(
            crate::tablets::TabletCatalog::from_json(
                "0.5.5.10",
                "cd8569b",
                include_str!("../tests/fixtures/tablets/poe2re_waystones_synthetic.json"),
            )
            .unwrap(),
        );
        state.regex_open = true;
        state.regex_mode = crate::regex::RegexMode::Waystones;
        state
    }

    #[test]
    fn escape_closes_the_regex_builder_in_waystone_mode() {
        let mut state = waystone_state();
        assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('s'))));
        assert!(state.regex_open);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.regex_open);
    }

    #[test]
    fn waystone_search_and_numeric_fields_take_text_when_focused() {
        let mut state = waystone_state();
        assert!(!handle_key(&mut state, key(KeyCode::Char('a'))));
        assert!(state.waystone_search.is_empty());
        crate::app::update(&mut state, Action::WaystoneFocusSearch);
        assert!(!handle_key(&mut state, key(KeyCode::Char('a'))));
        assert_eq!(state.waystone_search, "a");
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(state.regex_open);
        assert!(!state.waystone_search_focused);

        crate::app::update(
            &mut state,
            Action::WaystoneFocusNumber(crate::app::WaystoneNumberField::PackSize),
        );
        assert!(!handle_key(&mut state, key(KeyCode::Char('2'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('5'))));
        assert!(!handle_key(&mut state, key(KeyCode::Enter)));
        assert_eq!(state.waystone_builder.stats.pack_size, "25");
    }

    #[test]
    fn clicking_a_regex_mode_tab_switches_mode() {
        let mut state = state();
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(0, 0, 9, 1),
            Action::SetRegexMode(crate::regex::RegexMode::Vendor),
        );
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 1,
            row: 0,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, click, &hits);
        assert_eq!(state.regex_mode, crate::regex::RegexMode::Vendor);
    }

    fn vendor_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe2;
        state.regex_open = true;
        state.regex_mode = crate::regex::RegexMode::Vendor;
        state
    }

    #[test]
    fn escape_closes_the_vendor_builder_and_q_s_do_not_leak() {
        let mut state = vendor_state();
        assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('s'))));
        assert!(state.regex_open);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.regex_open);
    }

    #[test]
    fn vendor_level_takes_text_when_focused() {
        let mut state = vendor_state();
        crate::app::update(
            &mut state,
            Action::VendorFocusLevel(crate::app::VendorNumberField::ItemLevelMax),
        );
        assert!(!handle_key(&mut state, key(KeyCode::Char('5'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('0'))));
        assert!(!handle_key(&mut state, key(KeyCode::Enter)));
        assert_eq!(state.vendor_builder.selected_group().item_level_max, 50);
    }

    #[test]
    fn vendor_wheel_scrolls_the_condition_list() {
        let mut state = vendor_state();
        state.vendor_total_lines = 70;
        state.vendor_list_rows = 10;
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(4, 20, 40, 10),
            Action::VendorScrollTarget,
        );
        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 5,
            row: 21,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, wheel, &hits);
        assert_eq!(state.vendor_scroll, 3);
    }

    #[test]
    fn slash_focuses_the_regex_search_in_every_mode() {
        let mut tablet = tablet_state();
        tablet.regex_open = true;
        assert!(!handle_key(&mut tablet, key(KeyCode::Char('/'))));
        assert!(tablet.tablet_search_focused);

        let mut waystone = waystone_state();
        assert!(!handle_key(&mut waystone, key(KeyCode::Char('/'))));
        assert!(waystone.waystone_search_focused);
        assert!(!handle_key(&mut waystone, key(KeyCode::Char('r'))));
        assert_eq!(waystone.waystone_search, "r");

        let mut vendor = vendor_state();
        assert!(!handle_key(&mut vendor, key(KeyCode::Char('/'))));
        assert!(vendor.vendor_search_focused);
        assert!(!handle_key(&mut vendor, key(KeyCode::Char('r'))));
        assert_eq!(vendor.vendor_search, "r");
        assert!(!handle_key(&mut vendor, key(KeyCode::Esc)));
        assert!(vendor.regex_open);
        assert!(!vendor.vendor_search_focused);
    }

    #[test]
    fn escape_closes_filters_and_threshold_without_saving() {
        let mut state = state();
        state.filters_open = true;
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.filters_open);

        state.price_threshold = Some(2.0);
        state.settings_open = true;
        state.settings_input = "5".to_owned();
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.settings_open);
        assert_eq!(state.price_threshold, Some(2.0));
    }

    #[test]
    fn escape_closes_the_league_picker_before_the_tracker() {
        let mut state = state();
        state.tracker_open = true;
        state.league_picker_open = true;
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.league_picker_open);
        assert!(state.tracker_open);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.tracker_open);
    }
    fn poe1_regex_state() -> AppState {
        let mut state = state();
        state.game = Game::Poe1;
        state.regex_open = true;
        state.regex_mode = crate::regex::RegexMode::Poe1Vendor;
        state.poe1_gems_catalog = Some(
            crate::poe1_gems::GemsCatalog::from_json(
                "3.30.0.4.3",
                "17bc109",
                include_str!("../tests/fixtures/tablets/poe1re_gems_synthetic.json"),
            )
            .unwrap(),
        );
        state.poe1_map_catalog = Some(
            crate::poe1_maps::MapCatalog::from_json(
                "3.30.0.4.3",
                "17bc109",
                include_str!("../tests/fixtures/tablets/poe1re_maps_synthetic.json"),
            )
            .unwrap(),
        );
        state
    }

    #[test]
    fn escape_closes_each_poe1_regex_page() {
        for mode in [
            crate::regex::RegexMode::Poe1Vendor,
            crate::regex::RegexMode::Poe1Gems,
            crate::regex::RegexMode::Poe1MapMods,
        ] {
            let mut state = poe1_regex_state();
            state.regex_mode = mode;
            assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
            assert!(!handle_key(&mut state, key(KeyCode::Char('s'))));
            assert!(state.regex_open);
            assert!(!handle_key(&mut state, key(KeyCode::Esc)));
            assert!(!state.regex_open, "{mode:?}");
        }
    }

    #[test]
    fn poe1_search_is_focused_with_slash_and_escape_blurs_first() {
        let mut state = poe1_regex_state();
        state.regex_mode = crate::regex::RegexMode::Poe1Gems;
        assert!(!handle_key(&mut state, key(KeyCode::Char('/'))));
        assert!(state.poe1_gems_search_focused);
        assert!(!handle_key(&mut state, key(KeyCode::Char('a'))));
        assert_eq!(state.poe1_gems_search, "a");
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(state.regex_open);
        assert!(!state.poe1_gems_search_focused);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.regex_open);

        let mut state = poe1_regex_state();
        state.regex_mode = crate::regex::RegexMode::Poe1MapMods;
        assert!(!handle_key(&mut state, key(KeyCode::Char('/'))));
        assert!(state.poe1_maps_search_focused);
        assert!(!handle_key(&mut state, key(KeyCode::Char('b'))));
        assert_eq!(state.poe1_maps_search, "b");
    }

    #[test]
    fn poe1_numeric_fields_take_digits_and_enter() {
        let mut state = poe1_regex_state();
        state.regex_mode = crate::regex::RegexMode::Poe1Gems;
        crate::app::update(
            &mut state,
            Action::Poe1FocusNumber(crate::app::Poe1NumberField::GemLevelMax),
        );
        assert!(!handle_key(&mut state, key(KeyCode::Backspace)));
        assert!(!handle_key(&mut state, key(KeyCode::Backspace)));
        assert!(!handle_key(&mut state, key(KeyCode::Char('1'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('8'))));
        assert!(!handle_key(&mut state, key(KeyCode::Enter)));
        assert_eq!(state.poe1_gems_builder.level_max, "18");
        assert!(state.poe1_number_focus.is_none());
    }

    #[test]
    fn poe1_wheel_scrolls_the_gem_and_map_lists() {
        let mut state = poe1_regex_state();
        state.regex_mode = crate::regex::RegexMode::Poe1Gems;
        state.poe1_gems_list_rows = 2;
        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(4, 20, 40, 10),
            Action::Poe1GemsScrollTarget,
        );
        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 5,
            row: 21,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mut state, wheel, &hits);
        assert_eq!(state.poe1_gems_scroll, 3);

        let mut hits = crate::hit::HitRegistry::new();
        hits.push(
            ratatui::layout::Rect::new(4, 20, 40, 10),
            Action::Poe1MapsGoodScrollTarget,
        );
        state.poe1_maps_list_rows = 2;
        state.poe1_map_builder.display_nightmare_mods = true;
        handle_mouse(&mut state, wheel, &hits);
        assert_eq!(state.poe1_maps_good_scroll, 3);
    }
    #[test]
    fn saved_regex_naming_takes_text_and_escape_cancels() {
        let mut state = state();
        state.saved_regex_open = true;
        state.saved_regex_naming = true;
        for character in "Farm".chars() {
            assert!(!handle_key(&mut state, key(KeyCode::Char(character))));
        }
        assert_eq!(state.saved_regex_name_input, "Farm");
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.saved_regex_naming);
        assert!(state.saved_regex_open);
        assert!(!handle_key(&mut state, key(KeyCode::Esc)));
        assert!(!state.saved_regex_open);
    }

    #[test]
    fn saved_regex_list_keys_copy_delete_and_move() {
        let mut state = state();
        state.saved_regex_open = true;
        state.saved_regexes = vec![
            crate::store::SavedRegex {
                id: 1,
                game: Game::Poe1,
                name: "Farm".to_owned(),
                regex: r#""y: r""#.to_owned(),
                created_at: 1,
            },
            crate::store::SavedRegex {
                id: 2,
                game: Game::Poe1,
                name: "Boss".to_owned(),
                regex: "cco".to_owned(),
                created_at: 2,
            },
        ];
        assert!(!handle_key(&mut state, key(KeyCode::Enter)));
        assert_eq!(state.pending_clipboard.as_deref(), Some(r#""y: r""#));
        assert!(!handle_key(&mut state, key(KeyCode::Down)));
        assert_eq!(state.saved_regex_cursor, 1);
        assert!(!handle_key(&mut state, key(KeyCode::Delete)));
        assert_eq!(state.saved_regex_pending_delete, Some(2));
        assert!(!handle_key(&mut state, key(KeyCode::Char('q'))));
        assert!(!handle_key(&mut state, key(KeyCode::Char('s'))));
        assert!(state.saved_regex_open);
    }
}
