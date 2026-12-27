//! Texture-budget recovery during loading and rendering, independent of app state.

/// Keep the existing recovery floor without raising an explicitly lower budget.
/// Use this for both the frame loop and loading-time recovery.
fn texture_budget_after_oom(budget: u64) -> u64 {
    if budget == 0 {
        return 600_000_000;
    }
    let reduced = budget / 5 * 3 + budget % 5 * 3 / 5;
    reduced.max(300_000_000).min(budget)
}

/// For the rest of the drive the card holds no more than now, less the reserve kept free under
/// a limit: the textures from 150 m on give it back, whatever the quality setting.
pub fn hold_card_memory(world: &crate::World, total: u64) {
    let limit = held_limit(world.video_memory_limit_bytes(), total);
    world.set_video_memory_limit(limit);
    log::warn!("graphics memory kept to {:.0} MB", limit as f64 / 1e6);
}

/// Never under 300 MB: a warning during loading finds little on the card yet.
fn held_limit(set: u64, total: u64) -> u64 {
    let held = total.max(300_000_000);
    if set == 0 { held } else { set.min(held) }
}

/// How long the textures made smaller after the card ran out of memory take to give their
/// memory back: no second cut before (the errors of what was being made meanwhile are the
/// same shortage).
const OUT_OF_MEMORY_SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

/// The card ran out of memory at `now`: the textures' budget to keep from then on (three
/// fifths of `budget`, at least 300 MB; 600 MB when there was none), and `cut_at` set to
/// `now`. `None` while the last cut is less than [`OUT_OF_MEMORY_SETTLE`] old.
fn out_of_memory_cut(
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

/// Consume every OOM signal, including reports from the same settling allocation burst.
fn out_of_memory_event(
    budget: u64,
    cut_at: &mut Option<std::time::Instant>,
    now: std::time::Instant,
    take_oom: impl FnOnce() -> bool,
) -> Option<u64> {
    if !take_oom() {
        return None;
    }
    out_of_memory_cut(budget, cut_at, now)
}

/// When the card ran out of memory since the last look: fewer textures from now on (see
/// [`out_of_memory_cut`]). Whether the card ran out of memory.
pub fn react_to_out_of_memory(
    world: &crate::World,
    renderer: &omsi_render::Renderer,
    cut_at: &mut Option<std::time::Instant>,
) -> bool {
    let Some(less) = out_of_memory_event(
        world.texture_budget_bytes(),
        cut_at,
        std::time::Instant::now(),
        || renderer.take_out_of_memory(),
    ) else {
        return false;
    };
    cut_after_out_of_memory(world, less);
    true
}

/// A real out-of-memory error is answered whatever the quality setting: with textures kept
/// whole the budget comes back for the rest of the drive, as the card has shown it is full.
pub(crate) fn cut_after_out_of_memory(world: &crate::World, less: u64) {
    if world.keeps_textures_whole() {
        world.set_texture_memory_saver(true);
        log::warn!(
            "the graphics card ran out of memory: textures may lose resolution again for the rest of this drive, although \"Lower texture quality to save video memory\" is off"
        );
    }
    world.set_texture_budget(less);
    log::warn!(
        "the graphics card ran out of memory: textures kept to {:.0} MB from now on",
        less as f64 / 1e6
    );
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
pub fn keep_texture_budget_while_loading(
    world: &crate::World,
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

    #[test]
    fn a_phone_short_of_memory_never_raises_the_limit() {
        let path = std::env::temp_dir().join(format!("openomsi-hold-card-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("global.cfg"), "[name]\nHold\n").unwrap();
        let world = crate::World::open(&path, &path.join("global.cfg"), 20261204).unwrap();
        for (total, kept) in [(680, 680), (550, 550), (600, 550), (90, 300), (600, 300)] {
            super::hold_card_memory(&world, total * 1_000_000);
            assert_eq!(world.video_memory_limit_bytes(), kept * 1_000_000);
        }
        let _ = std::fs::remove_dir_all(&path);
    }

    /// Between the loading steps on a card with room: nothing to do, no budget cut.
    #[test]
    fn loading_with_room_keeps_the_budget() {
        let path =
            std::env::temp_dir().join(format!("openomsi-loading-budget-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("global.cfg"), "[name]\nLoading budget\n").unwrap();
        let world = crate::World::open(&path, &path.join("global.cfg"), 20261204).unwrap();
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
}

#[cfg(test)]
mod policy_tests {
    use super::texture_budget_after_oom;

    #[test]
    fn recovery_never_raises_a_known_budget_or_overflows() {
        assert_eq!(texture_budget_after_oom(0), 600_000_000);
        assert_eq!(texture_budget_after_oom(1_482_000_000), 889_200_000);
        assert_eq!(texture_budget_after_oom(400_000_000), 300_000_000);
        assert_eq!(texture_budget_after_oom(250_000_000), 250_000_000);
        assert_eq!(texture_budget_after_oom(u64::MAX), u64::MAX / 5 * 3);
    }
}

#[cfg(test)]
mod event_tests {
    use super::out_of_memory_event;
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    #[test]
    fn settling_reports_are_consumed_without_a_delayed_second_cut() {
        let now = Instant::now();
        let signal = Cell::new(true);
        let take = || signal.replace(false);
        let mut cut_at = None;
        let budget = out_of_memory_event(1_482_000_000, &mut cut_at, now, take).unwrap();
        assert_eq!(budget, 889_200_000);
        signal.set(true);
        assert_eq!(
            out_of_memory_event(budget, &mut cut_at, now + Duration::from_secs(1), take),
            None
        );
        assert!(!signal.get(), "the settling report must be consumed");
        assert_eq!(
            out_of_memory_event(budget, &mut cut_at, now + Duration::from_secs(3), take),
            None
        );
        signal.set(true);
        assert_eq!(
            out_of_memory_event(budget, &mut cut_at, now + Duration::from_secs(4), take),
            Some(533_520_000)
        );
    }
}
