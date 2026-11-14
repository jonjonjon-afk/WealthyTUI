//! `wealthytui db compact` is dry-run by default and backs up before applying.

use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use wealthytui::model::{Game, Snapshot, StashItem, StashTab, Timestamp};
use wealthytui::store::Store;
use wealthytui::{Clock, SystemClock};

const DAY: i64 = 86_400_000;

fn item(name: &str, price: f64) -> StashItem {
    StashItem {
        name: name.to_owned(),
        tab: "Currency".to_owned(),
        category: "Currency".to_owned(),
        quantity: 1,
        unit_price_chaos: price,
        icon_url: None,
    }
}

fn snapshot(taken_at: Timestamp) -> Snapshot {
    Snapshot {
        id: None,
        taken_at,
        game: Game::Poe2,
        league: "Forbidden Rites".to_owned(),
        divine_rate_chaos: 400.0,
        items: vec![item("Divine Orb", 400.0), item("Chaos Orb", 1.0)],
        tabs: vec![StashTab {
            id: "currency".to_owned(),
            name: "Currency".to_owned(),
            colour: None,
            position: 0,
            item_count: 2,
            total_chaos: 401.0,
            stale: false,
            kind: None,
        }],
        partial: false,
    }
}

fn seed(path: &Path) -> Timestamp {
    let now = SystemClock.now();
    // Anchor the two 40-day-old snapshots to the same UTC day, so the daily bucket always keeps
    // exactly one of them regardless of the current time of day.
    let day_start = now - now.rem_euclid(DAY);
    let mut store = Store::open(path).unwrap();
    store
        .save_snapshots(&[
            snapshot(now - 45 * DAY),
            snapshot(day_start - 40 * DAY + 3_600_000),
            snapshot(day_start - 40 * DAY + 7_200_000),
            snapshot(now - DAY),
            snapshot(now - 3_600_000),
        ])
        .unwrap();
    now
}

fn binary(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_wealthytui"))
        .args(args)
        .output()
        .expect("run binary")
}

#[test]
fn db_compact_is_dry_run_then_backs_up_and_drops_only_old_detail() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("compact.sqlite3");
    seed(&db);
    let db_text = db.to_string_lossy().into_owned();

    let before_counts = Store::open(&db).unwrap().item_counts().unwrap();
    let before_rows: usize = before_counts.values().sum();

    let dry = binary(&["--db", &db_text, "db", "compact"]);
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_out = String::from_utf8_lossy(&dry.stdout);
    assert!(dry_out.contains("dry run: pass --apply"), "{dry_out}");
    assert!(
        dry_out.contains("drop 1 snapshots (2 item rows)"),
        "{dry_out}"
    );
    assert_eq!(
        Store::open(&db).unwrap().item_counts().unwrap(),
        before_counts,
        "dry run must not modify rows"
    );

    let apply = binary(&["--db", &db_text, "db", "compact", "--apply"]);
    assert!(
        apply.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&apply.stderr)
    );
    let apply_out = String::from_utf8_lossy(&apply.stdout);
    assert!(apply_out.contains("backup: "), "{apply_out}");
    assert!(apply_out.contains("deleted_item_rows: 2"), "{apply_out}");
    assert!(apply_out.contains("compacted"), "{apply_out}");
    let after_rows: usize = Store::open(&db)
        .unwrap()
        .item_counts()
        .unwrap()
        .values()
        .sum();
    assert_eq!(after_rows + 2, before_rows);

    let backups: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
        .collect();
    assert_eq!(backups.len(), 1, "exactly one backup");

    let store = Store::open(&db).unwrap();
    let headers = store.snapshot_headers().unwrap();
    let first = store
        .load_snapshot(headers.first().unwrap().id)
        .unwrap()
        .unwrap();
    let last = store
        .load_snapshot(headers.last().unwrap().id)
        .unwrap()
        .unwrap();
    assert_eq!(first.items.len(), 2);
    assert_eq!(last.items.len(), 2);
    assert_eq!(last.tabs.len(), 1, "per-tab totals survive");
}
