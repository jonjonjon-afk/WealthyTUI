//! Thin shell: parse flags, pick a provider, store a snapshot, print a dump or run the TUI.
//! No business logic here.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;

use wealthytui::aggregate::{self, Range, RangeSummary};
use wealthytui::app::{Action, AppState, History, StateMeta};
use wealthytui::cli::{AuthCommand, Cli, Command, DbCommand, OauthCommand};
use wealthytui::compact;
use wealthytui::dump::{self, DumpContext};
use wealthytui::errors::SyncError;
use wealthytui::hit::HitRegistry;
use wealthytui::icons::IconRuntime;
use wealthytui::model::{Game, PriceData, Snapshot, Source, StashData};
use wealthytui::providers::ggg::{GggConfig, GggProvider};
use wealthytui::providers::{LoadRequest, MockProvider, ProviderError, for_source};
use wealthytui::store::Store;
use wealthytui::sync::{self, SyncConfig, SyncOutcome};
use wealthytui::{Clock, FakeClock, SystemClock, demo, logging, paths, terminal, tui};

fn main() -> ExitCode {
    // Rename the old stash-tui config/data directories before logging creates the new ones.
    paths::migrate_legacy();
    // Keep the worker guard alive for the whole process.
    let _log_guard = logging::init();
    let cli = Cli::parse();

    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            // Before any TUI is entered (or after it has been restored), stderr is safe.
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// The tab ids a sync should read, from the saved tracker.
///
/// `None` means "read every tab": `--all-tabs`, or a non-official source. On the official source
/// the tracker is authoritative, so an empty selection is `Some(vec![])` and reads **no** tabs —
/// the user has to choose tabs in the tracker first. A league that is not explicit uses the most
/// recent stored snapshot's league so the selection follows what the UI shows.
fn tracked_tab_filter(
    database: &std::path::Path,
    source: Source,
    game: Game,
    requested_league: Option<&str>,
    all_tabs: bool,
) -> Result<Option<Vec<String>>, anyhow::Error> {
    if all_tabs || source != Source::Ggg {
        return Ok(None);
    }
    if !database.exists() {
        // Fresh database: nothing has been tracked yet. `None` reads every tab, which on a large
        // account is hundreds of requests; the official provider answers an empty filter with the
        // tab list only (one request) and `NoTrackedTabs`, so the tracker can be filled.
        return Ok(Some(Vec::new()));
    }
    let store = Store::open(database)?;
    let league = match requested_league {
        Some(league) => league.to_owned(),
        None => match store.latest_league(game)? {
            Some(league) => league,
            // No snapshot yet: the league is unknown, so nothing can be tracked for it.
            None => return Ok(Some(Vec::new())),
        },
    };
    Ok(Some(
        store
            .tracked_tabs(game, &league)?
            .into_iter()
            .map(|tab| tab.id)
            .collect(),
    ))
}

/// The tracked ids for this exact league, for both the first sync and the tracker.
fn keep_tracker_selection(
    database: &std::path::Path,
    source: Source,
    game: Game,
    league: &str,
) -> Result<Option<Vec<String>>, anyhow::Error> {
    if source != Source::Ggg {
        return Ok(None);
    }
    if !database.exists() {
        return Ok(Some(Vec::new()));
    }
    let store = Store::open(database)?;
    Ok(Some(
        store
            .tracked_tabs(game, league)?
            .into_iter()
            .map(|tab| tab.id)
            .collect(),
    ))
}

/// `wealthytui tabs [--league <L>]`: list the league's tabs and the tracked ones.
fn run_tabs(cli: &Cli, ggg: &GggConfig, database: &std::path::Path) -> Result<ExitCode> {
    let game = Game::from(cli.game);
    let config = ggg.clone();
    let provider = GggProvider::new(config)?;
    let visible = provider
        .tab_list(game, cli.league.as_deref(), SystemClock.now())
        .map_err(|error| match error {
            ProviderError::SessionExpired { .. } => {
                anyhow::anyhow!("official GGG login required; run `wealthytui auth oauth login`")
            }
            other => anyhow::Error::from(other),
        })?;
    let store = Store::open(database)?;
    let tracked: Vec<String> = store
        .tracked_tabs(game, &visible.league)?
        .into_iter()
        .map(|tab| tab.id)
        .collect();
    let tracker = wealthytui::tabs::TabTracker::from_available(&visible.tabs, &tracked);
    // Assemble the whole listing first: printing line by line would panic on a closed pipe
    // (`wealthytui tabs | head`).
    let mut out = String::new();
    out.push_str(&format!(
        "league={} tabs={} tracked={}\n",
        visible.league,
        visible.tabs.len(),
        tracker.tracked_count()
    ));
    for tab in &tracker.tabs {
        out.push_str(&format!(
            "{} {:<10} {:<28} {}\n",
            if tab.tracked { ">" } else { " " },
            tab.id,
            truncate_name(&tab.name, 28),
            tab.kind
        ));
    }
    if tracker.tracked_count() == 0 {
        out.push_str("nothing tracked: syncs read no tabs (tick tabs in the TUI with T)\n");
    }
    print!("{out}");
    Ok(ExitCode::SUCCESS)
}

fn truncate_name(name: &str, width: usize) -> String {
    if name.chars().count() <= width {
        name.to_owned()
    } else {
        let mut text: String = name.chars().take(width.saturating_sub(1)).collect();
        text.push('…');
        text
    }
}

fn oauth_contact(flag: Option<String>) -> Option<String> {
    flag.or_else(|| std::env::var("GGG_API_CONTACT").ok())
        .filter(|contact| !contact.trim().is_empty())
}

fn oauth_token_path() -> Result<PathBuf> {
    wealthytui::oauth::default_token_path()
        .context("could not determine the config directory for the GGG OAuth token")
}

fn oauth_contact_path() -> Result<PathBuf> {
    wealthytui::oauth::default_contact_path()
        .context("could not determine the config directory for the GGG OAuth contact")
}

/// Ask for the GGG User-Agent contact when no flag, environment value, saved contact or
/// compiled-in default is available.
fn prompt_oauth_contact() -> Result<String> {
    if !std::io::stdin().is_terminal() {
        bail!(
            "a contact is required for the GGG API User-Agent; pass --oauth-contact <email> \
             or set GGG_API_CONTACT"
        );
    }
    print!("Path of Exile API contact email (used in the User-Agent): ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let contact = line.trim().to_owned();
    if contact.is_empty() {
        bail!("a contact is required; run the app again and enter an email address");
    }
    Ok(contact)
}

/// Open the GGG browser login when the saved token is missing, expired or lacks the stash scope.
///
/// This is the normal first-run path, so users do not need to know the `auth oauth login`
/// subcommand. A valid token makes this a no-op. The User-Agent contact is reused from the flag,
/// the environment, the token file or the saved contact file; it is asked for at most once.
fn ensure_tui_login(
    source: Source,
    config: &mut wealthytui::oauth::OAuthConfig,
    contact: Option<String>,
    token_path: &std::path::Path,
    contact_path: &std::path::Path,
    default_contact: &str,
    timeout_secs: u64,
) -> Result<()> {
    if source != Source::Ggg {
        return Ok(());
    }
    let now = SystemClock.now();
    let tokens = match wealthytui::oauth::ensure_access_token(config, token_path, now) {
        Ok(tokens) => Some(tokens),
        Err(
            wealthytui::oauth::OAuthError::Missing
            | wealthytui::oauth::OAuthError::Expired
            | wealthytui::oauth::OAuthError::Malformed(_)
            | wealthytui::oauth::OAuthError::Config(_),
        ) => None,
        Err(wealthytui::oauth::OAuthError::InsecurePermissions { path }) => {
            bail!(
                "the OAuth token file {} is accessible by other users; chmod 600 it",
                path.display()
            );
        }
        Err(error) => {
            // A network/server failure is not an auth failure: let the app report it after start.
            tracing::warn!(error = %error, "could not validate the saved OAuth token");
            return Ok(());
        }
    };
    let needs_login = tokens
        .as_ref()
        .is_none_or(|tokens| !tokens.has_scope("account:stashes"));
    if !needs_login {
        return Ok(());
    }

    let contact = match wealthytui::oauth::resolve_contact(
        contact,
        token_path,
        contact_path,
        default_contact,
    )? {
        Some(contact) => contact,
        None => {
            let contact = prompt_oauth_contact()?;
            wealthytui::oauth::save_contact(contact_path, &contact)?;
            contact
        }
    };
    config.contact = contact;
    println!("WealthyTUI needs to connect to Path of Exile.");
    println!("Opening your browser for the GGG login…");
    let result = wealthytui::oauth::login(
        config,
        token_path,
        Duration::from_secs(timeout_secs),
        |phase| {
            // The URL is only useful when the browser did not open; the browser error path prints
            // its own instructions. Keep the normal first-run output short.
            if !phase.starts_with("Authorization URL") && !phase.starts_with("Waiting") {
                println!("{phase}");
            }
        },
    )?;
    if let Some(username) = &result.tokens.username {
        println!("Logged in as {username}.");
    }
    println!("Login saved. Starting WealthyTUI…");
    Ok(())
}

fn run_auth_oauth_login(
    contact: Option<String>,
    client_id: &str,
    redirect_uri: &str,
    timeout_secs: u64,
) -> Result<ExitCode> {
    let token_path = oauth_token_path()?;
    let contact_path = oauth_contact_path()?;
    let contact = match wealthytui::oauth::resolve_contact(
        contact,
        &token_path,
        &contact_path,
        wealthytui::oauth::DEFAULT_CONTACT,
    )? {
        Some(contact) => contact,
        None => {
            let contact = prompt_oauth_contact()?;
            wealthytui::oauth::save_contact(&contact_path, &contact)?;
            contact
        }
    };
    let mut config = wealthytui::oauth::OAuthConfig::new(contact);
    config.client_id = client_id.to_owned();
    config.redirect_uri = redirect_uri.to_owned();
    let result = wealthytui::oauth::login(
        &config,
        &token_path,
        Duration::from_secs(timeout_secs),
        |phase| println!("{phase}"),
    )?;
    if let Some(username) = &result.tokens.username {
        println!("Logged in as {username}");
    }
    println!("Granted scopes: {}", result.tokens.scope);
    println!("Session saved to {}", result.saved_path.display());
    if !result.tokens.has_scope("account:stashes") {
        println!("warning: account:stashes was not granted; stash reads will fail with HTTP 403");
    }
    Ok(ExitCode::SUCCESS)
}

fn run_auth_oauth_check(
    contact: Option<String>,
    client_id: &str,
    game: Game,
    league: Option<&str>,
) -> Result<ExitCode> {
    let mut config = wealthytui::oauth::OAuthConfig::new(contact.unwrap_or_default());
    config.client_id = client_id.to_owned();
    let ggg = GggConfig::new(config)?;
    let token_path = ggg.token_path.clone();
    match wealthytui::oauth::load_tokens(&token_path) {
        Ok(None) => {
            println!("NO_CREDENTIAL");
            return Ok(ExitCode::FAILURE);
        }
        Ok(Some(_)) => {}
        Err(error) => {
            println!("UNEXPECTED {error}");
            return Ok(ExitCode::FAILURE);
        }
    }
    let provider = GggProvider::new(ggg)?;
    match provider.check(game, SystemClock.now(), league) {
        Ok(check) => {
            println!(
                "OK game={} user={} league={} tabs={} scopes={}",
                game.as_str(),
                check.username.as_deref().unwrap_or("-"),
                check.league,
                check.tabs,
                check.scope
            );
            for rule in &check.rate_limits {
                println!(
                    "rate-limit: {} {}/{}/{} state {}/{}/{}",
                    rule.name,
                    rule.max_hits,
                    rule.period_secs,
                    rule.restricted_secs,
                    rule.current_hits,
                    rule.state_period_secs,
                    rule.active_restriction_secs
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(ProviderError::SessionExpired { .. }) => {
            println!("EXPIRED");
            Ok(ExitCode::FAILURE)
        }
        Err(ProviderError::Forbidden { detail, .. }) => {
            println!("FORBIDDEN {detail}");
            Ok(ExitCode::FAILURE)
        }
        Err(other) => {
            println!("UNEXPECTED {other}");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn run_auth_oauth_logout() -> Result<ExitCode> {
    let path = oauth_token_path()?;
    match std::fs::remove_file(&path) {
        Ok(()) => println!("removed {}", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("NO_SAVED_TOKEN");
        }
        Err(error) => {
            return Err(error).with_context(|| format!("could not remove {}", path.display()));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run_db_compact(database: Option<&std::path::Path>, apply: bool) -> Result<ExitCode> {
    let path = match database {
        Some(path) => path.to_path_buf(),
        // Maintenance targets the real database by default; pass --db for anything else.
        None => paths::database_path(Source::Live, None)?,
    };
    if !path.exists() {
        bail!("database {} does not exist", path.display());
    }
    let before_size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    let now = SystemClock.now();
    let store = Store::open(&path)?;
    let plan = compact::plan(&store, now)?;

    println!("database: {}", path.display());
    println!("size_before_bytes: {before_size}");
    println!("snapshots: {}", plan.snapshots);
    println!(
        "detail: keep {} snapshots, drop {} snapshots ({} item rows)",
        plan.detail_keep, plan.detail_drop, plan.item_rows
    );
    if !apply {
        println!("dry run: pass --apply to compact");
        return Ok(ExitCode::SUCCESS);
    }
    if plan.item_rows == 0 {
        println!("nothing to compact");
        return Ok(ExitCode::SUCCESS);
    }

    drop(store);
    let backup = compact::backup_path(&path, now);
    std::fs::copy(&path, &backup).with_context(|| {
        format!(
            "could not back up {} to {}",
            path.display(),
            backup.display()
        )
    })?;
    println!("backup: {}", backup.display());

    let mut store = Store::open(&path)?;
    let deleted = compact::apply(&mut store, &plan)?;
    store.vacuum()?;
    let after_size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    println!("deleted_item_rows: {deleted}");
    println!("size_after_bytes: {after_size}");
    println!("compacted");
    Ok(ExitCode::SUCCESS)
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command.clone() {
        Some(Command::Auth {
            action: AuthCommand::Check | AuthCommand::Login | AuthCommand::Logout,
        }) => {
            bail!("the Wealthy Exile auth commands are archived; use `wealthytui auth oauth login`")
        }
        Some(Command::Auth {
            action: AuthCommand::Oauth { action },
        }) => {
            let contact = oauth_contact(cli.oauth_contact.clone());
            return match action {
                OauthCommand::Login => run_auth_oauth_login(
                    contact,
                    &cli.oauth_client_id,
                    &cli.oauth_redirect,
                    cli.login_timeout,
                ),
                OauthCommand::Check => run_auth_oauth_check(
                    contact,
                    &cli.oauth_client_id,
                    Game::from(cli.game),
                    cli.league.as_deref(),
                ),
                OauthCommand::Logout => run_auth_oauth_logout(),
            };
        }
        Some(Command::Db {
            action: DbCommand::Compact { apply },
        }) => return run_db_compact(cli.db.as_deref(), apply),
        Some(Command::Tabs) => {
            let mut oauth_config = wealthytui::oauth::OAuthConfig::new(
                oauth_contact(cli.oauth_contact.clone()).unwrap_or_default(),
            );
            oauth_config.client_id = cli.oauth_client_id.clone();
            let ggg = GggConfig::new(oauth_config)?;
            let database = paths::database_path(Source::Ggg, cli.db.as_deref())?;
            return run_tabs(&cli, &ggg, &database);
        }
        None => {}
    }

    let game = Game::from(cli.game);
    let source = Source::from(cli.source);
    let mut oauth_config = wealthytui::oauth::OAuthConfig::new(
        oauth_contact(cli.oauth_contact.clone()).unwrap_or_default(),
    );
    oauth_config.client_id = cli.oauth_client_id.clone();
    let ggg = if source == Source::Ggg {
        GggConfig::new(oauth_config)?
    } else {
        // Non-GGG sources must keep working even when no config directory is resolvable.
        GggConfig {
            oauth: oauth_config,
            ..GggConfig::default()
        }
    };
    let request = LoadRequest {
        game,
        league: cli.league.clone(),
        seed: cli.seed,
        tabs: None,
    };

    if cli.demo_history.is_some() && source != Source::Mock {
        bail!("--demo-history only works with --source mock");
    }
    if cli.mock_divine_rate.is_some() && source != Source::Mock {
        bail!("--mock-divine-rate only works with --source mock");
    }
    if cli.mock_items != wealthytui::providers::mock::DEFAULT_MOCK_ITEMS && source != Source::Mock {
        bail!("--mock-items only works with --source mock");
    }
    // The site-sync flag only ever applied to Wealthy Exile.
    if cli.no_site_sync && source != Source::Live {
        bail!("--no-site-sync only applies to --source live");
    }
    if cli
        .db
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        bail!("--db must not be empty");
    }

    tracing::info!(
        game = %game,
        source = %source,
        league = request.league(),
        seed = cli.seed,
        dump = cli.dump,
        demo_history = ?cli.demo_history,
        mock_divine_rate = ?cli.mock_divine_rate,
        db = ?cli.db,
        inject_fault = ?cli.inject_fault,
        no_icons = cli.no_icons,
        "starting wealthytui"
    );

    let wall_now = SystemClock.now();
    let now = if cli.demo_history.is_some() {
        demo::align(wall_now)
    } else {
        wall_now
    };
    let database = paths::database_path(source, cli.db.as_deref())?;
    let league = request.league().to_owned();
    let site_sync = !cli.no_site_sync;

    // Tracked tabs are per game and league. The saved league is only known after the database
    // exists for the TUI path; the dump path resolves it from the provider below.
    let mut request = request;
    if let Some(tabs) = tracked_tab_filter(
        &database,
        source,
        game,
        request.league.as_deref(),
        cli.all_tabs,
    )? {
        request.tabs = Some(tabs);
    }
    let sync_config = SyncConfig {
        source,
        request: request.clone(),
        database: database.clone(),
        league: league.clone(),
        fault: cli.inject_fault.map(|fault| fault.fault()),
        delay: Duration::from_secs_f64(cli.mock_sync_delay),
        mock_rate: cli.mock_divine_rate,
        mock_items: cli.mock_items,
        confirm_total: None,
        allow_sync_post: site_sync,
        price_threshold: None,
        preloaded_stash: None,
        cancel: None,
        ggg: ggg.clone(),
        regex_data: cli.regex_data.clone(),
    };
    if cli.dump {
        // The non-interactive dump path stays read-only; only a manual TUI Sync triggers the
        // site's full sync.
        let providers = for_source(
            source,
            cli.seed,
            cli.mock_divine_rate,
            cli.mock_items,
            game,
            false,
            None,
            None,
            ggg.clone(),
        )?;
        let clock: Box<dyn Clock> = if cli.demo_history.is_some() {
            Box::new(FakeClock::new(now))
        } else {
            Box::new(SystemClock)
        };
        let stash = match providers.stash.load_stash(&request, clock.as_ref()) {
            Ok(stash) => stash,
            Err(ProviderError::NoTrackedTabs { .. }) => {
                // Nothing is tracked yet, so the provider only read the tab list. Print it and
                // stop: a dump of "no tabs" would be misleading.
                let provider = GggProvider::new(ggg.clone())?;
                let list = provider.tab_list(game, request.league.as_deref(), SystemClock.now())?;
                let mut out = String::new();
                out.push_str(&format!(
                    "league={} tabs={} — nothing tracked yet\n",
                    list.league,
                    list.tabs.len()
                ));
                for tab in &list.tabs {
                    out.push_str(&format!("  {:<12} {:<40} {}\n", tab.id, tab.name, tab.kind));
                }
                out.push_str("track up to 10 tabs in the app or with `wealthytui tabs`\n");
                print!("{out}");
                return Ok(ExitCode::SUCCESS);
            }
            Err(ProviderError::SessionExpired { .. }) if source == Source::Ggg => {
                return Err(anyhow::anyhow!(
                    "official GGG login required; run `wealthytui auth oauth login`"
                ));
            }
            Err(other) => return Err(anyhow::Error::from(other)),
        };
        let league = sync::effective_league(
            request.league.as_deref(),
            stash.league.as_deref(),
            request.league(),
        );
        let price_request = LoadRequest {
            league: Some(league.clone()),
            tabs: None,
            ..request.clone()
        };
        let prices = providers.prices.load_prices(&price_request)?;
        let mut store = Store::open(&database)?;
        if let Some(days) = cli.demo_history {
            let mock = MockProvider::with_options(cli.seed, cli.mock_divine_rate, cli.mock_items);
            demo::backfill(&mut store, &mock, &request, now, days)?;
        }
        let live = providers.stash.name() == "wealthy-exile";
        // Wealthy Exile observations are stamped with its own lastSynced.
        let snapshot_at = if live { stash.synced_at } else { stash.read_at };
        let snapshot = Snapshot {
            id: None,
            taken_at: snapshot_at,
            game,
            league: league.clone(),
            divine_rate_chaos: prices.chaos_per_divine,
            items: stash.items.clone(),
            tabs: stash.tabs.clone(),
            partial: false,
        };
        let (snapshot_id, note) = if live {
            match sync::write_snapshot_if_new(
                &mut store,
                &stash,
                &prices,
                snapshot_at,
                game,
                &league,
                false,
            )? {
                sync::SnapshotWrite::Written(id) => (id, None),
                sync::SnapshotWrite::AlreadyCurrent(id) => (
                    id,
                    Some(format!(
                        "no new data from Wealthy Exile since {}",
                        wealthytui::timefmt::format_utc(snapshot_at)
                    )),
                ),
            }
        } else {
            let id = store.save_snapshot(&snapshot)?;
            if let Err(error) = store.replace_price_history_refs(game, &league, &prices.history) {
                tracing::warn!(%error, "could not store price-history metadata");
            }
            (id, None)
        };
        let points = store.points(game, &league)?;
        let observed_at = stash.read_at;
        let summaries: Vec<RangeSummary> = Range::ALL
            .iter()
            .map(|range| aggregate::summarize(&points, *range, observed_at))
            .collect();
        let rendered = dump::render(&DumpContext {
            data: &stash,
            chaos_per_divine: prices.chaos_per_divine,
            source: providers.stash.name(),
            game,
            league: &league,
            database: &database,
            snapshot_id,
            snapshot_taken_at: snapshot_at,
            now: observed_at,
            summaries: &summaries,
            note: note.as_deref(),
        });
        let mut stdout = std::io::stdout();
        stdout.write_all(rendered.as_bytes())?;
        stdout.flush()?;
        return Ok(ExitCode::SUCCESS);
    }

    if !std::io::stdout().is_terminal() {
        bail!("stdout is not a terminal; use --dump for non-interactive output");
    }

    // First launch (or an invalid saved session) should just open the GGG consent page instead of
    // asking the user to know the `auth oauth login` subcommand.
    let mut login_config = ggg.oauth.clone();
    let token_path = oauth_token_path()?;
    let contact_path = oauth_contact_path()?;
    ensure_tui_login(
        source,
        &mut login_config,
        oauth_contact(cli.oauth_contact.clone()),
        &token_path,
        &contact_path,
        wealthytui::oauth::DEFAULT_CONTACT,
        cli.login_timeout,
    )?;

    let mut store = Store::open(&database)?;
    let price_threshold = store
        .setting(wealthytui::app::PRICE_THRESHOLD_SETTING)?
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0);
    let mut sync_config = sync_config;
    sync_config.price_threshold = price_threshold;
    if let Some(days) = cli.demo_history {
        let mock = MockProvider::with_options(cli.seed, cli.mock_divine_rate, cli.mock_items);
        demo::backfill(&mut store, &mock, &request, now, days)?;
    }

    let mut league = league;
    if request.league.is_none()
        && let Some(stored) = store.latest_league(game)?
    {
        league = stored;
    }
    // Loading existing data at startup must not trigger a site sync; only the manual Sync action
    // does that.
    let initial_config = SyncConfig {
        allow_sync_post: false,
        ..sync_config.clone()
    };
    // An explicit --league stays authoritative for both the tracker and the first sync.
    sync_config.request.tabs = keep_tracker_selection(&database, source, game, &league)?;
    let latest = store.latest_snapshot(game, &league)?;
    let (data, mut prices, synced_at, read_at, snapshot_id, league, initial_error) = match latest {
        Some(snapshot) => {
            let data = StashData {
                items: snapshot.items,
                tabs: snapshot.tabs,
                synced_at: snapshot.taken_at,
                read_at: snapshot.taken_at,
                league: Some(snapshot.league.clone()),
            };
            let prices = PriceData {
                chaos_per_divine: snapshot.divine_rate_chaos,
                prices: Default::default(),
                history: Default::default(),
            };
            (
                data,
                prices,
                snapshot.taken_at,
                snapshot.taken_at,
                snapshot.id,
                snapshot.league,
                None,
            )
        }
        None => match sync::run_sync(&initial_config, now, &SystemClock, None) {
            SyncOutcome::Success {
                snapshot_id,
                league,
                data,
                prices,
                ..
            } => {
                let (synced_at, read_at) = (data.synced_at, data.read_at);
                (
                    data,
                    prices,
                    synced_at,
                    read_at,
                    Some(snapshot_id),
                    league,
                    None,
                )
            }
            SyncOutcome::NoNewData {
                snapshot_id,
                league,
                data,
                prices,
                taken_at,
                ..
            } => {
                let read_at = data.read_at;
                (
                    data,
                    prices,
                    taken_at,
                    read_at,
                    Some(snapshot_id),
                    league,
                    None,
                )
            }
            SyncOutcome::Failed(error) => (
                StashData {
                    items: Vec::new(),
                    tabs: Vec::new(),
                    synced_at: now,
                    read_at: now,
                    league: Some(league.clone()),
                },
                PriceData {
                    chaos_per_divine: 1.0,
                    prices: Default::default(),
                    history: Default::default(),
                },
                now,
                now,
                None,
                league.clone(),
                Some(error),
            ),
            SyncOutcome::Suspicious { .. } => (
                StashData {
                    items: Vec::new(),
                    tabs: Vec::new(),
                    synced_at: now,
                    read_at: now,
                    league: Some(league.clone()),
                },
                PriceData {
                    chaos_per_divine: 1.0,
                    prices: Default::default(),
                    history: Default::default(),
                },
                now,
                now,
                None,
                league.clone(),
                Some(SyncError::Suspicious),
            ),
            SyncOutcome::Cancelled => bail!("initial sync was cancelled"),
        },
    };

    // Restore the poe.ninja history locations saved with the last sync; the popup must still work
    // after a restart without re-reading every overview.
    prices.history = store.price_history_refs(game, &league).unwrap_or_default();
    if prices.history.is_empty() && source == Source::Ggg && !data.items.is_empty() {
        // Upgrade bridge: a snapshot written before history metadata existed can still use the
        // overview responses already cached on disk. This is local-only and one-time; the next
        // sync writes fresh refs.
        let provider = wealthytui::providers::poeninja::PoeNinjaProvider::new(game, None);
        prices.history = provider.cached_history_refs(&data.items);
        if !prices.history.is_empty()
            && let Err(error) = store.replace_price_history_refs(game, &league, &prices.history)
        {
            tracing::warn!(%error, "could not store recovered price-history metadata");
        }
    }

    // Seed the tracker from the stored selection and the tabs in the current data, so the popup
    // works before the first sync with an explicit league.
    let available: Vec<wealthytui::tabs::AvailableTab> = data
        .tabs
        .iter()
        .map(wealthytui::tabs::AvailableTab::from_stash_tab)
        .collect();
    let stored_tracks: Vec<String> = store
        .tracked_tabs(game, &league)?
        .into_iter()
        .map(|tab| tab.id)
        .collect();
    let tracker = wealthytui::tabs::TabTracker::from_available(&available, &stored_tracks);
    let points: Vec<_> = store.points(game, &league)?;
    let tab_points = store.tab_points(game, &league)?;
    let gains = store.hourly_gains(game, &league)?;
    let mut state = AppState::new(
        data,
        prices,
        History {
            all: points,
            by_tab: tab_points,
            gains,
        },
        StateMeta {
            source: source.as_str().to_owned(),
            game,
            league,
            database,
            snapshot_id,
            synced_at,
            read_at,
            now,
        },
    );
    state.site_sync = site_sync;
    state.price_threshold = price_threshold;
    state.tracker = tracker;
    let had_initial_error = initial_error.is_some();
    if let Some(error) = initial_error {
        state.status_error = Some(error.status_text());
        if error == SyncError::AuthExpired {
            // Only the official source is live now.
            state.status_error =
                Some("Path of Exile login required — run `wealthytui auth oauth login`".to_owned());
        }
    }
    if sync_config.fault.is_some() {
        // Fault demos load the last good snapshot first, then trigger the failing sync.
        wealthytui::app::update(&mut state, Action::Sync);
    }
    if source == Source::Ggg && stored_tracks.is_empty() {
        // Nothing tracked yet: open the tracker straight away so the first thing the user sees is
        // "pick your tabs" (the TUI loop fetches the league and tab list).
        state.tracker_open = true;
        state.tracker_refresh_requested = true;
        if had_initial_error {
            // The start-up sync could not read anything, but the tracker may still be able to
            // list the tabs (for example right after a fresh login). Keep the reason visible
            // inside the popup instead of as an error that hides it.
            state.status_message = Some("No tabs tracked yet — choose up to 10 below".to_owned());
        }
    }

    state.pending_update_check =
        !cli.no_update_check && std::env::var_os("WEALTHYTUI_NO_UPDATE_CHECK").is_none();

    let mut hits: HitRegistry<Action> = HitRegistry::new();
    // Query the graphics protocol before the alternate screen is entered.
    let mut icons = if cli.no_icons {
        IconRuntime::disabled()
    } else {
        IconRuntime::detect(paths::data_dir().map(|dir| dir.join("cache").join("icons")))
    };
    if state.game == Game::Poe1 {
        icons.prefetch(
            wealthytui::poe1_gem_icons::all_urls(),
            wealthytui::icons::IconSize::row(),
        );
    }
    let mut session = terminal::Session::init().context("could not initialise the terminal")?;
    let result = tui::run(
        &mut session.terminal,
        &mut state,
        &mut hits,
        &mut icons,
        &mut store,
        sync_config,
    );
    // Restore the terminal before reporting any error to stderr.
    drop(session);
    result.context("TUI session failed")?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wealthytui::oauth::{OAuthConfig, StoredTokens};

    fn config() -> OAuthConfig {
        let mut config = OAuthConfig::new("tester@example.invalid");
        config.client_id = "test-client".to_owned();
        config
    }

    #[test]
    fn a_valid_token_skips_the_browser_login() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        let tokens = StoredTokens {
            access_token: "access".to_owned(),
            refresh_token: None,
            expires_at: SystemClock.now() + 3_600_000,
            scope: "account:leagues account:stashes".to_owned(),
            username: Some("Tester".to_owned()),
            client_id: "test-client".to_owned(),
            contact: "tester@example.invalid".to_owned(),
            token_type: Some("bearer".to_owned()),
        };
        wealthytui::oauth::save_tokens(&path, &tokens).unwrap();
        ensure_tui_login(
            Source::Ggg,
            &mut config(),
            None,
            &path,
            &dir.path().join("oauth-contact"),
            "",
            1,
        )
        .expect("a valid token should not open a browser");
    }

    #[test]
    fn a_missing_token_asks_for_login_instead_of_starting_the_tui() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        let error = ensure_tui_login(
            Source::Ggg,
            &mut config(),
            None,
            &path,
            &dir.path().join("oauth-contact"),
            "",
            1,
        )
        .expect_err("a missing token must not start the app silently");
        assert!(
            error.to_string().contains("contact") || error.to_string().contains("login"),
            "{error}"
        );
    }

    #[test]
    fn non_official_sources_do_not_touch_the_token() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        ensure_tui_login(
            Source::Mock,
            &mut config(),
            None,
            &path,
            &dir.path().join("oauth-contact"),
            "",
            1,
        )
        .expect("mock does not need a login");
        assert!(!path.exists());
    }
}
