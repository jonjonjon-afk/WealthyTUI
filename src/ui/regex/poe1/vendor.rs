use super::super::*;
use super::*;

pub(in crate::ui::regex) fn render_poe1_vendor(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    crate::poe1_socket_icons::preload(icons);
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

    let body = regex_section(frame, chunks[2], "Vendor conditions");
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
                        icons,
                        Rect::new(x, y, col_width, 1),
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
        &format!("{selected} conditions selected"),
    );
}
