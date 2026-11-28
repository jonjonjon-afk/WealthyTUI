//! Pure PoE 2 tablet data and regex building.
//!
//! The data shape and the generator rules are recorded in `docs/api-notes.md` §13. This module
//! owns no I/O: `providers::tablets` fetches and caches the catalog, and the UI only reads these
//! values. The generator mirrors poe2.re's tablet builder so the copied string behaves the same in
//! the game's search box.

use serde::Deserialize;

/// The game rejects search patterns longer than this; the site shows the same limit.
pub const MAX_REGEX_LEN: usize = 250;

/// Tag ids used by the data and the filter chips. Unknown tags are kept on a token and still
/// searchable, but only these get a chip.
pub const KNOWN_TAGS: [&str; 8] = [
    "default",
    "expedition",
    "ritual",
    "abyss",
    "delirium",
    "map_boss",
    "incursion",
    "breach",
];

/// Human label for a data tag.
pub fn tag_label(tag: &str) -> &str {
    match tag {
        "default" => "General",
        "map_boss" => "Map boss",
        "expedition" => "Expedition",
        "incursion" => "Incursion",
        "delirium" => "Delirium",
        "breach" => "Breach",
        "abyss" => "Abyss",
        "ritual" => "Ritual",
        other => other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TabletParseError {
    #[error("tablet data is not valid JSON: {0}")]
    Json(String),
    #[error("tablet data has no tokens")]
    Empty,
    #[error("tablet token {id} has an empty regex")]
    EmptyRegex { id: i64 },
    #[error("tablet token id {id} appears more than once")]
    DuplicateId { id: i64 },
}

/// One tablet modifier and its search fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabletToken {
    pub id: i64,
    /// Short regex fragment used by the generated search string.
    pub regex: String,
    /// Original modifier text, including numeric ranges.
    pub raw_text: String,
    /// Lower-case `#` form supplied by the data source.
    pub generalized_text: String,
    /// Prefix modifiers are shown with a `P` marker; suffixes are blank.
    pub prefix: bool,
    pub tags: Vec<String>,
    /// Display name with `|` word separators and `#`/`##` numeric placeholders.
    pub name: String,
    /// Standalone numbers in the modifier text, in order.
    pub values: Vec<u32>,
    /// `(min-max)` ranges in the modifier text, in order.
    pub ranges: Vec<(i32, i32)>,
}

impl TabletToken {
    /// Compact text for the list: `##` collapses to one `#`, `|` becomes a space.
    pub fn display_text(&self) -> String {
        self.name.replace('|', " ").replace("##", "#")
    }

    /// Lower-case haystack for the search field.
    pub fn search_text(&self) -> String {
        format!(
            "{} {} {}",
            self.display_text(),
            self.generalized_text,
            self.tags.join(" ")
        )
        .to_lowercase()
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|value| value == tag)
    }
}

/// A parsed tablet catalog for one patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabletCatalog {
    pub patch: String,
    pub commit: String,
    pub tokens: Vec<TabletToken>,
}

#[derive(Debug, Deserialize)]
struct RawCatalog {
    tokens: Vec<RawToken>,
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
    prefix: bool,
    #[serde(default)]
    tags: Vec<String>,
}

impl TabletCatalog {
    /// Parse a versioned `Generated.Tablet.ENGLISH.min.json` body.
    pub fn from_json(
        patch: impl Into<String>,
        commit: impl Into<String>,
        body: &str,
    ) -> Result<Self, TabletParseError> {
        let raw: RawCatalog = serde_json::from_str(body)
            .map_err(|error| TabletParseError::Json(error.to_string()))?;
        if raw.tokens.is_empty() {
            return Err(TabletParseError::Empty);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut tokens = Vec::with_capacity(raw.tokens.len());
        for token in raw.tokens {
            if token.regex.trim().is_empty() {
                return Err(TabletParseError::EmptyRegex { id: token.id });
            }
            if !seen.insert(token.id) {
                return Err(TabletParseError::DuplicateId { id: token.id });
            }
            let (name, values, ranges) = split_name(&token.raw_text);
            let mut tags = token.options.tags;
            tags.retain(|tag| !tag.trim().is_empty());
            tags.dedup();
            tokens.push(TabletToken {
                id: token.id,
                regex: token.regex,
                raw_text: token.raw_text,
                generalized_text: if token.generalized_text.trim().is_empty() {
                    name.replace('|', " ")
                } else {
                    token.generalized_text
                },
                prefix: token.options.prefix,
                tags,
                name,
                values,
                ranges,
            });
        }
        Ok(Self {
            patch: patch.into(),
            commit: commit.into(),
            tokens,
        })
    }

    pub fn token(&self, id: i64) -> Option<&TabletToken> {
        self.tokens.iter().find(|token| token.id == id)
    }

    pub fn tag_count(&self, tag: &str) -> usize {
        self.tokens
            .iter()
            .filter(|token| token.has_tag(tag))
            .count()
    }

    /// Tokens matching the text search and optional tag, sorted by display text.
    pub fn visible(&self, search: &str, tag: Option<&str>) -> Vec<&TabletToken> {
        self.visible_for(search, tag, TypeSet::default())
    }

    /// Like [`Self::visible`], but also hides modifiers that the selected tablet types cannot roll.
    pub fn visible_for(
        &self,
        search: &str,
        tag: Option<&str>,
        types: TypeSet,
    ) -> Vec<&TabletToken> {
        let needle = search.trim().to_lowercase();
        let mut rows: Vec<&TabletToken> = self
            .tokens
            .iter()
            .filter(|token| tag.is_none_or(|tag| token.has_tag(tag)))
            .filter(|token| types.allows_token(&token.tags))
            .filter(|token| needle.is_empty() || token.search_text().contains(&needle))
            .collect();
        rows.sort_by(|left, right| {
            left.display_text()
                .to_lowercase()
                .cmp(&right.display_text().to_lowercase())
        });
        rows
    }
}

/// Rarity filters. None or all three selected produce no part, matching the site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RaritySet {
    pub normal: bool,
    pub magic: bool,
    pub rare: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabletRarity {
    Normal,
    Magic,
    Rare,
}

impl RaritySet {
    pub fn is_selected(self, rarity: TabletRarity) -> bool {
        match rarity {
            TabletRarity::Normal => self.normal,
            TabletRarity::Magic => self.magic,
            TabletRarity::Rare => self.rare,
        }
    }

    pub fn toggle(&mut self, rarity: TabletRarity) {
        match rarity {
            TabletRarity::Normal => self.normal = !self.normal,
            TabletRarity::Magic => self.magic = !self.magic,
            TabletRarity::Rare => self.rare = !self.rare,
        }
    }

    pub(crate) fn regex(self) -> Option<String> {
        if (self.normal && self.magic && self.rare) || (!self.normal && !self.magic && !self.rare) {
            return None;
        }
        let mut letters = Vec::new();
        if self.normal {
            letters.push("n");
        }
        if self.magic {
            letters.push("m");
        }
        if self.rare {
            letters.push("r");
        }
        let set = letters.join("|");
        Some(if letters.len() == 1 {
            format!("\"y: {set}\"")
        } else {
            format!("\"y: ({set})\"")
        })
    }
}

/// Tablet type filters. None or all eight selected produce no part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TypeSet {
    pub irradiated: bool,
    pub ritual: bool,
    pub delirium: bool,
    pub breach: bool,
    pub abyss: bool,
    pub temple: bool,
    pub overseer: bool,
    pub expedition: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabletType {
    Irradiated,
    Ritual,
    Delirium,
    Breach,
    Abyss,
    Temple,
    Overseer,
    Expedition,
}

impl TabletType {
    /// Which data tag a tablet type contributes. Irradiated tablets only roll the generic
    /// (`default`) pool, so it contributes no mechanic tag.
    pub fn mechanic_tag(self) -> Option<&'static str> {
        match self {
            TabletType::Irradiated => None,
            TabletType::Ritual => Some("ritual"),
            TabletType::Delirium => Some("delirium"),
            TabletType::Breach => Some("breach"),
            TabletType::Abyss => Some("abyss"),
            TabletType::Temple => Some("incursion"),
            TabletType::Overseer => Some("map_boss"),
            TabletType::Expedition => Some("expedition"),
        }
    }
}

impl TypeSet {
    pub fn is_selected(self, kind: TabletType) -> bool {
        match kind {
            TabletType::Irradiated => self.irradiated,
            TabletType::Ritual => self.ritual,
            TabletType::Delirium => self.delirium,
            TabletType::Breach => self.breach,
            TabletType::Abyss => self.abyss,
            TabletType::Temple => self.temple,
            TabletType::Overseer => self.overseer,
            TabletType::Expedition => self.expedition,
        }
    }

    pub fn toggle(&mut self, kind: TabletType) {
        match kind {
            TabletType::Irradiated => self.irradiated = !self.irradiated,
            TabletType::Ritual => self.ritual = !self.ritual,
            TabletType::Delirium => self.delirium = !self.delirium,
            TabletType::Breach => self.breach = !self.breach,
            TabletType::Abyss => self.abyss = !self.abyss,
            TabletType::Temple => self.temple = !self.temple,
            TabletType::Overseer => self.overseer = !self.overseer,
            TabletType::Expedition => self.expedition = !self.expedition,
        }
    }

    fn all(self) -> bool {
        self.irradiated
            && self.ritual
            && self.delirium
            && self.breach
            && self.abyss
            && self.temple
            && self.overseer
            && self.expedition
    }

    fn none(self) -> bool {
        !self.irradiated
            && !self.ritual
            && !self.delirium
            && !self.breach
            && !self.abyss
            && !self.temple
            && !self.overseer
            && !self.expedition
    }

    /// `true` when the selected tablet types can roll a modifier with this tag.
    ///
    /// `default` is the generic pool shared by every tablet. With no type selected (or all types)
    /// every tag is allowed, which is the "show everything" state.
    pub fn allows_tag(self, tag: &str) -> bool {
        if self.none() || self.all() {
            return true;
        }
        if tag == "default" {
            return true;
        }
        let selected = [
            (TabletType::Irradiated, self.irradiated),
            (TabletType::Ritual, self.ritual),
            (TabletType::Delirium, self.delirium),
            (TabletType::Breach, self.breach),
            (TabletType::Abyss, self.abyss),
            (TabletType::Temple, self.temple),
            (TabletType::Overseer, self.overseer),
            (TabletType::Expedition, self.expedition),
        ];
        selected
            .into_iter()
            .filter(|(_, enabled)| *enabled)
            .filter_map(|(kind, _)| kind.mechanic_tag())
            .any(|mechanic| mechanic == tag)
    }

    pub fn allows_token(self, tags: &[String]) -> bool {
        if self.none() || self.all() {
            return true;
        }
        tags.iter().any(|tag| self.allows_tag(tag))
    }

    fn regex(self) -> Option<String> {
        let all = self.irradiated
            && self.ritual
            && self.delirium
            && self.breach
            && self.abyss
            && self.temple
            && self.overseer
            && self.expedition;
        let none = !self.irradiated
            && !self.ritual
            && !self.delirium
            && !self.breach
            && !self.abyss
            && !self.temple
            && !self.overseer
            && !self.expedition;
        if all || none {
            return None;
        }
        let mut fragments = Vec::new();
        if self.irradiated {
            fragments.push("rra");
        }
        if self.ritual {
            fragments.push("tual");
        }
        if self.delirium {
            fragments.push("liri");
        }
        if self.breach {
            fragments.push("eac");
        }
        if self.abyss {
            fragments.push("byss");
        }
        if self.temple {
            fragments.push("empl");
        }
        if self.overseer {
            fragments.push("eer");
        }
        if self.expedition {
            fragments.push("xped");
        }
        let set = fragments.join("|");
        // The site's `T()` checks the joined string's length, so every type set is parenthesised
        // (the shortest fragment is three characters). Match that output exactly.
        Some(format!("\"({set})\""))
    }
}

/// One selected affix. `value` is `Some` when the user entered a minimum roll (M30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabletSelection {
    pub id: i64,
    pub value: Option<u32>,
}

/// The builder's configuration. Everything here is pure and unit-tested.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabletBuilder {
    pub rarities: RaritySet,
    pub types: TypeSet,
    pub min_uses: Option<u8>,
    pub match_all: bool,
    pub round10: bool,
    /// Selection order is preserved so the generated string is stable and matches click order.
    pub selected: Vec<TabletSelection>,
}

impl TabletBuilder {
    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn is_selected(&self, id: i64) -> bool {
        self.selected.iter().any(|selection| selection.id == id)
    }

    pub fn toggle_affix(&mut self, id: i64) {
        if let Some(index) = self
            .selected
            .iter()
            .position(|selection| selection.id == id)
        {
            self.selected.remove(index);
        } else {
            self.selected.push(TabletSelection { id, value: None });
        }
    }

    pub fn selection_mut(&mut self, id: i64) -> Option<&mut TabletSelection> {
        self.selected
            .iter_mut()
            .find(|selection| selection.id == id)
    }

    pub fn value(&self, id: i64) -> Option<u32> {
        self.selected
            .iter()
            .find(|selection| selection.id == id)
            .and_then(|selection| selection.value)
    }

    pub fn clear_affixes(&mut self) {
        self.selected.clear();
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The generated search string, exactly following the site's tablet generator.
    pub fn build_regex(&self, catalog: &TabletCatalog) -> String {
        let mut parts = Vec::new();
        if let Some(rarity) = self.rarities.regex() {
            parts.push(rarity);
        }
        if let Some(types) = self.types.regex() {
            parts.push(types);
        }
        if let Some(uses) = self.min_uses.and_then(uses_regex) {
            parts.push(uses);
        }
        let affixes: Vec<String> = self
            .selected
            .iter()
            .filter_map(|selection| catalog.token(selection.id))
            .map(|token| affix_regex(token, selection_value(self, token.id), self.round10))
            .collect();
        if !affixes.is_empty() {
            if self.match_all {
                for affix in affixes {
                    parts.push(format!("\"{affix}\""));
                }
            } else {
                parts.push(format!("\"{}\"", affixes.join("|")));
            }
        }
        parts.join(" ").trim().to_owned()
    }

    pub fn length(&self, catalog: &TabletCatalog) -> usize {
        self.build_regex(catalog).chars().count()
    }
}

fn selection_value(builder: &TabletBuilder, id: i64) -> Option<u32> {
    builder
        .selected
        .iter()
        .find(|selection| selection.id == id)
        .and_then(|selection| selection.value)
}

/// The site's `h(token, round10)`: a plain fragment unless the user entered a value for a token
/// with a range, in which case the numeric regex is placed on the correct side of the text.
pub(crate) fn affix_regex(token: &TabletToken, value: Option<u32>, round10: bool) -> String {
    let Some(value) = value else {
        return token.regex.clone();
    };
    let Some(direction) = value_direction(token) else {
        return token.regex.clone();
    };
    let Some((_, max)) = token.ranges.first() else {
        return token.regex.clone();
    };
    let max = (*max).max(0) as u32;
    let value_pattern = value_regex(value, max, round10);
    match direction {
        ValueSide::Before => format!("{}.*{}", token.regex, value_pattern),
        ValueSide::After => format!("{}.*{}", value_pattern, token.regex),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueSide {
    Before,
    After,
}

/// The site's `m(token)`: locate the text fragment relative to the first `#` in the display name.
fn value_direction(token: &TabletToken) -> Option<ValueSide> {
    let hash = token.name.find('#')?;
    let text = token.name.replace('#', "0");
    let (start, end) = match_fragment(&token.regex, &text)?;
    if end <= hash {
        Some(ValueSide::Before)
    } else if start > hash {
        Some(ValueSide::After)
    } else {
        None
    }
}

/// A tiny matcher for the subset used by the tablet data: literals, `^`, `$` and `\d+`.
/// Returning `None` reproduces the site's behaviour when its regex does not match the name.
fn match_fragment(pattern: &str, text: &str) -> Option<(usize, usize)> {
    let anchored_start = pattern.starts_with('^');
    let anchored_end = pattern.ends_with('$');
    let mut inner = pattern;
    if let Some(rest) = inner.strip_prefix('^') {
        inner = rest;
    }
    if let Some(rest) = inner.strip_suffix('$') {
        inner = rest;
    }
    let tokens = fragment_tokens(inner)?;
    let chars: Vec<char> = text.chars().collect();
    let starts: Box<dyn Iterator<Item = usize>> = if anchored_start {
        Box::new(std::iter::once(0))
    } else {
        Box::new(0..=chars.len())
    };
    for start in starts {
        if let Some(end) = match_tokens(&tokens, &chars, start)
            && (!anchored_end || end == chars.len())
        {
            // The site compares JS string indices (UTF-16 code units); the data is ASCII, so
            // character indices are equivalent here.
            return Some((start, end));
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FragmentToken {
    Literal(char),
    Digits,
}

fn fragment_tokens(pattern: &str) -> Option<Vec<FragmentToken>> {
    let mut tokens = Vec::new();
    let mut chars = pattern.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some('d') => {
                    if chars.peek() == Some(&'+') {
                        chars.next();
                    }
                    tokens.push(FragmentToken::Digits);
                }
                Some(other) => tokens.push(FragmentToken::Literal(other)),
                None => return None,
            },
            _ => tokens.push(FragmentToken::Literal(character)),
        }
    }
    Some(tokens)
}

fn match_tokens(tokens: &[FragmentToken], text: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    for token in tokens {
        match token {
            FragmentToken::Literal(expected) => {
                let actual = text.get(index)?;
                if !actual.eq_ignore_ascii_case(expected) {
                    return None;
                }
                index += 1;
            }
            FragmentToken::Digits => {
                let first = index;
                while text.get(index).is_some_and(char::is_ascii_digit) {
                    index += 1;
                }
                if index == first {
                    return None;
                }
            }
        }
    }
    Some(index)
}

/// The site's `f(value, max, round10)`, including the trailing `\(` that matches the range's
/// opening parenthesis in the item text.
fn value_regex(value: u32, max: u32, round10: bool) -> String {
    let paired = paired_range(value as i64, max as i64, round10);
    let base = if paired.is_empty() {
        single_value(value, round10)
    } else {
        paired
    };
    format!("{}\\(", base.replace('.', "\\d"))
}

/// The site's `d(value, round10)`.
pub(crate) fn single_value(value: u32, round10: bool) -> String {
    let digits = value.to_string();
    if digits.is_empty() {
        return String::new();
    }
    let rounded = if round10 { (value / 10) * 10 } else { value };
    if rounded == 0 {
        return if round10 && digits.chars().count() == 1 {
            ".".to_owned()
        } else {
            String::new()
        };
    }
    if rounded >= 100 {
        return three_digit(rounded);
    }
    if rounded > 9 {
        let digits = rounded.to_string();
        let mut chars = digits.chars();
        let first = chars.next().unwrap_or('0');
        let second = chars.next().unwrap_or('0');
        return if second == '0' {
            format!("([{first}-9].|\\d..)")
        } else if first == '9' {
            format!("({first}[{second}-9]|\\d..)")
        } else {
            let next = first.to_digit(10).unwrap_or(0) + 1;
            format!("({first}[{second}-9]|[{next}-9].|\\d..)")
        };
    }
    format!("([{rounded}-9]|\\d..?)")
}

/// The site's `p(value, max, round10)`.
fn paired_range(mut min: i64, mut max: i64, round10: bool) -> String {
    if round10 {
        min = (min / 10) * 10;
        max = (max / 10) * 10;
    }
    if min < 0 || max > 99 || max < min {
        return String::new();
    }
    let min = min as u32;
    let max = max as u32;
    let mut pieces = Vec::new();
    if min <= 9 {
        pieces.push(single_tens(min, max.min(9)));
    }
    if max >= 10 {
        pieces.extend(two_digit_range(min.max(10), max));
    }
    match pieces.len() {
        0 => String::new(),
        1 => pieces.remove(0),
        _ => format!("({})", pieces.join("|")),
    }
}

/// The site's `m(a, b)`.
fn single_tens(min: u32, max: u32) -> String {
    if min == max {
        return min.to_string();
    }
    if min == 0 && max == 9 {
        return ".".to_owned();
    }
    format!("[{min}-{max}]")
}

/// The site's `h(a, b)`.
fn two_digit_range(min: u32, max: u32) -> Vec<String> {
    let min_tens = min / 10;
    let min_ones = min % 10;
    let max_tens = max / 10;
    let max_ones = max % 10;
    if min_tens == max_tens {
        return vec![if min_ones == max_ones {
            format!("{min_tens}{min_ones}")
        } else if min_ones == 0 && max_ones == 9 {
            format!("{min_tens}.")
        } else {
            format!("{min_tens}[{min_ones}-{max_ones}]")
        }];
    }
    let mut pieces = Vec::new();
    if min_ones != 0 {
        pieces.push(if min_ones == 9 {
            format!("{min_tens}9")
        } else {
            format!("{min_tens}[{min_ones}-9]")
        });
    }
    let middle_start = if min_ones == 0 {
        min_tens
    } else {
        min_tens + 1
    };
    let middle_end = if max_ones == 9 {
        max_tens
    } else {
        max_tens.saturating_sub(1)
    };
    if middle_start <= middle_end {
        pieces.push(if middle_start == middle_end {
            format!("{middle_start}.")
        } else {
            format!("[{middle_start}-{middle_end}].")
        });
    }
    if max_ones != 9 {
        pieces.push(if max_ones == 0 {
            format!("{max_tens}0")
        } else {
            format!("{max_tens}[0-{max_ones}]")
        });
    }
    pieces
}

/// The site's `g(value)` for values of 100 or more.
fn three_digit(value: u32) -> String {
    let digits: Vec<char> = value.to_string().chars().collect();
    if digits.len() < 3 {
        return value.to_string();
    }
    let first = digits[0];
    let second = digits[1];
    let third = digits[2];
    let first_number = first.to_digit(10).unwrap_or(0);
    let second_number = second.to_digit(10).unwrap_or(0);
    if second == '0' && third == '0' {
        return if first_number == 9 {
            format!("{first}..")
        } else {
            format!("[{first}-9]..")
        };
    }
    let body = if third == '0' {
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
        let next = second_number + 1;
        format!("{first}({second}[{third}-9]|[{next}-9].)")
    };
    if first_number == 9 {
        body
    } else {
        format!("({body}|[{}-9]..)", first_number + 1)
    }
}

fn uses_regex(min_uses: u8) -> Option<String> {
    if !(1..=18).contains(&min_uses) {
        return None;
    }
    let pattern = if min_uses < 10 {
        let inner = if min_uses == 9 {
            "9".to_owned()
        } else {
            format!("[{min_uses}-9]")
        };
        format!("({inner}|1[0-8])")
    } else {
        format!("(1[{}-8])", min_uses % 10)
    };
    Some(format!("\"{pattern} us\""))
}

/// Rebuild the site's display name and extract its numeric values/ranges.
fn split_name(raw: &str) -> (String, Vec<u32>, Vec<(i32, i32)>) {
    let mut ranges = Vec::new();
    let mut values = Vec::new();
    let mut words = Vec::new();
    for word in raw.split(' ') {
        let mut without_ranges = String::new();
        let bytes = word.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'('
                && let Some((min, max, end)) = parse_range_at(word, index)
            {
                ranges.push((min, max));
                without_ranges.push_str("##");
                index = end;
                continue;
            }
            let character = word[index..].chars().next().unwrap_or('?');
            without_ranges.push(character);
            index += character.len_utf8();
        }
        let with_placeholders = replace_numbers(&without_ranges, &mut values);
        let without_brackets = with_placeholders.replace(['[', ']'], "");
        words.push(without_brackets);
    }
    (words.join("|"), values, ranges)
}

fn parse_range_at(text: &str, start: usize) -> Option<(i32, i32, usize)> {
    if text.as_bytes().get(start) != Some(&b'(') {
        return None;
    }
    let (min, mut index) = parse_signed_int(text, start + 1)?;
    if text.as_bytes().get(index) != Some(&b'-') {
        return None;
    }
    let (max, next) = parse_signed_int(text, index + 1)?;
    index = next;
    if text.as_bytes().get(index) != Some(&b')') {
        return None;
    }
    Some((min, max, index + 1))
}

fn parse_signed_int(text: &str, start: usize) -> Option<(i32, usize)> {
    let bytes = text.as_bytes();
    let mut index = start;
    if matches!(bytes.get(index), Some(b'+') | Some(b'-')) {
        index += 1;
    }
    let digits = index;
    while matches!(bytes.get(index), Some(b'0'..=b'9')) {
        index += 1;
    }
    if index == digits {
        return None;
    }
    text[start..index].parse().ok().map(|value| (value, index))
}

fn replace_numbers(word: &str, values: &mut Vec<u32>) -> String {
    let bytes = word.as_bytes();
    let mut out = String::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_digit() {
            let start = index;
            let mut end = index;
            while matches!(bytes.get(end), Some(b'0'..=b'9')) {
                end += 1;
            }
            let previous = out.chars().last();
            let previous_alphanumeric = previous.is_some_and(|value| value.is_ascii_alphanumeric());
            let next = word[end..].chars().next();
            let next_alphanumeric = next.is_some_and(|value| value.is_ascii_alphanumeric());
            if !previous_alphanumeric && !next_alphanumeric {
                if out.ends_with('+') {
                    out.pop();
                }
                if let Ok(value) = word[start..end].parse() {
                    values.push(value);
                }
                out.push('#');
            } else {
                out.push_str(&word[start..end]);
            }
            index = end;
            continue;
        }
        let character = word[index..].chars().next().unwrap_or('?');
        out.push(character);
        index += character.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> TabletCatalog {
        TabletCatalog::from_json(
            "0.5.5.10",
            "cd8569b",
            include_str!("../tests/fixtures/tablets/poe2re_tablets_synthetic.json"),
        )
        .expect("fixture parses")
    }

    fn builder() -> TabletBuilder {
        TabletBuilder::default()
    }

    #[test]
    fn the_fixture_parses_with_tags_names_and_ranges() {
        let catalog = catalog();
        assert_eq!(catalog.patch, "0.5.5.10");
        assert_eq!(catalog.commit, "cd8569b");
        assert_eq!(catalog.tokens.len(), 10);
        assert_eq!(catalog.tag_count("default"), 2);
        assert_eq!(catalog.tag_count("expedition"), 2);
        let rarity = catalog.token(-2044629037).unwrap();
        assert_eq!(rarity.display_text(), "Map has #% increased Monster Rarity");
        assert_eq!(rarity.ranges, vec![(15, 20)]);
        assert!(rarity.prefix);
        assert_eq!(rarity.tags, vec!["default"]);
        assert!(rarity.has_tag("default"));
        assert!(!rarity.has_tag("ritual"));
    }

    #[test]
    fn a_malformed_catalog_is_rejected_cleanly() {
        assert!(matches!(
            TabletCatalog::from_json("p", "c", "{not json"),
            Err(TabletParseError::Json(_))
        ));
        assert!(matches!(
            TabletCatalog::from_json("p", "c", r#"{"tokens":[]}"#),
            Err(TabletParseError::Empty)
        ));
        assert!(
            TabletCatalog::from_json(
                "p",
                "c",
                r#"{"tokens":[{"id":1,"regex":"a","rawText":"x"}]}"#
            )
            .is_ok()
        );
        assert!(matches!(
            TabletCatalog::from_json(
                "p",
                "c",
                r#"{"tokens":[{"id":1,"regex":"","rawText":"x"}]}"#
            ),
            Err(TabletParseError::EmptyRegex { id: 1 })
        ));
        assert!(matches!(
            TabletCatalog::from_json(
                "p",
                "c",
                r#"{"tokens":[{"id":1,"regex":"a","rawText":"x"},{"id":1,"regex":"b","rawText":"y"}]}"#
            ),
            Err(TabletParseError::DuplicateId { id: 1 })
        ));
    }

    #[test]
    fn the_search_and_tag_filter_are_case_insensitive() {
        let catalog = catalog();
        let all = catalog.visible("", None);
        assert_eq!(all.len(), 10);
        let ritual = catalog.visible("", Some("ritual"));
        assert_eq!(ritual.len(), 1);
        assert_eq!(ritual[0].id, -2005637209);
        assert_eq!(catalog.visible("OMENS", None).len(), 1);
        assert_eq!(catalog.visible("no such mod", None).len(), 0);
        let tagged = catalog.visible("monster", Some("default"));
        assert_eq!(tagged.len(), 2);
    }

    #[test]
    fn rarity_rules_match_the_site() {
        let mut builder = builder();
        assert_eq!(builder.build_regex(&catalog()), "");
        builder.rarities.toggle(TabletRarity::Rare);
        assert_eq!(builder.build_regex(&catalog()), "\"y: r\"");
        builder.rarities.toggle(TabletRarity::Normal);
        assert_eq!(builder.build_regex(&catalog()), "\"y: (n|r)\"");
        builder.rarities.toggle(TabletRarity::Magic);
        assert_eq!(builder.build_regex(&catalog()), "");
        builder.rarities.toggle(TabletRarity::Normal);
        builder.rarities.toggle(TabletRarity::Magic);
        builder.rarities.toggle(TabletRarity::Rare);
        assert_eq!(builder.build_regex(&catalog()), "");
        builder.rarities.toggle(TabletRarity::Normal);
        builder.rarities.toggle(TabletRarity::Magic);
        assert_eq!(builder.build_regex(&catalog()), "\"y: (n|m)\"");
    }

    #[test]
    fn type_rules_match_the_site() {
        let mut builder = builder();
        builder.types.toggle(TabletType::Ritual);
        assert_eq!(builder.build_regex(&catalog()), "\"(tual)\"");
        builder.types.toggle(TabletType::Breach);
        assert_eq!(builder.build_regex(&catalog()), "\"(tual|eac)\"");
        builder.types.toggle(TabletType::Irradiated);
        builder.types.toggle(TabletType::Delirium);
        builder.types.toggle(TabletType::Abyss);
        builder.types.toggle(TabletType::Temple);
        builder.types.toggle(TabletType::Overseer);
        builder.types.toggle(TabletType::Expedition);
        assert_eq!(builder.build_regex(&catalog()), "");
        builder.types.toggle(TabletType::Ritual);
        assert_eq!(
            builder.build_regex(&catalog()),
            "\"(rra|liri|eac|byss|empl|eer|xped)\""
        );
    }

    #[test]
    fn uses_rules_match_the_site() {
        let catalog = catalog();
        for (uses, expected) in [
            (1, "\"([1-9]|1[0-8]) us\""),
            (8, "\"([8-9]|1[0-8]) us\""),
            (9, "\"(9|1[0-8]) us\""),
            (10, "\"(1[0-8]) us\""),
            (18, "\"(1[8-8]) us\""),
        ] {
            let mut builder = builder();
            builder.min_uses = Some(uses);
            assert_eq!(builder.build_regex(&catalog), expected);
        }
        let mut builder = builder();
        builder.min_uses = Some(0);
        assert_eq!(builder.build_regex(&catalog), "");
        builder.min_uses = Some(19);
        assert_eq!(builder.build_regex(&catalog), "");
    }

    #[test]
    fn affixes_join_with_any_or_all_and_preserve_selection_order() {
        let catalog = catalog();
        let mut builder = builder();
        builder.toggle_affix(-2026817376); // cs
        builder.toggle_affix(-2044629037); // rity$
        assert_eq!(builder.build_regex(&catalog), "\"cs|rity$\"");
        builder.match_all = true;
        assert_eq!(builder.build_regex(&catalog), "\"cs\" \"rity$\"");
        builder.toggle_affix(-2026817376);
        assert_eq!(builder.build_regex(&catalog), "\"rity$\"");
        builder.toggle_affix(-2044629037);
        assert_eq!(builder.build_regex(&catalog), "");
    }

    #[test]
    fn the_full_example_matches_the_recorded_site_output() {
        let catalog = catalog();
        let mut builder = builder();
        builder.rarities.toggle(TabletRarity::Rare);
        builder.types.toggle(TabletType::Ritual);
        builder.min_uses = Some(10);
        builder.toggle_affix(-2044629037);
        builder.toggle_affix(-1500000005);
        assert_eq!(
            builder.build_regex(&catalog),
            "\"y: r\" \"(tual)\" \"(1[0-8]) us\" \"rity$|xped\""
        );
        assert_eq!(builder.length(&catalog), 42);
    }

    #[test]
    fn value_patterns_match_the_site_helpers() {
        assert_eq!(single_value(5, false), "([5-9]|\\d..?)");
        assert_eq!(single_value(5, true), ".");
        assert_eq!(single_value(15, false), "(1[5-9]|[2-9].|\\d..)");
        assert_eq!(single_value(20, false), "([2-9].|\\d..)");
        assert_eq!(single_value(95, false), "(9[5-9]|\\d..)");
        assert_eq!(single_value(100, false), "[1-9]..");
        assert_eq!(single_value(120, false), "(1[2-9].|[2-9]..)");
        assert_eq!(single_value(199, false), "(199|[2-9]..)");
        assert_eq!(single_value(999, false), "999");
        assert_eq!(paired_range(0, 9, false), ".");
        assert_eq!(paired_range(5, 20, false), "([5-9]|1.|20)");
        assert_eq!(paired_range(10, 20, true), "(1.|20)");
        assert_eq!(value_regex(5, 20, false), "([5-9]|1\\d|20)\\(");
        assert_eq!(value_regex(15, 20, true), "(1\\d|20)\\(");
        assert_eq!(value_regex(5, 15, false), "([5-9]|1[0-5])\\(");
    }

    #[test]
    fn selected_values_are_placed_before_or_after_the_text_fragment() {
        let catalog = catalog();
        let mut builder = builder();

        builder.toggle_affix(-2044629037); // rity$ -> value after the text
        builder.selection_mut(-2044629037).unwrap().value = Some(15);
        assert_eq!(builder.build_regex(&catalog), "\"(1[5-9]|20)\\(.*rity$\"");

        builder.reset();
        builder.toggle_affix(-1784287093); // ^breache -> value before the text
        builder.selection_mut(-1784287093).unwrap().value = Some(5);
        assert_eq!(
            builder.build_regex(&catalog),
            "\"^breache.*([5-9]|1[0-5])\\(\""
        );

        // A fragment containing a space does not match the `|`-joined name, exactly like the
        // site's matcher; the value is then ignored.
        builder.reset();
        builder.toggle_affix(-2005637209);
        builder.selection_mut(-2005637209).unwrap().value = Some(35);
        assert_eq!(builder.build_regex(&catalog), "\"l fa\"");

        // No range, no value pattern.
        builder.reset();
        builder.toggle_affix(-1617113142);
        builder.selection_mut(-1617113142).unwrap().value = Some(2);
        assert_eq!(builder.build_regex(&catalog), "\"n additional a\"");
    }

    #[test]
    fn tablet_types_filter_the_modifier_list() {
        let catalog = catalog();
        assert!(TabletType::Expedition.mechanic_tag() == Some("expedition"));
        assert!(TabletType::Temple.mechanic_tag() == Some("incursion"));
        assert!(TabletType::Overseer.mechanic_tag() == Some("map_boss"));
        assert!(TabletType::Irradiated.mechanic_tag().is_none());

        let mut types = TypeSet::default();
        types.toggle(TabletType::Expedition);
        assert!(types.allows_tag("default"));
        assert!(types.allows_tag("expedition"));
        assert!(!types.allows_tag("ritual"));
        assert!(!types.allows_tag("delirium"));
        let rows = catalog.visible_for("", None, types);
        assert_eq!(rows.len(), 4);
        assert!(
            rows.iter()
                .all(|token| token.has_tag("default") || token.has_tag("expedition"))
        );
        assert!(!rows.iter().any(|token| token.has_tag("ritual")));

        // Irradiated adds no mechanic pool: the list stays the generic + expedition pool.
        types.toggle(TabletType::Irradiated);
        assert_eq!(catalog.visible_for("", None, types).len(), 4);

        types.toggle(TabletType::Expedition);
        types.toggle(TabletType::Temple);
        let rows = catalog.visible_for("", None, types);
        assert!(rows.iter().any(|token| token.has_tag("incursion")));
        assert!(!rows.iter().any(|token| token.has_tag("delirium")));

        let mut all = TypeSet::default();
        for kind in [
            TabletType::Irradiated,
            TabletType::Ritual,
            TabletType::Delirium,
            TabletType::Breach,
            TabletType::Abyss,
            TabletType::Temple,
            TabletType::Overseer,
            TabletType::Expedition,
        ] {
            all.toggle(kind);
        }
        assert_eq!(catalog.visible_for("", None, all).len(), 10);
    }

    #[test]
    fn reset_clears_every_control() {
        let mut builder = builder();
        builder.rarities.toggle(TabletRarity::Rare);
        builder.types.toggle(TabletType::Ritual);
        builder.min_uses = Some(10);
        builder.match_all = true;
        builder.toggle_affix(-2044629037);
        builder.reset();
        assert_eq!(builder, TabletBuilder::default());
    }
}
