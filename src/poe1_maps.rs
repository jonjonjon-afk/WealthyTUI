//! Pure Path of Exile 1 map-mod regex building.
//!
//! Ported from poe.re's `OptimizedMapOutput-*.js`. The important difference from a simple token
//! join is the `optimizationTable`: combinations of bad mods are replaced by one shorter fragment.
//! Good mods are never optimised because the site maps them back through the token list, so only
//! the bad list uses the table. English translations are baked in; the popup has no language switch.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::poe1_number::value_regex;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapParseError {
    #[error("map data is not valid JSON: {0}")]
    Json(String),
    #[error("map data has no tokens")]
    Empty,
    #[error("map token {id} has an empty regex")]
    EmptyRegex { id: i64 },
    #[error("map token id {id} appears more than once")]
    DuplicateId { id: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MapReward {
    #[serde(rename = "type")]
    pub kind: String,
    pub value: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapToken {
    pub id: i64,
    pub regex: String,
    pub raw_text: String,
    pub generalized_text: String,
    /// Higher means more dangerous.
    pub scary: i64,
    pub nightmare: bool,
    pub prefix: bool,
    pub rewards: Vec<MapReward>,
}

impl MapToken {
    pub fn display_text(&self) -> String {
        self.raw_text.replace('|', " · ")
    }

    pub fn search_text(&self) -> String {
        format!("{} {}", self.raw_text, self.generalized_text).to_lowercase()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OptimizationEntry {
    ids: Vec<i64>,
    regex: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapCatalog {
    pub patch: String,
    pub commit: String,
    pub tokens: Vec<MapToken>,
    optimization: BTreeMap<String, OptimizationEntry>,
}

#[derive(Debug, Deserialize)]
struct RawCatalog {
    #[serde(default)]
    tokens: Vec<RawToken>,
    #[serde(rename = "optimizationTable", default)]
    optimization_table: BTreeMap<String, RawOptimization>,
}

#[derive(Debug, Deserialize)]
struct RawToken {
    id: i64,
    regex: String,
    #[serde(rename = "rawText")]
    raw_text: String,
    #[serde(rename = "generalizedText", default)]
    generalized_text: String,
    #[serde(default)]
    options: RawOptions,
}

#[derive(Debug, Default, Deserialize)]
struct RawOptions {
    #[serde(default)]
    scary: i64,
    #[serde(default)]
    nm: bool,
    #[serde(default)]
    prefix: bool,
    #[serde(default)]
    rewards: Vec<MapReward>,
}

#[derive(Debug, Deserialize)]
struct RawOptimization {
    #[serde(default)]
    ids: Vec<i64>,
    #[serde(default)]
    regex: String,
}

impl MapCatalog {
    pub fn from_json(
        patch: impl Into<String>,
        commit: impl Into<String>,
        body: &str,
    ) -> Result<Self, MapParseError> {
        let raw: RawCatalog =
            serde_json::from_str(body).map_err(|error| MapParseError::Json(error.to_string()))?;
        if raw.tokens.is_empty() {
            return Err(MapParseError::Empty);
        }
        let mut seen = BTreeSet::new();
        let mut tokens = Vec::with_capacity(raw.tokens.len());
        for token in raw.tokens {
            if token.regex.trim().is_empty() {
                return Err(MapParseError::EmptyRegex { id: token.id });
            }
            if !seen.insert(token.id) {
                return Err(MapParseError::DuplicateId { id: token.id });
            }
            tokens.push(MapToken {
                id: token.id,
                regex: token.regex,
                raw_text: token.raw_text,
                generalized_text: token.generalized_text,
                scary: token.options.scary,
                nightmare: token.options.nm,
                prefix: token.options.prefix,
                rewards: token.options.rewards,
            });
        }
        let optimization = raw
            .optimization_table
            .into_iter()
            .filter(|(_, entry)| !entry.ids.is_empty() && !entry.regex.is_empty())
            .map(|(key, entry)| {
                (
                    key,
                    OptimizationEntry {
                        ids: entry.ids,
                        regex: entry.regex,
                    },
                )
            })
            .collect();
        Ok(Self {
            patch: patch.into(),
            commit: commit.into(),
            tokens,
            optimization,
        })
    }

    pub fn token(&self, id: i64) -> Option<&MapToken> {
        self.tokens.iter().find(|token| token.id == id)
    }

    /// Tokens after the search and Nightmare filter. `descending` matches the bad-mod column.
    pub fn visible(
        &self,
        search: &str,
        display_nightmare: bool,
        descending: bool,
    ) -> Vec<&MapToken> {
        let needle = search.trim().to_lowercase();
        let mut tokens: Vec<&MapToken> = self
            .tokens
            .iter()
            .filter(|token| display_nightmare || !token.nightmare)
            .filter(|token| needle.is_empty() || token.search_text().contains(&needle))
            .collect();
        if descending {
            tokens.sort_by_key(|token| -token.scary);
        } else {
            tokens.sort_by_key(|token| token.scary);
        }
        tokens
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapType {
    #[default]
    Shaper,
    Elder,
    Conqueror,
    Originator,
    Blighted,
    BlightRavaged,
}

impl MapType {
    pub const ALL: [Self; 6] = [
        Self::Shaper,
        Self::Elder,
        Self::Conqueror,
        Self::Originator,
        Self::Blighted,
        Self::BlightRavaged,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shaper => "Shaper",
            Self::Elder => "Elder",
            Self::Conqueror => "Conqueror",
            Self::Originator => "Originator",
            Self::Blighted => "Blighted",
            Self::BlightRavaged => "Blight-ravaged",
        }
    }

    /// The English text fragment the site puts in the regex.
    fn regex_label(self) -> &'static str {
        match self {
            Self::Shaper => "the shaper",
            Self::Elder => "the elder",
            Self::Conqueror => "citadel",
            Self::Originator => "originator",
            Self::Blighted => "25% value",
            Self::BlightRavaged => "50% value",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MapTypeState {
    pub enabled: bool,
    pub include: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Poe1MapTypes {
    pub shaper: MapTypeState,
    pub elder: MapTypeState,
    pub conqueror: MapTypeState,
    pub originator: MapTypeState,
    pub blighted: MapTypeState,
    pub blight_ravaged: MapTypeState,
}

impl Poe1MapTypes {
    pub fn state(&self, kind: MapType) -> MapTypeState {
        match kind {
            MapType::Shaper => self.shaper,
            MapType::Elder => self.elder,
            MapType::Conqueror => self.conqueror,
            MapType::Originator => self.originator,
            MapType::Blighted => self.blighted,
            MapType::BlightRavaged => self.blight_ravaged,
        }
    }

    pub fn state_mut(&mut self, kind: MapType) -> &mut MapTypeState {
        match kind {
            MapType::Shaper => &mut self.shaper,
            MapType::Elder => &mut self.elder,
            MapType::Conqueror => &mut self.conqueror,
            MapType::Originator => &mut self.originator,
            MapType::Blighted => &mut self.blighted,
            MapType::BlightRavaged => &mut self.blight_ravaged,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MapRarity {
    pub normal: bool,
    pub magic: bool,
    pub rare: bool,
    pub include: bool,
}

impl MapRarity {
    pub fn all() -> Self {
        Self {
            normal: true,
            magic: true,
            rare: true,
            include: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MapStateFilter {
    pub enabled: bool,
    pub include: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MapQuality {
    pub regular: String,
    pub pack_size: String,
    pub rarity: String,
    pub currency: String,
    pub divination: String,
    pub scarab: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Poe1MapBuilder {
    pub bad_ids: BTreeSet<i64>,
    pub good_ids: BTreeSet<i64>,
    pub all_good_mods: bool,
    pub quantity: String,
    pub pack_size: String,
    pub item_rarity: String,
    pub currency: String,
    pub scarab: String,
    pub divination: String,
    pub map_drop_chance: String,
    pub optimize_quantity: bool,
    pub optimize_pack_size: bool,
    pub optimize_quality: bool,
    pub any_quality: bool,
    pub any_yield: bool,
    pub rarity: MapRarity,
    pub corrupted: MapStateFilter,
    pub unidentified: MapStateFilter,
    pub quality: MapQuality,
    pub display_nightmare_mods: bool,
    pub map_types_in_regex: bool,
    pub map_types: Poe1MapTypes,
}

impl Poe1MapBuilder {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_bad(&self, id: i64) -> bool {
        self.bad_ids.contains(&id)
    }

    pub fn is_good(&self, id: i64) -> bool {
        self.good_ids.contains(&id)
    }

    pub fn toggle_bad(&mut self, id: i64) {
        if !self.bad_ids.remove(&id) {
            self.good_ids.remove(&id);
            self.bad_ids.insert(id);
        }
    }

    pub fn toggle_good(&mut self, id: i64) {
        if !self.good_ids.remove(&id) {
            self.bad_ids.remove(&id);
            self.good_ids.insert(id);
        }
    }

    pub fn build_regex(&self, catalog: &MapCatalog) -> String {
        let bad = self.bad_part(catalog);
        let good = self.good_part(catalog);
        let included_types = self.type_part(true);
        let yields = self.yield_part();
        let quality = self.quality_part();
        let rarity = self.rarity_part();
        let corrupted = state_part(self.corrupted, "pte");
        let unidentified = state_part(self.unidentified, "tified");
        let joined = [
            bad,
            good,
            included_types,
            yields,
            quality,
            rarity,
            corrupted,
            unidentified,
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        post_process(&joined)
    }

    pub fn length(&self, catalog: &MapCatalog) -> usize {
        self.build_regex(catalog).chars().count()
    }

    fn bad_part(&self, catalog: &MapCatalog) -> String {
        let mut parts = optimized_regex(catalog, &self.bad_ids, self.display_nightmare_mods);
        if self.map_types_in_regex {
            parts.extend(self.type_labels(false).into_iter().map(str::to_owned));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("\"!{}\"", parts.join("|"))
        }
    }

    fn good_part(&self, catalog: &MapCatalog) -> String {
        if self.good_ids.is_empty() {
            return String::new();
        }
        let mut parts = Vec::new();
        for id in &self.good_ids {
            let Some(token) = catalog.token(*id) else {
                continue;
            };
            if token.nightmare && !self.display_nightmare_mods {
                continue;
            }
            if !parts.contains(&token.regex) {
                parts.push(token.regex.clone());
            }
        }
        if parts.is_empty() {
            String::new()
        } else if self.all_good_mods {
            parts
                .into_iter()
                .map(|part| {
                    if part.contains(' ') {
                        format!("\"{part}\"")
                    } else {
                        part
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            format!("\"{}\"", parts.join("|"))
        }
    }

    fn type_part(&self, include: bool) -> String {
        if !self.map_types_in_regex {
            return String::new();
        }
        let labels = self.type_labels(include);
        if labels.is_empty() {
            String::new()
        } else {
            format!("\"{}\"", labels.join("|"))
        }
    }

    fn type_labels(&self, include: bool) -> Vec<&'static str> {
        MapType::ALL
            .into_iter()
            .filter(|kind| {
                let state = self.map_types.state(*kind);
                state.enabled && state.include == include
            })
            .map(MapType::regex_label)
            .collect()
    }

    fn yield_part(&self) -> String {
        let parts = [
            stat_part("as d.*", &self.quantity, self.optimize_quantity),
            stat_part("r pa.*", &self.pack_size, self.optimize_pack_size),
            stat_part("re maps.*", &self.map_drop_chance, self.optimize_quantity),
            stat_part("m rar.*", &self.item_rarity, self.optimize_quantity),
            stat_part("cy:.*", &self.currency, self.optimize_quantity),
            stat_part("e thr.*", &self.scarab, self.optimize_quantity),
            stat_part("e div.*", &self.divination, self.optimize_quantity),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        join_any(parts, self.any_yield)
    }

    fn quality_part(&self) -> String {
        let parts = [
            quality_part("ty \\(Quantity\\):.*", &self.quality.regular),
            quality_part("\\(Curr.*", &self.quality.currency),
            quality_part("\\(div.*", &self.quality.divination),
            quality_part("\\(rar.*", &self.quality.rarity),
            quality_part("ze\\).*", &self.quality.pack_size),
            quality_part("\\(th.*", &self.quality.scarab),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        join_any(parts, self.any_quality)
    }

    fn rarity_part(&self) -> String {
        let rarity = self.rarity;
        if rarity.normal && rarity.magic && rarity.rare {
            return if rarity.include {
                String::new()
            } else {
                "\"!y: (n|m|r)\"".to_owned()
            };
        }
        let mut flags = Vec::new();
        if rarity.normal {
            flags.push("n");
        }
        if rarity.magic {
            flags.push("m");
        }
        if rarity.rare {
            flags.push("r");
        }
        if flags.is_empty() {
            return String::new();
        }
        let flags = flags.join("|");
        let negation = if rarity.include { "" } else { "!" };
        if flags.contains('|') {
            format!("\"{negation}y: ({flags})\"")
        } else {
            format!("\"{negation}y: {flags}\"")
        }
    }
}

fn stat_part(label: &str, value: &str, optimize: bool) -> Option<String> {
    if value.trim().is_empty() {
        return None;
    }
    let pattern = value_regex(value, optimize);
    if pattern.is_empty() {
        None
    } else {
        Some(format!("\"{label}{pattern}%\""))
    }
}

fn quality_part(label: &str, value: &str) -> Option<String> {
    if value.trim().is_empty() {
        return None;
    }
    let pattern = value_regex(value, false);
    if pattern.is_empty() {
        None
    } else {
        Some(format!("\"{label}{pattern}%\""))
    }
}

fn join_any(parts: Vec<String>, any: bool) -> String {
    if parts.is_empty() {
        String::new()
    } else if any {
        format!(
            "\"{}\"",
            parts
                .iter()
                .map(|part| part.trim_matches('"'))
                .collect::<Vec<_>>()
                .join("|")
        )
    } else {
        parts.join(" ")
    }
}

fn state_part(state: MapStateFilter, needle: &str) -> String {
    if !state.enabled {
        String::new()
    } else if state.include {
        needle.to_owned()
    } else {
        format!("!{needle}")
    }
}

fn post_process(input: &str) -> String {
    input
        .replace("\"!\"", "")
        .replace("[8-9]", "[89]")
        .replace("[9-9]", "9")
        .trim()
        .to_owned()
}

/// The site's `i` + `a`: replace known bad-mod combinations with their short fragment.
fn optimized_regex(
    catalog: &MapCatalog,
    ids: &BTreeSet<i64>,
    display_nightmare: bool,
) -> Vec<String> {
    let mut current: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|id| {
            catalog
                .token(*id)
                .is_some_and(|token| display_nightmare || !token.nightmare)
        })
        .collect();
    if current.is_empty() {
        return Vec::new();
    }
    let limit = match current.len() {
        length if length < 15 => 8,
        length if length < 18 => 7,
        length if length < 21 => 6,
        length if length < 28 => 5,
        _ => 4,
    };
    let positions: BTreeMap<i64, usize> = current
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    let mut candidates: Vec<(&Vec<i64>, &OptimizationEntry)> = catalog
        .optimization
        .values()
        .filter(|entry| entry.ids.len() >= 2 && entry.ids.len() <= limit)
        .filter(|entry| {
            entry.ids.iter().all(|id| current.contains(id))
                && entry
                    .ids
                    .windows(2)
                    .all(|pair| positions.get(&pair[0]) < positions.get(&pair[1]))
        })
        .map(|entry| (&entry.ids, entry))
        .collect();
    // The site builds every combination, then sorts by the joined key's string length. For equal
    // lengths the combination generator visits smaller indices first, so sort on those positions.
    candidates.sort_by(|(left, _), (right, _)| {
        key_len(right).cmp(&key_len(left)).then_with(|| {
            combination_order(left, &positions).cmp(&combination_order(right, &positions))
        })
    });

    let mut out = Vec::new();
    for (ids, entry) in candidates {
        if ids.iter().all(|id| current.contains(id)) {
            out.push(entry.regex.clone());
            current.retain(|id| !ids.contains(id));
        }
    }
    for id in current {
        if let Some(token) = catalog.token(id)
            && !out.contains(&token.regex)
        {
            out.push(token.regex.clone());
        }
    }
    out
}

fn key_len(ids: &[i64]) -> usize {
    ids.iter().map(|id| id.to_string().len()).sum::<usize>() + ids.len().saturating_sub(1)
}

fn combination_order(ids: &[i64], positions: &BTreeMap<i64, usize>) -> Vec<usize> {
    ids.iter()
        .map(|id| positions.get(id).copied().unwrap_or(usize::MAX))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> MapCatalog {
        MapCatalog::from_json(
            "3.30.0.4.3",
            "17bc109",
            include_str!("../tests/fixtures/tablets/poe1re_maps_synthetic.json"),
        )
        .expect("map fixture parses")
    }

    fn id(regex: &str) -> i64 {
        catalog()
            .tokens
            .iter()
            .find(|token| token.regex == regex)
            .expect("fixture token")
            .id
    }

    #[test]
    fn the_fixture_parses_with_options_and_optimisations() {
        let catalog = catalog();
        assert_eq!(catalog.tokens.len(), 5);
        let token = catalog.token(id("cco")).unwrap();
        assert_eq!(token.scary, 1001);
        assert!(token.nightmare);
        assert!(token.prefix);
        assert_eq!(token.rewards.len(), 1);
        assert!(!catalog.optimization.is_empty());
    }

    #[test]
    fn defaults_emit_an_empty_regex() {
        assert_eq!(Poe1MapBuilder::default().build_regex(&catalog()), "");
    }

    #[test]
    fn every_map_filter_starts_unchecked() {
        let builder = Poe1MapBuilder::default();
        assert!(!builder.rarity.normal);
        assert!(!builder.rarity.magic);
        assert!(!builder.rarity.rare);
        assert!(!builder.rarity.include);
        assert!(!builder.corrupted.enabled);
        assert!(!builder.corrupted.include);
        assert!(!builder.unidentified.enabled);
        assert!(!builder.unidentified.include);
        assert!(!builder.any_quality);
        assert!(!builder.any_yield);
        assert!(!builder.optimize_quantity);
        assert!(!builder.optimize_pack_size);
        assert!(!builder.optimize_quality);
        assert!(!builder.display_nightmare_mods);
        assert!(!builder.map_types_in_regex);
        assert!(!builder.all_good_mods);
        for kind in MapType::ALL {
            let state = builder.map_types.state(kind);
            assert!(!state.enabled, "{kind:?} must start unchecked");
            assert!(!state.include, "{kind:?} include must start unchecked");
        }
    }

    #[test]
    fn rarity_matches_the_site() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder {
            rarity: MapRarity {
                normal: true,
                magic: false,
                rare: false,
                include: true,
            },
            ..Default::default()
        };
        assert_eq!(builder.build_regex(&catalog), "\"y: n\"");
        builder.rarity.include = false;
        assert_eq!(builder.build_regex(&catalog), "\"!y: n\"");
        builder.rarity = MapRarity {
            normal: true,
            magic: true,
            rare: true,
            include: false,
        };
        assert_eq!(builder.build_regex(&catalog), "\"!y: (n|m|r)\"");
    }

    #[test]
    fn state_filters_match_the_site() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder {
            corrupted: MapStateFilter {
                enabled: true,
                include: false,
            },
            ..Default::default()
        };
        assert_eq!(builder.build_regex(&catalog), "!pte");
        builder.corrupted.enabled = false;
        builder.unidentified = MapStateFilter {
            enabled: true,
            include: true,
        };
        assert_eq!(builder.build_regex(&catalog), "tified");
    }

    #[test]
    fn yields_match_the_site() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder {
            quantity: "100".to_owned(),
            ..Default::default()
        };
        assert_eq!(builder.build_regex(&catalog), "\"as d.*[1-9]..%\"");
        builder.currency = "50".to_owned();
        builder.any_yield = true;
        assert_eq!(
            builder.build_regex(&catalog),
            "\"as d.*[1-9]..%|cy:.*([5-9].|\\d..)%\""
        );
    }

    #[test]
    fn quality_matches_the_site() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder::default();
        builder.quality.regular = "80".to_owned();
        assert_eq!(
            builder.build_regex(&catalog),
            "\"ty \\(Quantity\\):.*([89].|\\d..)%\""
        );
        builder.quality.currency = "50".to_owned();
        builder.any_quality = true;
        assert_eq!(
            builder.build_regex(&catalog),
            "\"ty \\(Quantity\\):.*([89].|\\d..)%|\\(Curr.*([5-9].|\\d..)%\""
        );
    }

    #[test]
    fn good_and_bad_mods_match_the_site() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder::default();
        builder.toggle_good(id("ied p"));
        assert_eq!(builder.build_regex(&catalog), "\"ied p\"");

        builder.toggle_good(id("urie"));
        builder.toggle_good(id("d nu"));
        builder.all_good_mods = false;
        assert_eq!(builder.build_regex(&catalog), "\"ied p|urie|d nu\"");

        builder.all_good_mods = true;
        assert_eq!(builder.build_regex(&catalog), "\"ied p\" urie \"d nu\"");

        builder.toggle_bad(id("ied p"));
        assert_eq!(builder.build_regex(&catalog), "\"!ied p\" urie \"d nu\"");
    }

    #[test]
    fn bad_mods_use_the_optimization_table_and_nightmare_filter() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder {
            display_nightmare_mods: true,
            ..Default::default()
        };
        builder.toggle_bad(id("cco"));
        builder.toggle_bad(id("ied p"));
        assert_eq!(builder.build_regex(&catalog), "\"!combo12\"");

        builder.toggle_bad(id("urie"));
        builder.toggle_bad(id("d nu"));
        assert_eq!(builder.build_regex(&catalog), "\"!combo12|combo34\"");

        builder.display_nightmare_mods = false;
        assert_eq!(builder.build_regex(&catalog), "\"!combo34|ied p\"");
    }

    #[test]
    fn map_types_only_appear_when_enabled() {
        let catalog = catalog();
        let mut builder = Poe1MapBuilder {
            map_types_in_regex: true,
            ..Default::default()
        };
        for kind in MapType::ALL {
            builder.map_types.state_mut(kind).enabled = true;
        }
        assert_eq!(
            builder.build_regex(&catalog),
            "\"!the shaper|the elder|citadel|originator|25% value|50% value\""
        );
        builder.map_types.shaper.include = true;
        assert_eq!(
            builder.build_regex(&catalog),
            "\"!the elder|citadel|originator|25% value|50% value\" \"the shaper\""
        );
    }

    #[test]
    fn reset_clears_every_control() {
        let mut builder = Poe1MapBuilder::default();
        builder.toggle_good(1);
        builder.quantity = "50".to_owned();
        builder.rarity.rare = true;
        builder.rarity.include = true;
        builder.corrupted.include = true;
        builder.any_quality = true;
        builder.display_nightmare_mods = true;
        builder.map_types.shaper.enabled = true;
        builder.all_good_mods = true;
        builder.optimize_quantity = true;
        builder.reset();
        assert_eq!(builder, Poe1MapBuilder::default());
    }
    #[test]
    fn optimization_order_uses_the_joined_key_length_like_the_site() {
        let body = r#"{
          "tokens": [
            {"id": 1, "regex": "one", "rawText": "One"},
            {"id": 2, "regex": "two", "rawText": "Two"},
            {"id": 3, "regex": "three", "rawText": "Three"},
            {"id": 100, "regex": "hundred", "rawText": "Hundred"},
            {"id": 200, "regex": "twohundred", "rawText": "Two hundred"}
          ],
          "optimizationTable": {
            "100:200": {"ids": [100, 200], "regex": "long2"},
            "1:2:3": {"ids": [1, 2, 3], "regex": "short3"}
          }
        }"#;
        let catalog = MapCatalog::from_json("test", "test", body).unwrap();
        let mut builder = Poe1MapBuilder::default();
        for id in [1, 2, 3, 100, 200] {
            builder.toggle_bad(id);
        }
        // "100:200" (7 chars) sorts before "1:2:3" (5 chars), even though it uses fewer ids.
        assert_eq!(builder.build_regex(&catalog), "\"!long2|short3\"");
    }
}
