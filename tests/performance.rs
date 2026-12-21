//! Performance measurement for the `--mock-items 5000` requirement.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use wealthytui::app::{AppState, History, StateMeta};
use wealthytui::icons::IconRuntime;
use wealthytui::model::{Game, PriceData, SnapshotPoint, Timestamp};
use wealthytui::providers::{LoadRequest, MockProvider, StashProvider};
use wealthytui::{FakeClock, ui};

const NOW: Timestamp = 1_800_000_000_000;

fn state_with(items: usize) -> AppState {
    let clock = FakeClock::new(NOW);
    let request = LoadRequest {
        game: Game::Poe2,
        league: None,
        seed: 1337,
        tabs: None,
    };
    let provider = MockProvider::with_options(1337, Some(394.0), items);
    let data = provider.load_stash(&request, &clock).expect("mock data");
    assert_eq!(data.items.len(), items);
    let total: f64 = data.items.iter().map(|item| item.total_chaos()).sum();
    let points = vec![
        SnapshotPoint {
            id: 1,
            taken_at: NOW - 86_400_000,
            total_chaos: total * 0.9,
            divine_rate_chaos: 394.0,
        },
        SnapshotPoint {
            id: 2,
            taken_at: NOW,
            total_chaos: total,
            divine_rate_chaos: 394.0,
        },
    ];
    AppState::new(
        data,
        PriceData {
            chaos_per_divine: 394.0,
            prices: Default::default(),
            history: Default::default(),
            categories: Default::default(),
        },
        History {
            all: points,
            by_tab: Default::default(),
            gains: Default::default(),
        },
        StateMeta {
            source: "mock".to_owned(),
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            database: PathBuf::from("/tmp/perf.sqlite3"),
            snapshot_id: Some(2),
            synced_at: NOW,
            read_at: NOW,
            now: NOW,
        },
    )
}

fn frame_time(state: &AppState) -> Duration {
    let backend = TestBackend::new(110, 100);
    let mut terminal = Terminal::new(backend).expect("terminal");
    let mut hits = wealthytui::hit::HitRegistry::new();
    let started = Instant::now();
    terminal
        .draw(|frame| ui::render(state, &mut hits, &mut IconRuntime::disabled(), frame))
        .expect("draw");
    started.elapsed()
}

#[test]
fn five_thousand_items_sort_and_one_frame_render() {
    let state = state_with(5_000);
    let started = Instant::now();
    let rows = state.visible_items();
    let sort_time = started.elapsed();
    assert_eq!(rows.len(), 5_000);
    let render_time = frame_time(&state);
    println!("5000 items: sort {sort_time:?}, one 110x100 frame {render_time:?}");
    assert!(sort_time < Duration::from_secs(2));
    assert!(render_time < Duration::from_secs(2));
}

#[test]
fn five_thousand_items_with_filters_open_and_search() {
    let mut state = state_with(5_000);
    state.search = "orb".to_owned();
    state.filters_open = true;
    state.filters.min_input = "0".to_owned();
    state.filters.commit_min();
    let render_time = frame_time(&state);
    println!("5000 items, filters open + search: one 110x100 frame {render_time:?}");
    assert!(render_time < Duration::from_secs(2));
}

fn frame_time_with_icons(state: &AppState, icons: &mut IconRuntime) -> Duration {
    let backend = TestBackend::new(110, 100);
    let mut terminal = Terminal::new(backend).expect("terminal");
    let mut hits = wealthytui::hit::HitRegistry::new();
    let started = Instant::now();
    terminal
        .draw(|frame| ui::render(state, &mut hits, icons, frame))
        .expect("draw");
    started.elapsed()
}

#[test]
fn icon_frames_are_bounded_cold_and_warm() {
    use ratatui::layout::Size;
    use ratatui_image::Resize;
    use ratatui_image::picker::Picker;

    let mut state = state_with(80);
    let picker = Picker::halfblocks();
    let image = image::RgbaImage::from_pixel(2, 1, image::Rgba([200, 30, 30, 255]));
    let mut warm = IconRuntime::glyph_column();
    for (index, item) in state.data.items.iter_mut().enumerate() {
        let url = format!("https://web.poecdn.com/icon-{index}.png");
        item.icon_url = Some(url.clone());
        let protocol = picker
            .new_protocol(
                image::DynamicImage::ImageRgba8(image.clone()),
                Size::new(2, 1),
                Resize::Fit(None),
            )
            .expect("protocol");
        warm.cache_protocol(url, protocol);
    }
    let mut cold = IconRuntime::glyph_column();

    let mut cold_times = Vec::new();
    let mut warm_times = Vec::new();
    for _ in 0..5 {
        cold_times.push(frame_time_with_icons(&state, &mut cold));
        warm_times.push(frame_time_with_icons(&state, &mut warm));
    }
    let average = |times: &[Duration]| times.iter().sum::<Duration>() / times.len() as u32;
    let maximum = |times: &[Duration]| *times.iter().max().unwrap();
    println!(
        "icons 80 rows: cold glyph frame avg {:?} max {:?}; warm image frame avg {:?} max {:?}",
        average(&cold_times),
        maximum(&cold_times),
        average(&warm_times),
        maximum(&warm_times)
    );
    assert!(maximum(&cold_times) < Duration::from_millis(50));
    assert!(maximum(&warm_times) < Duration::from_millis(50));
}
