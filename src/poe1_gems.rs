//! Pure Path of Exile 1 gem regex building.
//!
//! Ported from poe.re's `Gems-*.js` and `GemsOutput-*.js`. The page keeps a searchable gem list,
//! multi-selects gems, and optionally filters by gem level and quality. The generated string is
//! the selected gem fragments followed by quoted level/quality fragments.

use std::collections::BTreeSet;

use serde::Deserialize;

use crate::poe1_number::range_regex;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GemsParseError {
    #[error("gem data is not valid JSON: {0}")]
    Json(String),
    #[error("gem data has no tokens")]
    Empty,
    #[error("gem token {id} has an empty regex")]
    EmptyRegex { id: i64 },
    #[error("gem token id {id} appears more than once")]
    DuplicateId { id: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GemToken {
    pub id: i64,
    pub regex: String,
    pub raw_text: String,
    pub generalized_text: String,
    /// Socket colour: `r`, `g`, `b` or `w`.
    pub colour: String,
    pub support: bool,
    pub regex_no_transfigured_match: String,
}

impl GemToken {
    pub fn display_text(&self) -> String {
        self.raw_text.replace('|', " ")
    }

    pub fn search_text(&self) -> String {
        format!("{} {}", self.display_text(), self.generalized_text).to_lowercase()
    }

    fn sort_key(&self) -> String {
        let order = match self.colour.as_str() {
            "r" => 1,
            "g" => 2,
            "b" => 3,
            "w" => 4,
            _ => 0,
        };
        format!("{order}{}", self.raw_text)
    }

    /// The site's English "Awakened" filter.
    pub fn is_awakened(&self) -> bool {
        self.raw_text.to_lowercase().contains("awakened")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GemsCatalog {
    pub patch: String,
    pub commit: String,
    pub tokens: Vec<GemToken>,
}

#[derive(Debug, Deserialize)]
struct RawCatalog {
    #[serde(default)]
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
    c: String,
    #[serde(default)]
    support: bool,
    #[serde(rename = "regexNoTransfiguredMatch", default)]
    regex_no_transfigured_match: String,
}

impl GemsCatalog {
    pub fn from_json(
        patch: impl Into<String>,
        commit: impl Into<String>,
        body: &str,
    ) -> Result<Self, GemsParseError> {
        let raw: RawCatalog =
            serde_json::from_str(body).map_err(|error| GemsParseError::Json(error.to_string()))?;
        if raw.tokens.is_empty() {
            return Err(GemsParseError::Empty);
        }
        let mut seen = BTreeSet::new();
        let mut tokens = Vec::with_capacity(raw.tokens.len());
        for token in raw.tokens {
            if token.regex.trim().is_empty() {
                return Err(GemsParseError::EmptyRegex { id: token.id });
            }
            if !seen.insert(token.id) {
                return Err(GemsParseError::DuplicateId { id: token.id });
            }
            tokens.push(GemToken {
                id: token.id,
                regex: token.regex,
                raw_text: token.raw_text,
                generalized_text: token.generalized_text,
                colour: token.options.c,
                support: token.options.support,
                regex_no_transfigured_match: token.options.regex_no_transfigured_match,
            });
        }
        Ok(Self {
            patch: patch.into(),
            commit: commit.into(),
            tokens,
        })
    }

    pub fn token(&self, id: i64) -> Option<&GemToken> {
        self.tokens.iter().find(|token| token.id == id)
    }

    /// Tokens after the site's type filter, sorted by socket colour then name.
    pub fn visible(
        &self,
        search: &str,
        show_skills: bool,
        show_supports: bool,
        awakened_only: bool,
    ) -> Vec<&GemToken> {
        let needle = search.trim().to_lowercase();
        let mut tokens: Vec<&GemToken> = self
            .tokens
            .iter()
            .filter(|token| {
                if token.support {
                    show_supports && (!awakened_only || token.is_awakened())
                } else {
                    show_skills
                }
            })
            .filter(|token| needle.is_empty() || token.search_text().contains(&needle))
            .collect();
        tokens.sort_by_key(|token| token.sort_key());
        tokens
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GemsSupportType {
    #[default]
    All,
    Awakened,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poe1GemsBuilder {
    pub selected: BTreeSet<i64>,
    pub level_enabled: bool,
    pub level_min: String,
    pub level_max: String,
    pub quality_enabled: bool,
    pub quality_min: String,
    pub quality_max: String,
    pub show_skills: bool,
    pub show_supports: bool,
    pub support_type: GemsSupportType,
}

impl Default for Poe1GemsBuilder {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            level_enabled: false,
            level_min: "1".to_owned(),
            level_max: "21".to_owned(),
            quality_enabled: false,
            quality_min: "0".to_owned(),
            quality_max: "23".to_owned(),
            show_skills: true,
            show_supports: true,
            support_type: GemsSupportType::All,
        }
    }
}

impl Poe1GemsBuilder {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_selected(&self, id: i64) -> bool {
        self.selected.contains(&id)
    }

    pub fn toggle(&mut self, id: i64) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
    }

    /// The selected gems that still exist in the catalog, in data order.
    pub fn selected_tokens<'a>(&self, catalog: &'a GemsCatalog) -> Vec<&'a GemToken> {
        catalog
            .tokens
            .iter()
            .filter(|token| self.selected.contains(&token.id))
            .collect()
    }

    pub fn build_regex(&self, catalog: &GemsCatalog) -> String {
        let selected = self.selected_tokens(catalog);
        let gems = match selected.as_slice() {
            [] => String::new(),
            [token] => token.regex.clone(),
            tokens => format!(
                "\"{}\"",
                tokens
                    .iter()
                    .map(|token| token.regex.as_str())
                    .collect::<Vec<_>>()
                    .join("|")
            ),
        };
        let level = range_regex(&self.level_min, &self.level_max, false);
        let quality = range_regex(&self.quality_min, &self.quality_max, false);
        let mut parts = Vec::new();
        if !gems.is_empty() {
            parts.push(gems);
        }
        if self.level_enabled && !level.is_empty() {
            parts.push(format!("\"level: {level}\""));
        }
        if self.quality_enabled && !quality.is_empty() {
            parts.push(format!("\"quality: \\+{quality}%\""));
        }
        parts.join(" ")
    }

    pub fn length(&self, catalog: &GemsCatalog) -> usize {
        self.build_regex(catalog).chars().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> GemsCatalog {
        GemsCatalog::from_json(
            "3.30.0.4.3",
            "17bc109",
            include_str!("../tests/fixtures/tablets/poe1re_gems_synthetic.json"),
        )
        .expect("gem fixture parses")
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
    fn the_fixture_parses_with_colours_and_support_flags() {
        let catalog = catalog();
        assert_eq!(catalog.tokens.len(), 6);
        let token = catalog.token(id("nel s")).unwrap();
        assert_eq!(token.colour, "r");
        assert!(token.support);
        assert_eq!(token.display_text(), "Divine Sentinel Support");
        assert_eq!(
            catalog.tokens.iter().filter(|token| token.support).count(),
            3
        );
    }

    #[test]
    fn defaults_emit_an_empty_regex() {
        assert_eq!(Poe1GemsBuilder::default().build_regex(&catalog()), "");
    }

    #[test]
    fn selected_gems_join_like_the_site() {
        let catalog = catalog();
        let mut builder = Poe1GemsBuilder::default();
        builder.toggle(id("nel s"));
        assert_eq!(builder.build_regex(&catalog), "nel s");
        builder.toggle(id("^sacrifice s"));
        assert_eq!(builder.build_regex(&catalog), "\"nel s|^sacrifice s\"");
    }

    #[test]
    fn level_and_quality_match_the_site() {
        let catalog = catalog();
        let mut builder = Poe1GemsBuilder {
            level_enabled: true,
            level_min: "20".to_owned(),
            level_max: "20".to_owned(),
            ..Default::default()
        };
        assert_eq!(builder.build_regex(&catalog), "\"level: 20\"");

        builder.level_min = "1".to_owned();
        builder.level_max = "21".to_owned();
        builder.toggle(id("nel s"));
        assert_eq!(
            builder.build_regex(&catalog),
            "nel s \"level: ([1-9]|1.|2[0-1])\""
        );

        builder.level_enabled = false;
        builder.quality_enabled = true;
        builder.quality_min = "20".to_owned();
        builder.quality_max = "20".to_owned();
        assert_eq!(builder.build_regex(&catalog), "nel s \"quality: \\+20%\"");
    }

    #[test]
    fn combined_level_and_quality_match_the_site() {
        let catalog = catalog();
        let mut builder = Poe1GemsBuilder::default();
        builder.toggle(id("nel s"));
        builder.toggle(id("^sacrifice s"));
        builder.level_enabled = true;
        builder.level_min = "5".to_owned();
        builder.level_max = "10".to_owned();
        builder.quality_enabled = true;
        assert_eq!(
            builder.build_regex(&catalog),
            "\"nel s|^sacrifice s\" \"level: ([5-9]|10)\" \"quality: \\+(.|1.|2[0-3])%\""
        );
    }

    #[test]
    fn visible_list_honours_type_search_and_sorting() {
        let catalog = catalog();
        let all = catalog.visible("", true, true, false);
        assert_eq!(all.len(), 6);
        let supports = catalog.visible("", false, true, false);
        assert!(supports.iter().all(|token| token.support));
        let skills = catalog.visible("", true, false, false);
        assert!(skills.iter().all(|token| !token.support));
        let searched = catalog.visible("sacrifice", true, true, false);
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].regex, "^sacrifice s");
        let colours: Vec<&str> = all.iter().map(|token| token.colour.as_str()).collect();
        let mut sorted = colours.clone();
        sorted.sort_by_key(|colour| match *colour {
            "r" => 1,
            "g" => 2,
            "b" => 3,
            "w" => 4,
            _ => 0,
        });
        assert_eq!(colours, sorted);
    }

    #[test]
    fn reset_clears_every_control() {
        let mut builder = Poe1GemsBuilder::default();
        builder.toggle(1);
        builder.level_enabled = true;
        builder.show_skills = false;
        builder.reset();
        assert_eq!(builder, Poe1GemsBuilder::default());
    }
}
