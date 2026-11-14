//! One visual language for every popup and panel.
//!
//! The theme keeps three constraints from the rest of the app:
//! - colour is decoration only; the rounded border and the text markers carry the meaning;
//! - every colour is a terminal-16 or RGB colour, so it works on 16-colour terminals too;
//! - popups dim the background behind them rather than covering the data with more chrome.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, BorderType, Widget};

/// Accent for interactive elements (buttons, the focused row, tracked chips).
pub const ACCENT: Color = Color::Cyan;
/// Accent for the panel and popup titles.
pub const TITLE: Color = Color::White;
/// Secondary text: hints, counters, the footer line.
pub const MUTED: Color = Color::Gray;
/// Destructive or failing state.
pub const DANGER: Color = Color::Red;
/// Cautious state (in progress, unsaved changes).
pub const WARN: Color = Color::Yellow;

/// A popup frame: rounded border, accent title, optional bottom hint, padded interior.
pub struct Popup<'a> {
    pub title: String,
    /// Hint line under the popup (keyboard help).
    pub hint: Option<&'a str>,
    /// `true` uses the warning accent (an error or an unsaved state).
    pub warn: bool,
    /// Horizontal padding inside the border.
    pub padding: u16,
}

impl<'a> Popup<'a> {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            hint: None,
            warn: false,
            padding: 1,
        }
    }

    pub fn with_hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    pub fn warn(mut self) -> Self {
        self.warn = true;
        self
    }

    pub fn padding(mut self, padding: u16) -> Self {
        self.padding = padding;
        self
    }

    /// The border colour: accent normally, warning when the popup is reporting a problem.
    pub fn border_style(&self) -> Style {
        if self.warn {
            Style::default().fg(WARN)
        } else {
            Style::default().fg(ACCENT)
        }
    }

    /// The title gets its own accent so the popup reads as a surface, not a boxed table.
    pub fn title_style(&self) -> Style {
        Style::default().fg(TITLE).add_modifier(Modifier::BOLD)
    }

    /// Build the block. Call [`Self::draw`] (or render the block) to place it.
    pub fn block(&self) -> Block<'a> {
        let mut block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(self.border_style())
            .padding(ratatui::widgets::Padding::horizontal(self.padding));
        block = block.title(ratatui::text::Line::from(ratatui::text::Span::styled(
            format!(" {} ", self.title),
            self.title_style(),
        )));
        if let Some(hint) = self.hint {
            block = block.title_bottom(ratatui::text::Line::from(ratatui::text::Span::styled(
                format!(" {hint} "),
                Style::default().fg(MUTED).add_modifier(Modifier::DIM),
            )));
        }
        block
    }

    /// Clear, dim the area behind and draw the frame. Returns the interior rect.
    pub fn draw(&self, frame: &mut ratatui::Frame<'_>, area: Rect) -> Rect {
        dim_backdrop(frame.buffer_mut(), area);
        frame.render_widget(ratatui::widgets::Clear, area);
        let block = self.block();
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    }
}

/// Darken the whole screen except the popup so the popup is the focus.
///
/// Implemented as `DIM` on existing cells: it never changes colours or layout, so the text
/// snapshots stay the same and a 16-colour terminal still shows every glyph.
pub fn dim_backdrop(buffer: &mut Buffer, popup: Rect) {
    let area = buffer.area;
    for y in area.y..area.y.saturating_add(area.height) {
        for x in area.x..area.x.saturating_add(area.width) {
            let inside = x >= popup.x
                && x < popup.x.saturating_add(popup.width)
                && y >= popup.y
                && y < popup.y.saturating_add(popup.height);
            if inside {
                continue;
            }
            if let Some(cell) = buffer.cell_mut((x, y)) {
                cell.set_style(cell.style().add_modifier(Modifier::DIM));
            }
        }
    }
}

/// A panel title (the Wealth/Breakdown/Items headers) with a consistent style.
pub fn panel_title(_text: &str) -> Style {
    Style::default().fg(TITLE).add_modifier(Modifier::BOLD)
}

/// A clickable button label. Every button is bold; `primary` keeps the stronger accent for the
/// default action. Brackets around the label carry the affordance on 16-colour terminals too.
pub fn button_style(primary: bool) -> Style {
    let colour = if primary { Color::LightCyan } else { ACCENT };
    Style::default().fg(colour).add_modifier(Modifier::BOLD)
}

/// Draw a button label on `area` and return the rect it occupies.
pub fn button(frame: &mut ratatui::Frame<'_>, area: Rect, x: u16, y: u16, label: &str) -> Rect {
    let width = crate::text::display_width(label) as u16;
    let rect = Rect::new(x, y, width.min(area.width), 1);
    frame.render_widget(
        ratatui::widgets::Paragraph::new(ratatui::text::Span::styled(label, button_style(false))),
        rect,
    );
    rect
}

/// A muted one-line hint.
pub fn hint(text: &str) -> ratatui::text::Line<'static> {
    ratatui::text::Line::from(ratatui::text::Span::styled(
        text.to_owned(),
        Style::default().fg(MUTED),
    ))
}

/// Clear helper kept public for callers that draw their own surface.
pub fn clear(frame: &mut ratatui::Frame<'_>, area: Rect) {
    frame.render_widget(ratatui::widgets::Clear, area);
}

/// The dimmed backdrop alone (for callers that already drew their block).
pub fn begin(frame: &mut ratatui::Frame<'_>, area: Rect) {
    dim_backdrop(frame.buffer_mut(), area);
    clear(frame, area);
}

/// Draw the widget trait is imported for `frame.buffer_mut`; keeps the import honest in tests.
#[allow(dead_code)]
fn _assert_widget(_: &dyn Widget) {}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn a_popup_dims_outside_but_not_inside() {
        let backend = TestBackend::new(40, 12);
        let mut terminal = Terminal::new(backend).unwrap();
        let popup = Rect::new(10, 3, 20, 6);
        terminal
            .draw(|frame| {
                let block = Block::bordered();
                frame.render_widget(block, frame.area());
                Popup::new("Test").with_hint("Esc close").draw(frame, popup);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let outside = buffer.cell((2, 1)).unwrap();
        assert!(
            outside.style().add_modifier.contains(Modifier::DIM),
            "outside the popup is dimmed"
        );
        let inside = buffer.cell((12, 4)).unwrap();
        assert!(
            !inside.style().add_modifier.contains(Modifier::DIM),
            "inside the popup is not dimmed"
        );
        let raw = terminal.backend().to_string();
        assert!(raw.contains("╭"), "rounded top-left corner: {raw}");
        assert!(raw.contains("╰"), "rounded bottom-left corner: {raw}");
        assert!(raw.contains("Test"));
        assert!(raw.contains("Esc close"));
    }

    #[test]
    fn the_warn_popup_uses_the_warning_border() {
        let normal = Popup::new("A");
        let warn = Popup::new("A").warn();
        assert_eq!(normal.border_style().fg, Some(ACCENT));
        assert_eq!(warn.border_style().fg, Some(WARN));
    }
}
