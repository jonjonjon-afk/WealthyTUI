//! Display-width text helpers. Terminal columns are not chars: CJK and emoji take two columns and
//! combining marks take zero. Truncation must use `unicode-width`, never `chars().count()`.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const ELLIPSIS: char = '…';

pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Truncate to `width` terminal columns, appending an ellipsis when anything was removed.
pub fn truncate_display(text: &str, width: usize) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let budget = width.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0;
    for character in text.chars() {
        let character_width = UnicodeWidthChar::width(character).unwrap_or(0);
        if used + character_width > budget {
            break;
        }
        out.push(character);
        used += character_width;
    }
    out.push(ELLIPSIS);
    out
}

/// Truncate and right-pad to exactly `width` display columns.
pub fn pad_display(text: &str, width: usize) -> String {
    let truncated = truncate_display(text, width);
    let used = display_width(&truncated);
    let mut out = truncated;
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// Truncate and left-pad (for numbers).
pub fn pad_display_right(text: &str, width: usize) -> String {
    let truncated = truncate_display(text, width);
    let used = display_width(&truncated);
    let mut out = " ".repeat(width.saturating_sub(used));
    out.push_str(&truncated);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_untouched() {
        assert_eq!(truncate_display("Divine Orb", 20), "Divine Orb");
        assert_eq!(display_width("Divine Orb"), 10);
    }

    #[test]
    fn long_ascii_names_get_an_ellipsis_at_the_right_width() {
        let name = "Vivid Crystallised Life of the Extremely Long Suffix";
        let truncated = truncate_display(name, 12);
        assert_eq!(truncated, "Vivid Cryst…");
        assert_eq!(display_width(&truncated), 12);
    }

    #[test]
    fn wide_characters_are_measured_by_display_width() {
        // Four CJK characters are eight columns, not four.
        assert_eq!(display_width("古古古古"), 8);
        assert_eq!(truncate_display("古古古古", 8), "古古古古");
        assert_eq!(truncate_display("古古古古", 5), "古古…");
        assert!(display_width(&truncate_display("古古古古", 5)) <= 5);
        // Never split a wide character into a half cell.
        assert_eq!(display_width(&truncate_display("古古古古", 4)), 3);
    }

    #[test]
    fn combining_marks_take_no_columns() {
        let text = "e\u{301}e\u{301}e\u{301}";
        assert_eq!(display_width(text), 3);
        assert_eq!(truncate_display(text, 3), text);
    }

    #[test]
    fn tiny_widths_do_not_panic() {
        assert_eq!(truncate_display("abc", 0), "");
        assert_eq!(truncate_display("abc", 1), "…");
        assert_eq!(display_width(&truncate_display("古古", 1)), 1);
    }

    #[test]
    fn padding_uses_display_width() {
        assert_eq!(pad_display("abc", 5), "abc  ");
        assert_eq!(display_width(&pad_display("古古", 5)), 5);
        assert_eq!(pad_display_right("12", 5), "   12");
    }
}
