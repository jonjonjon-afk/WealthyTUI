//! `--demo-history`: backfill a deterministic mock timeline so every chart and range can be seen
//! immediately. The data is synthetic and lives only in the `mock` database (see `paths`).
//!
//! Timestamps are aligned to the 30-minute step, so re-running the same demo within a slot replaces
//! the same rows instead of piling up near-duplicates.

use crate::clock::FakeClock;
use crate::model::{Snapshot, StashItem, Timestamp};
use crate::providers::{LoadRequest, MockProvider, PriceProvider, ProviderError, StashProvider};
use crate::store::{Store, StoreError};

/// One snapshot every 30 minutes.
pub const DEMO_STEP_MS: i64 = 1_800_000;
const DAY_MS: i64 = 86_400_000;

#[derive(Debug, thiserror::Error)]
pub enum BackfillError {
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Snap a timestamp down to the demo step, making repeated runs idempotent.
pub fn align(now: Timestamp) -> Timestamp {
    now - now.rem_euclid(DEMO_STEP_MS)
}

/// Write snapshots from `now - days` to `now` inclusive, every [`DEMO_STEP_MS`].
///
/// Historical snapshots are scaled from 65 % to 100 % of today's quantities and 90 % to 100 % of
/// today's prices, with a few deterministic "drops", so the 30-day chart shows growth. Re-running
/// is safe: snapshots at the same timestamp replace each other.
pub fn backfill(
    store: &mut Store,
    provider: &MockProvider,
    request: &LoadRequest,
    now: Timestamp,
    days: u32,
) -> Result<usize, BackfillError> {
    if days == 0 {
        return Ok(0);
    }
    let end = align(now);
    let start = end - i64::from(days) * DAY_MS;
    let span = (end - start).max(1);
    let mut snapshots = Vec::new();
    let mut taken_at = start;
    while taken_at <= end {
        let progress = (taken_at - start) as f64 / span as f64;
        let clock = FakeClock::new(taken_at);
        let mut stash = provider.load_stash(request, &clock)?;
        apply_demo_shape(&mut stash.items, progress, taken_at, start, end);
        let prices = provider.load_prices(request)?;
        snapshots.push(Snapshot {
            id: None,
            taken_at,
            game: request.game,
            league: request.league().to_owned(),
            divine_rate_chaos: prices.chaos_per_divine,
            items: stash.items,
            tabs: stash.tabs,
            partial: false,
        });
        taken_at += DEMO_STEP_MS;
    }
    store.save_snapshots(&snapshots)?;
    Ok(snapshots.len())
}

/// Scale quantities/prices along the window and add a handful of deterministic drops.
fn apply_demo_shape(items: &mut [StashItem], progress: f64, taken_at: i64, start: i64, end: i64) {
    let quantity_factor = 0.65 + 0.35 * progress;
    let price_factor = 0.90 + 0.10 * progress;
    let day = (taken_at - start).div_euclid(DAY_MS);
    for (index, item) in items.iter_mut().enumerate() {
        let base = (item.quantity as f64 * quantity_factor).round().max(1.0);
        let mut quantity = base;
        // A few deterministic drops, never on the final snapshot so `now` matches the provider.
        if taken_at < end && day % 7 == 3 && (index + day as usize).is_multiple_of(9) {
            quantity += (base * 0.08).max(1.0).round();
        }
        item.quantity = quantity as u64;
        // The divine and the chaos orb are units, not drifting goods: keep their prices fixed.
        if item.name != "Divine Orb" && item.name != "Chaos Orb" {
            item.unit_price_chaos *= price_factor;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Game;
    use tempfile::TempDir;

    fn store() -> (TempDir, Store) {
        let dir = TempDir::new().expect("tempdir");
        let store = Store::open(&dir.path().join("demo.sqlite3")).expect("open");
        (dir, store)
    }

    #[test]
    fn timestamps_are_aligned_to_the_step() {
        assert_eq!(align(1_800_000_000_123), 1_800_000_000_000);
        assert_eq!(align(1_800_000_000_000), 1_800_000_000_000);
        assert_eq!(DEMO_STEP_MS, 1_800_000);
    }

    #[test]
    fn backfill_writes_one_snapshot_every_thirty_minutes() {
        let (_dir, mut store) = store();
        let now = 1_800_000_000_000;
        let end = align(now);
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1337,
            tabs: None,
        };
        let count = backfill(&mut store, &MockProvider::new(1337), &request, now, 1).unwrap();

        assert_eq!(
            count, 49,
            "1 day at 30-minute steps is 48 intervals + the endpoint"
        );
        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(points.len(), 49);
        assert_eq!(points.first().unwrap().taken_at, end - DAY_MS);
        assert_eq!(points.last().unwrap().taken_at, end);
        assert!(
            points
                .windows(2)
                .all(|pair| pair[1].taken_at - pair[0].taken_at == DEMO_STEP_MS)
        );
    }

    #[test]
    fn backfill_is_idempotent() {
        let (_dir, mut store) = store();
        let now = 1_800_000_000_000;
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 5,
            tabs: None,
        };
        let provider = MockProvider::new(5);
        backfill(&mut store, &provider, &request, now, 1).unwrap();
        backfill(&mut store, &provider, &request, now, 1).unwrap();
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
            49
        );
    }

    #[test]
    fn the_divine_orb_always_equals_the_snapshot_rate() {
        let (_dir, mut store) = store();
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1337,
            tabs: None,
        };
        backfill(
            &mut store,
            &MockProvider::new(1337),
            &request,
            1_800_000_000_000,
            1,
        )
        .unwrap();
        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        for point in [points.first().unwrap(), points.last().unwrap()] {
            let snapshot = store.load_snapshot(point.id).unwrap().unwrap();
            let divine = snapshot
                .items
                .iter()
                .find(|item| item.name == "Divine Orb")
                .expect("divine orb");
            assert_eq!(divine.unit_price_chaos, snapshot.divine_rate_chaos);
        }
    }

    #[test]
    fn backfill_produces_growth_over_the_window() {
        let (_dir, mut store) = store();
        let now = 1_800_000_000_000;
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1337,
            tabs: None,
        };
        backfill(&mut store, &MockProvider::new(1337), &request, now, 30).unwrap();
        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        let first = points.first().unwrap().total_chaos;
        let last = points.last().unwrap().total_chaos;
        assert!(last > first, "30-day demo should grow: {first} -> {last}");
        // And the last snapshot uses the unscaled provider quantities.
        let clock = FakeClock::new(align(now));
        let provider_total: f64 = MockProvider::new(1337)
            .load_stash(&request, &clock)
            .unwrap()
            .items
            .iter()
            .map(|item| item.total_chaos())
            .sum();
        assert!((provider_total - last).abs() / last < 0.001);
    }
}
