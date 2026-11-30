use super::super::*;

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
    let wide = inner.width >= 80;
    // From 92 inner columns the map filters split into two labelled columns. This is the layout
    // used by the 116x50 default terminal; 80-91 keeps the single-column wide layout.
    let two_columns = inner.width >= 92;
    let controls_height = if two_columns {
        11
    } else if wide {
        13
    } else {
        18
    };
    // tabs + output + filters + search + list heading + footer + the smallest useful list.
    let minimum_height = 1 + 6 + controls_height + 1 + 1 + 1 + 4;
    if inner.height < minimum_height {
        // Too short for every filter row. Keep the tabs and the generated regex usable (so the
        // user can still copy it) and explain what is missing instead of overlapping sections.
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
            Paragraph::new(
                "The map regex builder needs more vertical space — resize the terminal.",
            )
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(
                chunks[2].x,
                chunks[2].y,
                chunks[2].width,
                chunks[2].height.saturating_sub(1),
            ),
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
    let builder = &state.poe1_map_builder;
    let mut y = controls.y;
    if two_columns {
        render_map_filters_two_columns(state, hits, frame, controls);
    } else if wide {
        render_fields_row(
            state,
            hits,
            frame,
            controls.x,
            y,
            controls.width,
            &[
                ("Quantity", Poe1NumberField::MapQuantity),
                ("Pack size", Poe1NumberField::MapPackSize),
                ("Maps", Poe1NumberField::MapDropChance),
                ("Rarity", Poe1NumberField::MapItemRarity),
            ],
        );
        y += 1;
        render_fields_row(
            state,
            hits,
            frame,
            controls.x,
            y,
            controls.width,
            &[
                ("Currency", Poe1NumberField::MapCurrency),
                ("Threads", Poe1NumberField::MapScarab),
                ("Divination", Poe1NumberField::MapDivination),
            ],
        );
        y += 1;
        render_regex_toggle_row(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            &[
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
                (
                    "Any yield".to_owned(),
                    builder.any_yield,
                    Action::Poe1ToggleMapAnyYield,
                ),
            ],
        );
        y += 1;
        render_fields_row(
            state,
            hits,
            frame,
            controls.x,
            y,
            controls.width,
            &[
                ("Quality", Poe1NumberField::MapQualityRegular),
                ("Pack size", Poe1NumberField::MapQualityPackSize),
                ("Rarity", Poe1NumberField::MapQualityRarity),
            ],
        );
        y += 1;
        render_fields_row(
            state,
            hits,
            frame,
            controls.x,
            y,
            controls.width,
            &[
                ("Currency", Poe1NumberField::MapQualityCurrency),
                ("Divination", Poe1NumberField::MapQualityDivination),
                ("Threads", Poe1NumberField::MapQualityScarab),
            ],
        );
        y += 1;
        render_regex_toggle_row(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            &[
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
            ],
        );
        y += 1;
        render_regex_toggle_row(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            &[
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
            ],
        );
        y += 1;
        render_regex_toggle_row(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            &[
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
            ],
        );
        y += 1;
        render_regex_toggle_row(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            &[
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
            ],
        );
        y += 1;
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
        render_regex_toggle_row(frame, hits, controls.x, y, controls.width, &type_items);
        y += 1;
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
        // Two rows: six include toggles need ~87 columns, which does not fit the 80-column
        // wide threshold. Chunking keeps every control visible at every width.
        for row in include_items.chunks(4) {
            render_regex_toggle_row(frame, hits, controls.x, y, controls.width, row);
            y += 1;
        }
    } else {
        let field_rows: &[&[(&str, Poe1NumberField)]] = &[
            &[
                ("Quantity", Poe1NumberField::MapQuantity),
                ("Pack size", Poe1NumberField::MapPackSize),
            ],
            &[
                ("Maps", Poe1NumberField::MapDropChance),
                ("Rarity", Poe1NumberField::MapItemRarity),
                ("Currency", Poe1NumberField::MapCurrency),
            ],
            &[
                ("Threads", Poe1NumberField::MapScarab),
                ("Divination", Poe1NumberField::MapDivination),
            ],
            &[
                ("Quality", Poe1NumberField::MapQualityRegular),
                ("Pack size", Poe1NumberField::MapQualityPackSize),
            ],
            &[
                ("Rarity", Poe1NumberField::MapQualityRarity),
                ("Currency", Poe1NumberField::MapQualityCurrency),
            ],
            &[
                ("Divination", Poe1NumberField::MapQualityDivination),
                ("Threads", Poe1NumberField::MapQualityScarab),
            ],
        ];
        for row in field_rows {
            render_fields_row(state, hits, frame, controls.x, y, controls.width, row);
            y += 1;
        }
        let toggle_rows: Vec<Vec<(String, bool, Action)>> = vec![
            vec![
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
            ],
            vec![
                (
                    "Any yield".to_owned(),
                    builder.any_yield,
                    Action::Poe1ToggleMapAnyYield,
                ),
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
            ],
            vec![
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
            ],
            vec![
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
            ],
            vec![
                (
                    "Unidentified include".to_owned(),
                    builder.unidentified.include,
                    Action::Poe1ToggleMapUnidentifiedInclude,
                ),
                (
                    "Filter map types".to_owned(),
                    builder.map_types_in_regex,
                    Action::Poe1ToggleMapTypesInRegex,
                ),
            ],
            vec![(
                "Nightmare mods".to_owned(),
                builder.display_nightmare_mods,
                Action::Poe1ToggleMapNightmare,
            )],
        ];
        for row in &toggle_rows {
            render_regex_toggle_row(frame, hits, controls.x, y, controls.width, row);
            y += 1;
        }
        let types: Vec<(String, bool, Action)> = MapType::ALL
            .iter()
            .map(|kind| {
                (
                    kind.label().to_owned(),
                    builder.map_types.state(*kind).enabled,
                    Action::Poe1ToggleMapType(*kind),
                )
            })
            .collect();
        for row in types.chunks(3) {
            render_regex_toggle_row(frame, hits, controls.x, y, controls.width, row);
            y += 1;
        }
        let includes: Vec<(String, bool, Action)> = MapType::ALL
            .iter()
            .map(|kind| {
                (
                    format!("{} inc", kind.label()),
                    builder.map_types.state(*kind).include,
                    Action::Poe1ToggleMapTypeInclude(*kind),
                )
            })
            .collect();
        for row in includes.chunks(2) {
            render_regex_toggle_row(frame, hits, controls.x, y, controls.width, row);
            y += 1;
        }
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

/// Two labelled filter columns for wide popups: Yield and Quality on the left, State and map
/// Types on the right. Used from 100 inner columns upward (the 116x50 default and wider).
fn render_map_filters_two_columns(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    controls: Rect,
) {
    let builder = &state.poe1_map_builder;
    let gap = 3;
    let left_column = controls.width.saturating_sub(gap) / 2;
    let left_x = controls.x + 8;
    let left_width = left_column.saturating_sub(8);
    let right_x = controls.x + left_column + gap;
    let right_controls_x = right_x + 8;
    let right_width = (controls.x + controls.width).saturating_sub(right_controls_x);

    let mut y = controls.y;
    map_group_label(frame, controls.x, y, "Yield");
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[
            ("Quantity", Poe1NumberField::MapQuantity),
            ("Pack size", Poe1NumberField::MapPackSize),
        ],
    );
    y += 1;
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[
            ("Maps", Poe1NumberField::MapDropChance),
            ("Rarity", Poe1NumberField::MapItemRarity),
        ],
    );
    y += 1;
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[
            ("Currency", Poe1NumberField::MapCurrency),
            ("Threads", Poe1NumberField::MapScarab),
        ],
    );
    y += 1;
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[("Divination", Poe1NumberField::MapDivination)],
    );
    y += 1;
    render_regex_toggle_row(
        frame,
        hits,
        controls.x,
        y,
        left_column,
        &[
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
        ],
    );
    y += 1;
    render_regex_toggle_row(
        frame,
        hits,
        controls.x,
        y,
        left_column,
        &[(
            "Any yield".to_owned(),
            builder.any_yield,
            Action::Poe1ToggleMapAnyYield,
        )],
    );
    y += 1;
    map_group_label(frame, controls.x, y, "Quality");
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[
            ("Item quality", Poe1NumberField::MapQualityRegular),
            ("Pack size", Poe1NumberField::MapQualityPackSize),
        ],
    );
    y += 1;
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[
            ("Rarity", Poe1NumberField::MapQualityRarity),
            ("Currency", Poe1NumberField::MapQualityCurrency),
        ],
    );
    y += 1;
    render_fields_row(
        state,
        hits,
        frame,
        left_x,
        y,
        left_width,
        &[
            ("Divination", Poe1NumberField::MapQualityDivination),
            ("Threads", Poe1NumberField::MapQualityScarab),
        ],
    );
    y += 1;
    render_regex_toggle_row(
        frame,
        hits,
        controls.x,
        y,
        left_column,
        &[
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
        ],
    );

    let mut y = controls.y;
    map_group_label(frame, right_x, y, "State");
    render_regex_toggle_row(
        frame,
        hits,
        right_controls_x,
        y,
        right_width,
        &[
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
        ],
    );
    y += 1;
    render_regex_toggle_row(
        frame,
        hits,
        right_controls_x,
        y,
        right_width,
        &[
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
        ],
    );
    y += 1;
    render_regex_toggle_row(
        frame,
        hits,
        right_controls_x,
        y,
        right_width,
        &[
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
        ],
    );
    y += 1;
    map_group_label(frame, right_x, y, "Types");
    render_regex_toggle_row(
        frame,
        hits,
        right_controls_x,
        y,
        right_width,
        &[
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
        ],
    );
    y += 1;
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
    for row in type_items.chunks(4) {
        render_regex_toggle_row(frame, hits, right_controls_x, y, right_width, row);
        y += 1;
    }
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
    for row in include_items.chunks(2) {
        render_regex_toggle_row(frame, hits, right_controls_x, y, right_width, row);
        y += 1;
    }
}

fn map_group_label(frame: &mut Frame<'_>, x: u16, y: u16, text: &str) {
    frame.render_widget(
        Paragraph::new(text).style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 8, 1),
    );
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
