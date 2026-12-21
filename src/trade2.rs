//! Pure Path of Exile 2 `trade2` query/response types and parsers.
//!
//! No HTTP, no clock, no UI. The public-tab source (`providers::public`) builds its requests and
//! parses its responses through this module. The response shapes are the synthetic contract
//! fixtures in `tests/fixtures/trade2/` and the facts in `docs/api-notes.md` §15.
//!
//! Only the fields the public source needs are modelled. Unknown fields in responses are ignored by
//! serde, so an added field on the trade site does not break the parser.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};

use crate::providers::ProviderError;

pub const PROVIDER_NAME: &str = "public-trade";
pub const API_PREFIX: &str = "/api/trade2";
/// Community clients fetch at most 10 listings per request. The exact cap is still `[UNVERIFIED]`
/// live (see `docs/api-notes.md` §15); keeping batches at ten is the conservative choice.
pub const MAX_FETCH_IDS: usize = 10;
/// The trade search response cap described by community clients; also `[UNVERIFIED]` live. M74's
/// splitter uses this to decide when a result was truncated.
pub const MAX_SEARCH_RESULTS: usize = 100;
/// Fallback tab name when a listing has no stash tab name.
pub const UNNAMED_TAB: &str = "Unnamed Tab";

/// A fixed marker price used to make selected public stash tabs visible. The amount is a trade2
/// price filter value and the currency is a trade2 currency id (default `1:mirror`). An optional
/// label (`1:mirror=Currency`) overrides the tab/chip name for listings matching that marker.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub amount: f64,
    pub currency: String,
    pub label: Option<String>,
}

impl Marker {
    pub fn new(amount: f64, currency: impl Into<String>) -> Self {
        Self {
            amount,
            currency: currency.into(),
            label: None,
        }
    }

    /// Attach an optional display label (tab/chip name); blank/control labels are rejected.
    pub fn with_label(mut self, label: impl AsRef<str>) -> Self {
        let label = label.as_ref().trim();
        if !label.is_empty() && !label.chars().any(|character| character.is_control()) {
            self.label = Some(label.to_owned());
        }
        self
    }

    /// The default marker: `1:mirror`.
    pub fn mirror() -> Self {
        Self::new(1.0, "mirror")
    }

    /// Parse `amount:currency` such as `1:mirror` or `0.5:divine`.
    pub fn parse(text: &str) -> Option<Self> {
        let (amount, currency) = text.trim().split_once(':')?;
        let amount = amount.trim().parse::<f64>().ok()?;
        let currency = currency.trim();
        if !amount.is_finite() || amount <= 0.0 || currency.is_empty() {
            return None;
        }
        Some(Self::new(amount, currency))
    }

    /// Parse `amount:currency` with an optional `=Tab name` label.
    pub fn parse_entry(text: &str) -> Option<Self> {
        let text = text.trim();
        let (price, label) = match text.split_once('=') {
            Some((price, label)) => (price, Some(label.trim())),
            None => (text, None),
        };
        let mut marker = Self::parse(price)?;
        if let Some(label) = label {
            if label.is_empty() || label.chars().any(|character| character.is_control()) {
                return None;
            }
            marker.label = Some(label.to_owned());
        }
        Some(marker)
    }

    /// True when both markers query the same price/currency (ignoring display label).
    pub fn same_price(&self, other: &Self) -> bool {
        self.currency == other.currency
            && (self.amount - other.amount).abs() <= 1e-9 * self.amount.abs().max(1.0)
    }

    /// `amount:currency` without the optional tab label (legacy settings/error text).
    pub fn price_text(&self) -> String {
        format!("{}:{}", self.amount, self.currency)
    }
}

impl Default for Marker {
    fn default() -> Self {
        Self::mirror()
    }
}

impl std::fmt::Display for Marker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.amount, self.currency)?;
        if let Some(label) = &self.label {
            write!(formatter, "={label}")?;
        }
        Ok(())
    }
}

/// Serialize an amount as an integer when it is whole (`1`, not `1.0`) and as a decimal otherwise.
fn serialize_marker_amount<S>(value: &f64, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    if value.is_finite() && value.fract() == 0.0 && *value >= 0.0 && *value <= u64::MAX as f64 {
        serializer.serialize_u64(*value as u64)
    } else {
        serializer.serialize_f64(*value)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchBody {
    pub query: Query,
    pub sort: Sort,
    pub engine: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Query {
    pub status: Status,
    pub filters: Filters,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub option: String,
}

/// Inclusive numeric filter range used by the split facets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntRange {
    pub min: u64,
    pub max: u64,
}

impl IntRange {
    pub fn contains(&self, value: u64) -> bool {
        value >= self.min && value <= self.max
    }

    pub fn narrowed(&self) -> bool {
        self.min < self.max
    }
}

/// Extra trade2 filters used to partition a truncated search result. The shapes are the
/// `type_filters` / `misc_filters` forms from the trade2 search query language; a synthetic probe
/// on 2026-12-21 returned HTTP 200 (see `docs/api-notes.md` §15).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchFacets {
    pub rarity: Option<String>,
    pub category: Option<String>,
    pub item_level: Option<IntRange>,
    pub quality: Option<IntRange>,
    pub stack_size: Option<IntRange>,
    pub corrupted: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Filters {
    pub trade_filters: TradeFilters,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_filters: Option<TypeFilters>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub misc_filters: Option<MiscFilters>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TradeFilters {
    pub filters: TradeFilterFields,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TradeFilterFields {
    pub account: AccountFilter,
    pub price: PriceFilter,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountFilter {
    pub input: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PriceFilter {
    pub option: String,
    #[serde(serialize_with = "serialize_marker_amount")]
    pub min: f64,
    #[serde(serialize_with = "serialize_marker_amount")]
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeFilters {
    pub filters: TypeFilterFields,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeFilterFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rarity: Option<OptionFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<OptionFilter>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MiscFilters {
    pub filters: MiscFilterFields,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MiscFilterFields {
    #[serde(rename = "ilvl", skip_serializing_if = "Option::is_none")]
    pub item_level: Option<RangeFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<RangeFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack_size: Option<RangeFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrupted: Option<OptionFilter>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionFilter {
    pub option: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RangeFilter {
    pub min: u64,
    pub max: u64,
}

impl From<IntRange> for RangeFilter {
    fn from(range: IntRange) -> Self {
        Self {
            min: range.min,
            max: range.max,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sort {
    pub price: String,
}

/// The body for `POST /api/trade2/search/poe2/<league>`: public listings of one account with
/// exactly the marker price.
pub fn search_body(account: &str, marker: &Marker) -> SearchBody {
    search_body_with_facets(account, marker, &SearchFacets::default())
}

/// The account + marker search body with optional split facets added.
pub fn search_body_with_facets(
    account: &str,
    marker: &Marker,
    facets: &SearchFacets,
) -> SearchBody {
    let type_filters = if facets.rarity.is_some() || facets.category.is_some() {
        Some(TypeFilters {
            filters: TypeFilterFields {
                rarity: facets.rarity.as_ref().map(|option| OptionFilter {
                    option: option.clone(),
                }),
                category: facets.category.as_ref().map(|option| OptionFilter {
                    option: option.clone(),
                }),
            },
        })
    } else {
        None
    };
    let misc_filters = if facets.item_level.is_some()
        || facets.quality.is_some()
        || facets.stack_size.is_some()
        || facets.corrupted.is_some()
    {
        Some(MiscFilters {
            filters: MiscFilterFields {
                item_level: facets.item_level.map(RangeFilter::from),
                quality: facets.quality.map(RangeFilter::from),
                stack_size: facets.stack_size.map(RangeFilter::from),
                corrupted: facets.corrupted.map(|value| OptionFilter {
                    option: value.to_string(),
                }),
            },
        })
    } else {
        None
    };
    SearchBody {
        query: Query {
            status: Status {
                option: "any".to_owned(),
            },
            filters: Filters {
                trade_filters: TradeFilters {
                    filters: TradeFilterFields {
                        account: AccountFilter {
                            input: account.to_owned(),
                        },
                        price: PriceFilter {
                            option: marker.currency.clone(),
                            min: marker.amount,
                            max: marker.amount,
                        },
                    },
                },
                type_filters,
                misc_filters,
            },
        },
        sort: Sort {
            price: "asc".to_owned(),
        },
        engine: "new".to_owned(),
    }
}

pub fn leagues_url(base_url: &str) -> String {
    format!(
        "{}{API_PREFIX}/data/leagues",
        base_url.trim_end_matches('/')
    )
}

pub fn search_url(base_url: &str, league: &str) -> String {
    format!(
        "{}{API_PREFIX}/search/poe2/{}",
        base_url.trim_end_matches('/'),
        crate::oauth::percent_encode(league)
    )
}

/// One fetch URL. `ids` must be at most [`MAX_FETCH_IDS`]; use [`batch_ids`] to split larger lists.
pub fn fetch_url(base_url: &str, ids: &[String], query_id: &str) -> String {
    let joined = ids
        .iter()
        .map(|id| crate::oauth::percent_encode(id))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{}{API_PREFIX}/fetch/{}?query={}",
        base_url.trim_end_matches('/'),
        joined,
        crate::oauth::percent_encode(query_id)
    )
}

/// Split listing ids into fetch batches of at most [`MAX_FETCH_IDS`].
pub fn batch_ids(ids: &[String]) -> Vec<Vec<String>> {
    ids.chunks(MAX_FETCH_IDS)
        .map(|chunk| chunk.to_vec())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LeagueEntry {
    pub id: String,
    pub realm: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Deserialize)]
struct LeaguesEnvelope {
    result: Vec<LeagueEntry>,
}

pub fn parse_leagues(body: &[u8]) -> Result<Vec<LeagueEntry>, ProviderError> {
    let envelope: LeaguesEnvelope = parse_json(body, "leagues")?;
    Ok(envelope.result)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SearchResult {
    pub id: String,
    #[serde(default)]
    pub complexity: Option<u64>,
    pub result: Vec<String>,
    pub total: u64,
}

pub fn parse_search(body: &[u8]) -> Result<SearchResult, ProviderError> {
    parse_json(body, "search")
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FetchEntry {
    pub id: String,
    pub listing: Listing,
    pub item: Item,
}

impl FetchEntry {
    /// The item's display name: `item.name` when non-empty, otherwise `typeLine`/`baseType`.
    pub fn display_name(&self) -> &str {
        if !self.item.name.is_empty() {
            &self.item.name
        } else if !self.item.type_line.is_empty() {
            &self.item.type_line
        } else {
            &self.item.base_type
        }
    }

    /// The listing's stash tab name, or [`UNNAMED_TAB`] when the API sent an empty name.
    pub fn tab_name(&self) -> &str {
        if self.listing.stash.name.trim().is_empty() {
            UNNAMED_TAB
        } else {
            &self.listing.stash.name
        }
    }

    /// A missing `stackSize` means one item (the API omits it for some entries).
    pub fn stack_size(&self) -> u64 {
        self.item.stack_size.unwrap_or(1)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Listing {
    pub stash: StashLocation,
    pub price: Price,
    pub account: Account,
}

/// The trading listing's price. It is the seller's marker/asking price, never an item valuation.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Price {
    #[serde(rename = "type", default)]
    pub price_type: String,
    pub amount: f64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StashLocation {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub x: i64,
    #[serde(default)]
    pub y: i64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Account {
    pub name: String,
    /// The live API returned an object here (the documented fixture uses a boolean); the field is
    /// informational only, so keep the raw JSON shape.
    #[serde(default)]
    pub online: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub realm: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "typeLine")]
    pub type_line: String,
    #[serde(rename = "baseType")]
    pub base_type: String,
    #[serde(default)]
    pub rarity: Option<String>,
    #[serde(rename = "stackSize", default)]
    pub stack_size: Option<u64>,
    #[serde(rename = "maxStackSize", default)]
    pub max_stack_size: Option<u64>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(rename = "frameType", default)]
    pub frame_type: Option<u32>,
    /// Corrupted is informational and its shape varies across trade2 items; keep it flexible.
    #[serde(default)]
    pub corrupted: Option<serde_json::Value>,
    /// Trade2 uses `[]` for currencies and may use an object for other items; keep it flexible.
    #[serde(default)]
    pub extended: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedFetch {
    pub entries: Vec<FetchEntry>,
    /// Listings that vanished between search and fetch (`null` entries in `result`).
    pub vanished: usize,
}

#[derive(Debug, Deserialize)]
struct FetchEnvelope {
    result: Vec<Option<FetchEntry>>,
}

/// Parse a fetch response. `null` entries are skipped and counted in [`ParsedFetch::vanished`];
/// any malformed non-null entry is a typed `Malformed` error rather than a panic.
pub fn parse_fetch(body: &[u8]) -> Result<ParsedFetch, ProviderError> {
    let envelope: FetchEnvelope = parse_json(body, "fetch")?;
    let mut parsed = ParsedFetch {
        entries: Vec::with_capacity(envelope.result.len()),
        vanished: 0,
    };
    for entry in envelope.result {
        match entry {
            Some(entry) => parsed.entries.push(entry),
            None => parsed.vanished += 1,
        }
    }
    Ok(parsed)
}

fn parse_json<T: DeserializeOwned>(body: &[u8], what: &str) -> Result<T, ProviderError> {
    serde_json::from_slice(body).map_err(|error| ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: format!("trade2 {what} response is malformed: {error}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_search_body_is_exactly_the_recorded_query() {
        let body = search_body("Name#1234", &Marker::mirror());
        let json = serde_json::to_string(&body).unwrap();
        assert_eq!(
            json,
            r#"{"query":{"status":{"option":"any"},"filters":{"trade_filters":{"filters":{"account":{"input":"Name#1234"},"price":{"option":"mirror","min":1,"max":1}}}}},"sort":{"price":"asc"},"engine":"new"}"#
        );
    }

    #[test]
    fn marker_amounts_format_whole_numbers_without_a_decimal_and_keep_fractions() {
        let whole = search_body("Name#1234", &Marker::new(99.0, "exalted"));
        let json = serde_json::to_string(&whole).unwrap();
        assert!(
            json.contains(r#""price":{"option":"exalted","min":99,"max":99}"#),
            "{json}"
        );

        let fractional = search_body("Name#1234", &Marker::new(0.5, "divine"));
        let json = serde_json::to_string(&fractional).unwrap();
        assert!(
            json.contains(r#""price":{"option":"divine","min":0.5,"max":0.5}"#),
            "{json}"
        );
    }

    #[test]
    fn facet_filters_serialize_into_type_and_misc_filters() {
        let facets = SearchFacets {
            rarity: Some("rare".to_owned()),
            category: Some("weapon".to_owned()),
            item_level: Some(IntRange { min: 10, max: 50 }),
            quality: Some(IntRange { min: 0, max: 100 }),
            stack_size: Some(IntRange { min: 1, max: 10 }),
            corrupted: Some(false),
        };
        let body = search_body_with_facets("Name#1234", &Marker::mirror(), &facets);
        let value = serde_json::to_value(&body).unwrap();
        assert_eq!(
            value["query"]["filters"]["type_filters"]["filters"],
            serde_json::json!({
                "rarity": {"option": "rare"},
                "category": {"option": "weapon"}
            })
        );
        assert_eq!(
            value["query"]["filters"]["misc_filters"]["filters"],
            serde_json::json!({
                "ilvl": {"min": 10, "max": 50},
                "quality": {"min": 0, "max": 100},
                "stack_size": {"min": 1, "max": 10},
                "corrupted": {"option": "false"}
            })
        );
    }

    #[test]
    fn markers_parse_the_amount_colon_currency_form() {
        assert_eq!(Marker::parse(" 1 : mirror "), Some(Marker::mirror()));
        assert_eq!(
            Marker::parse("0.5:divine"),
            Some(Marker::new(0.5, "divine"))
        );
        assert_eq!(Marker::parse("mirror"), None);
        assert_eq!(Marker::parse("0:mirror"), None);
        assert_eq!(Marker::parse("1:"), None);
        assert_eq!(Marker::parse("nan:mirror"), None);
    }

    #[test]
    fn league_and_query_names_are_url_encoded_in_the_path_and_query() {
        assert_eq!(
            search_url("https://www.pathofexile.com/", "Conquerors of Wraeclast"),
            "https://www.pathofexile.com/api/trade2/search/poe2/Conquerors%20of%20Wraeclast"
        );
        assert_eq!(
            leagues_url("http://127.0.0.1:1234/"),
            "http://127.0.0.1:1234/api/trade2/data/leagues"
        );
        let ids = vec!["listing-1".to_owned(), "listing-2".to_owned()];
        assert_eq!(
            fetch_url("https://www.pathofexile.com", &ids, "query id/1"),
            "https://www.pathofexile.com/api/trade2/fetch/listing-1,listing-2?query=query%20id%2F1"
        );
    }

    #[test]
    fn fetch_ids_are_split_into_batches_of_at_most_ten() {
        let ids: Vec<String> = (1..=23).map(|index| format!("id-{index}")).collect();
        let batches = batch_ids(&ids);
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].len(), 10);
        assert_eq!(batches[1].len(), 10);
        assert_eq!(batches[2].len(), 3);
        assert_eq!(batches[0][0], "id-1");
        assert_eq!(batches[2][2], "id-23");
        assert!(batch_ids(&[]).is_empty());
        assert_eq!(batch_ids(&ids[..10]).len(), 1);
    }
}
