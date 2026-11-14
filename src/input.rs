//! Event → Action translation. No state changes here; `app::update` does that.

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::app::{Action, AppState, BreakdownMode, ChartMode, ViewMode};
use crate::hit::HitRegistry;
use crate::model::Game;

/// Handle a key. Returns `true` when the app should quit.
pub fn handle_key(state: &mut AppState, key: KeyEvent) -> bool {
    if key.kind != KeyEventKind::Press {
        return false;
    }
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    if control && key.code == KeyCode::Char('c') {
        return true;
    }

    if state.league_picker_open {
        let action = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => Some(Action::TrackerCloseLeaguePicker),
            KeyCode::Down | KeyCode::Char('j') => Some(Action::TrackerLeagueMove(1)),
            KeyCode::Up | KeyCode::Char('k') => Some(Action::TrackerLeagueMove(-1)),
            KeyCode::PageDown => Some(Action::TrackerLeagueMove(10)),
            KeyCode::PageUp => Some(Action::TrackerLeagueMove(-10)),
            KeyCode::Home => Some(Action::TrackerLeagueMove(-100_000)),
            KeyCode::End => Some(Action::TrackerLeagueMove(100_000)),
            KeyCode::Enter | KeyCode::Char(' ') => Some(Action::TrackerLeagueChooseCursor),
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    if state.tracker_open {
        let action = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => Some(Action::ToggleTabTracker),
            KeyCode::Down | KeyCode::Char('j') => Some(Action::TrackerMove(1)),
            KeyCode::Up | KeyCode::Char('k') => Some(Action::TrackerMove(-1)),
            KeyCode::PageDown => Some(Action::TrackerMove(10)),
            KeyCode::PageUp => Some(Action::TrackerMove(-10)),
            KeyCode::Home => Some(Action::TrackerMove(-100_000)),
            KeyCode::End => Some(Action::TrackerMove(100_000)),
            KeyCode::Char(' ') => Some(Action::TrackerToggleCursor),
            KeyCode::Char('x') => Some(Action::TrackerClear),
            KeyCode::Char('r') => Some(Action::TrackerRefresh),
            KeyCode::Char('h') => Some(Action::TrackerToggleRemoveOnly),
            KeyCode::Enter => Some(Action::TrackerSave),
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    if state.settings_open {
        let action = match key.code {
            KeyCode::Esc => Some(Action::ToggleSettings),
            KeyCode::Enter => Some(Action::SaveSettings),
            KeyCode::Backspace => Some(Action::SettingsBackspace),
            KeyCode::Char(character) if character.is_ascii_digit() || character == '.' => {
                Some(Action::SettingsInput(character))
            }
            KeyCode::Char('x') => Some(Action::ClearThreshold),
            KeyCode::Char('q') => return true,
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    if state.filters_open {
        let action = match key.code {
            KeyCode::Esc => Some(Action::ToggleFilters),
            KeyCode::Backspace => Some(Action::FilterMinBackspace),
            KeyCode::Char(character) if character.is_ascii_digit() || character == '.' => {
                Some(Action::FilterMinInput(character))
            }
            KeyCode::Char('c') => Some(Action::CycleFilterCategory(1)),
            KeyCode::Char('t') => Some(Action::CycleFilterTab(1)),
            KeyCode::Char('x') => Some(Action::ClearFilters),
            KeyCode::Char('q') => return true,
            _ => None,
        };
        if let Some(action) = action {
            crate::app::update(state, action);
        }
        return false;
    }

    if state.is_historical() && matches!(key.code, KeyCode::Esc | KeyCode::Char('l')) {
        crate::app::update(state, Action::ExitSnapshot);
        return false;
    }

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

    let action = match key.code {
        KeyCode::Esc | KeyCode::Char('q') => return true,
        KeyCode::Char('/') => Some(Action::FocusSearch),
        KeyCode::Char('f') => Some(Action::ToggleFilters),
        KeyCode::Char('t') => Some(Action::ToggleSettings),
        // Shift+t is indistinguishable from t in a plain terminal (both arrive as `t`).
        KeyCode::Char('k') => Some(Action::ToggleTabTracker),
        KeyCode::Char('m') => Some(Action::SetChartMode(match state.chart_mode {
            ChartMode::Total => ChartMode::Hourly,
            ChartMode::Hourly => ChartMode::Total,
        })),
        KeyCode::Char('b') => Some(Action::SetBreakdownMode(match state.breakdown_mode {
            BreakdownMode::Divines => BreakdownMode::Percentage,
            BreakdownMode::Percentage => BreakdownMode::Divines,
        })),
        KeyCode::Char('v') => Some(Action::SetView(match state.view {
            ViewMode::Tabs => ViewMode::Snapshots,
            ViewMode::Snapshots => ViewMode::Tabs,
        })),
        KeyCode::Char('1') => Some(Action::SetRange(crate::aggregate::Range::Lifetime)),
        KeyCode::Char('2') => Some(Action::SetRange(crate::aggregate::Range::OneDay)),
        KeyCode::Char('3') => Some(Action::SetRange(crate::aggregate::Range::SevenDays)),
        KeyCode::Char('4') => Some(Action::SetRange(crate::aggregate::Range::ThirtyDays)),
        KeyCode::Tab => Some(Action::CycleTab(1)),
        KeyCode::BackTab => Some(Action::CycleTab(-1)),
        KeyCode::Char('o') => Some(Action::CycleSort),
        KeyCode::Char('r') => Some(Action::ReverseSort),
        KeyCode::Char('c') => Some(Action::SelectRow(state.row_cursor)),
        KeyCode::Char('s') => Some(Action::Sync),
        KeyCode::Char('g') => Some(Action::SetGame(match state.game {
            Game::Poe1 => Game::Poe2,
            Game::Poe2 => Game::Poe1,
        })),
        KeyCode::Char('L') if state.is_live() => Some(Action::OpenSessionPrompt),
        KeyCode::Char('y') => Some(Action::AcceptSuspicious),
        KeyCode::Char('a') => Some(Action::ToggleAll),
        KeyCode::Down => Some(Action::MoveCursor(1)),
        KeyCode::Up => Some(Action::MoveCursor(-1)),
        KeyCode::Char(' ') => Some(Action::ToggleCursor),
        KeyCode::PageDown => Some(Action::ScrollBy(10)),
        KeyCode::PageUp => Some(Action::ScrollBy(-10)),
        KeyCode::Home => Some(Action::ScrollTop),
        KeyCode::End => Some(Action::ScrollBottom),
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
    use crate::app::{SortColumn, StateMeta};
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
            },
            crate::app::History::default(),
            StateMeta {
                source: "mock".to_owned(),
                game: Game::Poe2,
                league: "Forbidden Rites".to_owned(),
                database: PathBuf::from("/tmp/test.sqlite3"),
                snapshot_id: 1,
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
    fn shift_l_points_at_the_oauth_login() {
        let mut state = state();
        state.source = "ggg".to_owned();
        state.now = 1_800_000_000_000;
        handle_key(&mut state, key(KeyCode::Char('L')));
        assert!(
            state
                .status_message
                .as_deref()
                .is_some_and(|message| message.contains("auth oauth login")),
            "{:?}",
            state.status_message
        );
    }

    #[test]
    fn keyboard_reaches_every_control() {
        let mut state = state();
        assert!(!handle_key(&mut state, key(KeyCode::Char('3'))));
        assert_eq!(state.range, crate::aggregate::Range::SevenDays);
        handle_key(&mut state, key(KeyCode::Char('2')));
        assert_eq!(state.range, crate::aggregate::Range::OneDay);
        handle_key(&mut state, key(KeyCode::Char('m')));
        assert_eq!(state.chart_mode, ChartMode::Hourly);
        handle_key(&mut state, key(KeyCode::Char('b')));
        assert_eq!(state.breakdown_mode, BreakdownMode::Percentage);
        handle_key(&mut state, key(KeyCode::Char('v')));
        assert_eq!(state.view, ViewMode::Snapshots);
        handle_key(&mut state, key(KeyCode::Tab));
        assert_eq!(state.selected_tab.as_deref(), Some("Currency Stash"));
        handle_key(&mut state, key(KeyCode::Tab));
        assert_eq!(state.selected_tab.as_deref(), Some("Gem Stash"));
        handle_key(&mut state, key(KeyCode::Tab));
        assert_eq!(state.selected_tab, None);
        handle_key(&mut state, key(KeyCode::Char('o')));
        assert_eq!(state.sort.column, SortColumn::Name);
        assert!(!state.sort.descending);
        handle_key(&mut state, key(KeyCode::Char('r')));
        assert!(state.sort.descending);
        handle_key(&mut state, key(KeyCode::Char('s')));
        assert!(state.status_message.is_some());
        state.syncing = false;
        state.pending_sync = false;
        handle_key(&mut state, key(KeyCode::Char('g')));
        assert_eq!(state.pending_game, Some(Game::Poe1));
        state.pending_game = None;
        handle_key(&mut state, key(KeyCode::Char('a')));
        assert!(state.excluded.len() == 2);
        handle_key(&mut state, key(KeyCode::Home));
        assert_eq!(state.scroll, 0);
        handle_key(&mut state, key(KeyCode::PageDown));
        assert!(state.scroll > 0);
        handle_key(&mut state, key(KeyCode::Home));
        handle_key(&mut state, key(KeyCode::Down));
        handle_key(&mut state, key(KeyCode::Char(' ')));
        assert!(!state.excluded.is_empty());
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
            handle_key(&mut state, key(KeyCode::Esc)),
            "second Esc quits"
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

    #[test]
    fn c_copies_the_cursor_row_name() {
        let mut state = state();
        state.row_cursor = 1;
        let name = state.visible_items()[1].name.clone();
        handle_key(&mut state, key(KeyCode::Char('c')));
        assert_eq!(state.pending_clipboard.as_deref(), Some(name.as_str()));
        let expected = format!("Copied {name}");
        assert_eq!(state.status_message.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn t_opens_settings_and_enter_saves_the_threshold() {
        let mut state = state();
        handle_key(&mut state, key(KeyCode::Char('t')));
        assert!(state.settings_open);
        handle_key(&mut state, key(KeyCode::Char('5')));
        handle_key(&mut state, key(KeyCode::Enter));
        assert!(!state.settings_open);
        assert_eq!(state.price_threshold, Some(5.0));
        assert!(state.pending_settings);
    }

    #[test]
    fn filter_keys_edit_min_category_and_tab() {
        let mut state = state();
        handle_key(&mut state, key(KeyCode::Char('f')));
        assert!(state.filters_open);
        for character in "5".chars() {
            handle_key(&mut state, key(KeyCode::Char(character)));
        }
        assert_eq!(state.filters.min_total_chaos, 5.0);
        handle_key(&mut state, key(KeyCode::Char('c')));
        assert!(state.filters.category.is_some());
        handle_key(&mut state, key(KeyCode::Char('x')));
        assert!(!state.filters.is_active());
        handle_key(&mut state, key(KeyCode::Esc));
        assert!(!state.filters_open);
    }
}
