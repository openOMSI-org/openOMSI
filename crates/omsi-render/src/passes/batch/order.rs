//! Coarse front-to-back ordering within independent opaque pipeline runs.
//! Draw counts, instance ranges and the authored render phases are unchanged.

use super::*;

pub(super) fn sort_blended_draws(
    keyed: &mut [(u8, f32, usize)],
    draw_order: impl Fn(usize) -> u64,
) {
    keyed.sort_unstable_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.total_cmp(&a.1))
            .then_with(|| draw_order(a.2).cmp(&draw_order(b.2)))
            .then(a.2.cmp(&b.2))
    });
}

/// One object of the blended draws, by its origin.
struct Object {
    parts: std::ops::Range<usize>,
    rank: u8,
    dist: f32,
    near: f32,
    far: f32,
    /// The upright sides of a vehicle's box that face the eye: direction out, distance.
    sides: Vec<(Vec3, f32)>,
}

impl Object {
    fn drawn_before(&self, other: &Self) -> bool {
        self.rank < other.rank || (self.rank == other.rank && self.dist > other.dist)
    }
}

/// How far an instance's box reaches along `n`: its nearest and farthest point.
fn extent(scene: &Scene, i: usize, n: Vec3) -> (f32, f32) {
    let inst = &scene.instances[i];
    let c = Renderer::bounding_sphere(scene, inst).0.dot(n);
    let along = glam::Mat3::from_mat4(inst.transform).transpose() * n;
    let r = along.abs().dot(scene.meshes[inst.mesh].bounds_half);
    (c - r, c + r)
}

fn sides_facing(scene: &Scene, eye: Vec3, parts: &[([u64; 3], usize, usize)]) -> Vec<(Vec3, f32)> {
    let size = |i: usize| Renderer::bounding_sphere(scene, &scene.instances[i]).1;
    let largest = parts.iter().map(|p| size(p.2)).fold(0.0, f32::max);
    // (without the mirrors, whose arms stand out over the pavement)
    let body: Vec<usize> = (parts.iter().map(|p| p.2))
        .filter(|&i| size(i) >= largest * 0.5)
        .collect();
    let Some(x) = body.first().and_then(|&i| {
        let x = scene.instances[i].transform.x_axis;
        Vec3::new(x.x, x.y, 0.0).try_normalize()
    }) else {
        return Vec::new();
    };
    let y = Vec3::new(-x.y, x.x, 0.0);
    [x, -x, y, -y]
        .into_iter()
        .map(|n| {
            let reach = body.iter().map(|&i| extent(scene, i, n).1);
            (n, reach.fold(f32::MIN, f32::max))
        })
        .filter(|&(n, reach)| eye.dot(n) > reach)
        .collect()
}

/// Moves a pane standing between the eye and a vehicle behind it in the draw order. A long
/// bus counts as nearer than the shelter one looks at it through, or even as holding the
/// eye (its sphere does); drawn after the shelter's glass, which writes depth, it was gone.
pub(super) fn panes_before_vehicles(
    scene: &Scene,
    eye: Vec3,
    blend_by_origin: bool,
    keyed: &mut [(u8, f32, usize)],
) {
    let vehicle = |i: usize| scene.instances[i].vehicle_part();
    if blend_by_origin || !keyed.iter().any(|k| k.0 < 2 && vehicle(k.2)) {
        return;
    }
    let mut parts: Vec<([u64; 3], usize, usize)> = keyed
        .iter()
        .enumerate()
        .filter(|(_, k)| {
            let inst = &scene.instances[k.2];
            k.0 < 2 && !inst.surface && !inst.blob && inst.blend_sort_origin.is_none()
        })
        .map(|(at, k)| (origin_key(scene.instances[k.2].origin), at, k.2))
        .collect();
    parts.sort_unstable();
    let mut objects: Vec<Object> = Vec::new();
    let mut from = 0;
    for own in parts.chunk_by(|a, b| a.0 == b.0) {
        let (rank, dist, _) = keyed[own[0].1];
        let is_vehicle = own.iter().any(|p| vehicle(p.2));
        let far = own.iter().map(|p| {
            let (c, r) = Renderer::bounding_sphere(scene, &scene.instances[p.2]);
            (c - eye).length() + r
        });
        objects.push(Object {
            parts: from..from + own.len(),
            rank,
            dist,
            near: dist,
            far: far.fold(0.0, f32::max),
            sides: if is_vehicle {
                sides_facing(scene, eye, own)
            } else {
                Vec::new()
            },
        });
        from += own.len();
    }
    // (nothing past a vehicle's side the eye is on can be hidden by that vehicle)
    let covers = |a: &Object, vehicle: &Object| {
        vehicle.sides.iter().any(|&(n, reach)| {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for p in &parts[a.parts.clone()] {
                let (l, h) = extent(scene, p.2, n);
                (lo, hi) = (lo.min(l), hi.max(h));
            }
            // (a shelter's roof may reach over the kerb to the bus)
            lo + ((hi - lo) * 0.25).min(0.5) >= reach
        })
    };
    let vehicles: Vec<usize> = (0..objects.len())
        .filter(|&v| !objects[v].sides.is_empty())
        .collect();
    // (an object moved behind one vehicle may then have to go behind the next)
    for _ in 0..4 {
        let mut moved = false;
        for &v in &vehicles {
            for a in 0..objects.len() {
                let (pane, bus) = (&objects[a], &objects[v]);
                if a == v
                    || pane.near >= bus.far
                    || !pane.drawn_before(bus)
                    || !covers(pane, bus)
                    || covers(bus, pane)
                {
                    continue;
                }
                let apart = (pane.near - bus.near).max(0.0);
                let (rank, dist) = (bus.rank, bus.dist - 0.01 / (1.0 + apart));
                (objects[a].rank, objects[a].dist) = (rank, dist);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    for o in &objects {
        for p in &parts[o.parts.clone()] {
            (keyed[p.1].0, keyed[p.1].1) = (o.rank, o.dist);
        }
    }
}

/// The late world phases, prepared before the ground's list length is known.
pub(super) struct ObjectRun {
    pub count: [usize; 2],
    pub entries: Vec<u32>,
    pub batches: Vec<Batch>,
    pub cab: Vec<DrawItem>,
}

impl ObjectRun {
    pub(super) fn new(normal: usize, cab_size: usize) -> Self {
        Self {
            count: [0; 2],
            entries: Vec::with_capacity(normal * 2),
            batches: Vec::with_capacity(normal * 2),
            cab: Vec::with_capacity(cab_size),
        }
    }

    pub(super) fn append(
        &self,
        list: &mut Vec<u32>,
        out: &mut Vec<Batch>,
        cab: &mut Vec<DrawItem>,
        draws: &mut [usize; 2],
    ) {
        // Preserve the alignment of the independently recorded bundles.
        let at = list.len().next_multiple_of(BUNDLE_ALIGN);
        list.resize(at, 0);
        list.extend_from_slice(&self.entries);
        let from = out.len();
        out.extend_from_slice(&self.batches);
        for b in &mut out[from..] {
            b.instances.start += at as u32;
            b.instances.end += at as u32;
        }
        cab.extend_from_slice(&self.cab);
        draws[0] += self.count[0];
        draws[1] += self.count[1];
    }
}

/// Partition whole bundles in draw order. Reserve at least one for each
/// remaining part, including the final part that also draws the cab.
pub(super) fn balance(
    cuts: &mut [usize],
    bundles: usize,
    cab: usize,
    weight: impl Fn(usize) -> usize,
) {
    debug_assert!(!cuts.is_empty() && cuts.len() <= bundles && cuts[0] == 0);
    let total = (0..bundles).map(&weight).sum::<usize>() + cab;
    let mut n = 0;
    let mut k = 0;
    for i in 1..cuts.len() {
        let goal = total * i / cuts.len();
        let limit = bundles - (cuts.len() - i);
        while k < limit && (k == cuts[i - 1] || n + weight(k) / 2 < goal) {
            n += weight(k);
            k += 1;
        }
        cuts[i] = k;
    }
}

/// A depth band rather than exact distance avoids continuous reordering as the camera moves.
const BAND_METRES: f32 = 32.0;

pub(super) struct DepthBands(HashMap<u32, u32>);

impl DepthBands {
    pub(super) fn new(scene: &Scene, visible: &[(usize, f32, bool)]) -> Self {
        let mut bands = HashMap::new();
        if !omsi_cfg::flags::OMSI_OPAQUE_DEPTH_SORT.is_set()
            || omsi_cfg::flags::OMSI_NO_OPAQUE_DEPTH_SORT.is_set()
        {
            return Self(bands);
        }
        for &(i, z, inside) in visible {
            let inst = &scene.instances[i];
            if inst.ordered
                || inst.surface
                || inst.presurface
                || inst.decal
                || inst.surface_bias
                || inst.ground_layer
            {
                continue;
            }
            let band = if inside {
                0
            } else {
                (z.max(0.0) / BAND_METRES) as u32
            };
            for &(_, _, slot) in &scene.meshes[inst.mesh].ranges {
                bands.insert(inst.base + slot, band);
            }
        }
        Self(bands)
    }

    fn band(&self, list: &[u32], batch: &Batch) -> Option<u32> {
        list.get(batch.instances.start as usize..batch.instances.end as usize)?
            .iter()
            .try_fold(u32::MAX, |near, entry| {
                self.0.get(entry).map(|&band| near.min(band))
            })
    }

    pub(super) fn reorder(&self, list: &[u32], batches: &mut [Batch], depth_only: bool) {
        // Preserve material locality in the colour pass. Cross-material depth sorting
        // can increase bind-group changes and texture-cache churn.
        if self.0.is_empty() {
            return;
        }
        let same_run = |a: &Batch, b: &Batch| {
            let same_material = a.material == b.material;
            a.pipe == b.pipe && (depth_only || same_material)
        };
        for run in batches.chunk_by_mut(same_run) {
            let pipe = run[0].pipe;
            let opaque = if depth_only {
                pipe < 2
            } else {
                pipe_kind(pipe) == PIPE_OPAQUE && pipe & 1 == 0
            };
            if !opaque || run.len() < 2 {
                continue;
            }
            // Ineligible batches are barriers: never move unrelated geometry across them.
            let mut start = 0;
            while start < run.len() {
                if self.band(list, &run[start]).is_none() {
                    start += 1;
                    continue;
                }
                let mut end = start + 1;
                while end < run.len() && self.band(list, &run[end]).is_some() {
                    end += 1;
                }
                if end - start > 1 {
                    run[start..end].sort_by_cached_key(|b| self.band(list, b));
                }
                start = end;
            }
        }
    }
}

// OMSI_SKIP_PIPE=3,1: leave pipeline kinds out of the main pass (0 opaque, 1 alpha
// tested, 2 blended, 3 blended without depth writes, 4 surface depth, 5 terrain
// paint; 3 includes its specialized terrain variant) - with
// OMSI_GPU_TIMERS_RAW, what each kind costs the GPU
pub(super) fn filter_pipelines(
    skip: &str,
    main_batches: &mut Vec<Batch>,
    cab_batches: &mut Vec<Batch>,
    mut presurface_batch_end: usize,
) -> usize {
    let skip: Vec<u8> = skip
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    let include = |b: &Batch| {
        let kind = pipe_kind(b.pipe);
        !skip.contains(&kind)
            && !(kind == PIPE_TERRAIN_PAINT && skip.contains(&PIPE_BLEND_NO_WRITE))
    };
    presurface_batch_end = main_batches[..presurface_batch_end]
        .iter()
        .filter(|b| include(b))
        .count();
    main_batches.retain(include);
    cab_batches.retain(include);
    presurface_batch_end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keep_every_part_nonempty_even_with_a_large_cab() {
        for bundles in 2..30 {
            for parts in 2..=bundles.min(5) {
                for cab in [0, 100, 10000] {
                    let mut cuts = vec![0; parts];
                    balance(&mut cuts, bundles, cab, |k| if k == 1 { 1000 } else { 10 });
                    cuts.push(bundles);
                    assert_eq!(cuts[0], 0);
                    assert!(cuts.windows(2).all(|p| p[0] < p[1]));
                }
            }
        }
        let mut cuts = [0; 2];
        balance(&mut cuts, 6, 200, |_| 100);
        assert_eq!(cuts, [0, 4]);
    }

    fn batch(pipe: u8, i: u32) -> Batch {
        Batch {
            pipe,
            mesh: i,
            first: 0,
            count: 3,
            material: 0,
            instances: i..i + 1,
        }
    }

    #[test]
    fn opaque_colour_order_preserves_material_runs() {
        let bands = DepthBands(HashMap::from([(0, 8), (1, 4), (2, 1), (3, 0)]));
        let mut batches = [batch(0, 0), batch(0, 1), batch(0, 2), batch(0, 3)];
        batches[2].material = 1;
        batches[3].material = 1;
        bands.reorder(&[0, 1, 2, 3], &mut batches, false);
        let order = batches.map(|b| (b.material, b.mesh));
        assert_eq!(order, [(0, 1), (0, 0), (1, 3), (1, 2)]);
    }

    #[test]
    fn opaque_order_respects_barriers_and_pipeline_runs() {
        let bands = DepthBands(HashMap::from([(0, 5), (1, 1), (3, 4), (4, 0), (5, 1)]));
        let mut batches = [
            batch(0, 0),
            batch(0, 1),
            batch(0, 2),
            batch(0, 3),
            batch(0, 4),
            batch(PIPE_ALPHA_TEST * 16, 5),
        ];
        bands.reorder(&[0, 1, 2, 3, 4, 5], &mut batches, false);
        assert_eq!(batches.map(|b| b.mesh), [1, 0, 2, 4, 3, 5]);
    }
}
