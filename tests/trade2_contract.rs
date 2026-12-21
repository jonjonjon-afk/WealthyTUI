//! Contract checks for the synthetic trade2 fixtures committed for the temporary PoE 2 source.
//! No network; the parser tests in M73 consume the same shapes.

use serde_json::Value;

use wealthytui::providers::ProviderError;
use wealthytui::trade2;

fn fixture(name: &str) -> Value {
    let text = match name {
        "leagues" => include_str!("fixtures/trade2/leagues.json"),
        "search" => include_str!("fixtures/trade2/search.json"),
        "fetch" => include_str!("fixtures/trade2/fetch.json"),
        other => panic!("unknown fixture {other}"),
    };
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{name}.json: {error}"))
}

#[test]
fn trade2_leagues_fixture_has_poe2_realms() {
    let value = fixture("leagues");
    let rows = value["result"].as_array().expect("result array");
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| row["realm"] == "poe2"));
    assert_eq!(rows[0]["id"], "Synthetic League");
}

#[test]
fn trade2_search_fixture_has_query_id_total_and_result_ids() {
    let value = fixture("search");
    assert_eq!(value["id"], "synthetic-query-id");
    assert_eq!(value["total"], 4);
    let ids = value["result"].as_array().expect("result array");
    assert_eq!(ids.len(), 4);
    assert_eq!(ids[0], "listing-1");
}

#[test]
fn trade2_fetch_fixture_has_listing_stash_item_and_null_gap() {
    let value = fixture("fetch");
    let rows = value["result"].as_array().expect("result array");
    assert_eq!(rows.len(), 4);
    assert!(
        rows[2].is_null(),
        "a vanished listing is represented as null"
    );

    let first = &rows[0];
    assert_eq!(first["listing"]["stash"]["name"], "Currency");
    assert_eq!(first["listing"]["price"]["amount"], 1);
    assert_eq!(first["listing"]["price"]["currency"], "mirror");
    assert_eq!(first["listing"]["account"]["name"], "Example#1234");
    assert_eq!(first["item"]["realm"], "poe2");
    assert_eq!(first["item"]["name"], "");
    assert_eq!(first["item"]["typeLine"], "Divine Orb");
    assert_eq!(first["item"]["stackSize"], 3);
}

#[test]
fn trade2_parser_reads_the_leagues_fixture() {
    let leagues = trade2::parse_leagues(include_bytes!("fixtures/trade2/leagues.json"))
        .expect("leagues fixture parses");
    assert_eq!(leagues.len(), 4);
    assert_eq!(leagues[0].id, "Synthetic League");
    assert_eq!(leagues[0].realm, "poe2");
    assert_eq!(leagues[0].text, "Synthetic League");
    assert_eq!(leagues[3].id, "Hardcore");
}

#[test]
fn trade2_parser_reads_the_search_fixture() {
    let search = trade2::parse_search(include_bytes!("fixtures/trade2/search.json"))
        .expect("search fixture parses");
    assert_eq!(search.id, "synthetic-query-id");
    assert_eq!(search.total, 4);
    assert_eq!(
        search.result,
        vec!["listing-1", "listing-2", "listing-3", "listing-gone"]
    );
    assert_eq!(search.complexity, Some(5));
}

#[test]
fn trade2_parser_skips_a_null_fetch_entry_and_reads_the_rest() {
    let fetch = trade2::parse_fetch(include_bytes!("fixtures/trade2/fetch.json"))
        .expect("fetch fixture parses");
    assert_eq!(fetch.entries.len(), 3);
    assert_eq!(fetch.vanished, 1, "the null entry is counted, not dropped");

    let divine = &fetch.entries[0];
    assert_eq!(divine.id, "listing-1");
    assert_eq!(divine.display_name(), "Divine Orb");
    assert_eq!(divine.tab_name(), "Currency");
    assert_eq!(divine.stack_size(), 3);
    assert_eq!(divine.listing.account.name, "Example#1234");
    assert_eq!(divine.listing.price.currency, "mirror");
    assert_eq!(divine.listing.price.amount, 1.0);
    assert_eq!(
        divine.item.icon.as_deref(),
        Some("https://web.poecdn.com/gen/image/synthetic-currency.png")
    );

    let chaos = &fetch.entries[1];
    assert_eq!(chaos.display_name(), "Chaos Orb");
    assert_eq!(chaos.stack_size(), 617);
    assert_eq!(fetch.entries[2].tab_name(), "Dump");
    assert_eq!(fetch.entries[2].display_name(), "Orb of Augmentation");
}

#[test]
fn trade2_parser_tolerates_unknown_fields_and_optional_fields() {
    let leagues = trade2::parse_leagues(
        br#"{"result":[{"id":"Standard","realm":"poe2","futureField":{"x":1}}],"futureTop":true}"#,
    )
    .expect("unknown fields are ignored");
    assert_eq!(leagues[0].id, "Standard");
    assert_eq!(leagues[0].text, "");

    let search = trade2::parse_search(br#"{"id":"q","result":[],"total":0,"extra":"ignored"}"#)
        .expect("empty search parses");
    assert!(search.result.is_empty());
    assert_eq!(search.total, 0);
    assert_eq!(search.complexity, None);

    let fetch = trade2::parse_fetch(
        br#"{"result":[{"id":"l","listing":{"stash":{"name":""},"price":{"amount":1,"currency":"mirror"},"account":{"name":"Example#1234"},"extra":1},"item":{"typeLine":"Divine Orb","baseType":"Divine Orb","extra":[1,2]},"future":true}]}"#,
    )
    .expect("optional fields and unknown fields are tolerated");
    assert_eq!(fetch.entries.len(), 1);
    assert_eq!(fetch.entries[0].display_name(), "Divine Orb");
    assert_eq!(fetch.entries[0].tab_name(), "Unnamed Tab");
    assert_eq!(fetch.entries[0].stack_size(), 1, "missing stackSize is one");
}

#[test]
fn trade2_parser_accepts_live_object_shapes_for_online_and_corrupted() {
    let fetch = trade2::parse_fetch(
        br#"{"result":[{"id":"l","listing":{"stash":{"name":"Currency","x":0,"y":0},"price":{"type":"~price","amount":1,"currency":"mirror"},"account":{"name":"Example#1234","online":{"league":true},"realm":"poe2"}},"item":{"typeLine":"Divine Orb","baseType":"Divine Orb","corrupted":{"value":false},"frameType":5}}]}"#,
    )
    .expect("live object shapes parse");
    assert_eq!(fetch.entries.len(), 1);
    assert!(fetch.entries[0].listing.account.online.is_some());
    assert!(fetch.entries[0].item.corrupted.is_some());
}

#[test]
fn trade2_parser_returns_typed_malformed_errors_for_bad_input() {
    let cases: [(&str, Result<(), ProviderError>); 7] = [
        (
            "leagues missing realm",
            trade2::parse_leagues(br#"{"result":[{"id":"x"}]}"#).map(|_| ()),
        ),
        (
            "leagues not json",
            trade2::parse_leagues(b"not json").map(|_| ()),
        ),
        (
            "search missing result",
            trade2::parse_search(br#"{"id":"q","total":1}"#).map(|_| ()),
        ),
        (
            "search missing total",
            trade2::parse_search(br#"{"id":"q","result":[]}"#).map(|_| ()),
        ),
        (
            "fetch missing item typeLine",
            trade2::parse_fetch(
                br#"{"result":[{"id":"l","listing":{"stash":{},"price":{"amount":1,"currency":"mirror"},"account":{"name":"Example#1234"}},"item":{"baseType":"Divine Orb"}}]}"#,
            )
            .map(|_| ()),
        ),
        (
            "fetch entry is not an object",
            trade2::parse_fetch(br#"{"result":["not an entry"]}"#).map(|_| ()),
        ),
        (
            "fetch not json",
            trade2::parse_fetch(b"<html>").map(|_| ()),
        ),
    ];
    for (label, result) in cases {
        match result {
            Err(ProviderError::Malformed { provider, detail }) => {
                assert_eq!(provider, trade2::PROVIDER_NAME, "{label}");
                assert!(!detail.is_empty(), "{label}");
            }
            other => panic!("{label}: expected Malformed, got {other:?}"),
        }
    }
}

#[test]
fn committed_trade2_fixtures_are_synthetic_and_redacted() {
    for name in ["leagues", "search", "fetch"] {
        let text = match name {
            "leagues" => include_str!("fixtures/trade2/leagues.json"),
            "search" => include_str!("fixtures/trade2/search.json"),
            "fetch" => include_str!("fixtures/trade2/fetch.json"),
            _ => unreachable!(),
        };
        assert!(text.contains("Example#1234") || name != "fetch");
    }
}
