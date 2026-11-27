//! The single place where money is converted and formatted.
//!
//! Internal unit: **chaos-equivalent** (`f64`) plus the divine rate in effect (`chaos` per divine).
//! Nothing outside this module may format money. The rules come from `docs/SPEC.md` §6, and the
//! golden screenshot examples win over the prose if they ever disagree.
//!
//! The one subtle rule: a value of exactly one divine is rendered as chaos (`394c`), because the
//! golden row "Thunderstorm - 20/0 ... 394c | 394c" does exactly that at the implied 394c rate.
//! Hence the divine branch uses `divines > 1.0`, not `>=`.
//!
//! **One-decimal tie rule:** every one-decimal rendering rounds ties **away from zero** (4.25c →
//! `4.3c`, 0.25d → `0.3d`). Rust's default float formatter rounds ties to even, which would show
//! `4.2c`; `round_half_away` is applied first so the displayed money rule is explicit and stable.

/// Boundary for switching display to divines.
///
/// Values strictly greater than one divine (plus this guard against floating-point noise) are
/// shown in divines. The screenshot's `394c | 394c` row is exactly one divine at the implied rate
/// and must stay in chaos, so the comparison cannot be `>=`.
pub const DIVINE_DISPLAY_EPSILON: f64 = 1e-9;

/// True when `chaos_per_divine` can safely be used for conversion.
pub fn valid_rate(chaos_per_divine: f64) -> bool {
    chaos_per_divine.is_finite() && chaos_per_divine > 0.0
}

/// Convert a chaos-equivalent value to divines, or `None` when the rate is unusable.
pub fn to_divines(chaos: f64, chaos_per_divine: f64) -> Option<f64> {
    if !chaos.is_finite() || !valid_rate(chaos_per_divine) {
        return None;
    }
    Some(chaos / chaos_per_divine)
}

/// Format a chaos-equivalent value for display, switching to divines above one divine.
///
/// * `>= 1 divine` (strictly greater) → `8d`, `1.6d`, `23d`
/// * otherwise chaos → `126c`, `46c`, `4.3c`, `1c`, `0.2c`, `0.0061c`
///
/// Negative values keep their sign (`-1.6d`); non-finite values render as `n/a`.
pub fn format_value(chaos: f64, chaos_per_divine: f64) -> String {
    if !chaos.is_finite() {
        return "n/a".to_owned();
    }
    let sign = if chaos < 0.0 { "-" } else { "" };
    let magnitude = chaos.abs();
    if valid_rate(chaos_per_divine) {
        let divines = magnitude / chaos_per_divine;
        if divines > 1.0 + DIVINE_DISPLAY_EPSILON {
            let body = trim_trailing_zeros(&format!("{:.1}", round_half_away(divines, 1)));
            return format!("{sign}{body}d");
        }
    }
    format!("{sign}{}c", format_chaos_abs(magnitude))
}

/// Format a chaos-equivalent value in chaos, never switching to divines. Used by the price-history
/// chart, which picks one unit for the whole series.
pub fn format_chaos(chaos: f64) -> String {
    if !chaos.is_finite() {
        return "n/a".to_owned();
    }
    let sign = if chaos < 0.0 { "-" } else { "" };
    format!("{sign}{}c", format_chaos_abs(chaos.abs()))
}

/// Format an exchange amount for the history summary. The website shows `144` for `143.7`.
/// Values at or above 10 lose the decimal; smaller values keep two decimals.
pub fn format_exchange_amount(value: f64) -> String {
    if !value.is_finite() {
        return "n/a".to_owned();
    }
    if value.abs() >= 10.0 {
        format!("{value:.0}")
    } else if value.abs() >= 1.0 {
        trim_trailing_zeros(&format!("{value:.2}"))
    } else {
        trim_trailing_zeros(&format!("{value:.4}"))
    }
}

/// Compact counts for volume labels: `11.7M`, `797k`, `19.6k`, `1.2B`.
pub fn format_compact(value: f64) -> String {
    if !value.is_finite() {
        return "n/a".to_owned();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let magnitude = value.abs();
    let (scaled, suffix) = if magnitude >= 1_000_000_000.0 {
        (magnitude / 1_000_000_000.0, "B")
    } else if magnitude >= 1_000_000.0 {
        (magnitude / 1_000_000.0, "M")
    } else if magnitude >= 1_000.0 {
        (magnitude / 1_000.0, "k")
    } else {
        (magnitude, "")
    };
    let body = if suffix.is_empty() {
        format!("{scaled:.0}")
    } else if scaled >= 100.0 {
        trim_trailing_zeros(&format!("{scaled:.0}"))
    } else {
        trim_trailing_zeros(&format!("{scaled:.1}"))
    };
    format!("{sign}{body}{suffix}")
}

/// Format a value that is already expressed in divines (e.g. divines per hour).
///
/// Non-finite values render as `n/a` so the UI can show `n/a` instead of `0` or `NaN`.
pub fn format_divines(divines: f64) -> String {
    if !divines.is_finite() {
        return "n/a".to_owned();
    }
    let sign = if divines < 0.0 { "-" } else { "" };
    let magnitude = divines.abs();
    let body = if magnitude >= 0.1 {
        trim_trailing_zeros(&format!("{:.1}", round_half_away(magnitude, 1)))
    } else {
        two_significant_digits(magnitude)
    };
    format!("{sign}{body}d")
}

/// Divines for a chart label, compacted above one million so an extreme outlier does not destroy
/// the axis width (`43.7Md`).
pub fn format_divines_compact(divines: f64) -> String {
    if divines.is_finite() && divines.abs() >= 1_000_000.0 {
        format!("{}d", format_compact(divines))
    } else {
        format_divines(divines)
    }
}

/// Format the chaos-per-divine rate itself (`394.2`, `9.61`), without a unit suffix.
pub fn format_rate(chaos_per_divine: f64) -> String {
    if !valid_rate(chaos_per_divine) {
        return "n/a".to_owned();
    }
    trim_trailing_zeros(&format!("{chaos_per_divine:.2}"))
}

/// Format an item quantity with thousands separators (`1,356`, `48,213`).
pub fn format_quantity(quantity: u64) -> String {
    let digits = quantity.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Round a value at `decimals` places, with exact ties rounded away from zero.
fn round_half_away(value: f64, decimals: u32) -> f64 {
    let factor = 10f64.powi(decimals as i32);
    value.signum() * ((value.abs() * factor) + 0.5).floor() / factor
}

fn format_chaos_abs(magnitude: f64) -> String {
    if magnitude >= 10.0 {
        // Whole chaos orbs, as in `126c` and `46c`.
        format!("{:.0}", round_half_away(magnitude, 0))
    } else if magnitude >= 0.1 {
        // One decimal, as in `4.3c`, `1c`, `0.2c`; ties go away from zero.
        trim_trailing_zeros(&format!("{:.1}", round_half_away(magnitude, 1)))
    } else {
        // Two significant digits, as in `0.0061c`.
        two_significant_digits(magnitude)
    }
}

fn two_significant_digits(magnitude: f64) -> String {
    if magnitude == 0.0 {
        return "0".to_owned();
    }
    let exponent = magnitude.log10().floor() as i32;
    let decimals = (1 - exponent).max(0) as usize;
    trim_trailing_zeros(&format!("{magnitude:.decimals$}"))
}

fn trim_trailing_zeros(value: &str) -> String {
    if !value.contains('.') {
        return value.to_owned();
    }
    let trimmed = value.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 394.0;

    #[test]
    fn divine_values_use_one_decimal_and_drop_trailing_zero() {
        assert_eq!(format_value(8.0 * RATE, RATE), "8d");
        assert_eq!(format_value(1.6 * RATE, RATE), "1.6d");
        assert_eq!(format_value(23.0 * RATE, RATE), "23d");
    }

    #[test]
    fn chaos_values_follow_the_three_bands() {
        assert_eq!(format_value(126.0, RATE), "126c");
        assert_eq!(format_value(46.0, RATE), "46c");
        assert_eq!(format_value(4.3, RATE), "4.3c");
        assert_eq!(format_value(1.0, RATE), "1c");
        assert_eq!(format_value(0.2, RATE), "0.2c");
        assert_eq!(format_value(0.0061, RATE), "0.0061c");
    }

    #[test]
    fn exactly_one_divine_stays_in_chaos_because_the_screenshot_wins() {
        assert_eq!(format_value(RATE, RATE), "394c");
        assert_eq!(format_value(1.0, 1.0), "1c");
    }

    #[test]
    fn the_divine_boundary_has_an_epsilon_on_both_sides() {
        // Exactly one divine -> chaos.
        assert_eq!(format_value(RATE, RATE), "394c");
        // Just below -> chaos.
        assert_eq!(format_value(RATE * (1.0 - 1e-6), RATE), "394c");
        // Inside the epsilon band -> chaos (guards floating-point noise).
        let inside = RATE * (1.0 + DIVINE_DISPLAY_EPSILON / 2.0);
        assert_eq!(format_value(inside, RATE), "394c");
        // Outside the epsilon band -> divines.
        let outside = RATE * (1.0 + DIVINE_DISPLAY_EPSILON * 2.0);
        assert_eq!(format_value(outside, RATE), "1d");
        // A clearly larger value -> divines.
        assert_eq!(format_value(RATE + 0.1, RATE), "1d");
    }

    #[test]
    fn negative_values_keep_their_sign() {
        assert_eq!(format_value(-617.0, RATE), "-1.6d");
        assert_eq!(format_value(-126.0, RATE), "-126c");
    }

    #[test]
    fn non_finite_values_are_not_money() {
        assert_eq!(format_value(f64::NAN, RATE), "n/a");
        assert_eq!(format_value(f64::INFINITY, RATE), "n/a");
        assert_eq!(format_divines(f64::NAN), "n/a");
    }

    #[test]
    fn unusable_rate_falls_back_to_chaos() {
        assert_eq!(format_value(800.0, 0.0), "800c");
        assert_eq!(format_value(800.0, -1.0), "800c");
        assert_eq!(format_value(800.0, f64::NAN), "800c");
        assert_eq!(to_divines(800.0, 0.0), None);
    }

    #[test]
    fn divines_helper_formats_rates() {
        assert_eq!(format_divines(0.4), "0.4d");
        assert_eq!(format_divines(1.0), "1d");
        assert_eq!(format_divines(8.0), "8d");
        assert_eq!(format_divines(23.0), "23d");
        assert_eq!(format_divines(-0.4), "-0.4d");
        assert_eq!(format_divines(0.04), "0.04d");
    }

    #[test]
    fn rates_are_plain_numbers() {
        assert_eq!(format_rate(394.2), "394.2");
        assert_eq!(format_rate(394.0), "394");
        assert_eq!(format_rate(9.61), "9.61");
        assert_eq!(format_rate(0.0), "n/a");
    }

    #[test]
    fn one_decimal_ties_round_half_away_from_zero() {
        // Rust's default formatter would round 4.25 to 4.2 (ties to even); money must show 4.3.
        println!("4.25c  -> {}", format_value(4.25, RATE));
        println!("0.25d  -> {}", format_divines(0.25));
        println!("-4.25c -> {}", format_value(-4.25, RATE));
        println!("126.5c -> {}", format_value(126.5, RATE));
        assert_eq!(format_value(4.25, RATE), "4.3c");
        assert_eq!(format_divines(0.25), "0.3d");
        assert_eq!(format_value(-4.25, RATE), "-4.3c");
        assert_eq!(format_value(126.5, RATE), "127c");
    }

    #[test]
    fn history_helpers_keep_one_unit_and_compact_volumes() {
        assert_eq!(format_chaos(143.7), "144c");
        assert_eq!(format_chaos(8.0), "8c");
        assert_eq!(format_chaos(0.0061), "0.0061c");
        assert_eq!(format_exchange_amount(143.7), "144");
        assert_eq!(format_exchange_amount(9.615), "9.62");
        assert_eq!(format_exchange_amount(0.00696), "0.007");
        assert_eq!(format_compact(11_661_244.0), "11.7M");
        assert_eq!(format_compact(797_012.0), "797k");
        assert_eq!(format_compact(19_588.0), "19.6k");
        assert_eq!(format_compact(999.0), "999");
        assert_eq!(format_compact(43_652_000.0), "43.7M");
        assert_eq!(format_divines_compact(43_652_000.0), "43.7Md");
        assert_eq!(format_divines_compact(2.5), "2.5d");
    }

    #[test]
    fn quantities_use_thousands_separators() {
        assert_eq!(format_quantity(0), "0");
        assert_eq!(format_quantity(8), "8");
        assert_eq!(format_quantity(999), "999");
        assert_eq!(format_quantity(1_000), "1,000");
        assert_eq!(format_quantity(1_356), "1,356");
        assert_eq!(format_quantity(48_213), "48,213");
        assert_eq!(format_quantity(1_234_567), "1,234,567");
    }
}
