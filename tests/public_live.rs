//! Live smoke for the temporary public PoE 2 trade2 source.
//!
//! Run only with `WEALTHYTUI_LIVE_SMOKE=1` plus `WEALTHYTUI_PUBLIC_ACCOUNT`,
//! `WEALTHYTUI_PUBLIC_LEAGUE` and `WEALTHYTUI_PUBLIC_MARKER`. The account handle is read from the
//! environment and never printed, written to a fixture or committed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use wealthytui::SystemClock;
use wealthytui::model::Game;
use wealthytui::providers::{
    LoadRequest, PublicClient, PublicConfig, PublicListingSource, PublicProvider, StashProvider,
};
use wealthytui::trade2::{
    FetchEntry, LeagueEntry, Marker, ParsedFetch, SearchFacets, SearchResult,
};

struct RecordingSource {
    inner: PublicClient,
    searches: Mutex<Vec<SearchResult>>,
    fetch_batch_sizes: Mutex<Vec<usize>>,
    fetched: Mutex<ParsedFetch>,
}

impl PublicListingSource for RecordingSource {
    fn search(
        &self,
        league: &str,
        account: &str,
        marker: &Marker,
        facets: &SearchFacets,
    ) -> Result<SearchResult, wealthytui::providers::ProviderError> {
        let result =
            PublicClient::search_with_facets(&self.inner, league, account, marker, facets)?;
        self.searches
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(result.clone());
        Ok(result)
    }

    fn fetch(
        &self,
        query_id: &str,
        ids: &[String],
    ) -> Result<ParsedFetch, wealthytui::providers::ProviderError> {
        {
            let mut sizes = self
                .fetch_batch_sizes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for batch in wealthytui::trade2::batch_ids(ids) {
                sizes.push(batch.len());
            }
        }
        let parsed = PublicClient::fetch(&self.inner, query_id, ids)?;
        let mut combined = self
            .fetched
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        combined.entries.extend(parsed.entries.clone());
        combined.vanished += parsed.vanished;
        Ok(parsed)
    }

    fn leagues(&self) -> Result<Vec<LeagueEntry>, wealthytui::providers::ProviderError> {
        PublicClient::leagues(&self.inner)
    }
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn marker_matches(entry: &FetchEntry, marker: &Marker) -> bool {
    entry.listing.price.currency == marker.currency
        && (entry.listing.price.amount - marker.amount).abs() <= 1e-9 * marker.amount.abs().max(1.0)
}

#[test]
#[ignore = "real trade2 network; run with make live-smoke and WEALTHYTUI_PUBLIC_* env vars"]
fn live_public_scan_matches_trade_listings_and_obeys_rate_limits() {
    if std::env::var("WEALTHYTUI_LIVE_SMOKE").ok().as_deref() != Some("1") {
        eprintln!("blocked: WEALTHYTUI_LIVE_SMOKE=1 is not set");
        return;
    }
    let Some(account) = env_value("WEALTHYTUI_PUBLIC_ACCOUNT") else {
        eprintln!("blocked: WEALTHYTUI_PUBLIC_ACCOUNT is not set");
        return;
    };
    let Some(league) = env_value("WEALTHYTUI_PUBLIC_LEAGUE") else {
        eprintln!("blocked: WEALTHYTUI_PUBLIC_LEAGUE is not set");
        return;
    };
    let Some(marker_text) = env_value("WEALTHYTUI_PUBLIC_MARKER") else {
        eprintln!("blocked: WEALTHYTUI_PUBLIC_MARKER is not set");
        return;
    };
    let Some(marker) = Marker::parse(&marker_text) else {
        panic!("WEALTHYTUI_PUBLIC_MARKER must be amount:currency, e.g. 1:mirror");
    };
    assert!(
        wealthytui::providers::public::valid_account_handle(&account),
        "WEALTHYTUI_PUBLIC_ACCOUNT must be a Name#1234 handle"
    );

    let config = PublicConfig::default()
        .with_account(account.clone())
        .with_marker(marker.clone());
    let client = PublicClient::new(config.clone()).expect("live public client");
    let recording = Arc::new(RecordingSource {
        inner: client,
        searches: Mutex::new(Vec::new()),
        fetch_batch_sizes: Mutex::new(Vec::new()),
        fetched: Mutex::new(ParsedFetch::default()),
    });
    let source: Arc<dyn PublicListingSource> = recording.clone();
    let provider = PublicProvider::with_source(config, source);
    let request = LoadRequest {
        game: Game::Poe2,
        league: Some(league.clone()),
        seed: 1,
        tabs: None,
    };
    let data = provider
        .load_stash(&request, &SystemClock)
        .expect("live public scan");
    let warning = provider.warning();
    assert!(!data.items.is_empty(), "live scan returned no item rows");
    assert!(!data.tabs.is_empty(), "live scan returned no tabs");

    let searches = recording
        .searches
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let root = searches.first().expect("at least the root search");
    assert!(root.total > 0, "no public listings for account/marker");
    let max_search_result_len = searches
        .iter()
        .map(|result| result.result.len())
        .max()
        .unwrap_or(0);
    assert!(
        max_search_result_len <= 100,
        "search result exceeded the 100 cap: {max_search_result_len}"
    );
    assert!(
        searches.iter().map(|result| result.total).sum::<u64>() >= root.total,
        "split leaves must cover the root listing total"
    );

    let fetch_batch_sizes = recording
        .fetch_batch_sizes
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert!(fetch_batch_sizes.iter().all(|size| *size <= 10));
    let max_fetch_batch = fetch_batch_sizes.iter().copied().max().unwrap_or(0);
    let total_requested: usize = fetch_batch_sizes.iter().sum();
    assert_eq!(
        total_requested as u64, root.total,
        "every root listing id was fetched exactly once"
    );

    let fetched = recording
        .fetched
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert_eq!(fetched.entries.len() + fetched.vanished, total_requested);
    let mut expected: BTreeMap<(String, String), u64> = BTreeMap::new();
    for entry in &fetched.entries {
        assert_eq!(entry.listing.account.name, account);
        assert!(
            marker_matches(entry, &marker),
            "fetched a listing with a different marker"
        );
        let key = (entry.tab_name().to_owned(), entry.display_name().to_owned());
        *expected.entry(key).or_default() += entry.stack_size();
    }
    let actual: BTreeMap<(String, String), u64> = data
        .items
        .iter()
        .map(|item| ((item.tab.clone(), item.name.clone()), item.quantity))
        .collect();
    assert_eq!(
        actual, expected,
        "rows and quantities match fetched listings"
    );
    let site_tabs: BTreeSet<String> = expected.keys().map(|(tab, _)| tab.clone()).collect();
    let provider_tabs: BTreeSet<String> = data.tabs.iter().map(|tab| tab.name.clone()).collect();
    assert_eq!(provider_tabs, site_tabs, "tab names match trade listings");

    let search_rules = recording.inner.search_rate_limits();
    let fetch_rules = recording.inner.fetch_rate_limits();
    assert!(
        !search_rules.is_empty(),
        "search X-Rate-Limit headers were not observed"
    );
    assert!(
        !fetch_rules.is_empty(),
        "fetch X-Rate-Limit headers were not observed"
    );
    assert!(searches.iter().all(|result| !result.id.is_empty()));

    println!(
        "live public ok: root_listings={} fetched_ids={} vanished={} rows={} tabs={} quantity_sum={} max_search_result_len={} max_fetch_batch={} searches={} search_rule_windows={} fetch_rule_windows={} warning_present={}",
        root.total,
        total_requested,
        fetched.vanished,
        data.items.len(),
        data.tabs.len(),
        data.items.iter().map(|item| item.quantity).sum::<u64>(),
        max_search_result_len,
        max_fetch_batch,
        searches.len(),
        search_rules.len(),
        fetch_rules.len(),
        warning.is_some()
    );
}
