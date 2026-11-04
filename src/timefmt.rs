//! Small UTC date/time helpers. No date crate: the app only needs labels and relative times.

use crate::model::Timestamp;

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Civil date (year, month, day) from days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month as i64;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse `YYYY-MM-DDTHH:MM:SS[.sss]Z` (the shape used by Wealthy Exile's `$D` dates).
pub fn parse_iso8601(text: &str) -> Option<Timestamp> {
    let text = text.trim().trim_start_matches("$D");
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: u32 = text.get(5..7)?.parse().ok()?;
    let day: u32 = text.get(8..10)?.parse().ok()?;
    let hour: i64 = text.get(11..13)?.parse().ok()?;
    let minute: i64 = text.get(14..16)?.parse().ok()?;
    let second: i64 = text.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000)
}

fn split(timestamp: Timestamp) -> (i64, u32, u32, u32, u32) {
    let seconds = timestamp.div_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = (seconds_of_day / 3_600) as u32;
    let minute = ((seconds_of_day % 3_600) / 60) as u32;
    (year, month, day, hour, minute)
}

/// `2026-11-04T22:09:17Z` (UTC), the shape Wealthy Exile uses for `lastSynced`.
pub fn format_iso8601(timestamp: Timestamp) -> String {
    let seconds = timestamp.div_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// `2026-11-04 20:15` (UTC).
pub fn format_utc(timestamp: Timestamp) -> String {
    let (year, month, day, hour, minute) = split(timestamp);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// `Nov 04` (UTC), for chart axes.
pub fn format_date_short(timestamp: Timestamp) -> String {
    let (_, month, day, _, _) = split(timestamp);
    format!("{} {day:02}", MONTHS[(month - 1) as usize])
}

/// `just now`, `2 min ago`, `3 h ago`, `2 d ago`. Future timestamps clamp to `just now`.
pub fn relative(now: Timestamp, then: Timestamp) -> String {
    let delta = (now - then).max(0);
    let minutes = delta / 60_000;
    if minutes < 1 {
        "just now".to_owned()
    } else if minutes < 60 {
        format!("{minutes} min ago")
    } else if minutes < 60 * 24 {
        format!("{} h ago", minutes / 60)
    } else {
        format!("{} d ago", minutes / (60 * 24))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_epochs_format_correctly() {
        assert_eq!(format_utc(0), "1970-01-01 00:00");
        assert_eq!(format_utc(1_000), "1970-01-01 00:00");
        assert_eq!(format_utc(1_700_000_000_000), "2023-11-14 22:13");
        assert_eq!(format_date_short(1_700_000_000_000), "Nov 14");
        assert_eq!(format_utc(1_800_000_000_000), "2027-01-15 08:00");
    }

    #[test]
    fn iso8601_formatting_round_trips() {
        let timestamp = 1_793_830_157_000;
        assert_eq!(format_iso8601(timestamp), "2026-11-04T22:09:17Z");
        assert_eq!(parse_iso8601(&format_iso8601(timestamp)), Some(timestamp));
        assert_eq!(format_iso8601(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn iso8601_parsing() {
        assert_eq!(
            parse_iso8601("2026-11-04T22:09:17.000Z"),
            Some(1_793_830_157_000)
        );
        assert_eq!(
            parse_iso8601("$D2026-11-04T22:09:17Z"),
            Some(1_793_830_157_000)
        );
        assert_eq!(parse_iso8601("nonsense"), None);
    }

    #[test]
    fn relative_times_read_naturally() {
        let now = 1_700_000_000_000;
        assert_eq!(relative(now, now), "just now");
        assert_eq!(relative(now, now - 30_000), "just now");
        assert_eq!(relative(now, now - 120_000), "2 min ago");
        assert_eq!(relative(now, now - 3 * 3_600_000), "3 h ago");
        assert_eq!(relative(now, now - 2 * 86_400_000), "2 d ago");
        assert_eq!(relative(now, now + 60_000), "just now");
    }
}
