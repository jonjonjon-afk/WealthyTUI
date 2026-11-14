//! stash-tui — sync a Path of Exile stash and show wealth in Divine Orbs.
//!
//! The crate is deliberately split into a pure core (money, model, clock, providers, aggregate)
//! and a thin shell (main, terminal, ui, input). `main` only wires things together; all logic is
//! reachable from tests without a terminal.

pub mod aggregate;
pub mod app;
pub mod auth;
pub mod cli;
pub mod clipboard;
pub mod clock;
pub mod compact;
pub mod credentials;
pub mod demo;
pub mod dump;
pub mod errors;
pub mod hit;
pub mod icons;
pub mod input;
pub mod logging;
pub mod login;
pub mod model;
pub mod money;
pub mod oauth;
pub mod paths;
pub mod providers;
pub mod store;
pub mod sync;
pub mod tabs;
pub mod terminal;
pub mod text;
pub mod theme;
pub mod timefmt;
pub mod tui;
pub mod ui;
pub mod zen;

pub use clock::{Clock, FakeClock, SystemClock};
pub use model::{
    Game, PriceData, Snapshot, SnapshotPoint, Source, StashData, StashItem, StashTab, Timestamp,
};
