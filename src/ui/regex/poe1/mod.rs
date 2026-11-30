use super::super::*;

pub(super) mod gems;
pub(super) mod maps;
pub(super) mod vendor;

use crate::poe1_socket_icons::{SocketColour, chain_for, chain_glyphs, chain_key, chain_size};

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

pub(super) fn socket_span(glyph: char, colour: Color, bold: bool) -> Span<'static> {
    let style = if bold {
        Style::default().fg(colour).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(colour)
    };
    Span::styled(glyph.to_string(), style)
}

pub(super) fn link_span() -> Span<'static> {
    Span::styled("─", Style::default().fg(Color::DarkGray))
}

fn socket_colour(colour: SocketColour) -> Color {
    match colour {
        SocketColour::Red => Color::LightRed,
        SocketColour::Green => Color::LightGreen,
        SocketColour::Blue => Color::LightBlue,
        SocketColour::Any => Color::Gray,
    }
}

/// The coloured glyph chain used when terminal images are unavailable. This is the fallback for
/// `--no-icons`, tmux and non-graphics terminals.
pub(super) fn vendor_icon_spans(toggle: Poe1VendorToggle) -> Vec<Span<'static>> {
    if let Some(chain) = chain_for(toggle) {
        let mut spans = Vec::new();
        for (index, socket) in chain.sockets().iter().enumerate() {
            if index > 0 {
                if chain.linked() {
                    spans.push(link_span());
                } else {
                    spans.push(Span::raw(" "));
                }
            }
            spans.push(socket_span(socket.glyph(), socket_colour(*socket), false));
        }
        spans.push(Span::raw(" "));
        return spans;
    }
    match toggle {
        Poe1VendorToggle::SpecLink => {
            vec![socket_span('◉', Color::Magenta, false), Span::raw(" ")]
        }
        _ => Vec::new(),
    }
}

pub(super) fn render_vendor_toggle(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    icons: &mut IconRuntime,
    rect: Rect,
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
    let prefix = if selected { "[x] " } else { "[ ] " };
    let suffix = vendor_short_label(toggle)
        .or_else(|| (!vendor_icon_replaces_label(toggle)).then(|| toggle.label()));
    let chain = chain_for(toggle);
    let image = chain.as_ref().and_then(|chain| {
        let key = chain_key(chain);
        let size = chain_size(chain);
        icons.has_protocol(&key, size).then_some((key, size))
    });

    if let Some((key, size)) = image {
        // The image takes the place of the glyph chain and is followed by the usual short label.
        frame.render_widget(
            Paragraph::new(Span::styled(prefix, base)),
            Rect::new(rect.x, rect.y, 4, 1),
        );
        let image_rect = Rect::new(rect.x.saturating_add(4), rect.y, size.width, 1);
        let fallback = chain
            .as_ref()
            .map(chain_glyphs)
            .unwrap_or_else(|| "●".to_owned());
        icons.draw_sized_forced(frame, image_rect, Some(&key), Color::Gray, &fallback, size);
        if let Some(suffix) = suffix {
            let suffix_x = image_rect
                .x
                .saturating_add(image_rect.width)
                .saturating_add(1);
            frame.render_widget(
                Paragraph::new(Span::styled(suffix, base)),
                Rect::new(
                    suffix_x,
                    rect.y,
                    rect.width.saturating_sub(suffix_x.saturating_sub(rect.x)),
                    1,
                ),
            );
        }
    } else {
        let mut spans = vec![Span::styled(prefix, base)];
        spans.extend(vendor_icon_spans(toggle));
        if let Some(suffix) = suffix {
            spans.push(Span::styled(suffix.to_owned(), base));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), rect);
    }
    hits.push(rect, Action::Poe1ToggleVendor(toggle));
}
