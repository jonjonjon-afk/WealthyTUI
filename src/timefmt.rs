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

fn split(timestamp: Timestamp) -> (i64, u32, u32, u32, u32) {
    let seconds = timestamp.div_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = (seconds_of_day / 3_600) as u32;
    let minute = ((seconds_of_day % 3_600) / 60) as u32;
    (year, month, day, hour, minute)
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
