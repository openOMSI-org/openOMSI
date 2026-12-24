//! Dedicated openOMSI host services.
//!
//! This crate is deliberately renderer-independent: it has no wgpu, scene graph,
//! UI or audio dependency. The legacy graphical `omsi --server` adapter reuses
//! its host services for compatibility; the standalone headless executable is a
//! separate target and does not pull the graphical application into this crate.

/// The release this server is of, as its status page, its panel and the public list say it.
pub const VERSION: &str = match option_env!("OPENOMSI_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

pub mod admin;
pub mod ai_sync;
mod chrono;
pub mod clock;
pub mod collision;
pub mod collision_mesh;
pub mod commands;
pub mod console;
pub mod context_sync;
pub mod fleet;
pub mod interest;
pub mod lan_world;
pub mod lanes;
pub mod metar;
pub mod mod_policy;
mod passenger_dispatch;
pub mod people_sync;
mod people_upstream;
pub mod population;
pub mod reboot;
pub mod reload;
pub mod runtime;
mod scenery_ground;
pub mod signals;
pub mod simulation;
pub mod startup;
pub mod stops;
pub mod streaming;
pub mod surfaces;
pub mod tick;
pub mod timetable;
pub mod traffic;
pub mod transport;
pub mod updates;
pub mod weather;
pub mod world;

#[cfg(test)]
mod ai_parity_tests;
