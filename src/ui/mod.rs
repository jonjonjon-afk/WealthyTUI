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

mod breakdown;
mod history;
mod panels;
mod regex;
mod table;
mod tracker;
mod wealth;

use self::breakdown::{render_breakdown, render_breakdown_tooltip};
use self::history::render_price_history;
use self::panels::{render_filters, render_public_config, render_settings, render_status};
use self::regex::vendor::vendor_rows_at;
use self::regex::{render_regex, render_saved_regex};
use self::table::{
    chip_rows, render_chip_tooltip, render_snapshots, render_table, render_tabs, render_toolbar,
};
use self::tracker::{render_league_picker, render_tracker};
use self::wealth::render_wealth;

#[cfg(test)]
use self::breakdown::breakdown_icon_height;
#[cfg(test)]
use self::regex::waystones::waystone_tier_colour;
#[cfg(test)]
use self::table::tooltip_rect;
#[cfg(test)]
use self::wealth::{BrailleArea, BrailleColumns, cursor_tooltip_rect, trend_colour};

pub use self::breakdown::format_percent;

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
pub(super) fn top_panel_height(stacked: bool, height: u16) -> u16 {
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
    if state.public_config_open {
        render_public_config(state, hits, frame, area);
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

pub(super) fn centered_popup(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}

pub(super) fn filters_popup_rect(area: Rect) -> Rect {
    // Three fields, a gap, then Clear/Close, plus the rounded frame and the hint line.
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(30, 54),
        9.min(area.height),
    )
}

pub(super) fn settings_popup_rect(area: Rect) -> Rect {
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(44, 64),
        9.min(area.height),
    )
}

pub(super) fn public_config_popup_rect(area: Rect) -> Rect {
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(46, 76),
        13.min(area.height.saturating_sub(2)).max(8),
    )
}

/// The tab tracker: wide enough for long tab names, tall enough for the visible rows plus the
/// title, the footer and the action line.
pub(super) fn tracker_popup_rect(area: Rect) -> Rect {
    // Border + ("Reading" + buttons) + the hint line leave eight rows for the list.
    let rows = (crate::app::TRACKER_VISIBLE_ROWS as u16).min(area.height.saturating_sub(11));
    centered_popup(
        area,
        area.width.saturating_sub(4).clamp(44, 72),
        (rows + 7).min(area.height),
    )
}

/// The price-history popup: wide enough for a chart, never taller than the terminal.
pub(super) fn history_popup_rect(area: Rect) -> Rect {
    let width = area.width.saturating_sub(6).clamp(40, 96);
    let height = area.height.saturating_sub(8).clamp(18, 30).min(area.height);
    centered_popup(area, width, height)
}

/// The league picker: a centered list over the tracker, sized to the league count.
pub(super) fn league_picker_popup_rect(area: Rect, leagues: usize) -> Rect {
    let width = area.width.saturating_sub(10).clamp(28, 48);
    let rows = (leagues.max(1) as u16).min(crate::app::LEAGUE_PICKER_VISIBLE_ROWS as u16);
    let height = (rows + 2).min(area.height.saturating_sub(4)).max(4);
    centered_popup(area, width, height)
}

/// The regex popup has one size for all three modes so switching tabs never resizes it.
pub(super) fn tablets_popup_rect(area: Rect) -> Rect {
    let width = area.width.saturating_sub(4).clamp(48, 118);
    let height = area
        .height
        .saturating_sub(4)
        .clamp(28, 56)
        .min(area.height.saturating_sub(2));
    centered_popup(area, width, height)
}

/// The saved-regex list sits above the regex popup and follows the item count.
pub(super) fn saved_regex_popup_rect(area: Rect, count: usize) -> Rect {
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
pub(super) fn poe1_gem_columns(width: u16) -> usize {
    if width >= 72 { 2 } else { 1 }
}

/// Pure layout calculation used by the TUI loop to keep scroll positions inside the real lists.
pub fn regex_scroll_bounds(state: &AppState, width: u16, height: u16) -> RegexScrollBounds {
    if width < MIN_WIDTH || height < MIN_HEIGHT {
        return RegexScrollBounds::default();
    }
    let area = Rect::new(0, 0, width, height);
    // Match `Popup::draw`: one border column plus one padding column on each side, and one
    // border row above and below. The old `Block::bordered().inner` ignored the padding and
    // could pick the wide layout one column earlier than the renderer.
    let popup = tablets_popup_rect(area);
    let inner = Rect::new(
        popup.x + 2,
        popup.y + 1,
        popup.width.saturating_sub(4),
        popup.height.saturating_sub(2),
    );
    if inner.width < 20 || inner.height < 8 {
        return RegexScrollBounds::default();
    }
    let wide = inner.width >= 80;
    let rows_for = |fixed: u16| inner.height.saturating_sub(fixed) as usize;
    // Checkbox rows wrap, so these are conservative (worst-case) control heights at the
    // narrowest width of each branch. A smaller list height only allows extra scroll range;
    // the renderer clamps the visible rows.
    let tablet_controls = self::regex::tablets::tablet_controls_height(inner.width);
    let tablet_tags = if wide { 1 } else { 2 };
    // tabs + output + filters + list heading + tag chips + search + column header + footer
    let tablet_rows = rows_for(1 + 6 + tablet_controls + 1 + tablet_tags + 1 + 1 + 1);
    let waystone_controls = self::regex::waystones::waystone_controls_height(inner.width);
    // ... + search + list heading + inner column header + footer
    let waystone_rows = rows_for(1 + 6 + waystone_controls + 1 + 1 + 1 + 1);
    let vendor_controls = self::regex::vendor::vendor_controls_height(inner.width);
    // ... + list heading + search + footer
    let vendor_rows = rows_for(1 + 6 + vendor_controls + 1 + 1 + 1);
    let vendor_total = vendor_rows_at(vendor_columns(inner.width), &state.vendor_search).len();
    let poe1_gems_controls = 5;
    // ... + list heading + search + footer
    let poe1_gems_rows = rows_for(1 + 6 + poe1_gems_controls + 1 + 1 + 1);
    let poe1_gems_columns = poe1_gem_columns(inner.width);
    // The map page uses two columns at 88+ inner width and one labelled column below that.
    let poe1_maps_controls = if inner.width >= 88 { 26 } else { 28 };
    let poe1_maps_rows = rows_for(1 + 6 + poe1_maps_controls + 1 + 1 + 1).saturating_sub(1);
    // ... + list heading + controls + footer
    let poe1_vendor_rows = rows_for(1 + 6 + 1 + 1 + 1);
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

pub(super) fn vendor_columns(width: u16) -> usize {
    if width >= 96 {
        3
    } else if width >= 64 {
        2
    } else {
        1
    }
}

/// Popups whose text must stay above item images./// Popups whose text must stay above item images.
pub(super) fn popup_rects(state: &AppState, area: Rect) -> Vec<Rect> {
    let mut rects = Vec::new();
    if state.filters_open {
        rects.push(filters_popup_rect(area));
    }
    if state.settings_open {
        rects.push(settings_popup_rect(area));
    }
    if state.public_config_open {
        rects.push(public_config_popup_rect(area));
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

pub(super) fn render_too_small(area: Rect, frame: &mut Frame<'_>) {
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

pub(super) fn toggle_text(label: &str, selected: bool) -> String {
    if selected {
        format!("[{label}]")
    } else {
        format!(" {label} ")
    }
}

pub(super) fn toggle_row_width(items: &[(String, bool, Action)]) -> usize {
    items
        .iter()
        .map(|(label, selected, _)| display_width(&toggle_text(label, *selected)) + 1)
        .sum()
}

pub(super) fn render_toggle_row(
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

pub(super) fn contrast_colour(colour: Color) -> Color {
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
