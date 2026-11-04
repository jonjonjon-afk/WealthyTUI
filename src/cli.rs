//! Command-line surface. Parsing only; no I/O.

use clap::{Parser, ValueEnum};

use crate::model::{Game, Source};

/// Path of Exile stash wealth in Divine Orbs.
#[derive(Debug, Parser)]
#[command(name = "stash-tui", version, about, long_about = None)]
pub struct Cli {
    /// Game whose stash and prices to use.
    #[arg(long, value_enum, default_value = "poe2")]
    pub game: GameArg,

    /// Where the data comes from.
    #[arg(long, value_enum, default_value = "mock")]
    pub source: SourceArg,

    /// League id (for example "Forbidden Rites"). Defaults to the current league.
    #[arg(long, value_name = "LEAGUE")]
    pub league: Option<String>,

    /// Seed for the deterministic mock source.
    #[arg(long, default_value_t = 1337)]
    pub seed: u64,

    /// Backfill mock history, e.g. 30d (implemented in Milestone 2).
    #[arg(long, value_name = "WINDOW")]
    pub demo_history: Option<String>,

    /// Make the mock source misbehave on demand (Milestone 5).
    #[arg(long, value_enum, value_name = "KIND")]
    pub inject_fault: Option<FaultArg>,

    /// Print a plain-text table and exit instead of starting the TUI.
    #[arg(long)]
    pub dump: bool,

    /// Disable category icons (icons arrive in Milestone 7).
    #[arg(long)]
    pub no_icons: bool,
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
}

impl From<SourceArg> for Source {
    fn from(value: SourceArg) -> Self {
        match value {
            SourceArg::Mock => Source::Mock,
            SourceArg::Poe1 => Source::Poe1,
            SourceArg::Live => Source::Live,
        }
    }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_mock_poe2_with_a_seed() {
        let cli = Cli::try_parse_from(["stash-tui"]).unwrap();
        assert_eq!(cli.game, GameArg::Poe2);
        assert_eq!(cli.source, SourceArg::Mock);
        assert_eq!(cli.seed, 1337);
        assert!(!cli.dump);
        assert_eq!(Game::from(cli.game), Game::Poe2);
    }

    #[test]
    fn the_gate_command_parses() {
        let cli = Cli::try_parse_from([
            "stash-tui",
            "--source",
            "mock",
            "--game",
            "poe1",
            "--league",
            "Allflame",
            "--seed",
            "7",
            "--dump",
        ])
        .unwrap();
        assert!(cli.dump);
        assert_eq!(cli.source, SourceArg::Mock);
        assert_eq!(cli.game, GameArg::Poe1);
        assert_eq!(cli.league.as_deref(), Some("Allflame"));
        assert_eq!(cli.seed, 7);
    }

    #[test]
    fn every_fault_kind_parses() {
        for (text, expected) in [
            ("auth", FaultArg::Auth),
            ("ratelimit", FaultArg::Ratelimit),
            ("timeout", FaultArg::Timeout),
            ("malformed", FaultArg::Malformed),
            ("partial", FaultArg::Partial),
        ] {
            let cli = Cli::try_parse_from(["stash-tui", "--inject-fault", text]).unwrap();
            assert_eq!(cli.inject_fault, Some(expected));
        }
    }

    #[test]
    fn unknown_sources_and_games_are_rejected() {
        assert!(Cli::try_parse_from(["stash-tui", "--source", "nope"]).is_err());
        assert!(Cli::try_parse_from(["stash-tui", "--game", "poe3"]).is_err());
        assert!(Cli::try_parse_from(["stash-tui", "--inject-fault", "panic"]).is_err());
    }
}
