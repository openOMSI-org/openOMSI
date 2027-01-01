//! Admission and resolution choices shared by texture streaming and recovery.
use super::*;

pub(super) fn fit_upgrade(data: &Arc<TextureData>, allowed: u64) -> Option<Arc<TextureData>> {
    let mut upload = data.clone();
    while upload.gpu_bytes() > allowed {
        let side = upload.width.max(upload.height);
        if side <= 1 {
            return None;
        }
        let mut small = omsi_render::fit_texture(&upload, side / 2)?;
        if !small.format.block_aligned(small.width, small.height) {
            let rgba =
                small
                    .format
                    .decode_level(small.levels.first()?, small.width, small.height, true);
            small.format = omsi_texture::PixelFormat::Rgba8;
            small.levels = vec![rgba];
            small.gpu_mips = true;
        }
        upload = Arc::new(small);
    }
    Some(upload)
}

/// Kept whole, an upgrade goes up whole within the card's hard room, or waits (None).
pub(super) fn upgrade_within(
    data: &Arc<TextureData>,
    allowed: u64,
    keep_whole: bool,
) -> Option<Arc<TextureData>> {
    if keep_whole {
        (data.gpu_bytes() <= allowed).then(|| data.clone())
    } else {
        fit_upgrade(data, allowed)
    }
}

/// Avoid allocating another scenery texture unless it adds detail or saves storage.
/// A compression upgrade at the same resolution is still worthwhile.
pub(super) fn texture_upgrade_worthwhile(
    (width, height): (u32, u32),
    before: u64,
    upload: &TextureData,
) -> bool {
    upload.width >= width
        && upload.height >= height
        && (upload.width > width || upload.height > height || upload.gpu_bytes() < before)
}

/// Parked restores whose room has come back. `any_parked` comes from the pass's own look
/// at the textures, so nothing is scanned again when none is parked.
pub(super) fn unpark_restores(
    gpu: &mut GpuCache,
    any_parked: bool,
    rooms: (u64, u64),
    now: std::time::Instant,
) -> bool {
    if !any_parked {
        return false;
    }
    let mut any = false;
    for e in gpu.textures.values_mut() {
        if e.tries.unpark(rooms) {
            e.retry_after = None;
            any = true;
        }
    }
    for e in gpu.vehicle_restores.values_mut() {
        if e.tries.unpark(rooms) {
            e.retry_after = now;
            any = true;
        }
    }
    any
}

/// Texture upgrades uploaded in one frame: a thirty-second of the texture budget, so a card
/// with little memory (and often a narrow bus) is not handed a whole budget's worth at once,
/// between 16 and 64 MiB (one 4096x4096 RGBA texture with mips is about 85 MiB and still
/// goes alone).
pub(super) fn upgrade_upload_cap(budget: u64) -> u64 {
    if budget == 0 {
        64 << 20
    } else {
        (budget / 32).clamp(16 << 20, 64 << 20)
    }
}

/// A vehicle texture halved at load is brought back by its compressed upgrade, not by a
/// restore of its own.
pub(super) fn awaiting_upgrade(
    upgrades: &hashbrown::HashSet<&Path>,
    pending: &hashbrown::HashSet<PathBuf>,
    path: &Path,
) -> bool {
    pending.contains(path) || upgrades.contains(path)
}

/// The upgrade queue as a set, built once per pass: it holds every texture halved at load.
pub(super) fn queued_upgrades(wants_upgrade: &[PathBuf]) -> hashbrown::HashSet<&Path> {
    wants_upgrade.iter().map(PathBuf::as_path).collect()
}

impl World {
    /// Where the camera looks (unit x/y) and its field of view (degrees), for the texture
    /// budget's ranking and the far textures.
    pub fn set_camera_view(&self, view: Option<((f64, f64), f32)>) {
        let mut gpu = self.gpu.lock();
        gpu.camera_forward = view.map(|v| v.0);
        gpu.camera_zoom = view.map_or(1.0, |v| zoom_of(v.1));
    }

    /// A worker can finish after the budget has changed. Keep the resident image and
    /// retry later rather than repeatedly allocating the same or a smaller image.
    pub(super) fn defer_texture_restore(&self, path: &Path, miss: RestoreMiss, rooms: (u64, u64)) {
        let now = std::time::Instant::now();
        let mut gpu = self.gpu.lock();
        if let Some(e) = gpu.textures.get_mut(path) {
            e.near_restore = false;
            if e.dropped > 0 {
                e.retry_after = e.tries.missed(miss, rooms).map(|d| now + d);
            }
        }
        if let Some(e) = gpu.vehicle_restores.get_mut(path) {
            e.near = false;
            // (parked: `queue_vehicle_restores` passes it by; the time is never reached first)
            e.retry_after = now
                + e.tries
                    .missed(miss, rooms)
                    .unwrap_or(restore_backoff(u8::MAX));
        }
    }
}

/// Start trimming low-priority textures before running into the driver's hard budget.
/// A small reserve lets mip downsizing allocate a replacement before the old mip chain
/// is freed, and leaves room for mandatory UI targets and the driver's own allocations.
/// The video-memory setting stays the hard upper bound; this is an earlier trigger.
pub(super) fn card_soft_over(video_limit: u64, card: omsi_render::GpuMemory, step: u64) -> u64 {
    let cap = card.cap(video_limit);
    if cap == 0 || step == 0 {
        return 0;
    }
    let soft_cap = cap.saturating_sub(card_reserve(cap));
    card.total().saturating_sub(soft_cap) / step * step
}

/// Capped on large GPUs while still protecting low-VRAM devices.
fn card_reserve(cap: u64) -> u64 {
    (cap / 8).clamp(128 << 20, 512 << 20).min(cap / 4)
}

/// How much of that reserve is taken: 0 as long as the textures keep out of it, 1 with the card
/// at its cap. `None`: no cap known.
pub fn card_strain(video_limit: u64, card: omsi_render::GpuMemory) -> Option<f32> {
    let cap = card.cap(video_limit);
    let reserve = card_reserve(cap);
    let taken = card.total().saturating_sub(cap - reserve);
    (cap > 0).then(|| taken as f32 / reserve.max(1) as f32)
}

/// Keep the original 2 ms work slice until the card is near its hard cap;
/// only then spend up to 4 ms on texture shrinking to free allocation room.
pub(super) fn budget_pass_duration(forced: bool, urgent: bool) -> std::time::Duration {
    if forced {
        std::time::Duration::from_secs(3600)
    } else {
        std::time::Duration::from_millis(if urgent { 4 } else { 2 })
    }
}

pub(super) fn card_restore_room(video_limit: u64, card: omsi_render::GpuMemory) -> u64 {
    match card.cap(video_limit) {
        0 => u64::MAX,
        cap => (cap - cap / 10).saturating_sub(card.total()),
    }
}

pub(super) fn card_near_room(video_limit: u64, card: omsi_render::GpuMemory) -> u64 {
    match card.cap(video_limit) {
        0 => u64::MAX,
        cap => cap.saturating_sub(card.total()),
    }
}

pub(super) fn card_hard_over(
    card: omsi_render::GpuMemory,
    video_limit: u64,
    card_over: u64,
    step: u64,
) -> u64 {
    match (card.budget, video_limit) {
        (None, _) => card_over,
        (Some(budget), 0) => (card.total().saturating_sub(budget) / step * step).min(card_over),
        (Some(budget), limit) => {
            (card.total().saturating_sub(budget.min(limit)) / step * step).min(card_over)
        }
    }
}

pub(super) fn texture_room(limit: u64, usage: u64) -> u64 {
    if limit == 0 {
        u64::MAX
    } else {
        (limit - limit / 100 * 15).saturating_sub(usage)
    }
}

pub(super) fn texture_restore_room(
    limit: u64,
    usage: u64,
    video_limit: u64,
    card: omsi_render::GpuMemory,
) -> u64 {
    texture_room(limit, usage).min(card_restore_room(video_limit, card))
}

pub(super) fn texture_restore_cost(e: &TexEntry) -> u64 {
    if e.bytes == 0 {
        e.full_bytes.min(128 * 128 * 4 * 4 / 3)
    } else {
        e.full_bytes.saturating_sub(e.bytes)
    }
}

pub(super) fn reserved_restore_bytes(gpu: &GpuCache, pending: &hashbrown::HashSet<PathBuf>) -> u64 {
    // (by the few on their way, not each texture against the queue: names compare slowly)
    let coming: hashbrown::HashSet<&PathBuf> = pending.iter().chain(&gpu.wants_restore).collect();
    let scenery = coming.iter().filter_map(|p| gpu.textures.get(*p));
    let vehicles = coming.iter().filter_map(|p| gpu.vehicle_restores.get(*p));
    scenery
        .map(texture_restore_cost)
        .chain(vehicles.map(|e| e.bytes))
        .fold(0u64, u64::saturating_add)
}

/// Vehicle textures share the scenery restore queue and its worker limit. Admit only
/// under the conservative restore margins; player pictures win among vehicle candidates.
pub(super) fn queue_vehicle_restores(
    gpu: &mut GpuCache,
    scene: &Scene,
    pending: &hashbrown::HashSet<PathBuf>,
    player: &hashbrown::HashSet<PathBuf>,
    (mut card_room, mut texture_room): (u64, u64),
    now: std::time::Instant,
) -> (usize, bool) {
    if gpu.vehicle_restores.is_empty() {
        return (0, false);
    }
    let mut candidates: Vec<_> = gpu.vehicle_restores.iter().collect();
    candidates.sort_unstable_by(|(a, _), (b, _)| {
        player
            .contains(*b)
            .cmp(&player.contains(*a))
            .then_with(|| a.cmp(b))
    });
    let upgrades = queued_upgrades(&gpu.wants_upgrade);
    let mut queued = 0;
    let mut blocked = false;
    for (path, e) in candidates {
        if e.tries.parked() || e.retry_after > now {
            continue;
        }
        if gpu.wants_restore.contains(path) || awaiting_upgrade(&upgrades, pending, path) {
            continue;
        }
        if queued >= 8 {
            blocked = true;
            continue;
        }
        let before = scene.texture_bytes_of(e.id);
        let peak = e.bytes.min(before.saturating_mul(4).saturating_add(4096));
        let growth = peak.saturating_sub(before);
        if peak > card_room || growth > texture_room {
            blocked = true;
            continue;
        }
        card_room -= peak;
        texture_room -= growth;
        gpu.wants_restore.push(path.clone());
        queued += 1;
    }
    (queued, blocked)
}

/// Textures kept whole: those of the vehicles that came near again go back at once, room on
/// the card or not, as `queue_near_restores` does for the scenery.
pub(super) fn queue_near_vehicle_restores(
    gpu: &mut GpuCache,
    pending: &hashbrown::HashSet<PathBuf>,
    near: &hashbrown::HashSet<TextureId>,
    now: std::time::Instant,
) -> usize {
    let mut queued = 0;
    for (path, e) in gpu.vehicle_restores.iter_mut() {
        if queued < 8
            && near.contains(&e.id)
            && !e.tries.parked()
            && e.retry_after <= now
            && !pending.contains(path)
            && !gpu.wants_restore.contains(path)
        {
            e.near = true;
            gpu.wants_restore.push(path.clone());
            queued += 1;
        }
    }
    queued
}

/// A texture shrunk while its tiles were far that is near now comes back whole at once, room
/// or not: the far ones give way for it in the seconds after. (Waiting for room left the
/// buildings right in front of the bus blurred for good on a map that filled the budget -
/// they had lost their levels on the way in.)
pub(super) fn queue_near_restores(
    gpu: &mut GpuCache,
    pending: &hashbrown::HashSet<PathBuf>,
    entries: &[(f64, PathBuf)],
    near: f64,
    (mut card_room, mut squeezed_room): (u64, u64),
    t0: std::time::Instant,
) -> (usize, bool) {
    let mut queued = 0;
    let mut blocked = false;
    for (d, p) in entries {
        if *d >= near
            || queued >= NEAR_RESTORES
            || pending.contains(p)
            || gpu.wants_restore.contains(p)
        {
            continue;
        }
        let Some(e) = gpu.textures.get_mut(p) else {
            continue;
        };
        if e.dropped == 0 || e.tries.parked() || e.retry_after.is_some_and(|t| t > t0) {
            continue;
        }
        let needed = texture_restore_cost(e);
        let peak = e.full_bytes.max(needed);
        if peak > card_room || (e.squeezed && needed > squeezed_room) {
            blocked = true;
            continue;
        }
        card_room -= peak;
        if e.squeezed {
            squeezed_room -= needed;
        }
        e.retry_after = None;
        e.near_restore = true;
        gpu.wants_restore.push(p.clone());
        queued += 1;
    }
    // A nearby texture may not fit back at full resolution although a smaller
    // GPU upload could fit. This fallback offers the closest reduced texture to
    // the existing fit_upgrade path when no full restore has been queued.
    //
    // This is an admission estimate, not a one-mip upload cap: fit_upgrade may
    // restore multiple levels if the upload-time GPU budget permits them.
    // replace_texture briefly holds both allocations. Limit the fallback to
    // one candidate per pass to avoid bursts near the memory limit.
    if queued == 0 {
        let partial = entries
            .iter()
            .filter(|(d, p)| *d < near && !pending.contains(p) && !gpu.wants_restore.contains(p))
            .filter_map(|(d, p)| {
                let e = gpu.textures.get(p)?;
                if e.dropped == 0 || e.tries.parked() || e.retry_after.is_some_and(|t| t > t0) {
                    return None;
                }
                // One additional mip roughly quadruples the stored area. Use a
                // conservative bound (with room for mip/block rounding); the upload size is checked again by
                // fit_upgrade and the renderer before replacing any resource.
                let peak = if e.bytes == 0 {
                    e.full_bytes.min(128 * 128 * 4 * 4 / 3)
                } else {
                    e.full_bytes
                        .min(e.bytes.saturating_mul(4).saturating_add(4096))
                };
                (peak > e.bytes
                    && peak <= card_room
                    && (!e.squeezed || peak.saturating_sub(e.bytes) <= squeezed_room))
                    .then_some((*d, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, p)) = partial {
            if let Some(e) = gpu.textures.get_mut(p) {
                e.retry_after = None;
                e.near_restore = true;
                gpu.wants_restore.push(p.clone());
                queued = 1;
            }
        }
    }
    (queued, blocked)
}

/// What the far scenery could still give by losing levels down to `min_side` (the budget's
/// far shrinking, which skips the roads' textures): the room a near texture squeezed while the
/// budget was over may come back into. Counted only while there is such a texture, as it
/// asks the renderer for every far one.
pub(super) fn far_reclaimable(
    renderer: &Renderer,
    scene: &Scene,
    gpu: &GpuCache,
    entries: &[(f64, PathBuf)],
    splines: &hashbrown::HashSet<PathBuf>,
    (near, min_side): (f64, u32),
) -> u64 {
    let wanted = entries.iter().any(|(d, p)| {
        *d < near
            && gpu
                .textures
                .get(p)
                .is_some_and(|e| e.squeezed && e.dropped > 0)
    });
    if !wanted {
        return 0;
    }
    entries
        .iter()
        .filter(|(d, p)| *d >= near && !splines.contains(p))
        .filter_map(|(_, p)| {
            let e = gpu.textures.get(p)?;
            let (w, h, levels) = renderer.texture_levels(scene, e.id)?;
            if w.min(h) / 2 < min_side || levels < 2 {
                return None;
            }
            let n = budget_level_drop(w.min(h), levels, min_side, e.bytes, u64::MAX);
            Some(e.bytes - (e.bytes >> (2 * n).min(63)))
        })
        .sum()
}

pub(super) fn ground_is_near(gpu: &GpuCache, near: &mut hashbrown::HashMap<TextureId, f64>) {
    if let Some(g) = &gpu.ground {
        for id in g.ground_id.into_iter().chain(g.ground_detail.map(|d| d.0)) {
            near.insert(id, 0.0);
        }
    }
}

pub(super) fn budget_level_drop(side: u32, levels: u32, floor: u32, bytes: u64, over: u64) -> u32 {
    let mut n = 0;
    while n + 1 < levels && side.checked_shr(n + 1).unwrap_or(0) >= floor {
        n += 1;
        if bytes.saturating_sub(bytes >> (2 * n).min(63)) >= over {
            break;
        }
    }
    n
}

impl World {
    /// OMSI's `[texmemlimit]`: the scenery and vehicle textures may take `bytes` on the GPU
    /// (0 = no limit), see [`World::update_texture_budget`].
    pub fn set_texture_budget(&self, bytes: u64) {
        self.texture_limit
            .store(bytes, std::sync::atomic::Ordering::Relaxed);
    }

    /// What the game may hold on the graphics card all together (bytes; 0 = no more than
    /// the driver's budget): over it, the textures give way as over their own budget (see
    /// [`World::update_texture_budget`]), since they are what can.
    pub fn set_video_memory_limit(&self, bytes: u64) {
        self.video_memory_limit
            .store(bytes, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn video_memory_limit_bytes(&self) -> u64 {
        self.video_memory_limit
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The textures' budget now (bytes, 0 = none).
    pub fn texture_budget_bytes(&self) -> u64 {
        self.texture_limit
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Leave the same headroom as a restore, plus room for the transfer itself.
    pub(crate) fn display_upload_room(&self, renderer: &Renderer, scene: &Scene) -> u64 {
        if self.textures_over_budget()
            || renderer.device.adapter_info().backend != wgpu::Backend::Vulkan
        {
            return 0;
        }
        let card = renderer.gpu_memory(scene);
        let limit = self
            .video_memory_limit
            .load(std::sync::atomic::Ordering::Relaxed);
        if card.cap(limit) == 0 {
            return 0;
        }
        (texture_restore_room(self.texture_budget_bytes(), card.textures, limit, card) / 2)
            .min(48 << 20)
    }

    /// The minute's status line in game.log: the budget, what fills the card (the driver's
    /// count where it tells one) and how many textures are below their full size.
    pub fn texture_budget_summary(&self, renderer: &Renderer, scene: &Scene) -> String {
        let mb = |b: u64| b as f64 / 1e6;
        let video = self
            .video_memory_limit
            .load(std::sync::atomic::Ordering::Relaxed);
        let in_use = self.budget_checked.lock().in_use;
        let card = renderer.gpu_memory(scene);
        let (reduced, whole, (held, saved)) = {
            let g = self.gpu.lock();
            let scenery = g.textures.values().filter(|e| e.dropped > 0).count();
            let far = far_savings(&g);
            (
                scenery + g.vehicle_restores.len() - far.0,
                g.keep_whole,
                far,
            )
        };
        format!(
            "texture budget {:.0} of {:.0} MB, card {:.0} of {:.0} MB (textures {:.0}, meshes {:.0}, rest {:.0}{}{}), {reduced} textures reduced{}, {held} far ones lighter by {:.0} MB",
            mb(in_use),
            mb(self.texture_budget_bytes()),
            mb(card.total()),
            mb(card.cap(video)),
            mb(card.textures),
            mb(card.meshes),
            mb(card.other),
            if card.measured { "" } else { " worked out" },
            card.budget
                .map(|b| format!(", driver budget {:.0} MB", mb(b)))
                .unwrap_or_default(),
            if whole { ", kept whole" } else { "" },
            mb(saved)
        )
    }

    /// Whether the textures were over their budget, or the card over the video memory, at the
    /// budget's last look (see [`World::update_texture_budget`]): the time to let go of what
    /// nobody draws rather than make the rest smaller.
    pub fn textures_over_budget(&self) -> bool {
        let limit = self.texture_budget_bytes();
        let in_use = self.budget_checked.lock().in_use;
        limit > 0 && in_use > limit
    }
}

#[cfg(test)]
mod card_pressure_tests {
    use super::*;

    fn card(total: u64, budget: u64) -> omsi_render::GpuMemory {
        omsi_render::GpuMemory {
            textures: total,
            meshes: 0,
            other: 0,
            budget: Some(budget),
            measured: true,
        }
    }

    #[test]
    fn small_card_trims_before_reaching_hard_limit() {
        let cap = 3_000_000_000;
        let before_pressure = card(2_000_000_000, 3_464_000_000);
        let under_pressure = card(2_850_000_000, 3_464_000_000);
        assert_eq!(card_soft_over(cap, before_pressure, 32 << 20), 0);
        assert!(card_soft_over(cap, under_pressure, 32 << 20) > 0);
    }

    #[test]
    fn unknown_budget_without_limit_does_not_force_shrinks() {
        let unknown = omsi_render::GpuMemory {
            textures: 2_000_000_000,
            meshes: 0,
            other: 0,
            budget: None,
            measured: false,
        };
        assert_eq!(card_soft_over(0, unknown, 32 << 20), 0);
    }

    #[test]
    fn tiny_cap_cannot_reserve_more_than_a_quarter() {
        let small = card(80 << 20, 2_000_000_000);
        assert_eq!(card_soft_over(100 << 20, small, 1 << 20), 5 << 20);
    }
}

/// Scenery nearer than this (m) keeps its textures whole.
pub(super) const NEAR: f64 = 150.0;
/// Near textures sent back whole a pass (see `BudgetMemo::near_left`).
pub(super) const NEAR_RESTORES: usize = 24;

/// Rank scenery pictures by their nearest tile while preserving shared texture users.
pub(super) fn texture_budget_entries<'a>(
    states: impl Iterator<Item = (&'a (i32, i32), &'a TileState)>,
    gpu: &GpuCache,
    centers: &[DVec3],
    incoming: Option<(i32, i32)>,
) -> (Vec<(f64, PathBuf)>, hashbrown::HashSet<PathBuf>) {
    let ts = tile_size();
    // Effective distance: a tile behind the camera counts 800 m farther than it is, so
    // under budget pressure the textures nobody is looking at shrink first (OMSI 2 let
    // go of what was out of view and read it back on turning round) and come back last;
    // in front, the plain distance ranks restores. Shrinking still only happens over
    // budget and restores only into room, so turning the camera cannot thrash uploads.
    // (what is near stays near: the mirrors show it, and the camera turns at once)
    let tile_distance = |k: &(i32, i32)| -> f64 {
        centers
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let near_by_zoom = if i == 0 {
                    gpu.sight().brings(*c, *k)
                } else {
                    1.0
                };
                let (x0, y0) = (k.0 as f64 * ts, k.1 as f64 * ts);
                let dx = (x0 - c.x).max(c.x - (x0 + ts)).max(0.0);
                let dy = (y0 - c.y).max(c.y - (y0 + ts)).max(0.0);
                let d = (dx * dx + dy * dy).sqrt() / near_by_zoom;
                match gpu.camera_forward {
                    Some((fx, fy)) if d >= NEAR => {
                        let (tx, ty) = (x0 + ts / 2.0 - c.x, y0 + ts / 2.0 - c.y);
                        let len = (tx * tx + ty * ty).sqrt().max(1.0);
                        if (tx * fx + ty * fy) / len < -0.35 {
                            d + 800.0
                        } else {
                            d
                        }
                    }
                    _ => d,
                }
            })
            .fold(f64::MAX, f64::min)
    };
    // how near each scenery texture is: the nearest tile that uses it
    let mut near: hashbrown::HashMap<TextureId, f64> = hashbrown::HashMap::new();
    let mut spline_textures = hashbrown::HashSet::new();
    let (mut types, mut splines): (
        hashbrown::HashMap<usize, f64>,
        hashbrown::HashMap<usize, f64>,
    ) = Default::default();
    let (mut trees, mut shared): (
        hashbrown::HashMap<&str, f64>,
        hashbrown::HashMap<&PathBuf, f64>,
    ) = Default::default();
    for (key, st) in states {
        let d = tile_distance(key);
        let nearer = |e: &mut f64| *e = e.min(d);
        st.gpu
            .types
            .iter()
            .for_each(|t| nearer(types.entry(*t).or_insert(f64::MAX)));
        st.gpu
            .spline_types
            .iter()
            .for_each(|t| nearer(splines.entry(*t).or_insert(f64::MAX)));
        st.gpu
            .trees
            .iter()
            .for_each(|t| nearer(trees.entry(t.as_str()).or_insert(f64::MAX)));
        st.gpu
            .shared_textures
            .iter()
            .for_each(|p| nearer(shared.entry(p).or_insert(f64::MAX)));
    }
    {
        let g = &*gpu;
        let mut see = |p: &PathBuf, d: f64| {
            if let Some(e) = g.textures.get(p) {
                let n = near.entry(e.id).or_insert(f64::MAX);
                *n = n.min(d);
            }
        };
        for (t, d) in &types {
            g.types
                .get(t)
                .into_iter()
                .flat_map(|t| t.textures.iter())
                .for_each(|p| see(p, *d));
        }
        for (t, d) in &splines {
            for p in g.splines.get(t).into_iter().flat_map(|s| s.textures.iter()) {
                see(p, *d);
                spline_textures.insert(p.clone());
            }
        }
        for (t, d) in &trees {
            g.trees
                .get(*t)
                .and_then(|t| t.texture.as_ref())
                .into_iter()
                .for_each(|p| see(p, *d));
        }
        for (p, d) in &shared {
            see(p, *d);
        }
    }
    ground_is_near(&gpu, &mut near);
    // (ranked the farthest of all, a tile next to the bus gave up its detail first)
    let unplaced = incoming.map_or(f64::MAX, |k| tile_distance(&k));
    let entries: Vec<(f64, PathBuf)> = gpu
        .textures
        .iter()
        .map(|(p, e)| (near.get(&e.id).copied().unwrap_or(unplaced), p.clone()))
        .collect();
    (entries, spline_textures)
}

/// Count cached pictures, dropped levels and due retries without allocating a new list.
/// The scenery textures' bytes, whether any is reduced, whether a retry has come due since
/// the last look, and whether any restore is parked: one walk over them.
pub(super) fn texture_budget_snapshot(
    gpu: &GpuCache,
    t0: std::time::Instant,
    last: Option<std::time::Instant>,
) -> (u64, bool, bool, bool) {
    gpu.textures
        .values()
        .fold((0u64, false, false, false), |(b, d, r, p), e| {
            let due = e
                .retry_after
                .is_some_and(|t| t <= t0 && last.is_none_or(|c| t > c));
            (
                b + e.bytes,
                // (one held back for its distance has nothing to come back for until it is due)
                d || (e.dropped > 0 && !matches!(e.far, FarHold::Held(_))),
                r || due,
                p || e.tries.parked(),
            )
        })
}

// Includes both workers and completed pictures awaiting the render thread.
const MAX_PENDING_TEXTURE_UPGRADES: usize = 32;

fn take_front<T>(queue: &mut Vec<T>, count: usize) -> Vec<T> {
    let count = count.min(queue.len());
    queue.drain(..count).collect()
}

/// Reserve part of the batch for restores without starving compression jobs.
pub(super) fn texture_upgrade_batch(
    regular: &mut Vec<PathBuf>,
    freetex: &mut Vec<PathBuf>,
    restores: &mut Vec<PathBuf>,
    room: usize,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut r = take_front(restores, room.div_ceil(2));
    let mut w = take_front(regular, room - r.len());
    w.extend(take_front(freetex, room - r.len() - w.len()));
    r.extend(take_front(restores, room - r.len() - w.len()));
    w.extend(r.iter().cloned());
    (w, r)
}

impl World {
    /// The texture still up under `path`, whether it is on its way back for something near,
    /// and whether the budget had squeezed it.
    pub(super) fn restore_target(
        &self,
        path: &Path,
        vehicle: Option<TextureId>,
    ) -> Option<(TextureId, bool, bool)> {
        let gpu = self.gpu.lock();
        match vehicle {
            Some(id) => {
                let near = gpu.vehicle_restores.get(path).is_some_and(|e| e.near);
                Some((id, near, false))
            }
            None => {
                let e = gpu.textures.get(path)?;
                Some((e.id, e.near_restore, e.squeezed))
            }
        }
    }

    /// Backpressure: never decode an entire map's queued upgrades at once.
    pub(super) fn take_texture_upgrade_batch(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let room = MAX_PENDING_TEXTURE_UPGRADES.saturating_sub(self.upgrades_pending.lock().len());
        if room == 0 {
            return (Vec::new(), Vec::new());
        }
        let mut gpu = self.gpu.lock();
        let GpuCache {
            wants_upgrade,
            wants_restore,
            ..
        } = &mut *gpu;
        texture_upgrade_batch(
            wants_upgrade,
            &mut self.freetex_upgrades.lock(),
            wants_restore,
            room,
        )
    }
}

/// What all textures of the scene (`total`, bytes) hold beyond half of the graphics card's
/// own memory (none on a card that shares the system's memory, whose size is not known).
pub(super) fn texture_overdraft(total: u64) -> u64 {
    let vram_mb = omsi_render::ADAPTER_VRAM_MB.load(std::sync::atomic::Ordering::Relaxed);
    if vram_mb == 0 {
        return 0;
    }
    total.saturating_sub(vram_mb * 1_000_000 / 2)
}

/// What the texture budget's last look found (see [`World::update_texture_budget`]).
#[derive(Default)]
pub(crate) struct BudgetMemo {
    /// When it last looked.
    pub(super) checked: Option<std::time::Instant>,
    /// The last pass ran out of its time: the next frame goes on with it.
    pub(super) resume: bool,
    /// More near textures wait than one pass sends back: the next goes on once the workers
    /// have taken those (a long queue is slow to look through).
    pub(super) near_left: bool,
    /// Textures swapped in whose materials still bind the texture they replaced (see
    /// `World::apply_texture_upgrades`), and since when.
    pub(super) rebind: Vec<TextureId>,
    pub(super) rebind_since: Option<std::time::Instant>,
    /// What the far scenery could still give at the last look, for the near textures
    /// squeezed while the budget was over (see `World::texture_budget_pass`), less what the
    /// ones swapped in since took of it.
    pub(super) far_room: u64,
    pub(crate) far: FarLook,
    /// The last full look found nothing to do, with these tiles (`World::tiles_generation`),
    /// these bytes in use (within a hundredth of the budget below: the textures compressed
    /// on the workers come in one by one and change it a little all the time) and the
    /// centers here.
    pub(crate) idle: bool,
    pub(super) generation: u64,
    pub(super) usage: u64,
    pub(super) limit: u64,
    pub(super) room: u64,
    pub(super) centers: Vec<DVec3>,
    pub(super) in_use: u64,
    /// A near texture could not come back at the last look for want of room: look again
    /// at this time even if nothing else changed, as the room may have come back.
    pub(super) near_retry_at: Option<std::time::Instant>,
    pub(super) restore_scan_backoff: u8,
}

impl BudgetMemo {
    /// How far a center may move before the textures' distances are looked at again.
    const MOVED: f64 = 25.0;

    pub(super) fn unchanged(
        &self,
        generation: u64,
        usage: u64,
        limit: u64,
        room: u64,
        centers: &[DVec3],
    ) -> bool {
        self.idle
            && self.generation == generation
            && self.limit == limit
            && room <= self.room.saturating_add(ROOM_STEP)
            && usage <= self.usage.max(limit)
            && usage + limit / 100 >= self.usage
            && self.centers.len() == centers.len()
            && self.centers.iter().zip(centers).all(|(a, b)| {
                a.truncate().distance_squared(b.truncate()) < Self::MOVED * Self::MOVED
            })
    }

    pub(super) fn remember(
        &mut self,
        generation: u64,
        usage: u64,
        limit: u64,
        room: u64,
        centers: &[DVec3],
        idle: bool,
    ) {
        self.idle = idle;
        self.room = room;
        self.generation = generation;
        self.usage = usage;
        self.limit = limit;
        self.centers.clear();
        self.centers.extend_from_slice(centers);
    }
}
