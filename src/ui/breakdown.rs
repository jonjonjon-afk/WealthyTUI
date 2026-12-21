use super::table::tooltip_rect;
use super::*;

/// Reveal the category name that the icon replaced while the mouse is over it. Drawn last so it is
/// above the grid, and never over a popup or error overlay.
pub(super) fn render_breakdown_tooltip(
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
    let Some(category) = state.hovered_breakdown.as_deref() else {
        return;
    };
    let Some((anchor, _)) = hits.iter().find(|(_, action)| {
        matches!(action, Action::HoverBreakdown(name) if name.as_deref() == Some(category))
    }) else {
        return;
    };
    let width = (display_width(category) + 2) as u16;
    if width > area.width {
        return;
    }
    let rect = tooltip_rect(*anchor, width, area);
    hits.push(rect, Action::HoverBreakdown(Some(category.to_owned())));
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(format!(" {category} ")).style(
            Style::default()
                .bg(Color::Rgb(64, 64, 64))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        rect,
    );
}

pub(super) fn render_breakdown(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let block = Block::bordered().title(" Breakdown ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 8 || inner.height < 2 {
        return;
    }

    let toggles = vec![
        (
            BreakdownMode::Divines.label().to_owned(),
            state.breakdown_mode == BreakdownMode::Divines,
            Action::SetBreakdownMode(BreakdownMode::Divines),
        ),
        (
            BreakdownMode::Percentage.label().to_owned(),
            state.breakdown_mode == BreakdownMode::Percentage,
            Action::SetBreakdownMode(BreakdownMode::Percentage),
        ),
    ];
    render_toggle_row(frame, hits, inner.x, inner.y, inner.width, &toggles);

    let slices = state.breakdown();
    let grid_area = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    if grid_area.height == 0 || slices.is_empty() {
        return;
    }
    let value_width = slices
        .iter()
        .map(|slice| {
            display_width(&breakdown_value(
                slice,
                state.breakdown_mode,
                state.prices.chaos_per_divine,
            )) as u16
        })
        .max()
        .unwrap_or(4)
        .max(3);
    let icon_height =
        breakdown_icon_height(grid_area.width, grid_area.height, slices.len(), value_width);
    let icon_width = ICON_WIDTH * icon_height;
    let gap = 1u16;
    let ideal_cell_width = icon_width + 1 + value_width;
    let columns = (grid_area.width.saturating_add(gap) / ideal_cell_width.saturating_add(gap))
        .max(1) as usize;
    let max_rows = (grid_area.height / icon_height).max(1) as usize;
    let rows = slices.len().div_ceil(columns).min(max_rows);
    if rows == 0 {
        return;
    }
    let cell_width = ideal_cell_width.min(grid_area.width);
    icons.ensure_visible_sized(
        slices
            .iter()
            .take(rows * columns)
            .filter_map(|slice| slice.icon_url.as_deref()),
        IconSize::new(icon_width, icon_height),
    );
    for (index, slice) in slices.iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        if row >= rows {
            break;
        }
        let x = grid_area.x + column as u16 * (cell_width + gap);
        let rect = Rect::new(
            x,
            grid_area.y + row as u16 * icon_height,
            cell_width,
            icon_height,
        );
        render_slice(
            frame,
            hits,
            icons,
            rect,
            slice,
            state.breakdown_mode,
            state.prices.chaos_per_divine,
        );
    }
}

/// The biggest icon height (1–3 rows) that still fits all cells in the Breakdown grid.
pub(super) fn breakdown_icon_height(
    available_width: u16,
    available_height: u16,
    cells: usize,
    value_width: u16,
) -> u16 {
    for height in (1..=3u16).rev() {
        let gap = 1u16;
        let icon_width = ICON_WIDTH * height;
        let cell_width = icon_width + 1 + value_width;
        let columns =
            (available_width.saturating_add(gap) / cell_width.saturating_add(gap)).max(1) as usize;
        let rows = cells.div_ceil(columns);
        if rows.saturating_mul(height as usize) <= available_height as usize {
            return height;
        }
    }
    1
}

pub(super) fn breakdown_value(slice: &CategorySlice, mode: BreakdownMode, rate: f64) -> String {
    match mode {
        BreakdownMode::Divines => money::format_value(slice.chaos, rate),
        BreakdownMode::Percentage => format_percent(slice.share),
    }
}

pub(super) fn render_slice(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    area: Rect,
    slice: &CategorySlice,
    mode: BreakdownMode,
    rate: f64,
) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let value = breakdown_value(slice, mode, rate);
    let icon_width = ICON_WIDTH * area.height;
    if area.width >= icon_width + 2 {
        let icon_rect = Rect::new(area.x, area.y, icon_width, area.height);
        hits.push(
            icon_rect,
            Action::HoverBreakdown(Some(slice.category.clone())),
        );
        icons.draw_sized(
            frame,
            icon_rect,
            slice.icon_url.as_deref(),
            category_colour(&slice.category),
            category_glyph(&slice.category),
            IconSize::new(icon_width, area.height),
        );
        let text_width = area.width - icon_width - 1;
        frame.render_widget(
            Paragraph::new(pad_display(&value, text_width as usize))
                .style(Style::default().add_modifier(Modifier::BOLD)),
            Rect::new(
                area.x + icon_width + 1,
                area.y + area.height / 2,
                text_width,
                1,
            ),
        );
    } else {
        frame.render_widget(
            Paragraph::new(pad_display(&value, area.width as usize))
                .style(Style::default().add_modifier(Modifier::BOLD)),
            Rect::new(area.x, area.y + area.height / 2, area.width, 1),
        );
    }
}

pub fn format_percent(share: f64) -> String {
    if !share.is_finite() {
        return "n/a".to_owned();
    }
    let percent = share * 100.0;
    if percent >= 10.0 {
        format!("{percent:.0}%")
    } else if percent >= 0.1 {
        format!("{percent:.1}%").replace(".0%", "%")
    } else if percent > 0.0 {
        "<0.1%".to_owned()
    } else {
        "0%".to_owned()
    }
}
