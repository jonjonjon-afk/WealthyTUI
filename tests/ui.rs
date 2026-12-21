//! Render snapshots and hit-registry checks for the static UI.
//!
//! Both sources use the screenshot's 394c divine rate so the same formatting branches appear.
//! The chart history is synthetic (daily points ending at the current total); the items, tabs and
//! rate for the fixture come from `Poe1FixtureProvider`.

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use wealthytui::aggregate::Range;
use wealthytui::app::{
    Action, AppState, ChartMode, History, HistoryPhase, SortColumn, StateMeta, ViewMode,
};
use wealthytui::hit::HitRegistry;
use wealthytui::icons::IconRuntime;
use wealthytui::model::{Game, PriceData, SnapshotPoint, Source, Timestamp};
use wealthytui::providers::{
    GggConfig, LoadRequest, MockProvider, Poe1FixtureProvider, StashProvider,
};
use wealthytui::text::display_width;
use wealthytui::{FakeClock, ui};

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
                tabs: None,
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
                tabs: None,
            };
            (
                provider.load_stash(&request, &clock).unwrap(),
                Game::Poe1,
                "Standard".to_owned(),
                provider.name().to_owned(),
            )
        }
        Source::Live => unreachable!("live has no offline UI fixture"),
        Source::Ggg => unreachable!("the official source has no offline UI fixture"),
        Source::Public => unreachable!("the public source has no offline UI fixture"),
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
    let history = History {
        all: points,
        by_tab: Default::default(),
        gains: Default::default(),
    };

    AppState::new(
        data,
        PriceData {
            chaos_per_divine: RATE,
            prices: Default::default(),
            history: Default::default(),
            categories: Default::default(),
        },
        history,
        StateMeta {
            source: source_name,
            game,
            league,
            database: format!("/tmp/wealthytui-evidence/{source}.sqlite3").into(),
            snapshot_id: Some(30),
            synced_at: NOW - 120_000,
            read_at: NOW - 60_000,
            now: NOW,
        },
    )
}

fn render(state: &AppState, width: u16, height: u16) -> (String, HitRegistry<Action>) {
    render_with_icons(state, width, height, &mut IconRuntime::disabled())
}

fn render_with_icons(
    state: &AppState,
    width: u16,
    height: u16,
    icons: &mut IconRuntime,
) -> (String, HitRegistry<Action>) {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    terminal
        .draw(|frame| ui::render(state, &mut hits, icons, frame))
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
        Action::SetBreakdownMode(wealthytui::app::BreakdownMode::Percentage),
        Action::SetView(ViewMode::Snapshots),
        Action::Sort(SortColumn::Name),
        Action::Sort(SortColumn::Total),
        Action::ToggleAll,
        Action::Sync,
        Action::FocusSearch,
        Action::ToggleFilters,
        Action::SelectTab(None),
    ] {
        assert!(actions.contains(&&expected), "missing {expected:?}");
    }
    assert!(
        actions.iter().any(
            |action| matches!(action, Action::SelectTab(Some(name)) if name == "Currency Stash")
        )
    );
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, Action::ToggleRow(_, _)))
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
    state.sort = wealthytui::app::SortState {
        column: SortColumn::Name,
        descending: false,
    };
    state.selected_tab = Some("Currency Stash".to_owned());
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("[1D]"), "selected range marker");
    assert!(screen.contains("Name▲"), "ascending sort marker");
    assert!(screen.contains("▸Currency Stash"), "selected tab marker");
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
    state.data.items.push(wealthytui::model::StashItem {
        name: "古古古古古古 Extremely Long Item Name 0123456789".to_owned(),
        tab: long_tab.clone(),
        category: "Currency".to_owned(),
        quantity: 1,
        unit_price_chaos: 126.0,
        icon_url: None,
    });
    state.data.tabs.push(wealthytui::model::StashTab {
        id: "wide".to_owned(),
        name: long_tab,
        colour: Some("#123456".to_owned()),
        position: 99,
        item_count: 1,
        total_chaos: 126.0,
        stale: false,
        kind: None,
    });

    // A wide character must never occupy the last column (it would be split).
    let backend = TestBackend::new(53, 116);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    terminal
        .draw(|frame| ui::render(&state, &mut hits, &mut IconRuntime::disabled(), frame))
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
    assert!(
        screen.contains("c/h"),
        "hourly progress is shown in chaos until one divine: {screen}"
    );
    assert!(screen.contains("0c/h"), "the axis includes zero: {screen}");
}

#[test]
fn chart_bars_use_braille_glyphs_and_green_for_a_rising_series() {
    let state = state_for(Source::Mock);
    let backend = TestBackend::new(110, 100);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    let mut icons = IconRuntime::disabled();
    terminal
        .draw(|frame| ui::render(&state, &mut hits, &mut icons, frame))
        .unwrap();

    let mut braille = 0;
    let mut rising = 0;
    let mut colours = std::collections::BTreeSet::new();
    for y in 0..20u16 {
        for x in 0..52u16 {
            let cell = &terminal.backend().buffer()[(x, y)];
            let Some(character) = cell.symbol().chars().next() else {
                continue;
            };
            if ('\u{2800}'..='\u{28ff}').contains(&character) {
                braille += 1;
                if let ratatui::style::Color::Rgb(red, green, blue) = cell.fg {
                    colours.insert((red, green, blue));
                    if green > red && green > blue {
                        rising += 1;
                    }
                }
            }
        }
    }
    assert!(braille > 20, "expected braille bars, found {braille} cells");
    assert!(
        colours.len() >= 4,
        "expected a height gradient, found {colours:?}"
    );
    assert_eq!(
        rising, braille,
        "the mock history only rises, so every bar must be green"
    );
}

#[test]
fn an_all_negative_hourly_chart_renders_below_the_zero_line() {
    let mut state = state_for(Source::Mock);
    state.chart_mode = ChartMode::Hourly;
    state.range = Range::OneDay;
    state.history.all = (0..10)
        .map(|index| SnapshotPoint {
            id: index + 1,
            taken_at: NOW - (9 - index) * 3_600_000,
            total_chaos: 2_000.0 - index as f64 * 100.0,
            divine_rate_chaos: RATE,
        })
        .collect();
    let (screen, _) = render(&state, 110, 100);
    assert!(
        screen
            .chars()
            .any(|character| ('\u{2800}'..='\u{28ff}').contains(&character)),
        "negative rates should still draw braille bars"
    );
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

#[test]
fn non_default_state_snapshots() {
    let base = state_for(Source::Mock);

    let mut hourly = base.clone();
    hourly.chart_mode = ChartMode::Hourly;
    let (screen, _) = render(&hourly, 110, 100);
    assert!(screen.contains("[Hourly]"), "{screen}");
    insta::assert_snapshot!("state_hourly_110x100", screen);

    let mut percentage = base.clone();
    percentage.breakdown_mode = wealthytui::app::BreakdownMode::Percentage;
    let (screen, _) = render(&percentage, 110, 100);
    assert!(screen.contains("[Percentage]"), "{screen}");
    insta::assert_snapshot!("state_percentage_110x100", screen);

    let mut snapshots = base.clone();
    snapshots.view = ViewMode::Snapshots;
    let (screen, _) = render(&snapshots, 110, 100);
    assert!(screen.contains("TIME (UTC)"), "{screen}");
    insta::assert_snapshot!("state_snapshots_110x100", screen);

    let mut filters = base.clone();
    filters.filters_open = true;
    filters.filters.min_input = "50".to_owned();
    filters.filters.min_total_chaos = 50.0;
    filters.filters.category = Some("Currency".to_owned());
    filters.filters.tab = Some("Currency Stash".to_owned());
    let (screen, _) = render(&filters, 110, 100);
    assert!(screen.contains("Min total (chaos): [50]"), "{screen}");
    insta::assert_snapshot!("state_filters_110x100", screen);

    let mut stale = base.clone();
    stale.synced_at = NOW - 2 * 3_600_000;
    let (screen, _) = render(&stale, 110, 100);
    assert!(screen.contains("STALE >1h"), "{screen}");
    insta::assert_snapshot!("state_stale_110x100", screen);

    let mut error = base.clone();
    error.status_error = Some("Session expired — press L for login help".to_owned());
    let (screen, _) = render(&error, 110, 100);
    assert!(screen.contains("ERROR:"), "{screen}");
    assert!(
        screen.contains("Divine Orb"),
        "last good data must remain: {screen}"
    );
    insta::assert_snapshot!("state_error_110x100", screen);

    let mut drill = base.clone();
    drill.show_snapshot(wealthytui::model::Snapshot {
        id: Some(99),
        taken_at: NOW - 86_400_000,
        game: Game::Poe2,
        league: "Forbidden Rites".to_owned(),
        divine_rate_chaos: RATE,
        items: vec![wealthytui::model::StashItem {
            name: "Historical Only".to_owned(),
            tab: "Historical Stash".to_owned(),
            category: "Currency".to_owned(),
            quantity: 1,
            unit_price_chaos: 394.0,
            icon_url: None,
        }],
        tabs: vec![wealthytui::model::StashTab {
            id: "historical".to_owned(),
            name: "Historical Stash".to_owned(),
            colour: Some("#6b7280".to_owned()),
            position: 0,
            item_count: 1,
            total_chaos: 394.0,
            stale: false,
            kind: None,
        }],
        partial: false,
    });
    let (screen, _) = render(&drill, 110, 100);
    assert!(screen.contains("VIEWING SNAPSHOT"), "{screen}");
    insta::assert_snapshot!("state_snapshot_view_110x100", screen);
}

fn action_rect(hits: &HitRegistry<Action>, action: &Action) -> ratatui::layout::Rect {
    hits.iter()
        .find(|(_, candidate)| candidate == action)
        .map(|(rect, _)| *rect)
        .unwrap_or_else(|| panic!("no hit rect for {action:?}"))
}

fn click_action(state: &mut AppState, hits: &HitRegistry<Action>, action: &Action) {
    let rect = action_rect(hits, action);
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + rect.width / 2,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(state, mouse, hits);
}

#[test]
fn mouse_clicks_reach_every_control() {
    let mut state = state_for(Source::Mock);

    // Range: move away from 7D, then click 7D.
    state.range = Range::OneDay;
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::SetRange(Range::SevenDays));
    assert_eq!(state.range, Range::SevenDays);

    // Chart / breakdown / view toggles.
    click_action(&mut state, &hits, &Action::SetChartMode(ChartMode::Hourly));
    assert_eq!(state.chart_mode, ChartMode::Hourly);
    click_action(
        &mut state,
        &hits,
        &Action::SetBreakdownMode(wealthytui::app::BreakdownMode::Percentage),
    );
    assert_eq!(
        state.breakdown_mode,
        wealthytui::app::BreakdownMode::Percentage
    );

    // View toggle both ways.
    click_action(&mut state, &hits, &Action::SetView(ViewMode::Snapshots));
    assert_eq!(state.view, ViewMode::Snapshots);
    click_action(&mut state, &hits, &Action::SetView(ViewMode::Tabs));
    assert_eq!(state.view, ViewMode::Tabs);

    // Tab chip changes the visible total, not just the rows.
    let all_total = state.visible_total_chaos();
    click_action(
        &mut state,
        &hits,
        &Action::SelectTab(Some("Currency Stash".to_owned())),
    );
    assert_eq!(state.selected_tab.as_deref(), Some("Currency Stash"));
    assert!(
        (state.visible_total_chaos() - all_total).abs() > 1.0,
        "tab selection should narrow the wealth total"
    );

    // Header sort: first click selects Name ascending, second reverses.
    click_action(&mut state, &hits, &Action::Sort(SortColumn::Name));
    assert_eq!(state.sort.column, SortColumn::Name);
    assert!(!state.sort.descending);
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::Sort(SortColumn::Name));
    assert!(state.sort.descending);

    // Row checkbox, select-all, Sync, search.
    let row = state.visible_items()[0].clone();
    let name = row.name.clone();
    let tab = row.tab.clone();
    let (_, hits) = render(&state, 110, 100);
    click_action(
        &mut state,
        &hits,
        &Action::ToggleRow(name.clone(), tab.clone()),
    );
    assert!(state.is_excluded(&name, &tab));
    click_action(&mut state, &hits, &Action::ToggleAll);
    click_action(&mut state, &hits, &Action::Sync);
    assert!(state.status_message.is_some());
    click_action(&mut state, &hits, &Action::FocusSearch);
    assert!(state.search_focused);
    state.search_focused = false;

    // Filters popup opens and closes.
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::ToggleFilters);
    assert!(state.filters_open);
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::CycleFilterCategory(1));
    assert!(state.filters.category.is_some());
    click_action(&mut state, &hits, &Action::CycleFilterTab(1));
    assert!(state.filters.tab.is_some());

    // Snapshot view and a row selection.
    state.filters_open = false;
    state.view = ViewMode::Snapshots;
    let (_, hits) = render(&state, 110, 100);
    let snapshot_id = state.series().last().unwrap().id;
    click_action(&mut state, &hits, &Action::SelectSnapshot(snapshot_id));
    assert_eq!(state.pending_snapshot, Some(snapshot_id));
}

#[test]
fn clicking_an_item_row_copies_its_name() {
    let mut state = state_for(Source::Mock);
    let item = state.visible_items()[0].clone();
    let name = item.name.clone();
    let tab = item.tab.clone();
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::SelectRow(0));
    assert_eq!(state.row_cursor, 0);
    assert_eq!(state.pending_clipboard.as_deref(), Some(name.as_str()));
    let expected = format!("Copied {name}");
    assert_eq!(state.status_message.as_deref(), Some(expected.as_str()));

    // The checkbox keeps its own action and must not trigger a copy.
    state.pending_clipboard = None;
    state.status_message = None;
    click_action(&mut state, &hits, &Action::ToggleRow(name, tab));
    assert_eq!(state.pending_clipboard, None);
}

#[test]
fn item_rows_use_the_tab_colour_for_the_tab_column() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let state = state_for(Source::Mock);
    let item = state.visible_items()[0].clone();
    let tab = state
        .tabs()
        .iter()
        .find(|tab| tab.name == item.tab)
        .expect("item tab");
    let expected = wealthytui::ui::parse_colour(tab.colour.as_deref().expect("tab colour"))
        .expect("hex colour");

    let backend = TestBackend::new(110, 100);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    terminal
        .draw(|frame| ui::render(&state, &mut hits, &mut IconRuntime::disabled(), frame))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let prefix = &item.tab[..item.tab.len().min(5)];
    let mut found = None;
    for row in 0..100 {
        let line: String = (0..110)
            .map(|column| buffer.cell((column, row)).unwrap().symbol())
            .collect();
        if line.contains(&item.name)
            && let Some(index) = line.find(prefix)
        {
            found = Some((index as u16, row));
            break;
        }
    }
    let (column, row) = found.expect("item row and tab cell");
    assert_eq!(
        buffer.cell((column, row)).unwrap().style().fg,
        Some(expected),
        "tab text must use the tab's website colour"
    );
}

#[test]
fn snapshot_view_renders_read_only_with_a_back_button() {
    use wealthytui::model::{Snapshot, StashItem, StashTab};
    let mut state = state_for(Source::Mock);
    state.show_snapshot(Snapshot {
        id: Some(99),
        taken_at: NOW - 86_400_000,
        game: Game::Poe2,
        league: "Forbidden Rites".to_owned(),
        divine_rate_chaos: RATE,
        items: vec![StashItem {
            name: "Historical Only".to_owned(),
            tab: "Historical Stash".to_owned(),
            category: "Currency".to_owned(),
            quantity: 1,
            unit_price_chaos: 394.0,
            icon_url: None,
        }],
        tabs: vec![StashTab {
            id: "historical".to_owned(),
            name: "Historical Stash".to_owned(),
            colour: None,
            position: 0,
            item_count: 1,
            total_chaos: 394.0,
            stale: false,
            kind: None,
        }],
        partial: false,
    });
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("VIEWING SNAPSHOT"), "{screen}");
    assert!(screen.contains("[Sync disabled]"), "{screen}");
    assert!(screen.contains("Historical Only"), "{screen}");
    click_action(&mut state, &hits, &Action::ExitSnapshot);
    assert!(!state.is_historical());
}

#[test]
fn selecting_a_snapshot_loads_it_directly_from_sqlite() {
    use wealthytui::model::{Snapshot, StashItem, StashTab};
    use wealthytui::store::Store;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("details.sqlite3");
    let mut store = Store::open(&db).unwrap();
    let snapshot = Snapshot {
        id: None,
        taken_at: NOW - 3_600_000,
        game: Game::Poe2,
        league: "Forbidden Rites".to_owned(),
        divine_rate_chaos: RATE,
        items: vec![StashItem {
            name: "Historical Only".to_owned(),
            tab: "Historical Stash".to_owned(),
            category: "Currency".to_owned(),
            quantity: 3,
            unit_price_chaos: 10.0,
            icon_url: None,
        }],
        tabs: vec![StashTab {
            id: "historical".to_owned(),
            name: "Historical Stash".to_owned(),
            colour: None,
            position: 0,
            item_count: 1,
            total_chaos: 30.0,
            stale: false,
            kind: None,
        }],
        partial: false,
    };
    let id = store.save_snapshot(&snapshot).unwrap();
    let mut state = state_for(Source::Mock);
    wealthytui::app::update(&mut state, Action::SelectSnapshot(id));
    wealthytui::tui::load_pending_snapshot(&mut state, &store);
    assert!(state.is_historical());
    assert_eq!(state.visible_items()[0].name, "Historical Only");
    assert_eq!(state.view_rate(), RATE);
    assert!(state.summary().is_none());
}

#[test]
fn chart_exclusion_note_and_single_synced_line() {
    let mut state = state_for(Source::Mock);
    let first = state.visible_items()[0].clone();
    state
        .excluded
        .insert((first.name.clone(), first.tab.clone()));
    let (screen, _) = render(&state, 110, 100);
    assert!(
        screen.contains("chart: all rows (row exclusions ignored)"),
        "{screen}"
    );
    assert_eq!(
        screen.matches("synced ").count(),
        1,
        "no duplicate synced label"
    );
    assert!(screen.contains("source=mock"), "{screen}");
    assert!(screen.contains("game=poe2"), "{screen}");
}

fn halfblock_protocol() -> ratatui_image::protocol::Protocol {
    use ratatui::layout::Size;
    use ratatui_image::Resize;
    use ratatui_image::picker::Picker;
    let image = image::RgbaImage::from_pixel(2, 1, image::Rgba([200, 30, 30, 255]));
    Picker::halfblocks()
        .new_protocol(
            image::DynamicImage::ImageRgba8(image),
            Size::new(2, 1),
            Resize::Fit(None),
        )
        .expect("protocol")
}

#[test]
fn the_icon_column_falls_back_to_coloured_glyphs() {
    let mut state = state_for(Source::Mock);
    state.data.items[0].icon_url = Some("https://web.poecdn.com/icon.png".to_owned());
    let mut icons = IconRuntime::glyph_column();
    let (screen, _) = render_with_icons(&state, 110, 100, &mut icons);
    assert!(screen.contains('◆'), "{screen}");
    insta::assert_snapshot!("icons_110x100", screen);
}

#[test]
fn breakdown_uses_category_icons_instead_of_labels() {
    let state = state_for(Source::Mock);
    let (screen, _) = render(&state, 110, 100);
    let first = &state.breakdown()[0];
    let glyph = wealthytui::icons::category_glyph(&first.category);
    let value = wealthytui::money::format_value(first.chaos, RATE);
    assert!(screen.contains(glyph), "{screen}");
    assert!(screen.contains(&value), "{screen}");
    assert!(
        !screen.contains("Div. Cards") && !screen.contains("Uniq. Armours"),
        "category labels must be replaced by icons:\n{screen}"
    );
}

#[test]
fn breakdown_icons_are_three_times_larger_at_110x100() {
    let state = state_for(Source::Mock);
    let (_, hits) = render(&state, 110, 100);
    let rect = action_rect(&hits, &Action::HoverBreakdown(Some("Currency".to_owned())));
    assert_eq!((rect.width, rect.height), (6, 3), "{rect:?}");
}

#[test]
fn hovering_a_breakdown_icon_shows_the_category_tooltip() {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    let action = Action::HoverBreakdown(Some("Divination Cards".to_owned()));
    let (screen, hits) = render(&state, 110, 100);
    assert!(
        !screen.contains("Divination Cards"),
        "the label must be hidden before hovering"
    );
    let rect = action_rect(&hits, &action);
    let moved = |column, row| MouseEvent {
        kind: MouseEventKind::Moved,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, moved(rect.x, rect.y), &hits);
    assert_eq!(state.hovered_breakdown.as_deref(), Some("Divination Cards"));

    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Divination Cards"), "{screen}");
    insta::assert_snapshot!("hover_breakdown_110x100", screen);

    // Moving onto the tooltip keeps the same category, even when the line overlaps another cell.
    let tooltip = hits
        .iter()
        .filter(|(_, hit)| *hit == action)
        .last()
        .map(|(rect, _)| *rect)
        .expect("tooltip hit rect");
    wealthytui::input::handle_mouse(&mut state, moved(tooltip.x, tooltip.y), &hits);
    assert_eq!(state.hovered_breakdown.as_deref(), Some("Divination Cards"));

    // Moving away clears it, and an overlay hides it even if the hover state was not updated.
    wealthytui::input::handle_mouse(&mut state, moved(0, 0), &hits);
    let (screen, _) = render(&state, 110, 100);
    assert!(!screen.contains("Divination Cards"), "{screen}");

    state.hovered_breakdown = Some("Divination Cards".to_owned());
    state.filters_open = true;
    let (screen, _) = render(&state, 110, 100);
    assert!(!screen.contains("Divination Cards"), "{screen}");
}

#[test]
fn hovering_the_chart_shows_the_time_and_value() {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    let (_, hits) = render(&state, 110, 100);
    let (rect, _) = hits
        .iter()
        .find(|(_, action)| matches!(action, Action::HoverChart(Some(_))))
        .map(|(rect, action)| (*rect, action.clone()))
        .expect("a chart hover column");
    let moved = |column, row| MouseEvent {
        kind: MouseEventKind::Moved,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, moved(rect.x, rect.y), &hits);
    let hover = state.hovered_chart.clone().expect("hovered chart");
    assert!(hover.text.contains('d'), "{}", hover.text);

    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains(&hover.text), "{screen}");
    insta::assert_snapshot!("hover_chart_110x100", screen);

    wealthytui::input::handle_mouse(&mut state, moved(0, 0), &hits);
    assert!(state.hovered_chart.is_none());
}

fn public_state() -> AppState {
    let mut state = state_for(Source::Mock);
    state.source = "public".to_owned();
    state.game = Game::Poe2;
    state.league = "Conquerors of Wraeclast".to_owned();
    state.database = "/tmp/wealthytui-evidence/public.sqlite3".into();
    state.public_account = "Example#1234".to_owned();
    state.public_markers = "1:mirror".to_owned();
    state
}

#[test]
fn public_config_popup_edits_saves_clears_closes_and_escapes() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut state = public_state();
    state.public_account.clear();
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::TogglePublicConfig);
    assert!(state.public_config_open);
    assert_eq!(
        state.public_config_focus,
        Some(wealthytui::app::PublicConfigField::Account)
    );

    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Public source"), "{screen}");
    assert!(screen.contains("Account handle (Name#1234)"), "{screen}");
    assert!(
        screen.contains("Markers (price[=Tab], comma-separated)"),
        "{screen}"
    );
    assert!(screen.contains("[Save]"), "{screen}");
    assert!(screen.contains("[Clear]"), "{screen}");
    assert!(screen.contains("[Close]"), "{screen}");

    click_action(&mut state, &hits, &Action::PublicFocusAccount);
    for character in "Example#1234".chars() {
        assert!(!wealthytui::input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE),
        ));
    }
    assert_eq!(state.public_account_input, "Example#1234");

    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::PublicFocusMarkers);
    for _ in 0..state.public_markers_input.len() {
        wealthytui::input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        );
    }
    for character in "99:exalted=Currency, 2:mirror=Essence".chars() {
        wealthytui::input::handle_key(
            &mut state,
            KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE),
        );
    }
    assert_eq!(
        state.public_markers_input,
        "99:exalted=Currency, 2:mirror=Essence"
    );

    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::SavePublicConfig);
    assert!(!state.public_config_open);
    assert_eq!(state.public_account, "Example#1234");
    assert_eq!(
        state.public_markers,
        "99:exalted=Currency, 2:mirror=Essence"
    );
    assert!(state.pending_public_settings);

    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::TogglePublicConfig);
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("[ Example#1234 ]"), "{screen}");
    assert!(
        screen.contains("[ 99:exalted=Currency, 2:mirror=Essence ]"),
        "{screen}"
    );
    click_action(&mut state, &hits, &Action::ClearPublicConfig);
    assert_eq!(state.public_account, "");
    assert_eq!(state.public_markers, "1:mirror");
    assert_eq!(state.public_account_input, "");
    assert_eq!(state.public_markers_input, "1:mirror");

    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::PublicFocusAccount);
    state.public_account_input = "bad".to_owned();
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::SavePublicConfig);
    assert!(
        state.public_config_open,
        "invalid input keeps the popup open"
    );
    assert!(state.public_config_error.is_some());
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("Name#1234"), "{screen}");

    wealthytui::input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!state.public_config_open, "Esc closes the config modal");

    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::TogglePublicConfig);
    let (_, hits) = render(&state, 110, 100);
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert!(
        !state.public_config_open,
        "clicking outside closes the modal"
    );
}

#[test]
fn public_state_shows_context_guidance_and_keeps_last_good_data() {
    let state = public_state();
    let (screen, _) = render(&state, 110, 100);
    for expected in [
        "Example#1234",
        "marker 1:mirror",
        "public tabs only; private/unpriced tabs are not counted",
        "[Public]",
        "Divine Orb",
    ] {
        assert!(
            screen.contains(expected),
            "missing {expected:?} in:\n{screen}"
        );
    }

    let mut no_account = public_state();
    no_account.public_account.clear();
    no_account.data.items.clear();
    no_account.data.tabs.clear();
    no_account.snapshot_id = None;
    no_account.status_error = Some(
        "No public account configured — click [Public] to enter Name#1234 and Save".to_owned(),
    );
    let (screen, _) = render(&no_account, 110, 100);
    assert!(
        screen.contains("No public account configured — click [Public]"),
        "{screen}"
    );
    assert!(screen.contains("marker 1:mirror"), "{screen}");

    let mut error = public_state();
    error.status_error = Some("public scan incomplete: search budget exhausted".to_owned());
    let (screen, _) = render(&error, 110, 100);
    assert!(screen.contains("public scan incomplete"), "{screen}");
    assert!(
        screen.contains("Divine Orb"),
        "last good data stays visible: {screen}"
    );

    let mut warning = public_state();
    warning.provider_warning =
        Some("1 vanished listing(s) were skipped between search and fetch".to_owned());
    let (screen, _) = render(&warning, 110, 100);
    assert!(screen.contains("1 vanished listing(s)"), "{screen}");
    assert!(screen.contains("public tabs only"), "{screen}");
}

#[test]
fn public_tab_chips_show_marker_ordered_tabs() {
    let mut state = public_state();
    state.public_markers =
        "1:mirror=Currency, 2:mirror=Essence, 3:mirror=Ritual, 4:mirror=Delirium".to_owned();
    state.data.items.clear();
    state.data.tabs = ["Currency", "Essence", "Ritual", "Delirium"]
        .into_iter()
        .enumerate()
        .map(|(position, name)| wealthytui::model::StashTab {
            id: name.to_ascii_lowercase(),
            name: name.to_owned(),
            colour: Some("#6b7280".to_owned()),
            position: position as u32,
            item_count: 0,
            total_chaos: 0.0,
            stale: false,
            kind: None,
        })
        .collect();
    let (screen, _) = render(&state, 110, 100);
    assert!(
        screen.contains(
            "markers 1:mirror=Currency, 2:mirror=Essence, 3:mirror=Ritual, 4:mirror=Delirium"
        ),
        "{screen}"
    );
    let mut last = 0;
    for chip in ["Currency", "Essence", "Ritual", "Delirium"] {
        let at = screen
            .find(chip)
            .unwrap_or_else(|| panic!("missing {chip} in:\n{screen}"));
        assert!(at >= last, "{chip} is out of order in:\n{screen}");
        last = at;
    }
}

#[test]
fn public_state_snapshots() {
    let sizes = [(110u16, 100u16), (100, 60), (130, 90), (53, 116)];
    let loaded = public_state();

    let mut no_account = public_state();
    no_account.public_account.clear();
    no_account.data.items.clear();
    no_account.data.tabs.clear();
    no_account.snapshot_id = None;
    no_account.status_error = Some(
        "No public account configured — click [Public] to enter Name#1234 and Save".to_owned(),
    );

    let mut error = public_state();
    error.status_error = Some(
        "public scan incomplete: search budget of 5 queries exhausted after collecting 100 of 250 listing ids"
            .to_owned(),
    );

    let mut config = public_state();
    config.public_markers =
        "1:mirror=Currency, 2:mirror=Essence, 3:mirror=Ritual, 4:mirror=Delirium".to_owned();
    config.public_config_open = true;
    config.public_config_focus = Some(wealthytui::app::PublicConfigField::Account);
    config.public_account_input = config.public_account.clone();
    config.public_markers_input = config.public_markers.clone();

    for (name, state) in [
        ("loaded", loaded),
        ("no_account", no_account),
        ("error", error),
        ("config", config),
    ] {
        for (width, height) in sizes {
            let (screen, _) = render(&state, width, height);
            insta::assert_snapshot!(format!("public_{name}_{width}x{height}"), screen);
        }
    }
}

#[test]
fn the_threshold_popup_saves_the_price_threshold() {
    let mut state = state_for(Source::Mock);
    state.price_threshold = Some(2.0);
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::ToggleSettings);
    assert!(state.settings_open);
    assert_eq!(state.settings_input, "2");

    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Minimum stack value (chaos)"), "{screen}");
    assert!(screen.contains("[2]"), "{screen}");
    insta::assert_snapshot!("settings_110x100", screen);
    click_action(&mut state, &hits, &Action::SaveSettings);
    assert!(!state.settings_open);
    assert_eq!(state.price_threshold, Some(2.0));
    assert!(state.pending_settings);
}

#[test]
fn clicking_a_breakdown_icon_filters_the_table_to_that_category() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    let (_, hits) = render(&state, 110, 100);
    let rect = action_rect(
        &hits,
        &Action::HoverBreakdown(Some("Divination Cards".to_owned())),
    );
    let mouse = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rect.x + rect.width / 2,
        row: rect.y + rect.height / 2,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);

    assert_eq!(state.filters.category.as_deref(), Some("Divination Cards"));
    let items = state.visible_items();
    assert!(
        !items.is_empty(),
        "the mock data must have divination cards"
    );
    assert!(
        items.iter().all(|item| item.category == "Divination Cards"),
        "{:?}",
        items
            .iter()
            .map(|item| item.category.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn popups_hide_only_the_images_they_cover() {
    let mut state = state_for(Source::Mock);
    let url = "https://web.poecdn.com/icon.png";
    for item in &mut state.data.items {
        item.icon_url = Some(url.to_owned());
    }
    let mut icons = IconRuntime::with_picker(ratatui_image::picker::Picker::halfblocks(), None);
    icons.cache_protocol(url, halfblock_protocol());

    let (_, hits) = render_with_icons(&state, 110, 100, &mut icons);
    let rect = *icons
        .drawn_rects()
        .iter()
        .find(|rect| matches!(hits.find(rect.x, rect.y), Some(Action::SelectRow(_))))
        .expect("table icon drawn");
    assert!(matches!(
        hits.find(rect.x, rect.y),
        Some(Action::SelectRow(_))
    ));

    // 110×100 Filters popup: width 54, height 9, centred.
    let filters = ratatui::layout::Rect::new(28, 45, 54, 9);
    state.filters_open = true;
    let _ = render_with_icons(&state, 110, 100, &mut icons);
    assert!(
        !icons.drawn_rects().is_empty(),
        "icons outside the popup must stay as images"
    );
    assert!(
        icons
            .drawn_rects()
            .iter()
            .all(|rect| rect.intersection(filters).area() == 0),
        "no image may be drawn under the popup"
    );

    // The status line is not a popup; it must not hide any icons.
    state.filters_open = false;
    state.status_error = Some("Session expired".to_owned());
    let _ = render_with_icons(&state, 110, 100, &mut icons);
    assert!(
        !icons.drawn_rects().is_empty(),
        "the status line must not hide icons"
    );

    state.status_error = None;
    let _ = render_with_icons(&state, 110, 100, &mut icons);
    let _ = icons.drawn_rects().first().copied().expect("image drawn");
    state.scroll = 2;
    let _ = render_with_icons(&state, 110, 100, &mut icons);
    assert!(
        !icons.drawn_rects().is_empty(),
        "scrolling keeps drawing the newly visible rows"
    );

    state.view = ViewMode::Snapshots;
    let (_, hits) = render_with_icons(&state, 110, 100, &mut icons);
    assert!(
        icons
            .drawn_rects()
            .iter()
            .all(|rect| !matches!(hits.find(rect.x, rect.y), Some(Action::SelectRow(_)))),
        "leaving the table clears table images"
    );
}

#[test]
fn the_game_toggle_is_rendered_and_clickable() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("[PoE2]"), "{screen}");
    assert!(screen.contains(" PoE1 "), "{screen}");
    let (rect, _) = hits
        .iter()
        .find(|(_, action)| *action == Action::SetGame(Game::Poe1))
        .expect("PoE1 game hit rect");
    let mouse = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rect.x,
        row: rect.y,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert_eq!(state.pending_game, Some(Game::Poe1));
}

#[test]
fn live_state_shows_both_clocks_and_the_re_read_hint() {
    let mut state = state_for(Source::Poe1);
    state.source = "live".to_owned();
    state.synced_at = NOW - 3_600_000;
    state.read_at = NOW - 60_000;
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("synced 1 h ago"), "{screen}");
    assert!(screen.contains("read 1 min ago"), "{screen}");
    assert!(
        !screen.contains("[/ search]"),
        "the redundant shortcut line is gone: {screen}"
    );
    assert!(
        screen.contains("[ / Search… ]"),
        "the toolbar still has the search button: {screen}"
    );
}

#[test]
fn padded_checkbox_and_row_cursor_are_visible() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    state.row_cursor = 1;
    let (screen, hits) = render(&state, 110, 100);
    let name = state.visible_items()[1].name.clone();
    let tab = state.visible_items()[1].tab.clone();
    assert!(
        screen
            .lines()
            .any(|line| line.contains('▸') && line.contains(&name)),
        "row cursor marker missing for {name}"
    );
    let rect = action_rect(&hits, &Action::ToggleRow(name.clone(), tab.clone()));
    assert!(rect.width >= 5, "checkbox hit rect should be padded");
    let mouse = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rect.x + rect.width - 1,
        row: rect.y,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert!(state.is_excluded(&name, &tab));
}

#[test]
fn input_is_processed_while_a_slow_sync_runs() {
    use std::time::{Duration, Instant};
    use wealthytui::sync::{self, SyncConfig};
    let mut state = state_for(Source::Mock);
    state.now = NOW;
    let dir = tempfile::tempdir().unwrap();
    let config = SyncConfig {
        source: Source::Mock,
        request: wealthytui::providers::LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1337,
            tabs: None,
        },
        database: dir.path().join("slow.sqlite3"),
        database_override: None,
        league: "Forbidden Rites".to_owned(),
        fault: None,
        delay: Duration::from_secs(3),
        mock_rate: Some(RATE),
        mock_items: 28,
        confirm_total: None,
        allow_sync_post: false,
        price_threshold: None,
        preloaded_stash: None,
        cancel: None,
        ggg: GggConfig::default(),
        public: wealthytui::providers::PublicConfig::default(),
        regex_data: None,
    };
    let mut handle = sync::start(config, NOW);
    let started = Instant::now();
    assert!(!wealthytui::input::handle_key(
        &mut state,
        ratatui::crossterm::event::KeyEvent::new(
            ratatui::crossterm::event::KeyCode::Char('/'),
            ratatui::crossterm::event::KeyModifiers::NONE,
        ),
    ));
    for character in "divine".chars() {
        wealthytui::input::handle_key(
            &mut state,
            ratatui::crossterm::event::KeyEvent::new(
                ratatui::crossterm::event::KeyCode::Char(character),
                ratatui::crossterm::event::KeyModifiers::NONE,
            ),
        );
    }
    assert!(state.search_focused);
    assert_eq!(state.search, "divine");
    let before_resize = state.scroll;
    state.clamp_viewport(4);
    assert!(state.scroll <= before_resize);
    assert!(started.elapsed() < Duration::from_secs(1));
    handle.cancel_and_join();
}

#[test]
fn syncing_state_has_a_spinner() {
    let mut state = state_for(Source::Mock);
    state.syncing = true;
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("Syncing…"), "{screen}");
}

#[test]
fn suspicious_result_has_a_manual_accept_button() {
    let mut state = state_for(Source::Mock);
    let data = state.data.clone();
    let prices = state.prices.clone();
    state.apply_sync_suspicious(
        wealthytui::app::PendingSuspicion {
            league: state.league.clone(),
            data,
            prices,
            total_chaos: 10.0,
            previous_total_chaos: 1_000.0,
            taken_at: NOW,
            provider_warning: None,
        },
        NOW,
    );
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Accept suspicious"), "{screen}");
    assert!(screen.contains("Accept suspicious"), "{screen}");
    click_action(&mut state, &hits, &Action::AcceptSuspicious);
    assert!(state.accept_suspicious);
}

#[test]
fn accepting_a_suspicious_result_writes_it_manually() {
    use wealthytui::store::Store;
    let mut state = state_for(Source::Mock);
    let data = state.data.clone();
    let prices = state.prices.clone();
    state.apply_sync_suspicious(
        wealthytui::app::PendingSuspicion {
            league: state.league.clone(),
            data,
            prices,
            total_chaos: 10.0,
            previous_total_chaos: 1_000.0,
            taken_at: NOW,
            provider_warning: None,
        },
        NOW,
    );
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("accept.sqlite3")).unwrap();
    assert!(wealthytui::tui::accept_pending_suspicion(
        &mut state, &mut store, NOW
    ));
    assert!(state.suspicious.is_none());
    assert!(
        state
            .status_message
            .as_deref()
            .unwrap_or_default()
            .contains("accepted manually")
    );
    assert_eq!(
        store.points(Game::Poe2, "Forbidden Rites").unwrap().len(),
        1
    );
}

#[test]
fn secrets_never_reach_the_status_bar() {
    use wealthytui::errors::SyncError;
    let mut state = state_for(Source::Mock);
    state.status_error = Some(SyncError::Malformed("cookie=super-secret".to_owned()).status_text());
    let (screen, _) = render(&state, 110, 100);
    assert!(!screen.contains("super-secret"), "{screen}");
    assert!(screen.contains("[redacted]"), "{screen}");
}

#[test]
fn provider_failures_never_reach_the_status_bar_with_a_secret() {
    use wealthytui::errors::SyncError;
    use wealthytui::providers::ProviderError;
    for error in [
        ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "cookie=super-secret".to_owned(),
        },
        ProviderError::Unavailable {
            provider: "wealthy-exile",
            detail: "session=super-secret".to_owned(),
        },
    ] {
        let mut state = state_for(Source::Mock);
        state.status_error = Some(SyncError::from(error).status_text());
        let (screen, _) = render(&state, 110, 100);
        assert!(!screen.contains("super-secret"), "{screen}");
        assert!(!screen.contains("cookie="), "{screen}");
        assert!(!screen.contains("session="), "{screen}");
    }
}

#[test]
fn fault_state_snapshots() {
    use wealthytui::errors::SyncError;
    let cases = [
        ("auth", SyncError::AuthExpired),
        ("ratelimit", SyncError::RateLimited { retry_after: 42 }),
        ("timeout", SyncError::Timeout),
        (
            "malformed",
            SyncError::Malformed("unexpected field".to_owned()),
        ),
        ("empty", SyncError::Empty),
    ];
    for (name, error) in cases {
        let mut state = state_for(Source::Mock);
        state.source = "ggg".to_owned();
        if error == SyncError::AuthExpired {
            // The live source rewrites the auth failure to point at `auth oauth login`.
            state.apply_sync_failure(error.clone(), state.now);
        } else {
            state.status_error = Some(error.status_text());
        }
        let (screen, _) = render(&state, 110, 100);
        assert!(screen.contains("Divine Orb"), "last good data must remain");
        let expected = state.status_error.clone().expect("a typed error is shown");
        assert!(screen.contains(&expected), "{screen}");
        insta::assert_snapshot!(format!("fault_{name}_110x100"), screen);
    }

    let mut partial = state_for(Source::Mock);
    partial.status_message = Some(
        SyncError::PartialTabs {
            ok: 11,
            failed: vec!["Gem Stash".to_owned()],
        }
        .status_text(),
    );
    let (screen, _) = render(&partial, 110, 100);
    assert!(
        screen.contains("11/12 tabs synced (Gem Stash stale)"),
        "{screen}"
    );
    assert!(screen.contains("Divine Orb"), "last good data must remain");
    insta::assert_snapshot!("fault_partial_110x100", screen);
}

#[test]
fn stale_marker_appears_after_one_hour() {
    let mut state = state_for(Source::Mock);
    state.synced_at = NOW - 3_600_001;
    let (stale, _) = render(&state, 110, 100);
    assert!(stale.contains("STALE >1h"), "{stale}");
    state.synced_at = NOW - 3_600_000;
    let (fresh, _) = render(&state, 110, 100);
    assert!(!fresh.contains("STALE >1h"), "{fresh}");
}

#[test]
fn wheel_scrolls_only_over_the_table() {
    let mut state = state_for(Source::Mock);
    state.filters = wealthytui::app::Filters::default();
    let (_, hits) = render(&state, 110, 100);
    let table = action_rect(&hits, &Action::ScrollTarget);
    let wheel = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::ScrollDown,
        column: table.x + 5,
        row: table.y + 4,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, wheel, &hits);
    assert!(state.scroll > 0, "wheel over table should scroll");
    let before = state.scroll;
    let outside = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::ScrollDown,
        column: 0,
        row: 99,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, outside, &hits);
    assert_eq!(state.scroll, before, "wheel outside the table is a no-op");
}

#[test]
fn empty_space_clicks_are_no_ops() {
    let mut state = state_for(Source::Mock);
    let (_, hits) = render(&state, 110, 100);
    assert!(hits.find(5, 99).is_none(), "status bar is not clickable");
    let before_tab = state.selected_tab.clone();
    let before_search = state.search.clone();
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: 5,
        row: 99,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert_eq!(state.selected_tab, before_tab);
    assert_eq!(state.search, before_search);
}

#[test]
fn clicking_outside_the_filters_popup_closes_it() {
    let mut state = state_for(Source::Mock);
    state.filters_open = true;
    let (_, hits) = render(&state, 110, 100);
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: 0,
        row: 0,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert!(!state.filters_open);
}

// ---- Tab tracker (step 2) ----

#[test]
fn the_tracker_popup_lists_the_tabs_and_toggles_tracking() {
    let mut state = state_for(Source::Mock);
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[
            ("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned()),
            ("b".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
        ],
        &[],
    );
    let (_, hits) = render(&state, 110, 100);
    click_action(&mut state, &hits, &Action::ToggleTabTracker);
    assert!(state.tracker_open, "opening the tracker");
    assert_eq!(state.tracker.tabs.len(), 2);

    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Tracked tabs"), "{screen}");
    assert!(screen.contains("[ ] $$$"), "{screen}");
    assert!(screen.contains("(CurrencyStash)"), "{screen}");

    click_action(&mut state, &hits, &Action::TrackerToggleRow(0));
    assert_eq!(state.tracker.tracked_count(), 1);
    assert_eq!(state.tracker.cursor, 0, "clicking a row moves the cursor");

    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("[x] $$$"), "{screen}");
    assert!(screen.contains("1/10 tracked"), "{screen}");
    assert!(screen.contains("Reading: $$$"), "{screen}");

    click_action(&mut state, &hits, &Action::TrackerSave);
    assert!(!state.tracker_open);
    assert!(
        state.pending_tracker_save,
        "Save asks the I/O loop to persist"
    );
}

#[test]
fn the_tracker_cap_is_ten_tabs() {
    let mut state = state_for(Source::Mock);
    let available: Vec<(String, String, String)> = (0..12)
        .map(|index| {
            (
                format!("tab{index}"),
                format!("Tab {index}"),
                "NormalStash".to_owned(),
            )
        })
        .collect();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(&available, &[]);
    for index in 0..10 {
        wealthytui::app::update(&mut state, Action::TrackerToggleRow(index));
    }
    wealthytui::app::update(&mut state, Action::TrackerToggleRow(10));
    assert_eq!(state.tracker.tracked_count(), 10);
    assert_eq!(
        state.status_message.as_deref(),
        Some(wealthytui::app::TRACKER_FULL_MESSAGE)
    );
}

#[test]
fn the_tracker_has_no_shortcuts_except_escape() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut state = state_for(Source::Mock);
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[
            ("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned()),
            ("b".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
        ],
        &[],
    );
    state.tracker_open = true;
    fn key(state: &mut AppState, code: KeyCode) {
        wealthytui::input::handle_key(state, KeyEvent::new(code, KeyModifiers::NONE));
    }
    for code in [
        KeyCode::Char('k'),
        KeyCode::Down,
        KeyCode::Char(' '),
        KeyCode::Char('x'),
        KeyCode::Char('r'),
        KeyCode::Char('h'),
        KeyCode::Enter,
        KeyCode::Char('q'),
    ] {
        key(&mut state, code);
    }
    assert!(state.tracker_open, "only Esc closes the tracker");
    assert_eq!(state.tracker.tracked_count(), 0, "Space/x did nothing");
    assert!(!state.pending_tracker_save, "Enter did not save");
    key(&mut state, KeyCode::Esc);
    assert!(!state.tracker_open);
}

#[test]
fn chips_only_filter_the_table_and_never_save_or_sync() {
    let mut state = state_for(Source::Mock);
    let tab = state.tabs()[0].clone();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[(tab.id.clone(), tab.name.clone(), String::new())],
        std::slice::from_ref(&tab.id),
    );
    let tracked_before = state.tracker.tracked_count();
    let (_, hits) = render(&state, 110, 100);
    click_action(
        &mut state,
        &hits,
        &Action::SelectTab(Some(tab.name.clone())),
    );
    assert_eq!(
        state.selected_tab.as_deref(),
        Some(tab.name.as_str()),
        "the chip changes the table filter"
    );
    assert_eq!(
        state.tracker.tracked_count(),
        tracked_before,
        "a chip click must not change tracking"
    );
    assert!(
        !state.pending_tracker_save,
        "a chip click must not save tracks or start a sync"
    );
    assert!(
        !state.pending_sync && !state.syncing,
        "a chip click must not queue a sync"
    );
}

#[test]
fn hovering_a_chip_shows_the_tab_total() {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    let tab = state.tabs()[0].clone();
    let total: f64 = state
        .view_items()
        .iter()
        .filter(|item| item.tab == tab.name)
        .map(|item| item.total_chaos())
        .sum();
    let expected = wealthytui::money::format_value(total, RATE);

    let (_, hits) = render(&state, 110, 100);
    let rect = hits
        .iter()
        .find(|(_, action)| {
            matches!(action, Action::HoverChip(Some(chip)) if chip.tab.as_deref() == Some(tab.name.as_str()))
        })
        .map(|(rect, _)| *rect)
        .expect("the tab chip is a hover target");
    let moved = |column, row| MouseEvent {
        kind: MouseEventKind::Moved,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, moved(rect.x + 1, rect.y), &hits);
    assert!(state.hovered_chip.is_some());

    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains(&expected), "missing chip tooltip: {screen}");

    wealthytui::input::handle_mouse(&mut state, moved(0, 0), &hits);
    assert!(
        state.hovered_chip.is_none(),
        "moving away clears the tooltip"
    );
}

#[test]
fn tracker_popup_110x100() {
    let mut state = state_for(Source::Mock);
    let available: Vec<(String, String, String)> = vec![
        ("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned()),
        ("b".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
        ("c".to_owned(), "Gems".to_owned(), "GemStash".to_owned()),
        (
            "d".to_owned(),
            "Uniques".to_owned(),
            "PremiumStash".to_owned(),
        ),
    ];
    state.tracker =
        wealthytui::tabs::TabTracker::from_tabs(&available, &["a".to_owned(), "c".to_owned()]);
    state.tracker_open = true;
    let (screen, _) = render(&state, 110, 100);
    insta::assert_snapshot!("tracker_110x100", screen);
}

#[test]
fn tracker_rows_use_the_tab_colour() {
    let mut state = state_for(Source::Mock);
    let available = vec![wealthytui::tabs::AvailableTab {
        id: "a".to_owned(),
        name: "$$$".to_owned(),
        kind: "CurrencyStash".to_owned(),
        colour: Some("#ff0000".to_owned()),
    }];
    state.tracker = wealthytui::tabs::TabTracker::from_available(&available, &[]);
    state.tracker_open = true;

    let backend = TestBackend::new(110, 100);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut hits = HitRegistry::new();
    let mut icons = IconRuntime::disabled();
    terminal
        .draw(|frame| ui::render(&state, &mut hits, &mut icons, frame))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut found = false;
    for y in 0..100 {
        for x in 0..110 {
            let cell = buffer.cell((x, y)).unwrap();
            if cell.symbol() == "$" {
                assert_eq!(
                    cell.style().fg,
                    Some(ratatui::style::Color::Rgb(255, 0, 0)),
                    "the tracker name should use the provider colour"
                );
                found = true;
                break;
            }
        }
        if found {
            break;
        }
    }
    assert!(found, "the tracker list rendered the tab name");
}

#[test]
fn the_tracker_primary_actions_share_one_row() {
    let mut state = state_for(Source::Mock);
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned())],
        &[],
    );
    state.tracker_open = true;
    let (_, hits) = render(&state, 110, 100);
    let rows = |action: &Action| {
        hits.iter()
            .filter(|(_, hit)| *hit == *action)
            .map(|(rect, _)| rect.y)
            .collect::<Vec<_>>()
    };
    let save = rows(&Action::TrackerSave);
    assert_eq!(save.len(), 1, "Save has one hit rect");
    assert!(rows(&Action::TrackerClear).contains(&save[0]));
    assert!(!save.is_empty());
}

#[test]
fn the_tracker_shows_the_league_button_and_opens_the_picker() {
    let mut state = state_for(Source::Mock);
    state.leagues = vec![
        wealthytui::providers::ggg::LeagueOption {
            id: "Standard".to_owned(),
            name: "Standard".to_owned(),
            current: false,
        },
        wealthytui::providers::ggg::LeagueOption {
            id: "Covens".to_owned(),
            name: "Covens".to_owned(),
            current: true,
        },
    ];
    state.league = "Covens".to_owned();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned())],
        &[],
    );
    state.tracker_open = true;
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("[League: Covens ▾]"), "{screen}");
    assert!(
        !screen.contains("◀"),
        "no left/right league arrows: {screen}"
    );
    assert!(
        hits.iter()
            .any(|(_, hit)| *hit == Action::ToggleLeaguePicker),
        "the league dropdown is clickable"
    );
    click_action(&mut state, &hits, &Action::ToggleLeaguePicker);
    assert!(state.league_picker_open);
}

#[test]
fn the_tracker_explains_a_missing_tab_list_and_offers_a_read_button() {
    let mut state = state_for(Source::Mock);
    state.tracker = wealthytui::tabs::TabTracker::default();
    state.tracker_open = true;
    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("[Read tabs]"), "{screen}");
    assert!(!screen.contains("press r"), "{screen}");
    assert!(
        hits.iter()
            .any(|(_, action)| *action == Action::TrackerRefresh),
        "the read button is clickable"
    );

    // While a fetch is running the popup says so instead of showing the retry.
    state.tracker_loading = true;
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("Reading the tab list"), "{screen}");
}

#[test]
fn the_wheel_over_the_tracker_scrolls_the_tracker_not_the_table() {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    let many: Vec<(String, String, String)> = (0..40)
        .map(|index| {
            (
                format!("tab{index}"),
                format!("Tab {index}"),
                "NormalStash".to_owned(),
            )
        })
        .collect();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(&many, &[]);
    state.tracker_open = true;
    let table_before = state.scroll;
    let (_, hits) = render(&state, 110, 100);
    let rect = hits
        .iter()
        .find(|(_, action)| *action == Action::TrackerScrollTarget)
        .map(|(rect, _)| *rect)
        .expect("the tracker list is a scroll target");
    let mouse = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: rect.x + 2,
        row: rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert_eq!(
        state.scroll, table_before,
        "the table behind must not scroll"
    );
    assert_eq!(state.tracker.scroll, 3, "the tracker list scrolls");
}

#[test]
fn the_league_picker_lists_leagues_and_selects_one() {
    let mut state = state_for(Source::Mock);
    state.leagues = vec![
        wealthytui::providers::ggg::LeagueOption {
            id: "Standard".to_owned(),
            name: "Standard".to_owned(),
            current: true,
        },
        wealthytui::providers::ggg::LeagueOption {
            id: "Hardcore".to_owned(),
            name: "Hardcore".to_owned(),
            current: false,
        },
    ];
    state.league = "Standard".to_owned();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[(
            "a".to_owned(),
            "Currency".to_owned(),
            "CurrencyStash".to_owned(),
        )],
        &[],
    );
    state.tracker_open = true;
    wealthytui::app::update(&mut state, Action::ToggleLeaguePicker);
    assert!(state.league_picker_open);

    let (screen, hits) = render(&state, 110, 100);
    assert!(screen.contains("Leagues"), "{screen}");
    assert!(screen.contains("Standard"), "{screen}");
    assert!(screen.contains("Hardcore"), "{screen}");
    assert!(screen.contains("(current)"), "{screen}");
    for league in ["Standard", "Hardcore"] {
        assert!(
            hits.iter()
                .any(|(_, hit)| { *hit == Action::TrackerSelectLeague(league.to_owned()) }),
            "missing clickable row for {league}"
        );
    }
    assert!(
        hits.iter()
            .any(|(_, hit)| *hit == Action::TrackerCloseLeaguePicker),
        "clicking outside closes the picker"
    );

    click_action(
        &mut state,
        &hits,
        &Action::TrackerSelectLeague("Hardcore".to_owned()),
    );
    assert!(!state.league_picker_open);
    assert_eq!(state.pending_league.as_deref(), Some("Hardcore"));

    // Simulate the switch the I/O loop performs, then click Standard in the picker.
    state.league = "Hardcore".to_owned();
    wealthytui::app::update(&mut state, Action::ToggleLeaguePicker);
    let (_, hits) = render(&state, 110, 100);
    click_action(
        &mut state,
        &hits,
        &Action::TrackerSelectLeague("Standard".to_owned()),
    );
    assert!(!state.league_picker_open);
    assert_eq!(state.pending_league.as_deref(), Some("Standard"));
}

#[test]
fn escape_closes_the_league_picker_but_enter_does_not() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut state = state_for(Source::Mock);
    state.leagues = vec![wealthytui::providers::ggg::LeagueOption {
        id: "Standard".to_owned(),
        name: "Standard".to_owned(),
        current: true,
    }];
    state.league = "Standard".to_owned();
    state.tracker_open = true;
    state.league_picker_open = true;
    wealthytui::input::handle_key(
        &mut state,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    );
    assert!(state.league_picker_open, "Enter does not close the picker");
    wealthytui::input::handle_key(&mut state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!state.league_picker_open);
    assert!(
        state.tracker_open,
        "the tracker stays open under the picker"
    );
}

#[test]
fn league_picker_popup_110x100() {
    let mut state = state_for(Source::Mock);
    state.leagues = ["Standard", "Hardcore", "Covens", "Settlers"]
        .into_iter()
        .enumerate()
        .map(|(index, name)| wealthytui::providers::ggg::LeagueOption {
            id: name.to_owned(),
            name: name.to_owned(),
            current: index == 0,
        })
        .collect();
    state.league = "Standard".to_owned();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned())],
        &[],
    );
    state.tracker_open = true;
    state.league_picker_open = true;
    state.league_cursor = 1;
    let (screen, _) = render(&state, 110, 100);
    insta::assert_snapshot!("league_picker_110x100", screen);
}

#[test]
fn the_wheel_over_the_league_picker_scrolls_it() {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let mut state = state_for(Source::Mock);
    state.leagues = (0..30)
        .map(|index| wealthytui::providers::ggg::LeagueOption {
            id: format!("League {index}"),
            name: format!("League {index}"),
            current: index == 0,
        })
        .collect();
    state.league = "League 0".to_owned();
    state.tracker_open = true;
    state.league_picker_open = true;
    let (_, hits) = render(&state, 110, 100);
    let rect = action_rect(&hits, &Action::TrackerLeagueScrollTarget);
    let mouse = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: rect.x + 2,
        row: rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert_eq!(state.league_scroll, 3, "the league list scrolls");
}

#[test]
fn remove_only_tabs_are_hidden_by_default_and_h_shows_them() {
    let mut state = state_for(Source::Mock);
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[
            (
                "a".to_owned(),
                "Currency".to_owned(),
                "CurrencyStash".to_owned(),
            ),
            (
                "b".to_owned(),
                "Old (Remove-only)".to_owned(),
                "NormalStash".to_owned(),
            ),
        ],
        &[],
    );
    assert_eq!(state.tracker.tabs.len(), 1);
    assert_eq!(state.tracker.hidden_count(), 1);
    wealthytui::app::update(&mut state, Action::TrackerToggleRemoveOnly);
    assert_eq!(state.tracker.tabs.len(), 2);
    assert_eq!(state.tracker.hidden_count(), 0);
}

#[test]
fn tracker_popup_fits_the_narrow_terminal() {
    let mut state = state_for(Source::Mock);
    state.leagues = vec![
        wealthytui::providers::ggg::LeagueOption {
            id: "Standard".to_owned(),
            name: "Standard".to_owned(),
            current: false,
        },
        wealthytui::providers::ggg::LeagueOption {
            id: "Hardcore".to_owned(),
            name: "Hardcore".to_owned(),
            current: true,
        },
    ];
    state.league = "Hardcore".to_owned();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(
        &[
            ("a".to_owned(), "$$$".to_owned(), "CurrencyStash".to_owned()),
            ("b".to_owned(), "Maps".to_owned(), "MapStash".to_owned()),
            (
                "c".to_owned(),
                "Old (Remove-only)".to_owned(),
                "NormalStash".to_owned(),
            ),
        ],
        &["a".to_owned()],
    );
    state.tracker_open = true;
    let (screen, _) = render(&state, 53, 116);
    insta::assert_snapshot!("tracker_53x116", screen);
}

#[test]
fn tracking_ten_tabs_keeps_the_rest_of_the_list_visible() {
    let mut state = state_for(Source::Mock);
    let many: Vec<(String, String, String)> = (0..20)
        .map(|index| {
            (
                format!("tab{index}"),
                format!("Tab {index}"),
                "NormalStash".to_owned(),
            )
        })
        .collect();
    state.tracker = wealthytui::tabs::TabTracker::from_tabs(&many, &[]);
    state.tracker_open = true;
    for index in 0..10 {
        wealthytui::app::update(&mut state, Action::TrackerToggleRow(index));
    }
    assert_eq!(state.tracker.tracked_count(), 10);
    assert_eq!(state.tracker.tabs.len(), 20, "the list is not truncated");
    let (screen, _) = render(&state, 110, 100);
    assert!(
        screen.contains("Tab 10"),
        "rows after the tenth stay visible: {screen}"
    );
    assert!(screen.contains("Tab 11"), "{screen}");
}

fn history_state(item_name: &str) -> AppState {
    let mut state = state_for(Source::Poe1);
    let index = state
        .visible_items()
        .iter()
        .position(|item| item.name == item_name)
        .unwrap_or_else(|| panic!("missing fixture item {item_name}"));
    wealthytui::app::update(&mut state, Action::OpenPriceHistory(index));
    let request = state.pending_history.take().expect("history request");
    let history = wealthytui::history::synthetic_history(&request);
    if let Some(popup) = state.price_history.as_mut() {
        popup.phase = HistoryPhase::Loaded(history);
    }
    state
}

#[test]
fn price_history_popup_currency_snapshots() {
    let state = history_state("Chaos Orb");
    for (width, height) in [(110u16, 100u16), (100, 60), (130, 90), (53, 116)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("Price history"),
            "{width}x{height}: {screen}"
        );
        assert!(screen.contains("Chaos Orb"), "{width}x{height}: {screen}");
        assert!(
            screen.contains("1 Divine Orb"),
            "{width}x{height}: {screen}"
        );
        assert!(
            screen.contains("Volume / hour"),
            "{width}x{height}: {screen}"
        );
        insta::assert_snapshot!(format!("history_currency_{width}x{height}"), screen);
    }
}

#[test]
fn price_history_popup_item_and_states_snapshots() {
    let state = history_state("Thunderstorm - 20/0");
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("Listings"), "{screen}");
    assert!(screen.contains("Price"), "{screen}");
    insta::assert_snapshot!("history_item_110x100", screen);

    let mut loading = history_state("Chaos Orb");
    loading.price_history.as_mut().unwrap().phase = HistoryPhase::Loading;
    loading.pending_history = Some(loading.price_history.as_ref().unwrap().request.clone());
    let (screen, _) = render(&loading, 110, 100);
    assert!(screen.contains("Loading price history"), "{screen}");
    insta::assert_snapshot!("history_loading_110x100", screen);

    let mut failed = history_state("Chaos Orb");
    failed.price_history.as_mut().unwrap().phase =
        HistoryPhase::Failed("No poe.ninja price history for Chaos Orb".to_owned());
    let (screen, hits) = render(&failed, 110, 100);
    assert!(screen.contains("No poe.ninja price history"), "{screen}");
    assert!(screen.contains("[Retry]"), "{screen}");
    assert!(
        hits.iter()
            .any(|(_, action)| *action == Action::RetryPriceHistory),
        "the error state offers a retry button"
    );
    insta::assert_snapshot!("history_error_110x100", screen);
}

fn click_last_action(state: &mut AppState, hits: &HitRegistry<Action>, action: &Action) {
    let rect = hits
        .iter()
        .filter(|(_, candidate)| candidate == action)
        .map(|(rect, _)| *rect)
        .last()
        .unwrap_or_else(|| panic!("no hit rect for {action:?}"));
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + rect.width / 2,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(state, mouse, hits);
}

#[test]
fn history_popup_closes_outside_and_through_its_close_button() {
    let mut state = history_state("Chaos Orb");
    let (_, hits) = render(&state, 110, 100);
    let inside = action_rect(&hits, &Action::HistoryNoop);
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: inside.x + 1,
        row: inside.y + 1,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert!(state.price_history.is_some(), "inside clicks are absorbed");

    let outside = ratatui::crossterm::event::MouseEvent {
        column: 0,
        row: 0,
        ..mouse
    };
    wealthytui::input::handle_mouse(&mut state, outside, &hits);
    assert!(state.price_history.is_none(), "outside click closes");

    let mut state = history_state("Chaos Orb");
    let (_, hits) = render(&state, 110, 100);
    click_last_action(&mut state, &hits, &Action::ClosePriceHistory);
    assert!(state.price_history.is_none(), "[Close] closes");
}

#[test]
fn price_history_retry_uses_the_same_request() {
    let mut state = history_state("Chaos Orb");
    state.price_history.as_mut().unwrap().phase = HistoryPhase::Failed("failed".to_owned());
    let (_, hits) = render(&state, 110, 100);
    let request = state.price_history.as_ref().unwrap().request.clone();
    let generation = state.price_history.as_ref().unwrap().generation;
    click_last_action(&mut state, &hits, &Action::RetryPriceHistory);
    let popup = state.price_history.as_ref().unwrap();
    assert!(popup.phase.is_loading());
    assert_eq!(popup.request, request);
    assert_ne!(popup.generation, generation);
    assert!(state.pending_history.is_some());
}

#[test]
fn price_history_popup_has_no_description_text() {
    let state = history_state("Chaos Orb");
    let (screen, _) = render(&state, 110, 100);
    assert!(!screen.contains("Reforges a rare item"), "{screen}");
    assert!(!screen.contains("Right click this item"), "{screen}");
}

#[test]
fn right_click_on_a_real_table_row_opens_history() {
    let mut state = state_for(Source::Poe1);
    let (_, hits) = render(&state, 110, 100);
    let rect = action_rect(&hits, &Action::SelectRow(0));
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Right,
        ),
        column: rect.x + 2,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    let popup = state.price_history.as_ref().expect("popup");
    assert_eq!(popup.request.item_name, "Divine Orb");
    assert!(state.pending_clipboard.is_none());
}

#[test]
fn hovering_the_history_chart_shows_a_tooltip_instead_of_static_labels() {
    let mut state = history_state("Chaos Orb");
    let (_, hits) = render(&state, 110, 100);
    let (rect, action) = hits
        .iter()
        .find(|(_, action)| matches!(action, Action::HoverPriceHistory(Some(_))))
        .expect("history chart hover target");
    let text = match action {
        Action::HoverPriceHistory(Some(hover)) => hover.text.clone(),
        _ => unreachable!(),
    };
    let mouse = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Moved,
        column: rect.x,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, mouse, &hits);
    assert!(state.hovered_history.is_some());
    let (screen, _) = render(&state, 110, 100);
    assert!(
        screen.contains(&format!(" {text} ")),
        "tooltip text {text:?} missing: {screen}"
    );
    insta::assert_snapshot!("history_hover_110x100", screen);

    let moved_off = ratatui::crossterm::event::MouseEvent {
        column: 0,
        row: 0,
        ..mouse
    };
    wealthytui::input::handle_mouse(&mut state, moved_off, &hits);
    assert!(state.hovered_history.is_none());
}

fn tablets_state() -> AppState {
    let mut state = state_for(Source::Mock);
    let catalog = wealthytui::tablets::TabletCatalog::from_json(
        "0.5.5.10",
        "cd8569b",
        include_str!("fixtures/tablets/poe2re_tablets_synthetic.json"),
    )
    .expect("tablet fixture");
    state.tablet_catalog = Some(catalog);
    state.regex_open = true;
    state
        .tablet_builder
        .rarities
        .toggle(wealthytui::tablets::TabletRarity::Rare);
    state
        .tablet_builder
        .types
        .toggle(wealthytui::tablets::TabletType::Ritual);
    state.tablet_builder.min_uses = Some(10);
    state.tablet_builder.toggle_affix(-2044629037);
    state
        .tablet_builder
        .selection_mut(-2044629037)
        .unwrap()
        .value = Some(15);
    state
}

#[test]
fn update_available_button_opens_the_release_page() {
    let mut state = tablets_state();
    state.regex_open = false;
    state.update_available = Some(wealthytui::update::LatestRelease {
        tag_name: "v9.9.9".to_owned(),
        html_url: "https://example.test/release".to_owned(),
    });
    for (width, height) in [(110, 100), (53, 116)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("[Update Available]"),
            "update button missing at {width}x{height}: {screen}"
        );
        insta::assert_snapshot!(format!("update_available_{width}x{height}"), screen);
    }

    let (_, hits) = render(&state, 110, 100);
    let (rect, _) = hits
        .iter()
        .find_map(|(rect, action)| match action {
            Action::OpenUpdatePage => Some((*rect, ())),
            _ => None,
        })
        .expect("update button");
    let click = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + 1,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, click, &hits);
    assert_eq!(
        state.pending_update_open.as_deref(),
        Some("https://example.test/release")
    );
}

#[test]
fn tablet_builder_snapshots() {
    let state = tablets_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116), (116, 50)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("Tablets · "),
            "tablet popup missing at {width}x{height}: {screen}"
        );
        assert!(
            !screen.contains("[Update Available]"),
            "up-to-date builds must not show the update button"
        );
        insta::assert_snapshot!(format!("tablets_{width}x{height}"), screen);
    }
}

#[test]
fn tablet_loading_and_error_states_render() {
    let mut loading = state_for(Source::Mock);
    loading.regex_open = true;
    let (screen, _) = render(&loading, 110, 100);
    assert!(screen.contains("Loading regex data"));
    insta::assert_snapshot!("tablets_loading_110x100", screen);

    let mut error = loading.clone();
    error.tablet_error = Some("Could not load tablet data: poe2.re timed out".to_owned());
    let (screen, _) = render(&error, 110, 100);
    assert!(screen.contains("Could not load tablet data"));
    assert!(screen.contains("[Retry]"));
    insta::assert_snapshot!("tablets_error_110x100", screen);
}

fn waystones_state() -> AppState {
    let mut state = state_for(Source::Mock);
    let catalog = wealthytui::tablets::TabletCatalog::from_json(
        "0.5.5.10",
        "cd8569b",
        include_str!("fixtures/tablets/poe2re_waystones_synthetic.json"),
    )
    .expect("waystone fixture");
    state.waystone_catalog = Some(catalog);
    state.regex_open = true;
    state.regex_mode = wealthytui::regex::RegexMode::Waystones;
    state.waystone_builder.rarities.rare = true;
    state.waystone_builder.tier_min = 5;
    state.waystone_builder.tier_max = 10;
    state.waystone_builder.revives_min = 1;
    state.waystone_builder.revives_max = 2;
    state.waystone_builder.stats.item_rarity = "80".to_owned();
    state.waystone_builder.state.delirious = true;
    let id = state
        .waystone_catalog
        .as_ref()
        .unwrap()
        .tokens
        .iter()
        .find(|token| token.regex == "tak")
        .unwrap()
        .id;
    state.waystone_builder.toggle_wanted(id);
    state
}

#[test]
fn waystone_builder_snapshots() {
    let state = waystones_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116), (116, 50)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("Waystones · "),
            "waystone popup missing at {width}x{height}: {screen}"
        );
        insta::assert_snapshot!(format!("waystones_{width}x{height}"), screen);
    }
}

fn vendor_state() -> AppState {
    let mut state = state_for(Source::Mock);
    state.regex_open = true;
    state.regex_mode = wealthytui::regex::RegexMode::Vendor;
    {
        let group = &mut state.vendor_builder.groups[0];
        group.condition = wealthytui::vendor::VendorCondition::And;
        group.quality = true;
        group.rare = true;
        group.fire_res = true;
        group.cold_res = true;
        group.move30 = true;
        group.move25 = true;
        group.physical = true;
        group.spirit = true;
        group.item_level_min = 10;
        group.item_level_max = 20;
        group.rings = true;
        group.amulets = true;
    }
    state.vendor_builder.add_group();
    {
        let group = &mut state.vendor_builder.groups[1];
        group.condition = wealthytui::vendor::VendorCondition::Or;
        group.quality = true;
        group.rings = true;
    }
    state.vendor_builder.select(0);
    state
}

#[test]
fn vendor_builder_snapshots() {
    let state = vendor_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116), (116, 50)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("Vendor"),
            "vendor popup missing at {width}x{height}: {screen}"
        );
        insta::assert_snapshot!(format!("vendor_{width}x{height}"), screen);
    }
}

#[test]
fn every_regex_page_shows_copy_and_clear() {
    for state in [
        tablets_state(),
        waystones_state(),
        vendor_state(),
        poe1_vendor_state(),
        poe1_gems_state(),
        poe1_maps_state(),
    ] {
        for (width, height) in [(110, 100), (53, 116)] {
            let (screen, hits) = render(&state, width, height);
            assert!(
                screen.contains("[Clear]"),
                "Clear missing at {width}x{height}: {screen}"
            );
            assert!(
                hits.iter().any(|(_, action)| matches!(
                    action,
                    Action::TabletClear
                        | Action::WaystoneClear
                        | Action::VendorClear
                        | Action::Poe1Clear
                )),
                "Clear action missing for {:?} at {width}x{height}",
                state.regex_mode
            );
        }
    }
}

#[test]
fn regex_footer_shows_the_copy_confirmation() {
    let mut state = tablets_state();
    let length = state
        .tablet_builder
        .length(state.tablet_catalog.as_ref().unwrap());
    state.regex_copy_until = Some(NOW + 1_000);
    state.regex_copy_chars = Some(length);
    let (screen, _) = render(&state, 110, 100);
    assert!(
        screen.contains(&format!("✓ Copied {length} chars")),
        "copy indicator missing: {screen}"
    );
    insta::assert_snapshot!("tablets_copied_110x100", screen);

    state.now = NOW + 2_000;
    let (screen, _) = render(&state, 110, 100);
    assert!(!screen.contains("Copied"));
}

#[test]
fn vendor_search_filters_the_condition_list() {
    let mut state = vendor_state();
    state.vendor_search = "rings".to_owned();
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("Rings"));
    assert!(!screen.contains("Quality"));
    assert!(!screen.contains("Item property"));
}

fn poe1_regex_state() -> AppState {
    let mut state = state_for(Source::Poe1);
    state.poe1_gems_catalog = Some(
        wealthytui::poe1_gems::GemsCatalog::from_json(
            "3.30.0.4.3",
            "17bc109",
            include_str!("fixtures/tablets/poe1re_gems_synthetic.json"),
        )
        .expect("gem fixture"),
    );
    state.poe1_map_catalog = Some(
        wealthytui::poe1_maps::MapCatalog::from_json(
            "3.30.0.4.3",
            "17bc109",
            include_str!("fixtures/tablets/poe1re_maps_synthetic.json"),
        )
        .expect("map fixture"),
    );
    state.regex_open = true;
    state.regex_mode = wealthytui::regex::RegexMode::Poe1Vendor;
    state
}

fn poe1_vendor_state() -> AppState {
    let mut state = poe1_regex_state();
    for toggle in [
        wealthytui::poe1_vendor::Poe1VendorToggle::Rrr,
        wealthytui::poe1_vendor::Poe1VendorToggle::Rrg,
        wealthytui::poe1_vendor::Poe1VendorToggle::AnySixSocket,
        wealthytui::poe1_vendor::Poe1VendorToggle::MovementTen,
        wealthytui::poe1_vendor::Poe1VendorToggle::PlusLightning,
        wealthytui::poe1_vendor::Poe1VendorToggle::WeaponAxe,
    ] {
        state.poe1_vendor_builder.toggle(toggle);
    }
    state
}

#[test]
fn poe1_vendor_builder_snapshots() {
    let state = poe1_vendor_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116), (116, 50)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("3-link colours"),
            "poe1 vendor controls missing at {width}x{height}: {screen}"
        );
        assert!(screen.contains("Vendor"));
        assert!(screen.contains("[x]"), "vendor rows must use checkboxes");
        assert!(screen.contains("●"), "vendor socket icons missing");
        insta::assert_snapshot!(format!("poe1_vendor_{width}x{height}"), screen);
    }
}

#[test]
fn poe1_vendor_socket_chains_use_images_when_the_terminal_supports_them() {
    let state = poe1_vendor_state();
    let mut icons = IconRuntime::with_picker(ratatui_image::picker::Picker::halfblocks(), None);
    wealthytui::poe1_socket_icons::preload(&mut icons);
    assert!(
        icons.protocol_count() >= 32,
        "all distinct socket chains should be preloaded"
    );
    let (screen, _) = render_with_icons(&state, 116, 50, &mut icons);
    assert!(
        screen.contains("3-link colours"),
        "vendor controls missing: {screen}"
    );
    let widths: Vec<u16> = icons.drawn_rects().iter().map(|rect| rect.width).collect();
    assert!(
        widths.len() >= 5,
        "expected several socket chain images, got {widths:?}"
    );
    assert!(
        widths.iter().any(|width| *width >= 4),
        "expected a multi-socket chain image, got {widths:?}"
    );
}

fn poe1_gems_state() -> AppState {
    let mut state = poe1_regex_state();
    state.regex_mode = wealthytui::regex::RegexMode::Poe1Gems;
    state.poe1_gems_builder.toggle(1);
    state.poe1_gems_builder.toggle(2);
    state.poe1_gems_builder.level_enabled = true;
    state.poe1_gems_builder.level_min = "5".to_owned();
    state.poe1_gems_builder.level_max = "10".to_owned();
    state.poe1_gems_builder.quality_enabled = true;
    state.poe1_gems_builder.quality_min = "20".to_owned();
    state.poe1_gems_builder.quality_max = "20".to_owned();
    state
}

#[test]
fn poe1_gems_builder_snapshots() {
    let state = poe1_gems_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116), (116, 50)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("Divine Sentinel Support"),
            "poe1 gem list missing at {width}x{height}: {screen}"
        );
        assert!(screen.contains("level:"));
        insta::assert_snapshot!(format!("poe1_gems_{width}x{height}"), screen);
    }
}

fn poe1_maps_state() -> AppState {
    let mut state = poe1_regex_state();
    state.regex_mode = wealthytui::regex::RegexMode::Poe1MapMods;
    state.poe1_map_builder.toggle_good(2);
    state.poe1_map_builder.toggle_bad(3);
    state.poe1_map_builder.quantity = "80".to_owned();
    state.poe1_map_builder.quality.regular = "50".to_owned();
    state.poe1_map_builder.rarity.magic = true;
    state.poe1_map_builder.rarity.normal = false;
    state.poe1_map_builder.rarity.rare = false;
    state
}

#[test]
fn poe1_map_builder_snapshots() {
    let state = poe1_maps_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116), (116, 50)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("I want these"),
            "poe1 map columns missing at {width}x{height}: {screen}"
        );
        assert!(
            screen.contains("Blight-ravaged inc"),
            "poe1 map include toggles missing at {width}x{height}: {screen}"
        );
        if width >= 100 {
            assert!(screen.contains("buried Sentinel"));
        }
        insta::assert_snapshot!(format!("poe1_map_{width}x{height}"), screen);
    }
}

#[test]
fn every_regex_page_keeps_its_controls_at_the_wide_threshold() {
    // 87/88 covers the map two-column boundary; 99/100 covers the full wide layout.
    let pages: [(&str, AppState); 6] = [
        ("tablets", tablets_state()),
        ("waystones", waystones_state()),
        ("vendor", vendor_state()),
        ("poe1 vendor", poe1_vendor_state()),
        ("poe1 gems", poe1_gems_state()),
        ("poe1 maps", poe1_maps_state()),
    ];
    let required = [
        ("tablets", ["Overseer", "Exp", "R10", "Breach"].as_slice()),
        ("waystones", ["Revives", "Drop", "Unwanted"].as_slice()),
        ("vendor", ["cLvl max", "Within"].as_slice()),
        ("poe1 vendor", ["Movement speed 10%"].as_slice()),
        ("poe1 gems", ["Awakened"].as_slice()),
        (
            "poe1 maps",
            ["Blight-ravaged inc", "Unidentified include"].as_slice(),
        ),
    ];
    for width in [87, 88, 99, 100] {
        for (name, state) in &pages {
            let (screen, _) = render(state, width, 60);
            let labels = required
                .iter()
                .find(|(page, _)| page == name)
                .map(|(_, labels)| *labels)
                .expect("page labels");
            for label in labels {
                assert!(
                    screen.contains(*label),
                    "{name} lost {label:?} at {width}x60: {screen}"
                );
            }
        }
    }
}

#[test]
fn poe1_scroll_bounds_are_computed_for_every_page() {
    let state = poe1_gems_state();
    let bounds = wealthytui::ui::regex_scroll_bounds(&state, 110, 100);
    assert!(bounds.poe1_gems_rows > 0);
    assert_eq!(bounds.poe1_gems_columns, 2);
    assert!(bounds.poe1_maps_rows > 0);
    assert!(bounds.poe1_vendor_rows > 0);

    let narrow = wealthytui::ui::regex_scroll_bounds(&state, 53, 116);
    assert_eq!(narrow.poe1_gems_columns, 1);
}

#[test]
fn gem_icons_fall_back_to_a_glyph_when_images_are_unavailable() {
    let state = poe1_gems_state();
    let mut icons = IconRuntime::glyph_column();
    let (screen, _) = render_with_icons(&state, 110, 100, &mut icons);
    assert!(screen.contains("Divine Sentinel Support"));
    assert!(
        screen.contains("◆"),
        "expected a glyph in the gem icon column: {screen}"
    );
}

#[test]
fn the_poe1_gem_list_uses_two_columns_when_it_fits() {
    let state = poe1_gems_state();
    let (screen, _) = render(&state, 110, 100);
    let row = screen
        .lines()
        .find(|line| line.contains("Divine Sentinel Support"))
        .expect("first gem row");
    assert!(
        row.contains("Fireball"),
        "expected two gem columns on one row: {row}"
    );

    let (narrow, _) = render(&state, 53, 116);
    let row = narrow
        .lines()
        .find(|line| line.contains("Divine Sentinel Support"))
        .expect("narrow first gem row");
    assert!(
        !row.contains("Fireball"),
        "narrow layout should use one column: {row}"
    );
}

#[test]
fn clicking_a_poe1_gem_row_selects_it() {
    let state = poe1_gems_state();
    let (_, hits) = render(&state, 110, 100);
    let (rect, id) = hits
        .iter()
        .find_map(|(rect, action)| match action {
            Action::Poe1ToggleGem(id) => Some((*rect, *id)),
            _ => None,
        })
        .expect("gem row");
    let before = state.poe1_gems_builder.is_selected(id);
    let mut state = state;
    let click = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + 1,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, click, &hits);
    assert_eq!(state.poe1_gems_builder.is_selected(id), !before);
}

#[test]
fn clicking_a_poe1_map_row_toggles_the_good_column() {
    let state = poe1_maps_state();
    let (_, hits) = render(&state, 110, 100);
    let (rect, id) = hits
        .iter()
        .find_map(|(rect, action)| match action {
            Action::Poe1ToggleMapGood(id) => Some((*rect, *id)),
            _ => None,
        })
        .expect("good map row");
    let before = state.poe1_map_builder.is_good(id);
    let mut state = state;
    let click = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + 1,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, click, &hits);
    assert_eq!(state.poe1_map_builder.is_good(id), !before);
}

#[test]
fn clicking_a_poe1_vendor_toggle_changes_it() {
    let state = poe1_vendor_state();
    let (_, hits) = render(&state, 110, 100);
    let (rect, toggle) = hits
        .iter()
        .find_map(|(rect, action)| match action {
            Action::Poe1ToggleVendor(toggle) => Some((*rect, *toggle)),
            _ => None,
        })
        .expect("vendor toggle");
    let before = state.poe1_vendor_builder.is_set(toggle);
    let mut state = state;
    let click = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + 1,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, click, &hits);
    assert_eq!(state.poe1_vendor_builder.is_set(toggle), !before);
}

fn saved_regex_state() -> AppState {
    let mut state = tablets_state();
    state.saved_regex_open = true;
    state.saved_regexes = vec![
        wealthytui::store::SavedRegex {
            id: 1,
            game: Game::Poe2,
            name: "Juiced maps".to_owned(),
            regex: r#""y: r" "(tual)" "rity$""#.to_owned(),
            created_at: 2,
        },
        wealthytui::store::SavedRegex {
            id: 2,
            game: Game::Poe2,
            name: "Cheap vendor roll".to_owned(),
            regex: r#""y: \+""#.to_owned(),
            created_at: 1,
        },
    ];
    state.saved_regex_cursor = 0;
    state
}

#[test]
fn saved_regex_popup_snapshot() {
    let state = saved_regex_state();
    for (width, height) in [(110, 100), (100, 60), (130, 90), (53, 116)] {
        let (screen, _) = render(&state, width, height);
        assert!(
            screen.contains("Saved regexes · PoE 2"),
            "saved popup missing at {width}x{height}: {screen}"
        );
        assert!(screen.contains("Juiced maps"));
        assert!(screen.contains("[Save current]"), "{screen}");
        insta::assert_snapshot!(format!("saved_regex_{width}x{height}"), screen);
    }
}

#[test]
fn saved_regex_button_opens_the_popup() {
    let state = tablets_state();
    let (_, hits) = render(&state, 110, 100);
    let (rect, _) = hits
        .iter()
        .find_map(|(rect, action)| match action {
            Action::ToggleSavedRegex => Some((*rect, ())),
            _ => None,
        })
        .expect("Saved button");
    let mut state = state;
    let click = ratatui::crossterm::event::MouseEvent {
        kind: ratatui::crossterm::event::MouseEventKind::Down(
            ratatui::crossterm::event::MouseButton::Left,
        ),
        column: rect.x + 1,
        row: rect.y,
        modifiers: ratatui::crossterm::event::KeyModifiers::NONE,
    };
    wealthytui::input::handle_mouse(&mut state, click, &hits);
    assert!(state.saved_regex_open);
    assert!(state.saved_regex_pending_load);
}

#[test]
fn saved_regex_popup_renders_the_name_input() {
    let mut state = saved_regex_state();
    state.saved_regex_naming = true;
    state.saved_regex_name_input = "Farm".to_owned();
    let (screen, _) = render(&state, 110, 100);
    assert!(screen.contains("Name: [Farm]"), "{screen}");
    assert!(screen.contains("[Save]"));
    assert!(screen.contains("[Cancel]"));
    insta::assert_snapshot!("saved_regex_naming_110x100", screen);
}
