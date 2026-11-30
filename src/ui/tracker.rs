use super::*;

/// The tab tracker popup: every tab of the league with a checkbox, the cap counter and actions.
pub(super) fn render_tracker(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside closes without saving; the popup itself absorbs clicks and wheel events.
    hits.push(area, Action::ToggleTabTracker);
    let rect = tracker_popup_rect(area);
    hits.push(rect, Action::TrackerScrollTarget);
    let title = if state.tracker_loading {
        "Tracked tabs · reading your tabs…".to_owned()
    } else {
        format!("Tracked tabs · {}", state.tracker.summary())
    };
    let hint = if rect.width < 60 {
        "Click a tab · Save · Esc closes"
    } else {
        "Click a tab to tick it · Save starts a sync · Esc closes"
    };
    let inner = crate::theme::Popup::new(title)
        .with_hint(hint)
        .draw(frame, rect);
    if inner.width < 12 || inner.height < 6 {
        return;
    }

    // League selector: a dropdown-style button that opens the full league list.
    let label = truncate_display(
        &format!("[League: {} ▾]", state.league),
        inner.width as usize,
    );
    let league_button = crate::theme::button(frame, inner, inner.x, inner.y, &label);
    hits.push(league_button, Action::ToggleLeaguePicker);

    let list_top = inner.y + 2;
    let footer = 3u16.min(inner.height.saturating_sub(2));
    let list_height = inner.height.saturating_sub(2 + footer);
    let list_area = Rect::new(inner.x, list_top, inner.width, list_height);

    if state.tracker.tabs.is_empty() {
        let text = if state.tracker_loading {
            "Reading the tab list from Path of Exile…".to_owned()
        } else if state.tracker.hidden_count() > 0 {
            format!(
                "All {} tab(s) are remove-only — click [Show remove-only].",
                state.tracker.hidden_count()
            )
        } else {
            "No tabs read yet — click [Read tabs].".to_owned()
        };
        frame.render_widget(Paragraph::new(text), list_area);
        let mut x = inner.x;
        let y = inner.y + inner.height - 2;
        if !state.tracker_loading {
            let read = crate::theme::button(frame, inner, x, y, "[Read tabs]");
            hits.push(read, Action::TrackerRefresh);
            x += read.width + 2;
        }
        if state.tracker.hidden_count() > 0 {
            let show = crate::theme::button(frame, inner, x, y, "[Show remove-only]");
            hits.push(show, Action::TrackerToggleRemoveOnly);
        }
        return;
    }

    let width = inner.width as usize;
    let mut tracker = state.tracker.clone();
    tracker.clamp_scroll((list_height as usize).max(1));
    // One column for the type hint, wide enough for the longest type in the list.
    let kind_column = tracker
        .tabs
        .iter()
        .map(|tab| {
            if tab.kind.trim().is_empty() {
                0
            } else {
                display_width(&format!("({})", tab.kind))
            }
        })
        .max()
        .unwrap_or(0)
        .min(width.saturating_sub(12));
    for (row, tab) in tracker
        .tabs
        .iter()
        .enumerate()
        .skip(tracker.scroll)
        .take(list_height as usize)
    {
        let y = list_area.y + (row - tracker.scroll) as u16;
        let marker = if tab.tracked { "[x]" } else { "[ ]" };
        let kind = if tab.kind.trim().is_empty() {
            String::new()
        } else {
            format!("({})", tab.kind)
        };
        let name_width = width.saturating_sub(4 + display_width(&kind).max(kind_column) + 2);
        let mut row_style = Style::default();
        if tab.tracked {
            row_style = row_style.add_modifier(Modifier::BOLD);
        }
        if row == tracker.cursor {
            row_style = row_style.add_modifier(Modifier::REVERSED);
        }
        // Match the chip and item-table colour for this tab. The marker and the type hint stay in
        // the row style; only the name carries the provider colour.
        let name_style = match tab.colour.as_deref().and_then(parse_colour) {
            Some(colour) => row_style.fg(colour),
            None => row_style,
        };
        let line = if kind.is_empty() {
            Line::from(vec![
                Span::styled(format!("{marker} "), row_style),
                Span::styled(
                    truncate_display(&tab.name, width.saturating_sub(4)),
                    name_style,
                ),
            ])
        } else {
            Line::from(vec![
                Span::styled(format!("{marker} "), row_style),
                Span::styled(
                    pad_display(&truncate_display(&tab.name, name_width), name_width),
                    name_style,
                ),
                Span::raw(" "),
                Span::styled(kind, row_style),
            ])
        };
        let row_rect = Rect::new(list_area.x, y, list_area.width, 1);
        frame.render_widget(Paragraph::new(line), row_rect);
        hits.push(row_rect, Action::TrackerToggleRow(row));
    }

    let footer_y = inner.y + inner.height - footer;
    let mut summary = if tracker.tracked_count() == 0 {
        "Nothing tracked = syncs read no tabs. Tick up to 10.".to_owned()
    } else {
        format!("Reading: {}", tracker.tracked_names().join(", "))
    };
    if tracker.hidden_count() > 0 {
        summary.push_str(&format!(
            "  ·  {} remove-only hidden",
            tracker.hidden_count()
        ));
    }
    frame.render_widget(
        Paragraph::new(Span::styled(
            truncate_display(&summary, width),
            Style::default().fg(crate::theme::MUTED),
        )),
        Rect::new(inner.x, footer_y, inner.width, 1),
    );

    // Clickable actions, all on one row for the primary actions. The keyboard equivalents stay
    // available but are intentionally not advertised as shortcut labels.
    let row_one: [(&str, Action); 2] = [
        ("[Save]", Action::TrackerSave),
        ("[Clear all]", Action::TrackerClear),
    ];
    let row_two_label = if tracker.hide_remove_only {
        "[Show remove-only]"
    } else {
        "[Hide remove-only]"
    };
    let row_two: [(&str, Action); 2] = [
        (row_two_label, Action::TrackerToggleRemoveOnly),
        ("[Close]", Action::ToggleTabTracker),
    ];
    for (row, actions) in [(footer_y + 1, &row_one[..]), (footer_y + 2, &row_two[..])] {
        if row >= inner.y + inner.height {
            break;
        }
        let mut x = inner.x;
        for (label, action) in actions {
            let label_width = display_width(label) as u16;
            if x + label_width > inner.x + inner.width {
                break;
            }
            let action_rect = crate::theme::button(frame, inner, x, row, label);
            hits.push(action_rect, action.clone());
            x += label_width + 2;
        }
    }
}

pub(super) fn render_league_picker(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // A click outside the picker closes only the picker; the tracker stays open underneath.
    hits.push(area, Action::TrackerCloseLeaguePicker);
    let rect = league_picker_popup_rect(area, state.leagues.len());
    // Clicks on the frame itself (not a league row) are absorbed, not treated as "outside".
    hits.push(rect, Action::TrackerLeagueScrollTarget);
    let inner = crate::theme::Popup::new("Leagues")
        .with_hint("Click a league · Esc closes")
        .draw(frame, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if state.leagues.is_empty() {
        let text = if state.tracker_loading {
            "Reading your leagues…"
        } else {
            "No leagues read yet."
        };
        frame.render_widget(
            Paragraph::new(text).style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    }

    let visible = inner.height as usize;
    let max_scroll = state.leagues.len().saturating_sub(visible);
    let scroll = state.league_scroll.min(max_scroll);
    for (row, league) in state.leagues.iter().enumerate().skip(scroll).take(visible) {
        let y = inner.y + (row - scroll) as u16;
        let current = league.id == state.league;
        let label = league.name.clone();
        let marker = if row == state.league_cursor {
            "▸ "
        } else {
            "  "
        };
        let suffix = if current { "  (current)" } else { "" };
        let text = truncate_display(&format!("{marker}{label}{suffix}"), inner.width as usize);
        let mut style = Style::default().add_modifier(Modifier::BOLD);
        if current {
            style = style.fg(crate::theme::ACCENT);
        }
        if row == state.league_cursor {
            style = style.add_modifier(Modifier::REVERSED);
        }
        let row_rect = Rect::new(inner.x, y, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(
                pad_display(&text, inner.width as usize),
                style,
            )),
            row_rect,
        );
        hits.push(row_rect, Action::TrackerSelectLeague(league.id.clone()));
    }
}
