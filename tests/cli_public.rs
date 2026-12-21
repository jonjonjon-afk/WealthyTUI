//! CLI integration for the temporary public PoE 2 source against wiremock servers.
//! No test touches the real network; all base URLs are overridden with env variables.

use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;
use wealthytui::model::Game;
use wealthytui::providers::PublicSettings;
use wealthytui::store::Store;
use wealthytui::trade2::Marker;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const LEAGUES: &str = r#"{"result":[
  {"id":"Synthetic League","realm":"poe2","text":"Synthetic League"},
  {"id":"Standard","realm":"poe2","text":"Standard"}
]}"#;
const SEARCH: &str = r#"{"id":"query-public","complexity":1,"result":["listing-1"],"total":1}"#;
const FETCH: &str = r#"{"result":[{
  "id":"listing-1",
  "listing":{
    "stash":{"name":"Currency"},
    "price":{"type":"~price","amount":1,"currency":"mirror"},
    "account":{"name":"Example#1234"}
  },
  "item":{
    "typeLine":"Divine Orb","baseType":"Divine Orb","stackSize":2,
    "icon":"https://web.poecdn.com/divine.png","frameType":5
  }
}]}"#;
const EXCHANGE_CURRENCY: &str = r#"{
  "core":{"primary":"divine","rates":{"chaos":10.0}},
  "items":[
    {"id":"divine","name":"Divine Orb","detailsId":"divine-orb","image":"/divine.png"},
    {"id":"chaos","name":"Chaos Orb","detailsId":"chaos-orb","image":"/chaos.png"}
  ],
  "lines":[{"id":"divine","primaryValue":1.0},{"id":"chaos","primaryValue":0.1}]
}"#;

struct FixtureServer {
    uri: String,
    stop: mpsc::Sender<()>,
    join: Option<thread::JoinHandle<()>>,
}

impl FixtureServer {
    fn start() -> Self {
        let (uri_tx, uri_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let join = thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
            runtime.block_on(async move {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .respond_with(|request: &Request| {
                        let path = request.url.path();
                        let query = request.url.query().unwrap_or("");
                        let body = if path == "/api/trade2/data/leagues" {
                            LEAGUES
                        } else if path.starts_with("/api/trade2/fetch/") {
                            FETCH
                        } else if path.contains("/exchange/current/overview")
                            && query.contains("type=Currency")
                        {
                            EXCHANGE_CURRENCY
                        } else {
                            r#"{"lines":[]}"#
                        };
                        ResponseTemplate::new(200).set_body_raw(body, "application/json")
                    })
                    .mount(&server)
                    .await;
                Mock::given(method("POST"))
                    .respond_with(
                        ResponseTemplate::new(200).set_body_raw(SEARCH, "application/json"),
                    )
                    .mount(&server)
                    .await;
                let _ = uri_tx.send(server.uri());
                while stop_rx.try_recv().is_err() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            });
        });
        let uri = uri_rx.recv().expect("server uri");
        Self {
            uri,
            stop: stop_tx,
            join: Some(join),
        }
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct Env {
    data: TempDir,
    config: TempDir,
    home: TempDir,
}

impl Env {
    fn new() -> Self {
        Self {
            data: TempDir::new().expect("tempdir"),
            config: TempDir::new().expect("tempdir"),
            home: TempDir::new().expect("tempdir"),
        }
    }

    fn public_db(&self) -> std::path::PathBuf {
        self.data.path().join("wealthytui/public.sqlite3")
    }

    fn command(&self, args: &[&str], server_uri: &str) -> std::process::Output {
        // `--db` keeps the test database in the temp dir on every OS: `directories` uses XDG on
        // Linux but OS known folders on Windows/macOS, which environment variables do not
        // redirect.
        Command::new(env!("CARGO_BIN_EXE_wealthytui"))
            .args(args)
            .arg("--db")
            .arg(self.public_db())
            .env("XDG_DATA_HOME", self.data.path())
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("HOME", self.home.path())
            .env("WEALTHYTUI_PUBLIC_BASE_URL", server_uri)
            .env("WEALTHYTUI_POENINJA_BASE_URL", server_uri)
            .env_remove("WEALTHY_EXILE_COOKIE_HEADER")
            .env_remove("WEALTHY_EXILE_COOKIE")
            .env_remove("WEALTHY_EXILE_TOKEN")
            .env_remove("GGG_API_CONTACT")
            .output()
            .expect("run binary")
    }
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn seed_public_settings(env: &Env, account: &str, marker: &Marker) {
    let db = env.public_db();
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    let store = Store::open(&db).expect("open public db");
    PublicSettings::save(&store, account, std::slice::from_ref(marker)).expect("save settings");
}

#[test]
fn public_poe2_dump_works_against_the_fixture_server_and_writes_public_sqlite3() {
    let server = FixtureServer::start();
    let env = Env::new();
    seed_public_settings(&env, "Example#1234", &Marker::mirror());
    let output = env.command(
        &["--source", "public", "--game", "poe2", "--dump"],
        &server.uri,
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    for expected in [
        "source=public",
        "game=poe2",
        "league=Synthetic League",
        "database:",
        "public.sqlite3",
        "Divine Orb",
        "Currency",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert!(
        !env.data.path().join("wealthytui/ggg.sqlite3").exists(),
        "a public dump must not create the GGG database"
    );
    let store = Store::open(&env.public_db()).expect("reopen public db");
    let points = store
        .points(Game::Poe2, "Synthetic League")
        .expect("points");
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].total_chaos, 20.0, "2 Divine Orb at 10c each");
    let snapshot = store
        .load_snapshot(points[0].id)
        .expect("load snapshot")
        .expect("snapshot row");
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(snapshot.items[0].quantity, 2);
    assert_eq!(snapshot.items[0].unit_price_chaos, 10.0);
}

#[test]
fn public_with_poe1_is_a_typed_error_and_creates_no_database() {
    let server = FixtureServer::start();
    let env = Env::new();
    let output = env.command(
        &["--source", "public", "--game", "poe1", "--dump"],
        &server.uri,
    );
    assert!(!output.status.success());
    let error = stderr(&output);
    assert!(error.contains("Path of Exile 2 only"), "{error}");
    assert!(!env.public_db().exists());
    assert!(!env.data.path().join("wealthytui/ggg.sqlite3").exists());
}

#[test]
fn ggg_plus_poe2_routes_to_the_public_database_and_provider() {
    let server = FixtureServer::start();
    let env = Env::new();
    seed_public_settings(&env, "Example#1234", &Marker::mirror());
    let output = env.command(
        &["--source", "ggg", "--game", "poe2", "--dump"],
        &server.uri,
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("source=public"), "{text}");
    assert!(text.contains("public.sqlite3"), "{text}");
    assert!(
        !env.data.path().join("wealthytui/ggg.sqlite3").exists(),
        "routed Ggg+PoE2 uses public.sqlite3, not ggg.sqlite3"
    );
}

#[test]
fn invalid_persisted_public_settings_are_ignored_with_a_readable_note() {
    let server = FixtureServer::start();
    let env = Env::new();
    seed_public_settings(&env, "Example#1234", &Marker::mirror());
    {
        let store = Store::open(&env.public_db()).expect("open public db");
        store
            .set_setting(
                wealthytui::providers::public::MARKERS_SETTING,
                Some("broken"),
            )
            .unwrap();
    }
    let output = env.command(&["--source", "public", "--dump"], &server.uri);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains("saved public marker is invalid"),
        "expected a readable note in:\n{text}"
    );
    assert!(text.contains("league=Synthetic League"), "{text}");
}
