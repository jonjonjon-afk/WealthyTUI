use super::*;
use crate::app::PublicConfigField;

pub(super) fn render_status(state: &AppState, frame: &mut Frame<'_>, area: Rect) {
    let (text, style) = if let Some(error) = &state.status_error {
        (format!("ERROR: {error}"), Style::default().fg(Color::Red))
    } else if let Some(message) = &state.status_message {
        (message.clone(), Style::default().fg(Color::Yellow))
    } else if let Some(warning) = &state.provider_warning {
        if state.source == "public" {
            (
                format!("{warning} · {}", state.public_context_label()),
                Style::default().fg(Color::Yellow),
            )
        } else {
            (warning.clone(), Style::default().fg(Color::Yellow))
        }
    } else if state.source == "public" {
        (
            state.public_context_label(),
            Style::default().fg(Color::Gray),
        )
    } else {
        (
            format!(
                "WealthyTUI · source={} · game={} · league={} · db {}",
                state.source,
                state.game,
                state.league,
                state.database.display()
            ),
            Style::default().fg(Color::Gray),
        )
    };
    let text = truncate_display(&text, area.width as usize);
    frame.render_widget(Paragraph::new(text).style(style), area);
}

pub(super) fn render_public_config(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    hits.push(area, Action::PublicConfigClose);
    let rect = public_config_popup_rect(area);
    hits.push(rect, Action::PublicConfigNoop);
    let mut popup =
        crate::theme::Popup::new("Public source").with_hint("Click a field · Save · Esc closes");
    if state.public_config_error.is_some() {
        popup = popup.warn();
    }
    let inner = popup.draw(frame, rect);
    if inner.width < 20 || inner.height < 8 {
        return;
    }

    let account_text = if state.public_account_input.is_empty() {
        "(empty)".to_owned()
    } else {
        state.public_account_input.clone()
    };
    let markers_text = if state.public_markers_input.is_empty() {
        "(empty)".to_owned()
    } else {
        state.public_markers_input.clone()
    };
    let account_focused = state.public_config_focus == Some(PublicConfigField::Account);
    let markers_focused = state.public_config_focus == Some(PublicConfigField::Markers);
    let field_style = |focused: bool| {
        if focused {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        }
    };
    let width = inner.width as usize;
    let fit = |text: &str| truncate_display(text, width);
    let detail = if let Some(error) = &state.public_config_error {
        Line::from(Span::styled(
            fit(error),
            Style::default().fg(crate::theme::DANGER),
        ))
    } else {
        Line::from(Span::styled(
            fit("Private/unpriced tabs are not counted. Value comes from poe.ninja."),
            Style::default().fg(crate::theme::MUTED),
        ))
    };
    let lines = vec![
        Line::from(Span::styled(
            fit("Account handle (Name#1234)"),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            fit(&format!("[ {account_text} ]")),
            field_style(account_focused),
        )),
        Line::from(Span::styled(
            fit("Markers (comma-separated amount:currency)"),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            fit(&format!("[ {markers_text} ]")),
            field_style(markers_focused),
        )),
        Line::from(Span::styled(
            fit("Use public tabs priced at these markers; the first marker has priority."),
            Style::default().fg(crate::theme::MUTED),
        )),
        Line::from(Span::styled(
            fit("Listings are visible to others; listing price is not item value."),
            Style::default().fg(crate::theme::MUTED),
        )),
        detail,
        Line::from(""),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    hits.push(
        Rect::new(inner.x, inner.y + 1, inner.width, 1),
        Action::PublicFocusAccount,
    );
    hits.push(
        Rect::new(inner.x, inner.y + 3, inner.width, 1),
        Action::PublicFocusMarkers,
    );

    let y = inner.y + inner.height.saturating_sub(2);
    let save = crate::theme::button(frame, inner, inner.x, y, "[Save]");
    let clear = crate::theme::button(frame, inner, save.x + save.width + 2, y, "[Clear]");
    let close_x = inner.x + inner.width.saturating_sub(7);
    let close = crate::theme::button(frame, inner, close_x, y, "[Close]");
    hits.push(save, Action::SavePublicConfig);
    hits.push(clear, Action::ClearPublicConfig);
    hits.push(close, Action::PublicConfigClose);
}

pub(super) fn render_filters(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking anywhere outside the popup closes it.
    hits.push(area, Action::ToggleFilters);
    let rect = filters_popup_rect(area);
    let inner = crate::theme::Popup::new("Filters")
        .with_hint("digits edit · Esc closes")
        .draw(frame, rect);

    let min = if state.filters.min_input.is_empty() {
        format!("{}", state.filters.min_total_chaos)
    } else {
        state.filters.min_input.clone()
    };
    let category = state.filters.category.as_deref().unwrap_or("All");
    let tab = state.filters.tab.as_deref().unwrap_or("All");
    let lines = vec![
        Line::from(Span::styled(
            format!("Min total (chaos): [{min}]"),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("Category:  < {category} >")),
        Line::from(format!("Tab:       < {tab} >")),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    if inner.height >= 5 {
        hits.push(
            Rect::new(inner.x, inner.y + 1, inner.width, 1),
            Action::CycleFilterCategory(1),
        );
        hits.push(
            Rect::new(inner.x, inner.y + 2, inner.width, 1),
            Action::CycleFilterTab(1),
        );
        let y = inner.y + 4;
        let clear = crate::theme::button(frame, inner, inner.x, y, "[Clear]");
        let close_x = inner.x + inner.width.saturating_sub(7);
        let close = crate::theme::button(frame, inner, close_x, y, "[Close]");
        hits.push(clear, Action::ClearFilters);
        hits.push(close, Action::ToggleFilters);
    }
}

pub(super) fn render_settings(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside the popup closes it without saving.
    hits.push(area, Action::ToggleSettings);
    let rect = settings_popup_rect(area);
    let mut popup = crate::theme::Popup::new("Threshold").with_hint("Save to apply · Esc closes");
    if state.settings_error.is_some() {
        popup = popup.warn();
    }
    let inner = popup.draw(frame, rect);

    let input = if state.settings_input.is_empty() {
        "(no threshold)".to_owned()
    } else {
        state.settings_input.clone()
    };
    let detail = match &state.settings_error {
        Some(error) => Line::from(Span::styled(
            error.clone(),
            Style::default().fg(crate::theme::DANGER),
        )),
        None => Line::from(Span::styled(
            "Items below this value are skipped on the next sync.",
            Style::default().fg(crate::theme::MUTED),
        )),
    };
    let lines = vec![
        Line::from(Span::styled(
            "Minimum stack value (chaos)",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("[{input}]")),
        Line::from(Span::styled(
            "Blank includes every item.",
            Style::default().fg(crate::theme::MUTED),
        )),
        detail,
        Line::from(""),
        Line::from(""),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    if inner.height >= 6 {
        let y = inner.y + 5;
        let save = crate::theme::button(frame, inner, inner.x, y, "[Save]");
        let clear = crate::theme::button(frame, inner, save.x + save.width + 2, y, "[Clear]");
        let close_x = inner.x + inner.width.saturating_sub(7);
        let close = crate::theme::button(frame, inner, close_x, y, "[Close]");
        hits.push(save, Action::SaveSettings);
        hits.push(clear, Action::ClearThreshold);
        hits.push(close, Action::ToggleSettings);
    }
}
