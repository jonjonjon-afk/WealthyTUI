use super::*;

pub(super) mod poe1;
pub(super) mod tablets;
pub(super) mod vendor;
pub(super) mod waystones;

use self::poe1::gems::render_poe1_gems;
use self::poe1::maps::render_poe1_maps;
use self::poe1::vendor::render_poe1_vendor;
use self::tablets::render_tablets;
use self::vendor::render_vendor;
use self::waystones::render_waystones;

pub(super) fn render_regex(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    match state.regex_mode {
        RegexMode::Tablets => render_tablets(state, hits, frame, area),
        RegexMode::Waystones => render_waystones(state, hits, frame, area),
        RegexMode::Vendor => render_vendor(state, hits, frame, area),
        RegexMode::Poe1Vendor => render_poe1_vendor(state, hits, frame, area),
        RegexMode::Poe1Gems => render_poe1_gems(state, hits, icons, frame, area),
        RegexMode::Poe1MapMods => render_poe1_maps(state, hits, frame, area),
    }
}

pub(super) fn render_regex_tabs(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let mut x = area.x;
    for mode in RegexMode::for_game(state.game).iter().copied() {
        let label = toggle_text(mode.label(), state.regex_mode == mode);
        let width = display_width(&label) as u16;
        if x + width > area.x + area.width {
            break;
        }
        let style = if state.regex_mode == mode {
            Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        frame.render_widget(
            Paragraph::new(label).style(style),
            Rect::new(x, area.y, width, 1),
        );
        hits.push(Rect::new(x, area.y, width, 1), Action::SetRegexMode(mode));
        x += width + 1;
    }
    let narrow = area.width < 60;
    let refresh_label = if state.regex_mode.needs_data() {
        Some(if narrow {
            "[⟳]"
        } else if state.tablet_loading {
            "[Refreshing]"
        } else {
            "[Refresh]"
        })
    } else {
        None
    };
    let refresh_width = refresh_label
        .map(|label| display_width(label) as u16)
        .unwrap_or(0);
    let saved_label = if state.saved_regex_open {
        "[Saved*]"
    } else {
        "[Saved]"
    };
    let saved_width = display_width(saved_label) as u16;
    let saved_limit = area
        .x
        .saturating_add(area.width.saturating_sub(refresh_width + 1));
    if x + saved_width <= saved_limit {
        let style = if state.saved_regex_open {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        frame.render_widget(
            Paragraph::new(saved_label).style(style),
            Rect::new(x, area.y, saved_width, 1),
        );
        hits.push(
            Rect::new(x, area.y, saved_width, 1),
            Action::ToggleSavedRegex,
        );
    }
    if let Some(label) = refresh_label {
        let width = display_width(label) as u16;
        if area.width > width {
            let rect = crate::theme::button(
                frame,
                area,
                area.x + area.width.saturating_sub(width),
                area.y,
                label,
            );
            hits.push(rect, Action::RegexRefresh);
        }
    }
}

pub(super) fn render_regex_footer(
    state: &AppState,
    frame: &mut Frame<'_>,
    area: Rect,
    counts: &str,
) {
    let mut spans = Vec::new();
    if let Some(chars) = state.regex_copy_flash() {
        spans.push(Span::styled(
            format!("✓ Copied {chars} chars"),
            Style::default()
                .fg(Color::LightGreen)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            " · ",
            Style::default().fg(crate::theme::MUTED),
        ));
    }
    spans.push(Span::styled(
        counts.to_owned(),
        Style::default().fg(crate::theme::MUTED),
    ));
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, area.width.saturating_sub(8), 1),
    );
}

pub(super) fn render_saved_regex(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside closes the saved list without closing the regex builder.
    hits.push(area, Action::SavedRegexClose);
    let rect = saved_regex_popup_rect(area, state.saved_regexes.len());
    hits.push(rect, Action::RegexNoop);
    let game = if state.game == Game::Poe1 {
        "PoE 1"
    } else {
        "PoE 2"
    };
    let title = format!("Saved regexes · {game}");
    let inner = crate::theme::Popup::new(title)
        .with_hint("Enter copies · Delete removes · Esc closes")
        .draw(frame, rect);
    if inner.width < 20 || inner.height < 5 {
        return;
    }
    let bottom_y = inner.y + inner.height - 1;

    if let Some(error) = &state.saved_regex_error {
        frame.render_widget(
            Paragraph::new(error.as_str())
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(crate::theme::DANGER)),
            Rect::new(
                inner.x,
                inner.y,
                inner.width,
                inner.height.saturating_sub(1),
            ),
        );
        let retry = crate::theme::button(frame, inner, inner.x, bottom_y, "[Retry]");
        hits.push(retry, Action::SavedRegexRetry);
        let close = crate::theme::button(
            frame,
            inner,
            inner.x + inner.width.saturating_sub(7),
            bottom_y,
            "[Close]",
        );
        hits.push(close, Action::SavedRegexClose);
        return;
    }

    let list_height = inner
        .height
        .saturating_sub(1)
        .min(crate::app::SAVED_REGEX_VISIBLE_ROWS as u16);
    let list = Rect::new(inner.x, inner.y, inner.width, list_height);
    hits.push(list, Action::SavedRegexScrollTarget);
    if state.saved_regexes.is_empty() {
        let message = if state.saved_regex_loading {
            "Loading saved regexes…"
        } else {
            "No saved regexes for this game yet."
        };
        frame.render_widget(
            Paragraph::new(message).style(Style::default().fg(crate::theme::MUTED)),
            list,
        );
    } else {
        let rows = usize::from(list_height);
        for (offset, saved) in state
            .saved_regexes
            .iter()
            .skip(state.saved_regex_scroll)
            .take(rows)
            .enumerate()
        {
            let index = state.saved_regex_scroll + offset;
            let y = list.y + offset as u16;
            let selected = index == state.saved_regex_cursor;
            let marker = if selected { "▸ " } else { "  " };
            let copy_label = "[Copy]";
            let delete_label = "[Del]";
            let buttons_width = 6 + 1 + 5;
            let name_width = inner.width.saturating_sub(2 + buttons_width + 1) as usize;
            let name = truncate_display(&saved.name, name_width);
            let style = if selected {
                Style::default()
                    .fg(crate::theme::ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let row = Rect::new(inner.x, y, inner.width, 1);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(marker, style),
                    Span::styled(name, style),
                ])),
                row,
            );
            hits.push(row, Action::SavedRegexSelect(index));

            let copy_x = inner.x + inner.width.saturating_sub(12);
            let copy = crate::theme::button(frame, inner, copy_x, y, copy_label);
            hits.push(copy, Action::SavedRegexCopyRow(saved.id));
            let delete_x = inner.x + inner.width.saturating_sub(5);
            let delete = crate::theme::button(frame, inner, delete_x, y, delete_label);
            hits.push(delete, Action::SavedRegexDeleteRow(saved.id));
        }
    }

    if state.saved_regex_naming {
        let input_width = inner.width.saturating_sub(20).max(4);
        frame.render_widget(
            Paragraph::new(format!(
                "Name: [{}]",
                truncate_display(&state.saved_regex_name_input, input_width as usize)
            ))
            .style(
                Style::default()
                    .fg(crate::theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ),
            Rect::new(inner.x, bottom_y, input_width.saturating_add(7), 1),
        );
        let save = crate::theme::button(
            frame,
            inner,
            inner.x + inner.width.saturating_sub(15),
            bottom_y,
            "[Save]",
        );
        hits.push(save, Action::SavedRegexNameCommit);
        let cancel = crate::theme::button(
            frame,
            inner,
            inner.x + inner.width.saturating_sub(8),
            bottom_y,
            "[Cancel]",
        );
        hits.push(cancel, Action::SavedRegexNameCancel);
    } else {
        let save = crate::theme::button(frame, inner, inner.x, bottom_y, "[Save current]");
        hits.push(save, Action::SavedRegexBeginSave);
        let close = crate::theme::button(
            frame,
            inner,
            inner.x + inner.width.saturating_sub(7),
            bottom_y,
            "[Close]",
        );
        hits.push(close, Action::SavedRegexClose);
    }
}

/// A shared shell for the PoE 1 pages: background close, popup, hint and Close button.
pub(super) fn regex_popup_shell(
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    hint: &'static str,
) -> Option<Rect> {
    hits.push(area, Action::RegexClose);
    let rect = tablets_popup_rect(area);
    hits.push(rect, Action::RegexNoop);
    let inner = crate::theme::Popup::new(title.to_owned())
        .with_hint(hint)
        .draw(frame, rect);
    if inner.width < 20 || inner.height < 8 {
        return None;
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
    Some(inner)
}

/// The output row shared by the PoE 1 pages.
/// A bordered section inside the regex popup, matching the main window's panel language.
pub(super) fn regex_panel(frame: &mut Frame<'_>, area: Rect, title: &str) -> Rect {
    let block = Block::bordered()
        .title(format!(" {title} "))
        .border_style(Style::default().fg(Color::DarkGray))
        .title_style(
            Style::default()
                .fg(crate::theme::MUTED)
                .add_modifier(Modifier::BOLD),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

pub(super) fn render_regex_output(
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
    regex: &str,
    empty_hint: &str,
    clear: Action,
) {
    let inner = regex_panel(frame, area, "Regex");
    if inner.width < 12 || inner.height < 2 {
        return;
    }
    let length = regex.chars().count();
    let length_style = if length > MAX_REGEX_LEN {
        Style::default()
            .fg(crate::theme::DANGER)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::LightGreen)
            .add_modifier(Modifier::BOLD)
    };
    frame.render_widget(
        Paragraph::new(format!("{length}/{MAX_REGEX_LEN}")).style(length_style),
        Rect::new(inner.x, inner.y, 10, 1),
    );
    let copy = crate::theme::button(
        frame,
        inner,
        inner.x + inner.width.saturating_sub(6),
        inner.y,
        "[Copy]",
    );
    hits.push(copy, Action::RegexCopy);
    // Reserve the right eight columns for the Clear button below Copy.
    let regex_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width.saturating_sub(8),
        inner.height.saturating_sub(1),
    );
    let regex_style = if regex.is_empty() {
        Style::default().fg(crate::theme::MUTED)
    } else if length > MAX_REGEX_LEN {
        Style::default()
            .fg(crate::theme::DANGER)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::LightGreen)
            .add_modifier(Modifier::BOLD)
    };
    frame.render_widget(
        Paragraph::new(if regex.is_empty() { empty_hint } else { regex })
            .wrap(Wrap { trim: false })
            .style(regex_style),
        regex_area,
    );
    hits.push(regex_area, Action::RegexCopy);
    if inner.width >= 8 && inner.height >= 2 {
        let clear_rect = crate::theme::button(
            frame,
            inner,
            inner.x + inner.width.saturating_sub(7),
            inner.y + 1,
            "[Clear]",
        );
        hits.push(clear_rect, clear);
    }
}

/// Draw a clickable `Label [value]` numeric field. Returns the width used.
pub(super) fn render_number_field(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    x: u16,
    y: u16,
    label: &str,
    field: Poe1NumberField,
) -> u16 {
    let focused = state.poe1_number_focus == Some(field);
    let value = if focused {
        state.poe1_number_input.clone()
    } else {
        state.poe1_number_text(field)
    };
    let shown = if value.is_empty() {
        " ".to_owned()
    } else {
        value
    };
    let text = format!("{label} [{shown}]");
    let width = display_width(&text) as u16;
    let style = if focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::Gray)
            .add_modifier(Modifier::BOLD)
    };
    frame.render_widget(
        Paragraph::new(Span::styled(text, style)),
        Rect::new(x, y, width, 1),
    );
    hits.push(Rect::new(x, y, width, 1), Action::Poe1FocusNumber(field));
    width
}

pub(super) fn render_fields_row(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    x: u16,
    y: u16,
    width: u16,
    fields: &[(&str, Poe1NumberField)],
) -> u16 {
    let mut cursor = x;
    for (label, field) in fields {
        if cursor >= x.saturating_add(width) {
            break;
        }
        let used = render_number_field(state, hits, frame, cursor, y, label, *field);
        cursor = cursor.saturating_add(used).saturating_add(2);
    }
    cursor
}
