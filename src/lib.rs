//! stash-tui — sync a Path of Exile stash and show wealth in Divine Orbs.
//!
//! The crate is deliberately split into a pure core (money, model, clock, providers, aggregate)
//! and a thin shell (main, terminal, ui, input). `main` only wires things together; all logic is
//! reachable from tests without a terminal.

pub mod aggregate;
pub mod cli;
pub mod clock;
pub mod demo;
pub mod dump;
pub mod logging;
pub mod model;
pub mod money;
pub mod paths;
pub mod providers;
pub mod store;
pub mod stub_ui;
pub mod terminal;

pub use clock::{Clock, FakeClock, SystemClock};
pub use model::{
    Game, PriceData, Snapshot, SnapshotPoint, Source, StashData, StashItem, StashTab, Timestamp,
};
