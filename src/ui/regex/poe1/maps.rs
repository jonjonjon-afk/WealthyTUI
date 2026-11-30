use super::super::*;

/// One fixed cell for the left filter column: numeric boxes and checkboxes share the same
/// starting column. 22 is the width of `[ ] Optimize pack size`.
const MAP_LEFT_CELL: u16 = 22;
/// One fixed cell for the right filter column: 24 is `[ ] Unidentified include`.
const MAP_RIGHT_CELL: u16 = 24;

pub(in crate::ui::regex) fn render_poe1_maps(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let title = match &state.poe1_map_catalog {
        Some(catalog) if catalog.patch == "local" => "Map mods · local data".to_owned(),
        Some(catalog) => format!("Map mods · {}", catalog.patch),
        None => "Map mods".to_owned(),
    };
    let hint = if state.tablet_local {
        "Local data folder · Refresh re-reads it"
    } else if state.tablet_stale {
        "Cached data · Refresh to try again"
    } else {
        "Click a mod for the bad or good column · / search · wheel scrolls"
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
    let Some(catalog) = &state.poe1_map_catalog else {
        frame.render_widget(
            Paragraph::new("Loading regex data from poe.re…")
                .style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    };
    let wide = inner.width >= 88;
    let gap = 3;
    let left_width = if wide {
        inner.width.saturating_sub(gap) / 2
    } else {
        inner.width
    };
    let right_width = if wide {
        inner.width.saturating_sub(left_width + gap)
    } else {
        0
    };
    let right_x = inner.x + left_width + gap;

    let builder = &state.poe1_map_builder;
    let yield_toggles = vec![
        (
            "Optimize quantity".to_owned(),
            builder.optimize_quantity,
            Action::Poe1ToggleMapOptimizeQuantity,
        ),
        (
            "Optimize pack size".to_owned(),
            builder.optimize_pack_size,
            Action::Poe1ToggleMapOptimizePackSize,
        ),
    ];
    let any_yield = vec![(
        "Any yield".to_owned(),
        builder.any_yield,
        Action::Poe1ToggleMapAnyYield,
    )];
    let quality_toggles = vec![
        (
            "Optimize quality".to_owned(),
            builder.optimize_quality,
            Action::Poe1ToggleMapOptimizeQuality,
        ),
        (
            "Any quality".to_owned(),
            builder.any_quality,
            Action::Poe1ToggleMapAnyQuality,
        ),
    ];
    let state_items = vec![
        (
            "Normal".to_owned(),
            builder.rarity.normal,
            Action::Poe1ToggleMapRarity(MapRarityKind::Normal),
        ),
        (
            "Magic".to_owned(),
            builder.rarity.magic,
            Action::Poe1ToggleMapRarity(MapRarityKind::Magic),
        ),
        (
            "Rare".to_owned(),
            builder.rarity.rare,
            Action::Poe1ToggleMapRarity(MapRarityKind::Rare),
        ),
        (
            "Rarity include".to_owned(),
            builder.rarity.include,
            Action::Poe1ToggleMapRarityInclude,
        ),
        (
            "Corrupted".to_owned(),
            builder.corrupted.enabled,
            Action::Poe1ToggleMapCorrupted,
        ),
        (
            "Corrupted include".to_owned(),
            builder.corrupted.include,
            Action::Poe1ToggleMapCorruptedInclude,
        ),
        (
            "Unidentified".to_owned(),
            builder.unidentified.enabled,
            Action::Poe1ToggleMapUnidentified,
        ),
        (
            "Unidentified include".to_owned(),
            builder.unidentified.include,
            Action::Poe1ToggleMapUnidentifiedInclude,
        ),
    ];
    let filter_items = vec![
        (
            "Filter map types".to_owned(),
            builder.map_types_in_regex,
            Action::Poe1ToggleMapTypesInRegex,
        ),
        (
            "Nightmare mods".to_owned(),
            builder.display_nightmare_mods,
            Action::Poe1ToggleMapNightmare,
        ),
    ];
    let type_items: Vec<(String, bool, Action)> = MapType::ALL
        .iter()
        .map(|kind| {
            (
                kind.label().to_owned(),
                builder.map_types.state(*kind).enabled,
                Action::Poe1ToggleMapType(*kind),
            )
        })
        .collect();
    let include_items: Vec<(String, bool, Action)> = MapType::ALL
        .iter()
        .map(|kind| {
            (
                format!("{} inc", kind.label()),
                builder.map_types.state(*kind).include,
                Action::Poe1ToggleMapTypeInclude(*kind),
            )
        })
        .collect();

    let left_columns = regex_toggle_grid_columns(left_width, MAP_LEFT_CELL);
    let narrow_columns = regex_toggle_grid_columns(inner.width, MAP_LEFT_CELL);
    let controls_height = if wide {
        let yield_field_rows = 7usize.div_ceil(left_columns) as u16;
        let quality_field_rows = 6usize.div_ceil(left_columns) as u16;
        let yield_toggle_rows =
            regex_toggle_grid_rows(yield_toggles.len(), left_width, MAP_LEFT_CELL);
        let quality_toggle_rows =
            regex_toggle_grid_rows(quality_toggles.len(), left_width, MAP_LEFT_CELL);
        let state_rows = regex_toggle_grid_rows(state_items.len(), right_width, MAP_RIGHT_CELL);
        let filter_rows = regex_toggle_grid_rows(filter_items.len(), right_width, MAP_RIGHT_CELL);
        let type_rows = regex_toggle_grid_rows(type_items.len(), right_width, MAP_RIGHT_CELL);
        let include_rows = regex_toggle_grid_rows(include_items.len(), right_width, MAP_RIGHT_CELL);
        let left_content = 1
            + yield_field_rows
            + yield_toggle_rows
            + 1
            + 1
            + quality_field_rows
            + quality_toggle_rows;
        let right_content = 1 + state_rows + 1 + filter_rows + type_rows + include_rows;
        1 + left_content.max(right_content)
    } else {
        let yield_field_rows = 7usize.div_ceil(narrow_columns) as u16;
        let quality_field_rows = 6usize.div_ceil(narrow_columns) as u16;
        let yield_toggle_rows =
            regex_toggle_grid_rows(yield_toggles.len(), inner.width, MAP_LEFT_CELL);
        let quality_toggle_rows =
            regex_toggle_grid_rows(quality_toggles.len(), inner.width, MAP_LEFT_CELL);
        let state_rows = regex_toggle_row_ranges(&state_items, inner.width).len() as u16;
        let filter_rows = regex_toggle_row_ranges(&filter_items, inner.width).len() as u16;
        let type_rows = regex_toggle_row_ranges(&type_items, inner.width).len() as u16;
        let include_rows = regex_toggle_row_ranges(&include_items, inner.width).len() as u16;
        let content = (1 + yield_field_rows + yield_toggle_rows + 1)
            + (1 + quality_field_rows + quality_toggle_rows)
            + (1 + state_rows)
            + (1 + filter_rows + type_rows + include_rows);
        1 + content
    };

    // tabs + output + filters + search + list heading + footer + the smallest useful list.
    let minimum_height = 1 + 6 + controls_height + 1 + 1 + 1 + 4;
    if inner.height < minimum_height {
        render_map_resize_hint(
            state,
            hits,
            frame,
            inner,
            catalog,
            "The map regex builder needs more vertical space — resize the terminal.",
        );
        return;
    }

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
    let regex = state.poe1_map_builder.build_regex(catalog);
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose a yield, quality, state or modifier.",
        Action::Poe1Clear,
    );

    let controls = regex_section(frame, chunks[2], "Map filters");

    if wide {
        let mut y = controls.y;
        map_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Yield");
        y += 1;
        y += render_map_number_grid(
            state,
            hits,
            frame,
            Rect::new(controls.x, y, left_width, 1),
            MAP_LEFT_CELL,
            left_columns,
            &[
                ("Quantity", Poe1NumberField::MapQuantity),
                ("Pack size", Poe1NumberField::MapPackSize),
                ("Maps", Poe1NumberField::MapDropChance),
                ("Rarity", Poe1NumberField::MapItemRarity),
                ("Currency", Poe1NumberField::MapCurrency),
                ("Threads", Poe1NumberField::MapScarab),
                ("Divination", Poe1NumberField::MapDivination),
            ],
        );
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            MAP_LEFT_CELL,
            &yield_toggles,
        );
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            MAP_LEFT_CELL,
            &any_yield,
        );
        map_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Quality");
        y += 1;
        y += render_map_number_grid(
            state,
            hits,
            frame,
            Rect::new(controls.x, y, left_width, 1),
            MAP_LEFT_CELL,
            left_columns,
            &[
                ("Item quality", Poe1NumberField::MapQualityRegular),
                ("Pack size", Poe1NumberField::MapQualityPackSize),
                ("Rarity", Poe1NumberField::MapQualityRarity),
                ("Currency", Poe1NumberField::MapQualityCurrency),
                ("Divination", Poe1NumberField::MapQualityDivination),
                ("Threads", Poe1NumberField::MapQualityScarab),
            ],
        );
        render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            MAP_LEFT_CELL,
            &quality_toggles,
        );

        let mut y = controls.y;
        map_group_title(frame, Rect::new(right_x, y, right_width, 1), "State");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            MAP_RIGHT_CELL,
            &state_items,
        );
        map_group_title(frame, Rect::new(right_x, y, right_width, 1), "Types");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            MAP_RIGHT_CELL,
            &filter_items,
        );
        y += render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            MAP_RIGHT_CELL,
            &type_items,
        );
        render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            MAP_RIGHT_CELL,
            &include_items,
        );
    } else {
        let mut y = controls.y;
        map_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Yield");
        y += 1;
        y += render_map_number_grid(
            state,
            hits,
            frame,
            Rect::new(controls.x, y, controls.width, 1),
            MAP_LEFT_CELL,
            narrow_columns,
            &[
                ("Quantity", Poe1NumberField::MapQuantity),
                ("Pack size", Poe1NumberField::MapPackSize),
                ("Maps", Poe1NumberField::MapDropChance),
                ("Rarity", Poe1NumberField::MapItemRarity),
                ("Currency", Poe1NumberField::MapCurrency),
                ("Threads", Poe1NumberField::MapScarab),
                ("Divination", Poe1NumberField::MapDivination),
            ],
        );
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            MAP_LEFT_CELL,
            &yield_toggles,
        );
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            MAP_LEFT_CELL,
            &any_yield,
        );
        map_group_title(
            frame,
            Rect::new(controls.x, y, controls.width, 1),
            "Quality",
        );
        y += 1;
        y += render_map_number_grid(
            state,
            hits,
            frame,
            Rect::new(controls.x, y, controls.width, 1),
            MAP_LEFT_CELL,
            narrow_columns,
            &[
                ("Item quality", Poe1NumberField::MapQualityRegular),
                ("Pack size", Poe1NumberField::MapQualityPackSize),
                ("Rarity", Poe1NumberField::MapQualityRarity),
                ("Currency", Poe1NumberField::MapQualityCurrency),
                ("Divination", Poe1NumberField::MapQualityDivination),
                ("Threads", Poe1NumberField::MapQualityScarab),
            ],
        );
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            MAP_LEFT_CELL,
            &quality_toggles,
        );
        map_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "State");
        y += 1;
        y += render_regex_toggle_flow(frame, hits, controls.x, y, controls.width, &state_items);
        map_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Types");
        y += 1;
        y += render_regex_toggle_flow(frame, hits, controls.x, y, controls.width, &filter_items);
        y += render_regex_toggle_flow(frame, hits, controls.x, y, controls.width, &type_items);
        render_regex_toggle_flow(frame, hits, controls.x, y, controls.width, &include_items);
    }

    // Search sits directly above the list it filters.
    let search = chunks[3];
    render_regex_search(
        frame,
        hits,
        search,
        &state.poe1_maps_search,
        state.poe1_maps_search_focused,
        Action::Poe1FocusMapsSearch,
    );

    // Two mod columns under one section heading.
    let list = regex_section(frame, chunks[4], "Map modifiers");
    let gap = 2;
    let col_width = list.width.saturating_sub(gap) / 2;
    let bad_area = Rect::new(list.x, list.y, col_width, list.height);
    let good_area = Rect::new(list.x + col_width + gap, list.y, col_width, list.height);
    let bad = state.visible_poe1_map_bad();
    let good = state.visible_poe1_map_good();
    render_map_column(
        state,
        hits,
        frame,
        bad_area,
        &bad,
        state.poe1_maps_bad_scroll,
        true,
    );
    render_map_column(
        state,
        hits,
        frame,
        good_area,
        &good,
        state.poe1_maps_good_scroll,
        false,
    );

    render_regex_footer(
        state,
        frame,
        chunks[5],
        &format!(
            "{} bad · {} good selected · {} mods",
            state.poe1_map_builder.bad_ids.len(),
            state.poe1_map_builder.good_ids.len(),
            catalog.tokens.len()
        ),
    );
}

fn render_map_resize_hint(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    inner: Rect,
    catalog: &crate::poe1_maps::MapCatalog,
    message: &str,
) {
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Min(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.poe1_map_builder.build_regex(catalog);
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose a yield, quality, state or modifier.",
        Action::Poe1Clear,
    );
    frame.render_widget(
        Paragraph::new(message)
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(
            chunks[2].x,
            chunks[2].y,
            chunks[2].width,
            chunks[2].height.saturating_sub(1),
        ),
    );
}

fn map_group_title(frame: &mut Frame<'_>, area: Rect, text: &str) {
    regex_heading_line(
        frame,
        area,
        text,
        Style::default()
            .fg(crate::theme::TITLE)
            .add_modifier(Modifier::BOLD),
    );
}

/// Numeric map fields with the value box on the left: `[ 80] Quantity`. The fixed cell width lets
/// the boxes line up with the `[x]` checkboxes in the same column grid.
fn render_map_number_grid(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    start: Rect,
    cell: u16,
    columns: usize,
    fields: &[(&str, Poe1NumberField)],
) -> u16 {
    if fields.is_empty() || columns == 0 {
        return 0;
    }
    let (x, y) = (start.x, start.y);
    let stride = cell.saturating_add(1);
    for (index, (label, field)) in fields.iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let focused = state.poe1_number_focus == Some(*field);
        let value = if focused {
            state.poe1_number_input.clone()
        } else {
            state.poe1_number_text(*field)
        };
        // Empty fields are one character wide; the box grows to 2 or 3 digits as they are typed.
        // The label after it shifts, but the next grid cell stays anchored.
        let boxed = if value.is_empty() {
            "[ ]".to_owned()
        } else {
            format!("[{value}]")
        };
        let text = format!("{boxed} {label}");
        let style = if focused || !value.is_empty() {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(crate::theme::MUTED)
        };
        let width = display_width(&text) as u16;
        let rect = Rect::new(x + column as u16 * stride, y + row as u16, cell, 1);
        frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
        hits.push(
            Rect::new(rect.x, rect.y, width.min(cell), 1),
            Action::Poe1FocusNumber(*field),
        );
    }
    fields.len().div_ceil(columns) as u16
}

pub(super) fn render_map_column(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
    tokens: &[&crate::poe1_maps::MapToken],
    scroll: usize,
    bad: bool,
) {
    let target = if bad {
        Action::Poe1MapsBadScrollTarget
    } else {
        Action::Poe1MapsGoodScrollTarget
    };
    hits.push(area, target);
    let title = if bad {
        format!("I don't want these · {}", tokens.len())
    } else {
        format!("I want these · {}", tokens.len())
    };
    frame.render_widget(
        Paragraph::new(truncate_display(&title, area.width as usize)).style(
            Style::default()
                .fg(crate::theme::MUTED)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(area.x, area.y, area.width, 1),
    );
    let rows = usize::from(area.height.saturating_sub(1));
    for row in 0..rows {
        let index = scroll + row;
        let Some(token) = tokens.get(index) else {
            break;
        };
        let y = area.y + 1 + row as u16;
        if y >= area.y + area.height {
            break;
        }
        let selected = if bad {
            state.poe1_map_builder.is_bad(token.id)
        } else {
            state.poe1_map_builder.is_good(token.id)
        };
        let marker = if selected { "[x]" } else { "[ ]" };
        let text = truncate_display(
            &format!("{marker}{}", token.display_text()),
            area.width as usize,
        );
        let style = if selected {
            Style::default()
                .fg(if bad {
                    Color::LightRed
                } else {
                    Color::LightGreen
                })
                .add_modifier(Modifier::BOLD)
        } else if token.scary >= 1000 {
            Style::default().fg(crate::theme::DANGER)
        } else if token.scary >= 500 {
            Style::default().fg(crate::theme::WARN)
        } else {
            Style::default()
        };
        let rect = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
        hits.push(
            rect,
            if bad {
                Action::Poe1ToggleMapBad(token.id)
            } else {
                Action::Poe1ToggleMapGood(token.id)
            },
        );
    }
}
