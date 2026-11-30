use super::*;

pub(super) fn vendor_section_glyph(section: &str) -> &'static str {
    match section {
        "3-link colours" | "2-link colours" | "Any coloured links" | "Any links" => "≡",
        "Specific colours" => "◉",
        _ => "",
    }
}

/// Any-link toggles are clearer as a socket chain than as a long label.
pub(super) fn vendor_icon_replaces_label(toggle: Poe1VendorToggle) -> bool {
    matches!(
        toggle,
        Poe1VendorToggle::AnyTwoColorLink
            | Poe1VendorToggle::AnyThreeColorLink
            | Poe1VendorToggle::AnyFourColorLink
            | Poe1VendorToggle::AnyFiveColorLink
            | Poe1VendorToggle::AnySixColorLink
            | Poe1VendorToggle::AnyTwoLink
            | Poe1VendorToggle::AnyThreeLink
            | Poe1VendorToggle::AnyFourLink
            | Poe1VendorToggle::AnyFiveLink
            | Poe1VendorToggle::AnySixLink
    )
}

pub(super) fn vendor_short_label(toggle: Poe1VendorToggle) -> Option<&'static str> {
    match toggle {
        Poe1VendorToggle::AnyTwoColorLink => Some("2C"),
        Poe1VendorToggle::AnyThreeColorLink => Some("3C"),
        Poe1VendorToggle::AnyFourColorLink => Some("4C"),
        Poe1VendorToggle::AnyFiveColorLink => Some("5C"),
        Poe1VendorToggle::AnySixColorLink => Some("6C"),
        Poe1VendorToggle::AnyTwoLink => Some("2L"),
        Poe1VendorToggle::AnyThreeLink => Some("3L"),
        Poe1VendorToggle::AnyFourLink => Some("4L"),
        Poe1VendorToggle::AnyFiveLink => Some("5L"),
        Poe1VendorToggle::AnySixLink => Some("6L"),
        _ => None,
    }
}

pub(super) fn socket_span(glyph: &'static str, colour: Color, bold: bool) -> Span<'static> {
    let style = if bold {
        Style::default().fg(colour).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(colour)
    };
    Span::styled(glyph, style)
}

pub(super) fn link_span() -> Span<'static> {
    Span::styled("─", Style::default().fg(Color::DarkGray))
}

pub(super) fn vendor_socket_chain(
    count: usize,
    coloured: bool,
    sockets_only: bool,
) -> Vec<Span<'static>> {
    const COLOURS: [Color; 3] = [Color::LightRed, Color::LightGreen, Color::LightBlue];
    let mut spans = Vec::new();
    for index in 0..count {
        if index > 0 {
            if sockets_only {
                spans.push(Span::raw(" "));
            } else {
                spans.push(link_span());
            }
        }
        let colour = if coloured {
            COLOURS[index % COLOURS.len()]
        } else {
            Color::Gray
        };
        spans.push(socket_span("●", colour, false));
    }
    spans.push(Span::raw(" "));
    spans
}

/// A compact coloured socket chain for the vendor controls. The site uses PNG sockets; the TUI
/// keeps the same information in text so it works with `--no-icons` and without vendoring assets.
pub(super) fn vendor_icon_spans(toggle: Poe1VendorToggle) -> Vec<Span<'static>> {
    let label = toggle.label();
    let is_pattern = label
        .chars()
        .all(|character| matches!(character, 'r' | 'g' | 'b' | '-' | '*'));
    if is_pattern {
        let mut spans = Vec::new();
        for character in label.chars() {
            match character {
                'r' => spans.push(socket_span("●", Color::LightRed, false)),
                'g' => spans.push(socket_span("●", Color::LightGreen, false)),
                'b' => spans.push(socket_span("●", Color::LightBlue, false)),
                '*' => spans.push(socket_span("○", Color::Gray, false)),
                '-' => spans.push(link_span()),
                _ => {}
            }
        }
        spans.push(Span::raw(" "));
        return spans;
    }
    match toggle {
        Poe1VendorToggle::AnyTwoColorLink => vendor_socket_chain(2, true, false),
        Poe1VendorToggle::AnyThreeColorLink => vendor_socket_chain(3, true, false),
        Poe1VendorToggle::AnyFourColorLink => vendor_socket_chain(4, true, false),
        Poe1VendorToggle::AnyFiveColorLink => vendor_socket_chain(5, true, false),
        Poe1VendorToggle::AnySixColorLink => vendor_socket_chain(6, true, false),
        Poe1VendorToggle::AnyTwoLink => vendor_socket_chain(2, false, false),
        Poe1VendorToggle::AnyThreeLink => vendor_socket_chain(3, false, false),
        Poe1VendorToggle::AnyFourLink => vendor_socket_chain(4, false, false),
        Poe1VendorToggle::AnyFiveLink => vendor_socket_chain(5, false, false),
        Poe1VendorToggle::AnySixLink => vendor_socket_chain(6, false, false),
        Poe1VendorToggle::AnySixSocket => vendor_socket_chain(6, false, true),
        Poe1VendorToggle::SpecLink => vec![socket_span("◉", Color::Magenta, false), Span::raw(" ")],
        _ => Vec::new(),
    }
}

pub(super) fn render_vendor_toggle(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    x: u16,
    y: u16,
    width: u16,
    toggle: Poe1VendorToggle,
    selected: bool,
) {
    let base = if selected {
        Style::default()
            .fg(Color::LightGreen)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let mut spans = vec![Span::styled(if selected { "[x] " } else { "[ ] " }, base)];
    spans.extend(vendor_icon_spans(toggle));
    if let Some(short) = vendor_short_label(toggle) {
        spans.push(Span::styled(short, base));
    } else if !vendor_icon_replaces_label(toggle) {
        spans.push(Span::styled(toggle.label(), base));
    }
    let rect = Rect::new(x, y, width, 1);
    frame.render_widget(Paragraph::new(Line::from(spans)), rect);
    hits.push(rect, Action::Poe1ToggleVendor(toggle));
}

pub(super) fn render_poe1_vendor(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let Some(inner) = regex_popup_shell(
        hits,
        frame,
        area,
        "Vendor",
        "Click a condition to toggle it · wheel scrolls the columns",
    ) else {
        return;
    };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Min(6),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.poe1_vendor_builder.build_regex();
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose at least one vendor condition.",
        Action::Poe1Clear,
    );

    let body = regex_panel(frame, chunks[2], "Vendor conditions");
    hits.push(body, Action::Poe1VendorScrollTarget);
    let columns = if inner.width >= 80 {
        3
    } else if inner.width >= 50 {
        2
    } else {
        1
    };
    let gap = 2;
    let col_width = body.width.saturating_sub(gap * (columns - 1) as u16) / columns as u16;
    let visible = usize::from(body.height);
    let scroll = state.poe1_vendor_scroll;
    for (column_index, column) in POE1_VENDOR_COLUMNS.iter().take(columns).enumerate() {
        let x = body.x + column_index as u16 * (col_width + gap);
        for row in 0..visible {
            let index = scroll + row;
            let Some(entry) = column.get(index) else {
                break;
            };
            let y = body.y + row as u16;
            match entry {
                Poe1VendorEntry::Header(label) => {
                    let mut spans = Vec::new();
                    let glyph = vendor_section_glyph(label);
                    if !glyph.is_empty() {
                        spans.push(Span::styled(
                            glyph,
                            Style::default()
                                .fg(crate::theme::ACCENT)
                                .add_modifier(Modifier::BOLD),
                        ));
                        spans.push(Span::raw(" "));
                    }
                    spans.push(Span::styled(
                        label.to_owned(),
                        Style::default()
                            .fg(crate::theme::MUTED)
                            .add_modifier(Modifier::BOLD),
                    ));
                    frame.render_widget(
                        Paragraph::new(Line::from(spans)),
                        Rect::new(x, y, col_width, 1),
                    );
                }
                Poe1VendorEntry::Toggle(toggle) => {
                    render_vendor_toggle(
                        frame,
                        hits,
                        x,
                        y,
                        col_width,
                        *toggle,
                        state.poe1_vendor_builder.is_set(*toggle),
                    );
                }
            }
        }
    }

    // Bottom controls: Clear and the specific-link colour counts.
    let controls = chunks[3];
    let fields_x = controls.x;
    if state.poe1_vendor_builder.colors.spec_link {
        render_fields_row(
            state,
            hits,
            frame,
            fields_x,
            controls.y,
            controls.width.saturating_sub(10),
            &[
                ("r", Poe1NumberField::VendorSpecRed),
                ("g", Poe1NumberField::VendorSpecGreen),
                ("b", Poe1NumberField::VendorSpecBlue),
            ],
        );
    } else {
        frame.render_widget(
            Paragraph::new("Enable 'Specific socket colours' to set r/g/b counts")
                .style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(fields_x, controls.y, controls.width.saturating_sub(10), 1),
        );
    }

    let selected = Poe1VendorToggle::ALL
        .iter()
        .filter(|toggle| state.poe1_vendor_builder.is_set(**toggle))
        .count();
    render_regex_footer(
        state,
        frame,
        chunks[4],
        &format!("{selected} conditions selected · wheel scrolls the columns"),
    );
}

pub(super) fn render_poe1_gems(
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

pub(super) fn render_poe1_maps(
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
    let controls_height = if wide { 11 } else { 24 };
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

    let controls = regex_panel(frame, chunks[2], "Map filters");
    let builder = &state.poe1_map_builder;
    let mut y = controls.y;
    if wide {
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
        render_toggle_row(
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
        render_toggle_row(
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
        render_toggle_row(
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
        render_toggle_row(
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
        render_toggle_row(frame, hits, controls.x, y, controls.width, &type_items);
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
        render_toggle_row(frame, hits, controls.x, y, controls.width, &include_items);
    } else {
        let field_rows: &[&[(&str, Poe1NumberField)]] = &[
            &[
                ("Quantity", Poe1NumberField::MapQuantity),
                ("Pack size", Poe1NumberField::MapPackSize),
            ],
            &[
                ("Maps", Poe1NumberField::MapDropChance),
                ("Rarity", Poe1NumberField::MapItemRarity),
            ],
            &[
                ("Currency", Poe1NumberField::MapCurrency),
                ("Threads", Poe1NumberField::MapScarab),
            ],
            &[("Divination", Poe1NumberField::MapDivination)],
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
            vec![(
                "Optimize quantity".to_owned(),
                builder.optimize_quantity,
                Action::Poe1ToggleMapOptimizeQuantity,
            )],
            vec![(
                "Optimize pack size".to_owned(),
                builder.optimize_pack_size,
                Action::Poe1ToggleMapOptimizePackSize,
            )],
            vec![(
                "Any yield".to_owned(),
                builder.any_yield,
                Action::Poe1ToggleMapAnyYield,
            )],
            vec![(
                "Optimize quality".to_owned(),
                builder.optimize_quality,
                Action::Poe1ToggleMapOptimizeQuality,
            )],
            vec![(
                "Any quality".to_owned(),
                builder.any_quality,
                Action::Poe1ToggleMapAnyQuality,
            )],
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
            ],
            vec![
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
            vec![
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
            vec![(
                "Unidentified include".to_owned(),
                builder.unidentified.include,
                Action::Poe1ToggleMapUnidentifiedInclude,
            )],
            vec![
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
        ];
        for row in &toggle_rows {
            render_toggle_row(frame, hits, controls.x, y, controls.width, row);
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
            render_toggle_row(frame, hits, controls.x, y, controls.width, row);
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
            render_toggle_row(frame, hits, controls.x, y, controls.width, row);
            y += 1;
        }
    }

    // Search.
    let search = chunks[3];
    let search_style = if state.poe1_maps_search_focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(crate::theme::MUTED)
    };
    let search_text = if state.poe1_maps_search.is_empty() {
        "Search map mods… (/)".to_owned()
    } else {
        format!("Search: {}", state.poe1_maps_search)
    };
    frame.render_widget(
        Paragraph::new(search_text).style(search_style),
        Rect::new(search.x, search.y, search.width, 1),
    );
    hits.push(search, Action::Poe1FocusMapsSearch);

    // Two mod columns.
    let list = regex_panel(frame, chunks[4], "Map modifiers");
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
            "{} bad · {} good selected · {} mods · wheel scrolls each column",
            state.poe1_map_builder.bad_ids.len(),
            state.poe1_map_builder.good_ids.len(),
            catalog.tokens.len()
        ),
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
