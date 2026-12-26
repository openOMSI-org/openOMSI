//! Software 2D loading canvas. Window and swap-chain ownership remain with the application.

mod background;
mod canvas;
mod tips;

#[cfg(feature = "presentation")]
mod presentation;
#[cfg(feature = "presentation")]
pub use presentation::{FRAME_INTERVAL, LoadingScreenController};

pub use background::Backgrounds;
pub use canvas::Canvas;

use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Indeterminate,
    Measured { done: u32, total: u32 },
}

impl Progress {
    pub fn count(done: usize, total: usize) -> Self {
        let total = total.min(u32::MAX as usize) as u32;
        match total {
            0 => Self::Indeterminate,
            _ => Self::Measured {
                done: done.min(total as usize) as u32,
                total,
            },
        }
    }

    fn bar(self, elapsed: Duration) -> (f32, f32) {
        match self {
            Self::Indeterminate => {
                let position = (elapsed.as_secs_f32() % 2.0) / 2.0;
                let left = position * 1.22 - 0.22;
                (left.max(0.0), (left + 0.22).min(1.0) - left.max(0.0))
            }
            Self::Measured { done, total } => (0.0, done as f32 / total as f32),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Indeterminate => "—".into(),
            Self::Measured { done, total } => {
                format!("{}%", u64::from(done) * 100 / u64::from(total))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum Phase {
    Bootstrap,
    Shaders,
    Map,
    Session,
    Graphics,
    Room,
}

impl Phase {
    fn caption(self) -> &'static str {
        match self {
            Self::Bootstrap => "Initializing engine",
            Self::Shaders => "Compiling shaders",
            Self::Map => "Map loading",
            Self::Session => "Preparing the session",
            Self::Graphics => "Graphics",
            Self::Room => "Multiplayer",
        }
    }
}

pub struct LoadingVisualState {
    pub phase: Phase,
    pub status: String,
    pub detail: String,
    pub progress: Progress,
    pub backend: Option<GraphicsBackend>,
}

#[derive(Clone, Copy)]
pub enum GraphicsBackend {
    Vulkan,
    Dx12,
    Metal,
    Gl,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_countable_work_can_show_a_percentage() {
        assert_eq!(Progress::count(0, 0), Progress::Indeterminate);
        assert_eq!(Progress::count(1, 4).label(), "25%");
        assert_eq!(Progress::count(5, 4).label(), "100%");
        assert_eq!(Progress::Indeterminate.label(), "—");
    }
}
