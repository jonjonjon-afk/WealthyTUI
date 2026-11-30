use super::*;

pub(super) fn tag_colour(tag: &str) -> Color {
    match tag {
        "expedition" => Color::LightYellow,
        "ritual" => Color::LightGreen,
        "abyss" => Color::Magenta,
        "delirium" => Color::LightMagenta,
        "map_boss" => Color::LightRed,
        "incursion" => Color::LightBlue,
        "breach" => Color::Red,
        "default" => Color::Gray,
        _ => Color::Gray,
    }
}

pub(super) fn render_tablets(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside closes; the popup absorbs clicks and wheel events.
    hits.push(area, Action::RegexClose);
    let rect = tablets_popup_rect(area);
    hits.push(rect, Action::RegexNoop);
    let title = match &state.tablet_catalog {
        Some(catalog) if catalog.patch == "local" => "Tablets · local data".to_owned(),
        Some(catalog) => format!("Tablets · {}", catalog.patch),
        None => "Tablets".to_owned(),
    };
    let hint = if state.tablet_local {
        "Local data folder · Refresh re-reads it"
    } else if state.tablet_stale {
        "Cached data · Refresh to try again"
    } else {
        "Click the regex to copy · / search · Refresh updates data"
    };
    let inner = crate::theme::Popup::new(title)
        .with_hint(hint)
        .draw(frame, rect);
    if inner.width < 20 || inner.height < 8 {
        return;
    }
    let bottom = inner.y + inner.height - 1;
    let close = crate::theme::button(
        frame,
        inner,
        inner.x + inner.width.saturating_sub(7),
        bottom,
        "[Close]",
    );
    hits.push(close, Action::RegexClose);

    if let Some(error) = &state.tablet_error {
        let text_area = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(2),
        );
        frame.render_widget(
            Paragraph::new(error.as_str())
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(crate::theme::DANGER)),
            text_area,
        );
        let retry =
            crate::theme::button(frame, inner, inner.x, bottom.saturating_sub(1), "[Retry]");
        hits.push(retry, Action::RegexRetry);
        return;
    }
    let Some(catalog) = &state.tablet_catalog else {
        frame.render_widget(
            Paragraph::new("Loading regex data from poe2.re…")
                .style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    };

    let wide = inner.width >= 80;
    let controls_height = if wide { 5 } else { 6 };
    let search_height = if wide { 2 } else { 3 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(controls_height),
        Constraint::Length(search_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.tablet_builder.build_regex(catalog);
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose a rarity, type, uses or modifier to build a regex.",
        Action::TabletClear,
    );

    // Controls: rarity, tablet type, uses, match mode and clear.
    let controls = regex_panel(frame, chunks[2], "Tablet filters");
    let mut y = controls.y;
    let x = controls.x;
    let width = controls.width;
    frame.render_widget(
        Paragraph::new("Rarity").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 6, 1),
    );
    let rarity_items = vec![
        (
            "Rare".to_owned(),
            state.tablet_builder.rarities.rare,
            Action::TabletToggleRarity(TabletRarity::Rare),
        ),
        (
            "Magic".to_owned(),
            state.tablet_builder.rarities.magic,
            Action::TabletToggleRarity(TabletRarity::Magic),
        ),
        (
            "Normal".to_owned(),
            state.tablet_builder.rarities.normal,
            Action::TabletToggleRarity(TabletRarity::Normal),
        ),
    ];
    render_toggle_row(
        frame,
        hits,
        x + 7,
        y,
        width.saturating_sub(7),
        &rarity_items,
    );
    y += 1;

    frame.render_widget(
        Paragraph::new("Type").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 4, 1),
    );
    let type_items = vec![
        (
            "Irr".to_owned(),
            state.tablet_builder.types.irradiated,
            Action::TabletToggleType(TabletType::Irradiated),
        ),
        (
            "Ritual".to_owned(),
            state.tablet_builder.types.ritual,
            Action::TabletToggleType(TabletType::Ritual),
        ),
        (
            "Delir".to_owned(),
            state.tablet_builder.types.delirium,
            Action::TabletToggleType(TabletType::Delirium),
        ),
        (
            "Breach".to_owned(),
            state.tablet_builder.types.breach,
            Action::TabletToggleType(TabletType::Breach),
        ),
        (
            "Abyss".to_owned(),
            state.tablet_builder.types.abyss,
            Action::TabletToggleType(TabletType::Abyss),
        ),
        (
            "Temple".to_owned(),
            state.tablet_builder.types.temple,
            Action::TabletToggleType(TabletType::Temple),
        ),
        (
            "Overseer".to_owned(),
            state.tablet_builder.types.overseer,
            Action::TabletToggleType(TabletType::Overseer),
        ),
        (
            "Exp".to_owned(),
            state.tablet_builder.types.expedition,
            Action::TabletToggleType(TabletType::Expedition),
        ),
    ];
    if wide {
        render_toggle_row(frame, hits, x + 5, y, width.saturating_sub(5), &type_items);
        y += 1;
    } else {
        render_toggle_row(
            frame,
            hits,
            x + 5,
            y,
            width.saturating_sub(5),
            &type_items[..4],
        );
        y += 1;
        render_toggle_row(frame, hits, x, y, width, &type_items[4..]);
        y += 1;
    }

    frame.render_widget(
        Paragraph::new("Uses").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 4, 1),
    );
    let minus = crate::theme::button(frame, controls, x + 5, y, "[-]");
    hits.push(minus, Action::TabletUsesStep(-1));
    let uses_text = state
        .tablet_builder
        .min_uses
        .map(|value| value.to_string())
        .unwrap_or_else(|| "--".to_owned());
    frame.render_widget(
        Paragraph::new(format!(" {uses_text} ")).style(
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(x + 9, y, 4, 1),
    );
    let plus = crate::theme::button(frame, controls, x + 13, y, "[+]");
    hits.push(plus, Action::TabletUsesStep(1));

    let match_items = vec![
        (
            "Any".to_owned(),
            !state.tablet_builder.match_all,
            Action::TabletSetMatchAll(false),
        ),
        (
            "All".to_owned(),
            state.tablet_builder.match_all,
            Action::TabletSetMatchAll(true),
        ),
        (
            "R10".to_owned(),
            state.tablet_builder.round10,
            Action::TabletToggleRound10,
        ),
    ];
    frame.render_widget(
        Paragraph::new("Match").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x + 18, y, 5, 1),
    );
    render_toggle_row(
        frame,
        hits,
        x + 24,
        y,
        width.saturating_sub(24),
        &match_items,
    );

    // Search and tag chips.
    let search_row = chunks[3];
    let search_text = format!(
        "[Search: {} ]",
        if state.tablet_search.is_empty() {
            "…".to_owned()
        } else {
            state.tablet_search.clone()
        }
    );
    let search_text = truncate_display(&search_text, search_row.width as usize);
    let search_rect = Rect::new(
        search_row.x,
        search_row.y,
        display_width(&search_text) as u16,
        1,
    );
    let search_style = if state.tablet_search_focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        crate::theme::button_style(false)
    };
    frame.render_widget(Paragraph::new(search_text).style(search_style), search_rect);
    hits.push(search_rect, Action::TabletFocusSearch);

    let mut tag_items = vec![(
        "All".to_owned(),
        state.tablet_tag.is_none(),
        Action::TabletSetTag(None),
    )];
    for tag in KNOWN_TAGS {
        tag_items.push((
            tablet_tag_short(tag).to_owned(),
            state.tablet_tag.as_deref() == Some(tag),
            Action::TabletSetTag(Some(tag.to_owned())),
        ));
    }
    let tag_y = search_row.y + 1;
    if wide {
        render_toggle_row(
            frame,
            hits,
            search_row.x,
            tag_y,
            search_row.width,
            &tag_items,
        );
    } else {
        render_toggle_row(
            frame,
            hits,
            search_row.x,
            tag_y,
            search_row.width,
            &tag_items[..5],
        );
        render_toggle_row(
            frame,
            hits,
            search_row.x,
            tag_y + 1,
            search_row.width,
            &tag_items[5..],
        );
    }

    // The modifier list.
    let body = regex_panel(frame, chunks[4], "Modifiers");
    let rows = catalog.visible_for(
        &state.tablet_search,
        state.tablet_tag.as_deref(),
        state.tablet_builder.types,
    );
    hits.push(body, Action::TabletScrollTarget);
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No modifiers match this search.")
                .style(Style::default().fg(crate::theme::MUTED)),
            body,
        );
    } else {
        let body_height = body.height as usize;
        let scroll = state
            .tablet_scroll
            .min(rows.len().saturating_sub(body_height));
        for (offset, token) in rows.iter().skip(scroll).take(body_height).enumerate() {
            let row_y = body.y + offset as u16;
            let selected = state.tablet_builder.is_selected(token.id);
            let row_rect = Rect::new(body.x, row_y, body.width, 1);
            let style = if selected {
                Style::default()
                    .fg(crate::theme::ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let checkbox = if selected { "[x]" } else { "[ ]" };
            frame.render_widget(Paragraph::new(checkbox).style(style), row_rect);
            let tag_width = if wide { 10 } else { 6 };
            let raw_tag = token.tags.first().map(String::as_str).unwrap_or("");
            let tag = tag_label(raw_tag);
            frame.render_widget(
                Paragraph::new(truncate_display(tag, tag_width as usize)).style(
                    Style::default()
                        .fg(tag_colour(raw_tag))
                        .add_modifier(Modifier::BOLD),
                ),
                Rect::new(body.x + 4, row_y, tag_width, 1),
            );
            let show_value = selected && !token.ranges.is_empty();
            let value_width = if show_value { 7 } else { 0 };
            let text_x = body.x + 4 + tag_width + 1;
            let text_width = body.width.saturating_sub(
                text_x.saturating_sub(body.x) + value_width + u16::from(show_value),
            );
            frame.render_widget(
                Paragraph::new(truncate_display(&token.display_text(), text_width as usize))
                    .style(style),
                Rect::new(text_x, row_y, text_width, 1),
            );
            if show_value {
                let box_x = body.x + body.width - value_width;
                let value_text = if state.tablet_value_focus == Some(token.id) {
                    format!("[{:<3}_]", state.tablet_value_input)
                } else {
                    state
                        .tablet_builder
                        .value(token.id)
                        .map(|value| format!("[{value:>3} ]"))
                        .unwrap_or_else(|| {
                            token
                                .ranges
                                .first()
                                .map(|(min, max)| format!("[{min}-{max}]"))
                                .unwrap_or_else(|| "[    ]".to_owned())
                        })
                };
                let value_style = if state.tablet_value_focus == Some(token.id)
                    || state.tablet_builder.value(token.id).is_some()
                {
                    Style::default()
                        .fg(crate::theme::ACCENT)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(crate::theme::MUTED)
                };
                frame.render_widget(
                    Paragraph::new(truncate_display(&value_text, value_width as usize))
                        .style(value_style),
                    Rect::new(box_x, row_y, value_width, 1),
                );
                hits.push(
                    Rect::new(box_x, row_y, value_width, 1),
                    Action::TabletFocusValue(token.id),
                );
            }
            hits.push(row_rect, Action::TabletToggleAffix(token.id));
        }
    }

    let footer = chunks[5];
    let mod_word = if rows.len() == 1 { "mod" } else { "mods" };
    let footer_text = format!(
        "{} {} · {} selected",
        rows.len(),
        mod_word,
        state.tablet_builder.selected_count()
    );
    render_regex_footer(state, frame, footer, &footer_text);
}

pub(super) fn tablet_tag_short(tag: &str) -> &'static str {
    match tag {
        "default" => "Gen",
        "expedition" => "Exp",
        "ritual" => "Ritual",
        "abyss" => "Abyss",
        "delirium" => "Delir",
        "map_boss" => "Boss",
        "incursion" => "Incur",
        "breach" => "Breach",
        _ => "Other",
    }
}
