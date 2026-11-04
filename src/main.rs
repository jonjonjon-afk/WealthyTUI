//! Thin shell: parse flags, pick a provider, print a dump or run the TUI. No business logic here.

use std::io::{IsTerminal, Write};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;

use stash_tui::cli::Cli;
use stash_tui::dump;
use stash_tui::model::Game;
use stash_tui::providers::{LoadRequest, for_source};
use stash_tui::{SystemClock, logging, stub_ui, terminal};

fn main() -> ExitCode {
    // Keep the worker guard alive for the whole process.
    let _log_guard = logging::init();
    let cli = Cli::parse();

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Before any TUI is entered (or after it has been restored), stderr is safe.
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let game = Game::from(cli.game);
    let source = stash_tui::model::Source::from(cli.source);
    let request = LoadRequest {
        game,
        league: cli.league.clone(),
        seed: cli.seed,
    };

    tracing::info!(
        game = %game,
        source = %source,
        league = request.league(),
        seed = cli.seed,
        dump = cli.dump,
        demo_history = ?cli.demo_history,
        inject_fault = ?cli.inject_fault,
        no_icons = cli.no_icons,
        "starting stash-tui"
    );

    let clock = SystemClock;
    let providers = for_source(source, cli.seed)?;
    let stash = providers.stash.load_stash(&request, &clock)?;
    let prices = providers.prices.load_prices(&request)?;
    tracing::info!(
        items = stash.items.len(),
        tabs = stash.tabs.len(),
        chaos_per_divine = prices.chaos_per_divine,
        "loaded stash"
    );

    if cli.dump {
        let rendered = dump::render(
            &stash,
            prices.chaos_per_divine,
            providers.stash.name(),
            game,
            request.league(),
        );
        let mut stdout = std::io::stdout();
        stdout.write_all(rendered.as_bytes())?;
        stdout.flush()?;
        return Ok(());
    }

    if !std::io::stdout().is_terminal() {
        bail!("stdout is not a terminal; use --dump for non-interactive output");
    }

    let mut session = terminal::Session::init().context("could not initialise the terminal")?;
    let result = stub_ui::run(
        &mut session.terminal,
        &stash,
        prices.chaos_per_divine,
        providers.stash.name(),
        game.as_str(),
        request.league(),
    );
    // Restore the terminal before reporting any error to stderr.
    drop(session);
    result.context("TUI session failed")
}
