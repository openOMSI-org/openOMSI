//! Measuring a run of the game: its frame times summed up (OMSI_PROFILE's exit summary) and
//! the benchmark recording that writes them, with where the time went, while one plays.

mod frames;
mod record;

pub use frames::{MAX_FRAMES, frame_summary, percentile};
pub use record::{BenchLog, LanCounts, WINDOW_SECS, Where, line};
