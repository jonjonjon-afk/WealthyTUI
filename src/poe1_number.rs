//! Port of poe.re's `GenerateNumberRegex` helpers for Path of Exile 1.
//!
//! These are the exact rules the PoE 1 site uses to turn a single value or a min/max range into a
//! compact regex fragment. They are shared by the Vendor, Gems and Map-mod pages. The functions
//! deliberately reproduce the site's quirks (for example, a lone `9` becomes `([9-9]|\d..?)`).

/// Digits extracted from a user value, in order. Non-digits are ignored, like the site.
fn digits(value: &str) -> Vec<u8> {
    value
        .chars()
        .filter_map(|character| character.to_digit(10).map(|digit| digit as u8))
        .collect()
}

fn joined(digits: &[u8]) -> u32 {
    digits
        .iter()
        .fold(0, |value, digit| value * 10 + u32::from(*digit))
}

/// The site's `e(value, round10)`: a single minimum value.
pub fn value_regex(value: &str, round10: bool) -> String {
    let digits = digits(value);
    if digits.is_empty() {
        return String::new();
    }
    let mut number = joined(&digits);
    if round10 {
        number = (number / 10) * 10;
    }
    if number == 0 {
        return if round10 && digits.len() == 1 {
            ".".to_owned()
        } else {
            String::new()
        };
    }
    if number >= 100 {
        return three_digit(number);
    }
    if number > 9 {
        let text = number.to_string();
        let first = text.chars().next().unwrap_or('0');
        let second = text.chars().nth(1).unwrap_or('0');
        return if second == '0' {
            format!("([{first}-9].|\\d..)")
        } else if first == '9' {
            format!("({first}[{second}-9]|\\d..)")
        } else {
            let next = first.to_digit(10).unwrap_or(9) + 1;
            format!("({first}[{second}-9]|[{next}-9].|\\d..)")
        };
    }
    format!("([{number}-9]|\\d..?)")
}

/// The site's `a(value)` for a three-digit minimum. Shared with the PoE 2 tablet builder.
pub(crate) fn three_digit(number: u32) -> String {
    let text = number.to_string();
    let bytes: Vec<char> = text.chars().collect();
    if bytes.len() < 3 {
        return text;
    }
    let first = bytes[0];
    let second = bytes[1];
    let third = bytes[2];
    let first_value = first.to_digit(10).unwrap_or(9);
    let second_value = second.to_digit(10).unwrap_or(9);
    if second == '0' && third == '0' {
        return if first_value == 9 {
            format!("{first}..")
        } else {
            format!("[{first}-9]..")
        };
    }
    let inner = if third == '0' {
        if second == '9' {
            format!("{first}9.")
        } else {
            format!("{first}[{second}-9].")
        }
    } else if second == '0' {
        format!("{first}(0[{third}-9]|[1-9].)")
    } else if second == '9' && third == '9' {
        format!("{first}99")
    } else if second == '9' {
        format!("{first}9[{third}-9]")
    } else {
        format!("{first}({second}[{third}-9]|[{}-9].)", second_value + 1)
    };
    if first_value == 9 {
        inner
    } else {
        format!("({inner}|[{}-9]..)", first_value + 1)
    }
}

/// The site's `n(min, max, round10)`: a min/max range. An empty string means "no filter".
pub fn range_regex(min: &str, max: &str, round10: bool) -> String {
    let min_digits = digits(min);
    let max_digits = digits(max);
    if min_digits.is_empty()
        || max_digits.is_empty()
        || min_digits.len() > 2
        || max_digits.len() > 2
    {
        return String::new();
    }
    let mut low = joined(&min_digits) as i32;
    let mut high = joined(&max_digits) as i32;
    if round10 {
        low = (low / 10) * 10;
        high = (high / 10) * 10;
    }
    if low < 0 || high > 99 || high < low {
        return String::new();
    }
    let mut parts = Vec::new();
    if low <= 9 {
        parts.push(single_range(low, high.min(9)));
    }
    if high >= 10 {
        parts.extend(two_digit_ranges(low.max(10), high));
    }
    if parts.len() > 1 {
        format!("({})", parts.join("|"))
    } else {
        parts.first().cloned().unwrap_or_default()
    }
}

fn single_range(low: i32, high: i32) -> String {
    if low == high {
        low.to_string()
    } else if low == 0 && high == 9 {
        ".".to_owned()
    } else {
        format!("[{low}-{high}]")
    }
}

fn two_digit_ranges(low: i32, high: i32) -> Vec<String> {
    let first_high = low / 10;
    let last_low = low % 10;
    let second_high = high / 10;
    let last_high = high % 10;
    if first_high == second_high {
        return vec![if last_low == last_high {
            format!("{first_high}{last_low}")
        } else if last_low == 0 && last_high == 9 {
            format!("{first_high}.")
        } else {
            format!("{first_high}[{last_low}-{last_high}]")
        }];
    }
    let mut parts = Vec::new();
    if last_low != 0 {
        parts.push(if last_low == 9 {
            format!("{first_high}9")
        } else {
            format!("{first_high}[{last_low}-9]")
        });
    }
    let middle_low = if last_low == 0 {
        first_high
    } else {
        first_high + 1
    };
    let middle_high = if last_high == 9 {
        second_high
    } else {
        second_high - 1
    };
    if middle_low <= middle_high {
        parts.push(if middle_low == middle_high {
            format!("{middle_low}.")
        } else {
            format!("[{middle_low}-{middle_high}].")
        });
    }
    if last_high != 9 {
        parts.push(if last_high == 0 {
            format!("{second_high}0")
        } else {
            format!("{second_high}[0-{last_high}]")
        });
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_values_match_the_site() {
        for (value, expected) in [
            ("80", "([8-9].|\\d..)"),
            ("100", "[1-9].."),
            ("5", "([5-9]|\\d..?)"),
            ("0", ""),
            ("9", "([9-9]|\\d..?)"),
            ("10", "([1-9].|\\d..)"),
            ("999", "999"),
            ("105", "(1(0[5-9]|[1-9].)|[2-9]..)"),
            ("150", "(1[5-9].|[2-9]..)"),
        ] {
            assert_eq!(value_regex(value, false), expected, "value {value}");
        }
        assert_eq!(value_regex("", false), "");
        assert_eq!(value_regex("abc", false), "");
    }

    #[test]
    fn round10_rounds_down_and_keeps_the_site_single_digit_rule() {
        assert_eq!(value_regex("9", true), ".");
        assert_eq!(value_regex("15", true), "([1-9].|\\d..)");
        assert_eq!(value_regex("05", true), "");
    }

    #[test]
    fn three_digit_values_match_the_site() {
        for (value, expected) in [
            (100, "[1-9].."),
            (105, "(1(0[5-9]|[1-9].)|[2-9]..)"),
            (150, "(1[5-9].|[2-9]..)"),
            (999, "999"),
        ] {
            assert_eq!(three_digit(value), expected, "value {value}");
        }
    }

    #[test]
    fn ranges_match_the_site() {
        for (min, max, expected) in [
            ("1", "21", "([1-9]|1.|2[0-1])"),
            ("0", "23", "(.|1.|2[0-3])"),
            ("80", "80", "80"),
            ("0", "999", ""),
            ("25", "80", "(2[5-9]|[3-7].|80)"),
            ("5", "5", "5"),
            ("30", "99", "[3-9]."),
            ("10", "10", "10"),
            ("0", "9", "."),
            ("1", "99", "([1-9]|[1-9].)"),
        ] {
            assert_eq!(range_regex(min, max, false), expected, "range {min}-{max}");
        }
        assert_eq!(range_regex("80", "20", false), "");
        assert_eq!(range_regex("100", "120", false), "");
        assert_eq!(range_regex("", "20", false), "");
    }
}
