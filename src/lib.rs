//! wealthytui — sync a Path of Exile stash and show wealth in Divine Orbs.
//!
//! The crate is deliberately split into a pure core (money, model, clock, providers, aggregate)
//! and a thin shell (main, terminal, ui, input). `main` only wires things together; all logic is
//! reachable from tests without a terminal.

pub mod aggregate;
pub mod app;
pub mod cli;
pub mod clipboard;
pub mod clock;
pub mod compact;
pub mod demo;
pub mod dump;
pub mod errors;
pub mod history;
pub mod hit;
pub mod icons;
pub mod input;
pub mod logging;
pub mod model;
pub mod money;
pub mod oauth;
pub mod paths;
pub mod poe1_gem_icons;
pub mod poe1_gems;
pub mod poe1_maps;
pub mod poe1_number;
pub mod poe1_socket_icons;
pub mod poe1_vendor;
pub mod private_file;
pub mod providers;
pub mod regex;
pub mod screen;
pub mod selection;
pub mod store;
pub mod sync;
pub mod tablets;
pub mod tabs;
pub mod terminal;
pub mod text;
pub mod theme;
pub mod timefmt;
pub mod tui;
pub mod ui;
pub mod update;
pub mod vendor;
pub mod waystones;

pub use clock::{Clock, FakeClock, SystemClock};
pub use model::{
    Game, PriceData, Snapshot, SnapshotPoint, Source, StashData, StashItem, StashTab, Timestamp,
};
