//! Switches the developer tools flip while the game runs, read where the matching `OMSI_*`
//! flags are read (which still work as before: either turns a thing off). Nothing here
//! changes a pass; each switch only takes the branch the flag already takes.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// The enhanced picture's term view (`OMSI_DEBUG_ENHANCED`'s numbers), when the tools
/// chose one; `u32::MAX`: as the environment says.
static VIEW: AtomicU32 = AtomicU32::new(u32::MAX);
static NO_SHADOWS: AtomicBool = AtomicBool::new(false);
static NO_CULL: AtomicBool = AtomicBool::new(false);
static GPU_TIMERS: AtomicBool = AtomicBool::new(false);

/// Show one term of the enhanced picture alone (0: the whole picture; `None`: as
/// `OMSI_DEBUG_ENHANCED` says).
pub fn set_view(view: Option<u32>) {
    VIEW.store(view.unwrap_or(u32::MAX), Ordering::Relaxed);
}

pub(crate) fn view() -> Option<f32> {
    let v = VIEW.load(Ordering::Relaxed);
    (v != u32::MAX).then_some(v as f32)
}

/// No sun or moon shadow maps are drawn (as `OMSI_NO_SHADOWS`).
pub fn set_no_shadows(on: bool) {
    NO_SHADOWS.store(on, Ordering::Relaxed);
}

pub(crate) fn no_shadows() -> bool {
    NO_SHADOWS.load(Ordering::Relaxed) || omsi_cfg::flags::OMSI_NO_SHADOWS.is_set()
}

/// Every mesh is drawn from both sides (as `OMSI_NO_CULL`).
pub fn set_no_cull(on: bool) {
    NO_CULL.store(on, Ordering::Relaxed);
}

pub(crate) fn no_cull() -> bool {
    NO_CULL.load(Ordering::Relaxed)
}

/// Time the GPU passes (as `OMSI_GPU_TIMERS`): set before the device opens, it asks for
/// timestamp queries.
pub fn request_gpu_timers(on: bool) {
    GPU_TIMERS.store(on, Ordering::Relaxed);
}

pub(crate) fn gpu_timers() -> bool {
    GPU_TIMERS.load(Ordering::Relaxed) || omsi_cfg::flags::OMSI_GPU_TIMERS.is_set()
}
