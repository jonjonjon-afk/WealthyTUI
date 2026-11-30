use super::super::*;

pub(in crate::ui::regex) fn render_poe1_gems(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let title = match &state.poe1_gems_catalog {
        Some(catalog) if catalog.patch == "local" => "Gems · local data".to_owned(),
        Some(catalog) => format!("Gems · {}", catalog.patch),
        None => "Gems".to_owned(),
    };
    let hint = if state.tablet_local {
        "Local data folder · Refresh re-reads it"
    } else if state.tablet_stale {
        "Cached data · Refresh to try again"
    } else {
        "Click a gem to select it · / search · wheel scrolls the list"
    };
    let Some(inner) = regex_popup_shell(hits, frame, area, &title, hint) else {
        return;
    };
    let bottom = inner.y + inner.height - 1;
    if let Some(error) = &state.tablet_error {
        frame.render_widget(
            Paragraph::new(error.as_str())
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(crate::theme::DANGER)),
            Rect::new(
                inner.x,
                inner.y,
                inner.width,
                inner.height.saturating_sub(2),
            ),
        );
        let retry =
            crate::theme::button(frame, inner, inner.x, bottom.saturating_sub(1), "[Retry]");
        hits.push(retry, Action::RegexRetry);
        return;
    }
    let Some(catalog) = &state.poe1_gems_catalog else {
        frame.render_widget(
            Paragraph::new("Loading regex data from poe.re…")
                .style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    };
    let wide = inner.width >= 80;
    let controls_height = if wide { 5 } else { 6 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(controls_height),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.poe1_gems_builder.build_regex(catalog);
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Select at least one gem, level or quality filter.",
        Action::Poe1Clear,
    );

    let controls = regex_panel(frame, chunks[2], "Gem filters");
    let mut y = controls.y;
    let builder = &state.poe1_gems_builder;
    render_toggle_row(
        frame,
        hits,
        controls.x,
        y,
        controls.width,
        &[(
            "Level".to_owned(),
            builder.level_enabled,
            Action::Poe1ToggleGemsLevel,
        )],
    );
    let mut x = controls.x + 8;
    let used = render_number_field(
        state,
        hits,
        frame,
        x,
        y,
        "min",
        Poe1NumberField::GemLevelMin,
    );
    x = x.saturating_add(used).saturating_add(2);
    render_number_field(
        state,
        hits,
        frame,
        x,
        y,
        "max",
        Poe1NumberField::GemLevelMax,
    );
    y += 1;
    render_toggle_row(
        frame,
        hits,
        controls.x,
        y,
        controls.width,
        &[(
            "Quality".to_owned(),
            builder.quality_enabled,
            Action::Poe1ToggleGemsQuality,
        )],
    );
    x = controls.x + 10;
    let used = render_number_field(
        state,
        hits,
        frame,
        x,
        y,
        "min",
        Poe1NumberField::GemQualityMin,
    );
    x = x.saturating_add(used).saturating_add(2);
    render_number_field(
        state,
        hits,
        frame,
        x,
        y,
        "max",
        Poe1NumberField::GemQualityMax,
    );
    y += 1;
    render_toggle_row(
        frame,
        hits,
        controls.x,
        y,
        controls.width,
        &[
            (
                "Skills".to_owned(),
                builder.show_skills,
                Action::Poe1ToggleGemsSkills,
            ),
            (
                "Supports".to_owned(),
                builder.show_supports,
                Action::Poe1ToggleGemsSupports,
            ),
        ],
    );
    x = controls.x + 22;
    render_toggle_row(
        frame,
        hits,
        x,
        y,
        controls.width.saturating_sub(x.saturating_sub(controls.x)),
        &[
            (
                "All".to_owned(),
                builder.support_type == GemsSupportType::All,
                Action::Poe1SetGemsSupportType(GemsSupportType::All),
            ),
            (
                "Awakened".to_owned(),
                builder.support_type == GemsSupportType::Awakened,
                Action::Poe1SetGemsSupportType(GemsSupportType::Awakened),
            ),
        ],
    );
    if !wide {
        y += 1;
        frame.render_widget(
            Paragraph::new("Use / to search; Esc leaves the field.")
                .style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(controls.x, y, controls.width, 1),
        );
    }

    // Search.
    let search = chunks[3];
    let search_style = if state.poe1_gems_search_focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(crate::theme::MUTED)
    };
    let search_text = if state.poe1_gems_search.is_empty() {
        "Search gems… (/)".to_owned()
    } else {
        format!("Search: {}", state.poe1_gems_search)
    };
    frame.render_widget(
        Paragraph::new(search_text).style(search_style),
        Rect::new(search.x, search.y, search.width, 1),
    );
    hits.push(search, Action::Poe1FocusGemsSearch);

    // List.
    let list = regex_panel(frame, chunks[4], "Gems");
    hits.push(list, Action::Poe1GemsScrollTarget);
    let visible = state.visible_poe1_gems();
    let selected = state.poe1_gems_builder.selected.len();
    // Two columns use the popup's empty horizontal space; narrow terminals fall back to one.
    let columns = poe1_gem_columns(list.width);
    let gap = 2;
    let col_width = list.width.saturating_sub(gap * (columns - 1) as u16) / columns as u16;
    let rows = list.height as usize;
    let icons_shown = icons.show_column();
    let icon_size = IconSize::row();
    if icons_shown {
        let urls = (0..rows * columns)
            .filter_map(|offset| visible.get(state.poe1_gems_scroll + offset))
            .filter_map(|token| crate::poe1_gem_icons::icon_url(&token.raw_text));
        icons.ensure_visible_sized(urls, icon_size);
    }
    for row in 0..rows {
        for column in 0..columns {
            let index = state.poe1_gems_scroll + row * columns + column;
            let Some(token) = visible.get(index) else {
                break;
            };
            let x = list.x + column as u16 * (col_width + gap);
            let y = list.y + row as u16;
            if y >= list.y + list.height {
                break;
            }
            let selected = state.poe1_gems_builder.is_selected(token.id);
            let colour = match token.colour.as_str() {
                "r" => Color::LightRed,
                "g" => Color::LightGreen,
                "b" => Color::LightBlue,
                "w" => Color::White,
                _ => Color::Gray,
            };
            let style = if selected {
                Style::default().fg(colour).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(colour)
            };
            let marker = if selected { "[x] " } else { "[ ] " };
            if icons_shown {
                frame.render_widget(
                    Paragraph::new(Span::styled(marker, style)),
                    Rect::new(x, y, 4, 1),
                );
                let url = crate::poe1_gem_icons::icon_url(&token.raw_text);
                icons.draw_sized_forced(
                    frame,
                    Rect::new(x.saturating_add(4), y, icon_size.width, 1),
                    url,
                    colour,
                    "◆",
                    icon_size,
                );
                let name_x = x.saturating_add(7);
                let name_width = col_width.saturating_sub(7);
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        truncate_display(&token.display_text(), name_width as usize),
                        style,
                    )),
                    Rect::new(name_x, y, name_width, 1),
                );
            } else {
                let name_width = col_width.saturating_sub(6) as usize;
                let line = Line::from(vec![
                    Span::styled(marker, style),
                    Span::styled("● ", style),
                    Span::styled(truncate_display(&token.display_text(), name_width), style),
                ]);
                frame.render_widget(Paragraph::new(line), Rect::new(x, y, col_width, 1));
            }
            let rect = Rect::new(x, y, col_width, 1);
            hits.push(rect, Action::Poe1ToggleGem(token.id));
        }
    }
    render_regex_footer(
        state,
        frame,
        chunks[5],
        &format!(
            "{} visible · {} selected · wheel scrolls the list",
            visible.len(),
            selected
        ),
    );
}
