//! The game's camera helpers: the follow and offscreen cameras, and drawing the mirrors;
//! the geometry they use is `omsi_scene::camera_util`.

use super::*;
pub(crate) use omsi_scene::camera_util::*;

/// `--look yaw,pitch`: how far the head is turned in an offscreen run.
pub(crate) fn look_of(args: &Args) -> (f32, f32) {
    args.look
        .as_deref()
        .map(|s| {
            let v: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (
                v.first().copied().unwrap_or(0.0),
                v.get(1).copied().unwrap_or(0.0),
            )
        })
        .unwrap_or((0.0, 0.0))
}

/// How far the offscreen outside camera sits from the vehicle: 18 m, or `OMSI_ORBIT_DIST`
/// metres for close-ups (a headlight, a door) together with `--look`.
pub(crate) fn offscreen_orbit() -> f32 {
    omsi_cfg::flags::OMSI_ORBIT_DIST
        .var()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(18.0)
}

/// The AI car to follow: an id, "auto" = the first overtaker, "moving" = the oldest car
/// driving when first asked, "turn" = the first car entering a turning lane, "steer" = the
/// car steering hardest, "bus" = the first timetable bus, "type:<name>" = the first vehicle
/// whose file name contains it.
pub(crate) fn follow_id(args: &Args, traffic: Option<&traffic::Traffic>) -> Option<u64> {
    match args.follow.as_deref()? {
        "auto" => traffic?.last_overtaker.map(|o| o.0),
        // the oldest car that is driving when first asked, kept while it exists
        "moving" => {
            thread_local!(static CHOSEN: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) });
            let t = traffic?;
            if let Some(id) = CHOSEN
                .with(|c| c.get())
                .filter(|id| t.car_pose(*id).is_some())
            {
                return Some(id);
            }
            let id = t
                .cars
                .iter()
                .filter(|c| c.state.speed > 3.0)
                .map(|c| c.id)
                .min()?;
            CHOSEN.with(|c| c.set(Some(id)));
            Some(id)
        }
        // the oldest timetable bus that is under way when first asked, kept while it exists
        "bus" => {
            thread_local!(static BUS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) });
            let t = traffic?;
            if let Some(id) = BUS.with(|c| c.get()).filter(|id| t.car_pose(*id).is_some()) {
                return Some(id);
            }
            let id = t
                .cars
                .iter()
                .filter(|c| c.is_bus() && c.state.speed > 2.0)
                .map(|c| c.id)
                .min()?;
            BUS.with(|c| c.set(Some(id)));
            Some(id)
        }
        "turn" => traffic?.first_turner.map(|o| o.0),
        // the first car stopped by a red light, giving way at a junction without lights,
        // pulling out onto the other half of the road round an obstacle
        "red" => traffic?.first_red.map(|o| o.0),
        "yield" => traffic?.first_yield.map(|o| o.0),
        "pass" => traffic?.first_passer.map(|o| o.0),
        // whichever moving car steers hardest at this moment (wheel close-ups)
        "steer" => traffic?
            .cars
            .iter()
            .filter(|c| c.state.speed > 1.0 && !c.is_bus())
            .max_by(|a, b| a.body.steer.abs().total_cmp(&b.body.steer.abs()))
            .map(|c| c.id),
        v if v.starts_with("type:") => {
            let want = v[5..].to_ascii_lowercase();
            traffic?
                .cars
                .iter()
                .find(|c| {
                    c.vehicle
                        .ty
                        .def
                        .path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&want)
                })
                .map(|c| c.id)
        }
        v => v.parse().ok(),
    }
}

/// Chase camera behind AI car `id`: from high above by default, or where
/// `OMSI_FOLLOW_CAM=right,forward,up,yaw,pitch` puts it in the car's frame (metres, and
/// degrees relative to the car's heading); a sixth value 1 reads the offset as east, north,
/// up and the yaw as a compass heading, so the view does not turn with the car.
pub(crate) fn follow_camera(traffic: Option<&traffic::Traffic>, id: u64) -> Option<Camera> {
    let (pos, heading) = traffic?.car_pose(id)?;
    let h = (heading as f32).to_radians();
    let back = DVec3::new(-(h.sin() as f64), -(h.cos() as f64), 0.0);
    // OMSI_FOLLOW_CAM=right,ahead,up,yaw,pitch: a camera in the car's own frame (metres,
    // degrees relative to its heading), e.g. beside the road with the car at the edge of
    // the picture; `yaw` may be a list a/b/c, one per snapshot (--snapshots); a sixth value
    // 1 reads the offset as east, north, up and the yaw as a compass heading, so the view
    // does not turn with the car
    if let Some(v) = omsi_cfg::flags::OMSI_FOLLOW_CAM.var() {
        thread_local!(static CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
        let mut fields: Vec<String> = v.split(',').map(|x| x.trim().to_string()).collect();
        if let Some(yaws) = fields.get_mut(3).filter(|y| y.contains('/')) {
            let list: Vec<String> = yaws.split('/').map(|s| s.to_string()).collect();
            let k = CALLS.with(|c| c.replace(c.get() + 1));
            *yaws = list[k.min(list.len() - 1)].clone();
        }
        let f: Vec<f64> = fields.iter().filter_map(|x| x.parse().ok()).collect();
        if f.len() == 6 && f[5] != 0.0 {
            let position = pos + DVec3::new(f[0], f[1], f[2]);
            return Some(Camera {
                position,
                yaw: f[3] as f32,
                pitch: f[4] as f32,
                roll: 0.0,
                fov_deg: 60.0,
                near: 0.1,
                far: 6000.0,
            });
        }
        if f.len() >= 5 {
            let right = DVec3::new(h.cos() as f64, -(h.sin() as f64), 0.0);
            return Some(Camera {
                position: pos + right * f[0] - back * f[1] + DVec3::new(0.0, 0.0, f[2]),
                yaw: heading as f32 + f[3] as f32,
                pitch: f[4] as f32,
                roll: 0.0,
                fov_deg: 60.0,
                near: 0.1,
                far: 6000.0,
            });
        }
    }
    Some(Camera {
        position: pos + back * 6.0 + DVec3::new(0.0, 0.0, 45.0),
        yaw: heading as f32,
        pitch: -80.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 6000.0,
    })
}

/// How much of the plain light a mirror loses at full night in enhanced graphics (see
/// `render_mirrors`): measured in the window at 23:30, the mirrors' street, the bus's own
/// flank and the sky then match the enhanced picture beside them (0.45 left them 2-3 times
/// as bright).
const MIRROR_NIGHT_DIM: f32 = 0.8;

/// The least radius a mirror's camera counts with in the visibility test (m). A mirror's
/// camera sits in the middle of its glass; with the file's radius 0 (`[add_camera_reflexion]`)
/// a mirror whose lower half shows at the edge of the picture - the SD200's right mirror
/// from the driver's seat - was never redrawn and stood frozen.
const MIRROR_MIN_RADIUS: f32 = 0.3;

/// A mirror's picture is drawn this wide over its height (Omsi.exe sub_6f6468 gives the
/// reflection cameras' projection 1.6 on their square textures), and the mirror meshes show
/// its middle: drawn square, a mirror showed a slice two thirds as wide as OMSI's - the
/// strip of the bus at its edge and hardly any of the lane beside it.
const MIRROR_ASPECT: f32 = 1.6;

/// Where the driver's eye is (for a mirror drawn with no view to aim it by).
pub(crate) fn driver_eye(p: &Player) -> DVec3 {
    if let Some((t, c)) = p.trailer_driver_camera() {
        return t.camera_world_full(c).0;
    }
    let def = &p.vehicle.ty.def;
    match def.cameras_driver.get(p.driver_camera_slot()) {
        Some(c) => {
            p.vehicle.camera_world(c).0
                + p.vehicle
                    .body_rotation()
                    .transform_vector3(p.head_offset() + p.seat)
                    .as_dvec3()
        }
        None => p.vehicle.position + DVec3::Z * 2.0,
    }
}

/// Which of the vehicle's mirrors [`render_mirrors`] draws.
#[derive(Clone, Copy, Debug)]
pub(crate) enum MirrorPick<'a> {
    /// Every mirror `view` sees (all of them with no view) but those in the list.
    All(&'a [usize]),
    /// Just one, the `k % n`-th of those `view` sees and the list leaves out (round robin, as
    /// OMSI takes its turns among the mirrors in the picture).
    Turn(usize, &'a [usize]),
    /// These mirrors, seen or not (the mirror panels': they are on the screen wherever the
    /// glass is).
    Only(&'a [usize]),
}

/// What one redraw chose and drew. The redraw budget counts the mirrors in the picture; a
/// mirror showing others takes their pictures with it, and all of those cost a draw (#4341).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MirrorDraw {
    /// Mirrors in the picture, the ones the refresh rate is shared between.
    pub(crate) seen: usize,
    /// Mirror pictures actually retaken by this call.
    pub(crate) drawn: usize,
}

/// Oversampling for a mirror's size tier: the texture must cover the glass's screen
/// footprint plus margin for filtering and for the part of the picture the glass does
/// not use. 1.75 at 1080p puts a ~200 px interior mirror in the 512 tier, a ~150 px
/// side mirror in 256-512.
const MIRROR_TIER_SS: f32 = 1.75;
/// How long a mirror's footprint must stay below the next tier down before its texture
/// shrinks (hysteresis against reallocating on every head turn). Growing is immediate.
const MIRROR_TIER_HOLD: std::time::Duration = std::time::Duration::from_millis(750);

/// The size tier for a footprint of `foot` pixels (its larger side): the next power of
/// two covering `foot * MIRROR_TIER_SS`, clamped to `[64, ceiling]`. The `mirror_size`
/// setting is the ceiling, not the size: at 2048 a cab mirror whose glass is 200 px on
/// screen is drawn at 512, not 2048.
fn mirror_tier(foot: f32, ceiling: u32) -> u32 {
    let need = foot * MIRROR_TIER_SS;
    let mut t = 64u32;
    while (t as f32) < need && t < ceiling {
        t *= 2;
    }
    t.min(ceiling).max(64)
}

/// Whether a mirror's texture may resize from `current` to `desired` now, and the
/// below-tier timestamp to keep afterwards (`MIRROR_TIER_HOLD` hysteresis): shrinking
/// waits out the hold measured from when the footprint first fell below the tier;
/// growing, staying, and a ceiling lowered under the current size apply at once and
/// clear the timestamp. `now` is passed in so the hold is testable without sleeping.
fn mirror_tier_due(
    desired: u32,
    current: u32,
    ceiling: u32,
    below_since: Option<std::time::Instant>,
    now: std::time::Instant,
) -> (bool, Option<std::time::Instant>) {
    if desired < current && current <= ceiling {
        let since = below_since.unwrap_or(now);
        if now.duration_since(since) < MIRROR_TIER_HOLD {
            (false, Some(since))
        } else {
            (true, None)
        }
    } else {
        (true, None)
    }
}

/// The polygon `points` (in perimeter order) projected into `cam` and clipped against
/// the frustum, as NDC points: empty when nothing of it is in the picture. Clipping
/// runs in homogeneous coordinates (Sutherland-Hodgman against `-w <= x, y, z <= w`),
/// so points behind the camera need no special case - the x planes together already
/// require `w >= 0` - and an edge crossing a picture corner enters the picture even
/// when every corner, the centre and the edge midpoints miss it.
fn mirror_clipped_ndc(points: &[DVec3], cam: &Camera, aspect: f32) -> Vec<glam::Vec2> {
    let vp = cam.view_proj(aspect, cam.position);
    let mut poly: Vec<glam::Vec4> = points
        .iter()
        .map(|&p| {
            let rel = (p - cam.position).as_vec3();
            vp * glam::Vec4::new(rel.x, rel.y, rel.z, 1.0)
        })
        .collect();
    let planes: [fn(glam::Vec4) -> f32; 6] = [
        |v| v.w + v.x,
        |v| v.w - v.x,
        |v| v.w + v.y,
        |v| v.w - v.y,
        |v| v.w + v.z,
        |v| v.w - v.z,
    ];
    for plane in planes {
        if poly.is_empty() {
            break;
        }
        let mut out = Vec::with_capacity(poly.len() + 1);
        let (mut prev, mut prev_d) = (*poly.last().unwrap(), plane(*poly.last().unwrap()));
        for &cur in &poly {
            let cur_d = plane(cur);
            let crossing = |da: f32, db: f32| prev.lerp(cur, da / (da - db));
            match (prev_d >= 0.0, cur_d >= 0.0) {
                (true, true) => out.push(cur),
                (true, false) => out.push(crossing(prev_d, cur_d)),
                (false, true) => {
                    out.push(crossing(prev_d, cur_d));
                    out.push(cur);
                }
                (false, false) => {}
            }
            prev = cur;
            prev_d = cur_d;
        }
        poly = out;
    }
    poly.iter()
        .filter(|v| v.w.abs() > 1e-6)
        .map(|v| glam::Vec2::new(v.x, v.y) / v.w)
        .collect()
}

/// Screen footprint (larger side, pixels) of the polygon `points` projected into `cam`
/// at `px` pixels: the bounding box of its clipped part, so a glass half off-screen
/// counts its visible part. None when the clipped polygon is empty - fully outside the
/// picture or behind the camera (clamping points instead would invent a phantom
/// height for a glass wholly to one side).
fn mirror_footprint_px(points: &[DVec3], cam: &Camera, aspect: f32, px: (u32, u32)) -> Option<f32> {
    let clipped = mirror_clipped_ndc(points, cam, aspect);
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for p in &clipped {
        x0 = x0.min(p.x);
        x1 = x1.max(p.x);
        y0 = y0.min(p.y);
        y1 = y1.max(p.y);
    }
    if clipped.is_empty() {
        return None;
    }
    let w = (x1 - x0) * 0.5 * px.0.max(1) as f32;
    let h = (y1 - y0) * 0.5 * px.1.max(1) as f32;
    let m = w.max(h);
    (m > 0.0).then_some(m)
}

/// The four corners of a mirror's glass in world space. `du`/`dv` are how far the
/// position moves across the part of the picture the glass uses, so the corners are
/// at centre ± du/2 ± dv/2 (in the leading vehicle's frame, then placed).
fn mirror_glass_corners(g: &crate::scene::MirrorGlass, pos: DVec3, rot: glam::Mat4) -> Vec<DVec3> {
    // in perimeter order: the visibility and footprint tests clip this polygon
    let mut out = Vec::with_capacity(4);
    for (su, sv) in [(-0.5f32, -0.5f32), (-0.5, 0.5), (0.5, 0.5), (0.5, -0.5)] {
        out.push(
            pos + rot
                .transform_vector3(g.centre + g.du * su + g.dv * sv)
                .as_dvec3(),
        );
    }
    out
}

/// Whether a mirror's glass actually crosses the picture of `view`: its quad clipped
/// against the frustum (`mirror_clipped_ndc`) is non-empty. The real surface, not a
/// sphere around the mirror: a sphere test kept mirrors "in view" long after their
/// glass had left the picture (a head turn down still drew the mirrors overhead),
/// because the slack of a ball around the camera's place is generous wherever the eye
/// sits close to the glass. Clipping also catches a long edge crossing a picture
/// corner when no corner, centre or edge midpoint is inside.
fn mirror_quad_in_view(quad: &[DVec3], cam: &Camera, aspect: f32) -> bool {
    !mirror_clipped_ndc(quad, cam, aspect).is_empty()
}

/// Draw the views of the vehicle's `[add_camera_reflexion]` cameras into its mirror textures,
/// those `pick` takes; the mirrors in the picture and the pictures actually redrawn.
pub(crate) fn render_mirrors(
    renderer: &mut Renderer,
    scene: &mut Scene,
    world: &scene::World,
    p: &Player,
    lighting: &omsi_render::Lighting,
    pick: MirrorPick,
    // the view being drawn: camera, its aspect and its size in pixels (the size is
    // what a mirror's glass footprint is measured in, see `apply_mirror_tiers`)
    view: Option<(Camera, f32, (u32, u32))>,
    // mirror panels on the screen: camera index and the panel's larger side in pixels
    on_screen: &[(usize, f32)],
) -> MirrorDraw {
    // (aimed from the eye of the view being drawn, as Omsi.exe aims them - from the
    // driver's without one)
    let eye = view
        .as_ref()
        .map(|v| v.0.position)
        .unwrap_or_else(|| driver_eye(p));
    // the leading vehicle's cameras, then its rear sections' (openOMSI: numbered on from the
    // last of the one in front, so a screen in the cab can show a camera on a rear door),
    // each aimed and placed in its own body
    let v = &p.vehicle;
    let mut cams: Vec<(omsi_vehicle::Camera, (DVec3, f32, f32, f32))> = Vec::new();
    let aim = |i: usize, c: &omsi_vehicle::Camera, position: DVec3, rot: glam::Mat4| {
        let c = adjusted(
            c,
            p.mirror_shifts.get(i).copied().unwrap_or([0.0; 3]),
            p.mirror_fovs.get(i).copied().unwrap_or(0.0),
        );
        mirror_view_in(
            position,
            rot,
            &c,
            eye,
            p.mirror_offsets.get(i).copied().unwrap_or([0.0; 2]),
        )
    };
    for c in &v.ty.def.cameras_reflexion {
        let c = aim(cams.len(), c, v.position, v.body_rotation());
        let at = v.camera_world_full(&c);
        cams.push((c, at));
    }
    for t in &v.trailers {
        for c in &t.ty.def.cameras_reflexion {
            let c = aim(cams.len(), c, t.position, t.body_rotation());
            let at = t.camera_world_full(&c);
            cams.push((c, at));
        }
    }
    if cams.is_empty() {
        return MirrorDraw::default();
    }
    let textures = world.mirror_textures.lock().clone();
    // small images: skip objects that would be tiny anyway (the original's
    // performance_minObjSizeRefl)
    let mut lighting = lighting.clone();
    // a mirror's small picture: nothing smaller than a few of its pixels, and nothing much
    // beyond what a mirror shows (the far distance below)
    let px = world.settings.mirror_size().max(64) as f32;
    lighting.min_obj_size = lighting.min_obj_size.max((12.0 / px).clamp(0.03, 0.09));
    // (no shadow pass of their own: the window's shadow maps are looked up, see
    // `Renderer::plan_shadow_cache`; the mirrors drawn as the Enhanced picture is show them)
    lighting.shadows = (renderer.options.mirror_shadows
        || (lighting.enhanced && renderer.options.mirror_enhanced))
        && lighting.shadows;
    // Enhanced graphics draw the mirrors with the plain shading unless they are asked to show the
    // picture's (see Renderer::render_inner), whose light is OMSI's: a night that stays a blue dusk. The window's enhanced night is
    // far darker, and the mirrors showed the street by daylight beside it. The plain light
    // is taken down with the night (the lamps keep theirs) to the enhanced picture's level.
    // (By the sun's darkness, Envir_Brightness's ramp from +6 to -6 degrees: `night` is
    // whole at sunset already, from +10 degrees on, and rain raises it by day, and the
    // mirrors were a fifth of the window's light through the whole dusk, #432.)
    if lighting.enhanced
        && !omsi_cfg::flags::OMSI_MIRROR_ENHANCED.is_set()
        && !renderer.options.mirror_enhanced
    {
        let alt = lighting.sun_dir.z.clamp(-1.0, 1.0).asin().to_degrees();
        let dark = 1.0 - ((alt + 6.0) / 12.0).clamp(0.0, 1.0);
        let k = 1.0 - MIRROR_NIGHT_DIM * dark;
        lighting.ambient *= k;
        lighting.secondary *= k;
        lighting.sun_color *= k;
        lighting.sky_color *= k;
        lighting.fog_color *= k;
        // (the plain sky dome is drawn from its day/twilight/night pictures by these
        // weights, not by the light: the mirrors showed a sky three times the window's)
        for w in lighting.sky_weights.iter_mut() {
            *w *= k;
        }
    }
    // the mirrors in the picture (all of them without a view); none in it, none redrawn (a
    // static camera's screen is somewhere else than the camera: it always takes its turn)
    // the glass candidates the model analysis noted, of which the one this bus variant
    // actually draws (see `pick_mirror_glass`): a model may carry the same mirror picture
    // on meshes under mutually exclusive [visible] variants, and the largest of those is
    // not necessarily the one on the bus - its quad sat off its screen, and only a slack
    // sphere around its centre had kept the picture updating
    let glass_cands = world.mirror_glass.lock().clone();
    // every surface this bus draws for a mirror (see `shown_mirror_glasses`): a
    // double mirror's two glasses share one slot's picture, and the picture must
    // redraw while either is in view - the largest alone (the `glass` pick below,
    // still used for the mirror's place) missed the lower glass entirely
    let glass_shown: Vec<Vec<crate::scene::MirrorGlass>> = glass_cands
        .iter()
        .map(|cands| {
            crate::scene::shown_mirror_glasses(cands, |name| {
                v.ty.program
                    .var(name)
                    .and_then(|id| v.state.vars.get(id as usize).copied())
            })
        })
        .collect();
    let glass: Vec<Option<crate::scene::MirrorGlass>> = glass_shown
        .iter()
        .map(|shown| {
            shown
                .iter()
                .max_by(|a, b| {
                    a.uv_area
                        .partial_cmp(&b.uv_area)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .cloned()
        })
        .collect();
    let (v_pos, v_rot) = (v.position, v.body_rotation());
    // each mirror's camera as it is drawn, and the place its glass is tested at
    let radius = |i: usize| cams[i].0.extra.unwrap_or(0.0).max(MIRROR_MIN_RADIUS);
    let views: Vec<Camera> = cams
        .iter()
        .map(|(c, at)| mirror_camera(*at, c, renderer))
        .collect();
    let places: Vec<DVec3> = (0..cams.len())
        .map(|i| {
            glass
                .get(i)
                .cloned()
                .flatten()
                .map(|g| v_pos + v_rot.transform_vector3(g.centre).as_dvec3())
                .unwrap_or(views[i].position)
        })
        .collect();
    // each mirror's glass in world space, where the model analysis found it (the leading
    // vehicle's frame; a rear section's mirrors have none noted - their camera sits in
    // the glass, see the sphere fallback in `in_view`)
    let quads: Vec<Vec<Vec<DVec3>>> = (0..cams.len())
        .map(|i| {
            glass_shown
                .get(i)
                .map(|shown| {
                    shown
                        .iter()
                        .map(|g| mirror_glass_corners(g, v_pos, v_rot))
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    // a mirror whose every glass candidate sits on a mesh variant this bus does not draw
    // (see `pick_mirror_glass`): its picture belongs to another variant, so it is never
    // in view - not by its (absent) quad, and not by the sphere fallback either
    let variant_hidden: Vec<bool> = (0..cams.len())
        .map(|i| {
            glass.get(i).cloned().flatten().is_none()
                && glass_cands.get(i).is_some_and(|c| !c.is_empty())
        })
        .collect();
    let in_view = |i: usize, view: &(Camera, f32)| {
        if variant_hidden[i] {
            return false;
        }
        if !quads[i].is_empty() {
            // the real surfaces: some part of any of the mirror's glasses in the picture
            quads[i]
                .iter()
                .any(|q| mirror_quad_in_view(q, &view.0, view.1))
        } else {
            // no glass geometry noted (a rear section's mirror): the mirror's camera sits
            // in its glass, a small ball there
            mirror_in_view(views[i].position, MIRROR_MIN_RADIUS, view)
        }
    };
    // Only direct-view roots may be culled. Fixed cameras, HUD panels and the
    // dependency closure below retain their original update rules.
    let hidden = if !matches!(pick, MirrorPick::Only(_)) {
        view.as_ref()
            .map(|(camera, aspect, _)| {
                let candidates: Vec<_> = textures
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        cams.get(*i).is_some_and(|c| !c.0.fixed)
                            && !on_screen.iter().any(|&(k, _)| k == *i)
                    })
                    .filter_map(|(_, texture)| *texture)
                    .collect();
                renderer.occluded_mirror_textures(scene, &candidates, camera, *aspect)
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let seen: Vec<usize> = match pick {
        MirrorPick::Only(set) => (0..cams.len()).filter(|i| set.contains(i)).collect(),
        MirrorPick::All(skip) | MirrorPick::Turn(_, skip) => (0..cams.len())
            .filter(|i| !skip.contains(i))
            .filter(|&i| {
                mirror_root_visible(
                    cams[i].0.fixed,
                    on_screen.iter().any(|&(k, _)| k == i),
                    view.as_ref().map(|v| in_view(i, &(v.0, v.1))).unwrap_or(true),
                    textures
                        .get(i)
                        .copied()
                        .flatten()
                        .is_some_and(|t| hidden.contains(&t)),
                )
            })
            .collect(),
    };
    if seen.is_empty() {
        return MirrorDraw::default();
    }
    // A mirror the picture of another holds is drawn too, and before it: the interior mirror
    // over the doors reflects the door mirrors, and looking into it left them standing still
    // until the driver stood up and looked at them - their pictures were taken for unseen
    // while the main view did not hold them, and a picture drawn before theirs showed the
    // frame before (#3043). The panels drawn every frame (`Only`) are the screen's own: they
    // bring nothing in.
    let plan = match pick {
        MirrorPick::Only(_) => seen.clone(),
        MirrorPick::All(skip) | MirrorPick::Turn(_, skip) => {
            mirror_draw_plan(&seen, skip, cams.len(), |j, i| {
                in_view(i, &(views[j], MIRROR_ASPECT))
            })
        }
    };
    // A turn that takes a mirror showing others takes them with it: their pictures are drawn
    // first, so that the mirror shows the doors as they are now and not a turn before (#3043).
    // Only a mirror in the picture takes a turn: one drawn for another is not drawn twice per
    // cycle while the mirror that shows it waits (#4341).
    let draw: Vec<usize> = match pick {
        MirrorPick::Turn(k, _) => mirror_turn_plan(&seen, &plan, k, |p, i| {
            in_view(i, &(views[p], MIRROR_ASPECT))
        }),
        _ => plan.clone(),
    };
    // Dynamic mirror sizes: each drawn mirror's texture is sized to its glass's
    // footprint on screen (the largest of: in the main view, inside another drawn
    // mirror, on a screen panel), capped at the `mirror_size` setting. Resizing
    // happens here, before any of this frame's passes are encoded. A mirror with no
    // measurement (no main view - VR, triple screen, offscreen - and no panel) keeps
    // its current size. Shrinking waits out the hysteresis below.
    {
        let ceiling = world.settings.mirror_size().clamp(64, 2048);
        let mut tier_below = world.mirror_tier_below.lock();
        for &i in &draw {
            let Some(Some(tex)) = textures.get(i).copied() else {
                continue;
            };
            let Some(size) = renderer.render_texture_size(scene, tex) else {
                continue;
            };
            let current = size.0.max(size.1);
            let footprint_in = |cam: &Camera, aspect: f32, px: (u32, u32)| {
                if quads[i].is_empty() {
                    let c = places[i];
                    let r = radius(i) as f64;
                    // the diamond around the mirror's place, in perimeter order
                    let pts = [
                        c + cam.right().as_dvec3() * r,
                        c + cam.up().as_dvec3() * r,
                        c - cam.right().as_dvec3() * r,
                        c - cam.up().as_dvec3() * r,
                    ];
                    mirror_footprint_px(&pts, cam, aspect, px)
                } else {
                    // the largest visible part of any of the mirror's glasses
                    quads[i]
                        .iter()
                        .filter_map(|q| mirror_footprint_px(q, cam, aspect, px))
                        .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                }
            };
            let mut measured: Option<f32> = None;
            let mut consider = |m: Option<f32>| {
                if let Some(m) = m.filter(|m| *m > 0.0) {
                    measured = Some(measured.map_or(m, |x: f32| x.max(m)));
                }
            };
            for &(k, panel_px) in on_screen {
                if k == i {
                    consider(Some(panel_px));
                }
            }
            if let Some((cam, aspect, px)) = &view {
                consider(footprint_in(cam, *aspect, *px));
            }
            // inside another drawn mirror (the interior mirror showing the door ones):
            // that picture's size is where this glass is seen there
            for &j in &draw {
                if j == i {
                    continue;
                }
                let Some(Some(tj)) = textures.get(j).copied() else {
                    continue;
                };
                let Some(sz) = renderer.render_texture_size(scene, tj) else {
                    continue;
                };
                consider(footprint_in(&views[j], MIRROR_ASPECT, sz));
            }
            let Some(foot) = measured else {
                continue;
            };
            let desired = mirror_tier(foot, ceiling);
            if tier_below.len() <= i {
                tier_below.resize(i + 1, None);
            }
            let (due, since) = mirror_tier_due(
                desired,
                current,
                ceiling,
                tier_below[i],
                std::time::Instant::now(),
            );
            tier_below[i] = since;
            if !due {
                continue;
            }
            if desired != current && renderer.resize_render_texture(scene, tex, desired) {
                log::info!(
                    "mirror {i}: texture {current} -> {desired} (glass footprint {foot:.0} px, ceiling {ceiling})"
                );
            }
        }
        drop(tier_below);
        // The small-object threshold follows the largest tier drawn: one `Lighting`
        // serves the whole batch, so following the smallest tier would cull objects
        // out of a large mirror for a small one's sake. A small mirror meanwhile
        // keeps drawing sub-pixel objects - a cost, never a wrong picture.
        if let Some(px) = draw
            .iter()
            .filter_map(|&i| textures.get(i).copied().flatten())
            .filter_map(|t| renderer.render_texture_size(scene, t))
            .map(|s| s.0.max(s.1))
            .max()
        {
            lighting.min_obj_size = lighting
                .min_obj_size
                .max((12.0 / px as f32).clamp(0.03, 0.09));
        }
    }
    let mut drawn = 0;
    let mut batch: Vec<(omsi_render::TextureId, omsi_render::Camera)> = Vec::new();
    for &i in &draw {
        let Some(Some(tex)) = textures.get(i) else {
            continue;
        };
        batch.push((*tex, views[i]));
        drawn += 1;
    }
    // One broadphase for the batch (see `Renderer::render_to_textures`): the mirrors'
    // frustums overlap heavily, and culling the whole scene per mirror was the cost.
    renderer.render_to_textures(scene, &batch, &lighting, MIRROR_ASPECT);
    MirrorDraw {
        seen: seen.len(),
        drawn,
    }
}

/// A mirror's camera as it is drawn: the reflection camera's eye and aim (`mirror_view_in`),
/// the file's field of view, and the clipping of Omsi.exe's reflection pass (0x6f68a8: near
/// 0.1 m, far 100 km). Ours cut at 0.3 m and 450 m: what is close to an inside mirror's
/// camera - a handrail, the driver's head - vanished, and the street behind ended at the next
/// junction. The far end is the objects' own reach here, as in the main view.
fn mirror_camera(
    at: (DVec3, f32, f32, f32),
    c: &omsi_vehicle::Camera,
    renderer: &Renderer,
) -> Camera {
    let (eye, yaw, pitch, roll) = at;
    Camera {
        position: eye,
        yaw,
        pitch: pitch.clamp(-89.0, 89.0),
        roll,
        fov_deg: if c.fov > 1.0 { c.fov } else { 50.0 },
        near: 0.1,
        far: if renderer.options.max_obj_dist > 0.0 {
            renderer.options.max_obj_dist.clamp(450.0, 6000.0)
        } else {
            3000.0
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera {
            position: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 3000.0,
        }
    }

    /// The world point that projects to NDC `(x, y)` at the given forward distance:
    /// with yaw 0 the camera looks along +y, `right()` is +x and `up()` is +z.
    fn at_ndc(cam: &Camera, x: f32, y: f32, dist: f32) -> DVec3 {
        let tan_y = (cam.fov_deg.to_radians() * 0.5).tan();
        cam.position
            + cam.forward().as_dvec3() * dist as f64
            + cam.right().as_dvec3() * (x * dist * tan_y) as f64
            + cam.up().as_dvec3() * (y * dist * tan_y) as f64
    }

    #[test]
    fn a_glass_wholly_left_of_the_picture_has_no_footprint() {
        let cam = camera();
        let quad: Vec<DVec3> = [(-3.0, -0.5), (-3.0, 0.5), (-2.0, 0.5), (-2.0, -0.5)]
            .iter()
            .map(|&(x, y)| at_ndc(&cam, x, y, 10.0))
            .collect();
        assert!(!mirror_quad_in_view(&quad, &cam, 1.0));
        assert_eq!(mirror_footprint_px(&quad, &cam, 1.0, (1000, 1000)), None);
    }

    #[test]
    fn a_long_edge_crossing_the_corner_puts_the_glass_in_view() {
        let cam = camera();
        // a thin strip whose long edge enters the picture through the left side
        // and leaves through the top, across the top-left corner: every corner,
        // the centre and the edge midpoints are outside the NDC box, but the
        // strip itself crosses the corner
        let quad: Vec<DVec3> = [(-1.3, 0.575), (2.8, 4.075), (2.671, 4.227), (-1.429, 0.727)]
            .iter()
            .map(|&(x, y)| at_ndc(&cam, x, y, 10.0))
            .collect();
        assert!(mirror_quad_in_view(&quad, &cam, 1.0));
        assert!(mirror_footprint_px(&quad, &cam, 1.0, (1000, 1000)).is_some());
    }

    #[test]
    fn a_glass_behind_the_camera_is_not_in_view() {
        let cam = camera();
        let quad: Vec<DVec3> = [(-0.5, -0.5), (-0.5, 0.5), (0.5, 0.5), (0.5, -0.5)]
            .iter()
            .map(|&(x, y)| at_ndc(&cam, x, y, -10.0))
            .collect();
        assert!(!mirror_quad_in_view(&quad, &cam, 1.0));
        assert_eq!(mirror_footprint_px(&quad, &cam, 1.0, (1000, 1000)), None);
    }

    #[test]
    fn a_half_visible_glass_counts_its_visible_half() {
        let cam = camera();
        let quad: Vec<DVec3> = [(-2.0, -0.5), (-2.0, 0.5), (0.0, 0.5), (0.0, -0.5)]
            .iter()
            .map(|&(x, y)| at_ndc(&cam, x, y, 10.0))
            .collect();
        // clipped bbox x -1..0, y -0.5..0.5: the larger side is half the width
        let foot = mirror_footprint_px(&quad, &cam, 1.0, (1000, 1000)).unwrap();
        assert!((foot - 500.0).abs() < 1.0, "footprint {foot}");
    }

    #[test]
    fn a_tier_covers_the_footprint_with_oversampling() {
        // 36 px * 1.75 = 63 still fits the 64 tier; 37 px needs the next one
        assert_eq!(mirror_tier(0.0, 2048), 64);
        assert_eq!(mirror_tier(36.0, 2048), 64);
        assert_eq!(mirror_tier(37.0, 2048), 128);
        // a ~200 px cab glass lands in the 512 tier, not at the ceiling
        assert_eq!(mirror_tier(200.0, 2048), 512);
        assert_eq!(mirror_tier(200.0, 256), 256, "the ceiling caps the tier");
        // a ceiling that is not a power of two caps exactly, never above it
        assert_eq!(mirror_tier(400.0, 1000), 1000);
        assert_eq!(mirror_tier(100_000.0, 1024), 1024);
    }

    #[test]
    fn a_shrink_waits_out_the_hold_but_growing_does_not() {
        let t0 = std::time::Instant::now();
        let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
        // first sight below the tier: not due, and the hold starts now
        assert_eq!(mirror_tier_due(128, 256, 2048, None, t0), (false, Some(t0)));
        // still below at 749 ms: not due, timestamp kept
        assert_eq!(
            mirror_tier_due(128, 256, 2048, Some(t0), at(749)),
            (false, Some(t0))
        );
        // at the hold's end the shrink applies and the timestamp clears
        assert_eq!(
            mirror_tier_due(128, 256, 2048, Some(t0), at(750)),
            (true, None)
        );
        // growing applies at once and clears any pending shrink
        assert_eq!(mirror_tier_due(512, 256, 2048, Some(t0), t0), (true, None));
        // staying applies at once (a no-op resize) and clears the timestamp
        assert_eq!(mirror_tier_due(256, 256, 2048, Some(t0), t0), (true, None));
        // a ceiling lowered under the current size: shrink at once, no hold
        assert_eq!(mirror_tier_due(256, 2048, 256, Some(t0), t0), (true, None));
    }
}
