//! Plain-text dump used by `--dump` (the Milestone 1 gate) and by e2e smoke tests.
//!
//! This is not the TUI. It prints one table and exits, which proves the core works before any
//! terminal code runs.

use crate::model::{Game, StashData};
use crate::money::{format_quantity, format_value};

/// Render the dump. Deterministic for a given [`StashData`] and rate.
pub fn render(
    data: &StashData,
    chaos_per_divine: f64,
    source: &str,
    game: Game,
    league: &str,
) -> String {
    let mut rows: Vec<&crate::model::StashItem> = data.items.iter().collect();
    rows.sort_by(|left, right| {
        right
            .total_chaos()
            .total_cmp(&left.total_chaos())
            .then_with(|| left.name.cmp(&right.name))
    });

    let total_chaos: f64 = rows.iter().map(|item| item.total_chaos()).sum();
    let quantities: Vec<String> = rows
        .iter()
        .map(|item| format_quantity(item.quantity))
        .collect();
    let units: Vec<String> = rows
        .iter()
        .map(|item| format_value(item.unit_price_chaos, chaos_per_divine))
        .collect();
    let totals: Vec<String> = rows
        .iter()
        .map(|item| format_value(item.total_chaos(), chaos_per_divine))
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
    out.push_str("stash-tui dump — synthetic data, no network\n");
    out.push_str(&format!(
        "source={source}  game={game}  league={league}  divine_rate={}c  items={}\n",
        crate::money::format_rate(chaos_per_divine),
        rows.len()
    ));
    out.push_str(&format!(
        "total: {} ({})\n\n",
        format_value(total_chaos, chaos_per_divine),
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
        data.tabs.len()
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StashItem;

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
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
        }
    }

    #[test]
    fn rows_are_sorted_by_total_descending() {
        let rendered = render(&data(), 394.0, "mock", Game::Poe1, "Allflame");
        let divine = rendered.find("Divine Orb").unwrap();
        let chaos = rendered.find("Chaos Orb").unwrap();
        let scroll = rendered.find("Scroll of Wisdom").unwrap();
        assert!(divine < chaos, "divine should come before chaos");
        assert!(chaos < scroll, "chaos should come before scroll");
    }

    #[test]
    fn numbers_use_the_money_module_and_thousands_separators() {
        let rendered = render(&data(), 394.0, "mock", Game::Poe1, "Allflame");
        assert!(rendered.contains("1,356"), "{rendered}");
        assert!(rendered.contains("8d"), "{rendered}");
        assert!(rendered.contains("394c"), "{rendered}");
        assert!(rendered.contains("433"), "{rendered}");
    }

    #[test]
    fn header_names_source_game_and_league() {
        let rendered = render(&data(), 394.0, "mock", Game::Poe1, "Allflame");
        assert!(rendered.contains("source=mock"));
        assert!(rendered.contains("game=poe1"));
        assert!(rendered.contains("league=Allflame"));
        assert!(
            rendered.contains("synthetic"),
            "synthetic data must be labelled"
        );
    }

    #[test]
    fn empty_stash_renders_without_panicking() {
        let empty = StashData {
            items: vec![],
            tabs: vec![],
            synced_at: 0,
            read_at: 0,
        };
        let rendered = render(&empty, 394.0, "mock", Game::Poe2, "Standard");
        assert!(rendered.contains("0 items"));
    }
}
