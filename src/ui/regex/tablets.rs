use super::*;

/// Fixed checkbox cell: `[ ] Overseer` is 12 columns. Every group uses the same grid.
const TABLET_CELL: u16 = 12;
/// Two columns start at 80 inner columns. Terminal width 88 is the first wide terminal.
const TABLET_WIDE_MIN: u16 = 80;
const COLUMN_GAP: u16 = 3;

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

/// The controls block height, including its section heading. Shared by the renderer and the
/// scroll-bound calculator so the list can never scroll under a clipped control.
pub(in crate::ui) fn tablet_controls_height(width: u16) -> u16 {
    let wide = width >= TABLET_WIDE_MIN;
    let (left_width, right_width) = if wide {
        column_widths(width)
    } else {
        (width, width)
    };
    let rarity_rows = regex_toggle_grid_rows(3, left_width, TABLET_CELL);
    let type_rows = regex_toggle_grid_rows(8, left_width, TABLET_CELL);
    let match_rows = regex_toggle_grid_rows(3, right_width, TABLET_CELL);
    if wide {
        let left = (1 + rarity_rows) + (1 + type_rows);
        // Uses is one row, then the Match title and its wrapped checkboxes.
        let right = 2 + (1 + match_rows);
        1 + left.max(right)
    } else {
        1 + (1 + rarity_rows) + (1 + type_rows) + 2 + (1 + match_rows)
    }
}

fn column_widths(width: u16) -> (u16, u16) {
    let left = width.saturating_sub(COLUMN_GAP) / 2;
    let right = width.saturating_sub(left + COLUMN_GAP);
    (left, right)
}

pub(in crate::ui::regex) fn render_tablets(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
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
    let Some(inner) = regex_popup_shell(hits, frame, area, &title, hint) else {
        return;
    };
    let bottom = inner.y + inner.height - 1;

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

    let wide = inner.width >= TABLET_WIDE_MIN;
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

    let controls_height = tablet_controls_height(inner.width);
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(controls_height),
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

    // Controls: rarity and type on the left, uses and match on the right.
    let controls = regex_section(frame, chunks[2], "Tablet filters");
    if wide {
        let (left_width, right_width) = column_widths(controls.width);
        let right_x = controls.x + left_width + COLUMN_GAP;

        let mut y = controls.y;
        regex_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Rarity");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            TABLET_CELL,
            &rarity_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Type");
        y += 1;
        render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            TABLET_CELL,
            &type_items,
        );

        let mut y = controls.y;
        regex_group_title(frame, Rect::new(right_x, y, right_width, 1), "Uses");
        y += 1;
        render_tablet_uses(state, hits, frame, controls, right_x, y);
        y += 1;
        regex_group_title(frame, Rect::new(right_x, y, right_width, 1), "Match");
        y += 1;
        render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            TABLET_CELL,
            &match_items,
        );
    } else {
        let mut y = controls.y;
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Rarity");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            TABLET_CELL,
            &rarity_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Type");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            TABLET_CELL,
            &type_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Uses");
        y += 1;
        render_tablet_uses(state, hits, frame, controls, controls.x, y);
        y += 1;
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Match");
        y += 1;
        render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            TABLET_CELL,
            &match_items,
        );
    }

    // The list section: heading, tag chips, search and a compact column header.
    let list = chunks[3];
    let list_area = regex_section(frame, list, "Modifiers");
    let mut list_y = list_area.y;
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
    if wide {
        render_regex_toggle_row(
            frame,
            hits,
            list_area.x,
            list_y,
            list_area.width,
            &tag_items,
        );
        list_y += 1;
    } else {
        render_regex_toggle_row(
            frame,
            hits,
            list_area.x,
            list_y,
            list_area.width,
            &tag_items[..5],
        );
        list_y += 1;
        render_regex_toggle_row(
            frame,
            hits,
            list_area.x,
            list_y,
            list_area.width,
            &tag_items[5..],
        );
        list_y += 1;
    }
    render_regex_search(
        frame,
        hits,
        Rect::new(list_area.x, list_y, list_area.width, 1),
        &state.tablet_search,
        state.tablet_search_focused,
        Action::TabletFocusSearch,
    );
    list_y += 1;

    let tag_width = if wide { 10 } else { 6 };
    let header = format!("    {:<width$} Modifier", "Tag", width = tag_width as usize);
    frame.render_widget(
        Paragraph::new(truncate_display(&header, list_area.width as usize))
            .style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(list_area.x, list_y, list_area.width, 1),
    );
    list_y += 1;

    // The modifier list.
    let body = Rect::new(
        list_area.x,
        list_y,
        list_area.width,
        (list_area.y + list_area.height).saturating_sub(list_y),
    );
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

    let footer = chunks[4];
    let mod_word = if rows.len() == 1 { "mod" } else { "mods" };
    let footer_text = format!(
        "{} {} · {} selected",
        rows.len(),
        mod_word,
        state.tablet_builder.selected_count()
    );
    render_regex_footer(state, frame, footer, &footer_text);
}

fn render_tablet_uses(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
    x: u16,
    y: u16,
) {
    let minus = crate::theme::button(frame, area, x, y, "[-]");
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
        Rect::new(x + 4, y, 4, 1),
    );
    let plus = crate::theme::button(frame, area, x + 8, y, "[+]");
    hits.push(plus, Action::TabletUsesStep(1));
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
