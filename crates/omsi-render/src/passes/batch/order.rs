//! Coarse front-to-back ordering within independent opaque pipeline runs.
//! Draw counts, instance ranges and the authored render phases are unchanged.

use super::*;
use hashbrown::HashMap as FastHashMap;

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

pub(super) struct DepthBands(FastHashMap<u32, u32>);

impl DepthBands {
    pub(super) fn new(scene: &Scene, visible: &[(usize, f32, bool)]) -> Self {
        if !omsi_cfg::flags::OMSI_OPAQUE_DEPTH_SORT.is_set()
            || omsi_cfg::flags::OMSI_NO_OPAQUE_DEPTH_SORT.is_set()
        {
            return Self(FastHashMap::new());
        }
        let mut bands = FastHashMap::with_capacity(visible.len());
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
use hashbrown::HashMap as FastHashMap;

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
        let bands = DepthBands(FastHashMap::from([(0, 8), (1, 4), (2, 1), (3, 0)]));
        let mut batches = [batch(0, 0), batch(0, 1), batch(0, 2), batch(0, 3)];
        batches[2].material = 1;
        batches[3].material = 1;
        bands.reorder(&[0, 1, 2, 3], &mut batches, false);
        let order = batches.map(|b| (b.material, b.mesh));
        assert_eq!(order, [(0, 1), (0, 0), (1, 3), (1, 2)]);
    }

    #[test]
    fn opaque_order_respects_barriers_and_pipeline_runs() {
        let bands = DepthBands(FastHashMap::from([(0, 5), (1, 1), (3, 4), (4, 0), (5, 1)]));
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
