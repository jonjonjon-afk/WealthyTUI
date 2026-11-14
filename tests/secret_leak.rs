//! A real (wiremock) failing request must not put the cookie in the log file or the UI.
//!
//! Kept in its own integration-test binary so no other test can warm `tracing`'s global callsite
//! interest cache before the file subscriber is installed.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use stash_tui::app::{AppState, History, StateMeta};
use stash_tui::credentials::Secret;
use stash_tui::errors::SyncError;
use stash_tui::hit::HitRegistry;
use stash_tui::icons::IconRuntime;
use stash_tui::model::{Game, PriceData, StashData, StashItem, StashTab, Timestamp};
use stash_tui::providers::wealthy::{WealthyConfig, WealthyExileProvider};
use stash_tui::providers::{LoadRequest, StashProvider};

const SECRET: &str = "session=super-secret; other=hidden";

#[derive(Clone)]
struct FileWriter(Arc<Mutex<std::fs::File>>);

impl std::io::Write for FileWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.lock().unwrap().flush()
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for FileWriter {
    type Writer = FileWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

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
        },
        History::default(),
        StateMeta {
            source: "live".to_owned(),
            game: Game::Poe1,
            league: "Standard".to_owned(),
            database: PathBuf::from("/tmp/secret-leak.sqlite3"),
            snapshot_id: 0,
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
        .draw(|frame| stash_tui::ui::render(&state, &mut hits, &mut IconRuntime::disabled(), frame))
        .unwrap();
    terminal.backend().to_string()
}

#[test]
fn a_failing_request_keeps_the_cookie_out_of_the_log_and_the_ui() {
    use std::io::Write;
    use std::sync::mpsc;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("stash-tui.log");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .unwrap();
    let mut writer = FileWriter(Arc::new(Mutex::new(file)));
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(writer.clone())
        .finish();

    let (ready_tx, ready_rx) = mpsc::channel();
    let (stop_tx, stop_rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (uri, server) = runtime.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/stash"))
                .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });
        ready_tx.send(uri).unwrap();
        let _ = stop_rx.recv();
        drop(server);
    });
    let uri = ready_rx.recv().unwrap();

    tracing::subscriber::with_default(subscriber, || {
        let provider = WealthyExileProvider::new(WealthyConfig {
            game: Game::Poe1,
            allow_sync_post: false,
            base_url: uri,
            timeout: std::time::Duration::from_secs(2),
            re_read_delay: std::time::Duration::ZERO,
            site_sync_timeout: std::time::Duration::from_secs(5),
            price_threshold: None,
            cancel: None,
        })
        .unwrap()
        .with_cookie_header(Secret::new(SECRET));
        let clock = stash_tui::FakeClock::new(1_800_000_000_000);
        let request = LoadRequest {
            game: Game::Poe1,
            league: None,
            seed: 1,
            tabs: None,
        };
        let error = provider
            .load_stash(&request, &clock)
            .expect_err("500 must fail");
        let status = SyncError::from(error).status_text();
        assert!(!status.contains("super-secret"), "{status}");
        let screen = render_status(status);
        assert!(screen.contains("server error"), "{screen}");
        assert!(!screen.contains("super-secret"), "{screen}");
        assert!(!screen.contains("hidden"), "{screen}");
    });
    writer.flush().unwrap();
    let _ = stop_tx.send(());
    server.join().unwrap();

    let log = std::fs::read_to_string(&log_path).unwrap();
    assert!(log.contains("wealthy-exile"), "log was empty: {log:?}");
    assert!(!log.contains("super-secret"), "cookie leaked: {log}");
    assert!(
        !log.to_ascii_lowercase().contains("cookie="),
        "cookie header leaked: {log}"
    );
    assert!(!log.contains("hidden"), "cookie value leaked: {log}");
}
