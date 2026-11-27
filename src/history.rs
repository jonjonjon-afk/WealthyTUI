//! Pure price-history model and parsers.
//!
//! poe.ninja's detail routes are undocumented (`docs/api-notes.md` §11). This module knows their
//! shapes, converts every series into a single display unit, and leaves all I/O to
//! `providers::poeninja`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Game, PriceHistoryRef, Timestamp};
use crate::{money, timefmt};

const DAY_MS: i64 = 86_400_000;
/// How many daily points the synthetic mock/fixture history covers.
pub const SYNTHETIC_DAYS: usize = 15;

/// A typed parser failure. The provider turns `NoPoints` into "no price history" and everything
/// else into a malformed-response error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HistoryParseError {
    #[error("no usable price-history points")]
    NoPoints,
    #[error("{0}")]
    Malformed(String),
}

/// What a history request describes. The reference is present for live poe.ninja rows and absent
/// for offline/synthetic rows.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRequest {
    pub game: Game,
    pub league: String,
    pub item_name: String,
    pub category: String,
    pub unit_price_chaos: f64,
    pub chaos_per_divine: f64,
    pub now: Timestamp,
    pub reference: Option<PriceHistoryRef>,
}

impl HistoryRequest {
    /// Stable in-memory cache key. The reference identity is part of the key so two variants with
    /// the same display name do not share a chart.
    pub fn cache_key(&self) -> String {
        let reference = match &self.reference {
            Some(reference) => format!("{:?}", reference.market),
            None => "synthetic".to_owned(),
        };
        format!(
            "{}|{}|{}|{}",
            self.game.as_str(),
            self.league,
            self.item_name,
            reference
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryKind {
    Exchange,
    Item,
}

/// The unit used by the whole chart. The series stores chaos-equivalents; `Divine` divides by the
/// snapshot rate for display, and `Other` keeps the raw pair-currency amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryUnit {
    Chaos,
    Divine,
    Other(String),
}

impl HistoryUnit {
    pub fn label(&self) -> String {
        match self {
            Self::Chaos => "c".to_owned(),
            Self::Divine => "d".to_owned(),
            Self::Other(name) => name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryPoint {
    /// Chaos-equivalent for `Chaos`/`Divine`; raw quote units for `Other`.
    pub value_chaos: f64,
    pub taken_at: Timestamp,
    /// Daily traded volume or listing count, when the source provides it.
    pub volume: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExchangeSummary {
    pub base: String,
    pub quote: String,
    /// How many `quote` units one `base` unit buys, at the latest point.
    pub amount: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VolumeSummary {
    pub amount: f64,
    /// `Volume / hour` for exchange pairs, `Listings` for stash items.
    pub label: String,
    pub currency: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceHistory {
    pub item_name: String,
    pub kind: HistoryKind,
    pub unit: HistoryUnit,
    /// Oldest first.
    pub points: Vec<HistoryPoint>,
    pub exchange: Option<ExchangeSummary>,
    pub volume: Option<VolumeSummary>,
    pub icon_url: Option<String>,
}

impl PriceHistory {
    pub fn latest(&self) -> Option<&HistoryPoint> {
        self.points.last()
    }

    pub fn last_value(&self) -> Option<f64> {
        self.latest().map(|point| point.value_chaos)
    }

    /// Values are stored in chaos-equivalents; the selected unit is applied for display.
    pub fn format_value(&self, value: f64, chaos_per_divine: f64) -> String {
        match &self.unit {
            HistoryUnit::Chaos => money::format_chaos(value),
            HistoryUnit::Divine => {
                if money::valid_rate(chaos_per_divine) {
                    money::format_divines_compact(value / chaos_per_divine)
                } else {
                    money::format_chaos(value)
                }
            }
            HistoryUnit::Other(name) => {
                format!("{} {}", money::format_exchange_amount(value), name)
            }
        }
    }

    pub fn format_exchange(&self) -> Option<String> {
        self.exchange.as_ref().map(|exchange| {
            format!(
                "1 {} ⇄ {} {}",
                exchange.base,
                money::format_exchange_amount(exchange.amount),
                exchange.quote
            )
        })
    }

    pub fn format_volume(&self) -> Option<String> {
        self.volume.as_ref().map(|volume| {
            let amount = money::format_compact(volume.amount);
            match &volume.currency {
                Some(currency) => format!("{} {currency}", amount),
                None => amount,
            }
        })
    }
}

/// Parse a poe.ninja exchange-details response for either game.
///
/// `pairs[].rate` is quote-per-item. The website's chart inverts it when the pair is more valuable
/// (Chaos Orb against Divine Orb) so the chart always reads "1 base ⇄ N quote", with the base being
/// the more valuable unit.
pub fn parse_exchange_details(
    value: &Value,
    fallback_name: &str,
    chaos_per_divine: f64,
) -> Result<PriceHistory, HistoryParseError> {
    let item = value
        .get("item")
        .ok_or_else(|| HistoryParseError::Malformed("exchange details: missing item".to_owned()))?;
    let item_name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(fallback_name)
        .to_owned();
    let pairs = value
        .get("pairs")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            HistoryParseError::Malformed("exchange details: missing pairs".to_owned())
        })?;
    let pair = pairs
        .iter()
        .filter(|pair| {
            pair.get("volumePrimaryValue")
                .and_then(Value::as_f64)
                .is_some_and(f64::is_finite)
        })
        .max_by(|left, right| {
            let left = left
                .get("volumePrimaryValue")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let right = right
                .get("volumePrimaryValue")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            left.total_cmp(&right)
        })
        .or_else(|| pairs.first())
        .ok_or(HistoryParseError::NoPoints)?;
    let pair_id = pair.get("id").and_then(Value::as_str).unwrap_or("");
    let core = value.get("core");
    let core_items = core
        .and_then(|core| core.get("items"))
        .and_then(Value::as_array);
    let pair_name = core_items
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(pair_id))
        })
        .and_then(|item| item.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(pair_id)
        .to_owned();
    let primary_name = core
        .and_then(|core| core.get("primary"))
        .and_then(Value::as_str)
        .and_then(|primary| {
            core_items.and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("id").and_then(Value::as_str) == Some(primary))
            })
        })
        .and_then(|item| item.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(&pair_name)
        .to_owned();

    let rows = pair
        .get("history")
        .and_then(Value::as_array)
        .ok_or(HistoryParseError::NoPoints)?;
    let invert = rate_is_smaller(pair);
    let (base_name, quote_name, unit) = if invert {
        (pair_name.clone(), item_name.clone(), unit_for(&item_name))
    } else {
        (item_name.clone(), pair_name.clone(), unit_for(&pair_name))
    };
    let mut points = Vec::new();
    for row in rows {
        let timestamp = row
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(timefmt::parse_iso8601);
        let rate = row.get("rate").and_then(Value::as_f64);
        let Some((timestamp, rate)) = timestamp.zip(rate) else {
            continue;
        };
        if !rate.is_finite() || rate <= 0.0 {
            continue;
        }
        let display = if invert { 1.0 / rate } else { rate };
        let value_chaos = match unit {
            HistoryUnit::Chaos => display,
            HistoryUnit::Divine => display * chaos_per_divine,
            HistoryUnit::Other(_) => display,
        };
        points.push(HistoryPoint {
            value_chaos,
            taken_at: timestamp,
            volume: row.get("volumePrimaryValue").and_then(Value::as_f64),
        });
    }
    points = clean_points(points)?;
    let latest = points.last().cloned();
    let latest_volume = latest.as_ref().and_then(|point| point.volume);
    let exchange_amount = latest
        .as_ref()
        .map(|point| match unit {
            HistoryUnit::Divine if money::valid_rate(chaos_per_divine) => {
                point.value_chaos / chaos_per_divine
            }
            _ => point.value_chaos,
        })
        .unwrap_or(0.0);

    Ok(PriceHistory {
        item_name,
        kind: HistoryKind::Exchange,
        unit,
        points,
        exchange: Some(ExchangeSummary {
            base: base_name,
            quote: quote_name,
            amount: exchange_amount,
        }),
        volume: latest_volume.map(|amount| VolumeSummary {
            amount,
            label: "Volume / hour".to_owned(),
            currency: Some(primary_name),
        }),
        icon_url: icon_from(item.get("image")),
    })
}

/// Parse a Path of Exile 1 `item/details` response. Values are chaos per item.
pub fn parse_poe1_item_details(
    value: &Value,
    fallback_name: &str,
    now: Timestamp,
    chaos_per_divine: f64,
) -> Result<PriceHistory, HistoryParseError> {
    let line = value.get("line");
    let item_name = line
        .and_then(|line| line.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(fallback_name)
        .to_owned();
    let rows = value
        .get("history")
        .and_then(Value::as_array)
        .ok_or(HistoryParseError::NoPoints)?;
    let day = anchor_day(now);
    let mut points = Vec::new();
    for row in rows {
        let days_ago = row.get("daysAgo").and_then(Value::as_i64);
        let price = row.get("value").and_then(Value::as_f64);
        let Some((days_ago, price)) = days_ago.zip(price) else {
            continue;
        };
        if !price.is_finite() || price < 0.0 {
            continue;
        }
        points.push(HistoryPoint {
            value_chaos: price,
            taken_at: day.saturating_sub(days_ago.max(0) * DAY_MS),
            volume: row.get("count").and_then(Value::as_f64),
        });
    }
    points = clean_points(points)?;
    let latest = points.last().cloned();
    let unit = item_unit(
        points
            .iter()
            .map(|point| point.value_chaos)
            .fold(0.0, f64::max),
        chaos_per_divine,
    );
    Ok(PriceHistory {
        item_name,
        kind: HistoryKind::Item,
        unit,
        points,
        exchange: None,
        volume: latest
            .and_then(|point| point.volume)
            .map(|amount| VolumeSummary {
                amount,
                label: "Listings".to_owned(),
                currency: None,
            }),
        icon_url: line.and_then(|line| icon_from(line.get("icon"))),
    })
}

/// Parse a Path of Exile 2 `item/history` response (a bare array). Values are in the league's
/// primary currency (divine), so convert them to chaos-equivalents.
pub fn parse_poe2_item_history(
    value: &Value,
    item_name: &str,
    icon_url: Option<String>,
    now: Timestamp,
    chaos_per_divine: f64,
) -> Result<PriceHistory, HistoryParseError> {
    let rows = value.as_array().ok_or_else(|| {
        HistoryParseError::Malformed("item history: expected an array".to_owned())
    })?;
    let day = anchor_day(now);
    let rate = if money::valid_rate(chaos_per_divine) {
        chaos_per_divine
    } else {
        1.0
    };
    let mut points = Vec::new();
    for row in rows {
        let days_ago = row.get("daysAgo").and_then(Value::as_i64);
        let price = row.get("value").and_then(Value::as_f64);
        let Some((days_ago, price)) = days_ago.zip(price) else {
            continue;
        };
        if !price.is_finite() || price < 0.0 {
            continue;
        }
        points.push(HistoryPoint {
            value_chaos: price * rate,
            taken_at: day.saturating_sub(days_ago.max(0) * DAY_MS),
            volume: row.get("count").and_then(Value::as_f64),
        });
    }
    points = clean_points(points)?;
    let latest = points.last().cloned();
    let unit = item_unit(
        points
            .iter()
            .map(|point| point.value_chaos)
            .fold(0.0, f64::max),
        chaos_per_divine,
    );
    Ok(PriceHistory {
        item_name: item_name.to_owned(),
        kind: HistoryKind::Item,
        unit,
        points,
        exchange: None,
        volume: latest
            .and_then(|point| point.volume)
            .map(|amount| VolumeSummary {
                amount,
                label: "Listings".to_owned(),
                currency: None,
            }),
        icon_url,
    })
}

/// Deterministic offline history for `--source mock` and `--source poe1`. The last point is always
/// the item's current price, so the popup agrees with the table.
pub fn synthetic_history(request: &HistoryRequest) -> PriceHistory {
    let seed = hash64(&request.item_name);
    let currency = request.category.eq_ignore_ascii_case("Currency");
    let screenshot_currency = request.item_name.eq_ignore_ascii_case("Chaos Orb")
        || request.item_name.eq_ignore_ascii_case("Divine Orb");
    let base = if screenshot_currency && money::valid_rate(request.chaos_per_divine) {
        request.chaos_per_divine
    } else {
        request.unit_price_chaos.max(0.000_001)
    };
    let trend = ((seed % 97) as f64 / 97.0 - 0.5) * 0.30;
    let wiggle = ((seed.rotate_left(7) % 101) as f64 / 101.0 - 0.5) * 0.16;
    let day = anchor_day(request.now);
    let mut points = Vec::with_capacity(SYNTHETIC_DAYS);
    for index in 0..SYNTHETIC_DAYS {
        let progress = index as f64 / (SYNTHETIC_DAYS - 1) as f64;
        let factor = if index + 1 == SYNTHETIC_DAYS {
            1.0
        } else {
            1.0 + (progress - 1.0) * trend + progress * (1.0 - progress) * wiggle
        };
        let volume = if currency {
            500_000.0
                + ((seed.rotate_left(index as u32 + 1) % 9_500_000) as f64)
                + progress * 2_000_000.0
        } else {
            (1 + seed.rotate_left(index as u32 + 3) % 50) as f64
        };
        points.push(HistoryPoint {
            value_chaos: (base * factor).max(0.0),
            taken_at: day - ((SYNTHETIC_DAYS - 1 - index) as i64) * DAY_MS,
            volume: Some(volume),
        });
    }
    let latest = points.last().cloned();
    let latest_value = latest
        .as_ref()
        .map(|point| point.value_chaos)
        .unwrap_or(base);
    let unit = if screenshot_currency {
        HistoryUnit::Chaos
    } else {
        item_unit(
            points
                .iter()
                .map(|point| point.value_chaos)
                .fold(0.0, f64::max),
            request.chaos_per_divine,
        )
    };
    let (base_name, quote_name) = if screenshot_currency {
        ("Divine Orb".to_owned(), "Chaos Orb".to_owned())
    } else {
        (request.item_name.clone(), "Chaos Orb".to_owned())
    };
    PriceHistory {
        item_name: request.item_name.clone(),
        kind: if currency {
            HistoryKind::Exchange
        } else {
            HistoryKind::Item
        },
        unit,
        points,
        exchange: currency.then_some(ExchangeSummary {
            base: base_name,
            quote: quote_name,
            amount: latest_value,
        }),
        volume: latest
            .and_then(|point| point.volume)
            .map(|amount| VolumeSummary {
                amount,
                label: if currency {
                    "Volume / hour".to_owned()
                } else {
                    "Listings".to_owned()
                },
                currency: currency.then(|| "Chaos Orb".to_owned()),
            }),
        icon_url: request
            .reference
            .as_ref()
            .and_then(|reference| reference.icon_url.clone()),
    }
}

fn rate_is_smaller(pair: &Value) -> bool {
    pair.get("rate")
        .and_then(Value::as_f64)
        .is_some_and(|rate| rate > 0.0 && rate < 1.0)
}

fn unit_for(name: &str) -> HistoryUnit {
    let lower = name.to_ascii_lowercase();
    if lower.contains("chaos") {
        HistoryUnit::Chaos
    } else if lower.contains("divine") {
        HistoryUnit::Divine
    } else {
        HistoryUnit::Other(name.to_owned())
    }
}

fn item_unit(max_chaos: f64, chaos_per_divine: f64) -> HistoryUnit {
    if money::valid_rate(chaos_per_divine) && max_chaos > chaos_per_divine {
        HistoryUnit::Divine
    } else {
        HistoryUnit::Chaos
    }
}

fn icon_from(value: Option<&Value>) -> Option<String> {
    let value = value?.as_str()?;
    if value.starts_with("https://") {
        Some(value.to_owned())
    } else if value.starts_with('/') {
        Some(format!("https://web.poecdn.com{value}"))
    } else {
        Some(value.to_owned())
    }
}

fn anchor_day(now: Timestamp) -> Timestamp {
    now.div_euclid(DAY_MS) * DAY_MS
}

fn clean_points(mut points: Vec<HistoryPoint>) -> Result<Vec<HistoryPoint>, HistoryParseError> {
    points.retain(|point| {
        point.value_chaos.is_finite() && point.value_chaos >= 0.0 && point.taken_at > 0
    });
    points.sort_by_key(|point| point.taken_at);
    points.dedup_by_key(|point| point.taken_at);
    if points.len() < 2 {
        return Err(HistoryParseError::NoPoints);
    }
    Ok(points)
}

fn hash64(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    const POE1_EXCHANGE: &str =
        include_str!("../tests/fixtures/history/poe1-exchange-chaos-orb.json");
    const POE1_ITEM: &str = include_str!("../tests/fixtures/history/poe1-item-thunderstorm.json");
    const POE2_EXCHANGE: &str =
        include_str!("../tests/fixtures/history/poe2-exchange-chaos-orb.json");
    const POE2_ITEM: &str = include_str!("../tests/fixtures/history/poe2-item-winters-bite.json");

    fn request(name: &str, category: &str, price: f64) -> HistoryRequest {
        HistoryRequest {
            game: Game::Poe1,
            league: "Covens".to_owned(),
            item_name: name.to_owned(),
            category: category.to_owned(),
            unit_price_chaos: price,
            chaos_per_divine: 394.0,
            now: 1_800_000_000_000,
            reference: None,
        }
    }

    #[test]
    fn exchange_history_matches_the_screenshot_orientation() {
        let value: Value = serde_json::from_str(POE1_EXCHANGE).unwrap();
        let history = parse_exchange_details(&value, "Chaos Orb", 394.0).unwrap();
        assert_eq!(history.item_name, "Chaos Orb");
        assert_eq!(history.kind, HistoryKind::Exchange);
        assert_eq!(history.unit, HistoryUnit::Chaos);
        assert_eq!(history.points.len(), 15);
        assert!(
            history
                .points
                .windows(2)
                .all(|pair| pair[0].taken_at < pair[1].taken_at)
        );
        let first = history.points.first().unwrap().value_chaos;
        let last = history.last_value().unwrap();
        assert!((first - 42.4).abs() < 1.0, "{first}");
        assert!((last - 143.7).abs() < 1.0, "{last}");
        let exchange = history.exchange.clone().unwrap();
        assert_eq!(exchange.base, "Divine Orb");
        assert_eq!(exchange.quote, "Chaos Orb");
        assert!((exchange.amount - 143.7).abs() < 1.0);
        assert_eq!(
            history.format_exchange().as_deref(),
            Some("1 Divine Orb ⇄ 144 Chaos Orb")
        );
        let volume = history.volume.clone().unwrap();
        assert!((volume.amount - 11_661_244.0).abs() < 1.0);
        assert_eq!(volume.label, "Volume / hour");
        assert_eq!(history.format_volume().as_deref(), Some("11.7M Chaos Orb"));
    }

    #[test]
    fn exchange_orientation_is_fixed_across_a_rate_crossing() {
        let value = serde_json::json!({
            "item": {"name": "Test Orb", "detailsId": "test-orb"},
            "pairs": [{
                "id": "divine",
                "rate": 0.5,
                "volumePrimaryValue": 100.0,
                "history": [
                    {"timestamp": "2026-11-27T00:00:00Z", "rate": 0.5, "volumePrimaryValue": 100.0},
                    {"timestamp": "2026-11-26T00:00:00Z", "rate": 2.0, "volumePrimaryValue": 50.0}
                ]
            }],
            "core": {"primary": "divine", "items": [
                {"id": "test-orb", "name": "Test Orb"},
                {"id": "divine", "name": "Divine Orb"}
            ]}
        });
        let history = parse_exchange_details(&value, "Test Orb", 394.0).unwrap();
        assert_eq!(history.exchange.as_ref().unwrap().base, "Divine Orb");
        assert_eq!(history.exchange.as_ref().unwrap().quote, "Test Orb");
        assert_eq!(history.points[0].value_chaos, 0.5);
        assert_eq!(history.points[1].value_chaos, 2.0);
    }

    #[test]
    fn poe1_item_history_is_chaos_per_item() {
        let value: Value = serde_json::from_str(POE1_ITEM).unwrap();
        let now = 1_800_000_000_000;
        let history = parse_poe1_item_details(&value, "Thunderstorm", now, 394.0).unwrap();
        assert_eq!(history.item_name, "Thunderstorm");
        assert_eq!(history.kind, HistoryKind::Item);
        assert_eq!(history.unit, HistoryUnit::Chaos);
        assert_eq!(history.points.len(), 14);
        assert!((history.points.last().unwrap().value_chaos - 8.0).abs() < 0.001);
        assert_eq!(history.volume.as_ref().unwrap().label, "Listings");
        assert!(history.exchange.is_none());
        assert_eq!(history.format_value(8.0, 394.0), "8c");
    }

    #[test]
    fn poe2_item_history_converts_primary_currency_to_chaos() {
        let value: Value = serde_json::from_str(POE2_ITEM).unwrap();
        let history = parse_poe2_item_history(
            &value,
            "Winter's Bite",
            Some("https://example.invalid/winters-bite.png".to_owned()),
            1_800_000_000_000,
            16.6,
        )
        .unwrap();
        assert_eq!(history.item_name, "Winter's Bite");
        assert_eq!(history.unit, HistoryUnit::Divine);
        assert!((history.points.last().unwrap().value_chaos - 43_652_000.0 * 16.6).abs() < 1.0);
        assert_eq!(
            history.format_value(history.last_value().unwrap(), 16.6),
            "43.7Md"
        );
    }

    #[test]
    fn poe2_exchange_history_is_supported() {
        let value: Value = serde_json::from_str(POE2_EXCHANGE).unwrap();
        let history = parse_exchange_details(&value, "Chaos Orb", 16.6).unwrap();
        assert!(history.points.len() > 2);
        assert_eq!(history.unit, HistoryUnit::Chaos);
        assert_eq!(history.exchange.as_ref().unwrap().base, "Divine Orb");
        assert_eq!(history.exchange.as_ref().unwrap().quote, "Chaos Orb");
    }

    #[test]
    fn empty_or_single_point_history_is_rejected() {
        assert_eq!(
            parse_poe2_item_history(&Value::Array(vec![]), "x", None, 1, 1.0),
            Err(HistoryParseError::NoPoints)
        );
        let single = serde_json::json!([{"daysAgo": 0, "value": 1.0, "count": 1}]);
        assert_eq!(
            parse_poe2_item_history(&single, "x", None, 1_800_000_000_000, 1.0),
            Err(HistoryParseError::NoPoints)
        );
    }

    #[test]
    fn synthetic_history_is_deterministic_and_ends_at_the_current_price() {
        let request = request("Chaos Orb", "Currency", 1.0);
        let first = synthetic_history(&request);
        let second = synthetic_history(&request);
        assert_eq!(first, second);
        assert_eq!(first.points.len(), SYNTHETIC_DAYS);
        assert_eq!(first.last_value(), Some(394.0));
        assert_eq!(first.unit, HistoryUnit::Chaos);
        assert_eq!(
            first.format_exchange().as_deref(),
            Some("1 Divine Orb ⇄ 394 Chaos Orb")
        );
        assert!(first.volume.is_some());
    }

    #[test]
    fn synthetic_items_use_their_own_price_and_listings() {
        let history = synthetic_history(&request("Thunderstorm - 20/0", "Skill Gems", 8.0));
        assert_eq!(history.kind, HistoryKind::Item);
        assert_eq!(history.last_value(), Some(8.0));
        assert!(history.exchange.is_none());
        assert_eq!(history.volume.as_ref().unwrap().label, "Listings");
    }

    #[test]
    fn request_keys_include_the_game_and_league() {
        let mut left = request("Divine Orb", "Currency", 394.0);
        let right = left.clone();
        assert_eq!(left.cache_key(), right.cache_key());
        left.league = "Standard".to_owned();
        assert_ne!(left.cache_key(), right.cache_key());
    }
}
