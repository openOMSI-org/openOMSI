//! The sun's shadow cascades of a frame: which are redrawn (and with which light
//! matrices), and what each of them draws.

use super::shadow::{
    LampSigs, cabin_place, lamp_item_hash_cabin, lamp_item_hash_world, world_place_words,
};
use super::shadow_sweep::{Seen, SunSweep};
use super::*;

/// Solid casters are left out of the near and close maps when the window traces its own
/// shadows instead. Mirror frames read the maps rather than tracing, so keep those casters
/// in the maps whenever the mirrors are set to show shadows.
fn traced_away_from_maps(rt_frame: bool, moon_shadows: bool, mirror_shadow_maps: bool) -> bool {
    rt_frame && !moon_shadows && !mirror_shadow_maps
}

fn precipitation_roof_needed(raining: bool, snowing: bool) -> bool {
    raining || snowing
}

/// The shadow cascades of a frame (see `Renderer::plan_shadow_cache`).
pub(crate) struct ShadowPlan {
    pub moon_shadows: bool,
    /// Towards the sun, or the moon.
    pub sun: Vec3,
    pub shadows: bool,
    pub draw_shadows: bool,
    pub redraw_near: bool,
    pub redraw_far: bool,
    pub light_view_proj: Mat4,
    pub light_view_proj_far: Mat4,
    pub light_view_proj_close: Mat4,
    /// What the near and the close cascade are drawn for (None: all round the camera).
    pub near_sweep: Option<SunSweep>,
    pub close_sweep: Option<SunSweep>,
    /// The precipitation's roof map this frame (`passes::precip_map`): the window's own
    /// frame while it rains or snows.
    pub precip: Option<RoofMap>,
}

/// The light matrix of a cascade: an orthographic box `range` metres either side of the
/// camera, looking along `sun`, drawn into a map of `texels` a side. The box is a fixed size
/// whatever the view (no shimmer from a box that grows and shrinks as the camera turns), and
/// its centre moves in whole texels of its own map, so that a still caster stays on the same
/// texels while the camera moves. (The close cascade's map is smaller than the shadow setting
/// above 2048, `SHADOW_CLOSE_MAX`: snapped to the setting's texels, it had moved by half or a
/// quarter of its own texel, and every shadow edge round the bus trembled as the camera moved.)
/// The smallest caster of the far cascade for the `distant_shadows` option (#3053).
fn far_min_radius(distant_shadows: u8) -> f32 {
    crate::SHADOW_FAR_MIN_RADIUS[usize::from(distant_shadows.min(2))]
}

/// The shadow maps hold the sun until it has turned by `SUN_STEP` radians or a shadow's tip has
/// moved by `TIP_STEP` metres per metre of height: followed every frame, leaf shadows shimmered.
const SUN_STEP: f32 = 0.000_9;
const TIP_STEP: f32 = 0.002;

fn stepped_sun(held: Vec3, sun: Vec3) -> Vec3 {
    let tip = |s: Vec3| s.truncate() / s.z;
    let near = held.z > 0.0
        && sun.z > 0.0
        && (held - sun).length() < SUN_STEP
        && (tip(held) - tip(sun)).length() < TIP_STEP;
    if near { held } else { sun }
}

/// [`stepped_sun`] of the sun held in `held`. A picture without shadows leaves it alone: by
/// moonlight a plain mirror sees only the sun under the horizon.
fn follow_sun(held: &std::cell::Cell<Vec3>, sun: Vec3, casts: bool) -> Vec3 {
    let sun = stepped_sun(held.get(), sun);
    if casts {
        held.set(sun);
    }
    sun
}

/// The near cascade is looked up no nearer to the camera than this (`shadow_close`).
const SHADOW_NEAR_FROM: f32 = SHADOW_RANGE_CLOSE * 0.6;

/// How far (m) beside the point it shades a map may be read.
fn lookup_reach(range: f32, texels: u32) -> f32 {
    0.3 + 10.0 * range * 2.0 / texels.max(1) as f32
}

pub(crate) fn cascade_matrix(sun: Vec3, cam_rel: Vec3, range: f32, texels: u32) -> Mat4 {
    let texel = range * 2.0 / texels.max(1) as f32;
    let up = if sun.z.abs() > 0.95 { Vec3::Y } else { Vec3::Z };
    let view0 = Mat4::look_at_rh(sun * 900.0, Vec3::ZERO, up);
    let ls = view0.transform_point3(cam_rel);
    let snapped = glam::Vec2::new(
        (ls.x / texel).round() * texel,
        (ls.y / texel).round() * texel,
    );
    // (the snapped centre as a translation in light space, the eye 900 m from it towards the
    // sun: built as a new look-at instead, its dot products with a 900 m eye rounded the
    // offset off the texel grid)
    let view = Mat4::from_translation(Vec3::new(-snapped.x, -snapped.y, -900.0 - ls.z)) * view0;
    let proj = Mat4::orthographic_rh(-range, range, -range, range, 1.0, 2200.0);
    proj * view
}

/// A window frame's place in the cycle of the shadow cascades' redraws (the frames counted
/// in `ShadowRes::shadow_near_cache`): the near cascade on even frames, the far one on
/// every other odd frame, so that every frame draws one of them at most - with the sky
/// cube's slice a frame (`SkySched`), the periodic passes spread evenly instead of piling
/// up on one frame of four.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShadowPhase(pub u32);

impl ShadowPhase {
    pub(crate) fn near_due(self) -> bool {
        self.0 % 2 == 0
    }
    pub(crate) fn far_due(self) -> bool {
        self.0 % 4 == 1
    }
}

/// An opaque sun shadow reads the instance's transform, visibility and surface flag.
/// All three are shared across its slots. The shader needs neither the colour material
/// nor the slot's UV shift, so adjoining triangles can share a single draw.
#[derive(Clone, Copy)]
struct SolidCaster {
    mesh: u32,
    first: u32,
    count: u32,
    entry: u32,
}

impl SolidCaster {
    fn append_to(self, items: &mut Vec<Self>, instance_start: usize) {
        // Never cross into the previous instance, even when it uses the same mesh.
        if items.len() > instance_start {
            let last = items.last_mut().unwrap();
            if last.first.checked_add(last.count) == Some(self.first)
                && last.count.is_multiple_of(3)
                && let Some(total) = last.count.checked_add(self.count)
            {
                last.count = total;
                return;
            }
        }
        items.push(self);
    }

    fn batch(items: &mut [Self], list: &mut Vec<u32>, out: &mut Vec<Batch>) {
        // Two instances can have different cutouts on the very same mesh. Include
        // both ends of the solid run in the key before instancing them together.
        let key = |d: &Self| (d.mesh, d.first, d.count);
        items.sort_unstable_by_key(key);
        list.reserve(items.len());
        out.reserve(items.len());
        for group in items.chunk_by(|a, b| key(a) == key(b)) {
            let start = list.len() as u32;
            list.extend(group.iter().map(|d| d.entry));
            let d = group[0];
            out.push(Batch {
                pipe: PIPE_OPAQUE,
                mesh: d.mesh,
                first: d.first,
                count: d.count,
                material: 0,
                instances: start..list.len() as u32,
            });
        }
    }
}

/// What casts into which shadow list (`plan_draws`), shared by the worker pool.
struct CasterSearch<'a> {
    scene: &'a Scene,
    camera: &'a Camera,
    cam_rel: Vec3,
    lod_fov: f32,
    /// The near, far and close cascade: range, light matrix, the smallest caster's radius.
    boxes: [(f32, Mat4, f32); 3],
    active: [bool; 3],
    sweeps: [Option<SunSweep>; 3],
    /// The precipitation's roof map: what stands over the ground round the camera.
    precip_box: Option<Mat4>,
    lamp_shadows: &'a [LampShadow],
    /// A sphere round every lamp's reach, tried first: most of the instances in a lit block
    /// are out of all the forty-four maps' reach at once.
    lamp_union: Option<(Vec3, f32)>,
    still: &'a [bool],
    traced: bool,
    omsi_shadow_casters: bool,
    windy: bool,
    dbg_shadow: bool,
    dbg_r: f32,
}

impl CasterSearch<'_> {
    /// An instance's screen size as the camera pass measures it for the LOD choice.
    fn lod_size(&self, inst: &Instance) -> f32 {
        let scale = Renderer::instance_scale(self.scene, inst);
        let radius = if inst.object_radius > 0.0 {
            inst.object_radius
        } else {
            self.scene.meshes[inst.mesh].bounds_radius
        } * scale;
        let distance = ((inst.origin - self.scene.render_origin).as_vec3() - self.cam_rel).length();
        object_screen_size(radius, distance, self.lod_fov)
    }

    fn lamp_reach(&self, c: Vec3, r: f32) -> bool {
        self.lamp_union
            .is_none_or(|(uc, ur)| (c - uc).length() < ur + r)
            && self.lamp_shadows.iter().any(|l| l.reaches(c, r))
    }

    fn seen(&self, cascade: usize, c: Vec3, r: f32) -> bool {
        self.sweeps[cascade].is_none_or(|s| s.touches(c, r))
    }

    fn reaches_block(&self, c: Vec3, r: f32) -> bool {
        let in_box = |m: Mat4, range: f32| {
            let lx = m.x_axis.x * c.x + m.y_axis.x * c.y + m.z_axis.x * c.z + m.w_axis.x;
            let rr = r / range;
            if lx.abs() > 1.0 + rr {
                return false;
            }
            let ly = m.x_axis.y * c.x + m.y_axis.y * c.y + m.z_axis.y * c.z + m.w_axis.y;
            ly.abs() <= 1.0 + rr
        };
        self.lamp_reach(c, r)
            || self.precip_box.is_some_and(|pm| in_box(pm, PRECIP_RANGE))
            || (0..3).any(|k| {
                let (range, lvp, _) = self.boxes[k];
                self.active[k] && in_box(lvp, range) && self.seen(k, c, r)
            })
    }

    /// The casters among the instances of `span`, into the lists.
    /// (the lists are filled in place, block after block of the instances: a fresh list
    /// per block was a few hundred small allocations a frame and every item copied twice)
    /// (`sig`: what each street lamp's tile draws, summed up: the tile is kept while it stays
    /// the same, see `LampTiles`; bending foliage changes every frame)
    fn add(
        &self,
        span: std::ops::Range<usize>,
        out: &mut [Vec<DrawItem>],
        solids: &mut [Vec<SolidCaster>; 3],
        ranges: &mut Vec<(u8, u32, u32, usize, u32, bool)>,
        sig: &mut LampSigs,
    ) {
        let &Self {
            scene,
            camera,
            boxes,
            active,
            precip_box,
            lamp_shadows,
            still,
            traced,
            omsi_shadow_casters,
            windy,
            dbg_shadow,
            dbg_r,
            ..
        } = self;
        let first = span.start;
        for (at, inst) in scene.instances[span].iter().enumerate() {
            // Most of the city is outside the active sun maps. Read the packed
            // spheres first so a miss need not touch the instance or its mesh.
            let (c, r) = if scene.cache_bounds {
                scene.view_spheres[first + at]
            } else {
                Renderer::bounding_sphere(scene, inst)
            };
            let mut hits = active;
            for (cascade, &(range, lvp, _)) in boxes.iter().enumerate() {
                if !active[cascade] {
                    continue;
                }
                let lx =
                    lvp.x_axis.x * c.x + lvp.y_axis.x * c.y + lvp.z_axis.x * c.z + lvp.w_axis.x;
                let lim = 1.0 + r / range;
                let out_x = lx.abs() > lim;
                let ly = if out_x && !(dbg_shadow && cascade == 0 && r >= dbg_r) {
                    0.0
                } else {
                    lvp.x_axis.y * c.x + lvp.y_axis.y * c.y + lvp.z_axis.y * c.z + lvp.w_axis.y
                };
                if out_x || ly.abs() > lim {
                    if dbg_shadow && cascade == 0 && r >= dbg_r {
                        log::info!(
                            "shadow: mesh r={r:.1} outside the light box at ({:.2}, {:.2})",
                            lx,
                            ly
                        );
                    }
                    hits[cascade] = false;
                }
            }
            if lamp_shadows.is_empty() && precip_box.is_none() && hits == [false; 3] {
                continue;
            }
            // (the roof map takes the ground and the roads as well, which cast no shadow:
            // the splashes land on them, see rain.wgsl `splash`)
            let caster = inst.casts_shadow && !(omsi_shadow_casters && !inst.omsi_caster);
            if !inst.visible || (!caster && precip_box.is_none()) {
                continue;
            }
            let lamp_in_union = caster && !lamp_shadows.is_empty() && self.lamp_reach(c, r);
            if !lamp_in_union && precip_box.is_none() && hits == [false; 3] {
                continue;
            }
            // a stand-in for far tiles (`set_near_only`) left out of the picture casts no
            // shadow either: London's bridge lamps, hidden as part of a backdrop, still
            // threw their shadows on the deck (#1545)
            if let Some([x0, y0, x1, y1]) = inst.near_only {
                let c = camera.position;
                if c.x < x0 || c.x > x1 || c.y < y0 || c.y > y1 {
                    continue;
                }
            }
            let m = &scene.meshes[inst.mesh];
            if m.ranges.is_empty() {
                continue;
            }
            // Which maps the instance falls into, before its materials are looked at: on
            // most frames only the close cascade (30 m round the camera) is drawn, and
            // most of a city's instances lie outside it - looking up the materials of
            // every one of them first was most of this planning's time.
            let lamp_hit =
                caster && lamp_in_union && !(m.bounds_radius > 0.0 && m.bounds_radius < 0.1);
            for (cascade, &(_, _, min_radius)) in boxes.iter().enumerate() {
                if !hits[cascade] {
                    continue;
                }
                if m.bounds_radius > 0.0 && m.bounds_radius < min_radius {
                    if dbg_shadow && cascade == 0 && m.bounds_radius >= dbg_r {
                        log::info!(
                            "shadow: mesh r={:.1} skipped (ranges {})",
                            m.bounds_radius,
                            m.ranges.len()
                        );
                    }
                    hits[cascade] = false;
                    continue;
                }
                hits[cascade] = caster && self.seen(cascade, c, r);
            }
            // (a pole or a sign is no roof: only what is a fair size)
            let roof_hit = precip_box.is_some_and(|pm| {
                if m.bounds_radius > 0.0 && m.bounds_radius < 0.25 {
                    return false;
                }
                let lim = 1.0 + r / PRECIP_RANGE;
                let lx = pm.x_axis.x * c.x + pm.y_axis.x * c.y + pm.z_axis.x * c.z + pm.w_axis.x;
                if lx.abs() > lim {
                    return false;
                }
                let ly = pm.x_axis.y * c.x + pm.y_axis.y * c.y + pm.z_axis.y * c.z + pm.w_axis.y;
                ly.abs() <= lim
            });
            if !lamp_hit && !roof_hit && hits == [false; 3] {
                continue;
            }
            if inst.lod.0 > 0.0 || inst.lod.1 < f32::MAX {
                let size = self.lod_size(inst);
                if size < inst.lod.0 || (inst.lod.1 < f32::MAX && size >= inst.lod.1) {
                    if dbg_shadow && r >= dbg_r {
                        log::info!(
                            "shadow: mesh r={r:.1} at {:?} is another LOD than the one shown",
                            inst.origin
                        );
                    }
                    continue;
                }
            }
            ranges.clear();
            for (ri, (_, _, slot)) in m.far_ranges().iter().enumerate() {
                let mat_id = inst.materials.get(*slot as usize).copied().unwrap_or(0);
                let Some(mat) = scene.materials.get(mat_id) else {
                    crate::passes::batch::warn_invalid_material(inst.mesh, *slot, mat_id);
                    continue;
                };
                let mut kind = kind_of(mat.alpha);
                let cut_body = kind == PIPE_BLEND && mat.transmap.is_some() && !mat.no_z_write;
                if (kind == PIPE_BLEND && !cut_body) || mat.no_z_check {
                    if dbg_shadow && r >= dbg_r {
                        log::info!(
                            "shadow: mesh r={r:.1} at {:?} slot {slot} is blended, never a caster",
                            inst.origin
                        );
                    }
                    continue;
                }
                if cut_body {
                    kind = PIPE_ALPHA_TEST;
                }
                // (Enhanced+: what is solid casts its shadow by the traced rays; the
                // close and near maps keep the cut-out leaves and fences, whose texels
                // the rays cannot see. Mirrors read the maps instead of tracing, so
                // they still need the solid casters there.)
                if traced && kind == PIPE_OPAQUE {
                    kind = PIPE_KINDS;
                }
                ranges.push((
                    kind,
                    ri as u32,
                    *slot,
                    mat_id,
                    mat.look,
                    mat.uniform.sway[0] >= 0.5,
                ));
            }
            if lamp_hit {
                // Compute per-instance place hashes at most once across all hitting lamps and slots.
                let mut cabin_hash: Option<u64> = None;
                let mut world_words: Option<[u64; 19]> = None;
                // (each lamp's map takes the casters within its own reach: one list
                // drawn into every map cost each lamp the others' casters as well)
                for light in lamp_shadows.iter() {
                    let k = light.slot;
                    if (light.owner.is_some() && light.owner == inst.shadow_owner)
                        || !light.reaches(c, r)
                    {
                        continue;
                    }
                    // (the parts of the vehicle whose headlamps these are cast nothing: the
                    // lamps stand in them)
                    if light.hosts && inst.roof.is_some() && (c - light.position).length() < r + 0.4
                    {
                        continue;
                    }
                    // (a saloon lamp's tile holds what stands still in the vehicle, see `CabinMotion`)
                    if light.cabin.is_some() && !still.get(first + at).copied().unwrap_or(false) {
                        continue;
                    }
                    let cabin_place_h = light.cabin.as_ref().map(|cb| {
                        *cabin_hash.get_or_insert_with(|| {
                            cabin_place(inst, &cb.to_local, scene.render_origin)
                        })
                    });
                    let words = if cabin_place_h.is_none() {
                        Some(&*world_words.get_or_insert_with(|| world_place_words(inst)))
                    } else {
                        None
                    };
                    for &(kind, ri, slot, mat_id, look, sways) in ranges.iter() {
                        let kind = if kind == PIPE_KINDS {
                            PIPE_OPAQUE
                        } else {
                            kind
                        };
                        let (material, look) = depth_only_material(kind, mat_id, look);
                        out[3 + k].push(DrawItem {
                            pipe: kind,
                            mesh: inst.mesh as u32,
                            range: ri,
                            material,
                            look,
                            entry: (inst.base + slot) | ((k as u32) << LAMP_ENTRY_BITS),
                        });
                        let alpha = inst.slot_alpha.get(slot as usize).copied().unwrap_or(1.0);
                        let item_h = if let Some(place) = cabin_place_h {
                            lamp_item_hash_cabin(
                                inst.mesh, m.pose, kind, ri, material, look, alpha, place,
                            )
                        } else {
                            lamp_item_hash_world(
                                inst.mesh,
                                m.pose,
                                kind,
                                ri,
                                material,
                                look,
                                alpha,
                                words.unwrap(),
                            )
                        };
                        sig.add(k, item_h);
                        if windy && sways {
                            sig.volatile |= 1u64 << k;
                            // (switched off, the tile is drawn once more with the tree upright)
                            sig.add(k, 1);
                        }
                    }
                }
            }
            if roof_hit {
                for &(kind, ri, slot, mat_id, look, _) in ranges.iter() {
                    let kind = if kind == PIPE_KINDS {
                        PIPE_OPAQUE
                    } else {
                        kind
                    };
                    let (material, look) = depth_only_material(kind, mat_id, look);
                    out[PRECIP_LIST].push(DrawItem {
                        pipe: kind,
                        mesh: inst.mesh as u32,
                        range: ri,
                        material,
                        look,
                        entry: inst.base + slot,
                    });
                }
            }
            for cascade in 0..3 {
                if !hits[cascade] {
                    continue;
                }
                if dbg_shadow && cascade == 0 && r >= dbg_r {
                    log::info!(
                        "shadow: caster r={r:.1} at {:?} slots {:?}",
                        inst.origin,
                        ranges.iter().map(|x| x.0).collect::<Vec<_>>()
                    );
                }
                let solid = &mut solids[cascade];
                let start = solid.len();
                emit_cascade_ranges(
                    cascade,
                    inst.mesh as u32,
                    inst.base,
                    &m.ranges,
                    ranges,
                    solid,
                    start,
                    &mut out[cascade],
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_cascade_ranges(
    cascade: usize,
    mesh: u32,
    base: u32,
    mesh_ranges: &[(u32, u32, u32)],
    ranges: &[(u8, u32, u32, usize, u32, bool)],
    solid: &mut Vec<SolidCaster>,
    start: usize,
    out: &mut Vec<DrawItem>,
) {
    for &(kind, ri, slot, mat_id, look, _) in ranges.iter() {
        if kind == PIPE_KINDS && cascade != 1 {
            continue;
        }
        let entry = base + slot;
        if kind == PIPE_OPAQUE || kind == PIPE_KINDS {
            let (first, count, _) = mesh_ranges[ri as usize];
            SolidCaster {
                mesh,
                first,
                count,
                entry,
            }
            .append_to(solid, start);
        } else {
            out.push(DrawItem {
                pipe: kind,
                mesh,
                range: ri,
                material: mat_id as u32,
                look,
                entry,
            });
        }
    }
}

impl Renderer {
    /// The light matrices of the cascades, the near and far ones kept from an earlier
    /// frame while they still fit (and the second XR eye taking the first one's).
    pub(crate) fn plan_shadow_cache(&self, scene: &Scene, f: &FrameCtx) -> ShadowPlan {
        let (lighting, cam_rel, projection, second_eye) =
            (f.lighting, f.cam_rel, f.projection, f.second_eye);
        let enhanced_frame = f.enhanced_frame;
        // sun shadow map: an orthographic box around the camera, looking along the sun (by
        // night along the moon, see `Lighting::casts_moon_shadows`)
        let moon_shadows = enhanced_frame && lighting.casts_moon_shadows();
        let sun = if moon_shadows {
            lighting.moon_dir.normalize_or_zero()
        } else {
            lighting.sun_dir.normalize_or_zero()
        };
        // (light mode's shading has no shadow code: `SUN_SHADOWS`)
        let casts = !self.options.light && (lighting.casts_sun_shadows() || moon_shadows);
        let sun = follow_sun(&self.shadows.held_sun, sun, casts);
        // A mirror's picture (a texture, no overlays) has no shadow pass: it looks the window's
        // cascades up as they were last drawn, with their own matrices. They are the sun's
        // for this origin, or the mirror has no shadows (the first frames, a moved origin).
        if !f.with_overlays
            && projection.is_none()
            && f.exclude_texture.is_some()
            && (self.options.mirror_shadows || self.options.mirror_enhanced)
            && casts
        {
            let (near, _, near_origin, near_sun) = self.shadows.shadow_near_cache.get();
            let (far, _, far_origin, far_sun) = self.shadows.shadow_far_cache.get();
            let (close, close_origin, close_sun) = self.shadows.shadow_close_cache.get();
            let same = |o: DVec3, s: Vec3| o == scene.render_origin && s.dot(sun) > 0.99999;
            let kept = near != Mat4::IDENTITY
                && far != Mat4::IDENTITY
                && close != Mat4::IDENTITY
                && same(near_origin, near_sun)
                && same(far_origin, far_sun)
                && same(close_origin, close_sun);
            return ShadowPlan {
                precip: None,
                moon_shadows,
                sun,
                shadows: kept,
                draw_shadows: false,
                redraw_near: false,
                redraw_far: false,
                light_view_proj: near,
                light_view_proj_far: far,
                light_view_proj_close: close,
                near_sweep: None,
                close_sweep: None,
            };
        }
        let shadows = (f.with_overlays || projection.is_some()) && casts;
        let shared_xr_shadows = if second_eye && shadows {
            self.shadows
                .xr_shadow_cache
                .get()
                .filter(|(origin, previous_sun, _, _, _)| {
                    *origin == scene.render_origin && *previous_sun == sun
                })
        } else {
            None
        };
        let draw_shadows = shadows && shared_xr_shadows.is_none();
        let light_matrix = |range: f32, texels: u32| cascade_matrix(sun, cam_rel, range, texels);
        // The near cascade (140 m, 4096 texels at the top setting: the costliest shadow
        // pass, a third of it the trees' leaf cards) is drawn every other frame and kept
        // for the next, with the light matrix it was drawn with; the close one - the bus
        // and everything within 30 m - every frame. Redrawn at once when the camera has
        // jumped, the sun has moved or the render origin has (its matrix is relative to it).
        // Which frames is fixed by the frame's phase (see `ShadowPhase`), not by the
        // cascades' ages: counted by age, a redraw out of turn moved the near cascade onto
        // the far one's frames, and the two costliest shadow passes fell on one frame.
        let near_wanted = light_matrix(SHADOW_RANGE, self.options.shadow_size);
        let (near_m, frames, near_origin, near_sun) = self.shadows.shadow_near_cache.get();
        let phase = ShadowPhase(frames);
        let near_jumped =
            (near_m.project_point3(cam_rel) - near_wanted.project_point3(cam_rel)).length() > 0.03;
        let seen = self.sweeps_shadows(f).then(|| {
            let seen = Seen::new(f.camera, cam_rel, f.aspect);
            (seen, Seen::kept(f.camera, cam_rel, f.aspect))
        });
        let near_outside = (self.shadows.shadow_near_sweep.get())
            .is_some_and(|s| !seen.is_some_and(|(now, _)| s.holds(&now)));
        let redraw_near = draw_shadows
            && (phase.near_due()
                || near_jumped
                || near_outside
                || near_m == Mat4::IDENTITY
                || near_origin != scene.render_origin
                || near_sun.dot(sun) < 0.99999
                || f.env.shadow_near_every_frame);
        let size = self.options.shadow_size;
        let near_sweep = seen.map(|(_, kept)| {
            // (Enhanced's shafts of light read this map right from the camera on)
            let from = if enhanced_frame || f.enhanced_sky {
                0.0
            } else {
                SHADOW_NEAR_FROM
            };
            SunSweep::new(&kept, sun, from, lookup_reach(SHADOW_RANGE, size))
        });
        let close_sweep = seen.map(|(now, _)| {
            let reach = lookup_reach(SHADOW_RANGE_CLOSE, size.min(SHADOW_CLOSE_MAX));
            SunSweep::new(&now, sun, 0.0, reach)
        });
        if redraw_near {
            self.shadows.shadow_near_sweep.set(near_sweep);
        }
        let light_view_proj = if let Some((_, _, near, _, _)) = shared_xr_shadows {
            near
        } else if !shadows {
            near_wanted
        } else if redraw_near {
            self.shadows.shadow_near_cache.set((
                near_wanted,
                frames.wrapping_add(1),
                scene.render_origin,
                sun,
            ));
            near_wanted
        } else {
            self.shadows.shadow_near_cache.set((
                near_m,
                frames.wrapping_add(1),
                near_origin,
                near_sun,
            ));
            near_m
        };
        let light_view_proj_close = shared_xr_shadows
            .map(|(_, _, _, _, close)| close)
            .unwrap_or_else(|| {
                light_matrix(
                    SHADOW_RANGE_CLOSE,
                    self.options.shadow_size.min(SHADOW_CLOSE_MAX),
                )
            });
        // The far cascade (700 m, metre-sized texels) is drawn every 4th frame (one of the
        // frames that keep the near cascade, see `ShadowPhase`), or at once
        // when the camera has left the middle of the one drawn, the sun has moved or the
        // render origin has jumped (its matrix is relative to that). Drawn every frame it
        // was 0.6 ms of GPU time for a picture that hardly changes; a car in it is a few
        // texels, and a tile streamed in waits three frames at most for its shadow.
        let far_wanted = light_matrix(SHADOW_RANGE_FAR, self.options.shadow_size);
        let (far_m, far_age, far_origin, far_sun) = self.shadows.shadow_far_cache.get();
        let far_moved =
            (far_m.project_point3(cam_rel) - far_wanted.project_point3(cam_rel)).length() > 0.12;
        let redraw_far = draw_shadows
            && (phase.far_due()
                || far_age >= 3
                || far_moved
                || far_m == Mat4::IDENTITY
                || far_origin != scene.render_origin
                || far_sun.dot(sun) < 0.99999
                || f.env.shadow_far_every_frame);
        if redraw_far && f.env.debug_shadow_far {
            log::info!(
                "far shadow redrawn: age {far_age} moved {far_moved} origin {} sun {:.6}",
                far_origin != scene.render_origin,
                far_sun.dot(sun)
            );
        }
        // The desktop view and the first XR eye maintain this cache; mirrors and
        // the second XR eye leave it alone.
        let light_view_proj_far = if let Some((_, _, _, far, _)) = shared_xr_shadows {
            far
        } else if !shadows {
            far_wanted
        } else if redraw_far {
            self.shadows
                .shadow_far_cache
                .set((far_wanted, 0, scene.render_origin, sun));
            far_wanted
        } else {
            self.shadows
                .shadow_far_cache
                .set((far_m, far_age + 1, far_origin, far_sun));
            far_m
        };
        if shadows && f.with_overlays && projection.is_none() {
            self.shadows
                .shadow_close_cache
                .set((light_view_proj_close, scene.render_origin, sun));
        }
        if projection.is_some() && !second_eye && shadows {
            self.shadows.xr_shadow_cache.set(Some((
                scene.render_origin,
                sun,
                light_view_proj,
                light_view_proj_far,
                light_view_proj_close,
            )));
        }
        let raining = scene.rainfall.rate > 0.001
            && !f.env.no_rain
            && self.main_pass(f).rain_fall_pipeline.is_some();
        let snowing = lighting.snowfall > 0.01
            && !f.env.no_snowfall
            && self.main_pass(f).snow_pipeline.is_some();
        // Preserve roof occlusion even at Low: quality changes particle density,
        // not whether precipitation passes through solid shelter.
        let precip = (precipitation_roof_needed(raining, snowing)
            && f.with_overlays
            && projection.is_none()
            && f.exclude_texture.is_none()
            && !f.env.no_precip_roof)
            .then(|| self.shadows.precip.plan(cam_rel, scene.render_origin));
        ShadowPlan {
            precip,
            moon_shadows,
            sun,
            shadows,
            draw_shadows,
            redraw_near,
            redraw_far,
            light_view_proj,
            light_view_proj_far,
            light_view_proj_close,
            near_sweep,
            close_sweep,
        }
    }

    /// Whether the window's picture is all that looks this frame's shadow maps up.
    fn sweeps_shadows(&self, f: &FrameCtx) -> bool {
        f.with_overlays
            && f.projection.is_none()
            && self.targets.triple_targets.is_none()
            && !self.options.mirror_shadows
            && !self.options.mirror_enhanced
            && !f.rt_frame
            && !f.puddles_wanted
            && !f.env.no_shadow_sweep
    }

    /// Plan the view and its shadow maps independently. Only the main thread touches
    /// the view history and the cabin and lamp caches.
    pub(crate) fn plan_draws(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        sh: &ShadowPlan,
        clock: &mut StageClock,
    ) -> (
        Vec<(usize, f32, bool)>,
        DrawPlan,
        [Vec<Batch>; SHADOW_LISTS],
    ) {
        let lamp_shadows = &f.lamp_shadows;
        // (what stands still in the player's vehicle, for its saloon lamps' tiles)
        if let Some(cabin) = lamp_shadows.iter().find_map(|l| l.cabin.as_ref()) {
            self.shadows.cabin_motion.borrow_mut().update(scene, cabin);
        }
        let motion = self.shadows.cabin_motion.borrow();
        let precip_box = sh.precip.and_then(RoofMap::drawn);
        let search = CasterSearch {
            scene,
            camera: f.camera,
            cam_rel: f.cam_rel,
            lod_fov: f.camera.fov_deg.to_radians().max(1e-3),
            boxes: [
                (SHADOW_RANGE, sh.light_view_proj, 0.4f32),
                (
                    SHADOW_RANGE_FAR,
                    sh.light_view_proj_far,
                    far_min_radius(self.options.distant_shadows),
                ),
                (SHADOW_RANGE_CLOSE, sh.light_view_proj_close, 0.1),
            ],
            active: [
                sh.draw_shadows && sh.redraw_near,
                sh.draw_shadows && sh.redraw_far,
                sh.draw_shadows,
            ],
            sweeps: [sh.near_sweep, None, sh.close_sweep],
            precip_box,
            lamp_shadows,
            lamp_union: LampShadow::union_sphere(lamp_shadows),
            still: &motion.still,
            traced: traced_away_from_maps(
                f.rt_frame,
                sh.moon_shadows,
                self.options.mirror_shadows || self.options.mirror_enhanced,
            ),
            omsi_shadow_casters: self.options.omsi_shadow_casters,
            windy: f.lighting.windy_trees && f.lighting.moving_tree_shadows,
            dbg_shadow: f.env.debug_shadow,
            dbg_r: f
                .env
                .debug_shadow_r
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(3.0),
        };
        let pool = self.encoding_pool.as_deref();
        let mut shadow_list = Vec::new();
        let mut batches = std::array::from_fn(|_| Vec::new());
        let mut sigs = LampSigs::default();
        let sun_only = lamp_shadows.is_empty() && precip_box.is_none();
        let debug = f.env.debug_draws;
        let prev_tiles = self.shadows.lamp_tiles.get();
        let lamp_budget = self.gpu_timers[1]
            .as_ref()
            .map_or(4, |t| t.shadow_budget.level());
        let force_lamps =
            f.env.lamp_shadows_every_frame || !f.with_overlays || f.projection.is_some();
        let mut shadows = || {
            if sun_only {
                if sh.draw_shadows {
                    search.gather::<3>(pool, &mut shadow_list, &mut batches, debug, None);
                }
            } else {
                sigs = search.gather::<SHADOW_LISTS>(
                    pool,
                    &mut shadow_list,
                    &mut batches,
                    debug,
                    (!force_lamps).then_some((&prev_tiles, lamp_budget)),
                );
            }
        };
        let view = |clock: &mut StageClock| {
            let visible = self.cull_view(scene, f, clock);
            let plan = self.batch_draws(scene, f, &visible, Vec::new());
            (visible, plan)
        };
        let any_shadows = sh.draw_shadows || !lamp_shadows.is_empty() || precip_box.is_some();
        let (visible, mut plan) = if let Some(pool) = pool.filter(|p| {
            any_shadows
                && !f.secondary()
                && p.current_num_threads() > 1
                && scene.instances.len() >= 4096
        }) {
            // The camera never reads the casters. Charge only the time left waiting for
            // them to "shadow items" so the stage totals still measure wall time.
            let result = pool.in_place_scope(|scope| {
                scope.spawn(move |_| shadows());
                let result = view(clock);
                clock.stage(self, "items", "mirror.items");
                result
            });
            clock.stage(self, "shadow items", "mirror.shadow items");
            result
        } else {
            shadows();
            clock.stage(self, "shadow items", "mirror.shadow items");
            view(clock)
        };
        // (the ground's faces that are never turned away from the sun cast nothing)
        for list in &mut batches[..3] {
            list.retain_mut(|b| {
                let steep = scene.meshes[b.mesh as usize].steep;
                if let Some(n) = steep.and_then(|s| s.casting(sh.sun)) {
                    b.count = b.count.min(n);
                }
                b.count > 0
            });
        }
        if !lamp_shadows.is_empty() {
            let mut tiles = self.shadows.lamp_tiles.get();
            tiles.frame = sigs;
            self.shadows.lamp_tiles.set(tiles);
        }
        if sh.shadows && debug {
            log::info!(
                "shadow passes: {} batches",
                batches.iter().map(|b| b.len()).sum::<usize>()
            );
        }
        // The camera's batches keep their offsets (and bundles) as the cascades alternate.
        let at = plan.list.len() as u32;
        for b in batches.iter_mut().flatten() {
            b.instances = b.instances.start + at..b.instances.end + at;
        }
        plan.list.extend(shadow_list);
        (visible, plan, batches)
    }
}

impl CasterSearch<'_> {
    /// Dry frames without lamp maps need only the three sun cascades.
    /// Keep the full set when a lamp or the precipitation roof needs its fixed slot.
    fn gather<const N: usize>(
        &self,
        pool: Option<&rayon::ThreadPool>,
        list: &mut Vec<u32>,
        batches: &mut [Vec<Batch>; SHADOW_LISTS],
        debug: bool,
        lamp_cache: Option<(&LampTiles, u8)>,
    ) -> LampSigs {
        let n = self.scene.instances.len();
        let parts = instance_parts(pool, n);
        let chunk = n.div_ceil(parts).div_ceil(CULL_BLOCK) * CULL_BLOCK;
        let blocks = Renderer::cull_blocks(self.scene);
        let mut found: [Vec<DrawItem>; N] = std::array::from_fn(|_| Vec::new());
        let mut sigs = LampSigs::default();
        let mut solids: [Vec<SolidCaster>; 3] = Default::default();
        for (part, solid, sig) in run_parts(pool, parts, |p| {
            let mut out: [Vec<DrawItem>; N] = std::array::from_fn(|_| Vec::new());
            let mut solid: [Vec<SolidCaster>; 3] = std::array::from_fn(|k| {
                if self.active[k] {
                    Vec::with_capacity(chunk / 8)
                } else {
                    Vec::new()
                }
            });
            let mut sig = LampSigs::default();
            let mut ranges = Vec::new();
            let end = ((p + 1) * chunk).min(n);
            let mut b = p * chunk;
            while b < end {
                let next = (b + CULL_BLOCK).min(end);
                if blocks.as_ref().is_none_or(|bl| {
                    let (c, r) = bl[b / CULL_BLOCK];
                    self.reaches_block(c, r)
                }) {
                    self.add(b..next, &mut out, &mut solid, &mut ranges, &mut sig);
                }
                b = next;
            }
            (out, solid, sig)
        }) {
            for (a, b) in solids.iter_mut().zip(solid) {
                a.extend(b);
            }
            for (a, b) in found.iter_mut().zip(part) {
                a.extend(b);
            }
            if N > 3 {
                sigs.merge(&sig);
            }
        }
        for (cascade, items) in found.iter_mut().enumerate() {
            if cascade < 3 && !self.active[cascade] {
                continue;
            }
            if cascade >= 3 && cascade < 3 + LAMP_SHADOWS {
                if let Some((tiles, budget)) = lamp_cache {
                    let k = cascade - 3;
                    if let Some(l) = self.lamp_shadows.iter().find(|l| l.slot == k) {
                        let key = super::shadow::lamp_tile_key(&sigs, k, l.key_matrix());
                        let period = if CABIN_SLOTS.contains(&k) || k == VEHICLE_SLOTS.start {
                            super::shadow::FOLIAGE_TILE_PERIOD
                        } else {
                            super::shadow::FOLIAGE_TILE_PERIOD * u32::from(5 - budget)
                        };
                        let foliage_turn = sigs.volatile & (1u64 << k) != 0
                            && (tiles.frames.wrapping_add(k as u32)) % period == 0;
                        if tiles.drawn[k] == Some(key) && !foliage_turn {
                            continue;
                        }
                    }
                }
            }
            let out = &mut batches[cascade];
            if let Some(solid) = solids.get_mut(cascade) {
                SolidCaster::batch(solid, list, out);
            }
            if debug {
                let draws = items.len() + solids.get(cascade).map_or(0, Vec::len);
                log::info!("shadow cascade {cascade}: {draws} draws");
            }
            batch_items_unaligned(self.scene, items, true, list, out);
        }
        sigs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_contiguous_solid_faces_of_one_instance_share_a_shadow_draw() {
        let mut solid = Vec::new();
        let face = |first, entry| SolidCaster {
            mesh: 7,
            first,
            count: 3,
            entry,
        };
        face(0, 4).append_to(&mut solid, 0);
        face(3, 5).append_to(&mut solid, 0);
        face(9, 7).append_to(&mut solid, 0); // gap for a pane
        let next = solid.len();
        face(12, 8).append_to(&mut solid, next);
        assert_eq!(solid.len(), 3);
        let next = solid.len();
        face(0, 10).append_to(&mut solid, next);
        face(3, 11).append_to(&mut solid, next);
        let next = solid.len();
        face(0, 14).append_to(&mut solid, next); // a cutout in the second slot
        let mut list = vec![99];
        let mut batches = Vec::new();
        SolidCaster::batch(&mut solid, &mut list, &mut batches);
        assert_eq!(batches.len(), 4);
        assert_eq!(list[0], 99);
        assert_eq!(batches[0].count, 3);
        assert_eq!(list[1], 14);
        assert_eq!(batches[1].count, 6);
        assert_eq!(batches[1].instances, 2..4);
        list[2..4].sort_unstable();
        assert_eq!(list, [99, 14, 4, 10, 7, 8]);
    }

    #[test]
    fn precipitation_needs_roof_occlusion_for_rain_and_snow() {
        for (raining, snowing) in [(true, false), (false, true), (true, true)] {
            assert!(precipitation_roof_needed(raining, snowing));
        }
        assert!(!precipitation_roof_needed(false, false));
    }

    /// The near cascade every other frame, the far one every fourth, never together.
    #[test]
    fn cascades_take_turns() {
        let (mut near, mut far) = (0, 0);
        for n in 0..400 {
            let p = ShadowPhase(n);
            assert!(!(p.near_due() && p.far_due()), "frame {n}");
            near += p.near_due() as u32;
            far += p.far_due() as u32;
        }
        assert_eq!((near, far), (200, 100));
    }

    /// A mirror reads the window's maps, so solid casters stay in the near and close
    /// cascades rather than being traced away for the window alone.
    #[test]
    fn mirror_shadows_keep_opaque_casters_in_the_maps() {
        assert!(traced_away_from_maps(true, false, false));
        assert!(!traced_away_from_maps(true, false, true));
        assert!(!traced_away_from_maps(true, true, false));
        assert!(!traced_away_from_maps(false, false, false));
    }

    /// The sun a frame's maps are drawn for, `speed` times real time at 30 frames a second, over
    /// two minutes from an elevation in degrees: the largest jump of a shadow's tip (metres per
    /// metre of height) and the share of frames in which it moved.
    fn sun_steps(elevation: f32, speed: f32) -> (f32, f32) {
        let at = |s: f32| {
            let (e, a) = (
                elevation.to_radians() + s * 4.6e-5,
                1.0 + s * 5.6e-5 / elevation.to_radians().cos(),
            );
            Vec3::new(e.cos() * a.cos(), e.cos() * a.sin(), e.sin())
        };
        let tip = |v: Vec3| v.truncate() / v.z;
        let (mut held, mut jump, mut moves) = (at(0.0), 0.0f32, 0);
        for n in 1..3600 {
            let sun = at(n as f32 / 30.0 * speed);
            let next = stepped_sun(held, sun);
            assert!((next - sun).length() < SUN_STEP);
            jump = jump.max((tip(next) - tip(held)).length());
            moves += u32::from(next != held);
            held = next;
        }
        (jump, moves as f32 / 3600.0)
    }

    /// Whatever the sun's elevation, a shadow never jumps by more than a step and a frame's
    /// own way, and it still rests most of the time.
    #[test]
    fn the_sun_moves_in_steps() {
        for elevation in [2.0f32, 5.0, 10.0, 20.0, 40.0, 60.0] {
            let frame = 7.3e-5 / 30.0 / elevation.to_radians().sin().powi(2);
            let (jump, moved) = sun_steps(elevation, 1.0);
            assert!(jump <= TIP_STEP + frame * 1.1, "{elevation}: {jump}");
            assert!(moved < 0.95 && moved > 0.0, "{elevation}: {moved}");
            let (fast, _) = sun_steps(elevation, 20.0);
            assert!(fast <= TIP_STEP + frame * 22.0, "{elevation}, fast: {fast}");
            println!(
                "{elevation}: jump {jump:.5}, moved in {moved:.3} of the frames, x20 {fast:.5}"
            );
        }
    }

    /// The sun setting opposite a rising moon casts the same tips the other way: never held.
    #[test]
    fn the_moon_takes_over_at_once() {
        let sun = Vec3::new(0.6, 0.3, -0.1).normalize();
        assert_eq!(stepped_sun(sun, -sun), -sun);
        assert_eq!(stepped_sun(Vec3::ZERO, -sun), -sun);
    }

    #[test]
    fn a_mirror_without_shadows_keeps_the_moon() {
        let moon = Vec3::new(0.6, 0.3, 0.5).normalize();
        let held = std::cell::Cell::new(moon);
        assert_eq!(follow_sun(&held, -moon, false), -moon);
        let later = (moon + Vec3::new(0.0, 0.0, 0.000_1)).normalize();
        assert_eq!(follow_sun(&held, later, true), moon);
    }

    /// A still point keeps its place among the map's texels while the camera moves by
    /// fractions of a texel and turns: the cascade moves by whole texels only.
    #[test]
    fn cascades_move_by_whole_texels() {
        let sun = Vec3::new(0.4, -0.5, 0.75).normalize();
        let point = Vec3::new(3.3, -7.1, 0.4);
        for (range, texels) in [
            (SHADOW_RANGE_CLOSE, 2048u32),
            (SHADOW_RANGE, 4096),
            (SHADOW_RANGE_FAR, 2048),
        ] {
            let frac = |cam: Vec3| {
                let p = cascade_matrix(sun, cam, range, texels).project_point3(point);
                let t = (glam::Vec2::new(p.x, p.y) * 0.5 + 0.5) * texels as f32;
                t - t.round()
            };
            let f0 = frac(Vec3::ZERO);
            for k in 1..40 {
                let cam = Vec3::new(0.013 * k as f32, -0.021 * k as f32, 0.005 * k as f32);
                assert!(
                    (frac(cam) - f0).abs().max_element() < 0.02,
                    "range {range}: {:?} vs {:?}",
                    frac(cam),
                    f0
                );
            }
        }
    }
}
