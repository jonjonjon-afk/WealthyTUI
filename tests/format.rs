//! The golden examples from `docs/SPEC.md` §6 (derived from the Wealthy Exile screenshot).
//!
//! The implied divine rate is 394c. Some screenshot values are rounded or truncated, so rows carry
//! the value the site displayed; we assert the *formatting* of that value, not recomputation.

use wealthytui::money::{format_divines, format_quantity, format_value};

const RATE: f64 = 394.0;

struct GoldenRow {
    name: &'static str,
    tab: &'static str,
    quantity: u64,
    quantity_text: &'static str,
    unit_price_chaos: f64,
    unit_text: &'static str,
    total_chaos: f64,
    total_text: &'static str,
}

const GOLDEN_ROWS: &[GoldenRow] = &[
    GoldenRow {
        name: "Divine Orb",
        tab: "$$$",
        quantity: 8,
        quantity_text: "8",
        unit_price_chaos: 394.0,
        unit_text: "394c",
        total_chaos: 3_152.0,
        total_text: "8d",
    },
    GoldenRow {
        name: "Chaos Orb",
        tab: "$$$",
        quantity: 617,
        quantity_text: "617",
        unit_price_chaos: 1.0,
        unit_text: "1c",
        total_chaos: 617.0,
        total_text: "1.6d",
    },
    GoldenRow {
        name: "Thunderstorm - 20/0",
        tab: "GEM",
        quantity: 1,
        quantity_text: "1",
        unit_price_chaos: 394.0,
        unit_text: "394c",
        total_chaos: 394.0,
        total_text: "394c",
    },
    GoldenRow {
        name: "Rogue's Marker",
        tab: "$$$",
        quantity: 48_213,
        quantity_text: "48,213",
        unit_price_chaos: 0.006,
        unit_text: "0.006c",
        total_chaos: 306.0,
        total_text: "306c",
    },
    GoldenRow {
        name: "Vivid Crystallised Life",
        tab: "$$$",
        quantity: 1_356,
        quantity_text: "1,356",
        unit_price_chaos: 0.2,
        unit_text: "0.2c",
        total_chaos: 267.0,
        total_text: "267c",
    },
    GoldenRow {
        name: "The Journalist",
        tab: "DIVINATION",
        quantity: 1,
        quantity_text: "1",
        unit_price_chaos: 212.0,
        unit_text: "212c",
        total_chaos: 212.0,
        total_text: "212c",
    },
    GoldenRow {
        name: "Harvest Scarab of Doubling",
        tab: "FRAGS",
        quantity: 1,
        quantity_text: "1",
        unit_price_chaos: 137.0,
        unit_text: "137c",
        total_chaos: 137.0,
        total_text: "137c",
    },
    GoldenRow {
        name: "Scroll of Wisdom",
        tab: "$$$",
        quantity: 433,
        quantity_text: "433",
        unit_price_chaos: 0.2,
        unit_text: "0.2c",
        total_chaos: 100.0,
        total_text: "100c",
    },
    GoldenRow {
        name: "Prismatic Catalyst",
        tab: "$$$",
        quantity: 1,
        quantity_text: "1",
        unit_price_chaos: 84.0,
        unit_text: "84c",
        total_chaos: 84.0,
        total_text: "84c",
    },
    GoldenRow {
        name: "Chromatic Orb",
        tab: "$$$",
        quantity: 16,
        quantity_text: "16",
        unit_price_chaos: 4.3,
        unit_text: "4.3c",
        total_chaos: 68.0,
        total_text: "68c",
    },
];

#[test]
fn every_golden_row_matches_the_screenshot() {
    assert_eq!(GOLDEN_ROWS.len(), 10, "the SPEC lists ten golden rows");
    for row in GOLDEN_ROWS {
        assert_eq!(
            format_quantity(row.quantity),
            row.quantity_text,
            "quantity for {} ({})",
            row.name,
            row.tab
        );
        assert_eq!(
            format_value(row.unit_price_chaos, RATE),
            row.unit_text,
            "unit price for {} ({})",
            row.name,
            row.tab
        );
        assert_eq!(
            format_value(row.total_chaos, RATE),
            row.total_text,
            "total for {} ({})",
            row.name,
            row.tab
        );
    }
}

#[test]
fn the_wealth_panel_shows_23_divines() {
    assert_eq!(format_value(23.0 * RATE, RATE), "23d");
}

#[test]
fn the_breakdown_cells_match_the_screenshot() {
    // Order as printed in the screenshot: 13d, 1.6d, 126c, 74c, 3.1d, 1.2d, 101c, 46c, 2.3d,
    // 340c, 99c, 41c. Values given in divines are converted to chaos before formatting.
    let cells: &[(f64, &str)] = &[
        (13.0 * RATE, "13d"),
        (1.6 * RATE, "1.6d"),
        (126.0, "126c"),
        (74.0, "74c"),
        (3.1 * RATE, "3.1d"),
        (1.2 * RATE, "1.2d"),
        (101.0, "101c"),
        (46.0, "46c"),
        (2.3 * RATE, "2.3d"),
        (340.0, "340c"),
        (99.0, "99c"),
        (41.0, "41c"),
    ];
    let rendered: Vec<String> = cells
        .iter()
        .map(|(chaos, _)| format_value(*chaos, RATE))
        .collect();
    let expected: Vec<&str> = cells.iter().map(|(_, text)| *text).collect();
    assert_eq!(rendered, expected);
}

#[test]
fn divines_per_hour_uses_the_divines_formatter() {
    // The SPEC's example is "+0.4d/h".
    assert_eq!(format_divines(0.4), "0.4d");
    assert_eq!(format_divines(-0.4), "-0.4d");
    assert_eq!(format_divines(f64::NAN), "n/a");
}
