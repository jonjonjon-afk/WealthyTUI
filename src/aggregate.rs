//! Pure aggregation: range totals, divines per hour, category breakdown.
//!
//! Each snapshot is converted to divines using **its own** stored rate. A later rate change never
//! rewrites history. Ranges are anchored at the latest snapshot in the selected game/league, so a
//! stale stash still shows meaningful 1D/7D/30D figures instead of an empty window.

use std::collections::BTreeMap;

use crate::model::{SnapshotPoint, StashItem, Timestamp};
use crate::money;

/// Categories up to this count are all shown. Above it, the top 11 get a cell and the rest are
/// merged into "Other" (so the grid never exceeds 12 cells).
pub const BREAKDOWN_MAX_CELLS: usize = 12;
pub const BREAKDOWN_TOP: usize = BREAKDOWN_MAX_CELLS - 1;

/// A rate (divines per hour) needs at least this much time between the first and last snapshot.
/// Anything shorter is noise and renders as `n/a`, while the total is still shown.
pub const MIN_RATE_SPAN_MS: i64 = 15 * 60 * 1000;

/// One of the four ranges in the wealth panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Lifetime,
    OneDay,
    SevenDays,
    ThirtyDays,
}

impl Range {
    pub const ALL: [Range; 4] = [
        Range::Lifetime,
        Range::OneDay,
        Range::SevenDays,
        Range::ThirtyDays,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lifetime => "Lifetime",
            Self::OneDay => "1D",
            Self::SevenDays => "7D",
            Self::ThirtyDays => "30D",
        }
    }

    /// Window length in milliseconds; `None` for Lifetime.
    pub fn window_ms(self) -> Option<i64> {
        const DAY_MS: i64 = 86_400_000;
        match self {
            Self::Lifetime => None,
            Self::OneDay => Some(DAY_MS),
            Self::SevenDays => Some(7 * DAY_MS),
            Self::ThirtyDays => Some(30 * DAY_MS),
        }
    }
}

/// Result for one range.
#[derive(Debug, Clone, PartialEq)]
pub struct RangeSummary {
    pub range: Range,
    pub snapshot_count: usize,
    pub first: Option<SnapshotPoint>,
    pub last: Option<SnapshotPoint>,
    /// Latest snapshot's wealth in divines (available from one snapshot).
    pub current_divines: Option<f64>,
    /// `last − first` in divines; `None` with fewer than two snapshots.
    pub change_divines: Option<f64>,
    pub hours: Option<f64>,
    /// `(last − first) ÷ hours`; `None` with fewer than two snapshots or zero elapsed time.
    pub divines_per_hour: Option<f64>,
}

impl RangeSummary {
    pub fn is_available(&self) -> bool {
        self.divines_per_hour.is_some()
    }
}

/// Summarise a range over points (any order; duplicates are the store's responsibility).
///
/// The window ends at `now` (the injected clock), not at the latest snapshot. If nothing was
/// recorded inside the window, the summary is empty and every figure is `n/a`.
pub fn summarize(points: &[SnapshotPoint], range: Range, now: Timestamp) -> RangeSummary {
    let selected = points_in_range(points, range, now);

    let first = selected.first().map(|point| (*point).clone());
    let last = selected.last().map(|point| (*point).clone());
    let current_divines = last.as_ref().and_then(SnapshotPoint::total_divines);

    let (change_divines, hours, divines_per_hour) = match (&first, &last) {
        (Some(first), Some(last)) if selected.len() >= 2 => {
            let span_ms = last.taken_at - first.taken_at;
            let hours = (span_ms > 0).then(|| span_ms as f64 / 3_600_000.0);
            match (first.total_divines(), last.total_divines(), hours) {
                (Some(first_divines), Some(last_divines), Some(hours)) => {
                    let change = last_divines - first_divines;
                    let per_hour = if span_ms >= MIN_RATE_SPAN_MS {
                        Some(change / hours)
                    } else {
                        None
                    };
                    (Some(change), Some(hours), per_hour)
                }
                _ => (None, None, None),
            }
        }
        _ => (None, None, None),
    };

    RangeSummary {
        range,
        snapshot_count: selected.len(),
        first,
        last,
        current_divines,
        change_divines,
        hours,
        divines_per_hour,
    }
}

/// Points inside `range`, ending at `now`, oldest first. Shared by the summaries and the chart.
pub fn points_in_range(
    points: &[SnapshotPoint],
    range: Range,
    now: Timestamp,
) -> Vec<&SnapshotPoint> {
    let mut selected: Vec<&SnapshotPoint> = points
        .iter()
        .filter(|point| point.taken_at <= now)
        .filter(|point| match range.window_ms() {
            Some(window) => point.taken_at >= now - window,
            None => true,
        })
        .collect();
    selected.sort_by_key(|point| point.taken_at);
    selected
}

/// One category cell in the breakdown.
#[derive(Debug, Clone, PartialEq)]
pub struct CategorySlice {
    pub category: String,
    /// Short, display-safe label. Unique within one breakdown (see [`unique_labels`]).
    pub label: String,
    /// Icon of the most valuable item in this category, for the icon-only breakdown grid.
    pub icon_url: Option<String>,
    /// Value in chaos-equivalent.
    pub chaos: f64,
    /// Value in divines at the given rate (`None` if the rate is unusable).
    pub divines: Option<f64>,
    /// Fraction of the total, `0.0..=1.0`.
    pub share: f64,
}

/// Group items by category and order by value.
///
/// With up to [`BREAKDOWN_MAX_CELLS`] categories every category is shown. With more, the top
/// [`BREAKDOWN_TOP`] keep their cells and the remainder is summed into one "Other" cell.
pub fn breakdown(items: &[StashItem], chaos_per_divine: f64) -> Vec<CategorySlice> {
    let mut totals: BTreeMap<&str, f64> = BTreeMap::new();
    for item in items {
        *totals.entry(item.category.as_str()).or_insert(0.0) += item.total_chaos();
    }
    let total: f64 = totals.values().sum();

    let mut rows: Vec<(&str, f64)> = totals.into_iter().collect();
    // Descending value; ties break by category name so output is deterministic.
    rows.sort_by(|left, right| right.1.total_cmp(&left.1).then_with(|| left.0.cmp(right.0)));

    let icons = representative_icons(items);
    let merged = rows.len() > BREAKDOWN_MAX_CELLS;
    let mut slices: Vec<CategorySlice> = Vec::new();
    let mut other = 0.0;
    for (index, (category, chaos)) in rows.into_iter().enumerate() {
        if !merged || index < BREAKDOWN_TOP {
            let icon = icons.get(category).map(|(_, _, url)| (*url).to_owned());
            slices.push(slice(
                category.to_owned(),
                icon,
                chaos,
                total,
                chaos_per_divine,
            ));
        } else {
            other += chaos;
        }
    }
    if merged {
        slices.push(slice(
            "Other".to_owned(),
            None,
            other,
            total,
            chaos_per_divine,
        ));
    }

    let categories: Vec<String> = slices.iter().map(|slice| slice.category.clone()).collect();
    let labels = unique_labels(&categories);
    for (slice, label) in slices.iter_mut().zip(labels) {
        slice.label = label;
    }
    slices
}

fn representative_icons(items: &[StashItem]) -> BTreeMap<&str, (f64, &str, &str)> {
    // (value, name, url) of the most valuable item with an icon in each category. Ties break by
    // name so the representative icon is stable between renders and machines.
    let mut icons = BTreeMap::new();
    for item in items {
        let Some(url) = item.icon_url.as_deref() else {
            continue;
        };
        let value = item.total_chaos();
        let entry = icons.entry(item.category.as_str()).or_insert((
            f64::NEG_INFINITY,
            item.name.as_str(),
            url,
        ));
        if value > entry.0 || (value == entry.0 && item.name.as_str() < entry.1) {
            *entry = (value, item.name.as_str(), url);
        }
    }
    icons
}

fn slice(
    category: String,
    icon_url: Option<String>,
    chaos: f64,
    total: f64,
    chaos_per_divine: f64,
) -> CategorySlice {
    CategorySlice {
        category,
        label: String::new(),
        icon_url,
        chaos,
        divines: money::to_divines(chaos, chaos_per_divine),
        share: if total > 0.0 { chaos / total } else { 0.0 },
    }
}

/// Short display label for a category. Long names are abbreviated before the cell width does any
/// truncating, so similar categories stay distinguishable.
pub fn short_label(category: &str) -> String {
    match category {
        "Divination Cards" => "Div. Cards".to_owned(),
        "Divination Card" => "Div. Card".to_owned(),
        "Unique Armour" => "Uniq. Armour".to_owned(),
        "Unique Armours" => "Uniq. Armours".to_owned(),
        "Unique Weapon" => "Uniq. Weapon".to_owned(),
        "Unique Weapons" => "Uniq. Weapons".to_owned(),
        "Unique Accessory" => "Uniq. Accessory".to_owned(),
        "Unique Accessories" => "Uniq. Accessories".to_owned(),
        "Allflame Embers" => "Allflame".to_owned(),
        "Enshrouding Crystals" => "Enshroud Cryst.".to_owned(),
        other => other.to_owned(),
    }
}

/// Assign unique labels, disambiguating collisions with a numeric suffix. The suffix is only
/// needed for provider categories the static abbreviations do not know about.
pub fn unique_labels(categories: &[String]) -> Vec<String> {
    let mut used = BTreeMap::<String, usize>::new();
    let mut labels = Vec::with_capacity(categories.len());
    for category in categories {
        let base = short_label(category);
        let count = used.entry(base.clone()).or_insert(0);
        *count += 1;
        let label = if *count == 1 {
            base
        } else {
            format!("{base} #{count}")
        };
        labels.push(label);
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeClock;
    use crate::clock::Clock;

    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 86_400_000;

    fn point(id: i64, taken_at: i64, total_chaos: f64, rate: f64) -> SnapshotPoint {
        SnapshotPoint {
            id,
            taken_at,
            total_chaos,
            divine_rate_chaos: rate,
        }
    }

    fn close(actual: Option<f64>, expected: f64) -> bool {
        actual.is_some_and(|value| (value - expected).abs() < 1e-9)
    }

    fn close_opt(actual: Option<f64>, expected: Option<f64>) -> bool {
        match (actual, expected) {
            (Some(actual), Some(expected)) => (actual - expected).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        }
    }

    #[test]
    fn ranges_select_the_right_snapshots_and_totals() {
        let clock = FakeClock::new(1_700_000_000_000);
        let now = clock.now();
        let points = vec![
            point(1, now - 30 * DAY, 100.0, 10.0), // 10d
            point(2, now - 7 * DAY, 200.0, 20.0),  // 10d
            point(3, now - DAY, 300.0, 30.0),      // 10d
            point(4, now, 400.0, 40.0),            // 10d
        ];

        let lifetime = summarize(&points, Range::Lifetime, now);
        assert_eq!(lifetime.snapshot_count, 4);
        assert!(close(lifetime.current_divines, 10.0));
        assert!(close_opt(lifetime.hours, Some(720.0)));
        assert!(close(lifetime.divines_per_hour, 0.0));

        // Boundary snapshots (exactly 30d / 7d / 1d old) are included.
        assert_eq!(summarize(&points, Range::ThirtyDays, now).snapshot_count, 4);
        assert_eq!(summarize(&points, Range::SevenDays, now).snapshot_count, 3);
        assert_eq!(summarize(&points, Range::OneDay, now).snapshot_count, 2);
        assert!(close_opt(
            summarize(&points, Range::OneDay, now).hours,
            Some(24.0)
        ));
    }

    #[test]
    fn a_range_boundary_is_inclusive_and_excludes_one_millisecond_earlier() {
        let clock = FakeClock::new(1_700_000_000_000);
        let now = clock.now();
        let points = vec![
            point(1, now - DAY - 1, 100.0, 10.0), // just outside
            point(2, now - DAY, 200.0, 10.0),     // exactly on the boundary
            point(3, now, 300.0, 10.0),
        ];
        let summary = summarize(&points, Range::OneDay, now);
        assert_eq!(summary.snapshot_count, 2);
        assert_eq!(summary.first.unwrap().id, 2);
        assert_eq!(summary.last.unwrap().id, 3);
    }

    #[test]
    fn fewer_than_two_snapshots_means_na_rates() {
        let clock = FakeClock::new(1_700_000_000_000);
        let now = clock.now();
        let single = vec![point(1, clock.now(), 126.0, 394.0)];
        let summary = summarize(&single, Range::Lifetime, now);
        assert_eq!(summary.snapshot_count, 1);
        assert!(close_opt(summary.current_divines, Some(126.0 / 394.0)));
        assert_eq!(summary.divines_per_hour, None);
        assert_eq!(summary.change_divines, None);
        assert_eq!(summary.hours, None);
        assert!(!summary.is_available());

        let empty: Vec<SnapshotPoint> = vec![];
        let empty_summary = summarize(&empty, Range::Lifetime, now);
        assert_eq!(empty_summary.snapshot_count, 0);
        assert_eq!(empty_summary.current_divines, None);
        assert_eq!(empty_summary.divines_per_hour, None);
    }

    #[test]
    fn negative_deltas_are_allowed() {
        let clock = FakeClock::new(1_700_000_000_000);
        let now = clock.now();
        let points = vec![
            point(1, now - 24 * HOUR, 400.0, 10.0),
            point(2, now, 100.0, 10.0),
        ];
        let summary = summarize(&points, Range::OneDay, now);
        assert!(close_opt(summary.change_divines, Some(-30.0)));
        assert!(close_opt(summary.divines_per_hour, Some(-1.25)));
    }

    #[test]
    fn a_rate_change_uses_each_snapshots_own_rate() {
        let clock = FakeClock::new(1_700_000_000_000);
        let now = clock.now();
        // 100c @ 10 = 10d;  300c @ 20 = 15d.  A naive 15d - 100c/20 = 10d would be wrong.
        let points = vec![
            point(1, now - 24 * HOUR, 100.0, 10.0),
            point(2, now, 300.0, 20.0),
        ];
        let summary = summarize(&points, Range::OneDay, now);

        assert!(close(summary.first.as_ref().unwrap().total_divines(), 10.0));
        assert!(close(summary.last.as_ref().unwrap().total_divines(), 15.0));
        assert!(close_opt(summary.change_divines, Some(5.0)));
        assert!(close_opt(summary.divines_per_hour, Some(5.0 / 24.0)));

        // And the first point is unchanged after the newer rate exists (no recomputation).
        assert!(close(points[0].total_divines(), 10.0));
    }

    #[test]
    fn out_of_order_input_is_sorted_before_calculation() {
        let clock = FakeClock::new(1_700_000_000_000);
        let now = clock.now();
        let points = vec![
            point(2, now, 300.0, 10.0),
            point(1, now - 24 * HOUR, 100.0, 10.0),
        ];
        let summary = summarize(&points, Range::OneDay, now);
        assert_eq!(summary.first.unwrap().id, 1);
        assert_eq!(summary.last.unwrap().id, 2);
        assert!(close_opt(summary.divines_per_hour, Some(20.0 / 24.0)));
    }

    #[test]
    fn a_stale_latest_snapshot_makes_short_ranges_na() {
        // Clock is three days after the last snapshot.
        let last = 1_700_000_000_000;
        let now = last + 3 * DAY;
        let clock = FakeClock::new(now);
        assert_eq!(clock.now(), now);
        let points = vec![
            point(1, last - 7 * DAY, 100.0, 10.0),
            point(2, last, 200.0, 10.0),
        ];

        let one_day = summarize(&points, Range::OneDay, now);
        assert_eq!(one_day.snapshot_count, 0, "nothing inside the 1D window");
        assert_eq!(one_day.current_divines, None);
        assert_eq!(one_day.divines_per_hour, None);

        let seven_days = summarize(&points, Range::SevenDays, now);
        assert_eq!(seven_days.snapshot_count, 1);
        assert!(close(seven_days.current_divines, 20.0));
        assert_eq!(seven_days.divines_per_hour, None);
    }

    #[test]
    fn a_rate_needs_at_least_fifteen_minutes_of_span() {
        let now = 1_700_000_000_000;
        let at_least = vec![
            point(1, now - MIN_RATE_SPAN_MS, 100.0, 10.0),
            point(2, now, 110.0, 10.0),
        ];
        let summary = summarize(&at_least, Range::OneDay, now);
        assert!(close_opt(summary.divines_per_hour, Some(1.0 / 0.25)));

        let too_short = vec![
            point(1, now - MIN_RATE_SPAN_MS + 1, 100.0, 10.0),
            point(2, now, 110.0, 10.0),
        ];
        let summary = summarize(&too_short, Range::OneDay, now);
        assert_eq!(summary.divines_per_hour, None);
        // The total and its change are still shown.
        assert!(close(summary.current_divines, 11.0));
        assert!(close_opt(summary.change_divines, Some(1.0)));
    }

    #[test]
    fn a_hand_computed_45_day_timeline_matches_literal_constants() {
        // Hand-computed constants, not derived from the code under test.
        //   start of 30D: 100c / 10 = 10d
        //   now:          1180c / 10 = 118d
        //   delta 108d over 25 days = 600 h -> 0.18 d/h exactly.
        // The 60-day-old point is only in Lifetime, so the two ranges differ.
        let now = 1_700_000_000_000;
        let points = vec![
            point(1, now - 60 * DAY, 50.0, 10.0),  // 5d, only in Lifetime
            point(2, now - 25 * DAY, 100.0, 10.0), // 10d
            point(3, now, 1180.0, 10.0),           // 118d
        ];

        let thirty = summarize(&points, Range::ThirtyDays, now);
        assert_eq!(thirty.snapshot_count, 2);
        assert!(close(thirty.current_divines, 118.0));
        assert!(close_opt(thirty.change_divines, Some(108.0)));
        assert!(close_opt(thirty.hours, Some(600.0)));
        assert!(close(thirty.divines_per_hour, 0.18));

        let lifetime = summarize(&points, Range::Lifetime, now);
        assert_eq!(lifetime.snapshot_count, 3);
        assert_ne!(lifetime.snapshot_count, thirty.snapshot_count);
        assert!(close(lifetime.current_divines, 118.0));
        assert!(close_opt(lifetime.hours, Some(1440.0)));
    }

    #[test]
    fn identical_timestamps_cannot_divide_by_zero() {
        let now = 1_700_000_000_000;
        let points = vec![point(1, now, 100.0, 10.0), point(2, now, 200.0, 10.0)];
        let summary = summarize(&points, Range::Lifetime, now);
        assert_eq!(summary.snapshot_count, 2);
        assert_eq!(summary.hours, None);
        assert_eq!(summary.divines_per_hour, None);
    }

    fn breakdown_items(count: usize) -> Vec<StashItem> {
        (0..count)
            .map(|index| StashItem {
                name: format!("Item {index}"),
                tab: "tab".to_owned(),
                category: format!("Category {index:02}"),
                quantity: 1,
                unit_price_chaos: (count - index) as f64,
                icon_url: None,
            })
            .collect()
    }

    #[test]
    fn breakdown_shows_all_categories_up_to_twelve() {
        for count in [11, 12] {
            let items = breakdown_items(count);
            let slices = breakdown(&items, 10.0);
            assert_eq!(
                slices.len(),
                count,
                "{count} categories should all be shown"
            );
            assert!(slices.iter().all(|slice| slice.category != "Other"));
            assert_eq!(slices[0].category, "Category 00");
            assert_eq!(
                slices.last().unwrap().category,
                format!("Category {:02}", count - 1)
            );
        }
    }

    #[test]
    fn breakdown_merges_only_above_twelve_categories() {
        let items = breakdown_items(13);
        let slices = breakdown(&items, 10.0);
        assert_eq!(slices.len(), BREAKDOWN_MAX_CELLS, "11 cells + Other");
        assert_eq!(slices.last().unwrap().category, "Other");
        assert_eq!(slices[10].category, "Category 10");
        assert_eq!(slices[11].category, "Other");
    }

    #[test]
    fn breakdown_cells_sum_to_the_wealth_total_within_tolerance() {
        // Tolerance: 1e-9 chaos-equivalent (floating-point arithmetic only; display rounding is
        // applied later by `money` and is not part of this invariant).
        const TOLERANCE_CHAOS: f64 = 1e-9;
        for count in [1, 11, 12, 13, 40] {
            let items = breakdown_items(count);
            let expected: f64 = items.iter().map(|item| item.total_chaos()).sum();
            let sum: f64 = breakdown(&items, 10.0)
                .iter()
                .map(|slice| slice.chaos)
                .sum();
            assert!(
                (sum - expected).abs() < TOLERANCE_CHAOS,
                "{count} categories: {sum} != {expected}"
            );
        }
    }

    #[test]
    fn breakdown_uses_the_most_valuable_item_icon_for_each_category() {
        let items = vec![
            StashItem {
                name: "Cheap Orb".to_owned(),
                tab: "tab".to_owned(),
                category: "Currency".to_owned(),
                quantity: 10,
                unit_price_chaos: 1.0,
                icon_url: Some("https://web.poecdn.com/cheap.png".to_owned()),
            },
            StashItem {
                name: "Divine Orb".to_owned(),
                tab: "tab".to_owned(),
                category: "Currency".to_owned(),
                quantity: 2,
                unit_price_chaos: 394.0,
                icon_url: Some("https://web.poecdn.com/divine.png".to_owned()),
            },
            StashItem {
                name: "No icon".to_owned(),
                tab: "tab".to_owned(),
                category: "Maps".to_owned(),
                quantity: 1,
                unit_price_chaos: 5.0,
                icon_url: None,
            },
        ];
        let slices = breakdown(&items, 394.0);
        let currency = slices
            .iter()
            .find(|slice| slice.category == "Currency")
            .expect("currency slice");
        assert_eq!(
            currency.icon_url.as_deref(),
            Some("https://web.poecdn.com/divine.png")
        );
        let maps = slices
            .iter()
            .find(|slice| slice.category == "Maps")
            .expect("maps slice");
        assert_eq!(maps.icon_url, None);
    }

    #[test]
    fn merged_other_cell_has_no_icon() {
        let mut items = breakdown_items(13);
        for (index, item) in items.iter_mut().enumerate() {
            item.icon_url = Some(format!("https://web.poecdn.com/{index}.png"));
        }
        let slices = breakdown(&items, 10.0);
        let other = slices.last().expect("other slice");
        assert_eq!(other.category, "Other");
        assert_eq!(other.icon_url, None);
        assert!(
            slices[..BREAKDOWN_TOP]
                .iter()
                .all(|slice| slice.icon_url.is_some())
        );
    }

    #[test]
    fn long_category_labels_stay_distinguishable() {
        let categories: Vec<String> = [
            "Divination Cards",
            "Divination Card",
            "Unique Armour",
            "Unique Armours",
            "Unique Weapon",
            "Unique Weapons",
            "Unique Accessory",
            "Unique Accessories",
            "Allflame Embers",
            "Enshrouding Crystals",
            "Skill Gems",
            "Currency",
        ]
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
        let labels = unique_labels(&categories);
        let unique: std::collections::BTreeSet<&str> = labels.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), categories.len(), "labels: {labels:?}");
        assert!(labels.contains(&"Div. Cards".to_owned()));
        assert!(labels.contains(&"Uniq. Armour".to_owned()));
        assert!(labels.contains(&"Uniq. Weapon".to_owned()));
    }

    #[test]
    fn unknown_collisions_are_disambiguated() {
        let labels = unique_labels(&["Foo".to_owned(), "Foo".to_owned()]);
        assert_eq!(labels, ["Foo", "Foo #2"]);
        let slices = breakdown(
            &[
                StashItem {
                    name: "A".to_owned(),
                    tab: "tab".to_owned(),
                    category: "Unique Weapon".to_owned(),
                    quantity: 1,
                    unit_price_chaos: 2.0,
                    icon_url: None,
                },
                StashItem {
                    name: "B".to_owned(),
                    tab: "tab".to_owned(),
                    category: "Unique Weapons".to_owned(),
                    quantity: 1,
                    unit_price_chaos: 1.0,
                    icon_url: None,
                },
            ],
            10.0,
        );
        let labels: std::collections::BTreeSet<&str> =
            slices.iter().map(|slice| slice.label.as_str()).collect();
        assert_eq!(labels.len(), slices.len());
    }

    #[test]
    fn one_decimal_rounding_does_not_reorder_cells() {
        // 1.24d and 1.21d both render as "1.2d" at one decimal. Ordering uses exact values,
        // never the rounded display.
        let items = vec![
            StashItem {
                name: "A".to_owned(),
                tab: "tab".to_owned(),
                category: "A".to_owned(),
                quantity: 1,
                unit_price_chaos: 1.24,
                icon_url: None,
            },
            StashItem {
                name: "B".to_owned(),
                tab: "tab".to_owned(),
                category: "B".to_owned(),
                quantity: 1,
                unit_price_chaos: 1.21,
                icon_url: None,
            },
        ];
        let slices = breakdown(&items, 1.0);
        assert_eq!(slices[0].category, "A");
        assert_eq!(slices[1].category, "B");
        assert_eq!(money::format_value(1.24, 1.0), "1.2d");
        assert_eq!(money::format_value(1.21, 1.0), "1.2d");
    }

    #[test]
    fn breakdown_of_nothing_is_empty_and_shares_are_finite() {
        assert!(breakdown(&[], 394.0).is_empty());
        let zero = vec![StashItem {
            name: "Free".to_owned(),
            tab: "dump".to_owned(),
            category: "Currency".to_owned(),
            quantity: 1,
            unit_price_chaos: 0.0,
            icon_url: None,
        }];
        let slices = breakdown(&zero, 394.0);
        assert_eq!(slices.len(), 1);
        assert_eq!(slices[0].share, 0.0);
    }
}
