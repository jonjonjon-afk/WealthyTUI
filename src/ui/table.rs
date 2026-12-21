use super::*;

/// Show the total value of the tab chip under the mouse. Drawn last so it sits above the tabs and
/// their neighbours, and hidden while any popup or error overlay is open.
pub(super) fn render_chip_tooltip(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    if state.filters_open
        || state.settings_open
        || state.public_config_open
        || state.tracker_open
        || state.league_picker_open
        || state.regex_open
        || state.price_history.is_some()
        || state.status_error.is_some()
    {
        return;
    }
    let Some(hovered) = state.hovered_chip.as_ref() else {
        return;
    };
    let Some((anchor, _)) = hits
        .iter()
        .find(|(_, action)| matches!(action, Action::HoverChip(Some(chip)) if chip == hovered))
    else {
        return;
    };
    let total = chip_total_chaos(state, hovered.tab.as_deref());
    let text = money::format_value(total, state.view_rate());
    let text = truncate_display(&text, area.width.saturating_sub(2) as usize);
    let width = (display_width(&text) + 2) as u16;
    if width > area.width {
        return;
    }
    let rect = tooltip_rect(*anchor, width, area);
    hits.push(rect, Action::HoverChip(Some(hovered.clone())));
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(format!(" {text} ")).style(
            Style::default()
                .bg(Color::Rgb(64, 64, 64))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        rect,
    );
}

/// Total chaos value of one tab, or all tabs when `tab` is `None`.
pub(super) fn chip_total_chaos(state: &AppState, tab: Option<&str>) -> f64 {
    state
        .view_items()
        .iter()
        .filter(|item| tab.is_none_or(|tab| item.tab == tab))
        .map(|item| item.total_chaos())
        .sum()
}

/// One-line tooltip just below the icon, flipped above at the bottom edge and clamped on the right.
pub(super) fn tooltip_rect(anchor: Rect, width: u16, area: Rect) -> Rect {
    let right = area.x.saturating_add(area.width);
    let x = anchor.x.min(right.saturating_sub(width));
    let below = anchor.y.saturating_add(anchor.height);
    let y = if below < area.y.saturating_add(area.height) {
        below
    } else {
        anchor.y.saturating_sub(1)
    };
    Rect::new(x, y, width, 1)
}

pub(super) struct Chip {
    label: String,
    selected: bool,
    colour: Option<Color>,
    action: Action,
    /// True when this tab is in the tracked set (drawn underlined).
    tracked: bool,
}

pub(super) fn chip(label: String, selected: bool, colour: Option<Color>, action: Action) -> Chip {
    Chip {
        label,
        selected,
        colour,
        action,
        tracked: false,
    }
}

/// The chips in draw order. One source for `chip_rows` and `render_tabs` so hit rects line up.
pub(super) fn chip_list(state: &AppState) -> Vec<Chip> {
    let mut chips = vec![chip(
        "All".to_owned(),
        state.selected_tab.is_none(),
        None,
        Action::SelectTab(None),
    )];
    for tab in state.tabs() {
        let mut entry = chip(
            if tab.stale {
                format!("{}*", tab.name)
            } else {
                tab.name.clone()
            },
            state.selected_tab.as_deref() == Some(tab.name.as_str()),
            tab.colour.as_deref().and_then(parse_colour),
            Action::SelectTab(Some(tab.name.clone())),
        );
        entry.tracked = state.tracker.is_tracked(&tab.id);
        chips.push(entry);
    }
    chips
}

pub(super) fn chip_rows(state: &AppState, width: usize) -> Vec<Vec<(usize, u16)>> {
    let chips = chip_list(state);

    let mut rows: Vec<Vec<(usize, u16)>> = Vec::new();
    let mut row: Vec<(usize, u16)> = Vec::new();
    let mut used = 0usize;
    for (index, chip) in chips.iter().enumerate() {
        // A tab name can be longer than the whole terminal; never register an oversized rect.
        let label = truncate_display(&chip_label(chip), width.saturating_sub(2).max(1));
        let chip_width = display_width(&label) + 2;
        if used + chip_width > width && !row.is_empty() {
            rows.push(row);
            row = Vec::new();
            used = 0;
        }
        row.push((index, chip_width as u16));
        used += chip_width + 1;
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

pub(super) fn chip_label(chip: &Chip) -> String {
    if chip.selected {
        format!("▸{}", chip.label)
    } else {
        format!(" {} ", chip.label)
    }
}

pub(super) fn render_tabs(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
    rows: &[Vec<(usize, u16)>],
) {
    // Same chip order as `chip_rows`, from the same source.
    let chips = chip_list(state);

    for (row_index, row) in rows.iter().enumerate() {
        let y = area.y + row_index as u16;
        if y >= area.y + area.height {
            break;
        }
        let mut x = area.x;
        for (chip_index, chip_width) in row {
            let Some(chip) = chips.get(*chip_index) else {
                continue;
            };
            let label = truncate_display(
                &chip_label(chip),
                area.width.saturating_sub(2).max(1) as usize,
            );
            let mut style = Style::default();
            if let Some(colour) = chip.colour {
                style = style.bg(colour).fg(contrast_colour(colour));
            }
            // Every chip is clickable, so every chip is bold; the selection marker and the
            // tracked underline still carry the state without colour.
            style = style.add_modifier(Modifier::BOLD);
            if chip.tracked {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            let text = pad_display(&label, *chip_width as usize);
            frame.render_widget(
                Paragraph::new(Span::styled(text, style)),
                Rect::new(x, y, *chip_width, 1),
            );
            // A chip only changes the table filter. Tracking is changed in the tracker popup and
            // saved there; a chip click must never trigger a sync.
            let rect = Rect::new(x, y, *chip_width, 1);
            hits.push(rect, chip.action.clone());
            let tab = match &chip.action {
                Action::SelectTab(tab) => tab.clone(),
                _ => None,
            };
            hits.push(rect, Action::HoverChip(Some(crate::app::ChipHover { tab })));
            x += chip_width + 1;
        }
    }

    // View toggle on the last chip row.
    let toggle_y = area.y + rows.len() as u16;
    if toggle_y < area.y + area.height {
        let toggles = vec![
            (
                ViewMode::Tabs.label().to_owned(),
                state.view == ViewMode::Tabs,
                Action::SetView(ViewMode::Tabs),
            ),
            (
                ViewMode::Snapshots.label().to_owned(),
                state.view == ViewMode::Snapshots,
                Action::SetView(ViewMode::Snapshots),
            ),
        ];
        render_toggle_row(frame, hits, area.x, toggle_y, area.width, &toggles);

        let games = vec![
            (
                "PoE1".to_owned(),
                state.game == Game::Poe1,
                Action::SetGame(Game::Poe1),
            ),
            (
                "PoE2".to_owned(),
                state.game == Game::Poe2,
                Action::SetGame(Game::Poe2),
            ),
        ];
        let width = toggle_row_width(&games) as u16;
        if width > 0 && width <= area.width {
            let game_x = area.x + area.width - width;
            let _ = render_toggle_row(frame, hits, game_x, toggle_y, width, &games);
        }
    }
}

pub(super) fn render_toolbar(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    if area.height == 0 {
        return;
    }
    let wide = area.width >= 70;
    let search_width = if wide {
        26.min(area.width / 3)
    } else {
        // Leave room for [Filters] and [Threshold] on the same row.
        area.width.saturating_sub(23)
    };
    let mut x = area.x;
    let search = format!(
        "[{}/ {} ]",
        if state.search_focused { "▸" } else { " " },
        if state.search.is_empty() {
            "Search…"
        } else {
            &state.search
        }
    );
    let search = truncate_display(&search, search_width as usize);
    let search_rect = Rect::new(x, area.y, display_width(&search) as u16, 1);
    frame.render_widget(
        Paragraph::new(search).style(
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        search_rect,
    );
    hits.push(search_rect, Action::FocusSearch);
    x += search_rect.width + 1;

    let filters = if state.filters.is_active() {
        "[Filters*]"
    } else {
        "[Filters]"
    };
    let filters_rect = Rect::new(x, area.y, display_width(filters) as u16, 1);
    frame.render_widget(
        Paragraph::new(filters).style(crate::theme::button_style(false)),
        filters_rect,
    );
    hits.push(filters_rect, Action::ToggleFilters);
    x += filters_rect.width + 1;

    let threshold = if state.settings_open {
        "[Threshold*]"
    } else {
        "[Threshold]"
    };
    let threshold_rect = Rect::new(x, area.y, display_width(threshold) as u16, 1);
    frame.render_widget(
        Paragraph::new(threshold).style(crate::theme::button_style(false)),
        threshold_rect,
    );
    hits.push(threshold_rect, Action::ToggleSettings);
    x += threshold_rect.width + 1;

    let mut next_x = x;
    let mut next_y = area.y;
    if state.source == "public" {
        let label = if state.public_config_open {
            "[Public*]"
        } else {
            "[Public]"
        };
        let width = display_width(label) as u16;
        let (public_x, public_y) = if next_x + width <= area.x + area.width {
            (next_x, next_y)
        } else if next_y == area.y && area.height > 1 {
            (area.x, area.y + 1)
        } else {
            (area.x, next_y)
        };
        if public_y < area.y + area.height && public_x + width <= area.x + area.width {
            let rect = Rect::new(public_x, public_y, width, 1);
            frame.render_widget(
                Paragraph::new(label).style(crate::theme::button_style(false)),
                rect,
            );
            hits.push(rect, Action::TogglePublicConfig);
            next_x = public_x + width + 1;
            next_y = public_y;
        }
    }

    // Tracking entry point lives in the toolbar, next to Threshold.
    let track = format!(
        "[Track {}/{}]",
        state.tracker.tracked_count(),
        crate::store::MAX_TRACKED_TABS
    );
    let track_width = display_width(&track) as u16;
    let (track_x, track_y) = if next_x + track_width <= area.x + area.width {
        (next_x, next_y)
    } else if next_y == area.y && area.height > 1 {
        (area.x, area.y + 1)
    } else {
        (area.x, next_y)
    };
    if track_y < area.y + area.height && track_x + track_width <= area.x + area.width {
        let track_rect = Rect::new(track_x, track_y, track_width, 1);
        frame.render_widget(
            Paragraph::new(track).style(crate::theme::button_style(false)),
            track_rect,
        );
        hits.push(track_rect, Action::ToggleTabTracker);
    }

    // Regex builder for the active game. It follows Track and wraps to the second toolbar row
    // when needed.
    let mut next_x = track_x + track_width + 1;
    let mut next_y = track_y;
    {
        let label = if state.regex_open {
            "[Regex*]"
        } else {
            "[Regex]"
        };
        let width = display_width(label) as u16;
        let (regex_x, regex_y) = if next_x + width <= area.x + area.width {
            (next_x, next_y)
        } else if next_y == area.y && area.height > 1 {
            (area.x, area.y + 1)
        } else {
            (area.x, next_y)
        };
        if regex_y < area.y + area.height && regex_x + width <= area.x + area.width {
            let rect = Rect::new(regex_x, regex_y, width, 1);
            frame.render_widget(
                Paragraph::new(label).style(crate::theme::button_style(false)),
                rect,
            );
            hits.push(rect, Action::ToggleRegex);
            next_x = regex_x + width + 1;
            next_y = regex_y;
        }
    }
    if state.update_available.is_some() {
        let label = "[Update Available]";
        let width = display_width(label) as u16;
        let (update_x, update_y) = if next_x + width <= area.x + area.width {
            (next_x, next_y)
        } else if next_y == area.y && area.height > 1 {
            (area.x, area.y + 1)
        } else if next_y + 1 < area.y + area.height {
            (area.x, next_y + 1)
        } else {
            (area.x, next_y)
        };
        if update_y < area.y + area.height && update_x + width <= area.x + area.width {
            let rect = Rect::new(update_x, update_y, width, 1);
            frame.render_widget(
                Paragraph::new(label).style(
                    Style::default()
                        .fg(crate::theme::DANGER)
                        .add_modifier(Modifier::BOLD),
                ),
                rect,
            );
            hits.push(rect, Action::OpenUpdatePage);
        }
    }

    let sync_label: String = if state.is_historical() {
        "[Sync disabled]".to_owned()
    } else if false {
        let frames = ['|', '/', '-', '\\'];
        let frame = frames[usize::from(state.spinner) % frames.len()];
        format!("[{frame} Logging in…]")
    } else if state.syncing {
        let frames = ['|', '/', '-', '\\'];
        let frame = frames[usize::from(state.spinner) % frames.len()];
        format!("[{frame} Syncing…]")
    } else {
        "[⟳ Sync]".to_owned()
    };
    let sync_label = sync_label.as_str();
    let sync_width = display_width(sync_label) as u16;
    let sync_x = area.x + area.width.saturating_sub(sync_width);
    let sync_y = area.y + area.height - 1;
    let sync_rect = Rect::new(sync_x, sync_y, sync_width, 1);
    let sync_style = if state.is_historical() {
        Style::default().fg(crate::theme::MUTED)
    } else if state.syncing {
        Style::default()
            .fg(crate::theme::WARN)
            .add_modifier(Modifier::BOLD)
    } else {
        crate::theme::button_style(false)
    };
    frame.render_widget(Paragraph::new(sync_label).style(sync_style), sync_rect);
    if state.sync_enabled() {
        hits.push(sync_rect, Action::Sync);
    }
    if state.is_historical() {
        let back = "[◀ Live]";
        let back_width = display_width(back) as u16;
        let back_x = sync_x.saturating_sub(back_width + 2);
        let back_rect = Rect::new(back_x, sync_y, back_width, 1);
        frame.render_widget(
            Paragraph::new(back).style(crate::theme::button_style(false)),
            back_rect,
        );
        hits.push(back_rect, Action::ExitSnapshot);
    }
    if state.suspicious.is_some() && !state.is_historical() {
        let accept = "[Accept suspicious]";
        let width = display_width(accept) as u16;
        let x = sync_x.saturating_sub(width + 2);
        let rect = Rect::new(x, sync_y, width, 1);
        frame.render_widget(
            Paragraph::new(accept).style(
                Style::default()
                    .fg(crate::theme::WARN)
                    .add_modifier(Modifier::BOLD),
            ),
            rect,
        );
        hits.push(rect, Action::AcceptSuspicious);
    }
}

pub(super) fn render_table(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let items = state.visible_items();
    let title = format!(" Items {} ", items.len());
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 20 || inner.height < 2 {
        return;
    }
    hits.push(inner, Action::ScrollTarget);

    let checkbox = 5u16;
    let icon = if icons.show_column() { ICON_WIDTH } else { 0 };
    let tab = if inner.width >= 70 { 10 } else { 6 };
    let quantity = if inner.width >= 60 { 7 } else { 6 };
    let price = if inner.width >= 70 { 9 } else { 7 };
    let total = if inner.width >= 70 { 9 } else { 7 };
    let gaps = 5u16 + u16::from(icon > 0);
    let name = inner
        .width
        .saturating_sub(checkbox + icon + tab + quantity + price + total + gaps)
        .max(4);

    // Checkbox column header (select all) then the sortable columns.
    let included = items
        .iter()
        .filter(|item| !state.is_excluded(&item.name, &item.tab))
        .count();
    let checkbox_marker = if items.is_empty() || included == 0 {
        "[ ]"
    } else if included == items.len() {
        "[x]"
    } else {
        "[-]"
    };
    let checkbox_header = Rect::new(inner.x, inner.y, checkbox, 1);
    frame.render_widget(
        Paragraph::new(checkbox_marker).style(Style::default().add_modifier(Modifier::BOLD)),
        checkbox_header,
    );
    hits.push(checkbox_header, Action::ToggleAll);

    let columns: [(SortColumn, u16); 5] = [
        (SortColumn::Name, name),
        (SortColumn::Tab, tab),
        (SortColumn::Quantity, quantity),
        (SortColumn::Price, price),
        (SortColumn::Total, total),
    ];
    let mut x = inner.x + checkbox + 1;
    if icon > 0 {
        x += icon + 1;
    }
    for (column, width) in columns {
        let header = if column == state.sort.column {
            let arrow = if state.sort.descending { "▼" } else { "▲" };
            truncate_display(&format!("{}{arrow}", column.label()), width as usize)
        } else {
            truncate_display(column.label(), width as usize)
        };
        let rect = Rect::new(x, inner.y, width, 1);
        frame.render_widget(
            Paragraph::new(pad_display(&header, width as usize))
                .style(Style::default().add_modifier(Modifier::BOLD)),
            rect,
        );
        hits.push(rect, Action::Sort(column));
        x += width + 1;
    }

    if inner.height < 3 {
        return;
    }
    let separator = "─".repeat(inner.width as usize);
    frame.render_widget(
        Paragraph::new(separator).style(Style::default().fg(Color::DarkGray)),
        Rect::new(inner.x, inner.y + 1, inner.width, 1),
    );

    let visible_rows = (inner.height - 2) as usize;
    let start = state.scroll.min(items.len().saturating_sub(1));
    if !state.filters_open {
        icons.ensure_visible(
            items
                .iter()
                .skip(start)
                .take(visible_rows)
                .filter_map(|item| item.icon_url.as_deref()),
        );
    }
    for (offset, item) in items.iter().skip(start).take(visible_rows).enumerate() {
        let index = start + offset;
        let y = inner.y + 2 + offset as u16;
        if index == state.row_cursor {
            frame.render_widget(
                Paragraph::new("▸").style(Style::default().fg(Color::Yellow)),
                Rect::new(inner.x + checkbox, y, 1, 1),
            );
        }
        let checkbox_text = if state.is_excluded(&item.name, &item.tab) {
            "[ ]"
        } else {
            "[x]"
        };
        let checkbox_rect = Rect::new(inner.x, y, checkbox, 1);
        frame.render_widget(Paragraph::new(checkbox_text), checkbox_rect);
        hits.push(
            checkbox_rect,
            Action::ToggleRow(item.name.clone(), item.tab.clone()),
        );

        let name_text = pad_display(&item.name, name as usize);
        let tab_text = pad_display(&item.tab, tab as usize);
        let tab_style = tab_colour(state, &item.tab)
            .map(|colour| Style::default().fg(colour))
            .unwrap_or_default();
        let quantity_text =
            pad_display_right(&money::format_quantity(item.quantity), quantity as usize);
        let price_text = pad_display_right(
            &money::format_value(item.unit_price_chaos, state.view_rate()),
            price as usize,
        );
        let total_text = pad_display_right(
            &money::format_value(item.total_chaos(), state.view_rate()),
            total as usize,
        );
        let line = Line::from(vec![
            Span::raw(name_text),
            Span::raw(" "),
            Span::styled(tab_text, tab_style),
            Span::raw(" "),
            Span::raw(quantity_text),
            Span::raw(" "),
            Span::raw(price_text),
            Span::raw(" "),
            Span::raw(total_text),
        ]);
        let row_x = if icon > 0 {
            icons.draw(
                frame,
                Rect::new(inner.x + checkbox + 1, y, icon, 1),
                item.icon_url.as_deref(),
                category_colour(&item.category),
            );
            inner.x + checkbox + 1 + icon + 1
        } else {
            inner.x + checkbox + 1
        };
        hits.push(
            Rect::new(
                inner.x + checkbox,
                y,
                inner.width.saturating_sub(checkbox),
                1,
            ),
            Action::SelectRow(index),
        );
        frame.render_widget(
            Paragraph::new(line),
            Rect::new(row_x, y, inner.width.saturating_sub(row_x - inner.x), 1),
        );
    }

    if items.is_empty() {
        frame.render_widget(
            Paragraph::new("No items match the current filters.")
                .style(Style::default().fg(Color::Gray)),
            Rect::new(inner.x, inner.y + 2, inner.width, 1),
        );
    }
}

pub(super) fn tab_colour(state: &AppState, tab_name: &str) -> Option<Color> {
    state
        .tabs()
        .iter()
        .find(|tab| tab.name == tab_name)
        .and_then(|tab| tab.colour.as_deref())
        .and_then(parse_colour)
}

pub(super) fn render_snapshots(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let block = Block::bordered().title(" Snapshots ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 16 || inner.height < 2 {
        return;
    }

    let time_width = 16u16;
    let total_width = 10u16;
    let delta_width = 10u16;
    let mut x = inner.x;
    for (label, width) in [
        ("TIME (UTC)", time_width),
        ("TOTAL", total_width),
        ("Δ", delta_width),
    ] {
        frame.render_widget(
            Paragraph::new(pad_display(label, width as usize))
                .style(Style::default().add_modifier(Modifier::BOLD)),
            Rect::new(x, inner.y, width, 1),
        );
        x += width + 1;
    }

    let mut points: Vec<_> = state
        .series()
        .iter()
        .filter(|point| point.taken_at <= state.now)
        .collect();
    points.sort_by_key(|point| point.taken_at);
    let visible = (inner.height - 1) as usize;
    for (index, point) in points.iter().rev().take(visible).enumerate() {
        let y = inner.y + 1 + index as u16;
        let previous = points
            .iter()
            .rev()
            .nth(index + 1)
            .and_then(|previous| previous.total_divines());
        let current = point.total_divines();
        let delta = match (previous, current) {
            (Some(previous), Some(current)) => money::format_divines(current - previous),
            _ => "n/a".to_owned(),
        };
        let line = Line::from(vec![
            Span::raw(pad_display(
                &timefmt::format_utc(point.taken_at),
                time_width as usize,
            )),
            Span::raw(" "),
            Span::raw(pad_display_right(
                &current
                    .map(money::format_divines)
                    .unwrap_or_else(|| "n/a".to_owned()),
                total_width as usize,
            )),
            Span::raw(" "),
            Span::raw(pad_display_right(&delta, delta_width as usize)),
        ]);
        let rect = Rect::new(inner.x, y, inner.width, 1);
        if state.selected_snapshot == Some(point.id) {
            frame.render_widget(
                Paragraph::new("▸").style(Style::default().fg(Color::Yellow)),
                Rect::new(inner.x, y, 1, 1),
            );
        }
        frame.render_widget(
            Paragraph::new(line),
            Rect::new(inner.x + 1, y, inner.width.saturating_sub(1), 1),
        );
        hits.push(rect, Action::SelectSnapshot(point.id));
    }
}
