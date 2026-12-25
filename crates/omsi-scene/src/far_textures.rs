//! Far scenery's textures at the detail that can be seen from there. OMSI 2 has light copies of
//! textures (`name_#low.dds`, or the texture cut to 256 texels) and an option to use them at a
//! great distance. Few mods bring such copies, but every compressed texture carries its smaller
//! levels: a texture only far tiles use goes up without the finest ones, and comes back whole as
//! its tile nears. OMSI 2 also let go of a texture not drawn for 600 pictures; here one the bus
//! has left behind loses the same levels again.
//!
//! Nothing here depends on how full the card is: from [`HELD_FROM`] on it is always done. A card
//! over its memory takes from 150 m on as well (`World::texture_budget_pass`), so what is due
//! comes back while there is room, and from 150 m on room or not: waiting for room beside the
//! bus is what left textures blurred for good (#3888).
use super::*;

/// A tile at least this far (m) has its textures held back; nearer, they are due.
const HELD_FROM: f64 = 400.0;
/// A whole texture is let go of from here on (m), after this long: past where it is due, so
/// that a bus going to and fro does not have it read again and again.
const DISCARD_FROM: f64 = 500.0;
const DISCARD_AFTER: std::time::Duration = std::time::Duration::from_secs(20);
/// At most this many a look (a second), as the budget's own shrinking spreads its work.
const DISCARDS: usize = 16;
/// Texels a metre of the largest thing drawn with a texture that stay whatever the distance.
/// A 4K picture shows about five pixels a metre at [`HELD_FROM`], a 1080p one half of that.
const TEXELS_A_METRE: f32 = 8.0;
/// A sixteenth of the memory at most, and no side below 256 texels.
const MOST_LEVELS: usize = 2;
const LEAST_SIDE: u32 = 256;
/// A held texture no placed tile claims comes back after this long (its tile is still going
/// up until then, or something else took it over).
const UNCLAIMED: std::time::Duration = std::time::Duration::from_secs(10);

/// How many times nearer a field of view (degrees, upright) brings what is far: 1 as long as a 4K
/// picture has no more pixels for it at [`HELD_FROM`] than the texels that stay there.
pub(super) fn zoom_of(fov: f32) -> f64 {
    let enough = 2160.0 / (2.0 * HELD_FROM * TEXELS_A_METRE as f64);
    (enough / (fov as f64 / 2.0).to_radians().tan()).max(1.0)
}

/// Where the camera looks, and its [`zoom_of`].
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Sight {
    forward: Option<(f64, f64)>,
    zoom: f64,
}

impl Sight {
    /// Half as wide as a picture of 21:9 shows, for each metre ahead.
    fn spread(&self) -> f64 {
        0.8 / self.zoom.max(1.0)
    }

    /// How many times nearer a camera at `c` sees tile `k`: its zoom, if any of it is in view.
    pub(super) fn brings(&self, c: DVec3, k: (i32, i32)) -> f64 {
        let (Some((fx, fy)), true) = (self.forward, self.zoom > 1.0) else {
            return 1.0;
        };
        let ts = tile_size();
        let (x, y) = ((k.0 as f64 + 0.5) * ts - c.x, (k.1 as f64 + 0.5) * ts - c.y);
        let (ahead, aside) = (x * fx + y * fy, (x * fy - y * fx).abs());
        if ahead > 0.0 && aside <= ts * 0.75 + ahead * self.spread() {
            self.zoom
        } else {
            1.0
        }
    }

    fn nearest(&self, centers: &[DVec3], k: (i32, i32)) -> f64 {
        let zoomed = centers
            .first()
            .map(|c| tiles::Streamer::distance(*c, k.0, k.1) / self.brings(*c, k));
        tiles::Streamer::nearest(centers, k.0, k.1).min(zoomed.unwrap_or(f64::INFINITY))
    }

    /// Much the same tiles in view as `other`, as near.
    fn like(&self, other: &Self) -> bool {
        let turned = match (self.forward, other.forward) {
            (Some(a), Some(b)) => a.0 * b.0 + a.1 * b.1 < (self.spread() / 4.0).cos(),
            _ => true,
        };
        self.zoom.max(other.zoom) <= 1.0
            || (!turned && (0.9..=1.1).contains(&(self.zoom / other.zoom.max(0.1))))
    }
}

impl GpuCache {
    pub(super) fn sight(&self) -> Sight {
        Sight {
            forward: self.camera_forward,
            zoom: self.camera_zoom,
        }
    }
}

/// Whether a texture went up without its finest levels because only far tiles use it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum FarHold {
    #[default]
    No,
    Held(std::time::Instant),
    /// Something near uses it now: it comes back whole.
    Due,
}

/// By file name, how large (m) the largest thing drawn with a texture is.
pub(super) type Extents = HashMap<String, f32>;

fn file_name(texture: &str) -> String {
    texture
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn type_extent(ot: &ObjectType) -> f32 {
    let r = ot.mesh_spheres().iter().map(|s| s.1).fold(0.0, f32::max);
    if r > 0.0 { 2.0 * r } else { f32::INFINITY }
}

fn fine_enough(side: u32, extent: f32) -> bool {
    side as f32 >= TEXELS_A_METRE * extent
}

/// How many of the finest levels nobody can see from [`HELD_FROM`] on something `extent`
/// metres large. None for a picture without levels of its own.
pub(super) fn unseen_levels(data: &TextureData, extent: f32) -> usize {
    let size = (data.width, data.height);
    unseen_of(data.format, size, data.levels.len(), extent)
}

fn unseen_of(
    format: omsi_texture::PixelFormat,
    (width, height): (u32, u32),
    levels: usize,
    extent: f32,
) -> usize {
    if !format.is_compressed() {
        return 0;
    }
    (1..=MOST_LEVELS.min(levels.saturating_sub(1)))
        .take_while(|n| {
            let (w, h) = (width >> n, height >> n);
            w.min(h) >= LEAST_SIDE && format.block_aligned(w, h) && fine_enough(w.min(h), extent)
        })
        .last()
        .unwrap_or(0)
}

impl PendingUpload {
    /// What of `data` goes up for this tile, when that is less than the whole of it.
    pub(super) fn held_back(&self, path: &Path, data: &TextureData) -> Option<TextureData> {
        // (a name nothing here was found to draw may belong to anything: whole)
        let extent = *self
            .far
            .as_ref()?
            .get(&file_name(&path.to_string_lossy()))?;
        let n = unseen_levels(data, extent);
        (n > 0).then(|| TextureData {
            width: data.width >> n,
            height: data.height >> n,
            format: data.format,
            levels: data.levels[n..].to_vec(),
            has_alpha: data.has_alpha,
            gpu_mips: data.gpu_mips,
        })
    }
}

impl World {
    /// Hold back the finest levels of the textures of a tile `distance` metres away.
    pub fn hold_far_textures(&self, u: &mut PendingUpload, distance: f64) {
        // (without any budget nothing looks at the textures again to bring them back)
        if distance < HELD_FROM
            || self.texture_budget_bytes() == 0
            || omsi_cfg::flags::OMSI_NO_FAR_TEXTURES.is_set()
        {
            return;
        }
        let mut far = Extents::new();
        let mut note = |name: &str, extent: f32| {
            let e = far.entry(file_name(name)).or_insert(extent);
            *e = e.max(extent);
        };
        for ot in &u.types {
            let extent = type_extent(ot);
            let lower = ot.lower_lods.iter().flat_map(|l| l.1.iter());
            for (_, mats, overrides) in ot.meshes.iter().chain(lower) {
                mats.iter().for_each(|m| note(&m.texture, extent));
                for o in overrides {
                    note(&o.texture, extent);
                    for name in o.nightmap.iter().chain(&o.transmap) {
                        note(name, extent);
                    }
                }
            }
        }
        for (_, name, _, height, width, _) in &u.prepared.trees {
            note(name, height.max(*width) as f32);
        }
        // roads and ground reach from here to the horizon
        for (_, st, ..) in &u.prepared.splines {
            for t in &st.def.textures {
                note(&t.file, f32::INFINITY);
            }
        }
        for g in &self.global.ground_textures {
            note(&g.texture, f32::INFINITY);
            note(&g.detail_texture, f32::INFINITY);
        }
        u.far = Some(far);
    }

    /// Bring back what is due and let go of what was left behind.
    pub(super) fn tend_far_textures(&self, r: &Renderer, scene: &mut Scene, centers: &[DVec3]) {
        if self.release_far_textures(scene, centers) {
            let waiting = self.discard_far_textures(r, scene, centers);
            self.budget_checked.lock().far.again |= waiting;
        }
    }

    /// The held textures something near uses now, or something too large for what they have
    /// left, are due (see [`FarHold`]). At most once a second, and not again while the tiles
    /// and the centers stay the same. Whether it was time to look.
    fn release_far_textures(&self, scene: &Scene, centers: &[DVec3]) -> bool {
        let mut memo = self.budget_checked.lock();
        let now = std::time::Instant::now();
        let generation = self
            .tiles_generation
            .load(std::sync::atomic::Ordering::Relaxed);
        let sight = self.gpu.lock().sight();
        if centers.is_empty() || !memo.far.due(now, generation, centers, sight) {
            return false;
        }
        let states = self.tile_state.lock();
        let mut gpu = self.gpu.lock();
        let mut claimed: hashbrown::HashMap<PathBuf, bool> = gpu
            .textures
            .iter()
            .filter(|(_, e)| matches!(e.far, FarHold::Held(_)))
            .map(|(p, _)| (p.clone(), false))
            .collect();
        memo.far.again = false;
        if claimed.is_empty() {
            return true;
        }
        let mut due: Vec<PathBuf> = Vec::new();
        // (a texture is claimed by whatever uses it, and due with the first use that asks)
        let mut claim = |p: &PathBuf, near: bool, extent: f32| {
            let Some(seen) = claimed.get_mut(p) else {
                return;
            };
            *seen = true;
            let fine = gpu
                .textures
                .get(p)
                .and_then(|e| scene.texture_size_of(e.id))
                .is_some_and(|(w, h)| fine_enough(w.min(h), extent));
            if near || !fine {
                due.push(p.clone());
            }
        };
        for (key, st) in states.iter() {
            let near = sight.nearest(centers, *key) < HELD_FROM;
            for t in st.gpu.types.iter().filter_map(|t| gpu.types.get(t)) {
                let extent = type_extent(&t.ot);
                t.textures.iter().for_each(|p| claim(p, near, extent));
            }
            for s in st
                .gpu
                .spline_types
                .iter()
                .filter_map(|s| gpu.splines.get(s))
            {
                s.textures.iter().for_each(|p| claim(p, true, 0.0));
            }
            for t in st.gpu.trees.iter().filter_map(|t| gpu.trees.get(t)) {
                t.texture.iter().for_each(|p| claim(p, near, 0.0));
            }
            for p in &st.gpu.shared_textures {
                claim(p, near, 0.0);
            }
        }
        for (p, seen) in &claimed {
            if let (false, Some(FarHold::Held(since))) = (*seen, gpu.textures.get(p).map(|e| e.far))
            {
                if now.duration_since(since) >= UNCLAIMED {
                    due.push(p.clone());
                } else {
                    memo.far.again = true;
                }
            }
        }
        // (the budget looks again at once, though nothing it goes by has changed)
        memo.idle &= due.is_empty();
        for p in due {
            if let Some(e) = gpu.textures.get_mut(&p) {
                e.far = FarHold::Due;
            }
        }
        true
    }

    /// The other way round: a whole texture that only tiles far behind (or beside) the bus
    /// still use loses the levels it would have gone up without, copied on the card. It is
    /// held from then on, and due again as any other. Whether some wait for their time.
    fn discard_far_textures(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        centers: &[DVec3],
    ) -> bool {
        if self.texture_budget_bytes() == 0 || omsi_cfg::flags::OMSI_NO_FAR_TEXTURES.is_set() {
            return false;
        }
        let now = std::time::Instant::now();
        let states = self.tile_state.lock();
        let mut gpu = self.gpu.lock();
        let gpu = &mut *gpu;
        let sight = gpu.sight();
        let pending = self.upgrades_pending.lock();
        // how near the nearest use of each is, and how large the largest known one
        let mut types: hashbrown::HashMap<usize, f64> = hashbrown::HashMap::new();
        let mut uses: hashbrown::HashMap<&PathBuf, (f64, f32)> = hashbrown::HashMap::new();
        let mut used = |p, d: f64, extent: f32| {
            let u = uses.entry(p).or_insert((d, extent));
            *u = (u.0.min(d), u.1.max(extent));
        };
        for (key, st) in states.iter() {
            let d = sight.nearest(centers, *key);
            for t in &st.gpu.types {
                let e = types.entry(*t).or_insert(d);
                *e = e.min(d);
            }
            // (how large is the types' to say)
            st.gpu.shared_textures.iter().for_each(|p| used(p, d, 0.0));
        }
        for (t, d) in &types {
            if let Some(t) = gpu.types.get(t) {
                let extent = type_extent(&t.ot);
                t.textures.iter().for_each(|p| used(p, *d, extent));
            }
        }
        // roads reach from here to the horizon, and a tree's size is not known here
        for p in gpu.splines.values().flat_map(|s| &s.textures) {
            used(p, 0.0, f32::INFINITY);
        }
        for p in gpu.trees.values().filter_map(|t| t.texture.as_ref()) {
            used(p, 0.0, f32::INFINITY);
        }
        let ground = gpu.ground.as_ref();
        let ground = [
            ground.and_then(|g| g.ground_id),
            ground.and_then(|g| g.ground_detail.map(|d| d.0)),
        ];
        let mut drops = renderer.begin_level_drops();
        let mut lighter: Vec<TextureId> = Vec::new();
        let mut waiting = false;
        for (p, e) in &mut gpu.textures {
            let levels = match uses.get(p) {
                Some((d, extent))
                    if *d >= DISCARD_FROM
                        && *extent > 0.0
                        && e.far == FarHold::No
                        && e.dropped == 0
                        && !ground.contains(&Some(e.id))
                        && !pending.contains(p)
                        && self.freetex_reloads.snapshot(e.id).is_none() =>
                {
                    renderer.texture_levels(scene, e.id).map_or(0, |(w, h, n)| {
                        unseen_of(e.format, (w, h), n as usize, *extent)
                    })
                }
                _ => 0,
            };
            if levels == 0 {
                e.away = None;
                continue;
            }
            let since = *e.away.get_or_insert(now);
            if now.duration_since(since) < DISCARD_AFTER || lighter.len() >= DISCARDS {
                waiting = true;
                continue;
            }
            e.away = None;
            if renderer.drop_top_levels_in(&mut drops, scene, e.id, levels as u32) {
                e.bytes = scene.texture_bytes_of(e.id);
                e.dropped = levels as u32;
                e.far = FarHold::Held(now);
                lighter.push(e.id);
            }
        }
        renderer.finish_level_drops(drops);
        if !lighter.is_empty() {
            renderer.rebind_textures(scene, &lighter);
        }
        waiting
    }
}

/// When the held textures were last looked at, and from where.
#[derive(Default)]
pub(super) struct FarLook {
    pub(super) at: Option<std::time::Instant>,
    generation: u64,
    centers: Vec<DVec3>,
    sight: Sight,
    /// Something waits for its time, whether the bus moves or not.
    again: bool,
}

impl FarLook {
    /// How far a center moves before the tiles' distances are looked at again.
    const MOVED: f64 = 25.0;

    fn due(
        &mut self,
        now: std::time::Instant,
        generation: u64,
        centers: &[DVec3],
        sight: Sight,
    ) -> bool {
        if self
            .at
            .is_some_and(|t| now.duration_since(t).as_secs_f32() < 1.0)
        {
            return false;
        }
        let same = self.at.is_some()
            && !self.again
            && self.generation == generation
            && self.sight.like(&sight)
            && self.centers.len() == centers.len()
            && self.centers.iter().zip(centers).all(|(a, b)| {
                a.truncate().distance_squared(b.truncate()) < Self::MOVED * Self::MOVED
            });
        if !same {
            self.at = Some(now);
            self.generation = generation;
            self.centers = centers.to_vec();
            self.sight = sight;
        }
        !same
    }
}

/// What the held textures would take more if they were whole, and how many they are.
pub(super) fn far_savings(gpu: &GpuCache) -> (usize, u64) {
    gpu.textures
        .values()
        .filter(|e| matches!(e.far, FarHold::Held(_)))
        .fold((0, 0), |(n, b), e| {
            (n + 1, b + e.full_bytes.saturating_sub(e.bytes))
        })
}
