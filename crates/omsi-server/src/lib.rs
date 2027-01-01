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

/// How the line that says the session's join code begins, which the launcher's panel reads.
pub const JOIN_CODE_LINE: &str = "join code: ";

/// A log record as the server prints it, and as the launcher's panel reads it back. What a
/// line break in it brings begins no line of its own: players' words are in there.
pub fn log_line(level: log::Level, said: &dyn std::fmt::Display) -> String {
    format!("[{level}] {said}").replace('\n', "\n    ")
}

/// The exit code of a server that is to be started again at once (`restart server`).
pub const RESTART_EXIT: i32 = 75;

/// Set by a launcher that starts the server again when it ends with [`RESTART_EXIT`].
pub const SUPERVISED: &str = "OPENOMSI_SUPERVISED";

/// Its value where the server's input is the launcher's own (its panel, no terminal): the
/// input's end is the launcher's, and the server ends with it instead of holding the ports.
pub const SUPERVISED_BY_PANEL: &str = "panel";

pub mod admin;
pub mod ai_sync;
pub mod cfg_edit;
mod chrono;
pub mod clock;
pub mod collision;
pub mod collision_mesh;
pub mod commands;
pub mod console;
pub mod context_sync;
pub mod dispatch;
pub mod fleet;
pub mod interest;
pub mod lan_world;
pub mod lanes;
mod memory;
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
pub mod settings;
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
#[cfg(test)]
mod dispatch_tests;
