//! Render snapshots and hit-registry checks for the static UI.
//!
//! Both sources use the screenshot's 394c divine rate so the same formatting branches appear.
//! The chart history is synthetic (daily points ending at the current total); the items, tabs and
//! rate for the fixture come from `Poe1FixtureProvider`.

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use stash_tui::aggregate::{self, Range};
use stash_tui::app::{Action, AppState, ChartMode, SortColumn, StateMeta, ViewMode};
use stash_tui::hit::HitRegistry;
use stash_tui::model::{Game, PriceData, SnapshotPoint, Source, Timestamp};
use stash_tui::providers::{LoadRequest, MockProvider, Poe1FixtureProvider, StashProvider};
use stash_tui::text::display_width;
use stash_tui::{FakeClock, ui};

const NOW: Timestamp = 1_800_000_000_000;
const RATE: f64 = 394.0;

fn state_for(source: Source) -> AppState {
    let clock = FakeClock::new(NOW);
    let (data, game, league, source_name) = match source {
        Source::Mock => {
            let provider = MockProvider::with_rate(1337, Some(RATE));
            let request = LoadRequest {
                game: Game::Poe2,
                league: None,
                seed: 1337,
            };
            (
                provider.load_stash(&request, &clock).unwrap(),
                Game::Poe2,
                "Forbidden Rites".to_owned(),
                provider.name().to_owned(),
            )
        }
        Source::Poe1 => {
            let provider = Poe1FixtureProvider::new();
            let request = LoadRequest {
                game: Game::Poe1,
                league: None,
                seed: 1,
            };
            (
                provider.load_stash(&request, &clock).unwrap(),
                Game::Poe1,
                "Allflame".to_owned(),
                provider.name().to_owned(),
            )
        }
        Source::Live => unreachable!("live has no offline UI fixture"),
    };

    let current: f64 = data.items.iter().map(|item| item.total_chaos()).sum();
    let points: Vec<SnapshotPoint> = (0..30)
        .map(|index| {
            let taken_at = NOW - (29 - index) * 86_400_000;
            let factor = 0.70 + 0.30 * (index as f64 / 29.0);
            SnapshotPoint {
                id: index + 1,
                taken_at,
                total_chaos: current * factor,
                divine_rate_chaos: RATE,
            }
        })
        .collect();
    let summaries = Range::ALL
        .iter()
        .map(|range| aggregate::summarize(&points, *range, NOW))
        .collect();

    AppState::new(
        data,
        PriceData {
            chaos_per_divine: RATE,
        },
        points,
        summaries,
        StateMeta {
            source: source_name,
            game,
            league,
            database: format!("/tmp/stash-tui-evidence/{source}.sqlite3").into(),
            snapshot_id: 30,
            synced_at: NOW - 120_000,
            now: NOW,
        },
    )
}

fn render(state: &AppState, width: u16, height: u16) -> (String, HitRegistry<Action>) {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    terminal
        .draw(|frame| ui::render(state, &mut hits, frame))
        .unwrap();
    let raw = terminal.backend().to_string();
    let mut lines = Vec::new();
    for line in raw.lines() {
        let line = line
            .split(" Hidden by multi-width symbols")
            .next()
            .unwrap_or(line);
        let line = line.strip_prefix('"').unwrap_or(line);
        let line = line.strip_suffix('"').unwrap_or(line);
        lines.push(line.to_owned());
    }
    (lines.join("\n"), hits)
}

#[test]
fn render_snapshots() {
    for (source, prefix) in [(Source::Mock, "mock"), (Source::Poe1, "fixture")] {
        let state = state_for(source);
        for (width, height) in [(110u16, 100u16), (100, 60), (130, 90), (53, 116)] {
            let (screen, _) = render(&state, width, height);
            insta::assert_snapshot!(format!("{prefix}_{width}x{height}"), screen);
        }
    }

    let state = state_for(Source::Mock);
    let (screen, hits) = render(&state, 60, 20);
    assert!(
        hits.is_empty(),
        "too-small screen must not register controls"
    );
    insta::assert_snapshot!("too_small_60x20", screen);
}

#[test]
fn every_control_registers_a_hit_rect() {
    let state = state_for(Source::Mock);
    let (_, hits) = render(&state, 110, 100);
    let actions: Vec<&Action> = hits.iter().map(|(_, action)| action).collect();

    for expected in [
        Action::SetChartMode(ChartMode::Hourly),
        Action::SetRange(Range::Lifetime),
        Action::SetRange(Range::SevenDays),
        Action::SetRange(Range::ThirtyDays),
        Action::SetBreakdownMode(stash_tui::app::BreakdownMode::Percentage),
        Action::SetView(ViewMode::Snapshots),
        Action::Sort(SortColumn::Name),
        Action::Sort(SortColumn::Total),
        Action::ToggleAll,
        Action::Sync,
        Action::FocusSearch,
        Action::OpenFilters,
        Action::SelectTab(None),
    ] {
        assert!(actions.contains(&&expected), "missing {expected:?}");
    }
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::SelectTab(Some(name)) if name == "$$$"))
    );
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::ToggleRow(_)))
    );
}

#[test]
fn the_topmost_rectangle_wins() {
    let state = state_for(Source::Mock);
    let (_, hits) = render(&state, 110, 100);
    let (rect, _) = hits
        .iter()
        .find(|(_, action)| *action == Action::Sync)
        .expect("sync button");
    assert_eq!(hits.find(rect.x + 1, rect.y), Some(&Action::Sync));
}

#[test]
fn selected_controls_have_text_markers_not_just_colour() {
    let mut state = state_for(Source::Mock);
    state.range = Range::OneDay;
    state.sort = stash_tui::app::SortState {
        column: SortColumn::Name,
        descending: false,
    };
    state.selected_tab = Some("$$$".to_owned());
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("[1D]"), "selected range marker");
    assert!(screen.contains("Name▲"), "ascending sort marker");
    assert!(screen.contains("▸$$$"), "selected tab marker");
    assert!(screen.contains("[Total]"), "selected chart mode marker");
    assert!(
        screen.contains("[Divines]"),
        "selected breakdown mode marker"
    );
    assert!(screen.contains("[Tabs]"), "selected view marker");
    assert!(screen.contains("[x]"), "checked row marker");
}

#[test]
fn long_names_and_wide_characters_are_truncated_by_display_width() {
    let mut state = state_for(Source::Mock);
    let long_tab = "古古古古古古古古古古古古古古古古".to_owned();
    state.data.items.push(stash_tui::model::StashItem {
        name: "古古古古古古 Extremely Long Item Name 0123456789".to_owned(),
        tab: long_tab.clone(),
        category: "Currency".to_owned(),
        quantity: 1,
        unit_price_chaos: 126.0,
        icon_url: None,
    });
    state.data.tabs.push(stash_tui::model::StashTab {
        id: "wide".to_owned(),
        name: long_tab,
        colour: Some("#123456".to_owned()),
        position: 99,
        item_count: 1,
        total_chaos: 126.0,
    });

    // A wide character must never occupy the last column (it would be split).
    let backend = TestBackend::new(53, 116);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    terminal
        .draw(|frame| ui::render(&state, &mut hits, frame))
        .unwrap();
    let buffer = terminal.backend().buffer();
    for row in 0..116 {
        let symbol = buffer
            .cell((52, row))
            .map(|cell| cell.symbol())
            .unwrap_or(" ");
        assert!(
            display_width(symbol) <= 1,
            "wide character at the last column on row {row}: {symbol:?}"
        );
    }
    let (screen, _) = render(&state, 53, 116);
    assert!(screen.contains('…'), "truncation must be visible");
    for line in screen.lines() {
        assert!(
            display_width(line) <= 54,
            "line wider than the terminal: width={} chars={} {:?}",
            display_width(line),
            line.chars().count(),
            line
        );
    }
}

#[test]
fn hourly_chart_mode_renders_without_panicking() {
    let mut state = state_for(Source::Mock);
    state.chart_mode = ChartMode::Hourly;
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("[Hourly]"), "{screen}");
}

#[test]
fn snapshots_view_lists_history() {
    let mut state = state_for(Source::Mock);
    state.view = ViewMode::Snapshots;
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Snapshots"));
    assert!(screen.contains("TIME (UTC)"));
    assert!(
        hits.iter()
            .any(|(_, action)| matches!(action, Action::SelectSnapshot(_)))
    );
}
