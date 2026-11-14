//! Manual database compaction: keep totals forever, drop item detail for old snapshots.
//!
//! Detail policy (measured from the injected `now`):
//! * 0–7 days: every snapshot keeps its item rows;
//! * 7–30 days: the latest snapshot in each UTC hour keeps its item rows;
//! * older than 30 days: the latest snapshot in each UTC day keeps its item rows.
//!
//! Snapshot headers, `snapshots.total_chaos` and `snapshot_tabs.total_chaos` are never touched, so
//! Lifetime/30D/7D/1D totals and rates are unchanged. The first and last snapshot always keep their
//! item detail. `db compact` is dry-run unless `--apply` is passed.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::model::Timestamp;
use crate::store::{Store, StoreError};

pub const FULL_DETAIL_DAYS: i64 = 7;
pub const HOURLY_DETAIL_DAYS: i64 = 30;
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactionPlan {
    pub snapshots: usize,
    pub detail_keep: usize,
    pub detail_drop: usize,
    pub item_rows: usize,
    pub drop_ids: Vec<i64>,
    pub first: Option<Timestamp>,
    pub last: Option<Timestamp>,
}

/// Build the plan without touching the database.
pub fn plan(store: &Store, now: Timestamp) -> Result<CompactionPlan, StoreError> {
    let headers = store.snapshot_headers()?;
    if headers.is_empty() {
        return Ok(CompactionPlan::default());
    }
    let item_counts = store.item_counts()?;
    let first_id = headers.first().map(|header| header.id);
    let last_id = headers.last().map(|header| header.id);

    // Bucket key: (game, league, unit, bucket index) -> winning snapshot id.
    let mut hourly: BTreeMap<(String, String, i64), (Timestamp, i64)> = BTreeMap::new();
    let mut daily: BTreeMap<(String, String, i64), (Timestamp, i64)> = BTreeMap::new();
    let mut keep: HashSet<i64> = HashSet::new();

    for header in &headers {
        if Some(header.id) == first_id || Some(header.id) == last_id {
            keep.insert(header.id);
            continue;
        }
        let age = now.saturating_sub(header.taken_at);
        if age <= FULL_DETAIL_DAYS * DAY_MS {
            keep.insert(header.id);
        } else if age <= HOURLY_DETAIL_DAYS * DAY_MS {
            let bucket = header.taken_at.div_euclid(HOUR_MS);
            let entry = hourly
                .entry((
                    header.game.as_str().to_owned(),
                    header.league.clone(),
                    bucket,
                ))
                .or_insert((header.taken_at, header.id));
            if (header.taken_at, header.id) > *entry {
                *entry = (header.taken_at, header.id);
            }
        } else {
            let bucket = header.taken_at.div_euclid(DAY_MS);
            let entry = daily
                .entry((
                    header.game.as_str().to_owned(),
                    header.league.clone(),
                    bucket,
                ))
                .or_insert((header.taken_at, header.id));
            if (header.taken_at, header.id) > *entry {
                *entry = (header.taken_at, header.id);
            }
        }
    }
    keep.extend(hourly.values().map(|(_, id)| *id));
    keep.extend(daily.values().map(|(_, id)| *id));

    let mut drop_ids = Vec::new();
    let mut detail_keep = 0usize;
    let mut item_rows = 0usize;
    for header in &headers {
        let Some(count) = item_counts.get(&header.id).copied() else {
            continue;
        };
        if count == 0 {
            continue;
        }
        if keep.contains(&header.id) {
            detail_keep += 1;
        } else {
            drop_ids.push(header.id);
            item_rows += count;
        }
    }
    drop_ids.sort_unstable();

    Ok(CompactionPlan {
        snapshots: headers.len(),
        detail_keep,
        detail_drop: drop_ids.len(),
        item_rows,
        drop_ids,
        first: headers.first().map(|header| header.taken_at),
        last: headers.last().map(|header| header.taken_at),
    })
}

/// Delete the item rows named by the plan, in one transaction.
pub fn apply(store: &mut Store, plan: &CompactionPlan) -> Result<usize, StoreError> {
    store.delete_item_detail(&plan.drop_ids)
}

/// A backup path that does not overwrite an earlier backup.
pub fn backup_path(database: &std::path::Path, now: Timestamp) -> std::path::PathBuf {
    let stamp = crate::timefmt::format_utc(now).replace([' ', ':'], "-");
    let mut candidate = database.with_extension(format!("sqlite3.bak-{stamp}"));
    let mut suffix = 1;
    while candidate.exists() {
        candidate = database.with_extension(format!("sqlite3.bak-{stamp}-{suffix}"));
        suffix += 1;
    }
    candidate
}

/// The item ids that would be dropped, for tests and reporting.
pub fn dropped_ids(plan: &CompactionPlan) -> BTreeSet<i64> {
    plan.drop_ids.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::{Range, summarize};
    use crate::model::{Game, Snapshot, StashItem, StashTab};
    use tempfile::TempDir;

    const DAY: i64 = DAY_MS;
    const HOUR: i64 = HOUR_MS;

    fn item(name: &str, tab: &str, quantity: u64, price: f64) -> StashItem {
        StashItem {
            name: name.to_owned(),
            tab: tab.to_owned(),
            category: "Currency".to_owned(),
            quantity,
            unit_price_chaos: price,
            icon_url: None,
        }
    }

    fn snapshot(taken_at: Timestamp, item_count: u64) -> Snapshot {
        let items: Vec<StashItem> = (0..10)
            .map(|index| {
                item(
                    &format!("Item {index}"),
                    "Currency",
                    item_count,
                    (index + 1) as f64 * 10.0,
                )
            })
            .collect();
        Snapshot {
            id: None,
            taken_at,
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            divine_rate_chaos: 400.0,
            items,
            tabs: vec![StashTab {
                id: "currency".to_owned(),
                name: "Currency".to_owned(),
                colour: None,
                position: 0,
                item_count: 10,
                total_chaos: 60.0,
                stale: false,
                kind: None,
            }],
            partial: false,
        }
    }

    #[test]
    fn a_ninety_day_plan_keeps_totals_first_and_last() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("compact.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let now = 1_800_000_000_000;
        let start = now - 90 * DAY;
        let mut snapshots = Vec::new();
        let mut taken = start;
        while taken <= now - 4 * HOUR {
            snapshots.push(snapshot(taken, 1));
            taken += 4 * HOUR;
        }
        store.save_snapshots(&snapshots).unwrap();
        drop(store);
        let mut store = Store::open(&path).unwrap();

        let before_points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        let before: Vec<_> = [
            Range::Lifetime,
            Range::ThirtyDays,
            Range::SevenDays,
            Range::OneDay,
        ]
        .into_iter()
        .map(|range| summarize(&before_points, range, now))
        .collect();

        let plan = plan(&store, now).unwrap();
        assert!(plan.detail_drop > 0, "old detail must be dropped");
        assert!(!plan.drop_ids.contains(&1), "first detail must survive");
        let last_id = i64::try_from(snapshots.len()).unwrap();
        assert!(
            !plan.drop_ids.contains(&last_id),
            "last detail must survive"
        );

        let before_size = std::fs::metadata(&path).unwrap().len();
        let before_pages = store.page_stats().unwrap();
        let deleted = apply(&mut store, &plan).unwrap();
        let after_delete_pages = store.page_stats().unwrap();
        store.vacuum().unwrap();
        let after_pages = store.page_stats().unwrap();
        let after_size = std::fs::metadata(&path).unwrap().len();
        println!(
            "compact 90d: item rows deleted {deleted}, DB {} -> {} bytes, pages {:?} -> {:?} -> {:?}, detail keep {} / drop {}",
            before_size,
            after_size,
            before_pages,
            after_delete_pages,
            after_pages,
            plan.detail_keep,
            plan.detail_drop
        );

        let after_points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(before_points.len(), after_points.len(), "headers stay");
        let after: Vec<_> = [
            Range::Lifetime,
            Range::ThirtyDays,
            Range::SevenDays,
            Range::OneDay,
        ]
        .into_iter()
        .map(|range| summarize(&after_points, range, now))
        .collect();
        for (before, after) in before.iter().zip(&after) {
            assert_eq!(before, after, "range results must be unchanged");
        }

        let first = store.load_snapshot(1).unwrap().unwrap();
        let last = store.load_snapshot(last_id).unwrap().unwrap();
        assert_eq!(first.items.len(), 10, "first snapshot detail survives");
        assert_eq!(last.items.len(), 10, "last snapshot detail survives");
        let dropped = plan.drop_ids[0];
        let compacted = store.load_snapshot(dropped).unwrap().unwrap();
        assert!(compacted.items.is_empty(), "old item detail was dropped");
        assert_eq!(compacted.tabs.len(), 1, "per-tab totals stay");
    }

    #[test]
    fn a_dry_run_plan_does_not_modify_the_database() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("dry.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let now = 1_800_000_000_000;
        store.save_snapshot(&snapshot(now - 40 * DAY, 2)).unwrap();
        store.save_snapshot(&snapshot(now - DAY, 2)).unwrap();
        let plan = plan(&store, now).unwrap();
        assert_eq!(plan.detail_drop, 0, "first and last always keep detail");
        assert_eq!(store.item_counts().unwrap().values().sum::<usize>(), 20);
    }
}
