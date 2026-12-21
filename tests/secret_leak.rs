//! A real (wiremock) failing request must not put the cookie in the log file or the UI.
//!
//! Kept in its own integration-test binary so no other test can warm `tracing`'s global callsite
//! interest cache before the file subscriber is installed.

use std::path::PathBuf;

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use wealthytui::app::{AppState, History, StateMeta};
use wealthytui::errors::SyncError;
use wealthytui::hit::HitRegistry;
use wealthytui::icons::IconRuntime;
use wealthytui::model::{Game, PriceData, StashData, StashItem, StashTab, Timestamp};

fn render_status(status: String) -> String {
    let now: Timestamp = 1_800_000_000_000;
    let data = StashData {
        items: vec![StashItem {
            name: "Divine Orb".to_owned(),
            tab: "Currency".to_owned(),
            category: "Currency".to_owned(),
            quantity: 1,
            unit_price_chaos: 400.0,
            icon_url: None,
        }],
        tabs: vec![StashTab {
            id: "1".to_owned(),
            name: "Currency".to_owned(),
            colour: None,
            position: 0,
            item_count: 1,
            total_chaos: 400.0,
            stale: false,
            kind: None,
        }],
        synced_at: now,
        read_at: now,
        league: None,
    };
    let mut state = AppState::new(
        data,
        PriceData {
            chaos_per_divine: 400.0,
            prices: Default::default(),
            history: Default::default(),
            categories: Default::default(),
        },
        History::default(),
        StateMeta {
            source: "live".to_owned(),
            game: Game::Poe1,
            league: "Standard".to_owned(),
            database: PathBuf::from("/tmp/secret-leak.sqlite3"),
            snapshot_id: Some(0),
            synced_at: now,
            read_at: now,
            now,
        },
    );
    state.status_error = Some(status);
    let backend = TestBackend::new(110, 100);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    terminal
        .draw(|frame| {
            wealthytui::ui::render(&state, &mut hits, &mut IconRuntime::disabled(), frame)
        })
        .unwrap();
    terminal.backend().to_string()
}

#[test]
fn an_error_status_never_renders_a_secret() {
    let status =
        SyncError::Malformed("cookie=super-secret session=hidden".to_owned()).status_text();
    assert!(!status.contains("super-secret"), "{status}");
    let screen = render_status(status);
    assert!(screen.contains("ERROR"), "{screen}");
    assert!(!screen.contains("super-secret"), "{screen}");
    assert!(!screen.contains("hidden"), "{screen}");
}
