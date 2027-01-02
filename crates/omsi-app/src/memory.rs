//! What the machine has and gives back: physical memory, the texture budget, and returning freed memory to the system.

use super::*;
pub(crate) use omsi_platform::memory::{available_memory, grantable_memory, physical_memory};
pub use omsi_platform::memory::{memory_is_back, short_of_memory};

pub(crate) use omsi_scene::memory_recovery::{
    keep_texture_budget_while_loading, react_to_out_of_memory,
};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use mimalloc as _;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
unsafe extern "C" {
    fn mi_collect(force: bool);
    #[cfg(any(windows, target_os = "macos"))]
    fn mi_process_info(
        elapsed: *mut usize,
        user: *mut usize,
        system: *mut usize,
        resident: *mut usize,
        resident_peak: *mut usize,
        asked: *mut usize,
        asked_peak: *mut usize,
        faults: *mut usize,
    );
    fn mi_register_error(
        told: Option<unsafe extern "C" fn(i32, *mut std::ffi::c_void)>,
        arg: *mut std::ffi::c_void,
    );
}

/// Most failed allocations end the game at once, without a word: its record then says so.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn record_failed_allocations() {
    unsafe extern "C" fn failed(error: i32, _: *mut std::ffi::c_void) {
        const ENOMEM: i32 = 12;
        if error == ENOMEM {
            omsi_platform::diagnostics::allocation_failed();
        }
    }
    // SAFETY: a function that lives as long as the program, and takes no argument of ours
    unsafe { mi_register_error(Some(failed), std::ptr::null_mut()) };
}

/// The memory left and the machine's, when little is left.
pub(crate) fn nearly_full() -> Option<(u64, u64)> {
    let total = physical_memory()?;
    Some((
        little_left(available_memory(), grantable_memory(), total)?,
        total,
    ))
}

/// What Windows still grants is held to the limit of [`short_of_memory`].
fn little_left(free: Option<u64>, grantable: Option<u64>, total: u64) -> Option<u64> {
    let free = free.filter(|f| *f < (total / 20).max(512_000_000));
    let grantable = grantable.filter(|g| omsi_platform::memory::nearly_full(*g, total));
    free.into_iter().chain(grantable).min()
}

/// Bytes the game holds: what it asked of the system on Windows (what is in RAM falls when
/// Windows moves it to the disk), its resident memory elsewhere.
pub(crate) fn process_memory() -> Option<u64> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let (mut unused, mut resident, mut asked) = (0usize, 0usize, 0usize);
        let u = &raw mut unused;
        // SAFETY: every pointer is to a usize that outlives the call
        unsafe {
            mi_process_info(u, u, u, &mut resident, u, &mut asked, u, u);
        }
        Some(if cfg!(windows) { asked } else { resident } as u64)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        omsi_platform::memory::process_memory()
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn collect() {
    // SAFETY: only returns memory nobody holds
    unsafe { mi_collect(true) };
}

/// Give freed memory back to the system without holding up a frame. mimalloc keeps it for each
/// thread on its own, and a loader that waits for work never gives its own back.
pub fn release_free_memory() {
    omsi_platform::memory::release_free_memory();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    for pool in [
        omsi_scene::threads::background_pool(),
        omsi_scene::tiles::loader_pool(),
    ] {
        pool.spawn_broadcast(|_| collect());
    }
}

/// While loading and for the memory watch only: each of the frame's threads stops for about a
/// millisecond.
pub(crate) fn give_back_all_freed_memory() {
    release_free_memory();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let t = std::time::Instant::now();
        collect();
        log::info!(
            "memory: freed memory given back, {:.1?} on this thread",
            t.elapsed()
        );
        rayon::spawn_broadcast(|_| collect());
    }
}

/// The system is short of memory and ends the game next: the textures give way, the far ones
/// first, and the heap's free pages go back.
pub(crate) fn system_short_of_memory(app: Option<&App>) {
    log::warn!("the system is short of memory");
    if let Some(a) = app
        && let (Some(w), Some(r), Some(s)) = (&a.world, &a.renderer, &a.scene)
    {
        omsi_scene::memory_recovery::hold_card_memory(w, r.gpu_memory(s).total());
    }
    release_free_memory();
}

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
    // The effective limit is recalculated every time, but identical clamp notices
    // should not flood the log on every frame. Reset when the request fits again.
    static LAST_CLAMP: std::sync::Mutex<ClampNotice> = std::sync::Mutex::new(ClampNotice(None));
    let should_log = LAST_CLAMP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .should_log(requested, card);
    if should_log {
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

/// Tracks the most recent over-budget request, not the effective memory budget.
struct ClampNotice(Option<(u64, u64)>);

impl ClampNotice {
    fn should_log(&mut self, requested: u64, card: u64) -> bool {
        let current = (card > 0 && requested > card).then_some((requested, card));
        let changed = current.is_some() && current != self.0;
        self.0 = current;
        changed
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

/// Discrete GPUs with at most this much dedicated VRAM (MB) match `Picture::Weak` in
/// `omsi-render` and cannot safely hold full uncompressed textures during startup.
const LOW_VRAM_TEXTURE_SAVER_MB: u64 = 2560;

/// Whether the world should keep the texture memory saver enabled at startup.
/// Precedence:
/// 1. Explicit user setting (`requested == true`) always keeps it on.
/// 2. Safe-GPU restarts after a lost device (`OMSI_SAFE_GPU > 0`) take precedence over
///    `OMSI_FULL_GPU=1` and always keep it on for reliable device-loss recovery.
/// 3. Low-VRAM discrete GPUs (`0 < vram_mb <= 2560 MB`) keep it on unless `OMSI_FULL_GPU=1`
///    explicitly opts out, avoiding out-of-memory launch crashes (#4954).
/// 4. GPUs with more than 2.5 GB of VRAM (or unknown/shared VRAM `0`) keep the user's setting.
pub(crate) fn effective_texture_memory_saver(requested: bool) -> bool {
    let vram_mb = omsi_render::ADAPTER_VRAM_MB.load(std::sync::atomic::Ordering::Relaxed);
    let safe_gpu = omsi_cfg::flags::OMSI_SAFE_GPU.parse::<u32>().unwrap_or(0);
    let full_gpu = omsi_cfg::flags::OMSI_FULL_GPU.is_set();
    let active = effective_texture_memory_saver_for(requested, vram_mb, safe_gpu, full_gpu);
    if active && !requested {
        if safe_gpu > 0 {
            log::warn!(
                "keeping \"Lower texture quality to save video memory\" on after a lost graphics device ({safe_gpu})"
            );
        } else {
            log::warn!(
                "low-VRAM GPU ({vram_mb} MB): keeping \"Lower texture quality to save video memory\" on to prevent out-of-memory crashes on launch (OMSI_FULL_GPU=1 keeps it off)"
            );
        }
    }
    active
}

/// Pure helper for [`effective_texture_memory_saver`].
/// `safe_gpu > 0` intentionally overrides `full_gpu` (`OMSI_FULL_GPU=1`) so safe-GPU restarts
/// always force `texture_vram_saver` on during device-loss recovery.
pub(crate) fn effective_texture_memory_saver_for(
    requested: bool,
    vram_mb: u64,
    safe_gpu: u32,
    full_gpu: bool,
) -> bool {
    if requested || safe_gpu > 0 {
        return true;
    }
    !full_gpu && vram_mb > 0 && vram_mb <= LOW_VRAM_TEXTURE_SAVER_MB
}

#[cfg(test)]
mod tests {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn a_failed_allocation_is_in_the_record_of_the_game() {
        const CHILD: &str = "FAILED_ALLOCATION_CHILD";
        unsafe extern "C" {
            fn mi_malloc(size: usize) -> *mut std::ffi::c_void;
        }
        if std::env::var_os(CHILD).is_some() {
            omsi_platform::diagnostics::game_started(true);
            super::record_failed_allocations();
            // SAFETY: more than a process can address, so nothing is given out
            assert!(unsafe { mi_malloc(1 << 62) }.is_null());
            return;
        }
        let home = std::env::temp_dir().join(format!("omsi-no-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let ended = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "memory::tests::a_failed_allocation_is_in_the_record_of_the_game",
            ])
            .env(CHILD, "1")
            .env("OMSI_USER_DIR", &home)
            .status()
            .unwrap();
        assert!(ended.success());
        let told = std::fs::read_dir(home.join("diagnostics"))
            .unwrap()
            .flatten()
            .any(|f| {
                std::fs::read_to_string(f.path()).is_ok_and(|t| t.contains("failed_allocation"))
            });
        let _ = std::fs::remove_dir_all(&home);
        assert!(told);
    }

    #[test]
    fn the_warning_and_the_shortage_agree_on_what_windows_still_grants() {
        let gb = 1u64 << 30;
        for total in [8 * gb, 16 * gb, 64 * gb] {
            for grantable in (1..=16).map(|n| n * gb / 2) {
                assert_eq!(
                    super::little_left(Some(total / 2), Some(grantable), total).is_some(),
                    omsi_platform::memory::nearly_full(grantable, total),
                    "{grantable} of {total}"
                );
            }
        }
        assert_eq!(super::little_left(Some(gb / 4), None, 8 * gb), Some(gb / 4));
        #[cfg(windows)]
        assert_eq!(
            super::little_left(Some(32 * gb), Some(3 * gb), 64 * gb),
            None
        );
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
    fn video_memory_clamp_notice_only_logs_changes() {
        let mut notice = super::ClampNotice(None);
        let card = 3_779_000_000;
        let request = 4_000_000_000;
        assert!(notice.should_log(request, card));
        for _ in 0..120 {
            assert!(!notice.should_log(request, card));
            assert_eq!(super::bounded_video_memory(request, card), card);
        }
        assert!(notice.should_log(6_000_000_000, card));
        assert!(notice.should_log(6_000_000_000, card - 1));
        assert!(!notice.should_log(card, card));
        assert!(notice.should_log(request, card));
        assert!(!notice.should_log(0, card));
        assert!(!notice.should_log(request, 0));
        assert!(notice.should_log(request, card));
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

    #[test]
    fn low_vram_gpus_and_safe_gpu_restarts_keep_texture_memory_saver_on() {
        // 2 GB discrete GPU (e.g. GTX 1050, 1962 MB): force saver on unless OMSI_FULL_GPU=1.
        assert!(super::effective_texture_memory_saver_for(
            false, 1962, 0, false
        ));
        assert!(super::effective_texture_memory_saver_for(
            false, 2560, 0, false
        ));
        assert!(!super::effective_texture_memory_saver_for(
            false, 1962, 0, true
        ));
        // Safe-GPU restart after a lost device always keeps the saver active.
        assert!(super::effective_texture_memory_saver_for(
            false, 8192, 1, false
        ));
        assert!(super::effective_texture_memory_saver_for(false, 0, 1, true));
        // GPUs with ample VRAM (> 2.5 GB) or unknown/shared VRAM (0) preserve the user's choice.
        assert!(!super::effective_texture_memory_saver_for(
            false, 4096, 0, false
        ));
        assert!(!super::effective_texture_memory_saver_for(
            false, 8192, 0, false
        ));
        assert!(!super::effective_texture_memory_saver_for(
            false, 0, 0, false
        ));
        // Explicit opt-in always stays on.
        assert!(super::effective_texture_memory_saver_for(
            true, 8192, 0, true
        ));
    }
}
