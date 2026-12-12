//! Thin shell: parse flags, pick a provider, store a snapshot, print a dump or run the TUI.
//! No business logic here.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;

use wealthytui::cli::{AuthCommand, Cli, Command, DbCommand, OauthCommand};
use wealthytui::compact;
use wealthytui::model::{Game, Source};
use wealthytui::providers::ProviderError;
use wealthytui::providers::ggg::{GggConfig, GggProvider};
use wealthytui::store::Store;
use wealthytui::{Clock, SystemClock, logging, paths};

mod startup;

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

/// `wealthytui screen-check`: offline corpus reader. No database, no network.
fn run_screen_check(
    captures: Option<PathBuf>,
    expected: Option<PathBuf>,
    debug: Option<PathBuf>,
) -> Result<ExitCode> {
    let captures = captures
        .or_else(|| std::env::var_os("WEALTHYTUI_SCREEN_TABS").map(PathBuf::from))
        .context("pass --captures <DIR> or set WEALTHYTUI_SCREEN_TABS")?;
    let options = wealthytui::screen::corpus::CorpusOptions {
        captures,
        expected,
        debug,
    };
    let report = wealthytui::screen::corpus::run(&options, SystemClock.now())?;
    print!("{}", report.text);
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
        Some(Command::ScreenCheck {
            captures,
            expected,
            debug,
        }) => return run_screen_check(captures, expected, debug),
        None => {}
    }

    startup::Launch::prepare(cli)?.run()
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
