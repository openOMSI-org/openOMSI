//! What the machine has and gives back: physical memory, the texture budget, and returning freed memory to the system.

use super::*;
pub use omsi_platform::memory::release_free_memory;
pub(crate) use omsi_platform::memory::{available_memory, physical_memory, process_memory};

mod oom_policy;
pub(crate) use oom_policy::texture_budget_after_oom;

/// The textures' own budget in bytes: `OMSI_TEXTURE_MEMORY` (MB), else an eighth of the
/// machine's memory (2 GB on a 16 GB Mac - Ahlheim's main station needs about 1.5). The
/// setting is the video memory now, everything on the card (see [`video_memory_limit`]):
/// half of it, on a card of its own, when that is more.
pub(crate) fn texture_budget(video: u64) -> u64 {
    let mb = omsi_cfg::flags::OMSI_TEXTURE_MEMORY
        .parse::<u64>()
        .unwrap_or(0);
    if mb > 0 {
        // (a budget the graphics card cannot hold is taken down to what it can: the
        // settings offer up to 6 GB, and a 2 GB card lost its device at the first frames,
        // #323)
        let card = omsi_render::ADAPTER_TEXTURE_MB.load(std::sync::atomic::Ordering::Relaxed);
        // (a bigger card may take up to half of its own memory when it is set)
        let vram = omsi_render::ADAPTER_VRAM_MB.load(std::sync::atomic::Ordering::Relaxed);
        let limit = if vram > 2560 {
            card.max(vram / 2)
        } else {
            card
        };
        if limit > 0 && mb > limit * 5 / 4 {
            log::warn!(
                "texture memory {mb} MB is more than the graphics card holds: {} MB",
                limit * 5 / 4
            );
            return limit * 5 / 4 * 1_000_000;
        }
        return mb * 1_000_000;
    }
    // automatic: an eighth of the system's memory, but no more than the graphics adapter
    // is taken to hold (a PC with 32 GB and a 4 GB card let the textures grow to 4 GB and
    // the card ran out of memory)
    // (and no more than 2.5 GB: since Windows reads its memory as well - 0.1.237 - a PC
    // with 32 or 64 GB let the textures grow to 4-8 GB, the game took 9 GB at the start and
    // ran at single-digit frame rates, #277; OMSI_TEXTURE_MEMORY still gives more)
    let ram = physical_memory()
        .map(|m| m / 8)
        .unwrap_or(2_000_000_000)
        .min(2_500_000_000);
    let automatic = match omsi_render::ADAPTER_TEXTURE_MB.load(std::sync::atomic::Ordering::Relaxed)
    {
        0 => ram.min(1_600_000_000),
        g => ram.min(g * 1_000_000),
    };
    let card = omsi_render::ADAPTER_VRAM_MB.load(std::sync::atomic::Ordering::Relaxed);
    if card == 0
        || omsi_cfg::flags::OMSI_SAFE_GPU
            .parse::<u32>()
            .is_some_and(|n| n > 0)
    {
        return automatic;
    }
    automatic.max(video / 2)
}

/// What the game may hold on the graphics card all together, in bytes (0 = only the driver's
/// budget bounds it): `OMSI_VIDEO_MEMORY` (MB), else the "Video memory" setting - textures,
/// meshes, render targets and the driver's own, not the textures alone as it was - else nine
/// tenths of a discrete card's own memory. The driver's budget, where it tells one, bounds
/// it further at every look (see `World::update_texture_budget`).
pub(crate) fn video_memory_limit(settings: &settings::Settings) -> u64 {
    // (the card's memory is told in MiB)
    let card = omsi_render::ADAPTER_VRAM_MB.load(std::sync::atomic::Ordering::Relaxed) << 20;
    let card = card / 10 * 9;
    let mb = omsi_cfg::flags::OMSI_VIDEO_MEMORY
        .parse::<u64>()
        .unwrap_or(settings.video_memory as u64);
    let requested = mb.saturating_mul(1_000_000);
    let limit = bounded_video_memory(requested, card);
    if requested > limit && card > 0 {
        // (the "8 GB" choice on an 8 GB card: what it can hold, which is what was meant)
        log::info!(
            "video memory {mb} MB is more than the graphics card holds: {:.0} MB",
            card as f64 / 1e6
        );
    }
    match omsi_cfg::flags::OMSI_SAFE_GPU
        .parse::<u32>()
        .filter(|n| *n > 0)
    {
        Some(n) => safe_video_memory(limit, n),
        None => limit,
    }
}

/// Preserve the user's lower limit, and never exceed the known safe card capacity.
fn bounded_video_memory(requested: u64, card: u64) -> u64 {
    match (requested, card) {
        (0, card) => card,
        (requested, 0) => requested,
        (requested, card) => requested.min(card),
    }
}

/// The video memory (bytes) to start with again after the graphics device was lost `n`
/// times: two thirds of the limit, or of what the card holds when automatic (from a fixed
/// 1200 MB, an 8 GB card started again with 800 MB for everything on it), three quarters of
/// that after a second loss; 1200 MB when the card's size is unknown.
pub(crate) fn safe_video_memory(limit: u64, n: u32) -> u64 {
    let base = if limit == 0 { 1_200_000_000 } else { limit };
    let first = base / 3 * 2 + base % 3 * 2 / 3;
    let safe = if n >= 2 {
        first / 4 * 3 + first % 4 * 3 / 4
    } else {
        first
    };
    safe.max(400_000_000).min(base)
}

/// How long the textures made smaller after the card ran out of memory take to give their
/// memory back: no second cut before (the errors of what was being made meanwhile are the
/// same shortage).
const OUT_OF_MEMORY_SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

/// The card ran out of memory at `now`: the textures' budget to keep from then on (three
/// fifths of `budget`, at least 300 MB; 600 MB when there was none), and `cut_at` set to
/// `now`. `None` while the last cut is less than [`OUT_OF_MEMORY_SETTLE`] old.
pub(crate) fn out_of_memory_cut(
    budget: u64,
    cut_at: &mut Option<std::time::Instant>,
    now: std::time::Instant,
) -> Option<u64> {
    if cut_at.is_some_and(|t| now.saturating_duration_since(t) < OUT_OF_MEMORY_SETTLE) {
        return None;
    }
    *cut_at = Some(now);
    Some(texture_budget_after_oom(budget))
}

/// When the card ran out of memory since the last look: fewer textures from now on (see
/// [`out_of_memory_cut`]). Whether the budget was cut.
pub(crate) fn react_to_out_of_memory(
    world: &omsi_scene::World,
    renderer: &omsi_render::Renderer,
    cut_at: &mut Option<std::time::Instant>,
) -> bool {
    let now = std::time::Instant::now();
    if cut_at.is_some_and(|t| now.saturating_duration_since(t) < OUT_OF_MEMORY_SETTLE)
        || !renderer.take_out_of_memory()
    {
        return false;
    }
    let Some(less) = out_of_memory_cut(world.texture_budget_bytes(), cut_at, now) else {
        return false;
    };
    world.set_texture_budget(less);
    log::warn!(
        "the graphics card ran out of memory: textures kept to {:.0} MB from now on",
        less as f64 / 1e6
    );
    true
}

/// The most looks at the texture budget between two steps of a loading stage: one look makes
/// at most a few hundred textures smaller.
const LOADING_BUDGET_LOOKS: usize = 4;

/// Between the steps of a loading stage that uploads without drawing (the random traffic's
/// vehicles, the timetable's): the card running out of memory is answered at once, and the
/// textures are brought back within their budget (`centers`: where the player starts) before
/// the next step uploads more. Without it the first tiles and the random traffic went past
/// the budget with no look at it, and a card that ran out of memory while the timetable's
/// vehicles were read was only seen to at the first frame - the frame its device was lost in
/// (a 3 GB card on The Adstow Project, #4011). Returns the textures made smaller or sent to
/// be read again.
pub(crate) fn keep_texture_budget_while_loading(
    world: &omsi_scene::World,
    renderer: &omsi_render::Renderer,
    scene: &mut omsi_render::Scene,
    centers: &[glam::DVec3],
    cut_at: &mut Option<std::time::Instant>,
) -> usize {
    // (no player yet, as for an offscreen picture: no budget kept on the way)
    if centers.is_empty() {
        return 0;
    }
    react_to_out_of_memory(world, renderer, cut_at);
    let mut shrunk = 0;
    for _ in 0..LOADING_BUDGET_LOOKS {
        let n = world.update_texture_budget(renderer, scene, centers, true);
        shrunk += n;
        // (a look that was not over the budget only brought textures back)
        if n == 0 || !world.textures_over_budget() {
            break;
        }
    }
    shrunk
}

#[cfg(test)]
mod tests {
    /// The card out of memory: three fifths of the budget, no less than 300 MB, 600 MB when
    /// there was none; not again within two seconds of the last cut.
    #[test]
    fn a_card_out_of_memory_cuts_the_texture_budget_once_it_settled() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut cut_at = None;
        assert_eq!(
            super::out_of_memory_cut(1_482_000_000, &mut cut_at, t0),
            Some(889_200_000)
        );
        assert_eq!(cut_at, Some(t0));
        let mut low = None;
        assert_eq!(
            super::out_of_memory_cut(250_000_000, &mut low, t0),
            Some(250_000_000)
        );
        let mut huge = None;
        assert_eq!(
            super::out_of_memory_cut(u64::MAX, &mut huge, t0),
            Some(u64::MAX / 5 * 3)
        );
        let soon = t0 + Duration::from_millis(1500);
        assert_eq!(
            super::out_of_memory_cut(889_200_000, &mut cut_at, soon),
            None
        );
        assert_eq!(cut_at, Some(t0));
        let later = t0 + Duration::from_secs(2);
        assert_eq!(
            super::out_of_memory_cut(400_000_000, &mut cut_at, later),
            Some(300_000_000)
        );
        let mut none = None;
        assert_eq!(
            super::out_of_memory_cut(0, &mut none, t0),
            Some(600_000_000)
        );
    }

    /// Between the loading steps on a card with room: nothing to do, no budget cut.
    #[test]
    fn loading_with_room_keeps_the_budget() {
        let path =
            std::env::temp_dir().join(format!("openomsi-loading-budget-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("global.cfg"), "[name]\nLoading budget\n").unwrap();
        let world = omsi_scene::World::open(&path, &path.join("global.cfg"), 20261204).unwrap();
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let renderer = pollster::block_on(omsi_render::Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            Default::default(),
        ))
        .unwrap();
        let mut scene = renderer.new_scene();
        let _ = renderer.take_out_of_memory();
        world.set_texture_budget(1_000_000_000);
        let mut cut_at = None;
        let centers = [glam::DVec3::ZERO];
        assert_eq!(
            super::keep_texture_budget_while_loading(
                &world,
                &renderer,
                &mut scene,
                &centers,
                &mut cut_at
            ),
            0
        );
        assert_eq!(world.texture_budget_bytes(), 1_000_000_000);
        assert_eq!(cut_at, None);
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn the_textures_take_half_the_video_memory_of_a_card_of_its_own() {
        use std::sync::atomic::Ordering::Relaxed;
        let own = super::texture_budget(0);
        assert!(own > 0 && own <= 2_500_000_000);
        assert_eq!(super::texture_budget(10_000_000_000), own);
        omsi_render::ADAPTER_VRAM_MB.store(12_288, Relaxed);
        let (big, small) = (
            super::texture_budget(10_000_000_000),
            super::texture_budget(own),
        );
        omsi_render::ADAPTER_VRAM_MB.store(0, Relaxed);
        assert_eq!((big, small), (5_000_000_000, own));
    }

    #[test]
    fn video_memory_respects_detected_capacity_and_manual_lower_limits() {
        let card = (4096u64 << 20) / 10 * 9;
        assert_eq!(super::bounded_video_memory(0, card), card);
        assert_eq!(super::bounded_video_memory(4_000_000_000, card), card);
        assert_eq!(super::bounded_video_memory(8_000_000_000, card), card);
        let lower = 2_000_000_000;
        let unknown_card = 4_000_000_000;
        assert_eq!(super::bounded_video_memory(lower, card), lower);
        assert_eq!(super::bounded_video_memory(unknown_card, 0), unknown_card);
        assert_eq!(super::bounded_video_memory(0, 0), 0);
    }

    #[test]
    fn video_memory_after_a_lost_device_is_taken_from_the_card() {
        let card = (8192u64 << 20) / 10 * 9;
        assert_eq!(super::safe_video_memory(card, 1), card * 2 / 3);
        assert_eq!(super::safe_video_memory(card, 2), card * 2 / 3 * 3 / 4);
        assert_eq!(super::safe_video_memory(0, 1), 800_000_000);
        assert_eq!(super::safe_video_memory(0, 2), 600_000_000);
        assert_eq!(super::safe_video_memory(500_000_000, 1), 400_000_000);
        assert_eq!(super::safe_video_memory(250_000_000, 1), 250_000_000);
        assert_eq!(super::safe_video_memory(250_000_000, 2), 250_000_000);
    }
}
