//! SQLite storage. One database per `--source` (see `paths`), versioned migrations, snapshots
//! stored with their own divine rate and with every item's quantity and unit price so the later
//! "at constant prices" figure is possible without re-fetching anything.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::model::{
    Game, PriceHistoryRef, Snapshot, SnapshotPoint, StashItem, StashTab, Timestamp,
};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("could not create database directory {path}: {source}")]
    CreateDir {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("at most {max} stash tabs can be tracked (requested {requested})")]
    TooManyTrackedTabs { requested: usize, max: usize },
    #[error("could not read stored price-history metadata: {0}")]
    HistoryRef(String),
}

/// A named regex the user saved from the `[Regex]` popup. Lists are scoped by game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRegex {
    pub id: i64,
    pub game: Game,
    pub name: String,
    pub regex: String,
    pub created_at: Timestamp,
}

/// Quantity-based hourly gains, keyed by the end snapshot's timestamp.
///
/// Each value is the chaos value of the item quantities gained since the previous snapshot, priced
/// with **that snapshot's** stored item prices. Unchanged holdings therefore contribute `0` even
/// when the market price moves between the two snapshots, and the column never changes when prices
/// are updated later.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HourlyGains {
    pub all: BTreeMap<Timestamp, f64>,
    pub by_tab: BTreeMap<String, BTreeMap<Timestamp, f64>>,
}

/// `(quantity, unit price in chaos)` for one item keyed by `(name, tab)`.
type SnapshotItemMap = BTreeMap<(String, String), (f64, f64)>;
/// One snapshot while computing gains: `(taken_at, total_chaos, items, baseline tabs)`.
type GainSnapshot = (Timestamp, f64, SnapshotItemMap, BTreeSet<String>);

/// Add one interval's quantity-based gain, freezing the prices at the interval's end snapshot.
fn add_gain(gains: &mut HourlyGains, previous: &GainSnapshot, current: &GainSnapshot) {
    if current.0 - previous.0 < crate::aggregate::MIN_RATE_SPAN_MS {
        return;
    }
    // Compacted snapshots may have no item rows. Fall back to the stored totals for that old
    // interval whenever either side's item detail is missing.
    let previous_has_detail = !previous.2.is_empty() || previous.1.abs() <= f64::EPSILON;
    let current_has_detail = !current.2.is_empty() || current.1.abs() <= f64::EPSILON;
    if !previous_has_detail || !current_has_detail {
        gains.all.insert(current.0, current.1 - previous.1);
        return;
    }
    let mut total = 0.0;
    let mut by_tab: BTreeMap<String, f64> = BTreeMap::new();
    let mut keys: BTreeSet<&(String, String)> = BTreeSet::new();
    keys.extend(previous.2.keys());
    keys.extend(current.2.keys());
    for key in keys {
        // A tab seen for the first time is a baseline: its holdings are not a gain.
        if current.3.contains(&key.1) {
            continue;
        }
        let (previous_qty, previous_price) = previous.2.get(key).copied().unwrap_or((0.0, 0.0));
        let (current_qty, current_price) =
            current.2.get(key).copied().unwrap_or((0.0, previous_price));
        let delta = current_qty - previous_qty;
        if delta.abs() <= f64::EPSILON {
            continue;
        }
        // A gained item uses the end snapshot's price. A lost item is valued at the price it had
        // in the previous snapshot, so a price move does not create a fake gain or loss.
        let price = if current_qty > 0.0 && current_price > 0.0 {
            current_price
        } else {
            previous_price
        };
        let value = delta * price;
        total += value;
        *by_tab.entry(key.1.clone()).or_default() += value;
    }
    gains.all.insert(current.0, total);
    for (tab, value) in by_tab {
        gains
            .by_tab
            .entry(tab)
            .or_default()
            .insert(current.0, value);
    }
}

impl HourlyGains {
    /// The gain for one interval. `None` means the interval was not computed (too short or absent).
    pub fn get(&self, tab: Option<&str>, taken_at: Timestamp) -> Option<f64> {
        if !self.all.contains_key(&taken_at) {
            return None;
        }
        match tab {
            Some(tab) => Some(
                self.by_tab
                    .get(tab)
                    .and_then(|points| points.get(&taken_at))
                    .copied()
                    .unwrap_or(0.0),
            ),
            None => Some(self.all[&taken_at]),
        }
    }
}

/// A snapshot header without item detail, used by compaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub id: i64,
    pub taken_at: Timestamp,
    pub game: Game,
    pub league: String,
}

/// Migration steps, applied in order and recorded in `PRAGMA user_version`.
///
/// Never edit an existing step; append a new one.
const MIGRATIONS: &[&str] = &[
    // v1 — snapshots, items, tabs.
    r#"
    CREATE TABLE snapshots (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        taken_at INTEGER NOT NULL,
        game TEXT NOT NULL,
        league TEXT NOT NULL,
        divine_rate_chaos REAL NOT NULL,
        UNIQUE(taken_at, game, league)
    );

    CREATE TABLE snapshot_items (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        snapshot_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        tab TEXT NOT NULL,
        category TEXT NOT NULL,
        quantity INTEGER NOT NULL,
        unit_price_chaos REAL NOT NULL,
        icon_url TEXT
    );

    CREATE TABLE snapshot_tabs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        snapshot_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
        tab_id TEXT NOT NULL,
        name TEXT NOT NULL,
        colour TEXT,
        position INTEGER NOT NULL,
        item_count INTEGER NOT NULL
    );

    CREATE INDEX idx_snapshots_lookup ON snapshots(game, league, taken_at);
    CREATE INDEX idx_snapshot_items_snapshot ON snapshot_items(snapshot_id);
    CREATE INDEX idx_snapshot_tabs_snapshot ON snapshot_tabs(snapshot_id);
    "#,
    // v2 — precomputed totals so range/chart queries never SUM over snapshot_items.
    r#"
    ALTER TABLE snapshots ADD COLUMN total_chaos REAL NOT NULL DEFAULT 0;
    ALTER TABLE snapshot_tabs ADD COLUMN total_chaos REAL NOT NULL DEFAULT 0;

    UPDATE snapshots
    SET total_chaos = COALESCE((
        SELECT SUM(quantity * unit_price_chaos) FROM snapshot_items
        WHERE snapshot_items.snapshot_id = snapshots.id
    ), 0);

    UPDATE snapshot_tabs
    SET total_chaos = COALESCE((
        SELECT SUM(quantity * unit_price_chaos) FROM snapshot_items
        WHERE snapshot_items.snapshot_id = snapshot_tabs.snapshot_id
          AND snapshot_items.tab = snapshot_tabs.name
    ), 0);
    "#,
    // v3 — partial snapshots and stale carried-forward tabs.
    r#"
    ALTER TABLE snapshots ADD COLUMN partial INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE snapshot_tabs ADD COLUMN stale INTEGER NOT NULL DEFAULT 0;
    "#,
    // v4 — local app settings (for example the sync price threshold).
    r#"
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    "#,
    // v5 — stash tabs the user tracks for syncs, per game and league.
    r#"
    CREATE TABLE tracked_tabs (
        game TEXT NOT NULL,
        league TEXT NOT NULL,
        tab_id TEXT NOT NULL,
        name TEXT NOT NULL,
        position INTEGER NOT NULL,
        PRIMARY KEY (game, league, tab_id)
    );
    CREATE INDEX idx_tracked_tabs_lookup ON tracked_tabs(game, league, position);
    "#,
    // v6 — remember the provider tab type, so the tracker can show it before the next sync.
    r#"
    ALTER TABLE tracked_tabs ADD COLUMN kind TEXT;
    "#,
    // v7 — the same hint on stored snapshots (the tracker is built from the loaded snapshot).
    r#"
    ALTER TABLE snapshot_tabs ADD COLUMN kind TEXT;
    "#,
    // v8 — where poe.ninja keeps each priced item's history, so the popup still works after a
    // restart without re-reading every overview.
    r#"
    CREATE TABLE price_history_refs (
        game TEXT NOT NULL,
        league TEXT NOT NULL,
        name TEXT NOT NULL,
        market TEXT NOT NULL,
        icon_url TEXT,
        PRIMARY KEY (game, league, name)
    );
    "#,
    // v9 — named regexes saved from the regex popup, separate per game.
    r#"
    CREATE TABLE saved_regexes (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        game TEXT NOT NULL,
        name TEXT NOT NULL,
        regex TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        UNIQUE(game, name)
    );
    CREATE INDEX idx_saved_regexes_lookup ON saved_regexes(game, created_at DESC, name);
    "#,
    // v10 — tabs first sighted by the screen source. Their items are a baseline, not a gain.
    r#"
    CREATE TABLE snapshot_baseline_tabs (
        snapshot_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
        tab TEXT NOT NULL,
        PRIMARY KEY (snapshot_id, tab)
    );
    "#,
];

/// The most tabs a user can track. Ten tab reads is at most a few seconds of traffic and keeps a
/// sync well inside GGG's account windows.
pub const MAX_TRACKED_TABS: usize = 10;

/// Latest schema version this build knows about.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// The range/chart query. It must never reference `snapshot_items` (asserted by a test).
const POINTS_SQL: &str = r#"
    SELECT s.id, s.taken_at, s.divine_rate_chaos, s.total_chaos
    FROM snapshots s
    WHERE s.game = ?1 AND s.league = ?2
    ORDER BY s.taken_at ASC, s.id ASC
"#;

/// A SQLite database holding snapshots for one source.
pub struct Store {
    conn: Connection,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").finish_non_exhaustive()
    }
}

impl Store {
    /// Open (creating if needed) a database and apply pending migrations.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| StoreError::CreateDir {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    /// Apply any migrations that have not run yet. Safe to call repeatedly.
    pub fn migrate(&mut self) -> Result<(), StoreError> {
        loop {
            let version: i64 = self
                .conn
                .query_row("PRAGMA user_version", [], |row| row.get(0))?;
            let next = usize::try_from(version).unwrap_or(MIGRATIONS.len());
            if next >= MIGRATIONS.len() {
                return Ok(());
            }
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(MIGRATIONS[next])?;
            transaction.pragma_update(None, "user_version", (next + 1) as i64)?;
            transaction.commit()?;
            tracing::debug!(version = next + 1, "applied database migration");
        }
    }

    /// Read a local setting. Missing keys return `None`.
    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Write or delete a local setting.
    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<(), StoreError> {
        match value {
            Some(value) => {
                self.conn.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value],
                )?;
            }
            None => {
                self.conn
                    .execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        Ok(())
    }

    /// Saved regexes for one game, newest first.
    pub fn saved_regexes(&self, game: Game) -> Result<Vec<SavedRegex>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, name, regex, created_at FROM saved_regexes
             WHERE game = ?1 ORDER BY created_at DESC, name ASC",
        )?;
        let rows = statement.query_map([game.as_str()], |row| {
            Ok(SavedRegex {
                id: row.get(0)?,
                game,
                name: row.get(1)?,
                regex: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Save or overwrite a named regex for a game. Returns the row id.
    pub fn save_regex(
        &mut self,
        game: Game,
        name: &str,
        regex: &str,
        now: Timestamp,
    ) -> Result<i64, StoreError> {
        let transaction = self.conn.transaction()?;
        transaction.execute(
            "INSERT INTO saved_regexes (game, name, regex, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(game, name) DO UPDATE SET
                 regex = excluded.regex,
                 created_at = excluded.created_at",
            params![game.as_str(), name, regex, now],
        )?;
        let id = transaction.query_row(
            "SELECT id FROM saved_regexes WHERE game = ?1 AND name = ?2",
            params![game.as_str(), name],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn delete_saved_regex(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM saved_regexes WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64, StoreError> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    /// The poe.ninja history locations for a game/league, keyed by normalised item name.
    pub fn price_history_refs(
        &self,
        game: Game,
        league: &str,
    ) -> Result<BTreeMap<String, PriceHistoryRef>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT name, market, icon_url FROM price_history_refs
             WHERE game = ?1 AND league = ?2",
        )?;
        let rows = statement.query_map(params![game.as_str(), league], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (name, market, icon_url) = row?;
            let market = serde_json::from_str(&market)
                .map_err(|error| StoreError::HistoryRef(error.to_string()))?;
            out.insert(name, PriceHistoryRef { market, icon_url });
        }
        Ok(out)
    }

    /// Replace one game/league's history metadata in a single transaction.
    pub fn replace_price_history_refs(
        &mut self,
        game: Game,
        league: &str,
        refs: &BTreeMap<String, PriceHistoryRef>,
    ) -> Result<(), StoreError> {
        let transaction = self.conn.transaction()?;
        transaction.execute(
            "DELETE FROM price_history_refs WHERE game = ?1 AND league = ?2",
            params![game.as_str(), league],
        )?;
        for (name, reference) in refs {
            let market = serde_json::to_string(&reference.market)
                .map_err(|error| StoreError::HistoryRef(error.to_string()))?;
            transaction.execute(
                "INSERT INTO price_history_refs(game, league, name, market, icon_url)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![game.as_str(), league, name, market, reference.icon_url],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// The tracked tabs for a game and league, in stash order.
    pub fn tracked_tabs(&self, game: Game, league: &str) -> Result<Vec<StashTab>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT tab_id, name, position, kind FROM tracked_tabs
             WHERE game = ?1 AND league = ?2 ORDER BY position ASC, name ASC",
        )?;
        let rows = statement.query_map(params![game.as_str(), league], |row| {
            Ok(StashTab {
                id: row.get(0)?,
                name: row.get(1)?,
                colour: None,
                position: row.get(2)?,
                item_count: 0,
                total_chaos: 0.0,
                stale: false,
                kind: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Replace the tracked tabs for a game and league in one transaction.
    ///
    /// More than [`MAX_TRACKED_TABS`] duplicates are refused; duplicates are collapsed keeping the
    /// first occurrence.
    pub fn set_tracked_tabs(
        &mut self,
        game: Game,
        league: &str,
        tabs: &[StashTab],
    ) -> Result<(), StoreError> {
        let mut seen = std::collections::BTreeSet::new();
        let unique: Vec<&StashTab> = tabs
            .iter()
            .filter(|tab| seen.insert(tab.id.as_str()))
            .collect();
        if unique.len() > MAX_TRACKED_TABS {
            return Err(StoreError::TooManyTrackedTabs {
                requested: unique.len(),
                max: MAX_TRACKED_TABS,
            });
        }
        let transaction = self.conn.transaction()?;
        transaction.execute(
            "DELETE FROM tracked_tabs WHERE game = ?1 AND league = ?2",
            params![game.as_str(), league],
        )?;
        for tab in unique {
            transaction.execute(
                "INSERT INTO tracked_tabs(game, league, tab_id, name, position, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    game.as_str(),
                    league,
                    tab.id,
                    tab.name,
                    tab.position as i64,
                    tab.kind.as_deref(),
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Drop tracked tabs that no longer exist in the league's tab list.
    ///
    /// Returns the names that were removed so the UI can say so.
    pub fn prune_tracked_tabs(
        &mut self,
        game: Game,
        league: &str,
        available_ids: &[String],
    ) -> Result<Vec<String>, StoreError> {
        let known: std::collections::BTreeSet<&str> =
            available_ids.iter().map(String::as_str).collect();
        let tracked = self.tracked_tabs(game, league)?;
        let mut removed = Vec::new();
        for tab in &tracked {
            if !known.contains(tab.id.as_str()) {
                self.conn.execute(
                    "DELETE FROM tracked_tabs WHERE game = ?1 AND league = ?2 AND tab_id = ?3",
                    params![game.as_str(), league, tab.id],
                )?;
                removed.push(tab.name.clone());
            }
        }
        Ok(removed)
    }

    /// Insert a snapshot, replacing any snapshot with the same `(taken_at, game, league)`.
    pub fn save_snapshot(&mut self, snapshot: &Snapshot) -> Result<i64, StoreError> {
        let transaction = self.conn.transaction()?;
        let id = insert_snapshot(&transaction, snapshot)?;
        transaction.commit()?;
        Ok(id)
    }

    /// Record which tabs were first sighted in this snapshot, so their items are a baseline and do
    /// not appear as a one-off gain in the next interval.
    pub fn save_baseline_tabs(
        &mut self,
        snapshot_id: i64,
        tabs: &[String],
    ) -> Result<(), StoreError> {
        let transaction = self.conn.transaction()?;
        transaction.execute(
            "DELETE FROM snapshot_baseline_tabs WHERE snapshot_id = ?1",
            params![snapshot_id],
        )?;
        for tab in tabs {
            transaction.execute(
                "INSERT OR IGNORE INTO snapshot_baseline_tabs(snapshot_id, tab) VALUES (?1, ?2)",
                params![snapshot_id, tab],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Insert many snapshots in one transaction (used by `--demo-history`).
    pub fn save_snapshots(&mut self, snapshots: &[Snapshot]) -> Result<usize, StoreError> {
        let transaction = self.conn.transaction()?;
        for snapshot in snapshots {
            insert_snapshot(&transaction, snapshot)?;
        }
        transaction.commit()?;
        Ok(snapshots.len())
    }

    /// All snapshots for a game+league, oldest first, with their own rates.
    ///
    /// Reads the precomputed `snapshots.total_chaos` column: never `SUM`s item rows.
    pub fn points(&self, game: Game, league: &str) -> Result<Vec<SnapshotPoint>, StoreError> {
        let mut statement = self.conn.prepare(POINTS_SQL)?;
        let rows = statement.query_map(params![game.as_str(), league], |row| {
            Ok(SnapshotPoint {
                id: row.get(0)?,
                taken_at: row.get(1)?,
                divine_rate_chaos: row.get(2)?,
                total_chaos: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Quantity-based hourly gains, valued with each snapshot's own stored item prices.
    ///
    /// This is the "at constant prices" figure: unchanged holdings contribute
    /// nothing to the gain, so a divine-rate or poe.ninja move between two snapshots does not show
    /// up as farming progress. Items that disappeared are subtracted at the previous snapshot's
    /// price; items gained are valued at the end snapshot's price. The result for an interval never
    /// changes when the market moves later.
    pub fn hourly_gains(&self, game: Game, league: &str) -> Result<HourlyGains, StoreError> {
        // Baseline tabs per snapshot: the screen source marks the first sighting of a tab there.
        let mut baselines: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        {
            let mut baseline_statement = self.conn.prepare(
                "SELECT snapshot_id, tab FROM snapshot_baseline_tabs ORDER BY snapshot_id, tab",
            )?;
            let rows = baseline_statement.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (snapshot_id, tab) = row?;
                baselines.entry(snapshot_id).or_default().insert(tab);
            }
        }
        let mut statement = self.conn.prepare(
            r#"
            SELECT s.id, s.taken_at, s.total_chaos,
                   i.name, i.tab, i.quantity, i.unit_price_chaos
            FROM snapshots s
            LEFT JOIN snapshot_items i ON i.snapshot_id = s.id
            WHERE s.game = ?1 AND s.league = ?2
            ORDER BY s.taken_at ASC, s.id ASC, i.name ASC, i.tab ASC
            "#,
        )?;
        type SnapshotItems = SnapshotItemMap;
        type SnapshotGroup = GainSnapshot;
        let mut gains = HourlyGains::default();
        let mut previous: Option<SnapshotGroup> = None;
        let mut current: Option<SnapshotGroup> = None;
        let mut rows = statement.query(params![game.as_str(), league])?;
        while let Some(row) = rows.next()? {
            let snapshot_id: i64 = row.get(0)?;
            let taken_at: Timestamp = row.get(1)?;
            let total_chaos: f64 = row.get(2)?;
            let name: Option<String> = row.get(3)?;
            let tab: Option<String> = row.get(4)?;
            let quantity: Option<i64> = row.get(5)?;
            let price: Option<f64> = row.get(6)?;

            let start_new = current
                .as_ref()
                .is_none_or(|(current_at, _, _, _)| *current_at != taken_at);
            if start_new {
                if let Some(finished) = current.take()
                    && let Some(previous) = previous.replace(finished.clone())
                {
                    add_gain(&mut gains, &previous, &finished);
                }
                current = Some((
                    taken_at,
                    total_chaos,
                    SnapshotItems::new(),
                    baselines.get(&snapshot_id).cloned().unwrap_or_default(),
                ));
            }
            if let (Some(name), Some(tab), Some(quantity), Some(price)) =
                (name, tab, quantity, price)
                && let Some((_, _, items, _)) = current.as_mut()
            {
                items.insert(
                    (name, tab),
                    (u64::try_from(quantity).unwrap_or(0) as f64, price),
                );
            }
        }
        if let Some(finished) = current
            && let Some(previous) = previous
        {
            add_gain(&mut gains, &previous, &finished);
        }
        Ok(gains)
    }

    /// Per-tab wealth history from the precomputed `snapshot_tabs.total_chaos` column.
    pub fn tab_points(
        &self,
        game: Game,
        league: &str,
    ) -> Result<BTreeMap<String, Vec<SnapshotPoint>>, StoreError> {
        let mut statement = self.conn.prepare(
            r#"
            SELECT t.name, s.id, s.taken_at, s.divine_rate_chaos, t.total_chaos
            FROM snapshot_tabs t
            JOIN snapshots s ON s.id = t.snapshot_id
            WHERE s.game = ?1 AND s.league = ?2
            ORDER BY s.taken_at ASC, s.id ASC
            "#,
        )?;
        let rows = statement.query_map(params![game.as_str(), league], |row| {
            Ok((
                row.get::<_, String>(0)?,
                SnapshotPoint {
                    id: row.get(1)?,
                    taken_at: row.get(2)?,
                    divine_rate_chaos: row.get(3)?,
                    total_chaos: row.get(4)?,
                },
            ))
        })?;
        let mut by_tab: BTreeMap<String, Vec<SnapshotPoint>> = BTreeMap::new();
        for row in rows {
            let (tab, point) = row?;
            by_tab.entry(tab).or_default().push(point);
        }
        Ok(by_tab)
    }

    pub fn latest_snapshot(
        &self,
        game: Game,
        league: &str,
    ) -> Result<Option<Snapshot>, StoreError> {
        let Some(point) = self.latest_point(game, league)? else {
            return Ok(None);
        };
        self.load_snapshot(point.id)
    }

    pub fn latest_point(
        &self,
        game: Game,
        league: &str,
    ) -> Result<Option<SnapshotPoint>, StoreError> {
        Ok(self.points(game, league)?.into_iter().next_back())
    }

    /// The league of the most recently stored snapshot for a game, if any.
    pub fn latest_league(&self, game: Game) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT league FROM snapshots WHERE game = ?1 ORDER BY taken_at DESC, id DESC LIMIT 1",
                params![game.as_str()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Leagues that have at least one stored snapshot for this game.
    pub fn leagues(&self, game: Game) -> Result<Vec<String>, StoreError> {
        let mut statement = self
            .conn
            .prepare("SELECT DISTINCT league FROM snapshots WHERE game = ?1 ORDER BY league")?;
        let rows = statement.query_map(params![game.as_str()], |row| row.get(0))?;
        Ok(rows.collect::<Result<Vec<String>, _>>()?)
    }

    /// Load one complete snapshot (items and tabs included).
    pub fn load_snapshot(&self, id: i64) -> Result<Option<Snapshot>, StoreError> {
        let header = self
            .conn
            .query_row(
                "SELECT taken_at, game, league, divine_rate_chaos, partial FROM snapshots WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, Timestamp>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, f64>(3)?,
                        row.get::<_, i64>(4)? != 0,
                    ))
                },
            )
            .optional()?;
        let Some((taken_at, game, league, divine_rate_chaos, partial)) = header else {
            return Ok(None);
        };
        let game = Game::parse(&game).unwrap_or(Game::Poe2);

        let mut item_statement = self.conn.prepare(
            "SELECT name, tab, category, quantity, unit_price_chaos, icon_url \
             FROM snapshot_items WHERE snapshot_id = ?1 ORDER BY id ASC",
        )?;
        let items = item_statement
            .query_map(params![id], |row| {
                Ok(StashItem {
                    name: row.get(0)?,
                    tab: row.get(1)?,
                    category: row.get(2)?,
                    quantity: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                    unit_price_chaos: row.get(4)?,
                    icon_url: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut tab_statement = self.conn.prepare(
            "SELECT tab_id, name, colour, position, item_count, total_chaos, stale, kind \
             FROM snapshot_tabs WHERE snapshot_id = ?1 ORDER BY position ASC",
        )?;
        let tabs = tab_statement
            .query_map(params![id], |row| {
                Ok(StashTab {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    colour: row.get(2)?,
                    position: u32::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                    item_count: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
                    total_chaos: row.get(5)?,
                    stale: row.get::<_, i64>(6)? != 0,
                    kind: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Some(Snapshot {
            id: Some(id),
            taken_at,
            game,
            league,
            divine_rate_chaos,
            items,
            tabs,
            partial,
        }))
    }

    /// Every snapshot header in the database, oldest first.
    pub fn snapshot_headers(&self) -> Result<Vec<SnapshotHeader>, StoreError> {
        let mut statement = self.conn.prepare(
            "SELECT id, taken_at, game, league FROM snapshots ORDER BY taken_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            let game: String = row.get(2)?;
            Ok(SnapshotHeader {
                id: row.get(0)?,
                taken_at: row.get(1)?,
                game: Game::parse(&game).unwrap_or(Game::Poe2),
                league: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Number of stored item rows per snapshot id.
    pub fn item_counts(&self) -> Result<BTreeMap<i64, usize>, StoreError> {
        let mut statement = self
            .conn
            .prepare("SELECT snapshot_id, COUNT(*) FROM snapshot_items GROUP BY snapshot_id")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? as usize))
        })?;
        let mut counts = BTreeMap::new();
        for row in rows {
            let (id, count) = row?;
            counts.insert(id, count);
        }
        Ok(counts)
    }

    /// Delete item detail for the given snapshots in one transaction. Headers and tab totals stay.
    pub fn delete_item_detail(&mut self, ids: &[i64]) -> Result<usize, StoreError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let transaction = self.conn.transaction()?;
        let mut deleted = 0;
        {
            let mut statement =
                transaction.prepare("DELETE FROM snapshot_items WHERE snapshot_id = ?1")?;
            for id in ids {
                deleted += statement.execute(params![id])?;
            }
        }
        transaction.commit()?;
        Ok(deleted)
    }

    /// `(page_count, freelist_count)` for diagnostics and compaction evidence.
    pub fn page_stats(&self) -> Result<(i64, i64), StoreError> {
        let pages = self
            .conn
            .query_row("PRAGMA page_count", [], |row| row.get(0))?;
        let free = self
            .conn
            .query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
        Ok((pages, free))
    }

    /// Reclaim free pages after compaction. Must run outside a transaction.
    pub fn vacuum(&self) -> Result<(), StoreError> {
        // The connection uses WAL. A checkpoint before and after VACUUM lets SQLite shrink the main
        // file instead of leaving the rebuilt pages in the WAL.
        self.conn.execute_batch(
            "PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        Ok(())
    }
}

fn insert_snapshot(
    transaction: &Transaction<'_>,
    snapshot: &Snapshot,
) -> Result<i64, rusqlite::Error> {
    // Same timestamp means a re-read of the same observation: replace it atomically. Deleting the
    // header cascades to items and tabs.
    transaction.execute(
        "DELETE FROM snapshots WHERE taken_at = ?1 AND game = ?2 AND league = ?3",
        params![snapshot.taken_at, snapshot.game.as_str(), snapshot.league],
    )?;
    let total_chaos: f64 = snapshot.items.iter().map(|item| item.total_chaos()).sum();
    transaction.execute(
        "INSERT INTO snapshots(taken_at, game, league, divine_rate_chaos, total_chaos, partial) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            snapshot.taken_at,
            snapshot.game.as_str(),
            snapshot.league,
            snapshot.divine_rate_chaos,
            total_chaos,
            snapshot.partial as i64
        ],
    )?;
    let id = transaction.last_insert_rowid();

    let mut item_statement = transaction.prepare(
        "INSERT INTO snapshot_items(snapshot_id, name, tab, category, quantity, unit_price_chaos, icon_url) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for item in &snapshot.items {
        item_statement.execute(params![
            id,
            item.name,
            item.tab,
            item.category,
            item.quantity.min(i64::MAX as u64) as i64,
            item.unit_price_chaos,
            item.icon_url
        ])?;
    }
    drop(item_statement);

    let mut tab_statement = transaction.prepare(
        "INSERT INTO snapshot_tabs(snapshot_id, tab_id, name, colour, position, item_count, total_chaos, stale, kind) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for tab in &snapshot.tabs {
        // Compute from items rather than trusting the caller's field.
        let tab_total: f64 = snapshot
            .items
            .iter()
            .filter(|item| item.tab == tab.name)
            .map(|item| item.total_chaos())
            .sum();
        tab_statement.execute(params![
            id,
            tab.id,
            tab.name,
            tab.colour,
            i64::from(tab.position),
            tab.item_count.min(i64::MAX as u64) as i64,
            tab_total,
            tab.stale as i64,
            tab.kind.as_deref()
        ])?;
    }
    drop(tab_statement);

    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeClock;
    use crate::clock::Clock;
    use tempfile::TempDir;

    fn store() -> (TempDir, Store) {
        let dir = TempDir::new().expect("tempdir");
        let store = Store::open(&dir.path().join("test.sqlite3")).expect("open");
        (dir, store)
    }

    fn item(name: &str, quantity: u64, price: f64) -> StashItem {
        StashItem {
            name: name.to_owned(),
            tab: "$$$".to_owned(),
            category: "Currency".to_owned(),
            quantity,
            unit_price_chaos: price,
            icon_url: None,
        }
    }

    fn snapshot(taken_at: Timestamp, rate: f64, items: Vec<StashItem>) -> Snapshot {
        let tab_total: f64 = items
            .iter()
            .filter(|item| item.tab == "$$$")
            .map(|item| item.total_chaos())
            .sum();
        Snapshot {
            id: None,
            taken_at,
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            divine_rate_chaos: rate,
            items,
            tabs: vec![StashTab {
                id: "$$$".to_owned(),
                name: "$$$".to_owned(),
                colour: Some("#c9a227".to_owned()),
                position: 1,
                item_count: 1,
                total_chaos: tab_total,
                stale: false,
                kind: None,
            }],
            partial: false,
        }
    }

    #[test]
    fn price_history_refs_round_trip_per_game_and_league() {
        let (_dir, mut store) = store();
        let reference = PriceHistoryRef {
            market: crate::model::PriceHistoryMarket::Poe2Item {
                id: 753,
                type_name: "UniqueWeapons".to_owned(),
            },
            icon_url: Some("https://example.invalid/icon.png".to_owned()),
        };
        let mut refs = BTreeMap::new();
        refs.insert("winters-bite".to_owned(), reference);
        store
            .replace_price_history_refs(Game::Poe2, "Forbidden Rites", &refs)
            .unwrap();
        assert_eq!(
            store
                .price_history_refs(Game::Poe2, "Forbidden Rites")
                .unwrap(),
            refs
        );
        assert!(
            store
                .price_history_refs(Game::Poe1, "Forbidden Rites")
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .price_history_refs(Game::Poe2, "Standard")
                .unwrap()
                .is_empty()
        );

        store
            .replace_price_history_refs(Game::Poe2, "Forbidden Rites", &BTreeMap::new())
            .unwrap();
        assert!(
            store
                .price_history_refs(Game::Poe2, "Forbidden Rites")
                .unwrap()
                .is_empty(),
            "replacing with an empty map clears the old refs"
        );
    }

    #[test]
    fn migrations_are_idempotent_and_preserve_data() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("test.sqlite3");
        let clock = FakeClock::new(1_700_000_000_000);

        let mut first = Store::open(&path).expect("open once");
        assert_eq!(first.schema_version().unwrap(), SCHEMA_VERSION);
        first.migrate().expect("migrate twice");
        first
            .save_snapshot(&snapshot(
                clock.now(),
                10.0,
                vec![item("Divine Orb", 1, 10.0)],
            ))
            .unwrap();
        drop(first);

        let mut second = Store::open(&path).expect("open twice");
        assert_eq!(second.schema_version().unwrap(), SCHEMA_VERSION);
        second.migrate().expect("migrate again");
        assert_eq!(
            second.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
            1
        );
    }

    fn tab(id: &str, name: &str, position: u32) -> StashTab {
        StashTab {
            id: id.to_owned(),
            name: name.to_owned(),
            colour: None,
            position,
            item_count: 0,
            total_chaos: 0.0,
            stale: false,
            kind: None,
        }
    }

    #[test]
    fn tracked_tabs_are_stored_per_game_and_league() {
        let (_dir, mut store) = store();
        store
            .set_tracked_tabs(
                Game::Poe1,
                "Standard",
                &[tab("b", "Currency", 1), tab("a", "Maps", 0)],
            )
            .expect("save");
        let tracked = store.tracked_tabs(Game::Poe1, "Standard").expect("load");
        assert_eq!(
            tracked
                .iter()
                .map(|tab| tab.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"],
            "stash order"
        );
        assert!(store.tracked_tabs(Game::Poe1, "Covens").unwrap().is_empty());
        assert!(
            store
                .tracked_tabs(Game::Poe2, "Standard")
                .unwrap()
                .is_empty()
        );

        store
            .set_tracked_tabs(Game::Poe1, "Standard", &[tab("c", "Gems", 0)])
            .expect("replace");
        let tracked = store.tracked_tabs(Game::Poe1, "Standard").unwrap();
        assert_eq!(tracked.len(), 1);
        assert_eq!(tracked[0].name, "Gems");
    }

    #[test]
    fn tracked_tabs_are_capped_and_deduplicated() {
        let (_dir, mut store) = store();
        let eleven: Vec<StashTab> = (0..11)
            .map(|index| tab(&format!("t{index}"), "Tab", index))
            .collect();
        let error = store
            .set_tracked_tabs(Game::Poe1, "Standard", &eleven)
            .expect_err("eleven tabs exceed the cap");
        assert!(matches!(
            error,
            StoreError::TooManyTrackedTabs {
                requested: 11,
                max: 10
            }
        ));
        assert!(
            store
                .tracked_tabs(Game::Poe1, "Standard")
                .unwrap()
                .is_empty(),
            "a refused save must not partially write"
        );

        store
            .set_tracked_tabs(
                Game::Poe1,
                "Standard",
                &[tab("a", "Currency", 0), tab("a", "Currency", 0)],
            )
            .unwrap();
        assert_eq!(store.tracked_tabs(Game::Poe1, "Standard").unwrap().len(), 1);
    }

    #[test]
    fn the_tab_type_round_trips_with_the_selection() {
        let (_dir, mut store) = store();
        let mut currency = tab("a", "Currency", 0);
        currency.kind = Some("CurrencyStash".to_owned());
        store
            .set_tracked_tabs(Game::Poe1, "Standard", &[currency])
            .unwrap();
        let tracked = store.tracked_tabs(Game::Poe1, "Standard").unwrap();
        assert_eq!(tracked[0].kind.as_deref(), Some("CurrencyStash"));

        let mut plain = tab("b", "Maps", 1);
        plain.kind = None;
        store
            .set_tracked_tabs(Game::Poe1, "Standard", &[plain])
            .unwrap();
        assert_eq!(
            store.tracked_tabs(Game::Poe1, "Standard").unwrap()[0].kind,
            None
        );
    }

    #[test]
    fn pruning_drops_tracks_for_tabs_that_no_longer_exist() {
        let (_dir, mut store) = store();
        store
            .set_tracked_tabs(
                Game::Poe1,
                "Standard",
                &[
                    tab("a", "Currency", 0),
                    tab("b", "Maps", 1),
                    tab("c", "Gems", 2),
                ],
            )
            .unwrap();
        let removed = store
            .prune_tracked_tabs(Game::Poe1, "Standard", &["a".to_owned(), "c".to_owned()])
            .unwrap();
        assert_eq!(removed, vec!["Maps".to_owned()]);
        let tracked = store.tracked_tabs(Game::Poe1, "Standard").unwrap();
        assert_eq!(
            tracked
                .iter()
                .map(|tab| tab.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "c"]
        );
    }

    #[test]
    fn settings_round_trip_and_delete() {
        let (_dir, store) = store();
        assert_eq!(store.setting("price-threshold").unwrap(), None);
        store
            .set_setting("price-threshold", Some("2.5"))
            .expect("write setting");
        assert_eq!(
            store.setting("price-threshold").unwrap().as_deref(),
            Some("2.5")
        );
        store
            .set_setting("price-threshold", None)
            .expect("delete setting");
        assert_eq!(store.setting("price-threshold").unwrap(), None);
    }

    #[test]
    fn empty_database_has_no_points_or_latest() {
        let (_dir, store) = store();
        assert!(
            store
                .points(Game::Poe2, "Forbidden Rites")
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .latest_point(Game::Poe2, "Forbidden Rites")
                .unwrap()
                .is_none()
        );
        assert_eq!(store.points(Game::Poe1, "Standard").unwrap().len(), 0);
    }

    #[test]
    fn round_trips_items_tabs_and_prices() {
        let (_dir, mut store) = store();
        let mut with_icon = item("Scroll of Wisdom", 1_356, 0.2);
        with_icon.icon_url = Some("https://example.invalid/scroll.png".to_owned());
        let original = snapshot(1_700_000_000_000, 394.2, vec![with_icon]);

        let id = store.save_snapshot(&original).unwrap();
        let loaded = store.load_snapshot(id).unwrap().expect("snapshot");
        assert_eq!(loaded.id, Some(id));
        assert_eq!(loaded.taken_at, original.taken_at);
        assert_eq!(loaded.game, original.game);
        assert_eq!(loaded.league, original.league);
        assert_eq!(loaded.divine_rate_chaos, original.divine_rate_chaos);
        assert_eq!(loaded.items, original.items);
        assert_eq!(loaded.tabs, original.tabs);
    }

    #[test]
    fn duplicate_timestamps_replace_instead_of_duplicating() {
        let (_dir, mut store) = store();
        let t = 1_700_000_000_000;
        let first = snapshot(t, 10.0, vec![item("Chaos Orb", 10, 1.0)]);
        let second = snapshot(t, 20.0, vec![item("Chaos Orb", 99, 1.0)]);

        let first_id = store.save_snapshot(&first).unwrap();
        let second_id = store.save_snapshot(&second).unwrap();
        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(points.len(), 1, "same timestamp must not duplicate");
        assert_eq!(points[0].total_chaos, 99.0);
        assert_eq!(points[0].divine_rate_chaos, 20.0);
        assert_ne!(first_id, second_id);

        let loaded = store.load_snapshot(second_id).unwrap().expect("second");
        assert_eq!(
            loaded.items.len(),
            1,
            "old items must be deleted, not orphaned"
        );
        assert!(store.load_snapshot(first_id).unwrap().is_none());
    }

    #[test]
    fn out_of_order_inserts_are_read_back_in_time_order() {
        let (_dir, mut store) = store();
        let clock = FakeClock::new(1_700_000_000_000);
        let newer = clock.now();
        let older = newer - 3_600_000;

        store
            .save_snapshot(&snapshot(newer, 10.0, vec![item("Divine Orb", 1, 10.0)]))
            .unwrap();
        store
            .save_snapshot(&snapshot(older, 10.0, vec![item("Divine Orb", 1, 5.0)]))
            .unwrap();

        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].taken_at, older);
        assert_eq!(points[1].taken_at, newer);
        assert_eq!(
            store
                .latest_point(Game::Poe2, "Forbidden Rites")
                .unwrap()
                .unwrap()
                .taken_at,
            newer
        );
    }

    #[test]
    fn each_point_carries_its_own_rate_and_divines() {
        let (_dir, mut store) = store();
        let clock = FakeClock::new(1_700_000_000_000);
        store
            .save_snapshot(&snapshot(clock.now(), 10.0, vec![item("A", 100, 1.0)]))
            .unwrap();
        clock.advance(3_600_000);
        store
            .save_snapshot(&snapshot(clock.now(), 20.0, vec![item("A", 300, 1.0)]))
            .unwrap();

        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(points[0].total_divines(), Some(10.0));
        assert_eq!(points[1].total_divines(), Some(15.0));
        assert_eq!(points[0].divine_rate_chaos, 10.0);
        assert_eq!(points[1].divine_rate_chaos, 20.0);
    }

    #[test]
    fn range_queries_use_precomputed_totals_and_never_sum_item_rows() {
        let (_dir, mut store) = store();
        let id = store
            .save_snapshot(&snapshot(
                1_700_000_000_000,
                10.0,
                vec![item("Divine Orb", 1, 10.0)],
            ))
            .unwrap();
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap()[0].total_chaos,
            10.0
        );

        // Corrupt the item rows behind the store's back. If `points` summed them, this would change.
        store
            .conn
            .execute(
                "UPDATE snapshot_items SET quantity = 999 WHERE snapshot_id = ?1",
                params![id],
            )
            .unwrap();
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap()[0].total_chaos,
            10.0,
            "points must read snapshots.total_chaos"
        );

        // And the query plan must not mention snapshot_items at all.
        let mut statement = store
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {POINTS_SQL}"))
            .unwrap();
        let plan: Vec<String> = statement
            .query_map(params![Game::Poe2.as_str(), "Forbidden Rites"], |row| {
                row.get(3)
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            plan.iter().all(|line| !line.contains("snapshot_items")),
            "plan touched item rows: {plan:?}"
        );
    }

    #[test]
    fn tab_totals_are_stored_per_tab() {
        let (_dir, mut store) = store();
        let mut stash = snapshot(
            1_700_000_000_000,
            10.0,
            vec![item("Chaos Orb", 5, 1.0), item("Divine Orb", 2, 10.0)],
        );
        stash.tabs = vec![
            StashTab {
                id: "$$$".to_owned(),
                name: "$$$".to_owned(),
                colour: Some("#c9a227".to_owned()),
                position: 0,
                item_count: 2,
                total_chaos: 0.0,
                stale: false,
                kind: None,
            },
            StashTab {
                id: "dump".to_owned(),
                name: "dump".to_owned(),
                colour: None,
                position: 1,
                item_count: 0,
                total_chaos: 0.0,
                stale: false,
                kind: None,
            },
        ];
        let mut dump_item = item("Scroll of Wisdom", 3, 0.2);
        dump_item.tab = "dump".to_owned();
        stash.items.push(dump_item);

        let id = store.save_snapshot(&stash).unwrap();
        let loaded = store.load_snapshot(id).unwrap().unwrap();
        let totals: Vec<(&str, f64)> = loaded
            .tabs
            .iter()
            .map(|tab| (tab.name.as_str(), tab.total_chaos))
            .collect();
        assert_eq!(totals[0], ("$$$", 25.0));
        assert!((totals[1].1 - 0.6).abs() < 1e-9);
    }

    #[test]
    fn v2_migration_backfills_totals_from_v1_rows() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("v1.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1i64).unwrap();
            conn.execute(
                "INSERT INTO snapshots(taken_at, game, league, divine_rate_chaos) VALUES (?1, ?2, ?3, ?4)",
                params![1_700_000_000_000i64, "poe2", "Forbidden Rites", 10.0],
            )
            .unwrap();
            let id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO snapshot_items(snapshot_id, name, tab, category, quantity, unit_price_chaos) \
                 VALUES (?1, 'Divine Orb', '$$$', 'Currency', 5, 10.0)",
                params![id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO snapshot_tabs(snapshot_id, tab_id, name, colour, position, item_count) \
                 VALUES (?1, '$$$', '$$$', NULL, 0, 1)",
                params![id],
            )
            .unwrap();
        }

        let store = Store::open(&path).expect("upgrade v1 -> v3");
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let points = store.points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(points[0].total_chaos, 50.0);
        let loaded = store.load_snapshot(points[0].id).unwrap().unwrap();
        assert_eq!(loaded.tabs[0].total_chaos, 50.0);
    }

    #[test]
    fn hourly_gains_follow_quantities_and_ignore_market_moves() {
        let (_dir, mut store) = store();
        const START: Timestamp = 1_700_000_000_000;
        store
            .save_snapshot(&snapshot(
                START,
                100.0,
                vec![item("Chaos Orb", 30, 1.0), item("Divine Orb", 5, 100.0)],
            ))
            .unwrap();
        // Same items one hour later, but the divine price doubled. Nothing was gained.
        store
            .save_snapshot(&snapshot(
                START + 3_600_000,
                200.0,
                vec![item("Chaos Orb", 30, 1.0), item("Divine Orb", 5, 200.0)],
            ))
            .unwrap();
        // Now the example from the user request: +30 chaos, +10 exalted, +5 divine in an hour.
        store
            .save_snapshot(&snapshot(
                START + 7_200_000,
                200.0,
                vec![
                    item("Chaos Orb", 60, 1.0),
                    item("Divine Orb", 10, 200.0),
                    item("Exalted Orb", 10, 5.0),
                ],
            ))
            .unwrap();

        let gains = store.hourly_gains(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(
            gains.get(None, START + 3_600_000),
            Some(0.0),
            "a price move with unchanged quantities is not progress"
        );
        assert_eq!(
            gains.get(None, START + 7_200_000),
            Some(30.0 + 5.0 * 200.0 + 10.0 * 5.0),
            "gained stacks are valued at the end snapshot's prices"
        );
        let by_tab = gains.get(Some("$$$"), START + 7_200_000).expect("tab gain");
        assert_eq!(by_tab, 30.0 + 5.0 * 200.0 + 10.0 * 5.0);
    }

    #[test]
    fn a_first_sighting_baseline_tab_is_not_counted_as_a_gain() {
        fn tabbed(taken_at: Timestamp, items: Vec<StashItem>) -> Snapshot {
            let mut tabs: Vec<StashTab> = Vec::new();
            for item in &items {
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.name == item.tab) {
                    tab.item_count += 1;
                    tab.total_chaos += item.total_chaos();
                } else {
                    tabs.push(StashTab {
                        id: item.tab.clone(),
                        name: item.tab.clone(),
                        colour: None,
                        position: tabs.len() as u32,
                        item_count: 1,
                        total_chaos: item.total_chaos(),
                        stale: false,
                        kind: None,
                    });
                }
            }
            let mut snapshot = snapshot(taken_at, 10.0, items);
            snapshot.tabs = tabs;
            snapshot
        }
        let (_dir, mut store) = store();
        const START: Timestamp = 1_700_000_000_000;
        store
            .save_snapshot(&tabbed(
                START,
                vec![StashItem {
                    name: "Chaos Orb".to_owned(),
                    tab: "Currency".to_owned(),
                    ..item("Chaos Orb", 10, 1.0)
                }],
            ))
            .unwrap();
        // The Essence tab is seen for the first time here: its 50 chaos is a baseline.
        let second = tabbed(
            START + 3_600_000,
            vec![
                StashItem {
                    name: "Chaos Orb".to_owned(),
                    tab: "Currency".to_owned(),
                    ..item("Chaos Orb", 12, 1.0)
                },
                StashItem {
                    name: "Perfect Essence of Ice".to_owned(),
                    tab: "Essence".to_owned(),
                    ..item("Perfect Essence of Ice", 5, 10.0)
                },
            ],
        );
        let second_id = store.save_snapshot(&second).unwrap();
        store
            .save_baseline_tabs(second_id, &["Essence".to_owned()])
            .unwrap();

        let gains = store.hourly_gains(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(
            gains.get(None, START + 3_600_000),
            Some(2.0),
            "only the two new Chaos Orbs count; the new tab is a baseline"
        );
        assert_eq!(gains.get(Some("Essence"), START + 3_600_000), Some(0.0));

        // On the next interval the Essence tab is already known, so its growth counts.
        store
            .save_snapshot(&tabbed(
                START + 7_200_000,
                vec![
                    StashItem {
                        name: "Chaos Orb".to_owned(),
                        tab: "Currency".to_owned(),
                        ..item("Chaos Orb", 12, 1.0)
                    },
                    StashItem {
                        name: "Perfect Essence of Ice".to_owned(),
                        tab: "Essence".to_owned(),
                        ..item("Perfect Essence of Ice", 8, 10.0)
                    },
                ],
            ))
            .unwrap();
        let gains = store.hourly_gains(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(gains.get(None, START + 7_200_000), Some(30.0));
        assert_eq!(gains.get(Some("Essence"), START + 7_200_000), Some(30.0));
    }

    #[test]
    fn tab_history_reads_precomputed_tab_totals() {
        let (_dir, mut store) = store();
        let mut first = snapshot(
            1_700_000_000_000,
            10.0,
            vec![item("Chaos Orb", 10, 1.0), item("Divine Orb", 2, 10.0)],
        );
        first.tabs = vec![
            StashTab {
                id: "currency".to_owned(),
                name: "Currency Stash".to_owned(),
                colour: None,
                position: 0,
                item_count: 1,
                total_chaos: 0.0,
                stale: false,
                kind: None,
            },
            StashTab {
                id: "misc".to_owned(),
                name: "Misc Stash".to_owned(),
                colour: None,
                position: 1,
                item_count: 1,
                total_chaos: 0.0,
                stale: false,
                kind: None,
            },
        ];
        first.items[0].tab = "Misc Stash".to_owned();
        first.items[1].tab = "Currency Stash".to_owned();
        store.save_snapshot(&first).unwrap();

        let by_tab = store.tab_points(Game::Poe2, "Forbidden Rites").unwrap();
        assert_eq!(by_tab["Misc Stash"][0].total_chaos, 10.0);
        assert_eq!(by_tab["Currency Stash"][0].total_chaos, 20.0);
    }

    #[test]
    fn snapshot_write_is_one_transaction() {
        let (_dir, mut store) = store();
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER fail_item BEFORE INSERT ON snapshot_items \
                 BEGIN SELECT RAISE(ABORT, 'forced failure'); END;",
            )
            .unwrap();
        let result =
            store.save_snapshot(&snapshot(1_700_000_000_000, 10.0, vec![item("A", 1, 10.0)]));
        assert!(result.is_err());
        let rows: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM snapshots", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 0, "the failed snapshot must be rolled back");
    }

    #[test]
    fn saving_many_writes_everything_in_one_call() {
        let (_dir, mut store) = store();
        let clock = FakeClock::new(1_700_000_000_000);
        let snapshots: Vec<Snapshot> = (0..5)
            .map(|index| {
                snapshot(
                    clock.now() + i64::from(index) * 1_800_000,
                    10.0,
                    vec![item("Chaos Orb", 10 + index as u64, 1.0)],
                )
            })
            .collect();
        assert_eq!(store.save_snapshots(&snapshots).unwrap(), 5);
        assert_eq!(
            store.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
            5
        );
    }
    #[test]
    fn saved_regexes_are_scoped_by_game_and_upserted() {
        let (_dir, mut store) = store();
        let now: Timestamp = 1_700_000_000_000;
        let first = store
            .save_regex(Game::Poe1, "farm", r#""y: r""#, now)
            .unwrap();
        store
            .save_regex(Game::Poe2, "farm", r#""tual""#, now + 1)
            .unwrap();
        let poe1 = store.saved_regexes(Game::Poe1).unwrap();
        assert_eq!(poe1.len(), 1);
        assert_eq!(poe1[0].name, "farm");
        assert_eq!(poe1[0].regex, r#""y: r""#);
        let poe2 = store.saved_regexes(Game::Poe2).unwrap();
        assert_eq!(poe2.len(), 1);
        assert_eq!(poe2[0].regex, r#""tual""#);

        let updated = store
            .save_regex(Game::Poe1, "farm", r#""y: m""#, now + 2)
            .unwrap();
        assert_eq!(updated, first);
        let poe1 = store.saved_regexes(Game::Poe1).unwrap();
        assert_eq!(poe1.len(), 1);
        assert_eq!(poe1[0].regex, r#""y: m""#);

        store
            .save_regex(Game::Poe1, "boss", r#""cco""#, now + 3)
            .unwrap();
        let poe1 = store.saved_regexes(Game::Poe1).unwrap();
        assert_eq!(
            poe1.iter()
                .map(|saved| saved.name.as_str())
                .collect::<Vec<_>>(),
            ["boss", "farm"]
        );
        store.delete_saved_regex(updated).unwrap();
        let poe1 = store.saved_regexes(Game::Poe1).unwrap();
        assert_eq!(poe1.len(), 1);
        assert_eq!(poe1[0].name, "boss");
    }
}
