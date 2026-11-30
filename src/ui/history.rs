use super::wealth::{BrailleColumns, BrailleLine, cursor_tooltip_rect};
use super::*;

pub(super) fn render_price_history(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Outside the popup closes it; the popup surface itself absorbs the click.
    hits.push(area, Action::ClosePriceHistory);
    let Some(popup) = state.price_history.as_ref() else {
        return;
    };
    let rect = history_popup_rect(area);
    let inner = crate::theme::Popup::new("Price history")
        .with_hint("Esc closes")
        .draw(frame, rect);
    hits.push(rect, Action::HistoryNoop);
    if inner.width < 8 || inner.height < 4 {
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
    hits.push(close, Action::ClosePriceHistory);

    if let Some(history) = popup.phase.as_loaded()
        && let Some(url) = history.icon_url.as_deref()
    {
        icons.ensure_visible(std::iter::once(url));
    }
    let mut y = inner.y;
    let mut x = inner.x;
    let name_width = inner.width.saturating_sub(3) as usize;
    if icons.show_column() {
        let icon_rect = Rect::new(x, y, 2, 1);
        let fallback = category_glyph(&popup.request.category);
        icons.draw_with_fallback(
            frame,
            icon_rect,
            popup
                .phase
                .as_loaded()
                .and_then(|history| history.icon_url.as_deref()),
            category_colour(&popup.request.category),
            fallback,
        );
        x += 3;
    }
    let name = truncate_display(&popup.request.item_name, name_width);
    frame.render_widget(
        Paragraph::new(Span::styled(
            name,
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Rect::new(x, y, inner.width.saturating_sub(x - inner.x), 1),
    );
    y += 1;

    match &popup.phase {
        HistoryPhase::Loading => {
            let frames = ['|', '/', '-', '\\'];
            let glyph = frames[usize::from(state.spinner) % frames.len()];
            frame.render_widget(
                Paragraph::new(format!("[{glyph} Loading price history…]"))
                    .style(Style::default().fg(crate::theme::MUTED)),
                Rect::new(inner.x, y, inner.width, 1),
            );
        }
        HistoryPhase::Failed(message) => {
            let message = truncate_display(message, inner.width as usize);
            frame.render_widget(
                Paragraph::new(message).style(Style::default().fg(crate::theme::WARN)),
                Rect::new(inner.x, y, inner.width, 1),
            );
            let retry = crate::theme::button(frame, inner, inner.x, bottom, "[Retry]");
            hits.push(retry, Action::RetryPriceHistory);
        }
        HistoryPhase::Loaded(history) => {
            let rate = popup.request.chaos_per_divine;
            let (summary, volume) = match history.kind {
                HistoryKind::Exchange => (
                    history.format_exchange().unwrap_or_default(),
                    history
                        .format_volume()
                        .map(|value| format!("Volume / hour {value}"))
                        .unwrap_or_default(),
                ),
                HistoryKind::Item => (
                    history
                        .last_value()
                        .map(|value| format!("Price {}", history.format_value(value, rate)))
                        .unwrap_or_default(),
                    history
                        .format_volume()
                        .map(|value| format!("Listings {value}"))
                        .unwrap_or_default(),
                ),
            };
            frame.render_widget(
                Paragraph::new(truncate_display(&summary, inner.width as usize))
                    .style(Style::default().fg(crate::theme::MUTED)),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
            if !volume.is_empty() {
                frame.render_widget(
                    Paragraph::new(truncate_display(&volume, inner.width as usize))
                        .style(Style::default().fg(crate::theme::MUTED)),
                    Rect::new(inner.x, y, inner.width, 1),
                );
                y += 1;
            }
            y += 1;

            let volume_height: u16 = if inner.height >= 24 { 3 } else { 2 };
            let volume_y = bottom.saturating_sub(1 + volume_height);
            let x_label_y = volume_y.saturating_sub(1);
            let chart_height = x_label_y.saturating_sub(y).saturating_sub(1);
            let chart_area = Rect::new(inner.x, y, inner.width, chart_height);
            if chart_height >= 4 {
                render_history_chart(
                    frame,
                    hits,
                    chart_area,
                    history,
                    rate,
                    state.hovered_history.as_ref(),
                );
                render_history_dates(
                    frame,
                    Rect::new(inner.x, x_label_y, inner.width, 1),
                    history,
                );
                render_history_volumes(
                    frame,
                    Rect::new(inner.x, volume_y, inner.width, volume_height),
                    history,
                );
            } else {
                frame.render_widget(
                    Paragraph::new("Not enough room for a chart; widen the terminal.")
                        .style(Style::default().fg(crate::theme::MUTED)),
                    chart_area,
                );
            }
        }
    }
}

impl HistoryPhase {
    fn as_loaded(&self) -> Option<&PriceHistory> {
        match self {
            Self::Loaded(history) => Some(history),
            _ => None,
        }
    }
}

pub(super) fn render_history_chart(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    area: Rect,
    history: &PriceHistory,
    rate: f64,
    hovered: Option<&HistoryHover>,
) {
    if area.width < 16 || area.height < 3 {
        return;
    }
    let y_width = 7u16.min(area.width.saturating_sub(8));
    let plot = Rect::new(
        area.x + y_width + 1,
        area.y,
        area.width.saturating_sub(y_width + 1),
        area.height,
    );
    let values: Vec<(f64, f64)> = history
        .points
        .iter()
        .map(|point| (point.taken_at as f64, point.value_chaos))
        .collect();
    if values.len() < 2 {
        return;
    }
    let mut min = values
        .iter()
        .map(|(_, value)| *value)
        .fold(f64::INFINITY, f64::min);
    let mut max = values
        .iter()
        .map(|(_, value)| *value)
        .fold(f64::NEG_INFINITY, f64::max);
    if !min.is_finite() || !max.is_finite() {
        return;
    }
    let padding = ((max - min) * 0.12).max(max.abs() * 0.01).max(0.000_001);
    min = (min - padding).max(0.0);
    max += padding;
    if (max - min).abs() < f64::EPSILON {
        max = min + 1.0;
    }

    let labels = [
        (area.y, history.format_value(max, rate)),
        (
            area.y + area.height / 2,
            history.format_value((min + max) / 2.0, rate),
        ),
        (area.y + area.height - 1, history.format_value(min, rate)),
    ];
    for (row, label) in labels {
        let label = truncate_display(&label, y_width as usize);
        frame.render_widget(
            Paragraph::new(pad_display_right(&label, y_width as usize))
                .style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(area.x, row, y_width, 1),
        );
    }
    frame.render_widget(
        BrailleLine {
            values: &values,
            min_y: min,
            max_y: max,
        },
        plot,
    );

    // One hover target per plot column. The readout snaps to the nearest daily point so it matches
    // the visible marker instead of interpolating values the source never published.
    for column in 0..plot.width {
        let progress = (f64::from(column) + 0.5) / f64::from(plot.width);
        let index = (progress * (history.points.len() - 1) as f64).round() as usize;
        let point = &history.points[index.min(history.points.len() - 1)];
        let text = format!(
            "{}  {}",
            timefmt::format_date_short(point.taken_at),
            history.format_value(point.value_chaos, rate)
        );
        for row in 0..plot.height {
            hits.push(
                Rect::new(plot.x + column, plot.y + row, 1, 1),
                Action::HoverPriceHistory(Some(HistoryHover {
                    column,
                    row,
                    text: text.clone(),
                })),
            );
        }
    }
    let Some(hover) = hovered.filter(|hover| hover.column < plot.width && hover.row < plot.height)
    else {
        return;
    };
    let width = (display_width(&hover.text) + 2).min(plot.width as usize) as u16;
    let rect = cursor_tooltip_rect(plot, hover.column, hover.row, width);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(format!(" {} ", hover.text)).style(
            Style::default()
                .bg(Color::Rgb(64, 64, 64))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        rect,
    );
}

pub(super) fn render_history_dates(frame: &mut Frame<'_>, area: Rect, history: &PriceHistory) {
    if area.width < 8 || history.points.is_empty() {
        return;
    }
    let first = timefmt::format_date_short(history.points.first().unwrap().taken_at);
    let last = timefmt::format_date_short(history.points.last().unwrap().taken_at);
    let first_width = display_width(&first) as u16;
    let last_width = display_width(&last) as u16;
    frame.render_widget(
        Paragraph::new(first).style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(area.x, area.y, first_width.min(area.width), 1),
    );
    let last_x = area.x + area.width.saturating_sub(last_width);
    frame.render_widget(
        Paragraph::new(last).style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(last_x, area.y, last_width.min(area.width), 1),
    );
    if area.width >= 40 {
        let middle = &history.points[history.points.len() / 2];
        let middle_text = timefmt::format_date_short(middle.taken_at);
        let width = display_width(&middle_text) as u16;
        let x = area.x + area.width.saturating_sub(width) / 2;
        if x > area.x + first_width + 1 && x + width + 1 < last_x {
            frame.render_widget(
                Paragraph::new(middle_text).style(Style::default().fg(crate::theme::MUTED)),
                Rect::new(x, area.y, width, 1),
            );
        }
    }
}

pub(super) fn render_history_volumes(frame: &mut Frame<'_>, area: Rect, history: &PriceHistory) {
    if area.width < 8 || area.height == 0 {
        return;
    }
    let values: Vec<(f64, f64)> = history
        .points
        .iter()
        .filter_map(|point| point.volume.map(|volume| (point.taken_at as f64, volume)))
        .collect();
    if values.len() < 2 {
        return;
    }
    let max = values
        .iter()
        .map(|(_, value)| *value)
        .fold(0.0, f64::max)
        .max(1.0);
    frame.render_widget(
        BrailleColumns {
            values: &values,
            min_y: 0.0,
            max_y: max,
        },
        area,
    );
}
