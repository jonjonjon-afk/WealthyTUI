//! Command-line surface. Parsing only; no I/O.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::model::{Game, Source};

/// Path of Exile stash wealth in Divine Orbs.
#[derive(Debug, Parser)]
#[command(name = "wealthytui", version, about, long_about = None)]
pub struct Cli {
    /// Optional subcommand. The default is the TUI (or `--dump`).
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Game whose stash and prices to use.
    #[arg(long, global = true, value_enum, default_value = "poe1")]
    pub game: GameArg,

    /// Where the data comes from.
    #[arg(long, value_enum, default_value = "ggg")]
    pub source: SourceArg,

    /// League id (for example "Forbidden Rites"). Defaults to the current league.
    #[arg(long, global = true, value_name = "LEAGUE")]
    pub league: Option<String>,

    /// Seed for the deterministic mock source.
    #[arg(long, default_value_t = 1337)]
    pub seed: u64,

    /// Number of mock items (catalogue repeats with unique names above 28).
    #[arg(long, default_value_t = 28, value_parser = parse_mock_items)]
    pub mock_items: usize,

    /// Override the mock chaos-per-divine rate (e.g. 394 to see both formatting branches).
    #[arg(long, value_name = "CHAOS", value_parser = parse_divine_rate)]
    pub mock_divine_rate: Option<f64>,

    /// Backfill mock history, e.g. 30d (accepted: 1..=365 days).
    #[arg(long, value_name = "WINDOW", value_parser = parse_demo_window)]
    pub demo_history: Option<u32>,

    /// Database file. Defaults to one file per --source under the platform data dir.
    #[arg(long, value_name = "PATH")]
    pub db: Option<PathBuf>,

    /// Folder with tablet.json/waystone.json for the offline regex builder.
    #[arg(long, global = true, value_name = "DIR")]
    pub regex_data: Option<PathBuf>,

    /// Make the mock source misbehave on demand.
    #[arg(long, value_enum, value_name = "KIND")]
    pub inject_fault: Option<FaultArg>,

    /// Delay each mock sync by this many seconds (responsiveness tests).
    #[arg(long, default_value_t = 0.0, value_parser = parse_sync_delay)]
    pub mock_sync_delay: f64,

    /// Archived Wealthy Exile option; only valid with the archived --source live.
    #[arg(long)]
    pub no_site_sync: bool,

    /// Read one PNG instead of the game window (screen source only).
    #[arg(long, value_name = "PNG")]
    pub screen_fixture: Option<PathBuf>,

    /// WM_CLASS or window title to capture (screen source only).
    #[arg(long, value_name = "TEXT")]
    pub screen_window: Option<String>,

    /// Write a raw frame, overlay and JSON report for every screen scan (screen source only).
    #[arg(long, value_name = "DIR")]
    pub screen_debug: Option<PathBuf>,

    /// Zen profile directory for browser login (default: detect the active profile).
    #[arg(long, value_name = "PATH")]
    pub zen_profile: Option<PathBuf>,

    /// Contact string for the GGG API User-Agent (required by `auth oauth login`).
    /// Can also be supplied with the GGG_API_CONTACT environment variable.
    #[arg(long, global = true, value_name = "CONTACT")]
    pub oauth_contact: Option<String>,

    /// GGG OAuth client id (default: the registered public client).
    #[arg(
        long,
        global = true,
        value_name = "ID",
        default_value = crate::oauth::DEFAULT_CLIENT_ID
    )]
    pub oauth_client_id: String,

    /// Local redirect URI registered for the OAuth client.
    #[arg(
        long,
        global = true,
        value_name = "URL",
        default_value = crate::oauth::DEFAULT_REDIRECT_URI
    )]
    pub oauth_redirect: String,

    /// Browser-login timeout in seconds (30..=1800).
    #[arg(long, global = true, default_value_t = 300, value_parser = parse_login_timeout)]
    pub login_timeout: u64,

    /// Print a plain-text table and exit instead of starting the TUI.
    #[arg(long)]
    pub dump: bool,

    /// Read every stash tab for this sync, ignoring the tracked tabs.
    #[arg(long)]
    pub all_tabs: bool,

    /// Disable item icons and use coloured glyphs.
    #[arg(long)]
    pub no_icons: bool,

    /// Skip the GitHub release check at launch.
    #[arg(long)]
    pub no_update_check: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Authentication helpers (read-only; never writes a database).
    Auth {
        #[command(subcommand)]
        action: AuthCommand,
    },
    /// Database maintenance (manual only; never touches the TUI).
    Db {
        #[command(subcommand)]
        action: DbCommand,
    },
    /// List the league's official stash tabs and which ones are tracked.
    Tabs,
    /// Read a folder of screen captures offline and compare them with expected counts.
    ScreenCheck {
        /// Folder of PNG captures (or set WEALTHYTUI_SCREEN_TABS).
        #[arg(long, value_name = "DIR")]
        captures: Option<PathBuf>,
        /// JSON of expected counts: {"currency": {"Divine Orb": 1167}}.
        #[arg(long, value_name = "JSON")]
        expected: Option<PathBuf>,
        /// Write per-capture debug artifacts here.
        #[arg(long, value_name = "DIR")]
        debug: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum AuthCommand {
    /// Archived Wealthy Exile cookie check; use `auth oauth check` for the official API.
    Check,
    /// Archived Wealthy Exile browser login; use `auth oauth login`.
    Login,
    /// Remove the archived Wealthy Exile session file(s).
    Logout,
    /// Official GGG OAuth helpers (PoE1 stash API).
    Oauth {
        #[command(subcommand)]
        action: OauthCommand,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum OauthCommand {
    /// Open the GGG consent page, listen on localhost:8080, and save the tokens.
    Login,
    /// Validate the saved token with one league read and one stash-list read.
    Check,
    /// Remove the saved GGG OAuth token file.
    Logout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum DbCommand {
    /// Dry-run by default; pass --apply to back up, drop old item detail and VACUUM.
    Compact {
        /// Actually modify the database. Without this flag only the plan is printed.
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GameArg {
    #[value(name = "poe1")]
    Poe1,
    #[value(name = "poe2")]
    Poe2,
}

impl From<GameArg> for Game {
    fn from(value: GameArg) -> Self {
        match value {
            GameArg::Poe1 => Game::Poe1,
            GameArg::Poe2 => Game::Poe2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SourceArg {
    #[value(name = "mock")]
    Mock,
    #[value(name = "poe1")]
    Poe1,
    #[value(name = "live")]
    Live,
    #[value(name = "ggg")]
    Ggg,
    #[value(name = "screen")]
    Screen,
}

impl From<SourceArg> for Source {
    fn from(value: SourceArg) -> Self {
        match value {
            SourceArg::Mock => Source::Mock,
            SourceArg::Poe1 => Source::Poe1,
            SourceArg::Live => Source::Live,
            SourceArg::Ggg => Source::Ggg,
            SourceArg::Screen => Source::Screen,
        }
    }
}

fn parse_sync_delay(value: &str) -> Result<f64, String> {
    let seconds: f64 = value
        .trim()
        .parse()
        .map_err(|_| "expected a number of seconds".to_owned())?;
    if !seconds.is_finite() || !(0.0..=120.0).contains(&seconds) {
        return Err("--mock-sync-delay must be between 0 and 120 seconds".to_owned());
    }
    Ok(seconds)
}

fn parse_mock_items(value: &str) -> Result<usize, String> {
    let count: usize = value
        .trim()
        .parse()
        .map_err(|_| "expected a whole number of items".to_owned())?;
    if !(1..=100_000).contains(&count) {
        return Err("--mock-items must be between 1 and 100000".to_owned());
    }
    Ok(count)
}

fn parse_divine_rate(value: &str) -> Result<f64, String> {
    let rate: f64 = value
        .trim()
        .parse()
        .map_err(|_| "expected a positive number of chaos per divine".to_owned())?;
    if !rate.is_finite() || rate <= 0.0 {
        return Err("the divine rate must be a positive, finite number".to_owned());
    }
    Ok(rate)
}

fn parse_demo_window(value: &str) -> Result<u32, String> {
    let text = value.trim().to_ascii_lowercase();
    let digits = text.strip_suffix('d').unwrap_or(&text);
    let days: u32 = digits
        .parse()
        .map_err(|_| "expected a window in days, for example 30d".to_owned())?;
    if !(1..=365).contains(&days) {
        return Err("the demo window must be between 1d and 365d".to_owned());
    }
    Ok(days)
}

fn parse_login_timeout(value: &str) -> Result<u64, String> {
    let seconds: u64 = value
        .trim()
        .parse()
        .map_err(|_| "expected a whole number of seconds".to_owned())?;
    if !(30..=1800).contains(&seconds) {
        return Err("--login-timeout must be between 30 and 1800 seconds".to_owned());
    }
    Ok(seconds)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FaultArg {
    #[value(name = "auth")]
    Auth,
    #[value(name = "ratelimit")]
    Ratelimit,
    #[value(name = "timeout")]
    Timeout,
    #[value(name = "malformed")]
    Malformed,
    #[value(name = "partial")]
    Partial,
    #[value(name = "empty")]
    Empty,
}

impl FaultArg {
    pub fn fault(self) -> crate::sync::Fault {
        match self {
            Self::Auth => crate::sync::Fault::Auth,
            Self::Ratelimit => crate::sync::Fault::RateLimit,
            Self::Timeout => crate::sync::Fault::Timeout,
            Self::Malformed => crate::sync::Fault::Malformed,
            Self::Partial => crate::sync::Fault::Partial,
            Self::Empty => crate::sync::Fault::Empty,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_official_poe1_with_a_seed() {
        let cli = Cli::try_parse_from(["wealthytui"]).unwrap();
        assert_eq!(cli.game, GameArg::Poe1);
        assert_eq!(cli.source, SourceArg::Ggg);
        assert_eq!(cli.seed, 1337);
        assert_eq!(cli.mock_items, 28);
        assert!(!cli.dump);
        assert!(!cli.no_site_sync);
        assert!(!cli.no_update_check);
        assert_eq!(cli.oauth_client_id, crate::oauth::DEFAULT_CLIENT_ID);
        assert_eq!(cli.oauth_redirect, crate::oauth::DEFAULT_REDIRECT_URI);
        assert_eq!(cli.oauth_contact, None);
        assert_eq!(Game::from(cli.game), Game::Poe1);
        assert!(
            Cli::try_parse_from(["wealthytui", "--no-site-sync"])
                .unwrap()
                .no_site_sync
        );
        assert!(
            Cli::try_parse_from(["wealthytui", "--no-update-check"])
                .unwrap()
                .no_update_check
        );
    }

    #[test]
    fn auth_commands_parse_with_and_without_global_flags() {
        let cli = Cli::try_parse_from(["wealthytui", "auth", "check"]).unwrap();
        assert_eq!(
            cli.command,
            Some(Command::Auth {
                action: AuthCommand::Check
            })
        );
        assert_eq!(cli.game, GameArg::Poe1, "global defaults still apply");
        assert_eq!(cli.login_timeout, 300);
        assert_eq!(cli.zen_profile, None);
        assert!(!cli.no_site_sync, "site sync is on by default");

        let cli = Cli::try_parse_from([
            "wealthytui",
            "--db",
            "/tmp/example.sqlite3",
            "auth",
            "check",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Auth {
                action: AuthCommand::Check
            })
        ));

        let cli = Cli::try_parse_from([
            "wealthytui",
            "--zen-profile",
            "/home/me/.zen/profile",
            "--login-timeout",
            "90",
            "auth",
            "login",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Some(Command::Auth {
                action: AuthCommand::Login
            })
        );
        assert_eq!(
            cli.zen_profile.as_deref(),
            Some(std::path::Path::new("/home/me/.zen/profile"))
        );
        assert_eq!(cli.login_timeout, 90);

        let cli = Cli::try_parse_from(["wealthytui", "auth", "logout"]).unwrap();
        assert_eq!(
            cli.command,
            Some(Command::Auth {
                action: AuthCommand::Logout
            })
        );

        for (text, expected) in [
            ("login", OauthCommand::Login),
            ("check", OauthCommand::Check),
            ("logout", OauthCommand::Logout),
        ] {
            let cli = Cli::try_parse_from(["wealthytui", "auth", "oauth", text]).unwrap();
            assert_eq!(
                cli.command,
                Some(Command::Auth {
                    action: AuthCommand::Oauth { action: expected }
                })
            );
        }

        // The OAuth flags are global so they work after the subcommand, which is the natural
        // order users type: `auth oauth login --oauth-contact ...`.
        let cli = Cli::try_parse_from([
            "wealthytui",
            "auth",
            "oauth",
            "login",
            "--oauth-contact",
            "me@example.invalid",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Some(Command::Auth {
                action: AuthCommand::Oauth {
                    action: OauthCommand::Login
                }
            })
        );
        assert_eq!(cli.oauth_contact.as_deref(), Some("me@example.invalid"));

        let cli = Cli::try_parse_from([
            "wealthytui",
            "auth",
            "oauth",
            "login",
            "--oauth-redirect",
            "http://localhost:9090",
        ])
        .unwrap();
        assert_eq!(cli.oauth_redirect, "http://localhost:9090");

        // `--game` is global too, so the readiness check works in the natural order:
        // `auth oauth check --game poe2`.
        let cli = Cli::try_parse_from(["wealthytui", "auth", "oauth", "check", "--game", "poe2"])
            .unwrap();
        assert_eq!(cli.game, GameArg::Poe2);

        assert!(
            Cli::try_parse_from(["wealthytui", "--login-timeout", "1", "auth", "login"]).is_err()
        );
        assert!(
            Cli::try_parse_from(["wealthytui", "--login-timeout", "9999", "auth", "login"])
                .is_err()
        );
    }

    #[test]
    fn db_compact_parses_dry_run_and_apply() {
        let dry = Cli::try_parse_from(["wealthytui", "db", "compact"]).unwrap();
        assert_eq!(
            dry.command,
            Some(Command::Db {
                action: DbCommand::Compact { apply: false }
            })
        );
        let apply = Cli::try_parse_from([
            "wealthytui",
            "--db",
            "/tmp/x.sqlite3",
            "db",
            "compact",
            "--apply",
        ])
        .unwrap();
        assert_eq!(
            apply.command,
            Some(Command::Db {
                action: DbCommand::Compact { apply: true }
            })
        );
    }

    #[test]
    fn the_gate_command_parses() {
        let cli = Cli::try_parse_from([
            "wealthytui",
            "--source",
            "mock",
            "--game",
            "poe1",
            "--league",
            "Standard",
            "--seed",
            "7",
            "--dump",
        ])
        .unwrap();
        assert!(cli.dump);
        assert_eq!(cli.source, SourceArg::Mock);
        assert_eq!(cli.game, GameArg::Poe1);
        assert_eq!(cli.league.as_deref(), Some("Standard"));
        assert_eq!(cli.seed, 7);
    }

    #[test]
    fn the_ggg_source_and_oauth_flags_parse() {
        let cli = Cli::try_parse_from([
            "wealthytui",
            "--source",
            "ggg",
            "--oauth-contact",
            "me@example.invalid",
            "--oauth-client-id",
            "my-client",
            "--dump",
        ])
        .unwrap();
        assert_eq!(cli.source, SourceArg::Ggg);
        assert_eq!(Source::from(cli.source), Source::Ggg);
        assert_eq!(cli.oauth_contact.as_deref(), Some("me@example.invalid"));
        assert_eq!(cli.oauth_client_id, "my-client");
    }

    #[test]
    fn the_screen_source_and_its_flags_parse() {
        let cli = Cli::try_parse_from([
            "wealthytui",
            "--source",
            "screen",
            "--game",
            "poe2",
            "--screen-window",
            "steam_app_2694490",
            "--screen-fixture",
            "/tmp/frame.png",
            "--screen-debug",
            "/tmp/debug",
            "--dump",
        ])
        .unwrap();
        assert_eq!(cli.source, SourceArg::Screen);
        assert_eq!(Source::from(cli.source), Source::Screen);
        assert_eq!(cli.game, GameArg::Poe2);
        assert_eq!(cli.screen_window.as_deref(), Some("steam_app_2694490"));
        assert_eq!(
            cli.screen_fixture.as_deref(),
            Some(std::path::Path::new("/tmp/frame.png"))
        );
        assert_eq!(
            cli.screen_debug.as_deref(),
            Some(std::path::Path::new("/tmp/debug"))
        );
    }

    #[test]
    fn the_screen_check_subcommand_parses() {
        let cli = Cli::try_parse_from([
            "wealthytui",
            "screen-check",
            "--captures",
            "/tmp/captures",
            "--expected",
            "/tmp/expected.json",
            "--debug",
            "/tmp/debug",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Some(Command::ScreenCheck {
                captures: Some(PathBuf::from("/tmp/captures")),
                expected: Some(PathBuf::from("/tmp/expected.json")),
                debug: Some(PathBuf::from("/tmp/debug")),
            })
        );
    }

    #[test]
    fn every_fault_kind_parses() {
        for (text, expected) in [
            ("auth", FaultArg::Auth),
            ("ratelimit", FaultArg::Ratelimit),
            ("timeout", FaultArg::Timeout),
            ("malformed", FaultArg::Malformed),
            ("partial", FaultArg::Partial),
            ("empty", FaultArg::Empty),
        ] {
            let cli = Cli::try_parse_from(["wealthytui", "--inject-fault", text]).unwrap();
            assert_eq!(cli.inject_fault, Some(expected));
        }
    }

    #[test]
    fn mock_rate_and_demo_window_are_validated() {
        let cli = Cli::try_parse_from([
            "wealthytui",
            "--mock-divine-rate",
            "394",
            "--demo-history",
            "30d",
        ])
        .unwrap();
        assert_eq!(cli.mock_divine_rate, Some(394.0));
        assert_eq!(cli.demo_history, Some(30));

        assert!(Cli::try_parse_from(["wealthytui", "--mock-divine-rate", "0"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--mock-divine-rate", "-4"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--mock-divine-rate", "NaN"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--mock-items", "0"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--mock-items", "5000"]).is_ok());
        assert!(Cli::try_parse_from(["wealthytui", "--demo-history", "0d"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--demo-history", "366d"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--demo-history", "soon"]).is_err());
    }

    #[test]
    fn a_custom_database_path_parses() {
        let cli = Cli::try_parse_from(["wealthytui", "--db", "/tmp/x.sqlite3"]).unwrap();
        assert_eq!(cli.db, Some(PathBuf::from("/tmp/x.sqlite3")));
    }

    #[test]
    fn unknown_sources_and_games_are_rejected() {
        assert!(Cli::try_parse_from(["wealthytui", "--source", "nope"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--game", "poe3"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--inject-fault", "panic"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--mock-sync-delay", "-1"]).is_err());
        assert!(Cli::try_parse_from(["wealthytui", "--mock-sync-delay", "2.5"]).is_ok());
    }
}
