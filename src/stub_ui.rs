//! Temporary Milestone 1/2 smoke screen. It proves the terminal guard works and shows the database
//! path; it is **not** the product UI (that arrives in Milestone 3 and replaces this module).

use std::io;
use std::path::Path;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use crate::aggregate::RangeSummary;
use crate::model::StashData;
use crate::money::{format_divines, format_quantity, format_rate, format_value};

/// Draw the stub and block until the user presses q/Esc/Ctrl+C.
#[allow(clippy::too_many_arguments)]
pub fn run(
    terminal: &mut DefaultTerminal,
    data: &StashData,
    chaos_per_divine: f64,
    source: &str,
    game: &str,
    league: &str,
    database: &Path,
    summaries: &[RangeSummary],
) -> io::Result<()> {
    let total_chaos: f64 = data.items.iter().map(|item| item.total_chaos()).sum();
    let range_line = summaries
        .iter()
        .map(|summary| {
            let rate = summary
                .divines_per_hour
                .map(|value| format!("{}/h", format_divines(value)))
                .unwrap_or_else(|| "n/a".to_owned());
            format!("{} {}", summary.range.label(), rate)
        })
        .collect::<Vec<_>>()
        .join(" · ");

    loop {
        terminal.draw(|frame| {
            let block = Block::bordered().title(" stash-tui · Milestone 2 smoke screen ");
            let lines = vec![
                Line::from(Span::styled(
                    format!("{source} · {game} · {league}"),
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(format!(
                    "total wealth: {} ({})",
                    format_value(total_chaos, chaos_per_divine),
                    format_value(total_chaos, 0.0)
                )),
                Line::from(format!(
                    "{} items · divine rate {}c",
                    format_quantity(data.items.len() as u64),
                    format_rate(chaos_per_divine)
                )),
                Line::from(format!("db: {}", database.display())),
                Line::from(format!("d/h: {range_line}")),
                Line::from(""),
                Line::from("The real UI arrives in Milestone 3. Press q or Esc to quit."),
            ];
            frame.render_widget(
                Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
                frame.area(),
            );
        })?;

        // Debug-build self-test for the panic hook: the PTY e2e script sets this to prove the
        // terminal (raw mode, alternate screen, mouse capture) is restored after a panic.
        #[cfg(debug_assertions)]
        if std::env::var_os("STASH_TUI_TEST_PANIC").is_some() {
            panic!("deliberate panic: terminal restore self-test (STASH_TUI_TEST_PANIC)");
        }

        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                let quit = matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
                    || (key.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(key.code, KeyCode::Char('c')));
                if quit {
                    return Ok(());
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
}
