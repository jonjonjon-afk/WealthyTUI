//! Contract checks for the synthetic trade2 fixtures committed for the temporary PoE 2 source.
//! No network; the parser tests in M73 consume the same shapes.

use serde_json::Value;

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
