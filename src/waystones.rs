//! Pure PoE 2 waystone regex building.
//!
//! The site's `D()` generator is ported here; the data shape is the same token catalog used by
//! tablets (`docs/api-notes.md` §13). Trade/price/league/custom-text controls are omitted.

use crate::tablets::{RaritySet, TabletCatalog, TabletSelection, affix_regex, single_value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaystoneMatch {
    #[default]
    Any,
    All,
}

/// The five numeric "quantity & yield" fields. Empty means the filter is off.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WaystoneStats {
    pub item_rarity: String,
    pub pack_size: String,
    pub monster_rarity: String,
    pub monster_effectiveness: String,
    pub waystone_drop_chance: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WaystoneStateSet {
    pub corrupted: bool,
    pub uncorrupted: bool,
    pub delirious: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaystoneBuilder {
    pub rarities: RaritySet,
    /// 1–16. The default 1/16 is the "all tiers" state and emits nothing.
    pub tier_min: u8,
    pub tier_max: u8,
    /// 0–6. The default 0/6 is the "all revives" state and emits nothing.
    pub revives_min: u8,
    pub revives_max: u8,
    pub state: WaystoneStateSet,
    pub round10: bool,
    pub wanted_match: WaystoneMatch,
    pub wanted: Vec<TabletSelection>,
    pub unwanted: Vec<TabletSelection>,
    pub stats: WaystoneStats,
}

impl Default for WaystoneBuilder {
    fn default() -> Self {
        Self {
            rarities: RaritySet::default(),
            tier_min: 1,
            tier_max: 16,
            revives_min: 0,
            revives_max: 6,
            state: WaystoneStateSet::default(),
            round10: false,
            wanted_match: WaystoneMatch::Any,
            wanted: Vec::new(),
            unwanted: Vec::new(),
            stats: WaystoneStats::default(),
        }
    }
}

impl WaystoneBuilder {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_wanted(&self, id: i64) -> bool {
        self.wanted.iter().any(|selection| selection.id == id)
    }

    pub fn is_unwanted(&self, id: i64) -> bool {
        self.unwanted.iter().any(|selection| selection.id == id)
    }

    pub fn toggle_wanted(&mut self, id: i64) {
        toggle(&mut self.wanted, id);
    }

    pub fn toggle_unwanted(&mut self, id: i64) {
        toggle(&mut self.unwanted, id);
    }

    pub fn remove_wanted(&mut self, id: i64) {
        self.wanted.retain(|selection| selection.id != id);
    }

    pub fn remove_unwanted(&mut self, id: i64) {
        self.unwanted.retain(|selection| selection.id != id);
    }

    pub fn wanted_mut(&mut self, id: i64) -> Option<&mut TabletSelection> {
        self.wanted.iter_mut().find(|selection| selection.id == id)
    }

    pub fn unwanted_mut(&mut self, id: i64) -> Option<&mut TabletSelection> {
        self.unwanted
            .iter_mut()
            .find(|selection| selection.id == id)
    }

    pub fn wanted_value(&self, id: i64) -> Option<u32> {
        self.wanted
            .iter()
            .find(|selection| selection.id == id)
            .and_then(|selection| selection.value)
    }

    pub fn unwanted_value(&self, id: i64) -> Option<u32> {
        self.unwanted
            .iter()
            .find(|selection| selection.id == id)
            .and_then(|selection| selection.value)
    }

    pub fn clear_mods(&mut self) {
        self.wanted.clear();
        self.unwanted.clear();
    }

    /// The generated search string. Parts are joined with one space; the site sometimes leaves a
    /// double space after a wanted-only modifier group, which has no effect on the regex.
    pub fn build_regex(&self, catalog: &TabletCatalog) -> String {
        let mut parts = Vec::new();
        if let Some(rarity) = self.rarities.regex() {
            parts.push(rarity);
        }
        if let Some(tier) = tier_regex(self.tier_min, self.tier_max) {
            parts.push(tier);
        }
        if let Some(revives) = revives_regex(self.revives_min, self.revives_max) {
            parts.push(revives);
        }
        parts.extend(self.modifier_parts(catalog));
        if let Some(state) = state_regex(self.state) {
            parts.push(state);
        }
        parts.extend(self.stat_parts());
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned()
    }

    pub fn length(&self, catalog: &TabletCatalog) -> usize {
        self.build_regex(catalog).chars().count()
    }

    fn modifier_parts(&self, catalog: &TabletCatalog) -> Vec<String> {
        let mut parts = Vec::new();
        let wanted = affixes(&self.wanted, catalog, self.round10);
        if !wanted.is_empty() {
            if self.wanted_match == WaystoneMatch::All {
                for affix in wanted {
                    parts.push(format!("\"{affix}\""));
                }
            } else {
                parts.push(format!("\"{}\"", wanted.join("|")));
            }
        }
        let unwanted = affixes(&self.unwanted, catalog, self.round10);
        if !unwanted.is_empty() {
            parts.push(format!("\"!{}\"", unwanted.join("|")));
        }
        parts
    }

    fn stat_parts(&self) -> Vec<String> {
        [
            ("m rar.*", &self.stats.item_rarity),
            ("p c.*", &self.stats.waystone_drop_chance),
            ("r ef.*", &self.stats.monster_effectiveness),
            ("r rar.*", &self.stats.monster_rarity),
            ("k s.*", &self.stats.pack_size),
        ]
        .into_iter()
        .filter_map(|(prefix, value)| stat_regex(prefix, value, self.round10))
        .collect()
    }
}

fn toggle(list: &mut Vec<TabletSelection>, id: i64) {
    if let Some(index) = list.iter().position(|selection| selection.id == id) {
        list.remove(index);
    } else {
        list.push(TabletSelection { id, value: None });
    }
}

fn affixes(selections: &[TabletSelection], catalog: &TabletCatalog, round10: bool) -> Vec<String> {
    selections
        .iter()
        .filter_map(|selection| {
            catalog
                .token(selection.id)
                .map(|token| affix_regex(token, selection.value, round10))
        })
        .collect()
}

/// The site's `O(tier)`. The tier is shown as `"er r 5\)"` / `"er 1[0123456]\)"`, which matches
/// the in-game "Waystone Tier: N" line as a substring.
fn tier_regex(min: u8, max: u8) -> Option<String> {
    let min = i32::from(min);
    let max = i32::from(max);
    if (min == 0 && max == 0)
        || (max != 0 && min > max)
        || min < 1
        || max < 1
        || (min <= 1 && max == 16)
    {
        return None;
    }
    let top = if max == 0 { 16 } else { max };
    let low: Vec<i32> = (min..(10.min(top + 1))).collect();
    let high: Vec<i32> = (10.max(min)..(top + 1)).collect();
    let low_part = if low.len() <= 1 {
        low.first()
            .map(|value| value.to_string())
            .unwrap_or_default()
    } else if low.len() > 2 {
        format!("[{}-{}]", low[0], low[low.len() - 1])
    } else {
        format!(
            "[{}]",
            low.iter().map(ToString::to_string).collect::<String>()
        )
    };
    let high_part = if high.len() <= 1 {
        high.first()
            .map(|value| value.to_string())
            .unwrap_or_default()
    } else {
        let digits: String = high
            .iter()
            .map(|value| value.to_string().chars().last().unwrap_or('0').to_string())
            .collect();
        format!("1[{digits}]")
    };
    let pieces: Vec<String> = [
        if low_part.is_empty() {
            String::new()
        } else {
            format!("r {low_part}\\)")
        },
        if high_part.is_empty() {
            String::new()
        } else {
            format!("{high_part}\\)")
        },
    ]
    .into_iter()
    .filter(|piece| !piece.is_empty())
    .collect();
    if pieces.is_empty() {
        None
    } else {
        Some(format!("\"er {}\"", pieces.join("|")))
    }
}

/// The site's `k(revives)`.
fn revives_regex(min: u8, max: u8) -> Option<String> {
    if min > max || (min == 0 && max == 6) {
        return None;
    }
    let values: Vec<u8> = (min..=max).collect();
    let list = if values.len() <= 1 {
        values.first().map(u8::to_string).unwrap_or_default()
    } else if values.len() > 2 {
        format!("[{}-{}]", values[0], values[values.len() - 1])
    } else {
        format!("[{}]", values.iter().map(u8::to_string).collect::<String>())
    };
    Some(format!("\"le: {list}\""))
}

/// The site's `j(state)`.
fn state_regex(state: WaystoneStateSet) -> Option<String> {
    let mut parts = Vec::new();
    if state.delirious {
        parts.push("delir".to_owned());
    }
    if state.corrupted && !state.uncorrupted {
        parts.push("corr".to_owned());
    } else if !state.corrupted && state.uncorrupted {
        parts.push("!corr".to_owned());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// The site's `N(prefix, d(value, round10))`.
fn stat_regex(prefix: &str, value: &str, round10: bool) -> Option<String> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let value = digits.parse::<u32>().ok()?;
    let pattern = single_value(value, round10);
    if pattern.is_empty() {
        None
    } else {
        Some(format!("\"{prefix}{pattern}%\""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> TabletCatalog {
        TabletCatalog::from_json(
            "0.5.5.10",
            "cd8569b",
            include_str!("../tests/fixtures/tablets/poe2re_waystones_synthetic.json"),
        )
        .expect("waystone fixture parses")
    }

    fn builder() -> WaystoneBuilder {
        WaystoneBuilder::default()
    }

    fn id(regex: &str) -> i64 {
        catalog()
            .tokens
            .iter()
            .find(|token| token.regex == regex)
            .unwrap()
            .id
    }

    #[test]
    fn the_fixture_parses_with_waystone_tags_and_names() {
        let catalog = catalog();
        assert_eq!(catalog.tokens.len(), 8);
        assert_eq!(catalog.tag_count("map_key_low"), 4);
        assert_eq!(catalog.tag_count("map_key_highest"), 6);
        assert_eq!(catalog.tag_count("default"), 1);
        let token = catalog.token(id("tak")).unwrap();
        assert_eq!(token.ranges, vec![(15, 30)]);
        assert_eq!(
            token.display_text(),
            "Monsters take #% reduced Extra Damage from Critical Hits"
        );
    }

    #[test]
    fn defaults_emit_an_empty_regex() {
        assert_eq!(builder().build_regex(&catalog()), "");
    }

    #[test]
    fn tier_and_revive_rules_match_the_site() {
        let catalog = catalog();
        for (min, max, expected) in [
            (5, 5, "\"er r 5\\)\""),
            (5, 10, "\"er r [5-9]\\)|10\\)\""),
            (2, 9, "\"er r [2-9]\\)\""),
            (10, 16, "\"er 1[0123456]\\)\""),
            (1, 16, ""),
            (0, 0, ""),
        ] {
            let mut builder = builder();
            builder.tier_min = min;
            builder.tier_max = max;
            assert_eq!(builder.build_regex(&catalog), expected);
        }
        for (min, max, expected) in [
            (5, 5, "\"le: 5\""),
            (1, 2, "\"le: [12]\""),
            (0, 5, "\"le: [0-5]\""),
            (0, 6, ""),
        ] {
            let mut builder = builder();
            builder.revives_min = min;
            builder.revives_max = max;
            assert_eq!(builder.build_regex(&catalog), expected);
        }
    }

    #[test]
    fn rarity_and_state_rules_match_the_site() {
        let catalog = catalog();
        let mut builder = builder();
        builder.rarities.rare = true;
        assert_eq!(builder.build_regex(&catalog), "\"y: r\"");
        builder.rarities.magic = true;
        assert_eq!(builder.build_regex(&catalog), "\"y: (m|r)\"");
        builder.rarities.normal = true;
        assert_eq!(builder.build_regex(&catalog), "");

        builder = WaystoneBuilder::default();
        builder.state.corrupted = true;
        assert_eq!(builder.build_regex(&catalog), "corr");
        builder.state.corrupted = false;
        builder.state.uncorrupted = true;
        assert_eq!(builder.build_regex(&catalog), "!corr");
        builder.state.delirious = true;
        assert_eq!(builder.build_regex(&catalog), "delir !corr");
    }

    #[test]
    fn wanted_and_unwanted_mods_match_the_site() {
        let catalog = catalog();
        let mut builder = builder();
        builder.toggle_wanted(id("tak"));
        builder.toggle_wanted(id("gn"));
        assert_eq!(builder.build_regex(&catalog), "\"tak|gn\"");
        builder.wanted_match = WaystoneMatch::All;
        assert_eq!(builder.build_regex(&catalog), "\"tak\" \"gn\"");
        builder.toggle_unwanted(id("f l"));
        assert_eq!(builder.build_regex(&catalog), "\"tak\" \"gn\" \"!f l\"");
    }

    #[test]
    fn yield_stat_rules_match_the_site() {
        let catalog = catalog();
        let mut builder = builder();
        builder.stats.item_rarity = "80".to_owned();
        builder.stats.pack_size = "20".to_owned();
        builder.stats.monster_rarity = "30".to_owned();
        builder.stats.monster_effectiveness = "25".to_owned();
        builder.stats.waystone_drop_chance = "40".to_owned();
        assert_eq!(
            builder.build_regex(&catalog),
            "\"m rar.*([8-9].|\\d..)%\" \"p c.*([4-9].|\\d..)%\" \"r ef.*(2[5-9]|[3-9].|\\d..)%\" \"r rar.*([3-9].|\\d..)%\" \"k s.*([2-9].|\\d..)%\""
        );
        builder.stats.waystone_drop_chance.clear();
        assert!(!builder.build_regex(&catalog).contains("p c.*"));
    }

    #[test]
    fn the_combined_example_matches_the_site() {
        let catalog = catalog();
        let mut builder = builder();
        builder.rarities.rare = true;
        builder.tier_min = 5;
        builder.tier_max = 10;
        builder.revives_min = 1;
        builder.revives_max = 2;
        builder.stats.item_rarity = "80".to_owned();
        builder.toggle_wanted(id("tak"));
        builder.state.delirious = true;
        assert_eq!(
            builder.build_regex(&catalog),
            "\"y: r\" \"er r [5-9]\\)|10\\)\" \"le: [12]\" \"tak\" delir \"m rar.*([8-9].|\\d..)%\""
        );
    }

    #[test]
    fn reset_clears_every_control() {
        let mut builder = builder();
        builder.rarities.rare = true;
        builder.tier_min = 5;
        builder.state.corrupted = true;
        builder.toggle_wanted(id("tak"));
        builder.stats.item_rarity = "80".to_owned();
        builder.reset();
        assert_eq!(builder, WaystoneBuilder::default());
    }
}
