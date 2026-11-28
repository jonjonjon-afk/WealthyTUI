//! Render-only UI. No I/O and no state changes: it draws `AppState` and fills the hit registry.
//!
//! Non-colour affordances are mandatory: selected toggles/tabs use brackets and a `▸`, sort
//! direction uses `▲`/`▼`, and checkboxes use `[x]`/`[ ]`.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Widget, Wrap};

use crate::aggregate::{CategorySlice, MIN_RATE_SPAN_MS, Range, points_in_range};
use crate::app::{
    Action, AppState, BreakdownMode, ChartHover, ChartMode, HistoryHover, HistoryPhase,
    MapRarityKind, Poe1NumberField, SortColumn, VendorNumberField, ViewMode, WaystoneNumberField,
    WaystoneReviveField, WaystoneState, WaystoneTarget, WaystoneTierField,
};
use crate::history::{HistoryKind, PriceHistory};
use crate::hit::HitRegistry;
use crate::icons::{ICON_WIDTH, IconRuntime, IconSize, category_colour, category_glyph};
use crate::model::Game;
use crate::money;
use crate::poe1_gems::GemsSupportType;
use crate::poe1_maps::MapType;
use crate::poe1_vendor::{POE1_VENDOR_COLUMNS, Poe1VendorEntry, Poe1VendorToggle};
use crate::regex::RegexMode;
use crate::tablets::{KNOWN_TAGS, MAX_REGEX_LEN, TabletRarity, TabletType, tag_label};
use crate::text::{display_width, pad_display, pad_display_right, truncate_display};
use crate::timefmt;
use crate::vendor::{VENDOR_SECTIONS, VendorCondition, VendorSection, VendorToggle};

/// Minimum supported terminal. The user's real terminal is 53×116 and must render.
pub const MIN_WIDTH: u16 = 50;
pub const MIN_HEIGHT: u16 = 30;

/// Number of table body rows at a terminal size (used to clamp scroll after a resize).
pub fn table_capacity(state: &AppState, width: u16, height: u16) -> usize {
    let area = Rect::new(0, 0, width, height);
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return 0;
    }
    let stacked = width < 80;
    let top_height = top_panel_height(stacked, height);
    let chips = chip_rows(state, width as usize);
    let tabs_height = chips.len().max(1) as u16 + 1;
    let toolbar_height = if width < 70 { 2 } else { 1 };
    let chunks = Layout::vertical([
        Constraint::Length(top_height),
        Constraint::Length(tabs_height),
        Constraint::Length(toolbar_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(area);
    let inner = Block::bordered().inner(chunks[3]);
    inner.height.saturating_sub(2) as usize
}

/// Height of the Wealth + Breakdown row. Stacked mode needs extra room for the 3-row
/// Breakdown icons on tall portrait terminals.
fn top_panel_height(stacked: bool, height: u16) -> u16 {
    if stacked {
        if height >= 100 {
            26
        } else if height >= 60 {
            22
        } else {
            18
        }
    } else if height >= 90 {
        18
    } else {
        14
    }
}

pub fn render(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    frame: &mut Frame<'_>,
) {
    hits.clear();
    let area = frame.area();
    // Clear last frame's image cells first: this is what prevents Kitty ghosts on scroll, resize
    // and mode changes. Popups never get images drawn under them.
    icons.begin_frame(frame, &popup_rects(state, area));
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        render_too_small(area, frame);
        return;
    }

    let stacked = area.width < 80;
    let top_height = top_panel_height(stacked, area.height);

    let chips = chip_rows(state, area.width as usize);
    let tabs_height = chips.len().max(1) as u16 + 1;

    let toolbar_height = if area.width < 70 { 2 } else { 1 };

    let chunks = Layout::vertical([
        Constraint::Length(top_height),
        Constraint::Length(tabs_height),
        Constraint::Length(toolbar_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(area);

    if stacked {
        let halves =
            Layout::vertical([Constraint::Length(12), Constraint::Length(top_height - 12)])
                .split(chunks[0]);
        render_wealth(state, hits, frame, halves[0]);
        render_breakdown(state, hits, icons, frame, halves[1]);
    } else {
        let halves = Layout::horizontal([Constraint::Percentage(46), Constraint::Percentage(54)])
            .split(chunks[0]);
        render_wealth(state, hits, frame, halves[0]);
        render_breakdown(state, hits, icons, frame, halves[1]);
    }

    render_tabs(state, hits, frame, chunks[1], &chips);
    render_toolbar(state, hits, frame, chunks[2]);
    if state.view == ViewMode::Snapshots {
        render_snapshots(state, hits, frame, chunks[3]);
    } else {
        render_table(state, hits, icons, frame, chunks[3]);
    }
    render_status(state, frame, chunks[4]);
    if state.filters_open {
        render_filters(state, hits, frame, area);
    }
    if state.settings_open {
        render_settings(state, hits, frame, area);
    }
    if state.tracker_open {
        render_tracker(state, hits, frame, area);
    }
    if state.league_picker_open {
        render_league_picker(state, hits, frame, area);
    }
    if state.regex_open {
        render_regex(state, hits, icons, frame, area);
    }
    if state.saved_regex_open {
        render_saved_regex(state, hits, frame, area);
    }
    if state.price_history.is_some() {
        render_price_history(state, hits, icons, frame, area);
    }
    render_breakdown_tooltip(state, hits, frame, area);
    render_chip_tooltip(state, hits, frame, area);
}

fn centered_popup(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}

fn filters_popup_rect(area: Rect) -> Rect {
    // Three fields, a gap, then Clear/Close, plus the rounded frame and the hint line.
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(30, 54),
        9.min(area.height),
    )
}

fn settings_popup_rect(area: Rect) -> Rect {
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(44, 64),
        9.min(area.height),
    )
}

/// The tab tracker: wide enough for long tab names, tall enough for the visible rows plus the
/// title, the footer and the action line.
fn tracker_popup_rect(area: Rect) -> Rect {
    // Border + ("Reading" + buttons) + the hint line leave eight rows for the list.
    let rows = (crate::app::TRACKER_VISIBLE_ROWS as u16).min(area.height.saturating_sub(11));
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(44, 72),
        (rows + 7).min(area.height),
    )
}

/// The price-history popup: wide enough for a chart, never taller than the terminal.
fn history_popup_rect(area: Rect) -> Rect {
    let width = area.width.saturating_sub(6).clamp(40, 96);
    let height = area.height.saturating_sub(8).clamp(18, 30).min(area.height);
    centered_popup(area, width, height)
}

/// The league picker: a centered list over the tracker, sized to the league count.
fn league_picker_popup_rect(area: Rect, leagues: usize) -> Rect {
    let width = area.width.saturating_sub(10).clamp(28, 48);
    let rows = (leagues.max(1) as u16).min(crate::app::LEAGUE_PICKER_VISIBLE_ROWS as u16);
    let height = (rows + 2).min(area.height.saturating_sub(4)).max(4);
    centered_popup(area, width, height)
}

/// The regex popup has one size for all three modes so switching tabs never resizes it.
fn tablets_popup_rect(area: Rect) -> Rect {
    let width = area.width.saturating_sub(4).clamp(48, 118);
    let height = area
        .height
        .saturating_sub(4)
        .clamp(28, 56)
        .min(area.height.saturating_sub(2));
    centered_popup(area, width, height)
}

/// The saved-regex list sits above the regex popup and follows the item count.
fn saved_regex_popup_rect(area: Rect, count: usize) -> Rect {
    let width = area.width.saturating_sub(12).clamp(46, 78);
    let rows = count.clamp(1, crate::app::SAVED_REGEX_VISIBLE_ROWS) as u16;
    let height = (rows + 6).min(area.height.saturating_sub(4)).max(8);
    centered_popup(area, width, height)
}

/// Visible regex-list heights for the current terminal size./// Visible regex-list heights for the current terminal size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegexScrollBounds {
    pub tablet_rows: usize,
    pub waystone_rows: usize,
    pub vendor_rows: usize,
    pub vendor_total: usize,
    pub poe1_gems_rows: usize,
    pub poe1_gems_columns: usize,
    pub poe1_maps_rows: usize,
    pub poe1_vendor_rows: usize,
}

/// The gem list uses two columns when the popup has room for full gem names.
fn poe1_gem_columns(width: u16) -> usize {
    if width >= 72 { 2 } else { 1 }
}

/// Pure layout calculation used by the TUI loop to keep scroll positions inside the real lists.
pub fn regex_scroll_bounds(state: &AppState, width: u16, height: u16) -> RegexScrollBounds {
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return RegexScrollBounds::default();
    }
    let area = Rect::new(0, 0, width, height);
    let inner = Block::bordered().inner(tablets_popup_rect(area));
    if inner.width < 20 || inner.height < 8 {
        return RegexScrollBounds::default();
    }
    let wide = inner.width >= 80;
    let tablet_controls = if wide { 4 } else { 6 };
    let tablet_search = if wide { 2 } else { 3 };
    let tablet_rows = list_body_rows(inner, 1 + 4 + tablet_controls + tablet_search + 1);
    let waystone_controls = if wide { 7 } else { 9 };
    let waystone_rows = list_body_rows(inner, 1 + 4 + waystone_controls + 1);
    let vendor_controls = if wide { 4 } else { 5 };
    let vendor_rows = list_body_rows(inner, 1 + 4 + vendor_controls + 1);
    let vendor_total = vendor_rows_at(vendor_columns(inner.width), &state.vendor_search).len();
    let poe1_gems_controls = if wide { 4 } else { 6 };
    let poe1_gems_rows = list_body_rows(inner, 1 + 4 + poe1_gems_controls + 1 + 1);
    let poe1_gems_columns = poe1_gem_columns(inner.width);
    let poe1_maps_controls = if wide { 10 } else { 22 };
    let poe1_maps_rows = list_body_rows(inner, 1 + 4 + poe1_maps_controls + 1 + 1);
    let poe1_vendor_rows = inner.height.saturating_sub(7) as usize;
    RegexScrollBounds {
        tablet_rows,
        waystone_rows,
        vendor_rows,
        vendor_total,
        poe1_gems_rows,
        poe1_gems_columns,
        poe1_maps_rows,
        poe1_vendor_rows,
    }
}

fn list_body_rows(inner: Rect, fixed_height: u16) -> usize {
    // Subtract the fixed rows and the one-line column header.
    inner.height.saturating_sub(fixed_height).saturating_sub(1) as usize
}

fn vendor_columns(width: u16) -> usize {
    if width >= 96 {
        3
    } else if width >= 64 {
        2
    } else {
        1
    }
}

/// Popups whose text must stay above item images./// Popups whose text must stay above item images.
fn popup_rects(state: &AppState, area: Rect) -> Vec<Rect> {
    let mut rects = Vec::new();
    if state.filters_open {
        rects.push(filters_popup_rect(area));
    }
    if state.settings_open {
        rects.push(settings_popup_rect(area));
    }
    if state.tracker_open {
        rects.push(tracker_popup_rect(area));
    }
    if state.league_picker_open {
        rects.push(league_picker_popup_rect(area, state.leagues.len()));
    }
    if state.regex_open {
        rects.push(tablets_popup_rect(area));
    }
    if state.saved_regex_open {
        rects.push(saved_regex_popup_rect(area, state.saved_regexes.len()));
    }
    rects
}

/// Reveal the category name that the icon replaced while the mouse is over it. Drawn last so it is
/// above the grid, and never over a popup or error overlay.
fn render_breakdown_tooltip(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    if state.filters_open
        || state.settings_open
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

/// Show the total value of the tab chip under the mouse. Drawn last so it sits above the tabs and
/// their neighbours, and hidden while any popup or error overlay is open.
fn render_chip_tooltip(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    if state.filters_open
        || state.settings_open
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
fn chip_total_chaos(state: &AppState, tab: Option<&str>) -> f64 {
    state
        .view_items()
        .iter()
        .filter(|item| tab.is_none_or(|tab| item.tab == tab))
        .map(|item| item.total_chaos())
        .sum()
}

/// One-line tooltip just below the icon, flipped above at the bottom edge and clamped on the right.
fn tooltip_rect(anchor: Rect, width: u16, area: Rect) -> Rect {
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

fn render_too_small(area: Rect, frame: &mut Frame<'_>) {
    let lines = vec![
        Line::from(Span::styled(
            "Terminal too small",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!(
            "minimum {}×{}, current {}×{}",
            MIN_WIDTH, MIN_HEIGHT, area.width, area.height
        )),
        Line::from("Resize the terminal to continue."),
    ];
    let block = Block::bordered().title(" wealthytui ");
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .alignment(Alignment::Center),
        area,
    );
}

fn render_wealth(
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

fn render_chart(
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
        if state.filters_open || state.settings_open || state.status_error.is_some() {
            None
        } else {
            state.hovered_chart.as_ref()
        },
    );
}

/// Fades green (rising) through amber (flat) into red (falling), so turns on the line are a
/// gradient instead of a hard colour boundary. Brightness increases with height so the filled
/// area does not become one flat block.
fn trend_colour(trend: f64, brightness: f64) -> Color {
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
fn braille_bit(column: u16, row: u16) -> u8 {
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
fn sample_value(values: &[(f64, f64)], progress: f64) -> f64 {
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
struct BrailleArea<'a> {
    values: &'a [(f64, f64)],
    min_y: f64,
    max_y: f64,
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
        let value_at = |column: f64| -> f64 {
            let progress = if sub_width > 1 {
                column / (sub_width - 1) as f64
            } else {
                0.0
            };
            sample_value(self.values, progress)
        };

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

        // A centred slope over a few sub-columns makes the colour cross-fade over roughly two
        // cells around a peak or a trough instead of switching at a single column.
        let fade = 5.0;
        let unit = span / (sub_height - 1) as f64;
        let trends: Vec<f64> = (0..width)
            .map(|cell| {
                let center = cell as f64 * 2.0 + 0.5;
                let left = (center - fade).max(0.0);
                let right = (center + fade).min((sub_width - 1) as f64);
                let slope = (value_at(right) - value_at(left)) / (right - left).max(1.0);
                (slope / unit / 0.25).clamp(-1.0, 1.0)
            })
            .collect();

        let rows = height.saturating_sub(1).max(1) as f64;
        for (index, mask) in dots.iter().enumerate() {
            if *mask == 0 {
                continue;
            }
            let row = index / width;
            let column = index % width;
            let cell = &mut buf[(area.x + column as u16, area.y + row as u16)];
            cell.set_char(char::from_u32(0x2800 + u32::from(*mask)).unwrap_or(' '));
            cell.set_fg(trend_colour(trends[column], 1.0 - row as f64 / rows));
        }
    }
}

/// A line-only braille chart for price history. Unlike the wealth area chart it does not fill
/// every column down to the baseline, so a nearly flat series still reads as a line.
struct BrailleLine<'a> {
    values: &'a [(f64, f64)],
    min_y: f64,
    max_y: f64,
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
        let value_at = |column: f64| -> f64 {
            let progress = if sub_width > 1 {
                column / (sub_width - 1) as f64
            } else {
                0.0
            };
            sample_value(self.values, progress)
        };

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

        let fade = 5.0;
        let unit = span / (sub_height - 1) as f64;
        let trends: Vec<f64> = (0..width)
            .map(|cell| {
                let center = cell as f64 * 2.0 + 0.5;
                let left = (center - fade).max(0.0);
                let right = (center + fade).min((sub_width - 1) as f64);
                let slope = (value_at(right) - value_at(left)) / (right - left).max(1.0);
                (slope / unit / 0.25).clamp(-1.0, 1.0)
            })
            .collect();
        for (index, mask) in dots.iter().enumerate() {
            if *mask == 0 {
                continue;
            }
            let row = index / width;
            let column = index % width;
            let cell = &mut buf[(area.x + column as u16, area.y + row as u16)];
            cell.set_char(char::from_u32(0x2800 + u32::from(*mask)).unwrap_or(' '));
            cell.set_fg(trend_colour(trends[column], 1.0));
        }
    }
}

/// Draws one vertical column per hourly rate sample. Columns sit on a baseline (zero when the
/// chart spans it) and keep a blank cell between neighbours whenever the width allows. The colours
/// use the same green/amber/red gradient and vertical brightness falloff as the Total area, so the
/// two chart modes still look like one component.
struct BrailleColumns<'a> {
    values: &'a [(f64, f64)],
    min_y: f64,
    max_y: f64,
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
        for (index, mask) in dots.iter().enumerate() {
            if *mask == 0 {
                continue;
            }
            let row = index / width;
            let column = index % width;
            let cell = &mut buf[(area.x + column as u16, area.y + row as u16)];
            cell.set_char(char::from_u32(0x2800 + u32::from(*mask)).unwrap_or(' '));
            cell.set_fg(trend_colour(trends[column], 1.0 - row as f64 / rows));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_braille_area(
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
fn cursor_tooltip_rect(area: Rect, column: u16, row: u16, width: u16) -> Rect {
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

fn render_breakdown(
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
fn breakdown_icon_height(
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

fn breakdown_value(slice: &CategorySlice, mode: BreakdownMode, rate: f64) -> String {
    match mode {
        BreakdownMode::Divines => money::format_value(slice.chaos, rate),
        BreakdownMode::Percentage => format_percent(slice.share),
    }
}

fn render_slice(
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

struct Chip {
    label: String,
    selected: bool,
    colour: Option<Color>,
    action: Action,
    /// True when this tab is in the tracked set (drawn underlined).
    tracked: bool,
}

fn chip(label: String, selected: bool, colour: Option<Color>, action: Action) -> Chip {
    Chip {
        label,
        selected,
        colour,
        action,
        tracked: false,
    }
}

/// The chips in draw order. One source for `chip_rows` and `render_tabs` so hit rects line up.
fn chip_list(state: &AppState) -> Vec<Chip> {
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

fn chip_rows(state: &AppState, width: usize) -> Vec<Vec<(usize, u16)>> {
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

fn chip_label(chip: &Chip) -> String {
    if chip.selected {
        format!("▸{}", chip.label)
    } else {
        format!(" {} ", chip.label)
    }
}

fn render_tabs(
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

fn render_toolbar(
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

    // Tracking entry point lives in the toolbar, next to Threshold.
    let track = format!(
        "[Track {}/{}]",
        state.tracker.tracked_count(),
        crate::store::MAX_TRACKED_TABS
    );
    let track_width = display_width(&track) as u16;
    let track_y = if x + track_width <= area.x + area.width {
        area.y
    } else if area.height > 1 {
        area.y + 1
    } else {
        area.y
    };
    let track_x = if track_y == area.y { x } else { area.x };
    if track_x + track_width <= area.x + area.width {
        let track_rect = Rect::new(track_x, track_y, track_width, 1);
        frame.render_widget(
            Paragraph::new(track).style(crate::theme::button_style(false)),
            track_rect,
        );
        hits.push(track_rect, Action::ToggleTabTracker);
    }

    // Regex builder for the active game. It follows Track and wraps to the second toolbar row
    // when needed.
    {
        let label = if state.regex_open {
            "[Regex*]"
        } else {
            "[Regex]"
        };
        let width = display_width(label) as u16;
        let (tablet_x, tablet_y) = if track_x + track_width + 1 + width <= area.x + area.width {
            (track_x + track_width + 1, track_y)
        } else if track_y == area.y && area.height > 1 {
            (area.x, area.y + 1)
        } else {
            (area.x, track_y)
        };
        if tablet_y < area.y + area.height && tablet_x + width <= area.x + area.width {
            let rect = Rect::new(tablet_x, tablet_y, width, 1);
            frame.render_widget(
                Paragraph::new(label).style(crate::theme::button_style(false)),
                rect,
            );
            hits.push(rect, Action::ToggleRegex);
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

fn render_table(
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

fn tab_colour(state: &AppState, tab_name: &str) -> Option<Color> {
    state
        .tabs()
        .iter()
        .find(|tab| tab.name == tab_name)
        .and_then(|tab| tab.colour.as_deref())
        .and_then(parse_colour)
}

fn render_snapshots(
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

fn render_price_history(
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

fn render_history_chart(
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

fn render_history_dates(frame: &mut Frame<'_>, area: Rect, history: &PriceHistory) {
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

fn render_history_volumes(frame: &mut Frame<'_>, area: Rect, history: &PriceHistory) {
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

fn render_status(state: &AppState, frame: &mut Frame<'_>, area: Rect) {
    let (text, style) = if let Some(error) = &state.status_error {
        (format!("ERROR: {error}"), Style::default().fg(Color::Red))
    } else if let Some(message) = &state.status_message {
        (message.clone(), Style::default().fg(Color::Yellow))
    } else if let Some(warning) = &state.provider_warning {
        (warning.clone(), Style::default().fg(Color::Yellow))
    } else {
        (
            format!(
                "WealthyTUI · source={} · game={} · league={} · db {}",
                state.source,
                state.game,
                state.league,
                state.database.display()
            ),
            Style::default().fg(Color::Gray),
        )
    };
    let text = truncate_display(&text, area.width as usize);
    frame.render_widget(Paragraph::new(text).style(style), area);
}

fn render_filters(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking anywhere outside the popup closes it.
    hits.push(area, Action::ToggleFilters);
    let rect = filters_popup_rect(area);
    let inner = crate::theme::Popup::new("Filters")
        .with_hint("digits edit · Esc closes")
        .draw(frame, rect);

    let min = if state.filters.min_input.is_empty() {
        format!("{}", state.filters.min_total_chaos)
    } else {
        state.filters.min_input.clone()
    };
    let category = state.filters.category.as_deref().unwrap_or("All");
    let tab = state.filters.tab.as_deref().unwrap_or("All");
    let lines = vec![
        Line::from(Span::styled(
            format!("Min total (chaos): [{min}]"),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("Category:  < {category} >")),
        Line::from(format!("Tab:       < {tab} >")),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    if inner.height >= 5 {
        hits.push(
            Rect::new(inner.x, inner.y + 1, inner.width, 1),
            Action::CycleFilterCategory(1),
        );
        hits.push(
            Rect::new(inner.x, inner.y + 2, inner.width, 1),
            Action::CycleFilterTab(1),
        );
        let y = inner.y + 4;
        let clear = crate::theme::button(frame, inner, inner.x, y, "[Clear]");
        let close_x = inner.x + inner.width.saturating_sub(7);
        let close = crate::theme::button(frame, inner, close_x, y, "[Close]");
        hits.push(clear, Action::ClearFilters);
        hits.push(close, Action::ToggleFilters);
    }
}

fn render_settings(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside the popup closes it without saving.
    hits.push(area, Action::ToggleSettings);
    let rect = settings_popup_rect(area);
    let mut popup = crate::theme::Popup::new("Threshold").with_hint("Save to apply · Esc closes");
    if state.settings_error.is_some() {
        popup = popup.warn();
    }
    let inner = popup.draw(frame, rect);

    let input = if state.settings_input.is_empty() {
        "(no threshold)".to_owned()
    } else {
        state.settings_input.clone()
    };
    let detail = match &state.settings_error {
        Some(error) => Line::from(Span::styled(
            error.clone(),
            Style::default().fg(crate::theme::DANGER),
        )),
        None => Line::from(Span::styled(
            "Items below this value are skipped on the next sync.",
            Style::default().fg(crate::theme::MUTED),
        )),
    };
    let lines = vec![
        Line::from(Span::styled(
            "Minimum stack value (chaos)",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from(format!("[{input}]")),
        Line::from(Span::styled(
            "Blank includes every item.",
            Style::default().fg(crate::theme::MUTED),
        )),
        detail,
        Line::from(""),
        Line::from(""),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    if inner.height >= 6 {
        let y = inner.y + 5;
        let save = crate::theme::button(frame, inner, inner.x, y, "[Save]");
        let clear = crate::theme::button(frame, inner, save.x + save.width + 2, y, "[Clear]");
        let close_x = inner.x + inner.width.saturating_sub(7);
        let close = crate::theme::button(frame, inner, close_x, y, "[Close]");
        hits.push(save, Action::SaveSettings);
        hits.push(clear, Action::ClearThreshold);
        hits.push(close, Action::ToggleSettings);
    }
}

/// The tab tracker popup: every tab of the league with a checkbox, the cap counter and actions.
fn render_tracker(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside closes without saving; the popup itself absorbs clicks and wheel events.
    hits.push(area, Action::ToggleTabTracker);
    let rect = tracker_popup_rect(area);
    hits.push(rect, Action::TrackerScrollTarget);
    let title = if state.tracker_loading {
        "Tracked tabs · reading your tabs…".to_owned()
    } else {
        format!("Tracked tabs · {}", state.tracker.summary())
    };
    let hint = if rect.width < 60 {
        "Click a tab · Save · Esc closes"
    } else {
        "Click a tab to tick it · Save starts a sync · Esc closes"
    };
    let inner = crate::theme::Popup::new(title)
        .with_hint(hint)
        .draw(frame, rect);
    if inner.width < 12 || inner.height < 6 {
        return;
    }

    // League selector: a dropdown-style button that opens the full league list.
    let label = truncate_display(
        &format!("[League: {} ▾]", state.league),
        inner.width as usize,
    );
    let league_button = crate::theme::button(frame, inner, inner.x, inner.y, &label);
    hits.push(league_button, Action::ToggleLeaguePicker);

    let list_top = inner.y + 2;
    let footer = 3u16.min(inner.height.saturating_sub(2));
    let list_height = inner.height.saturating_sub(2 + footer);
    let list_area = Rect::new(inner.x, list_top, inner.width, list_height);

    if state.tracker.tabs.is_empty() {
        let text = if state.tracker_loading {
            "Reading the tab list from Path of Exile…".to_owned()
        } else if state.tracker.hidden_count() > 0 {
            format!(
                "All {} tab(s) are remove-only — click [Show remove-only].",
                state.tracker.hidden_count()
            )
        } else {
            "No tabs read yet — click [Read tabs].".to_owned()
        };
        frame.render_widget(Paragraph::new(text), list_area);
        let mut x = inner.x;
        let y = inner.y + inner.height - 2;
        if !state.tracker_loading {
            let read = crate::theme::button(frame, inner, x, y, "[Read tabs]");
            hits.push(read, Action::TrackerRefresh);
            x += read.width + 2;
        }
        if state.tracker.hidden_count() > 0 {
            let show = crate::theme::button(frame, inner, x, y, "[Show remove-only]");
            hits.push(show, Action::TrackerToggleRemoveOnly);
        }
        return;
    }

    let width = inner.width as usize;
    let mut tracker = state.tracker.clone();
    tracker.clamp_scroll((list_height as usize).max(1));
    // One column for the type hint, wide enough for the longest type in the list.
    let kind_column = tracker
        .tabs
        .iter()
        .map(|tab| {
            if tab.kind.trim().is_empty() {
                0
            } else {
                display_width(&format!("({})", tab.kind))
            }
        })
        .max()
        .unwrap_or(0)
        .min(width.saturating_sub(12));
    for (row, tab) in tracker
        .tabs
        .iter()
        .enumerate()
        .skip(tracker.scroll)
        .take(list_height as usize)
    {
        let y = list_area.y + (row - tracker.scroll) as u16;
        let marker = if tab.tracked { "[x]" } else { "[ ]" };
        let kind = if tab.kind.trim().is_empty() {
            String::new()
        } else {
            format!("({})", tab.kind)
        };
        let name_width = width.saturating_sub(4 + display_width(&kind).max(kind_column) + 2);
        let mut row_style = Style::default();
        if tab.tracked {
            row_style = row_style.add_modifier(Modifier::BOLD);
        }
        if row == tracker.cursor {
            row_style = row_style.add_modifier(Modifier::REVERSED);
        }
        // Match the chip and item-table colour for this tab. The marker and the type hint stay in
        // the row style; only the name carries the provider colour.
        let name_style = match tab.colour.as_deref().and_then(parse_colour) {
            Some(colour) => row_style.fg(colour),
            None => row_style,
        };
        let line = if kind.is_empty() {
            Line::from(vec![
                Span::styled(format!("{marker} "), row_style),
                Span::styled(
                    truncate_display(&tab.name, width.saturating_sub(4)),
                    name_style,
                ),
            ])
        } else {
            Line::from(vec![
                Span::styled(format!("{marker} "), row_style),
                Span::styled(
                    pad_display(&truncate_display(&tab.name, name_width), name_width),
                    name_style,
                ),
                Span::raw(" "),
                Span::styled(kind, row_style),
            ])
        };
        let row_rect = Rect::new(list_area.x, y, list_area.width, 1);
        frame.render_widget(Paragraph::new(line), row_rect);
        hits.push(row_rect, Action::TrackerToggleRow(row));
    }

    let footer_y = inner.y + inner.height - footer;
    let mut summary = if tracker.tracked_count() == 0 {
        "Nothing tracked = syncs read no tabs. Tick up to 10.".to_owned()
    } else {
        format!("Reading: {}", tracker.tracked_names().join(", "))
    };
    if tracker.hidden_count() > 0 {
        summary.push_str(&format!(
            "  ·  {} remove-only hidden",
            tracker.hidden_count()
        ));
    }
    frame.render_widget(
        Paragraph::new(Span::styled(
            truncate_display(&summary, width),
            Style::default().fg(crate::theme::MUTED),
        )),
        Rect::new(inner.x, footer_y, inner.width, 1),
    );

    // Clickable actions, all on one row for the primary actions. The keyboard equivalents stay
    // available but are intentionally not advertised as shortcut labels.
    let row_one: [(&str, Action); 2] = [
        ("[Save]", Action::TrackerSave),
        ("[Clear all]", Action::TrackerClear),
    ];
    let row_two_label = if tracker.hide_remove_only {
        "[Show remove-only]"
    } else {
        "[Hide remove-only]"
    };
    let row_two: [(&str, Action); 2] = [
        (row_two_label, Action::TrackerToggleRemoveOnly),
        ("[Close]", Action::ToggleTabTracker),
    ];
    for (row, actions) in [(footer_y + 1, &row_one[..]), (footer_y + 2, &row_two[..])] {
        if row >= inner.y + inner.height {
            break;
        }
        let mut x = inner.x;
        for (label, action) in actions {
            let label_width = display_width(label) as u16;
            if x + label_width > inner.x + inner.width {
                break;
            }
            let action_rect = crate::theme::button(frame, inner, x, row, label);
            hits.push(action_rect, action.clone());
            x += label_width + 2;
        }
    }
}

fn render_regex(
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

fn render_regex_tabs(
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

fn render_regex_footer(state: &AppState, frame: &mut Frame<'_>, area: Rect, counts: &str) {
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

fn render_saved_regex(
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

fn render_waystones(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    hits.push(area, Action::RegexClose);
    let rect = tablets_popup_rect(area);
    hits.push(rect, Action::RegexNoop);
    let title = match &state.waystone_catalog {
        Some(catalog) if catalog.patch == "local" => "Waystones · local data".to_owned(),
        Some(catalog) => format!("Waystones · {}", catalog.patch),
        None => "Waystones".to_owned(),
    };
    let hint = if state.tablet_local {
        "Local data folder · Refresh re-reads it"
    } else if state.tablet_stale {
        "Cached data · Refresh to try again"
    } else {
        "Click the regex to copy · / search · Refresh updates data"
    };
    let inner = crate::theme::Popup::new(title)
        .with_hint(hint)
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
    let Some(catalog) = &state.waystone_catalog else {
        frame.render_widget(
            Paragraph::new("Loading regex data from poe2.re…")
                .style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    };

    let wide = inner.width >= 80;
    let controls_height = if wide { 7 } else { 9 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Length(controls_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);

    // Output.
    let output = chunks[1];
    let regex = state.waystone_builder.build_regex(catalog);
    let length = regex.chars().count();
    frame.render_widget(
        Paragraph::new("Regex").style(crate::theme::panel_title("Regex")),
        Rect::new(output.x, output.y, 5, 1),
    );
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
        Rect::new(output.x + 6, output.y, 10, 1),
    );
    let copy = crate::theme::button(
        frame,
        output,
        output.x + output.width.saturating_sub(6),
        output.y,
        "[Copy]",
    );
    hits.push(copy, Action::RegexCopy);
    let regex_area = Rect::new(
        output.x,
        output.y + 1,
        output.width,
        output.height.saturating_sub(1),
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
        Paragraph::new(if regex.is_empty() {
            "Choose a rarity, tier, state, yield value or modifier."
        } else {
            regex.as_str()
        })
        .wrap(Wrap { trim: false })
        .style(regex_style),
        regex_area,
    );
    hits.push(regex_area, Action::RegexCopy);

    // Controls.
    let controls = chunks[2];
    let x = controls.x;
    let mut y = controls.y;
    let width = controls.width;

    frame.render_widget(
        Paragraph::new("Rarity").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 6, 1),
    );
    let rarity_items = vec![
        (
            "Rare".to_owned(),
            state.waystone_builder.rarities.rare,
            Action::WaystoneToggleRarity(TabletRarity::Rare),
        ),
        (
            "Magic".to_owned(),
            state.waystone_builder.rarities.magic,
            Action::WaystoneToggleRarity(TabletRarity::Magic),
        ),
        (
            "Normal".to_owned(),
            state.waystone_builder.rarities.normal,
            Action::WaystoneToggleRarity(TabletRarity::Normal),
        ),
    ];
    render_toggle_row(
        frame,
        hits,
        x + 7,
        y,
        width.saturating_sub(7),
        &rarity_items,
    );
    y += 1;

    frame.render_widget(
        Paragraph::new("State").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 5, 1),
    );
    let state_items = vec![
        (
            "Corr".to_owned(),
            state.waystone_builder.state.corrupted,
            Action::WaystoneToggleState(WaystoneState::Corrupted),
        ),
        (
            "Uncorr".to_owned(),
            state.waystone_builder.state.uncorrupted,
            Action::WaystoneToggleState(WaystoneState::Uncorrupted),
        ),
        (
            "Delir".to_owned(),
            state.waystone_builder.state.delirious,
            Action::WaystoneToggleState(WaystoneState::Delirious),
        ),
        (
            "R10".to_owned(),
            state.waystone_builder.round10,
            Action::WaystoneToggleRound10,
        ),
    ];
    render_toggle_row(frame, hits, x + 6, y, width.saturating_sub(6), &state_items);
    y += 1;

    // Tier and revives are two compact steppers.
    frame.render_widget(
        Paragraph::new("Tier").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 4, 1),
    );
    let mut sx = x + 5;
    sx += draw_stepper(
        frame,
        hits,
        controls,
        (sx, y),
        state.waystone_builder.tier_min,
        Action::WaystoneTierStep(WaystoneTierField::Min, -1),
        Action::WaystoneTierStep(WaystoneTierField::Min, 1),
    );
    frame.render_widget(
        Paragraph::new("to").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(sx + 1, y, 2, 1),
    );
    sx += 4;
    let _ = draw_stepper(
        frame,
        hits,
        controls,
        (sx, y),
        state.waystone_builder.tier_max,
        Action::WaystoneTierStep(WaystoneTierField::Max, -1),
        Action::WaystoneTierStep(WaystoneTierField::Max, 1),
    );
    y += 1;

    frame.render_widget(
        Paragraph::new("Revives").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 7, 1),
    );
    sx = x + 8;
    sx += draw_stepper(
        frame,
        hits,
        controls,
        (sx, y),
        state.waystone_builder.revives_min,
        Action::WaystoneReviveStep(WaystoneReviveField::Min, -1),
        Action::WaystoneReviveStep(WaystoneReviveField::Min, 1),
    );
    frame.render_widget(
        Paragraph::new("to").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(sx + 1, y, 2, 1),
    );
    sx += 4;
    let _ = draw_stepper(
        frame,
        hits,
        controls,
        (sx, y),
        state.waystone_builder.revives_max,
        Action::WaystoneReviveStep(WaystoneReviveField::Max, -1),
        Action::WaystoneReviveStep(WaystoneReviveField::Max, 1),
    );
    y += 1;

    // Yield fields.
    let stats = [
        (WaystoneNumberField::ItemRarity, "IIR"),
        (WaystoneNumberField::PackSize, "Pack"),
        (WaystoneNumberField::MonsterRarity, "Rar"),
        (WaystoneNumberField::MonsterEffectiveness, "Eff"),
        (WaystoneNumberField::WaystoneDropChance, "Drop"),
    ];
    if wide {
        draw_stat_row(state, hits, frame, x, y, width, &stats);
        y += 1;
    } else {
        draw_stat_row(state, hits, frame, x, y, width, &stats[..3]);
        y += 1;
        draw_stat_row(state, hits, frame, x, y, width, &stats[3..]);
        y += 1;
    }

    // Wanted/unwanted target and match mode.
    frame.render_widget(
        Paragraph::new("Mods").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 4, 1),
    );
    let target_items = vec![
        (
            "Wanted".to_owned(),
            state.waystone_target == WaystoneTarget::Wanted,
            Action::WaystoneSetTarget(WaystoneTarget::Wanted),
        ),
        (
            "Unwanted".to_owned(),
            state.waystone_target == WaystoneTarget::Unwanted,
            Action::WaystoneSetTarget(WaystoneTarget::Unwanted),
        ),
    ];
    render_toggle_row(
        frame,
        hits,
        x + 5,
        y,
        width.saturating_sub(5),
        &target_items,
    );
    if wide {
        let match_items = vec![
            (
                "Any".to_owned(),
                state.waystone_builder.wanted_match == crate::waystones::WaystoneMatch::Any,
                Action::WaystoneSetMatch(crate::waystones::WaystoneMatch::Any),
            ),
            (
                "All".to_owned(),
                state.waystone_builder.wanted_match == crate::waystones::WaystoneMatch::All,
                Action::WaystoneSetMatch(crate::waystones::WaystoneMatch::All),
            ),
        ];
        frame.render_widget(
            Paragraph::new("Match").style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(x + 24, y, 5, 1),
        );
        render_toggle_row(
            frame,
            hits,
            x + 30,
            y,
            width.saturating_sub(30),
            &match_items,
        );
        let clear =
            crate::theme::button(frame, controls, x + width.saturating_sub(7), y, "[Clear]");
        hits.push(clear, Action::WaystoneClear);
    } else {
        y += 1;
        let match_items = vec![
            (
                "Any".to_owned(),
                state.waystone_builder.wanted_match == crate::waystones::WaystoneMatch::Any,
                Action::WaystoneSetMatch(crate::waystones::WaystoneMatch::Any),
            ),
            (
                "All".to_owned(),
                state.waystone_builder.wanted_match == crate::waystones::WaystoneMatch::All,
                Action::WaystoneSetMatch(crate::waystones::WaystoneMatch::All),
            ),
        ];
        frame.render_widget(
            Paragraph::new("Match").style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(x, y, 5, 1),
        );
        render_toggle_row(frame, hits, x + 6, y, 14, &match_items);
        let clear =
            crate::theme::button(frame, controls, x + width.saturating_sub(7), y, "[Clear]");
        hits.push(clear, Action::WaystoneClear);
    }
    y += 1;

    // Search.
    let search_text = format!(
        "[Search: {} ]",
        if state.waystone_search.is_empty() {
            "…".to_owned()
        } else {
            state.waystone_search.clone()
        }
    );
    let search_text = truncate_display(&search_text, width as usize);
    let search_rect = Rect::new(x, y, display_width(&search_text) as u16, 1);
    let search_style = if state.waystone_search_focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        crate::theme::button_style(false)
    };
    frame.render_widget(Paragraph::new(search_text).style(search_style), search_rect);
    hits.push(search_rect, Action::WaystoneFocusSearch);

    // List.
    let list_area = chunks[3];
    let rows = catalog.visible(&state.waystone_search, None);
    let header = format!(
        "    Value     Modifier                                      {}",
        state.waystone_target.label()
    );
    frame.render_widget(
        Paragraph::new(truncate_display(&header, list_area.width as usize))
            .style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(list_area.x, list_area.y, list_area.width, 1),
    );
    let body = Rect::new(
        list_area.x,
        list_area.y + 1,
        list_area.width,
        list_area.height.saturating_sub(1),
    );
    hits.push(body, Action::WaystoneScrollTarget);
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No waystone modifiers match this search.")
                .style(Style::default().fg(crate::theme::MUTED)),
            body,
        );
    } else {
        let body_height = body.height as usize;
        let scroll = state
            .waystone_scroll
            .min(rows.len().saturating_sub(body_height));
        for (offset, token) in rows.iter().skip(scroll).take(body_height).enumerate() {
            let row_y = body.y + offset as u16;
            let wanted = state.waystone_builder.is_wanted(token.id);
            let unwanted = state.waystone_builder.is_unwanted(token.id);
            let selected_in_target = match state.waystone_target {
                WaystoneTarget::Wanted => wanted,
                WaystoneTarget::Unwanted => unwanted,
            };
            let marker = if selected_in_target {
                "[x]"
            } else if wanted || unwanted {
                "[o]"
            } else {
                "[ ]"
            };
            let tier_colour = waystone_tier_colour(&token.tags);
            let style = if selected_in_target {
                Style::default()
                    .fg(crate::theme::ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else if wanted || unwanted {
                Style::default()
                    .fg(tier_colour)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(tier_colour)
            };
            let row_rect = Rect::new(body.x, row_y, body.width, 1);
            frame.render_widget(Paragraph::new(marker).style(style), row_rect);
            let show_value = selected_in_target && !token.ranges.is_empty();
            // Wide enough for three-digit ranges such as [80-300] and [100-300].
            let value_width = 9;
            let text_x = body.x + 4 + value_width + 1;
            let text_width = body.width.saturating_sub(text_x.saturating_sub(body.x));
            frame.render_widget(
                Paragraph::new(truncate_display(&token.display_text(), text_width as usize))
                    .style(style),
                Rect::new(text_x, row_y, text_width, 1),
            );
            if show_value {
                let box_x = body.x + 4;
                let focus = state.waystone_value_focus == Some((state.waystone_target, token.id));
                let current = match state.waystone_target {
                    WaystoneTarget::Wanted => state.waystone_builder.wanted_value(token.id),
                    WaystoneTarget::Unwanted => state.waystone_builder.unwanted_value(token.id),
                };
                let value_text = if focus {
                    format!("[{:<3}_]", state.waystone_value_input)
                } else {
                    current
                        .map(|value| format!("[{value:>3} ]"))
                        .unwrap_or_else(|| {
                            token
                                .ranges
                                .first()
                                .map(|(min, max)| format!("[{min}-{max}]"))
                                .unwrap_or_else(|| "[    ]".to_owned())
                        })
                };
                let value_style = if focus || current.is_some() {
                    Style::default()
                        .fg(crate::theme::ACCENT)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(crate::theme::MUTED)
                };
                frame.render_widget(
                    Paragraph::new(truncate_display(&value_text, value_width as usize))
                        .style(value_style),
                    Rect::new(box_x, row_y, value_width, 1),
                );
                hits.push(
                    Rect::new(box_x, row_y, value_width, 1),
                    Action::WaystoneFocusValue(token.id),
                );
            }
            hits.push(row_rect, Action::WaystoneToggleMod(token.id));
        }
    }

    let footer = chunks[4];
    let wanted = state.waystone_builder.wanted.len();
    let unwanted = state.waystone_builder.unwanted.len();
    let mod_word = if rows.len() == 1 { "mod" } else { "mods" };
    let footer_text = format!(
        "{} {} · {wanted} wanted · {unwanted} unwanted",
        rows.len(),
        mod_word
    );
    render_regex_footer(state, frame, footer, &footer_text);
}

fn tag_colour(tag: &str) -> Color {
    match tag {
        "expedition" => Color::LightYellow,
        "ritual" => Color::LightGreen,
        "abyss" => Color::Magenta,
        "delirium" => Color::LightMagenta,
        "map_boss" => Color::LightRed,
        "incursion" => Color::LightBlue,
        "breach" => Color::Red,
        "default" => Color::Gray,
        _ => Color::Gray,
    }
}

/// Colour a waystone modifier by the lowest tier band it can appear in. A mod available at every
/// tier is white; a medium-only mod is yellow; high and highest are red.
fn waystone_tier_colour(tags: &[String]) -> Color {
    let has = |tag: &str| tags.iter().any(|value| value == tag);
    if has("map_key_low") {
        Color::White
    } else if has("map_key_medium") {
        Color::Yellow
    } else if has("map_key_high") || has("map_key_highest") {
        crate::theme::DANGER
    } else {
        crate::theme::MUTED
    }
}

fn vendor_section_colour(section: VendorSection) -> Color {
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

fn draw_stepper(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    area: Rect,
    pos: (u16, u16),
    value: u8,
    minus: Action,
    plus: Action,
) -> u16 {
    let (x, y) = pos;
    let minus_rect = crate::theme::button(frame, area, x, y, "[-]");
    hits.push(minus_rect, minus);
    frame.render_widget(
        Paragraph::new(format!(" {value:<2}")).style(
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(x + 3, y, 3, 1),
    );
    let plus_rect = crate::theme::button(frame, area, x + 7, y, "[+]");
    hits.push(plus_rect, plus);
    10
}

fn draw_stat_row(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    x: u16,
    y: u16,
    max_width: u16,
    fields: &[(WaystoneNumberField, &str)],
) {
    let mut cursor = x;
    for (field, label) in fields {
        let label_width = display_width(label) as u16 + 1;
        if cursor + label_width + 6 > x + max_width {
            break;
        }
        frame.render_widget(
            Paragraph::new(format!("{label} ")).style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(cursor, y, label_width, 1),
        );
        cursor += label_width;
        let focused = state.waystone_number_focus == Some(*field);
        let value = waystone_stat_text(state, *field);
        let text = if focused {
            format!("[{:<3}_]", state.waystone_number_input)
        } else if value.is_empty() {
            "[    ]".to_owned()
        } else {
            format!("[{value:>3} ]")
        };
        let style = if focused || !value.is_empty() {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(crate::theme::MUTED)
        };
        frame.render_widget(
            Paragraph::new(text).style(style),
            Rect::new(cursor, y, 6, 1),
        );
        hits.push(
            Rect::new(cursor, y, 6, 1),
            Action::WaystoneFocusNumber(*field),
        );
        cursor += 7;
    }
}

fn waystone_stat_text(state: &AppState, field: WaystoneNumberField) -> String {
    match field {
        WaystoneNumberField::ItemRarity => state.waystone_builder.stats.item_rarity.clone(),
        WaystoneNumberField::PackSize => state.waystone_builder.stats.pack_size.clone(),
        WaystoneNumberField::MonsterRarity => state.waystone_builder.stats.monster_rarity.clone(),
        WaystoneNumberField::MonsterEffectiveness => {
            state.waystone_builder.stats.monster_effectiveness.clone()
        }
        WaystoneNumberField::WaystoneDropChance => {
            state.waystone_builder.stats.waystone_drop_chance.clone()
        }
    }
}

fn render_vendor(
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
    let controls_height = if wide { 4 } else { 5 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Length(controls_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);

    // Output.
    let output = chunks[1];
    let regex = state.vendor_builder.build_regex();
    let length = regex.chars().count();
    frame.render_widget(
        Paragraph::new("Regex").style(crate::theme::panel_title("Regex")),
        Rect::new(output.x, output.y, 5, 1),
    );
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
        Rect::new(output.x + 6, output.y, 10, 1),
    );
    let copy = crate::theme::button(
        frame,
        output,
        output.x + output.width.saturating_sub(6),
        output.y,
        "[Copy]",
    );
    hits.push(copy, Action::RegexCopy);
    let regex_area = Rect::new(
        output.x,
        output.y + 1,
        output.width,
        output.height.saturating_sub(1),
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
        Paragraph::new(if regex.is_empty() {
            "Choose at least one vendor condition."
        } else {
            regex.as_str()
        })
        .wrap(Wrap { trim: false })
        .style(regex_style),
        regex_area,
    );
    hits.push(regex_area, Action::RegexCopy);

    // Group selector and condition.
    let controls = chunks[2];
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
    let clear = crate::theme::button(frame, controls, x + width.saturating_sub(7), y, "[Clear]");
    hits.push(clear, Action::VendorClear);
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
    let list_area = chunks[3];
    frame.render_widget(
        Paragraph::new(" Conditions").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(list_area.x, list_area.y, list_area.width, 1),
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

fn draw_vendor_level(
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
enum VendorRow {
    Section(VendorSection),
    Toggles(Vec<VendorToggle>),
}

fn vendor_rows_at(columns: usize, search: &str) -> Vec<VendorRow> {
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

fn render_tablets(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // Clicking outside closes; the popup absorbs clicks and wheel events.
    hits.push(area, Action::RegexClose);
    let rect = tablets_popup_rect(area);
    hits.push(rect, Action::RegexNoop);
    let title = match &state.tablet_catalog {
        Some(catalog) if catalog.patch == "local" => "Tablets · local data".to_owned(),
        Some(catalog) => format!("Tablets · {}", catalog.patch),
        None => "Tablets".to_owned(),
    };
    let hint = if state.tablet_local {
        "Local data folder · Refresh re-reads it"
    } else if state.tablet_stale {
        "Cached data · Refresh to try again"
    } else {
        "Click the regex to copy · / search · Refresh updates data"
    };
    let inner = crate::theme::Popup::new(title)
        .with_hint(hint)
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

    if let Some(error) = &state.tablet_error {
        let text_area = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(2),
        );
        frame.render_widget(
            Paragraph::new(error.as_str())
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(crate::theme::DANGER)),
            text_area,
        );
        let retry =
            crate::theme::button(frame, inner, inner.x, bottom.saturating_sub(1), "[Retry]");
        hits.push(retry, Action::RegexRetry);
        return;
    }
    let Some(catalog) = &state.tablet_catalog else {
        frame.render_widget(
            Paragraph::new("Loading regex data from poe2.re…")
                .style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    };

    let wide = inner.width >= 80;
    let controls_height = if wide { 4 } else { 6 };
    let search_height = if wide { 2 } else { 3 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Length(controls_height),
        Constraint::Length(search_height),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let output = chunks[1];
    let regex = state.tablet_builder.build_regex(catalog);
    let length = regex.chars().count();
    frame.render_widget(
        Paragraph::new("Regex").style(crate::theme::panel_title("Regex")),
        Rect::new(output.x, output.y, 5, 1),
    );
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
        Rect::new(output.x + 6, output.y, 10, 1),
    );
    let copy = crate::theme::button(
        frame,
        output,
        output.x + output.width.saturating_sub(6),
        output.y,
        "[Copy]",
    );
    hits.push(copy, Action::RegexCopy);
    let regex_area = Rect::new(
        output.x,
        output.y + 1,
        output.width,
        output.height.saturating_sub(1),
    );
    let regex_text = if regex.is_empty() {
        "Choose a rarity, type, uses or modifier to build a regex.".to_owned()
    } else {
        regex
    };
    let regex_style = if length == 0 {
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
        Paragraph::new(regex_text)
            .wrap(Wrap { trim: false })
            .style(regex_style),
        regex_area,
    );
    // Clicking the generated string copies it, matching the "click result" habit from the site.
    hits.push(regex_area, Action::RegexCopy);

    // Controls: rarity, tablet type, uses, match mode and clear.
    let controls = chunks[2];
    let mut y = controls.y;
    let x = controls.x;
    let width = controls.width;
    frame.render_widget(
        Paragraph::new("Rarity").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 6, 1),
    );
    let rarity_items = vec![
        (
            "Rare".to_owned(),
            state.tablet_builder.rarities.rare,
            Action::TabletToggleRarity(TabletRarity::Rare),
        ),
        (
            "Magic".to_owned(),
            state.tablet_builder.rarities.magic,
            Action::TabletToggleRarity(TabletRarity::Magic),
        ),
        (
            "Normal".to_owned(),
            state.tablet_builder.rarities.normal,
            Action::TabletToggleRarity(TabletRarity::Normal),
        ),
    ];
    render_toggle_row(
        frame,
        hits,
        x + 7,
        y,
        width.saturating_sub(7),
        &rarity_items,
    );
    y += 1;

    frame.render_widget(
        Paragraph::new("Type").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 4, 1),
    );
    let type_items = vec![
        (
            "Irr".to_owned(),
            state.tablet_builder.types.irradiated,
            Action::TabletToggleType(TabletType::Irradiated),
        ),
        (
            "Ritual".to_owned(),
            state.tablet_builder.types.ritual,
            Action::TabletToggleType(TabletType::Ritual),
        ),
        (
            "Delir".to_owned(),
            state.tablet_builder.types.delirium,
            Action::TabletToggleType(TabletType::Delirium),
        ),
        (
            "Breach".to_owned(),
            state.tablet_builder.types.breach,
            Action::TabletToggleType(TabletType::Breach),
        ),
        (
            "Abyss".to_owned(),
            state.tablet_builder.types.abyss,
            Action::TabletToggleType(TabletType::Abyss),
        ),
        (
            "Temple".to_owned(),
            state.tablet_builder.types.temple,
            Action::TabletToggleType(TabletType::Temple),
        ),
        (
            "Overseer".to_owned(),
            state.tablet_builder.types.overseer,
            Action::TabletToggleType(TabletType::Overseer),
        ),
        (
            "Exp".to_owned(),
            state.tablet_builder.types.expedition,
            Action::TabletToggleType(TabletType::Expedition),
        ),
    ];
    if wide {
        render_toggle_row(frame, hits, x + 5, y, width.saturating_sub(5), &type_items);
        y += 1;
    } else {
        render_toggle_row(
            frame,
            hits,
            x + 5,
            y,
            width.saturating_sub(5),
            &type_items[..4],
        );
        y += 1;
        render_toggle_row(frame, hits, x, y, width, &type_items[4..]);
        y += 1;
    }

    frame.render_widget(
        Paragraph::new("Uses").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x, y, 4, 1),
    );
    let minus = crate::theme::button(frame, controls, x + 5, y, "[-]");
    hits.push(minus, Action::TabletUsesStep(-1));
    let uses_text = state
        .tablet_builder
        .min_uses
        .map(|value| value.to_string())
        .unwrap_or_else(|| "--".to_owned());
    frame.render_widget(
        Paragraph::new(format!(" {uses_text} ")).style(
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(x + 9, y, 4, 1),
    );
    let plus = crate::theme::button(frame, controls, x + 13, y, "[+]");
    hits.push(plus, Action::TabletUsesStep(1));

    let match_items = vec![
        (
            "Any".to_owned(),
            !state.tablet_builder.match_all,
            Action::TabletSetMatchAll(false),
        ),
        (
            "All".to_owned(),
            state.tablet_builder.match_all,
            Action::TabletSetMatchAll(true),
        ),
        (
            "R10".to_owned(),
            state.tablet_builder.round10,
            Action::TabletToggleRound10,
        ),
    ];
    frame.render_widget(
        Paragraph::new("Match").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(x + 18, y, 5, 1),
    );
    render_toggle_row(
        frame,
        hits,
        x + 24,
        y,
        width.saturating_sub(24),
        &match_items,
    );
    if wide {
        let clear =
            crate::theme::button(frame, controls, x + width.saturating_sub(7), y, "[Clear]");
        hits.push(clear, Action::TabletClear);
    } else {
        y += 1;
        let clear = crate::theme::button(frame, controls, x, y, "[Clear]");
        hits.push(clear, Action::TabletClear);
    }

    // Search and tag chips.
    let search_row = chunks[3];
    let search_text = format!(
        "[Search: {} ]",
        if state.tablet_search.is_empty() {
            "…".to_owned()
        } else {
            state.tablet_search.clone()
        }
    );
    let search_text = truncate_display(&search_text, search_row.width as usize);
    let search_rect = Rect::new(
        search_row.x,
        search_row.y,
        display_width(&search_text) as u16,
        1,
    );
    let search_style = if state.tablet_search_focused {
        Style::default()
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        crate::theme::button_style(false)
    };
    frame.render_widget(Paragraph::new(search_text).style(search_style), search_rect);
    hits.push(search_rect, Action::TabletFocusSearch);

    let mut tag_items = vec![(
        "All".to_owned(),
        state.tablet_tag.is_none(),
        Action::TabletSetTag(None),
    )];
    for tag in KNOWN_TAGS {
        tag_items.push((
            tablet_tag_short(tag).to_owned(),
            state.tablet_tag.as_deref() == Some(tag),
            Action::TabletSetTag(Some(tag.to_owned())),
        ));
    }
    let tag_y = search_row.y + 1;
    if wide {
        render_toggle_row(
            frame,
            hits,
            search_row.x,
            tag_y,
            search_row.width,
            &tag_items,
        );
    } else {
        render_toggle_row(
            frame,
            hits,
            search_row.x,
            tag_y,
            search_row.width,
            &tag_items[..5],
        );
        render_toggle_row(
            frame,
            hits,
            search_row.x,
            tag_y + 1,
            search_row.width,
            &tag_items[5..],
        );
    }

    // The modifier list.
    let list_area = chunks[4];
    let rows = catalog.visible_for(
        &state.tablet_search,
        state.tablet_tag.as_deref(),
        state.tablet_builder.types,
    );
    frame.render_widget(
        Paragraph::new("    Modifier").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(list_area.x, list_area.y, list_area.width, 1),
    );
    let body = Rect::new(
        list_area.x,
        list_area.y + 1,
        list_area.width,
        list_area.height.saturating_sub(1),
    );
    hits.push(body, Action::TabletScrollTarget);
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No modifiers match this search.")
                .style(Style::default().fg(crate::theme::MUTED)),
            body,
        );
    } else {
        let body_height = body.height as usize;
        let scroll = state
            .tablet_scroll
            .min(rows.len().saturating_sub(body_height));
        for (offset, token) in rows.iter().skip(scroll).take(body_height).enumerate() {
            let row_y = body.y + offset as u16;
            let selected = state.tablet_builder.is_selected(token.id);
            let row_rect = Rect::new(body.x, row_y, body.width, 1);
            let style = if selected {
                Style::default()
                    .fg(crate::theme::ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let checkbox = if selected { "[x]" } else { "[ ]" };
            frame.render_widget(Paragraph::new(checkbox).style(style), row_rect);
            let tag_width = if wide { 10 } else { 6 };
            let raw_tag = token.tags.first().map(String::as_str).unwrap_or("");
            let tag = tag_label(raw_tag);
            frame.render_widget(
                Paragraph::new(truncate_display(tag, tag_width as usize)).style(
                    Style::default()
                        .fg(tag_colour(raw_tag))
                        .add_modifier(Modifier::BOLD),
                ),
                Rect::new(body.x + 4, row_y, tag_width, 1),
            );
            let show_value = selected && !token.ranges.is_empty();
            let value_width = if show_value { 7 } else { 0 };
            let text_x = body.x + 4 + tag_width + 1;
            let text_width = body.width.saturating_sub(
                text_x.saturating_sub(body.x) + value_width + u16::from(show_value),
            );
            frame.render_widget(
                Paragraph::new(truncate_display(&token.display_text(), text_width as usize))
                    .style(style),
                Rect::new(text_x, row_y, text_width, 1),
            );
            if show_value {
                let box_x = body.x + body.width - value_width;
                let value_text = if state.tablet_value_focus == Some(token.id) {
                    format!("[{:<3}_]", state.tablet_value_input)
                } else {
                    state
                        .tablet_builder
                        .value(token.id)
                        .map(|value| format!("[{value:>3} ]"))
                        .unwrap_or_else(|| {
                            token
                                .ranges
                                .first()
                                .map(|(min, max)| format!("[{min}-{max}]"))
                                .unwrap_or_else(|| "[    ]".to_owned())
                        })
                };
                let value_style = if state.tablet_value_focus == Some(token.id)
                    || state.tablet_builder.value(token.id).is_some()
                {
                    Style::default()
                        .fg(crate::theme::ACCENT)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(crate::theme::MUTED)
                };
                frame.render_widget(
                    Paragraph::new(truncate_display(&value_text, value_width as usize))
                        .style(value_style),
                    Rect::new(box_x, row_y, value_width, 1),
                );
                hits.push(
                    Rect::new(box_x, row_y, value_width, 1),
                    Action::TabletFocusValue(token.id),
                );
            }
            hits.push(row_rect, Action::TabletToggleAffix(token.id));
        }
    }

    let footer = chunks[5];
    let mod_word = if rows.len() == 1 { "mod" } else { "mods" };
    let footer_text = format!(
        "{} {} · {} selected",
        rows.len(),
        mod_word,
        state.tablet_builder.selected_count()
    );
    render_regex_footer(state, frame, footer, &footer_text);
}

fn tablet_tag_short(tag: &str) -> &'static str {
    match tag {
        "default" => "Gen",
        "expedition" => "Exp",
        "ritual" => "Ritual",
        "abyss" => "Abyss",
        "delirium" => "Delir",
        "map_boss" => "Boss",
        "incursion" => "Incur",
        "breach" => "Breach",
        _ => "Other",
    }
}

fn render_league_picker(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    // A click outside the picker closes only the picker; the tracker stays open underneath.
    hits.push(area, Action::TrackerCloseLeaguePicker);
    let rect = league_picker_popup_rect(area, state.leagues.len());
    // Clicks on the frame itself (not a league row) are absorbed, not treated as "outside".
    hits.push(rect, Action::TrackerLeagueScrollTarget);
    let inner = crate::theme::Popup::new("Leagues")
        .with_hint("Click a league · Esc closes")
        .draw(frame, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if state.leagues.is_empty() {
        let text = if state.tracker_loading {
            "Reading your leagues…"
        } else {
            "No leagues read yet."
        };
        frame.render_widget(
            Paragraph::new(text).style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    }

    let visible = inner.height as usize;
    let max_scroll = state.leagues.len().saturating_sub(visible);
    let scroll = state.league_scroll.min(max_scroll);
    for (row, league) in state.leagues.iter().enumerate().skip(scroll).take(visible) {
        let y = inner.y + (row - scroll) as u16;
        let current = league.id == state.league;
        let label = league.name.clone();
        let marker = if row == state.league_cursor {
            "▸ "
        } else {
            "  "
        };
        let suffix = if current { "  (current)" } else { "" };
        let text = truncate_display(&format!("{marker}{label}{suffix}"), inner.width as usize);
        let mut style = Style::default().add_modifier(Modifier::BOLD);
        if current {
            style = style.fg(crate::theme::ACCENT);
        }
        if row == state.league_cursor {
            style = style.add_modifier(Modifier::REVERSED);
        }
        let row_rect = Rect::new(inner.x, y, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(
                pad_display(&text, inner.width as usize),
                style,
            )),
            row_rect,
        );
        hits.push(row_rect, Action::TrackerSelectLeague(league.id.clone()));
    }
}

/// A shared shell for the PoE 1 pages: background close, popup, hint and Close button.
fn regex_popup_shell(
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
fn render_regex_output(
    _state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
    regex: &str,
    empty_hint: &str,
) {
    let length = regex.chars().count();
    frame.render_widget(
        Paragraph::new("Regex").style(crate::theme::panel_title("Regex")),
        Rect::new(area.x, area.y, 5, 1),
    );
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
        Rect::new(area.x + 6, area.y, 10, 1),
    );
    let copy = crate::theme::button(
        frame,
        area,
        area.x + area.width.saturating_sub(6),
        area.y,
        "[Copy]",
    );
    hits.push(copy, Action::RegexCopy);
    let regex_area = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(1),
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
}

/// Draw a clickable `Label [value]` numeric field. Returns the width used.
fn render_number_field(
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

fn render_fields_row(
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

fn vendor_section_glyph(section: &str) -> &'static str {
    match section {
        "3-link colours" | "2-link colours" | "Any coloured links" | "Any links" => "≡",
        "Specific colours" => "◉",
        _ => "",
    }
}

/// Any-link toggles are clearer as a socket chain than as a long label.
fn vendor_icon_replaces_label(toggle: Poe1VendorToggle) -> bool {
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

fn vendor_short_label(toggle: Poe1VendorToggle) -> Option<&'static str> {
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

fn socket_span(glyph: &'static str, colour: Color, bold: bool) -> Span<'static> {
    let style = if bold {
        Style::default().fg(colour).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(colour)
    };
    Span::styled(glyph, style)
}

fn link_span() -> Span<'static> {
    Span::styled("─", Style::default().fg(Color::DarkGray))
}

fn vendor_socket_chain(count: usize, coloured: bool, sockets_only: bool) -> Vec<Span<'static>> {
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
fn vendor_icon_spans(toggle: Poe1VendorToggle) -> Vec<Span<'static>> {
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

fn render_vendor_toggle(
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

fn render_poe1_vendor(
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
        Constraint::Length(4),
        Constraint::Min(6),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.poe1_vendor_builder.build_regex();
    render_regex_output(
        state,
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose at least one vendor condition.",
    );

    let body = chunks[2];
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
    let clear_x = controls.x;
    let clear = crate::theme::button(frame, controls, clear_x, controls.y, "[Clear]");
    hits.push(clear, Action::Poe1Clear);
    let fields_x = clear_x + 8;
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

fn render_poe1_gems(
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
    let controls_height = if wide { 4 } else { 6 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Length(controls_height),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.poe1_gems_builder.build_regex(catalog);
    render_regex_output(
        state,
        hits,
        frame,
        chunks[1],
        &regex,
        "Select at least one gem, level or quality filter.",
    );

    let controls = chunks[2];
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
    let list = chunks[4];
    hits.push(list, Action::Poe1GemsScrollTarget);
    let visible = state.visible_poe1_gems();
    let selected = state.poe1_gems_builder.selected.len();
    frame.render_widget(
        Paragraph::new(Span::styled(
            truncate_display(
                &format!("Gems · {} shown · {} selected", visible.len(), selected),
                list.width as usize,
            ),
            Style::default()
                .fg(crate::theme::MUTED)
                .add_modifier(Modifier::BOLD),
        )),
        Rect::new(list.x, list.y, list.width, 1),
    );
    // Two columns use the popup's empty horizontal space; narrow terminals fall back to one.
    let columns = poe1_gem_columns(list.width);
    let gap = 2;
    let col_width = list.width.saturating_sub(gap * (columns - 1) as u16) / columns as u16;
    let rows = list.height.saturating_sub(1) as usize;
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
            let y = list.y + 1 + row as u16;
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

fn render_poe1_maps(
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
    let controls_height = if wide { 10 } else { 22 };
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Length(controls_height),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);
    let regex = state.poe1_map_builder.build_regex(catalog);
    render_regex_output(
        state,
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose a yield, quality, state or modifier.",
    );

    let controls = chunks[2];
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
    let list = chunks[4];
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

fn render_map_column(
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

fn toggle_text(label: &str, selected: bool) -> String {
    if selected {
        format!("[{label}]")
    } else {
        format!(" {label} ")
    }
}

fn toggle_row_width(items: &[(String, bool, Action)]) -> usize {
    items
        .iter()
        .map(|(label, selected, _)| display_width(&toggle_text(label, *selected)) + 1)
        .sum()
}

fn render_toggle_row(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    x: u16,
    y: u16,
    max_width: u16,
    items: &[(String, bool, Action)],
) -> u16 {
    let mut cursor = x;
    for (label, selected, action) in items {
        let text = toggle_text(label, *selected);
        let width = display_width(&text) as u16;
        if width == 0 || cursor.saturating_add(width) > x.saturating_add(max_width) {
            break;
        }
        let style = if *selected {
            Style::default()
                .fg(Color::LightGreen)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Gray)
                .add_modifier(Modifier::BOLD)
        };
        frame.render_widget(
            Paragraph::new(Span::styled(text, style)),
            Rect::new(cursor, y, width, 1),
        );
        hits.push(Rect::new(cursor, y, width, 1), action.clone());
        cursor = cursor.saturating_add(width + 1);
    }
    cursor.saturating_sub(x)
}

pub fn parse_colour(hex: &str) -> Option<Color> {
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 {
        return None;
    }
    let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color::Rgb(red, green, blue))
}

fn contrast_colour(colour: Color) -> Color {
    match colour {
        Color::Rgb(red, green, blue) => {
            // Rough luminance: pick black text on light backgrounds.
            if (u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114) / 1000 > 140
            {
                Color::Black
            } else {
                Color::White
            }
        }
        _ => Color::White,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waystone_tier_colours_use_the_lowest_available_band() {
        let tags = |values: &[&str]| {
            values
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(waystone_tier_colour(&tags(&["map_key_low"])), Color::White);
        assert_eq!(
            waystone_tier_colour(&tags(&["map_key_low", "map_key_high"])),
            Color::White
        );
        assert_eq!(
            waystone_tier_colour(&tags(&["map_key_medium"])),
            Color::Yellow
        );
        assert_eq!(
            waystone_tier_colour(&tags(&["map_key_high"])),
            crate::theme::DANGER
        );
        assert_eq!(
            waystone_tier_colour(&tags(&["map_key_highest"])),
            crate::theme::DANGER
        );
        assert_eq!(
            waystone_tier_colour(&tags(&["default"])),
            crate::theme::MUTED
        );
    }

    #[test]
    fn percent_formatting_has_no_colour_dependency() {
        assert_eq!(format_percent(1.0), "100%");
        assert_eq!(format_percent(0.5), "50%");
        assert_eq!(format_percent(0.016), "1.6%");
        assert_eq!(format_percent(0.0001), "<0.1%");
        assert_eq!(format_percent(0.0), "0%");
    }

    #[test]
    fn braille_area_rests_on_the_bottom_for_signed_values() {
        let values = [(0.0, -2.0), (1.0, 2.0)];
        let area = Rect::new(0, 0, 20, 4);
        let mut buffer = Buffer::empty(area);
        BrailleArea {
            values: &values,
            min_y: -2.0,
            max_y: 2.0,
        }
        .render(area, &mut buffer);
        for column in 0..area.width {
            let symbol = buffer[(column, area.height - 1)].symbol();
            assert!(
                symbol
                    .chars()
                    .next()
                    .is_some_and(|character| ('\u{2800}'..='\u{28ff}').contains(&character)),
                "column {column} should reach the bottom, got {symbol:?}"
            );
        }
    }

    #[test]
    fn trend_colours_fade_green_to_amber_to_red() {
        let rgb = |colour: Color| match colour {
            Color::Rgb(red, green, blue) => (red, green, blue),
            other => panic!("expected an RGB colour, got {other:?}"),
        };
        let up = rgb(trend_colour(1.0, 0.5));
        assert!(up.1 > up.0 && up.1 > up.2, "up should be green: {up:?}");
        let flat = rgb(trend_colour(0.0, 0.5));
        assert!(
            flat.0 > flat.2 && flat.1 > flat.2,
            "flat should be amber: {flat:?}"
        );
        let down = rgb(trend_colour(-1.0, 0.5));
        assert!(
            down.0 > down.1 && down.0 > down.2,
            "down should be red: {down:?}"
        );
        // The blend is continuous: halfway up is between amber and green, not a hard step.
        let half = rgb(trend_colour(0.5, 0.5));
        assert!(half.1 > flat.1, "halfway should be greener than flat");
        assert!(half.0 < flat.0, "halfway should be less red than flat");
    }

    #[test]
    fn braille_area_fills_every_column_with_few_samples() {
        let values = [(0.0, 1.0), (1.0, 2.0), (2.0, 3.0), (3.0, 4.0)];
        let area = Rect::new(0, 0, 20, 4);
        let mut buffer = Buffer::empty(area);
        BrailleArea {
            values: &values,
            min_y: 0.0,
            max_y: 4.0,
        }
        .render(area, &mut buffer);
        for column in 0..area.width {
            let filled = (0..area.height).any(|row| {
                let symbol = buffer[(column, row)].symbol();
                symbol
                    .chars()
                    .next()
                    .is_some_and(|character| ('\u{2800}'..='\u{28ff}').contains(&character))
            });
            assert!(filled, "column {column} should contain a bar");
        }
    }

    #[test]
    fn hourly_columns_leave_gaps_between_bars() {
        let values = [(0.0, 1.0), (1.0, 2.0), (2.0, 3.0)];
        let area = Rect::new(0, 0, 20, 5);
        let mut buffer = Buffer::empty(area);
        BrailleColumns {
            values: &values,
            min_y: 0.0,
            max_y: 4.0,
        }
        .render(area, &mut buffer);
        let bottom: Vec<u16> = (0..area.width)
            .filter(|column| {
                let symbol = buffer[(*column, area.height - 1)].symbol();
                symbol
                    .chars()
                    .next()
                    .is_some_and(|character| ('\u{2800}'..='\u{28ff}').contains(&character))
            })
            .collect();
        assert_eq!(bottom.len(), 3, "three distinct columns, not a filled area");
        assert!(
            bottom.windows(2).all(|pair| pair[1] - pair[0] >= 2),
            "at least one blank cell between columns: {bottom:?}"
        );
    }

    #[test]
    fn negative_hourly_columns_hang_from_the_zero_baseline() {
        let values = [(0.0, -1.0), (1.0, -2.0)];
        let area = Rect::new(0, 0, 12, 5);
        let mut buffer = Buffer::empty(area);
        BrailleColumns {
            values: &values,
            min_y: -3.0,
            max_y: 0.0,
        }
        .render(area, &mut buffer);
        let filled_top = (0..area.width).any(|column| {
            let symbol = buffer[(column, 0)].symbol();
            symbol
                .chars()
                .next()
                .is_some_and(|character| ('\u{2800}'..='\u{28ff}').contains(&character))
        });
        let filled_bottom = (0..area.width).any(|column| {
            let symbol = buffer[(column, area.height - 1)].symbol();
            symbol
                .chars()
                .next()
                .is_some_and(|character| ('\u{2800}'..='\u{28ff}').contains(&character))
        });
        assert!(filled_top, "negative bars hang from zero at the top");
        assert!(!filled_bottom, "they do not reach the bottom baseline");
    }

    #[test]
    fn breakdown_icons_grow_to_three_rows_when_space_allows() {
        assert_eq!(breakdown_icon_height(58, 15, 11, 5), 3);
        assert_eq!(breakdown_icon_height(53, 11, 11, 5), 3);
        assert_eq!(breakdown_icon_height(51, 7, 11, 5), 2);
        assert_eq!(breakdown_icon_height(20, 4, 12, 5), 1);
    }

    #[test]
    fn tooltip_flips_and_clamps_at_edges() {
        let area = Rect::new(0, 0, 110, 100);
        assert_eq!(
            tooltip_rect(Rect::new(10, 5, 2, 1), 20, area),
            Rect::new(10, 6, 20, 1)
        );
        assert_eq!(
            tooltip_rect(Rect::new(10, 5, 6, 3), 20, area),
            Rect::new(10, 8, 20, 1)
        );
        assert_eq!(tooltip_rect(Rect::new(10, 99, 2, 1), 20, area).y, 98);
        assert_eq!(tooltip_rect(Rect::new(105, 5, 2, 1), 20, area).x, 90);
    }

    #[test]
    fn chart_tooltip_follows_the_cursor_and_flips_at_the_bottom() {
        let area = Rect::new(10, 10, 30, 5);
        assert_eq!(
            cursor_tooltip_rect(area, 0, 0, 12),
            Rect::new(10, 11, 12, 1),
            "first row: tooltip below the cursor"
        );
        assert_eq!(
            cursor_tooltip_rect(area, 5, 3, 12),
            Rect::new(15, 14, 12, 1),
            "middle row: tooltip still below"
        );
        assert_eq!(
            cursor_tooltip_rect(area, 0, 4, 12).y,
            13,
            "last row: tooltip flips above"
        );
        assert_eq!(
            cursor_tooltip_rect(area, 25, 0, 12).x,
            28,
            "tooltip clamps on the right edge"
        );
        assert_eq!(cursor_tooltip_rect(area, 0, 0, 99).width, 30);
    }

    #[test]
    fn colours_parse_from_hex() {
        assert_eq!(parse_colour("#c9a227"), Some(Color::Rgb(201, 162, 39)));
        assert_eq!(parse_colour("c9a227"), Some(Color::Rgb(201, 162, 39)));
        assert_eq!(parse_colour("#zzzzzz"), None);
        assert_eq!(parse_colour("#fff"), None);
    }

    #[test]
    fn selected_toggles_have_a_non_colour_marker() {
        assert_eq!(toggle_text("7D", true), "[7D]");
        assert_eq!(toggle_text("7D", false), " 7D ");
    }
}
