use super::*;

/// Fixed group-selector cell: `[x] 10` is 7 columns plus one gap.
const VENDOR_GROUP_CELL: u16 = 8;
/// Fixed level-field cell: `[10] iLvl min` is 13 columns plus a gap.
const VENDOR_LEVEL_CELL: u16 = 16;

/// The top controls block, including its section heading and the Levels title.
pub(in crate::ui) fn vendor_controls_height(width: u16) -> u16 {
    let level_rows = if width >= 4 * VENDOR_LEVEL_CELL { 1 } else { 2 };
    1 + 1 + 1 + 1 + level_rows
}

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
    let Some(inner) = regex_popup_shell(
        hits,
        frame,
        area,
        "Vendor",
        "Click the regex to copy · / search",
    ) else {
        return;
    };

    let controls_height = vendor_controls_height(inner.width);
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

    // Group selector, condition and level controls.
    let controls = regex_section(frame, chunks[2], "Vendor groups");
    let x = controls.x;
    let mut y = controls.y;
    let width = controls.width;
    let controls_x = x + 8;
    let label_style = Style::default()
        .fg(crate::theme::TITLE)
        .add_modifier(Modifier::BOLD);
    frame.render_widget(
        Paragraph::new("Group").style(label_style),
        Rect::new(x, y, 5, 1),
    );
    let mut gx = controls_x;
    for index in 0..state.vendor_builder.groups.len() {
        let label = regex_toggle_text(
            &(index + 1).to_string(),
            index == state.vendor_builder.selected,
        );
        if gx + VENDOR_GROUP_CELL > x + width {
            break;
        }
        let label_width = display_width(&label) as u16;
        let style = if index == state.vendor_builder.selected {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(crate::theme::MUTED)
        };
        frame.render_widget(
            Paragraph::new(label).style(style),
            Rect::new(gx, y, VENDOR_GROUP_CELL, 1),
        );
        hits.push(
            Rect::new(gx, y, label_width.min(VENDOR_GROUP_CELL), 1),
            Action::VendorSelectGroup(index),
        );
        gx += VENDOR_GROUP_CELL;
    }
    let add = crate::theme::button(frame, controls, gx, y, "[+ Add]");
    hits.push(add, Action::VendorAddGroup);
    let remove = crate::theme::button(frame, controls, add.x + add.width + 1, y, "[- Rm]");
    hits.push(remove, Action::VendorRemoveGroup);
    y += 1;

    frame.render_widget(
        Paragraph::new("Within").style(label_style),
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
    render_regex_toggle_row(
        frame,
        hits,
        controls_x,
        y,
        width.saturating_sub(8),
        &condition_items,
    );
    y += 1;

    regex_group_title(frame, Rect::new(x, y, width, 1), "Levels");
    y += 1;
    render_vendor_levels(state, hits, frame, x, y, width);

    // Condition list: heading, search, then the scrollable rows.
    let list_area = regex_section(frame, chunks[3], "Conditions");
    render_regex_search(
        frame,
        hits,
        Rect::new(list_area.x, list_area.y, list_area.width, 1),
        &state.vendor_search,
        state.vendor_search_focused,
        Action::VendorFocusSearch,
    );
    let body = Rect::new(
        list_area.x,
        list_area.y + 1,
        list_area.width,
        list_area.height.saturating_sub(1),
    );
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
                regex_heading_line(
                    frame,
                    Rect::new(body.x, row_y, body.width, 1),
                    section.label(),
                    Style::default()
                        .fg(vendor_section_colour(*section))
                        .add_modifier(Modifier::BOLD),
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
                            .fg(crate::theme::ACCENT)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(crate::theme::MUTED)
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

fn render_vendor_levels(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    x: u16,
    y: u16,
    width: u16,
) -> u16 {
    let fields = [
        VendorNumberField::ItemLevelMin,
        VendorNumberField::ItemLevelMax,
        VendorNumberField::CharacterLevelMin,
        VendorNumberField::CharacterLevelMax,
    ];
    let columns = if width >= 4 * VENDOR_LEVEL_CELL { 4 } else { 2 };
    for (index, field) in fields.iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let fx = x + column as u16 * VENDOR_LEVEL_CELL;
        let fy = y + row as u16;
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
        let focused = state.vendor_number_focus == Some(*field);
        let boxed = if focused {
            format!("[{:<2}_]", state.vendor_number_input)
        } else if value == 0 {
            "[  ]".to_owned()
        } else {
            format!("[{value:>2}]")
        };
        let text = format!("{boxed} {}", field.label());
        let style = if focused || value > 0 {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(crate::theme::MUTED)
        };
        frame.render_widget(
            Paragraph::new(text).style(style),
            Rect::new(fx, fy, VENDOR_LEVEL_CELL, 1),
        );
        hits.push(Rect::new(fx, fy, 4, 1), Action::VendorFocusLevel(*field));
    }
    fields.len().div_ceil(columns) as u16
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
