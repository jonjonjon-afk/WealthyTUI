//! Plain-text dump used by `--dump` and by smoke tests.
//!
//! This is not the TUI. It prints one table, the database path it wrote to, and the four range
//! summaries, then exits.

use std::path::Path;

use crate::aggregate::RangeSummary;
use crate::model::{Game, StashData};
use crate::money::{format_divines, format_quantity, format_value};

/// Everything the dump needs, so the signature does not grow one argument at a time.
pub struct DumpContext<'a> {
    pub data: &'a StashData,
    pub chaos_per_divine: f64,
    pub source: &'a str,
    pub game: Game,
    pub league: &'a str,
    pub database: &'a Path,
    pub snapshot_id: i64,
    /// The snapshot's observation time (Wealthy Exile `lastSynced` for live).
    pub snapshot_taken_at: crate::model::Timestamp,
    pub now: crate::model::Timestamp,
    pub summaries: &'a [RangeSummary],
    /// Optional one-line note, e.g. a duplicate live read.
    pub note: Option<&'a str>,
}

/// Render the dump. Deterministic for a given context.
pub fn render(context: &DumpContext<'_>) -> String {
    let rows = sorted_rows(context.data);
    let total_chaos: f64 = rows.iter().map(|item| item.total_chaos()).sum();
    let quantities: Vec<String> = rows
        .iter()
        .map(|item| format_quantity(item.quantity))
        .collect();
    let units: Vec<String> = rows
        .iter()
        .map(|item| format_value(item.unit_price_chaos, context.chaos_per_divine))
        .collect();
    let totals: Vec<String> = rows
        .iter()
        .map(|item| format_value(item.total_chaos(), context.chaos_per_divine))
        .collect();

    let name_width = rows
        .iter()
        .map(|item| item.name.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let tab_width = rows
        .iter()
        .map(|item| item.tab.chars().count())
        .max()
        .unwrap_or(3)
        .max(3);
    let category_width = rows
        .iter()
        .map(|item| item.category.chars().count())
        .max()
        .unwrap_or(8)
        .max(8);
    let quantity_width = quantities
        .iter()
        .map(|value| value.chars().count())
        .max()
        .unwrap_or(3)
        .max(3);
    let unit_width = units
        .iter()
        .map(|value| value.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let total_width = totals
        .iter()
        .map(|value| value.chars().count())
        .max()
        .unwrap_or(5)
        .max(5);

    let mut out = String::new();
    let flavour = if context.source == "mock" {
        "synthetic mock data, no network"
    } else {
        "provider data"
    };
    out.push_str(&format!("wealthytui dump — {flavour}\n"));
    out.push_str(&format!(
        "source={}  game={}  league={}  divine_rate={}c  items={}\n",
        context.source,
        context.game,
        context.league,
        crate::money::format_rate(context.chaos_per_divine),
        rows.len()
    ));
    out.push_str(&format!("database: {}\n", context.database.display()));
    out.push_str(&format!(
        "snapshot: id={} taken_at={}\n",
        context.snapshot_id, context.snapshot_taken_at
    ));
    if let Some(note) = context.note {
        out.push_str(&format!("note: {note}\n"));
    }
    out.push_str(&format!(
        "total: {} ({})\n\n",
        format_value(total_chaos, context.chaos_per_divine),
        format_value(total_chaos, 0.0)
    ));

    let header = format!(
        "{:<name_width$}  {:<tab_width$}  {:<category_width$}  {:>quantity_width$}  {:>unit_width$}  {:>total_width$}",
        "NAME", "TAB", "CATEGORY", "QTY", "UNIT", "TOTAL"
    );
    out.push_str(&header);
    out.push('\n');
    out.push_str(&"-".repeat(header.chars().count()));
    out.push('\n');

    for (index, item) in rows.iter().enumerate() {
        out.push_str(&format!(
            "{:<name_width$}  {:<tab_width$}  {:<category_width$}  {:>quantity_width$}  {:>unit_width$}  {:>total_width$}\n",
            item.name, item.tab, item.category, quantities[index], units[index], totals[index]
        ));
    }

    out.push('\n');
    out.push_str(&format!(
        "{} items across {} tabs\n",
        format_quantity(rows.len() as u64),
        context.data.tabs.len()
    ));
    out.push_str("ranges:\n");
    for summary in context.summaries {
        let current = summary
            .current_divines
            .map(format_divines)
            .unwrap_or_else(|| "n/a".to_owned());
        let per_hour = summary
            .divines_per_hour
            .map(|rate| format!("{}/h", format_divines(rate)))
            .unwrap_or_else(|| "n/a".to_owned());
        let plural = if summary.snapshot_count == 1 { "" } else { "s" };
        out.push_str(&format!(
            "  {:<8}  {:>10}  {:>12}  ({} snapshot{})\n",
            summary.range.label(),
            current,
            per_hour,
            summary.snapshot_count,
            plural
        ));
    }
    out
}

fn sorted_rows(data: &StashData) -> Vec<&crate::model::StashItem> {
    let mut rows: Vec<&crate::model::StashItem> = data.items.iter().collect();
    rows.sort_by(|left, right| {
        right
            .total_chaos()
            .total_cmp(&left.total_chaos())
            .then_with(|| left.name.cmp(&right.name))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::{Range, summarize};
    use crate::model::{SnapshotPoint, StashItem, StashTab};
    use std::path::{Path, PathBuf};

    fn item(name: &str, tab: &str, quantity: u64, unit_price_chaos: f64) -> StashItem {
        StashItem {
            name: name.to_owned(),
            tab: tab.to_owned(),
            category: "Currency".to_owned(),
            quantity,
            unit_price_chaos,
            icon_url: None,
        }
    }

    fn data() -> StashData {
        StashData {
            items: vec![
                item("Chaos Orb", "$$$", 1_356, 1.0),
                item("Divine Orb", "$$$", 8, 394.0),
                item("Scroll of Wisdom", "dump", 433, 0.2),
            ],
            tabs: vec![StashTab {
                id: "$$$".to_owned(),
                name: "$$$".to_owned(),
                colour: None,
                position: 0,
                item_count: 2,
                total_chaos: 394.0,
                stale: false,
                kind: None,
            }],
            synced_at: 0,
            read_at: 1_700_000_000_000,
            league: None,
        }
    }

    fn context<'a>(
        data: &'a StashData,
        database: &'a Path,
        summaries: &'a [RangeSummary],
    ) -> DumpContext<'a> {
        DumpContext {
            data,
            chaos_per_divine: 394.0,
            source: "mock",
            game: Game::Poe1,
            league: "Standard",
            database,
            snapshot_id: 7,
            snapshot_taken_at: data.synced_at,
            now: data.read_at,
            summaries,
            note: None,
        }
    }

    #[test]
    fn rows_are_sorted_by_total_descending() {
        let data = data();
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| summarize(&[], *range, data.read_at))
            .collect();
        let rendered = render(&context(&data, Path::new("/tmp/mock.sqlite3"), &summaries));
        let divine = rendered.find("Divine Orb").unwrap();
        let chaos = rendered.find("Chaos Orb").unwrap();
        let scroll = rendered.find("Scroll of Wisdom").unwrap();
        assert!(divine < chaos, "divine should come before chaos");
        assert!(chaos < scroll, "chaos should come before scroll");
    }

    #[test]
    fn numbers_use_the_money_module_and_thousands_separators() {
        let data = data();
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| summarize(&[], *range, data.read_at))
            .collect();
        let rendered = render(&context(&data, Path::new("/tmp/mock.sqlite3"), &summaries));
        assert!(rendered.contains("1,356"), "{rendered}");
        assert!(rendered.contains("8d"), "{rendered}");
        assert!(rendered.contains("394c"), "{rendered}");
        assert!(rendered.contains("433"), "{rendered}");
    }

    #[test]
    fn header_names_source_game_league_database_and_snapshot() {
        let data = data();
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| summarize(&[], *range, data.read_at))
            .collect();
        let database = PathBuf::from("/tmp/mock.sqlite3");
        let rendered = render(&context(&data, &database, &summaries));
        assert!(rendered.contains("source=mock"));
        assert!(rendered.contains("game=poe1"));
        assert!(rendered.contains("league=Standard"));
        assert!(
            rendered.contains("synthetic"),
            "synthetic data must be labelled"
        );
        assert!(rendered.contains("database: /tmp/mock.sqlite3"));
        assert!(rendered.contains("snapshot: id=7"));
    }

    #[test]
    fn ranges_show_na_below_two_snapshots() {
        let data = data();
        let clock_points = vec![SnapshotPoint {
            id: 1,
            taken_at: 1_700_000_000_000,
            total_chaos: 394.0,
            divine_rate_chaos: 394.0,
        }];
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| summarize(&clock_points, *range, data.read_at))
            .collect();
        let rendered = render(&context(&data, Path::new("/tmp/mock.sqlite3"), &summaries));
        assert!(rendered.contains("ranges:"), "{rendered}");
        assert!(rendered.contains("n/a"), "{rendered}");
        assert!(rendered.contains("1 snapshot)"), "{rendered}");
    }

    #[test]
    fn empty_stash_renders_without_panicking() {
        let empty = StashData {
            items: vec![],
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
            league: None,
        };
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| summarize(&[], *range, empty.read_at))
            .collect();
        let rendered = render(&context(&empty, Path::new("/tmp/mock.sqlite3"), &summaries));
        assert!(rendered.contains("0 items"));
    }
}
