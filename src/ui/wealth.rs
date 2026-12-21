use super::*;

pub(super) fn render_wealth(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let block = Block::bordered().title(" Wealth ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 10 || inner.height < 3 {
        return;
    }

    let mode_toggles = vec![
        (
            ChartMode::Total.label().to_owned(),
            state.chart_mode == ChartMode::Total,
            Action::SetChartMode(ChartMode::Total),
        ),
        (
            ChartMode::Hourly.label().to_owned(),
            state.chart_mode == ChartMode::Hourly,
            Action::SetChartMode(ChartMode::Hourly),
        ),
    ];
    let range_toggles: Vec<(String, bool, Action)> = Range::ALL
        .iter()
        .map(|range| {
            (
                range.label().to_owned(),
                *range == state.range,
                Action::SetRange(*range),
            )
        })
        .collect();

    let mut y = inner.y;
    if let Some(snapshot) = &state.historical {
        let compacted = snapshot.items.is_empty()
            && snapshot.tabs.iter().map(|tab| tab.total_chaos).sum::<f64>() > 0.0;
        let suffix = if compacted {
            " · item detail compacted"
        } else {
            ""
        };
        let label = format!(
            "VIEWING SNAPSHOT {} · read-only{suffix}",
            timefmt::format_utc(snapshot.taken_at)
        );
        let label = truncate_display(&label, inner.width as usize);
        frame.render_widget(
            Paragraph::new(label.clone()).style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Rect::new(inner.x, y, inner.width, 1),
        );
        hits.push(Rect::new(inner.x, y, inner.width, 1), Action::ExitSnapshot);
        y += 1;
    }
    let mode_width = toggle_row_width(&mode_toggles);
    let range_width = toggle_row_width(&range_toggles);
    if mode_width + range_width < inner.width as usize {
        let used = render_toggle_row(frame, hits, inner.x, y, inner.width, &mode_toggles);
        render_toggle_row(
            frame,
            hits,
            inner.x + used + 1,
            y,
            inner.width.saturating_sub(used + 1),
            &range_toggles,
        );
        y += 1;
    } else {
        render_toggle_row(frame, hits, inner.x, y, inner.width, &mode_toggles);
        y += 1;
        if y < inner.y + inner.height {
            render_toggle_row(frame, hits, inner.x, y, inner.width, &range_toggles);
            y += 1;
        }
    }

    let summary = state.summary();
    let current = state
        .visible_total_divines()
        .map(money::format_divines)
        .unwrap_or_else(|| "n/a".to_owned());
    let per_hour = summary
        .and_then(|summary| summary.divines_per_hour)
        .map(|rate| format!("{}/h", money::format_divines(rate)))
        .unwrap_or_else(|| "n/a".to_owned());
    if y < inner.y + inner.height {
        let scope = if state.is_historical() {
            "snapshot (read-only)".to_owned()
        } else {
            match state.active_tab() {
                Some(tab) => format!("tab {tab}"),
                None => "all tabs".to_owned(),
            }
        };
        let mut detail = format!("{per_hour}  ·  {scope}");
        if state.selection_narrowed() {
            detail.push_str("  ·  filtered");
        }
        let line = Line::from(vec![
            Span::styled(current, Style::default().add_modifier(Modifier::BOLD)),
            Span::raw("  "),
            Span::styled(detail, Style::default().fg(Color::Gray)),
        ]);
        frame.render_widget(Paragraph::new(line), Rect::new(inner.x, y, inner.width, 1));
        y += 1;
    }

    if y < inner.y + inner.height {
        let stale = state.now.saturating_sub(state.synced_at) > 3_600_000;
        let sync_label = format!(
            "Stash synced {}",
            timefmt::relative(state.now, state.synced_at)
        );
        let mut spans = vec![
            Span::styled(sync_label, Style::default().fg(Color::Gray)),
            Span::styled(
                format!(" · read {}", timefmt::relative(state.now, state.read_at)),
                Style::default().fg(Color::DarkGray),
            ),
        ];
        if stale {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                "STALE >1h",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ));
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y += 1;
    }

    if state.source == "public" {
        let account = state.public_account.trim();
        let account = if account.is_empty() {
            "(no account)"
        } else {
            account
        };
        let markers = state.public_markers.trim();
        let markers = if markers.is_empty() {
            crate::app::DEFAULT_PUBLIC_MARKER
        } else {
            markers
        };
        let label = if markers.contains(',') {
            "markers"
        } else {
            "marker"
        };
        let style = Style::default().fg(Color::Gray).add_modifier(Modifier::DIM);
        let mut lines = vec![format!("Public {account} · {label} {markers}")];
        let limitation = "public tabs only; private/unpriced tabs are not counted";
        if display_width(limitation) <= inner.width as usize {
            lines.push(limitation.to_owned());
        } else {
            lines.push("public tabs only".to_owned());
            lines.push("private/unpriced tabs are not counted".to_owned());
        }
        for line in lines {
            if y >= inner.y + inner.height {
                break;
            }
            let text = truncate_display(&line, inner.width as usize);
            frame.render_widget(
                Paragraph::new(text).style(style),
                Rect::new(inner.x, y, inner.width, 1),
            );
            y += 1;
        }
    }

    if !state.excluded.is_empty() && y < inner.y + inner.height {
        frame.render_widget(
            Paragraph::new("chart: all rows (row exclusions ignored)")
                .style(Style::default().fg(Color::Gray)),
            Rect::new(inner.x, y, inner.width, 1),
        );
        y += 1;
    }

    let chart_area = Rect::new(
        inner.x,
        y,
        inner.width,
        (inner.y + inner.height).saturating_sub(y),
    );
    render_chart(state, hits, frame, chart_area);
}

pub(super) fn render_chart(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    if area.height < 4 || area.width < 12 {
        return;
    }
    let points = points_in_range(state.series(), state.range, state.now);
    if points.len() < 2 {
        frame.render_widget(
            Paragraph::new("n/a — need at least 2 snapshots in this range")
                .style(Style::default().fg(Color::Gray)),
            area,
        );
        return;
    }

    let mut values: Vec<(f64, f64)> = Vec::new();
    match state.chart_mode {
        ChartMode::Total => {
            for point in &points {
                if let Some(divines) = point.total_divines() {
                    values.push((point.taken_at as f64, divines));
                }
            }
        }
        ChartMode::Hourly => {
            for pair in points.windows(2) {
                let (previous, current) = (pair[0], pair[1]);
                if current.taken_at - previous.taken_at < MIN_RATE_SPAN_MS {
                    continue;
                }
                let hours = (current.taken_at - previous.taken_at) as f64 / 3_600_000.0;
                // Prefer the quantity-based gain: unchanged holdings do not move when the market
                // does. Old/compacted intervals fall back to the stored total difference.
                let gain_chaos = state
                    .history
                    .gains
                    .get(state.active_tab(), current.taken_at)
                    .unwrap_or(current.total_chaos - previous.total_chaos);
                values.push((current.taken_at as f64, gain_chaos / hours));
            }
        }
    }
    if values.len() < 2 {
        frame.render_widget(
            Paragraph::new("n/a — not enough data for a rate")
                .style(Style::default().fg(Color::Gray)),
            area,
        );
        return;
    }

    let (mut min_y, mut max_y) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), (_, y)| {
            (min.min(*y), max.max(*y))
        });
    if !min_y.is_finite() || !max_y.is_finite() {
        return;
    }
    let padding = ((max_y - min_y) * 0.15).max(max_y.abs() * 0.02).max(0.01);
    min_y -= padding;
    max_y += padding;
    match state.chart_mode {
        // The total is a running value, so it never goes below zero.
        ChartMode::Total => min_y = min_y.max(0.0),
        // Rates can be negative. Keep zero on the chart so every column has a baseline.
        ChartMode::Hourly => {
            min_y = min_y.min(0.0);
            max_y = max_y.max(0.0);
        }
    }

    // Hourly values start at the second snapshot, so label the range the plotted values cover.
    let x_labels = [
        timefmt::format_date_short(values.first().map(|(x, _)| *x as i64).unwrap_or(0)),
        timefmt::format_date_short(values.last().map(|(x, _)| *x as i64).unwrap_or(0)),
    ];
    render_braille_area(
        frame,
        hits,
        area,
        &values,
        min_y,
        max_y,
        state.chart_mode,
        &x_labels,
        state.view_rate(),
        if state.filters_open
            || state.settings_open
            || state.public_config_open
            || state.status_error.is_some()
        {
            None
        } else {
            state.hovered_chart.as_ref()
        },
    );
}

/// Fades green (rising) through amber (flat) into red (falling), so turns on the line are a
/// gradient instead of a hard colour boundary. Brightness increases with height so the filled
/// area does not become one flat block.
pub(super) fn trend_colour(trend: f64, brightness: f64) -> Color {
    const GREEN: (u8, u8, u8) = (96, 255, 140);
    const AMBER: (u8, u8, u8) = (245, 196, 72);
    const RED: (u8, u8, u8) = (255, 92, 80);
    let trend = trend.clamp(-1.0, 1.0);
    let (from, to, t) = if trend >= 0.0 {
        (AMBER, GREEN, trend)
    } else {
        (RED, AMBER, 1.0 + trend)
    };
    let blend =
        |start: u8, end: u8| -> f64 { f64::from(start) + (f64::from(end) - f64::from(start)) * t };
    let dim = 0.5 + 0.5 * brightness.clamp(0.0, 1.0);
    Color::Rgb(
        (blend(from.0, to.0) * dim).round() as u8,
        (blend(from.1, to.1) * dim).round() as u8,
        (blend(from.2, to.2) * dim).round() as u8,
    )
}

/// One braille dot's bit in the 8-dot Unicode block. Dots are 2 wide × 4 tall per cell.
pub(super) fn braille_bit(column: u16, row: u16) -> u8 {
    match (column, row) {
        (0, 0) => 0x01,
        (0, 1) => 0x02,
        (0, 2) => 0x04,
        (0, 3) => 0x40,
        (1, 0) => 0x08,
        (1, 1) => 0x10,
        (1, 2) => 0x20,
        (1, 3) => 0x80,
        _ => 0,
    }
}

/// Linear interpolation between samples by horizontal progress (`0.0` first, `1.0` last).
pub(super) fn sample_value(values: &[(f64, f64)], progress: f64) -> f64 {
    let last = (values.len() - 1) as f64;
    let scaled = progress.clamp(0.0, 1.0) * last;
    let index = (scaled.floor() as usize).min(values.len() - 2);
    let fraction = scaled - index as f64;
    let (_, start) = values[index];
    let (_, end) = values[index + 1];
    start + (end - start) * fraction
}

/// Draws the area under the line through the samples: neighbouring points are linearly
/// interpolated across every braille sub-column and filled down to the bottom of the chart, in
/// both Total and Hourly mode. Braille gives 2×4 sub-cells per character. The fill is green where
/// the line climbs and red where it falls, which the built-in chart widget cannot express.
pub(super) struct BrailleArea<'a> {
    pub(super) values: &'a [(f64, f64)],
    pub(super) min_y: f64,
    pub(super) max_y: f64,
}

pub(super) fn braille_value_at(values: &[(f64, f64)], column: f64, sub_width: usize) -> f64 {
    let progress = if sub_width > 1 {
        column / (sub_width - 1) as f64
    } else {
        0.0
    };
    sample_value(values, progress)
}

/// Per-cell slope strength, cross-faded over a few braille sub-columns. Shared by all braille
/// charts so peaks and troughs use the same green/amber/red transition.
pub(super) fn braille_trends(
    values: &[(f64, f64)],
    width: usize,
    sub_width: usize,
    span: f64,
    sub_height: usize,
) -> Vec<f64> {
    let fade = 5.0;
    let unit = span / (sub_height - 1) as f64;
    (0..width)
        .map(|cell| {
            let center = cell as f64 * 2.0 + 0.5;
            let left = (center - fade).max(0.0);
            let right = (center + fade).min((sub_width - 1) as f64);
            let slope = (braille_value_at(values, right, sub_width)
                - braille_value_at(values, left, sub_width))
                / (right - left).max(1.0);
            (slope / unit / 0.25).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Turn the accumulated braille dots into cells. `brightness` is the vertical falloff for a row.
pub(super) fn paint_braille(
    buf: &mut Buffer,
    area: Rect,
    width: usize,
    dots: &[u8],
    trends: &[f64],
    brightness: impl Fn(usize) -> f64,
) {
    for (index, mask) in dots.iter().enumerate() {
        if *mask == 0 {
            continue;
        }
        let row = index / width;
        let column = index % width;
        let cell = &mut buf[(area.x + column as u16, area.y + row as u16)];
        cell.set_char(char::from_u32(0x2800 + u32::from(*mask)).unwrap_or(' '));
        cell.set_fg(trend_colour(trends[column], brightness(row)));
    }
}

impl Widget for BrailleArea<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 || self.values.len() < 2 {
            return;
        }
        let width = area.width as usize;
        let height = area.height as usize;
        let sub_width = width * 2;
        let sub_height = height * 4;
        let span = (self.max_y - self.min_y).max(f64::EPSILON);
        let y_of = |value: f64| -> i32 {
            (((self.max_y - value) / span) * (sub_height - 1) as f64)
                .round()
                .clamp(0.0, (sub_height - 1) as f64) as i32
        };
        // Follow the line between the two surrounding samples, independent of how sparse the
        // snapshots are. The last sample lands on the right edge.
        let value_at = |column: f64| -> f64 { braille_value_at(self.values, column, sub_width) };

        let mut dots = vec![0u8; width * height];
        for column in 0..sub_width {
            let top = y_of(value_at(column as f64));
            let bottom = sub_height as i32 - 1;
            let cell_x = column / 2;
            let dot_x = (column % 2) as u16;
            for row in top..=bottom {
                let cell_y = row as usize / 4;
                let dot_y = (row as usize % 4) as u16;
                dots[cell_y * width + cell_x] |= braille_bit(dot_x, dot_y);
            }
        }

        let trends = braille_trends(self.values, width, sub_width, span, sub_height);
        let rows = height.saturating_sub(1).max(1) as f64;
        paint_braille(buf, area, width, &dots, &trends, |row| {
            1.0 - row as f64 / rows
        });
    }
}

/// A line-only braille chart for price history. Unlike the wealth area chart it does not fill
/// every column down to the baseline, so a nearly flat series still reads as a line.
pub(super) struct BrailleLine<'a> {
    pub(super) values: &'a [(f64, f64)],
    pub(super) min_y: f64,
    pub(super) max_y: f64,
}

impl Widget for BrailleLine<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 || self.values.len() < 2 {
            return;
        }
        let width = area.width as usize;
        let height = area.height as usize;
        let sub_width = width * 2;
        let sub_height = height * 4;
        let span = (self.max_y - self.min_y).max(f64::EPSILON);
        let y_of = |value: f64| -> i32 {
            (((self.max_y - value) / span) * (sub_height - 1) as f64)
                .round()
                .clamp(0.0, (sub_height - 1) as f64) as i32
        };
        let value_at = |column: f64| -> f64 { braille_value_at(self.values, column, sub_width) };

        let mut dots = vec![0u8; width * height];
        let mut previous: Option<i32> = None;
        for column in 0..sub_width {
            let y = y_of(value_at(column as f64));
            let (start, end) = match previous {
                Some(previous) => (previous.min(y), previous.max(y)),
                None => (y, y),
            };
            for row in start..=end {
                let cell_y = row as usize / 4;
                let dot_y = (row as usize % 4) as u16;
                dots[cell_y * width + column / 2] |= braille_bit((column % 2) as u16, dot_y);
            }
            previous = Some(y);
        }

        let trends = braille_trends(self.values, width, sub_width, span, sub_height);
        paint_braille(buf, area, width, &dots, &trends, |_| 1.0);
    }
}

/// Draws one vertical column per hourly rate sample. Columns sit on a baseline (zero when the
/// chart spans it) and keep a blank cell between neighbours whenever the width allows. The colours
/// use the same green/amber/red gradient and vertical brightness falloff as the Total area, so the
/// two chart modes still look like one component.
pub(super) struct BrailleColumns<'a> {
    pub(super) values: &'a [(f64, f64)],
    pub(super) min_y: f64,
    pub(super) max_y: f64,
}

impl Widget for BrailleColumns<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 || self.values.is_empty() {
            return;
        }
        let width = area.width as usize;
        let height = area.height as usize;
        let sub_height = height * 4;
        let span = (self.max_y - self.min_y).max(f64::EPSILON);
        let y_of = |value: f64| -> i32 {
            (((self.max_y - value) / span) * (sub_height - 1) as f64)
                .round()
                .clamp(0.0, (sub_height - 1) as f64) as i32
        };
        let zero = y_of(0.0);

        // One cell-wide bar with at least one blank cell between bars; bucket adjacent samples
        // when there are more samples than that can show.
        let max_bars = (width / 2).max(1);
        let bucket_len = self.values.len().div_ceil(max_bars).max(1);
        let bars: Vec<f64> = self
            .values
            .chunks(bucket_len)
            .map(|chunk| chunk.last().map(|(_, value)| *value).unwrap_or(0.0))
            .collect();
        if bars.is_empty() {
            return;
        }

        let mut dots = vec![0u8; width * height];
        let mut trends = vec![0.0f64; width];
        let mut used = vec![false; width];
        let last = (bars.len() - 1).max(1) as f64;
        for (index, value) in bars.iter().enumerate() {
            let column = if bars.len() == 1 {
                width / 2
            } else {
                ((index as f64 / last) * (width - 1) as f64).round() as usize
            }
            .min(width - 1);
            if used[column] {
                continue;
            }
            used[column] = true;
            trends[column] = if *value >= 0.0 { 1.0 } else { -1.0 };
            let top = y_of(*value);
            let (start, end) = if top <= zero {
                (top, zero)
            } else {
                (zero, top)
            };
            for row in start..=end {
                let cell_y = row as usize / 4;
                if cell_y >= height {
                    continue;
                }
                let dot_y = (row as usize % 4) as u16;
                dots[cell_y * width + column] |= braille_bit(0, dot_y);
                dots[cell_y * width + column] |= braille_bit(1, dot_y);
            }
        }

        let rows = height.saturating_sub(1).max(1) as f64;
        paint_braille(buf, area, width, &dots, &trends, |row| {
            1.0 - row as f64 / rows
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_braille_area(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    area: Rect,
    values: &[(f64, f64)],
    min_y: f64,
    max_y: f64,
    mode: ChartMode,
    x_labels: &[String; 2],
    chaos_per_divine: f64,
    hovered: Option<&ChartHover>,
) {
    if area.width < 6 || area.height < 2 {
        return;
    }
    let format_axis = |value: f64| match mode {
        // Hourly progress is valued in chaos until it reaches one divine, then divines.
        ChartMode::Hourly => format!("{}/h", money::format_value(value, chaos_per_divine)),
        ChartMode::Total => money::format_divines(value),
    };
    let top_label = format_axis(max_y);
    let bottom_label = format_axis(min_y);
    let label_width = display_width(&top_label)
        .max(display_width(&bottom_label))
        .max(1) as u16;
    let label_width = label_width.min(area.width.saturating_sub(4));
    let plot = Rect::new(
        area.x + label_width + 1,
        area.y,
        area.width.saturating_sub(label_width + 1),
        area.height - 1,
    );
    if plot.width < 4 || plot.height < 2 {
        return;
    }
    let label_style = Style::default().fg(Color::DarkGray);
    frame.render_widget(
        Paragraph::new(top_label).style(label_style),
        Rect::new(area.x, plot.y, label_width, 1),
    );
    frame.render_widget(
        Paragraph::new(bottom_label).style(label_style),
        Rect::new(area.x, plot.y + plot.height - 1, label_width, 1),
    );
    match mode {
        ChartMode::Total => frame.render_widget(
            BrailleArea {
                values,
                min_y,
                max_y,
            },
            plot,
        ),
        ChartMode::Hourly => frame.render_widget(
            BrailleColumns {
                values,
                min_y,
                max_y,
            },
            plot,
        ),
    }
    let dates = Rect::new(plot.x, area.y + area.height - 1, plot.width, 1);
    frame.render_widget(
        Paragraph::new(x_labels[0].clone()).style(label_style),
        dates,
    );
    frame.render_widget(
        Paragraph::new(x_labels[1].clone())
            .alignment(Alignment::Right)
            .style(label_style),
        dates,
    );

    // One hover target per chart cell column. Total follows the interpolated line; Hourly snaps to
    // the column under the cursor so the readout matches the bar being pointed at.
    let first_x = values.first().map(|(x, _)| *x).unwrap_or(0.0);
    let last_x = values.last().map(|(x, _)| *x).unwrap_or(first_x + 1.0);
    for column in 0..plot.width {
        let progress = (f64::from(column) + 0.5) / f64::from(plot.width);
        let (taken_at, value) = match mode {
            ChartMode::Total => (
                first_x + (last_x - first_x) * progress,
                sample_value(values, progress),
            ),
            ChartMode::Hourly => {
                let index = (progress.clamp(0.0, 1.0) * (values.len() - 1) as f64).round() as usize;
                let (x, y) = values[index];
                (x, y)
            }
        };
        let text = match mode {
            ChartMode::Total => format!(
                "{}  {}",
                timefmt::format_utc(taken_at as i64),
                money::format_divines(value)
            ),
            ChartMode::Hourly => format!(
                "{}  {}/h",
                timefmt::format_utc(taken_at as i64),
                money::format_value(value, chaos_per_divine)
            ),
        };
        for row in 0..plot.height {
            hits.push(
                Rect::new(plot.x + column, plot.y + row, 1, 1),
                Action::HoverChart(Some(ChartHover {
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

/// A one-line tooltip anchored just below the cursor, flipped above at the bottom edge and
/// clamped inside the chart. Both the wealth chart and the price-history chart use it.
pub(super) fn cursor_tooltip_rect(area: Rect, column: u16, row: u16, width: u16) -> Rect {
    let width = width.min(area.width);
    let x = (area.x + column).min(area.x + area.width.saturating_sub(width));
    let below = area.y + row + 1;
    let y = if below < area.y + area.height {
        below
    } else {
        (area.y + row).saturating_sub(1).max(area.y)
    };
    Rect::new(x, y, width, 1)
}
