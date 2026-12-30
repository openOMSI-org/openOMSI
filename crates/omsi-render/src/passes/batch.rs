//! What the depth prepass and the main pass draw, as batches over the frame's draw list
//! (see `Batch`), in the authored world phases and far to near for the blended draws.

use super::*;
use crate::pipelines::dry::{Look, Weather};
use crate::vehicle_dirt::DirtReach;

mod dashboard;
mod depth_plan;
mod order;

use depth_plan::{Depth, prepass_items};
use order::sort_blended_draws;

/// The batches of the camera's passes (the shadow casters' are planned apart, see
/// `plan_draws`).
pub(crate) struct DrawPlan {
    /// The frame’s per-draw entries, with the shadow casters appended last.
    pub list: Vec<u32>,
    pub main_batches: Vec<Batch>,
    /// the blended (and, drawn in model order, all) slots of the vehicle the camera is in
    pub cab_batches: Vec<Batch>,
    pub cab_bundle: Option<wgpu::RenderBundle>,
    pub sharp: dashboard::Sharp,
    pub prepass_batches: Vec<Batch>,
    pub prefill: Option<Vec<Batch>>,
    pub masked: MaskedPrefill,
    pub msaa_safe_batches: Vec<Batch>,
    pub presurface_batch_end: usize,
    /// the rain films on the panes, drawn over the finished picture (see `glass_on`)
    pub rain_batches: Vec<Batch>,
    /// opaque/alpha-tested and blended draws of the main pass
    pub main_draws: [usize; 2],
    pub has_presurface: bool,
    /// the terrain's paint laid into one albedo picture before the main pass (see `plan_ground`)
    pub ground: GroundPlan,
}

impl DrawPlan {
    pub(crate) fn prefill_batches(&self) -> &[Batch] {
        self.prefill.as_deref().unwrap_or(&self.prepass_batches)
    }

    /// Depth prefilling is shared by bundle planning and pass encoding so neither can
    /// omit the excavation prefix unless it will actually be drawn separately.
    pub(crate) fn msaa_prepass(&self, renderer: &Renderer, f: &FrameCtx) -> bool {
        let single = renderer.options.msaa <= 1;
        if renderer.prepass_msaa_pipelines.is_none()
            || !renderer.prefills(f)
            || (self.has_presurface && !f.enhanced)
            || !(f.with_overlays || f.xr_view)
            || (single && f.enhanced && !(self.has_presurface && renderer.single_prefill))
            || f.env.no_msaa_prepass
        {
            return false;
        }
        if self.has_presurface
            && !self
                .msaa_safe_batches
                .iter()
                .any(|b| single || b.pipe / 2 != PIPE_ALPHA_TEST)
        {
            return false;
        }
        // Excavation covers have already been drawn when prefilling begins.
        let remaining = if self.has_presurface {
            &self.main_batches[self.presurface_batch_end..]
        } else {
            &self.main_batches
        };
        !cfg!(target_vendor = "apple")
            || remaining.iter().chain(&self.cab_batches).any(|b| {
                matches!(
                    pipe_kind(b.pipe),
                    PIPE_ALPHA_TEST | PIPE_BLEND | PIPE_BLEND_NO_WRITE
                )
            })
    }

    pub(crate) fn presurface_prefill(&self, renderer: &Renderer, f: &FrameCtx) -> bool {
        self.has_presurface && self.msaa_prepass(renderer, f)
    }

    /// the rain films out of the main pass: they are drawn after copying the clean picture
    pub(crate) fn split_rain(&mut self, scene: &Scene, glass_on: bool) {
        if glass_on {
            let is_rain = |b: &Batch| {
                scene
                    .materials
                    .get(b.material as usize)
                    .is_some_and(|m| m.uniform.emissive[3] > 1.5)
            };
            self.presurface_batch_end = self.main_batches[..self.presurface_batch_end]
                .iter()
                .filter(|b| !is_rain(b))
                .count();
            let (mut rain, main): (Vec<_>, Vec<_>) = std::mem::take(&mut self.main_batches)
                .into_iter()
                .partition(is_rain);
            // Every picture takes the films of the vehicle the camera sits in as well (drawn
            // last, nearest): in the main pass they read the picture behind the glass of the
            // frame before - nothing at all in a single picture, and in the window a copy
            // holding their own drops and haze of that frame, which blurred into itself frame
            // after frame. (Kept there in the classic pictures, the windscreen's drops were
            // dark specks on the sky.)
            let (cab_rain, cab): (Vec<_>, Vec<_>) = std::mem::take(&mut self.cab_batches)
                .into_iter()
                .partition(|b| is_rain(b));
            rain.extend(cab_rain);
            self.rain_batches = rain;
            self.main_batches = main;
            self.cab_batches = cab;
        }
    }
}

pub(crate) fn warn_invalid_material(mesh: usize, slot: u32, mat_id: usize) {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        log::warn!(
            "render: mesh {mesh} slot {slot} has out-of-bounds material id {mat_id}; skipping slot"
        );
    }
}

// the depth prepass: opaque and alpha-tested, single-sampled
type MaskedPrefill = Option<(Vec<Batch>, Vec<Batch>)>;

/// The surfaces' covered ground pixels committed to depth, before the normal phase.
fn surface_depth_items(
    scene: &Scene,
    visible: &[(usize, f32, bool)],
    exclude_texture: Option<TextureId>,
    items: &mut Vec<DrawItem>,
) {
    for &(i, _, _) in visible {
        let inst = &scene.instances[i];
        for (ri, (_, _, slot)) in scene.meshes[inst.mesh].ranges.iter().enumerate() {
            let mat_id = inst.materials.get(*slot as usize).copied().unwrap_or(0);
            let Some(mat) = scene.materials.get(mat_id) else {
                warn_invalid_material(inst.mesh, *slot, mat_id);
                continue;
            };
            if !surface_depth_coverage(
                effective_render_phase(inst),
                mat.alpha,
                mat.transmap.is_some(),
                mat.no_z_check,
            ) || exclude_texture.is_some_and(|t| mat.uses_texture(t))
            {
                continue;
            }
            items.push(DrawItem {
                pipe: pipe_code(
                    PIPE_SURFACE_DEPTH,
                    false,
                    true,
                    culls_back_faces(scene, inst),
                    instance_depth_bias(inst, mat),
                ),
                mesh: inst.mesh as u32,
                range: ri as u32,
                material: mat_id as u32,
                look: mat.look,
                entry: inst.base + *slot,
            });
        }
    }
}

/// A phase's opaque and cut-out draws into `items`; the instances with blended slots
/// (or drawn in model order) into `blended`.
fn opaque_items(
    scene: &Scene,
    visible: &[(usize, f32, bool)],
    exclude_texture: Option<TextureId>,
    dirt: &DirtReach,
    look: Look,
    unlit: bool,
    items: &mut Vec<DrawItem>,
    blended: &mut Vec<usize>,
) {
    for &(i, z, _) in visible {
        let inst = &scene.instances[i];
        if inst.ordered {
            blended.push(i);
            continue;
        }
        let soiled = dirt.on(inst);
        let mut has_blend = false;
        let cull = culls_back_faces(scene, inst);
        let unlit = unlit_code(scene, inst, unlit);
        for (ri, (_, _, slot)) in scene.seen_ranges(inst, z).iter().enumerate() {
            let mat_id = inst.materials.get(*slot as usize).copied().unwrap_or(0);
            let Some(mat) = scene.materials.get(mat_id) else {
                warn_invalid_material(inst.mesh, *slot, mat_id);
                continue;
            };
            let kind = kind_of(mat.alpha);
            if kind == PIPE_BLEND || mat.no_z_check {
                has_blend = true;
                continue;
            }
            // a render target cannot be sampled while being drawn into (mirror glass, or a reflection map of it)
            if exclude_texture.is_some_and(|t| mat.uses_texture(t)) {
                continue;
            }
            let plain = plain_material(kind, mat, look);
            items.push(DrawItem {
                pipe: pipe_code(
                    kind,
                    plain,
                    dirt_draw(plain, soiled),
                    cull,
                    instance_depth_bias(inst, mat),
                ) | unlit,
                mesh: inst.mesh as u32,
                range: ri as u32,
                material: mat_id as u32,
                look: mat.look,
                entry: inst.base + *slot,
            });
        }
        if has_blend {
            blended.push(i);
        }
    }
}

/// `opaque_items` over blocks of a long phase on the pool, joined in order: the same lists.
fn opaque_items_parts(
    pool: Option<&rayon::ThreadPool>,
    scene: &Scene,
    visible: &[(usize, f32, bool)],
    exclude_texture: Option<TextureId>,
    dirt: &DirtReach,
    look: Look,
    unlit: bool,
    items: &mut Vec<DrawItem>,
    blended: &mut Vec<usize>,
) {
    let parts = match pool {
        Some(p) if visible.len() >= 4096 => (visible.len() / 1024).min(p.current_num_threads() * 2),
        _ => 1,
    };
    if parts <= 1 {
        return opaque_items(
            scene,
            visible,
            exclude_texture,
            dirt,
            look,
            unlit,
            items,
            blended,
        );
    }
    let chunk = visible.len().div_ceil(parts);
    for (i, b) in run_parts(pool, parts, |k| {
        let (mut i, mut b) = (Vec::new(), Vec::new());
        opaque_items(
            scene,
            &visible[(k * chunk).min(visible.len())..((k + 1) * chunk).min(visible.len())],
            exclude_texture,
            dirt,
            look,
            unlit,
            &mut i,
            &mut b,
        );
        (i, b)
    }) {
        items.extend(i);
        blended.extend(b);
    }
}

/// A phase's blended draws, in the order of `blended_order`, into `items`; the vehicle
/// the camera is in into `cab_items`.
fn blended_items(
    scene: &Scene,
    keyed: Vec<(u8, f32, usize)>,
    exclude_texture: Option<TextureId>,
    frost_on: bool,
    dirt: &DirtReach,
    look: Look,
    unlit: bool,
    dry_panes: &dyn Fn(&Instance, &Material) -> bool,
    items: &mut Vec<DrawItem>,
    cab_items: &mut Vec<DrawItem>,
) {
    for (rank, _, i) in keyed {
        let inst = &scene.instances[i];
        let cull = culls_back_faces(scene, inst);
        let soiled = dirt.on(inst);
        let unlit = unlit_code(scene, inst, unlit);
        let surface_no_write = world_surface_phase(inst.render_phase) && !inst.presurface;
        let target = if rank == 2 {
            &mut *cab_items
        } else {
            &mut *items
        };
        for (ri, (_, _, slot)) in scene.meshes[inst.mesh].ranges.iter().enumerate() {
            let mat_id = inst.materials.get(*slot as usize).copied().unwrap_or(0);
            let Some(mat) = scene.materials.get(mat_id) else {
                warn_invalid_material(inst.mesh, *slot, mat_id);
                continue;
            };
            if (mat.alpha != AlphaMode::Blend && !mat.no_z_check && !inst.ordered)
                || exclude_texture.is_some_and(|t| mat.uses_texture(t))
            {
                continue;
            }
            // A layer its script has faded out (`[alphascale]` at 0: the rain film
            // on a dry day, the dirt on a clean bus) shows nothing, as in the
            // original, whose blend takes it out whole; drawn anyway it ran the full
            // shading over the whole windscreen for nothing - a bus's cab view had
            // three or four such screen-sized layers.
            let keep_frost = frost_on && inst.ordered && mat.uniform.emissive[3] > 1.5;
            if !keep_frost
                && mat.alpha == AlphaMode::Blend
                && inst
                    .slot_alpha
                    .get(*slot as usize)
                    .is_some_and(|a| *a < 1.0 / 512.0)
            {
                continue;
            }
            // Ground blends use the C++ handler's no-write composition;
            // their opaque coverage is committed after OnSurface. Other
            // materials retain [matl_noZwrite] (glass, rain, dirt) semantics.
            // [matl_noZcheck] marks a decal that must win over the surface it lies
            // on (a bus's shadow blob, the digits on a counter): the original draws
            // it without a depth test right after that surface, in model order. With
            // everything opaque drawn first here, no test at all would put it over
            // the whole bus (the steering wheel in front of the counter, the body over
            // the shadow), so it is drawn with the surfaces' depth bias instead: on
            // top of its base, behind whatever really stands in front of it.
            let no_write = (mat.no_z_write && !mat.writes_depth) || mat.no_z_check;
            let kind = if mat.alpha != AlphaMode::Blend && !mat.no_z_check {
                // (a model drawn in order: its opaque and cut-out slots too)
                kind_of(mat.alpha)
            } else if no_write || surface_no_write {
                PIPE_BLEND_NO_WRITE
            } else {
                PIPE_BLEND
            };
            // Only tile painting gets the zero-coverage fast path. Other
            // no-write blends (splines, glass, decals) keep their shader.
            let kind = if kind == PIPE_BLEND_NO_WRITE
                && mat.alpha == AlphaMode::Blend
                && inst.ground_layer
                && !inst.presurface
                && mat.uniform.extra[0] > 0.5
                && mat.transmap.is_some_and(|(_, alpha)| alpha)
            {
                PIPE_TERRAIN_PAINT
            } else {
                kind
            };
            let plain = plain_material(kind, mat, look);
            let pipe = pipe_code(
                kind,
                plain,
                dirt_draw(plain, soiled),
                cull,
                instance_depth_bias(inst, mat),
            ) | unlit;
            let item = DrawItem {
                pipe: if dry_panes(inst, mat) {
                    dry_glass(pipe)
                } else {
                    pipe
                },
                mesh: inst.mesh as u32,
                range: ri as u32,
                material: mat_id as u32,
                look: mat.look,
                entry: inst.base + *slot,
            };
            target.push(item);
        }
    }
}

impl Renderer {
    /// The batches of the depth prepass and of the main pass, appended to the draw list.
    pub(crate) fn batch_draws(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        visible: &[(usize, f32, bool)],
        mut draw_list: Vec<u32>,
    ) -> DrawPlan {
        let list = &mut draw_list;
        list.reserve(visible.len() * 3);
        let (exclude_texture, prepass_on) = (f.exclude_texture, f.prepass_on || self.prefills(f));
        // Match the camera uniform's Vanilla flag, including fallback rendering.
        let look = Look::of(f.lighting, f.enhanced);
        // (the rain's drops on the bodies ride in the same pipelines as the dirt)
        let dirt = &DirtReach::new(&self.vehicle_dirt.list.borrow(), f.lighting.wetness > 0.0);
        let main_set = self.main_pass(f);
        // (only these sets have the panes' own shading, `simple_pane`)
        let own_panes = f.enhanced || matches!(main_set.weather, Weather::Dry | Weather::Rain);
        let panes_dry = match own_panes {
            true => panes_dry(f.lighting.wetness, f.lighting.condensation),
            false => [false; 2],
        };
        let own = f.lighting.inside.map(|v| v.0);
        let dry_panes = |inst: &Instance, mat: &Material| {
            panes_dry[(own != Some(inst.origin)) as usize]
                && if f.enhanced {
                    crate::lighting::debug_view() == 0.0 && clear_glass(&mat.uniform)
                } else {
                    simple_pane(&mat.uniform)
                }
        };
        let rain_free_set = main_set.rain_free;
        let unlit_set = !main_set.unlit.is_empty();
        let mut has_presurface = false;
        let mut by_phase: [Vec<(usize, f32, bool)>; RenderPhase::COUNT] =
            std::array::from_fn(|_| Vec::new());
        for &entry in visible {
            let inst = &scene.instances[entry.0];
            has_presurface |= inst.presurface;
            by_phase[effective_render_phase(inst) as usize].push(entry);
        }
        let deferred = has_presurface && f.enhanced;
        let pool = self.encoding_pool.as_deref();
        // Both depth and colour consume the same view's depth bands. Build them
        // only if a pass actually needs them, once even with parallel planning.
        let depth_bands = std::sync::OnceLock::new();
        let bands = || depth_bands.get_or_init(|| order::DepthBands::new(scene, visible));
        let inside = dashboard::Inside::of(self, scene, f, visible);
        let depth = Depth::of(self, f);
        let prepass_job = || {
            let visible = inside.as_ref().map_or(visible, |v| &v.prepass);
            prepass_items(pool, scene, visible, deferred, depth, bands())
        };
        // The main pass follows the authored world phases. Each phase keeps its
        // opaque/cutout draws followed by its blended draws, far to near. Transparent
        // ground layers never write depth while composing: an alpha-zero junction
        // texel otherwise blocks a later opaque grass spline and exposes the sky
        // wherever that spline's prepass already rejected the terrain underneath.
        let mut main_batches: Vec<Batch> = Vec::with_capacity(visible.len() * 2);
        let mut presurface_batch_end = 0;
        let mut terrain_blends = 0..0;
        // the blended (and, drawn in model order, all) slots of the vehicle the camera is in
        let cab_size = if own.is_some() { 256 } else { 0 };
        let mut cab_batches = Vec::with_capacity(cab_size);
        let mut sharp = dashboard::Sharp::default();
        let mut cab_items = Vec::with_capacity(cab_size);
        let mut main_draws = [0usize; 2];
        // Keep mesh/material order here: an excavation's floor is drawn before its
        // invisible cover writes depth. Sorting its blended cover after the terrain
        // leaves the terrain's colour in place even though the cover writes depth.
        // The prepass's batches are planned beside the main pass's on a worker - or by this
        // thread itself when it is done with the main pass first and no worker has taken
        // them up yet: it never waits for a job no one started (a worker the system had not
        // got round to held up the whole frame).
        let prepass_found = std::sync::Mutex::new(None);
        let prepass_taken = std::sync::atomic::AtomicBool::new(!prepass_on);
        let take_prepass = || {
            if !prepass_taken.swap(true, std::sync::atomic::Ordering::AcqRel) {
                let found = prepass_job();
                *prepass_found.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
            }
        };
        let blend_by_origin = self.blend_by_origin;
        let reorder_normal = f.with_overlays
            && (!prepass_on || (!f.enhanced && (self.options.msaa > 1 || f.puddles_wanted)));
        let compose = |phases: &[RenderPhase],
                       list: &mut Vec<u32>,
                       main_batches: &mut Vec<Batch>,
                       cab_items: &mut Vec<DrawItem>,
                       main_draws: &mut [usize; 2]| {
            let mut items = Vec::new();
            let mut presurface = 0;
            let mut terrain = 0..0;
            // OMSI draws each authored world phase as its own opaque/cutout pass followed
            // by that phase's blended draws. Keeping the phase boundary here lets later
            // surface markings compose over spline blends without changing the depth test.
            // The blended draws of the scenery that comes after the map's own objects
            // (`[rendertype]` 3 and 4) are sorted with the normal phase's, far to near,
            // after the opaque draws of all three: a vehicle's panes write depth (unless
            // its model says `[matl_noZwrite]`), so a bus shelter of `[rendertype] 4`
            // drawn after the bus failed the depth test behind its windows - and with the
            // depth prefilled, the houses behind the shelter were already gone, so the
            // windows showed the sky's colour in its shape, white (Aachen, Grundorf: #2852).
            let late_blend =
                |p: RenderPhase| matches!(p, RenderPhase::Normal | RenderPhase::AfterNormal);
            let mut late_blended: Vec<usize> = Vec::new();
            let mut blended: Vec<usize> = Vec::new();
            for &phase in phases {
                if phase == RenderPhase::Terrain {
                    presurface = main_batches.len();
                }
                // Finish surface composition before committing the fully covered ground
                // pixels to depth. Doing this in the global prepass (or while blending
                // each spline) would reject authored road overlaps and on-surface rails.
                // Later scenery must still be occluded by the solid part of the road:
                // otherwise cutout bushes below a bridge repaint its asphalt.
                if phase == RenderPhase::BeforeNormal {
                    items.clear();
                    for v in &by_phase[..RenderPhase::BeforeNormal as usize] {
                        surface_depth_items(scene, v, exclude_texture, &mut items);
                    }
                    batch_items(scene, &mut items, true, list, main_batches);
                }
                let visible = &by_phase[phase as usize];
                let opaque_from = main_batches.len();
                blended.clear();
                items.clear();
                opaque_items_parts(
                    pool,
                    scene,
                    visible,
                    exclude_texture,
                    dirt,
                    look,
                    unlit_set,
                    &mut items,
                    &mut blended,
                );
                inside.iter().for_each(|v| v.leave_out(f, &mut items));
                main_draws[0] += items.len();
                if rain_free_set {
                    rain_free(&mut items, scene);
                }
                batch_items(scene, &mut items, true, list, main_batches);
                if phase == RenderPhase::Normal && reorder_normal {
                    bands().reorder(list, &mut main_batches[opaque_from..], false);
                }
                let blends_from = main_batches.len();
                if late_blend(phase) {
                    late_blended.append(&mut blended);
                    continue;
                }
                if phase == RenderPhase::AfterVehicles {
                    late_blended.append(&mut blended);
                    std::mem::swap(&mut blended, &mut late_blended);
                }
                let phases: &[RenderPhase] = if phase == RenderPhase::AfterVehicles {
                    &[
                        RenderPhase::Normal,
                        RenderPhase::AfterNormal,
                        RenderPhase::AfterVehicles,
                    ]
                } else {
                    std::slice::from_ref(&phase)
                };
                let holders = phases.iter().flat_map(|p| &by_phase[*p as usize]);
                let keyed = Self::blended_order(blend_by_origin, scene, f, holders, &blended);
                items.clear();
                blended_items(
                    scene,
                    keyed,
                    exclude_texture,
                    f.with_overlays && f.lighting.glass_frost > 0.001,
                    dirt,
                    look,
                    unlit_set,
                    &dry_panes,
                    &mut items,
                    cab_items,
                );
                main_draws[1] += items.len();
                batch_items(scene, &mut items, false, list, main_batches);
                if phase == RenderPhase::Terrain {
                    terrain = blends_from..main_batches.len();
                }
            }
            (presurface, terrain)
        };
        // Ground composition and its final depth write are independent of
        // scenery and vehicles. Keep the last three phases together so their
        // glass is sorted once, even when the groups are prepared in parallel.
        let (ground, objects) = RenderPhase::DRAW_ORDER.split_at(RenderPhase::Normal as usize);
        let normal = by_phase[RenderPhase::Normal as usize].len();
        let ahead = normal >= 768
            && visible.len() - normal >= 256
            && pool.is_some_and(|p| p.current_num_threads() >= 3);
        let prepared = std::sync::OnceLock::new();
        let prepare_objects = || {
            prepared.get_or_init(|| {
                let mut run = order::ObjectRun::new(normal, cab_size);
                compose(
                    objects,
                    &mut run.entries,
                    &mut run.batches,
                    &mut run.cab,
                    &mut run.count,
                );
                run
            })
        };
        in_scope(pool, |scope| {
            if ahead {
                let prepare = &prepare_objects;
                scope.spawn(move |_| {
                    prepare();
                });
            }
            if prepass_on {
                let take = &take_prepass;
                scope.spawn(move |_| take());
            }
            let phases = if ahead {
                ground
            } else {
                &RenderPhase::DRAW_ORDER
            };
            (presurface_batch_end, terrain_blends) = compose(
                phases,
                list,
                &mut main_batches,
                &mut cab_items,
                &mut main_draws,
            );
            if ahead {
                prepare_objects().append(list, &mut main_batches, &mut cab_items, &mut main_draws);
            }
            // Omsi.exe draws the vehicle the camera sits in last of all, with the view mask
            // of its inside (0x6f1520 -> 0x6f0430), after every phase of the map, the other
            // vehicles, the particles and the lamps' flares (0x6f0400/0x6f0418): its glass,
            // whose depth is written unless the model says `[matl_noZwrite]`, then lies over
            // all of that. Its items wait here and are drawn after the coronas and the smoke
            // (see `cab_batches` in the main pass).
            main_draws[1] += cab_items.len();
            if let Some(v) = &inside {
                sharp = v.batches(scene, f, (dirt, look, unlit_set), list, &mut cab_items);
            }
            // Isolate the cab from small changes to the number of world draws.
            if !cab_items.is_empty() && !f.env.no_bundles {
                list.resize(list.len().next_multiple_of(BUNDLE_ALIGN), 0);
            }
            batch_items(scene, &mut cab_items, false, list, &mut cab_batches);
            take_prepass();
        });
        let (prepass_batches, prefill, msaa_safe_batches, masked) = depth_plan::append_prepass(
            list,
            prepass_found
                .into_inner()
                .unwrap_or_else(|e| e.into_inner()),
        );
        if let Some(skip) = f.env.skip_pipe {
            presurface_batch_end = order::filter_pipelines(
                skip,
                &mut main_batches,
                &mut cab_batches,
                presurface_batch_end,
            );
        }
        if f.env.debug_draws {
            log::info!(
                "  main pass: {} opaque/alpha-tested and {} blended draws in {} batches; prepass {} batches; draw list {} entries",
                main_draws[0],
                main_draws[1],
                main_batches.len(),
                prepass_batches.len(),
                list.len()
            );
        }
        // (the terrain's paint into one picture: not with an excavation, nor with draws left out
        // by a debug switch, which would move the places `terrain_blends` keeps)
        let ground = if has_presurface || f.env.skip_pipe.is_some() {
            GroundPlan::default()
        } else {
            self.plan_ground(scene, f, &mut main_batches, terrain_blends)
        };
        DrawPlan {
            list: draw_list,
            main_batches,
            cab_batches,
            cab_bundle: None,
            sharp,
            prepass_batches,
            prefill,
            masked,
            msaa_safe_batches,
            presurface_batch_end,
            rain_batches: Vec::new(),
            main_draws,
            has_presurface,
            ground,
        }
    }

    /// The order a phase's blended draws are drawn in: (rank, distance, instance), far
    /// to near within a rank.
    fn blended_order<'a>(
        blend_by_origin: bool,
        scene: &Scene,
        f: &FrameCtx,
        visible: impl Iterator<Item = &'a (usize, f32, bool)>,
        blended: &[usize],
    ) -> Vec<(u8, f32, usize)> {
        if blended.is_empty() {
            return Vec::new();
        }
        let (camera, lighting, ro, cam_rel) = (f.camera, f.lighting, f.ro, f.cam_rel);
        // Objects are sorted by their nearest blended mesh, then by model.cfg mesh order.
        // An object the camera is inside of (the bus seen from the driver's
        // seat) comes after everything outside it, and the player's own vehicle
        // last of all. By its origin alone the bus - whose origin is 4.6 m
        // behind the driver's eye on the NL202 - sorted as farther away than a
        // car right beside the driver's window, so the car was drawn after the
        // bus's window layers (rain film, dirt, door glass), which write depth:
        // its blended body failed the depth test and only the opaque wheels
        // were left, dark behind the tinted glass, exactly while the car was
        // half out of the picture.
        let mut holders: Vec<DVec3> = Vec::new();
        if !blend_by_origin {
            for &(i, _, inside) in visible {
                let inst = &scene.instances[i];
                if inside && !inst.surface && !holders.contains(&inst.origin) {
                    holders.push(inst.origin);
                }
            }
        }
        let player = lighting
            .inside
            .filter(|v| point_in_vehicle_box(camera.position, v))
            .map(|v| v.0);
        // An object's *nearest* blended mesh to the camera, not the single point its
        // meshes all share (`inst.origin`): a long vehicle's own origin can sit well
        // behind (or ahead of) its nearest window, so ranking the whole object by that
        // one point against a much smaller nearby object - a car passing level with the
        // middle of a stopped bus - picked the wrong order even outside the "camera is
        // inside" case above (the bus's origin, metres behind the window nearest the
        // car, sorted as farther away than the car itself, so the car was drawn last and
        // painted over the window instead of being hidden behind the body between the
        // windows). Every blended mesh of the object is a candidate; the closest one's
        // distance, less its own bounding radius, stands for the whole object.
        //
        // Only mutually blended draws change composition order here. Opaque depth
        // remains authoritative; the EN92/O530 silhouette A/B was pixel-identical.
        let near_by_origin = if blend_by_origin {
            Default::default()
        } else {
            nearest_by_origin(blended.iter().filter_map(|&i| {
                let inst = &scene.instances[i];
                if inst.surface {
                    return None;
                }
                let (c, r) = Self::bounding_sphere(scene, inst);
                Some((inst.origin, (c - cam_rel).length() - r))
            }))
        };
        let mut keyed: Vec<(u8, f32, usize)> = blended
            .iter()
            .map(|&i| {
                let inst = &scene.instances[i];
                // Surfaces are ground and go by distance alone: a tile's painted ground
                // shares its origin with the terrain the camera is always inside of, and
                // ranked with it, it was drawn after everything blended near it - over the
                // shadow blobs of the buses standing on it. A blob belongs to the ground
                // under its vehicle too, drawn before the vehicle's glass.
                let rank = if blend_by_origin || inst.surface {
                    0
                } else if player == Some(inst.origin) {
                    2
                } else if holders.contains(&inst.origin) {
                    1
                } else {
                    0
                };
                // A vehicle's shadow blob goes after all the ground: it writes no depth, so
                // every road piece nearer than its origin, drawn after it by distance,
                // painted the road back over it (OMSI draws it over the road it lies on).
                let dist = if inst.blob {
                    -1.0
                } else if let Some(sort_origin) = inst.blend_sort_origin {
                    // Spline surfaces use the C++ handler's placement-origin distance
                    // in the horizontal plane (Rust's world axes are x/y horizontal,
                    // z vertical).
                    horizontal_sort_distance(sort_origin, ro, cam_rel)
                } else if blend_by_origin || inst.surface {
                    ((inst.origin - ro).as_vec3() - cam_rel).length()
                } else {
                    near_by_origin
                        .get(&origin_key(inst.origin))
                        .copied()
                        .unwrap_or(0.0)
                };
                (rank, dist, i)
            })
            .collect();
        order::panes_before_vehicles(scene, cam_rel, blend_by_origin, &mut keyed);
        // (a total order even where a distance is NaN - an instance at a NaN position:
        // partial_cmp's "equal" for it broke the sort's order, and since Rust 1.81 the
        // sort panics on that, which ended the game)
        // AI meshes reuse slots from separate pools by material-slot count. Their ids
        // can put display glass between two text rows; keep the model's creation order.
        sort_blended_draws(&mut keyed, |i| scene.instances[i].draw_order);
        keyed
    }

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

    /// The main pass's batches recorded as render bundles on several threads (none with
    /// OMSI_NO_BUNDLES).
    pub(crate) fn record_main_bundles(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        plan: &mut DrawPlan,
    ) -> Vec<wgpu::RenderBundle> {
        // OMSI_NO_BUNDLES=1 records the main pass directly, for comparison. (Splitting the
        // pass in two to finish the halves side by side was tried as well: the second half
        // has to load the first one's targets back into the GPU's tile memory, which cost
        // more GPU time than it saved on the CPU.)
        if !f.env.no_bundles {
            let pp = self.main_pass(f);
            let format = if f.masked_frame {
                HDR_FORMAT
            } else {
                self.format
            };
            let batches = if plan.presurface_prefill(self, f) {
                &plan.main_batches[plan.presurface_batch_end..]
            } else {
                &plan.main_batches
            };
            let camera = scene.camera_bind_group.as_ref().expect("camera bind group");
            // The window's bundles of the last frame are drawn again where this frame's
            // batches are the same and name the same buffers and bind groups: a bundle holds
            // only which draws to make, and what the draws read (the instances' places, the
            // draw list) is in buffers written every frame. A view standing still - the bus
            // at a stop - recorded the same thousand draws anew every frame. This goes by
            // part (see `BUNDLE_ALIGN`): only those with a changed draw are recorded again.
            // The mirrors' the same, each its own (by its picture's texture): two or three
            // mirror pictures a frame recorded some 1.5 ms of bundles each.
            let kept = f.with_overlays && f.projection.is_none() && !f.second_eye;
            let mirror = (!f.with_overlays && !f.second_eye)
                .then_some(f.exclude_texture)
                .flatten();
            let mode = (
                f.enhanced,
                f.reflection_frame,
                format,
                self.options.msaa,
                rt_gbuf() && !f.eye_color,
                pp.weather,
            );
            let chunks = bundle_chunks(scene, batches);
            let mut mirrors = self.history.mirror_bundles.borrow_mut();
            let last = if kept {
                self.history.main_bundles.borrow_mut().take()
            } else {
                mirror
                    .and_then(|t| mirrors.iter().position(|m| m.0 == t))
                    .map(|k| mirrors.remove(k).1)
            };
            let (mut last, old_cab) = last
                .filter(|c| c.mode == mode && c.camera == *camera)
                .map(|c| (c.parts, c.cab))
                .unwrap_or_default();
            // The cab has to play after smoke and flares. Record it with the
            // other chunks, but keep it out of the world's split points.
            let cab = plan.cab_batches.as_slice();
            let mut cab_part =
                old_cab.filter(|p| p.batches == cab && same_resources(scene, cab, &p.resources));
            let record_cab = (kept || mirror.is_some()) && !cab.is_empty() && cab_part.is_none();
            let mut parts: Vec<Option<BundlePart>> = chunks
                .iter()
                .map(|chunk| {
                    let same = |p: &BundlePart| {
                        p.batches == **chunk && same_resources(scene, chunk, &p.resources)
                    };
                    last.iter().position(same).map(|k| last.remove(k))
                })
                .collect();
            let anew: Vec<usize> = (0..parts.len()).filter(|&k| parts[k].is_none()).collect();
            if f.with_overlays {
                self.history
                    .bundle_stats
                    .set((anew.len(), parts.len() - anew.len()));
            }
            let mut pending = anew.iter().map(|&k| chunks[k]).collect::<Vec<_>>();
            if record_cab {
                pending.push(cab);
            }
            let mut recorded = record_bundles(
                &self.device,
                self.encoding_pool.as_deref(),
                scene,
                &pending,
                pp,
                camera,
                format,
                self.options.msaa,
                rt_gbuf() && !f.eye_color,
            );
            if !kept && mirror.is_none() {
                return recorded.into_iter().flatten().collect();
            }
            if record_cab {
                cab_part = recorded
                    .pop()
                    .flatten()
                    .map(|bundle| BundlePart::new(scene, cab, bundle));
            }
            plan.cab_bundle = cab_part.as_ref().map(|p| p.bundle.clone());
            for (&k, bundle) in anew.iter().zip(recorded) {
                let chunk = chunks[k];
                parts[k] = bundle.map(|b| BundlePart::new(scene, chunk, b));
            }
            let bundles = parts.iter().flatten().map(|p| p.bundle.clone()).collect();
            // (not when a part could not be recorded: it would be left out frame after frame;
            // and a mirror's or an eye's picture leaves the window's alone - it cleared them,
            // so with the mirrors on the window never kept a bundle)
            if let Some(parts) = parts.into_iter().collect() {
                let made = MainBundles {
                    mode,
                    camera: camera.clone(),
                    cab: cab_part,
                    parts,
                };
                if let Some(t) = mirror {
                    // (a few: a bus has some mirrors, and a texture of one gone stays no longer
                    // than it takes the others to come round)
                    if mirrors.len() >= 8 {
                        mirrors.remove(0);
                    }
                    mirrors.push((t, made));
                } else {
                    *self.history.main_bundles.borrow_mut() = Some(made);
                }
            }
            bundles
        } else {
            Vec::new()
        }
    }
}

/// The window's main-pass bundles as last recorded and what they were recorded from.
pub(crate) struct MainBundles {
    mode: (bool, bool, wgpu::TextureFormat, u32, bool, Weather),
    camera: wgpu::BindGroup,
    parts: Vec<BundlePart>,
    cab: Option<BundlePart>,
}

impl MainBundles {
    pub(super) fn split_points(&self, cuts: &mut [usize], bundles: usize, cab: usize) {
        if self.parts.len() != bundles {
            return;
        }
        let cab = self.cab.as_ref().map_or(cab, |b| b.weight);
        order::balance(cuts, bundles, cab, |k| self.parts[k].weight);
    }
}

/// A bundle with the batches it was recorded from and what they bound.
struct BundlePart {
    batches: Vec<Batch>,
    resources: Vec<BatchResources>,
    bundle: wgpu::RenderBundle,
    weight: usize,
}

impl BundlePart {
    fn new(scene: &Scene, batches: &[Batch], bundle: wgpu::RenderBundle) -> Self {
        // Replaying a bind group involves the textures and samplers too.
        // Count these changes only when the bundle itself is recorded.
        let (pipes, binds) = state_changes(&[batches]);
        Self {
            batches: batches.to_vec(),
            resources: batch_resources(scene, batches),
            bundle,
            weight: batches.len() + 4 * (binds + pipes),
        }
    }
}

#[cfg(test)]
impl MainBundles {
    pub(crate) fn has_cab(&self) -> bool {
        self.cab.is_some()
    }

    pub(crate) fn weather(&self) -> Weather {
        self.mode.5
    }

    pub(crate) fn unlit(&self) -> [bool; 2] {
        let batches = self.parts.iter().flat_map(|p| &p.batches);
        batches.fold([false; 2], |mut seen, b| {
            seen[(b.pipe & PIPE_UNLIT != 0) as usize] = true;
            seen
        })
    }

    pub(crate) fn rain_free(&self) -> bool {
        let mut batches = self.parts.iter().flat_map(|p| &p.batches);
        batches.any(|b| rain_free_slot(b.pipe))
    }
}

/// What a recorded batch binds: its mesh's buffers and place in them, and its material's
/// bind group (a mesh or material slot can be given to another since).
#[derive(PartialEq)]
struct BatchResources(wgpu::Buffer, wgpu::Buffer, i32, u32, wgpu::BindGroup);

fn batch_resource<'s>(
    scene: &'s Scene,
    b: &Batch,
) -> (
    &'s wgpu::Buffer,
    &'s wgpu::Buffer,
    i32,
    u32,
    &'s wgpu::BindGroup,
) {
    let m = &scene.meshes[b.mesh as usize];
    let bg = &scene.materials[b.material as usize].bind_group;
    (
        &m.vertex_buf,
        &m.index_buf,
        m.base_vertex,
        m.first_index,
        bg,
    )
}

fn batch_resources(scene: &Scene, batches: &[Batch]) -> Vec<BatchResources> {
    batches
        .iter()
        .map(|b| {
            let (v, i, base, first, bg) = batch_resource(scene, b);
            BatchResources(v.clone(), i.clone(), base, first, bg.clone())
        })
        .collect()
}

fn same_resources(scene: &Scene, batches: &[Batch], kept: &[BatchResources]) -> bool {
    batches.len() == kept.len()
        && batches.iter().zip(kept).all(|(b, k)| {
            let (v, i, base, first, bg) = batch_resource(scene, b);
            *v == k.0 && *i == k.1 && base == k.2 && first == k.3 && *bg == k.4
        })
}

#[cfg(test)]
mod tests {
    use super::{DirtReach, depth_plan::ALL, prepass_items, sort_blended_draws};
    use crate::{AlphaMode, MeshData, RenderOptions, Renderer};
    use glam::{DVec3, Mat4, Vec3};

    #[test]
    fn state_changes_count_what_the_encoder_sets() {
        use crate::frame_plan::{Batch, state_changes, state_changes_by_material};
        let b = |pipe: u8, material: u32| Batch {
            pipe,
            mesh: 0,
            first: 0,
            count: 3,
            material,
            instances: 0..1,
        };
        // opaque culled (pipe 2) and not culled (pipe 0) of two looks, then a blended one
        let batches = [b(0, 1), b(0, 2), b(2, 1), b(2, 2), b(16, 1)];
        assert_eq!(state_changes(&[&batches]), (3, 5));
        // two parts: each sets its own state
        assert_eq!(state_changes(&[&batches[..3], &batches[3..]]), (4, 5));
        // by material: 1 1 2 2 then blended 1 - fewer binds, more pipeline switches
        assert_eq!(state_changes_by_material(&batches), (5, 3));
    }

    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn invalid_material_id_in_instance_does_not_panic() {
        let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let renderer = pollster::block_on(Renderer::new_with(
            &adapter,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                shadow_size: 1024,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        let mut scene = renderer.new_scene();
        let data = MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            ..Default::default()
        };
        let mesh = renderer.add_mesh(&mut scene, &data);
        let inst = renderer.add_instance(
            &mut scene,
            mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![1_144_318_424],
        );
        let mut items = Vec::new();
        let mut blended = Vec::new();
        super::opaque_items(
            &scene,
            &[(inst, 10.0, false)],
            None,
            &DirtReach::new(&[], false),
            crate::pipelines::dry::Look::Plain,
            false,
            &mut items,
            &mut blended,
        );
        assert!(items.is_empty());
    }

    #[test]
    fn recycled_display_layers_keep_model_order_after_distance_and_camera_rank() {
        // Glass (three material slots) reused id 1; the text rows (one slot each)
        // reused ids 0 and 2. Slot order would tint only the upper row.
        let order = [11, 10, 12, 13, 14];
        let mut draws = vec![
            (0, 5.0, 2),
            (2, 20.0, 4),
            (0, 5.0, 0),
            (0, 9.0, 3),
            (0, 5.0, 1),
        ];
        sort_blended_draws(&mut draws, |i| order[i]);
        assert_eq!(
            draws.iter().map(|d| d.2).collect::<Vec<_>>(),
            vec![3, 1, 0, 2, 4]
        );
    }

    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn recycled_instances_sort_by_new_model_creation_order() {
        let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let renderer = pollster::block_on(Renderer::new_with(
            &adapter,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                shadow_size: 1024,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        let mut scene = renderer.new_scene();
        let material = renderer.add_material(&mut scene, None, AlphaMode::Blend, [1.0; 4], true);
        let data = MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            ..Default::default()
        };
        let text = renderer.add_mesh(&mut scene, &data);
        let glass = renderer.add_mesh(
            &mut scene,
            &MeshData {
                ranges: vec![(0, 3, 0), (0, 3, 1), (0, 3, 2)],
                ..data
            },
        );
        let upper = renderer.add_instance(
            &mut scene,
            text,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
        let pane = renderer.add_instance(
            &mut scene,
            glass,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material; 3],
        );
        let lower = renderer.add_instance(
            &mut scene,
            text,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![material],
        );
        // A new bus creates its glass first, then its two rows, in different slot pools.
        for (mesh, slots, into) in [(glass, 3, pane), (text, 1, upper), (text, 1, lower)] {
            renderer.remove_instance(&mut scene, into);
            let new = renderer.add_instance(
                &mut scene,
                mesh,
                DVec3::ZERO,
                Mat4::IDENTITY,
                vec![material; slots],
            );
            assert_eq!(renderer.recycle_instance(&mut scene, new, into), into);
        }
        let mut draws = vec![(0, 5.0, upper), (0, 5.0, pane), (0, 5.0, lower)];
        sort_blended_draws(&mut draws, |i| scene.instances[i].draw_order);
        assert_eq!(
            draws.iter().map(|d| d.2).collect::<Vec<_>>(),
            vec![pane, upper, lower]
        );
    }

    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn a_part_after_a_depth_writing_pane_goes_to_the_masked_prefill() {
        let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let renderer = pollster::block_on(Renderer::new_with(
            &adapter,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 4,
                shadow_size: 1024,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        let mut scene = renderer.new_scene();
        let pane = renderer.add_material(&mut scene, None, AlphaMode::Blend, [1.0; 4], true);
        let body = renderer.add_material(&mut scene, None, AlphaMode::Opaque, [1.0; 4], true);
        let data = MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            ..Default::default()
        };
        let mesh = renderer.add_mesh(&mut scene, &data);
        let [first, later] = [pane, body]
            .map(|m| renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![m]));
        let visible = [(first, 1.0, false), (later, 1.0, false)];
        let bands = super::order::DepthBands::new(&scene, &visible);
        let (_, _, _, _, masked) = prepass_items(None, &scene, &visible, false, ALL, &bands);
        assert!(masked.is_none());
        for i in [first, later] {
            renderer.set_ordered(&mut scene, i, true);
        }
        let bands = super::order::DepthBands::new(&scene, &visible);
        let (_, all, prefill, _, masked) =
            prepass_items(None, &scene, &visible, false, ALL, &bands);
        let (panes, cut) = masked.expect("masked prefill");
        assert_eq!(
            (all.len(), prefill.map(|p| p.len()), panes.len(), cut.len()),
            (1, Some(0), 1, 1)
        );
    }

    /// A blended body can lose to a pane drawn before it: its depth, laid beneath an excavation's
    /// view, left a hole of the sky's colour in a window (Thüringer Wald's pool).
    #[test]
    fn a_blended_body_lays_no_depth_beside_an_excavation() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions::default(),
        ))
        .expect("noop renderer");
        let mut scene = renderer.new_scene();
        let wall = renderer.add_material(&mut scene, None, AlphaMode::Opaque, [1.0; 4], true);
        let framed = renderer.add_material(&mut scene, None, AlphaMode::Blend, [1.0; 4], true);
        scene.materials[framed].transmap = Some((0, false));
        let data = MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            ..Default::default()
        };
        let mesh = renderer.add_mesh(&mut scene, &data);
        let [a, b] = [wall, framed]
            .map(|m| renderer.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![m]));
        let visible = [(a, 1.0, false), (b, 1.0, false)];
        let bands = super::order::DepthBands::new(&scene, &visible);
        let (_, all, _, safe, _) = prepass_items(None, &scene, &visible, true, ALL, &bands);
        assert_eq!((all.len(), safe.len()), (2, 1));
    }

    /// The lists planned on the pool are the ones planned in a row: blocks joined in order.
    #[test]
    #[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
    fn draw_lists_on_the_pool_are_the_same() {
        let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let renderer = pollster::block_on(Renderer::new_with(
            &adapter,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                shadow_size: 1024,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        let mut scene = renderer.new_scene();
        let materials = [AlphaMode::Opaque, AlphaMode::Test, AlphaMode::Blend]
            .map(|a| renderer.add_material(&mut scene, None, a, [1.0; 4], true));
        let data = MeshData {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0), (0, 3, 1)],
            ..Default::default()
        };
        let meshes: Vec<_> = (0..7)
            .map(|_| renderer.add_mesh(&mut scene, &data))
            .collect();
        let visible: Vec<(usize, f32, bool)> = (0..5000)
            .map(|k| {
                let m = vec![materials[k % 3], materials[(k / 3) % 3]];
                (
                    renderer.add_instance(
                        &mut scene,
                        meshes[k % 7],
                        DVec3::new(k as f64, 0.0, 0.0),
                        Mat4::IDENTITY,
                        m,
                    ),
                    k as f32,
                    false,
                )
            })
            .collect();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        let key = |d: &super::DrawItem| (d.pipe, d.mesh, d.range, d.material, d.look, d.entry);
        let (mut a, mut ab, mut b, mut bb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        super::opaque_items(
            &scene,
            &visible,
            None,
            &DirtReach::new(&[], false),
            crate::pipelines::dry::Look::Plain,
            false,
            &mut a,
            &mut ab,
        );
        super::opaque_items_parts(
            Some(&pool),
            &scene,
            &visible,
            None,
            &DirtReach::new(&[], false),
            crate::pipelines::dry::Look::Plain,
            false,
            &mut b,
            &mut bb,
        );
        assert_eq!(
            (a.iter().map(key).collect::<Vec<_>>(), ab),
            (b.iter().map(key).collect::<Vec<_>>(), bb)
        );
        let bands = super::order::DepthBands::new(&scene, &visible);
        assert!(
            prepass_items(None, &scene, &visible, true, ALL, &bands)
                == prepass_items(Some(&pool), &scene, &visible, true, ALL, &bands)
        );
    }
}
