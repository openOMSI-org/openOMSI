//! Frame counts and the per-asset draw audit.

use super::*;

impl Renderer {
    /// OMSI_PROFILE: the frame's counts, and every ten seconds what each asset costs.
    pub(crate) fn count_draws(
        &mut self,
        scene: &Scene,
        with_overlays: bool,
        visible: &[(usize, f32, bool)],
        plan: &DrawPlan,
        shadow_batches: &[Vec<Batch>; SHADOW_LISTS],
        timer_view: usize,
    ) {
        let DrawPlan {
            main_batches,
            prepass_batches,
            main_draws,
            ..
        } = plan;
        let visible_count = visible.len();
        if self.profiling && timer_view >= 2 {
            let keys = if timer_view == 2 {
                [
                    "left eye pictures",
                    "left eye visible meshes",
                    "left eye main batches",
                    "left eye blended draws",
                    "left eye main ktris",
                    "left eye prepass ktris",
                ]
            } else {
                [
                    "right eye pictures",
                    "right eye visible meshes",
                    "right eye main batches",
                    "right eye blended draws",
                    "right eye main ktris",
                    "right eye prepass ktris",
                ]
            };
            let tris = |bs: &[Batch]| {
                bs.iter()
                    .map(|b| b.count as f64 / 3.0 * b.instances.len() as f64)
                    .sum::<f64>()
                    / 1000.0
            };
            let values = [
                1.0,
                visible_count as f64,
                (main_batches.len() + plan.cab_batches.len()) as f64,
                main_draws[1] as f64,
                tris(main_batches) + tris(&plan.cab_batches),
                tris(prepass_batches),
            ];
            let mut counts = self.counts.borrow_mut();
            for (key, value) in keys.into_iter().zip(values) {
                *counts.entry(key).or_default() += value;
            }
        }
        if with_overlays {
            self.frame_draws.0 += main_batches.len()
                + prepass_batches.len()
                + shadow_batches.iter().map(Vec::len).sum::<usize>();
            self.frame_draws.1 += visible_count;
        }
        if self.profiling && timer_view == 0 {
            let mut c = self.counts.borrow_mut();
            *c.entry("mirror pictures").or_default() += 1.0;
            *c.entry("mirror visible instances").or_default() += visible_count as f64;
        }
        if self.profiling && with_overlays {
            let mut c = self.counts.borrow_mut();
            *c.entry("scene instances").or_default() += scene.instances.len() as f64;
            *c.entry("visible instances").or_default() += visible_count as f64;
            *c.entry("bounds users").or_default() += scene.bounds_users.len() as f64;
            *c.entry("main draws").or_default() += (main_draws[0] + main_draws[1]) as f64;
            *c.entry("opaque draws").or_default() += main_draws[0] as f64;
            *c.entry("blended draws").or_default() += main_draws[1] as f64;
            *c.entry("main batches").or_default() += main_batches.len() as f64;
            *c.entry("presurface views").or_default() += plan.has_presurface as u8 as f64;
            *c.entry("terrain paint batches").or_default() += main_batches
                .iter()
                .filter(|b| pipe_kind(b.pipe) == PIPE_TERRAIN_PAINT)
                .count() as f64;
            // the state the main pass's bundles set (each part starts afresh), and what an
            // order by material within the opaque runs would set instead
            let (pipes, binds) = state_changes(&bundle_chunks(scene, main_batches));
            *c.entry("main pipeline switches").or_default() += pipes as f64;
            *c.entry("main material binds").or_default() += binds as f64;
            let (pipes_m, binds_m) = state_changes_by_material(main_batches);
            *c.entry("main pipeline switches by material").or_default() += pipes_m as f64;
            *c.entry("main material binds by material").or_default() += binds_m as f64;
            *c.entry("prepass batches").or_default() += prepass_batches.len() as f64;
            *c.entry("shadow batches").or_default() +=
                (shadow_batches[0].len() + shadow_batches[1].len()) as f64;
            // triangles each pass draws (thousands), the geometry the GPU goes through
            let tris = |bs: &[Batch]| {
                bs.iter()
                    .map(|b| b.count as f64 / 3.0 * b.instances.len() as f64)
                    .sum::<f64>()
                    / 1000.0
            };
            let cab = &plan.cab_batches;
            let rain = &plan.rain_batches;
            let color_batches = main_batches.iter().chain(cab).chain(rain);
            let ground_tris = if plan.ground.active() {
                tris(&plan.ground.base) + tris(&plan.ground.paint)
            } else {
                0.0
            };
            *c.entry("ktris main").or_default() += tris(main_batches);
            *c.entry("ktris cab").or_default() += tris(cab);
            *c.entry("ktris rain").or_default() += tris(rain);
            *c.entry("ktris ground").or_default() += ground_tris;
            *c.entry("ktris color planned").or_default() +=
                tris(main_batches) + tris(cab) + tris(rain) + ground_tris;
            *c.entry("cab batches").or_default() += cab.len() as f64;
            *c.entry("rain batches").or_default() += rain.len() as f64;
            let (rich, plain) = color_batches.fold((0, 0), |(rich, plain), b| {
                if b.pipe & PIPE_PLAIN == 0 {
                    (rich + 1, plain)
                } else {
                    (rich, plain + 1)
                }
            });
            *c.entry("color rich batches planned").or_default() += rich as f64;
            *c.entry("color plain batches planned").or_default() += plain as f64;
            *c.entry("ktris prepass").or_default() += tris(prepass_batches);
            *c.entry("ktris shadow near").or_default() += tris(&shadow_batches[0]);
            *c.entry("ktris shadow far").or_default() += tris(&shadow_batches[1]);
            *c.entry("ktris shadow close").or_default() += tris(&shadow_batches[2]);
        }
        if self.profiling && with_overlays && self.draw_audit_at.elapsed().as_secs() >= 10 {
            self.draw_audit_at = std::time::Instant::now();
            // (batches, draws, triangles) per asset: what the CPU encodes and what the GPU
            // goes through
            let mut assets: HashMap<&str, (usize, usize, u64)> = HashMap::new();
            for b in main_batches {
                let source = scene.meshes[b.mesh as usize]
                    .source
                    .as_deref()
                    .unwrap_or("procedural / vehicle");
                let cost = assets.entry(source).or_default();
                cost.0 += 1;
                cost.1 += b.instances.len();
                cost.2 += b.count as u64 / 3 * b.instances.len() as u64;
            }
            let mut assets: Vec<_> = assets.into_iter().collect();
            assets.sort_unstable_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
            for (source, (batches, draws, tris)) in assets.iter().take(12) {
                log::info!(
                    "draw audit: {batches} batches, {draws} draws, {tris} triangles: {source}"
                );
            }
            assets.sort_unstable_by(|a, b| b.1.2.cmp(&a.1.2).then(a.0.cmp(b.0)));
            for (source, (batches, draws, tris)) in assets.iter().take(12) {
                log::info!(
                    "triangle audit: {tris} triangles in {draws} draws ({batches} batches): {source}"
                );
            }
        }
    }
}
