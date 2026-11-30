use super::*;

pub(super) fn vendor_section_colour(section: VendorSection) -> Color {
    match section {
        VendorSection::Properties => Color::LightCyan,
        VendorSection::Movement => Color::LightGreen,
        VendorSection::Resistances => Color::LightBlue,
        VendorSection::Modifiers => Color::LightYellow,
        VendorSection::SkillLevels => Color::LightMagenta,
        VendorSection::Attributes => Color::Cyan,
        VendorSection::Rarity => Color::Yellow,
        VendorSection::ItemClass => Color::Gray,
    }
}

pub(super) fn render_vendor(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    hits.push(area, Action::RegexClose);
    let rect = tablets_popup_rect(area);
    hits.push(rect, Action::RegexNoop);
    let inner = crate::theme::Popup::new("Vendor")
        .with_hint("Click the regex to copy · / search")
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

    let wide = inner.width >= 80;
    let controls_height = if wide { 6 } else { 7 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(controls_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);

    // Output.
    let regex = state.vendor_builder.build_regex();
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose at least one vendor condition.",
        Action::VendorClear,
    );

    // Group selector and condition.
    let controls = regex_panel(frame, chunks[2], "Vendor groups");
    let x = controls.x;
    let mut y = controls.y;
    let width = controls.width;
    frame.render_widget(
        Paragraph::new("Group").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 5, 1),
    );
    let mut gx = x + 6;
    for index in 0..state.vendor_builder.groups.len() {
        let label = toggle_text(
            &(index + 1).to_string(),
            index == state.vendor_builder.selected,
        );
        let label_width = display_width(&label) as u16;
        if gx + label_width > x + width {
            break;
        }
        let style = if index == state.vendor_builder.selected {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(crate::theme::MUTED)
        };
        frame.render_widget(
            Paragraph::new(label).style(style),
            Rect::new(gx, y, label_width, 1),
        );
        hits.push(
            Rect::new(gx, y, label_width, 1),
            Action::VendorSelectGroup(index),
        );
        gx += label_width + 1;
    }
    let add = crate::theme::button(frame, controls, gx, y, "[+ Add]");
    hits.push(add, Action::VendorAddGroup);
    let remove = crate::theme::button(frame, controls, add.x + add.width + 1, y, "[- Rm]");
    hits.push(remove, Action::VendorRemoveGroup);
    y += 1;

    frame.render_widget(
        Paragraph::new("Within").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 6, 1),
    );
    let condition_items = vec![
        (
            "OR".to_owned(),
            state.vendor_builder.selected_group().condition == VendorCondition::Or,
            Action::VendorSetCondition(VendorCondition::Or),
        ),
        (
            "AND".to_owned(),
            state.vendor_builder.selected_group().condition == VendorCondition::And,
            Action::VendorSetCondition(VendorCondition::And),
        ),
    ];
    render_toggle_row(
        frame,
        hits,
        x + 7,
        y,
        width.saturating_sub(7),
        &condition_items,
    );
    y += 1;

    if wide {
        let mut fx = x;
        for field in [
            VendorNumberField::ItemLevelMin,
            VendorNumberField::ItemLevelMax,
        ] {
            fx += draw_vendor_level(state, hits, frame, fx, y, field);
        }
        frame.render_widget(
            Paragraph::new("  ").style(Style::default()),
            Rect::new(fx, y, 2, 1),
        );
        fx += 2;
        for field in [
            VendorNumberField::CharacterLevelMin,
            VendorNumberField::CharacterLevelMax,
        ] {
            fx += draw_vendor_level(state, hits, frame, fx, y, field);
        }
    } else {
        let mut fx = x;
        for field in [
            VendorNumberField::ItemLevelMin,
            VendorNumberField::ItemLevelMax,
        ] {
            fx += draw_vendor_level(state, hits, frame, fx, y, field);
        }
        y += 1;
        let mut fx = x;
        for field in [
            VendorNumberField::CharacterLevelMin,
            VendorNumberField::CharacterLevelMax,
        ] {
            fx += draw_vendor_level(state, hits, frame, fx, y, field);
        }
        let _ = fx;
    }

    // Vendor condition search.
    y += 1;
    let search_text = format!(
        "[Search: {} ]",
        if state.vendor_search.is_empty() {
            "…".to_owned()
        } else {
            state.vendor_search.clone()
        }
    );
    let search_text = truncate_display(&search_text, width as usize);
    let search_rect = Rect::new(x, y, display_width(&search_text) as u16, 1);
    let search_style = if state.vendor_search_focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        crate::theme::button_style(false)
    };
    frame.render_widget(Paragraph::new(search_text).style(search_style), search_rect);
    hits.push(search_rect, Action::VendorFocusSearch);

    // Condition list.
    let body = regex_panel(frame, chunks[3], "Conditions");
    hits.push(body, Action::VendorScrollTarget);
    let columns = vendor_columns(body.width);
    let rows = vendor_rows_at(columns, &state.vendor_search);
    let body_height = body.height as usize;
    let scroll = state
        .vendor_scroll
        .min(rows.len().saturating_sub(body_height));
    for (offset, row) in rows.iter().skip(scroll).take(body_height).enumerate() {
        let row_y = body.y + offset as u16;
        match row {
            VendorRow::Section(section) => {
                let text = format!("─ {} ─", section.label());
                frame.render_widget(
                    Paragraph::new(truncate_display(&text, body.width as usize)).style(
                        Style::default()
                            .fg(vendor_section_colour(*section))
                            .add_modifier(Modifier::BOLD),
                    ),
                    Rect::new(body.x, row_y, body.width, 1),
                );
            }
            VendorRow::Toggles(toggles) => {
                let column_width = body.width / columns as u16;
                for (index, toggle) in toggles.iter().enumerate() {
                    let column_x = body.x + index as u16 * column_width;
                    let column_end = if index + 1 == toggles.len() {
                        body.x + body.width
                    } else {
                        column_x + column_width.saturating_sub(1)
                    };
                    let column_w = column_end.saturating_sub(column_x);
                    let selected = toggle.is_set(state.vendor_builder.selected_group());
                    let style = if selected {
                        Style::default()
                            .fg(Color::LightGreen)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Gray)
                    };
                    let marker = if selected { "[x]" } else { "[ ]" };
                    let text = format!("{marker} {}", toggle.label());
                    frame.render_widget(
                        Paragraph::new(truncate_display(&text, column_w as usize)).style(style),
                        Rect::new(column_x, row_y, column_w, 1),
                    );
                    hits.push(
                        Rect::new(column_x, row_y, column_w, 1),
                        Action::VendorToggle(*toggle),
                    );
                }
            }
        }
    }

    let footer = chunks[4];
    let group = state.vendor_builder.selected + 1;
    let groups = state.vendor_builder.groups.len();
    let conditions = state.vendor_builder.active_conditions();
    render_regex_footer(
        state,
        frame,
        footer,
        &format!("Group {group}/{groups} · {conditions} conditions"),
    );
}

pub(super) fn draw_vendor_level(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    x: u16,
    y: u16,
    field: VendorNumberField,
) -> u16 {
    let label = field.label();
    let label_width = display_width(label) as u16 + 1;
    frame.render_widget(
        Paragraph::new(format!("{label} ")).style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, label_width, 1),
    );
    let value = match field {
        VendorNumberField::ItemLevelMin => state.vendor_builder.selected_group().item_level_min,
        VendorNumberField::ItemLevelMax => state.vendor_builder.selected_group().item_level_max,
        VendorNumberField::CharacterLevelMin => {
            state.vendor_builder.selected_group().character_level_min
        }
        VendorNumberField::CharacterLevelMax => {
            state.vendor_builder.selected_group().character_level_max
        }
    };
    let focused = state.vendor_number_focus == Some(field);
    let text = if focused {
        format!("[{:<2}_]", state.vendor_number_input)
    } else if value == 0 {
        "[  ]".to_owned()
    } else {
        format!("[{value:>2}]")
    };
    let style = if focused || value > 0 {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(crate::theme::MUTED)
    };
    frame.render_widget(
        Paragraph::new(text).style(style),
        Rect::new(x + label_width, y, 4, 1),
    );
    hits.push(
        Rect::new(x + label_width, y, 4, 1),
        Action::VendorFocusLevel(field),
    );
    label_width + 5
}

#[derive(Debug, Clone)]
pub(crate) enum VendorRow {
    Section(VendorSection),
    Toggles(Vec<VendorToggle>),
}

pub(crate) fn vendor_rows_at(columns: usize, search: &str) -> Vec<VendorRow> {
    let needle = search.trim().to_lowercase();
    let mut rows = Vec::new();
    for section in VENDOR_SECTIONS {
        let toggles: Vec<VendorToggle> = VendorToggle::ALL
            .iter()
            .filter(|toggle| toggle.section() == section)
            .filter(|toggle| needle.is_empty() || toggle.label().to_lowercase().contains(&needle))
            .copied()
            .collect();
        if toggles.is_empty() {
            continue;
        }
        rows.push(VendorRow::Section(section));
        for chunk in toggles.chunks(columns.max(1)) {
            rows.push(VendorRow::Toggles(chunk.to_vec()));
        }
    }
    rows
}
