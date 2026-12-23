//! Far scenery's textures at the detail that can be seen from there. OMSI 2 loads a light copy
//! of a house's texture (`name_#low.dds`) while the house is far and the full one once it is
//! near ("low-res textures at great distance", on unless `[no_tex_low_high_switch]`). Few mods
//! bring such copies, but every compressed texture carries its smaller levels: a texture only
//! far tiles use goes up without the finest ones, and comes back whole as its tile nears.
//!
//! Nothing here depends on how full the card is. A texture held back is given its full size
//! when it is due, room or not, as it would have had it from the start: waiting for room is
//! what left textures blurred for good (#3888).
use super::*;

/// A tile at least this far (m) has its textures held back; nearer, they are due.
const HELD_FROM: f64 = 400.0;
/// Texels a metre of the largest thing drawn with a texture that stay whatever the distance.
/// A 4K picture shows about five pixels a metre at [`HELD_FROM`], a 1080p one half of that.
const TEXELS_A_METRE: f32 = 8.0;
/// A sixteenth of the memory at most, and no side below 256 texels.
const MOST_LEVELS: usize = 2;
const LEAST_SIDE: u32 = 256;
/// A held texture no placed tile claims comes back after this long (its tile is still going
/// up until then, or something else took it over).
const UNCLAIMED: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a texture went up without its finest levels because only far tiles use it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum FarHold {
    #[default]
    No,
    Held(std::time::Instant),
    /// Something near uses it now: it comes back whole, room or not.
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
    if !data.format.is_compressed() {
        return 0;
    }
    (1..=MOST_LEVELS.min(data.levels.len().saturating_sub(1)))
        .take_while(|n| {
            let (w, h) = (data.width >> n, data.height >> n);
            w.min(h) >= LEAST_SIDE
                && data.format.block_aligned(w, h)
                && fine_enough(w.min(h), extent)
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

    /// The held textures something near uses now, or something too large for what they have
    /// left, are due (see [`FarHold`]). At most once a second, and not again while the tiles
    /// and the centers stay the same.
    pub(super) fn release_far_textures(&self, scene: &Scene, centers: &[DVec3]) {
        let mut memo = self.budget_checked.lock();
        let now = std::time::Instant::now();
        let generation = self
            .tiles_generation
            .load(std::sync::atomic::Ordering::Relaxed);
        if centers.is_empty() || !memo.far.due(now, generation, centers) {
            return;
        }
        let states = self.tile_state.lock();
        let mut gpu = self.gpu.lock();
        let mut claimed: hashbrown::HashMap<PathBuf, bool> = gpu
            .textures
            .iter()
            .filter(|(_, e)| matches!(e.far, FarHold::Held(_)))
            .map(|(p, _)| (p.clone(), false))
            .collect();
        memo.far.unclaimed = false;
        if claimed.is_empty() {
            return;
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
            let near = tiles::Streamer::nearest(centers, key.0, key.1) < HELD_FROM;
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
                    memo.far.unclaimed = true;
                }
            }
        }
        for p in due {
            if let Some(e) = gpu.textures.get_mut(&p) {
                e.far = FarHold::Due;
            }
        }
    }
}

/// When the held textures were last looked at, and from where.
#[derive(Default)]
pub(super) struct FarLook {
    at: Option<std::time::Instant>,
    generation: u64,
    centers: Vec<DVec3>,
    unclaimed: bool,
}

impl FarLook {
    /// How far a center moves before the tiles' distances are looked at again.
    const MOVED: f64 = 25.0;

    fn due(&mut self, now: std::time::Instant, generation: u64, centers: &[DVec3]) -> bool {
        if self
            .at
            .is_some_and(|t| now.duration_since(t).as_secs_f32() < 1.0)
        {
            return false;
        }
        let same = self.at.is_some()
            && !self.unclaimed
            && self.generation == generation
            && self.centers.len() == centers.len()
            && self.centers.iter().zip(centers).all(|(a, b)| {
                a.truncate().distance_squared(b.truncate()) < Self::MOVED * Self::MOVED
            });
        if !same {
            self.at = Some(now);
            self.generation = generation;
            self.centers = centers.to_vec();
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
