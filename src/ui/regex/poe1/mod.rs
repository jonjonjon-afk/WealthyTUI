use super::super::*;

pub(super) mod gems;
pub(super) mod maps;
pub(super) mod vendor;

pub(super) fn vendor_section_glyph(section: &str) -> &'static str {
    match section {
        "3-link colours" | "2-link colours" | "Any coloured links" | "Any links" => "≡",
        "Specific colours" => "◉",
        _ => "",
    }
}

/// Any-link toggles are clearer as a socket chain than as a long label.
pub(super) fn vendor_icon_replaces_label(toggle: Poe1VendorToggle) -> bool {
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

pub(super) fn vendor_short_label(toggle: Poe1VendorToggle) -> Option<&'static str> {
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

pub(super) fn socket_span(glyph: &'static str, colour: Color, bold: bool) -> Span<'static> {
    let style = if bold {
        Style::default().fg(colour).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(colour)
    };
    Span::styled(glyph, style)
}

pub(super) fn link_span() -> Span<'static> {
    Span::styled("─", Style::default().fg(Color::DarkGray))
}

pub(super) fn vendor_socket_chain(
    count: usize,
    coloured: bool,
    sockets_only: bool,
) -> Vec<Span<'static>> {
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
pub(super) fn vendor_icon_spans(toggle: Poe1VendorToggle) -> Vec<Span<'static>> {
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

pub(super) fn render_vendor_toggle(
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
            .fg(crate::theme::ACCENT)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(crate::theme::MUTED)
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
