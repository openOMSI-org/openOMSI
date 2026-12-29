//! A pipeline of the main pass: made with the renderer, or with the first draw that takes it.

use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// One was made with a draw since the cache was last written (`pipeline_cache::save_drawn`).
pub(crate) static MADE_LATER: AtomicBool = AtomicBool::new(false);

type Make = Box<dyn Fn() -> wgpu::RenderPipeline + Send + Sync>;

/// The game makes them all before it drives, as a compilation holds up a frame. The launcher's
/// preview draws one bus with a handful of them (`RenderOptions::on_demand`) and makes only
/// those.
#[derive(Clone)]
pub(crate) enum Pipe {
    Made(wgpu::RenderPipeline),
    Later(Arc<Later>),
}

pub(crate) struct Later {
    made: OnceLock<wgpu::RenderPipeline>,
    make: Make,
}

impl Pipe {
    pub(crate) fn later(make: impl Fn() -> wgpu::RenderPipeline + Send + Sync + 'static) -> Pipe {
        Pipe::Later(Arc::new(Later {
            made: OnceLock::new(),
            make: Box::new(make),
        }))
    }

    #[cfg(test)]
    pub(crate) fn is_made(&self) -> bool {
        match self {
            Pipe::Made(_) => true,
            Pipe::Later(l) => l.made.get().is_some(),
        }
    }
}

impl From<wgpu::RenderPipeline> for Pipe {
    fn from(p: wgpu::RenderPipeline) -> Pipe {
        Pipe::Made(p)
    }
}

impl Deref for Pipe {
    type Target = wgpu::RenderPipeline;

    fn deref(&self) -> &wgpu::RenderPipeline {
        match self {
            Pipe::Made(p) => p,
            Pipe::Later(l) => l.made.get_or_init(|| {
                let made = (l.make)();
                MADE_LATER.store(true, Ordering::Relaxed);
                made
            }),
        }
    }
}
