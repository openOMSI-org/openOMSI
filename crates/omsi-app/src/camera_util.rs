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
        return t.camera_world_full(&c).0;
    }
    match p.front_driver_camera() {
        Some(c) => {
            p.vehicle.camera_world(&c).0
                + p.vehicle
                    .body_rotation()
                    .transform_vector3(p.head_offset() + p.seat_now())
                    .as_dvec3()
        }
        None => p.vehicle.position + DVec3::Z * 2.0,
    }
}

/// How far from the eye the mirrors of the scenery objects are drawn (m).
const SCENERY_MIRROR_RANGE: f64 = 100.0;
/// How many of them are redrawn at a call (the rest take their turn at the next ones).
const SCENERY_MIRRORS_PER_CALL: usize = 2;

/// The scenery mirrors drawn for a view of the picture (`view`: the camera and the aspect; none
/// for a split or a headset's, where every mirror in range is drawn) from `eye`, with the
/// window's `lighting` as the mirrors take it. Whoever the camera belongs to - the bus's cab, a
/// free or an outside camera far from any vehicle: the mirrors do not wait for a bus.
pub(crate) fn render_scenery_mirrors_from(
    renderer: &mut Renderer,
    scene: &mut Scene,
    world: &scene::World,
    lighting: &omsi_render::Lighting,
    eye: DVec3,
    view: Option<&(Camera, f32)>,
) -> usize {
    if world.scenery_mirrors.lock().is_empty() {
        return 0;
    }
    let lit = small_picture(renderer, lighting, world.settings.mirror_size().max(64) as f32);
    render_scenery_mirrors(renderer, scene, world, &lit, eye, view)
}

/// Draw the mirrors of the scenery objects (`[add_camera_reflexion]` of a `.sco`) near the
/// eye: those within `SCENERY_MIRROR_RANGE` and in the picture of `view`, the nearest of each
/// object type (the type's mirror texture is one), a couple at a call in turn. A mirror's
/// camera is aimed as a vehicle's is, by the eye's ray reflected in the glass's face. Returns
/// how many it drew.
fn render_scenery_mirrors(
    renderer: &mut Renderer,
    scene: &mut Scene,
    world: &scene::World,
    lighting: &omsi_render::Lighting,
    eye: DVec3,
    view: Option<&(Camera, f32)>,
) -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TURN: AtomicUsize = AtomicUsize::new(0);
    let list = world.scenery_mirrors.lock().clone();
    let textures = world.scenery_mirror_textures.lock().clone();
    let mut near: Vec<(f64, &scene::SceneryMirror)> = list
        .iter()
        .map(|m| ((m.pos - eye).length(), m))
        .filter(|(d, m)| *d < SCENERY_MIRROR_RANGE && textures.contains_key(&(m.type_key, m.index)))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut taken = std::collections::HashSet::new();
    let mut ready = Vec::new();
    for (_, m) in near {
        if !taken.insert((m.type_key, m.index)) {
            continue;
        }
        let c = mirror_view_in(m.pos, m.xf, &m.camera, eye, [0.0; 2]);
        let at = camera_in_frame(m.pos, m.xf, &c);
        if view.is_some_and(|v| {
            !mirror_in_view(
                at.0,
                m.camera.extra.unwrap_or(0.0).max(MIRROR_MIN_RADIUS),
                v,
            )
        }) {
            continue;
        }
        ready.push((m, c, at));
    }
    if ready.is_empty() {
        return 0;
    }
    let first = TURN.fetch_add(SCENERY_MIRRORS_PER_CALL, Ordering::Relaxed);
    let count = SCENERY_MIRRORS_PER_CALL.min(ready.len());
    for k in 0..count {
        let (m, c, (pos, yaw, pitch, roll)) = &ready[(first + k) % ready.len()];
        let Some(tex) = textures.get(&(m.type_key, m.index)) else {
            continue;
        };
        let cam = Camera {
            position: *pos,
            yaw: *yaw,
            pitch: pitch.clamp(-89.0, 89.0),
            roll: *roll,
            fov_deg: if c.fov > 1.0 { c.fov } else { 50.0 },
            near: 0.1,
            far: if renderer.options.max_obj_dist > 0.0 {
                renderer.options.max_obj_dist.clamp(450.0, 6000.0)
            } else {
                3000.0
            },
        };
        renderer.render_to_texture(scene, *tex, &cam, lighting, MIRROR_ASPECT);
    }
    count
}

/// Which of the vehicle's mirrors [`render_mirrors`] draws.
#[derive(Clone, Copy, Debug)]
pub(crate) enum MirrorPick<'a> {
    /// Every mirror `view` sees (all of them with no view) but those in the list.
    All(&'a [usize]),
    /// A bounded batch of the oldest visible mirrors and their dependencies.
    Turns { budget: usize, skip: &'a [usize] },
    /// These mirrors, seen or not (the mirror panels': they are on the screen wherever the
    /// glass is).
    Only(&'a [usize]),
}

/// What one redraw chose and drew.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MirrorDraw {
    /// Mirrors in the picture, the ones the refresh rate is shared between.
    pub(crate) seen: usize,
    /// Pictures a round of them takes, with the mirrors they show.
    pub(crate) planned: usize,
    /// Mirror pictures actually retaken by this call.
    pub(crate) drawn: usize,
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
    let px = world.settings.mirror_size().max(64) as f32;
    let mut lighting = small_picture(renderer, lighting, px);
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
    // each mirror's shown glasses, where the model analysis found them (in the leading
    // vehicle's frame; a rear section's mirrors have none noted - their camera sits in
    // the glass, see the sphere fallback in `in_view`)
    let glasses: Vec<Vec<crate::scene::MirrorGlass>> = (0..cams.len())
        .map(|i| glass_shown.get(i).cloned().unwrap_or_default())
        .collect();
    let glass_uv: Vec<Vec<(f32, f32)>> = glass_shown
        .iter()
        .map(|shown| shown.iter().map(|g| (g.uv_w, g.uv_h)).collect())
        .collect();
    // a mirror whose every glass candidate sits on a mesh variant this bus does not draw
    // (see `pick_mirror_glass`): its picture belongs to another variant, so it is never
    // in view - not by its (absent) glass, and not by the sphere fallback either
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
        if !glasses[i].is_empty() {
            // the real surfaces: some part of any of the mirror's glasses in the picture
            glasses[i]
                .iter()
                .any(|g| mirror_glass_in_view(g, v_pos, v_rot, &view.0, view.1))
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
        MirrorPick::All(skip) | MirrorPick::Turns { skip, .. } => (0..cams.len())
            .filter(|i| !skip.contains(i))
            .filter(|&i| {
                mirror_root_visible(
                    cams[i].0.fixed,
                    on_screen.iter().any(|&(k, _)| k == i),
                    view.as_ref()
                        .map(|v| in_view(i, &(v.0, v.1)))
                        .unwrap_or(true),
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
    let mut plan = match pick {
        MirrorPick::Only(_) => seen.clone(),
        MirrorPick::All(skip) | MirrorPick::Turns { skip, .. } => {
            mirror_draw_plan(&seen, skip, cams.len(), |j, i| {
                in_view(i, &(views[j], MIRROR_ASPECT))
            })
        }
    };
    plan.retain(|&i| {
        textures
            .get(i)
            .copied()
            .flatten()
            .is_some_and(|tex| renderer.render_texture_size(scene, tex).is_some())
    });
    let mut refresh = world.mirror_refresh.lock();
    refresh.prepare(p.uid, cams.len());
    let draw = match pick {
        MirrorPick::Turns { budget, .. } => refresh.choose(plan.clone(), budget),
        _ => plan.clone(),
    };
    // Dynamic mirror sizes: each drawn mirror's texture is sized to its glass's
    // footprint on screen, capped at the `mirror_size` setting.
    let radii: Vec<f32> = (0..cams.len()).map(|i| radius(i)).collect();
    apply_mirror_tiers(
        renderer,
        scene,
        world,
        &draw,
        &plan,
        &textures,
        &glasses,
        v_pos,
        v_rot,
        &glass_uv,
        &places,
        &views,
        &radii,
        &view,
        on_screen,
        &mut lighting,
    );
    let batch: Vec<_> = draw
        .iter()
        .filter_map(|&i| Some((textures.get(i).copied().flatten()?, views[i])))
        .collect();
    // One broadphase for the batch (see `Renderer::render_to_textures`): the mirrors'
    // frustums overlap heavily, and culling the whole scene per mirror was the cost.
    renderer.render_to_textures(scene, &batch, &lighting, MIRROR_ASPECT);
    for i in draw {
        refresh.record(i);
    }
    MirrorDraw {
        seen: seen.len(),
        planned: plan.len(),
        drawn: batch.len(),
    }
}

/// Size each drawn mirror's texture to its glass's footprint (see the call in
/// `render_mirrors`), and follow the largest tier drawn with the small-object
/// threshold.
#[allow(clippy::too_many_arguments)]
fn apply_mirror_tiers(
    renderer: &mut Renderer,
    scene: &mut Scene,
    world: &scene::World,
    draw: &[usize],
    visible_plan: &[usize],
    textures: &[Option<omsi_render::TextureId>],
    glasses: &[Vec<crate::scene::MirrorGlass>],
    pos: DVec3,
    rot: glam::Mat4,
    glass_uv: &[Vec<(f32, f32)>],
    places: &[DVec3],
    views: &[Camera],
    radii: &[f32],
    view: &Option<(Camera, f32, (u32, u32))>,
    on_screen: &[(usize, f32)],
    lighting: &mut omsi_render::Lighting,
) {
    // No primary measurement -> no shrink (see `mirror_desired_tier`).
    let ceiling = world.settings.mirror_size().clamp(64, 2048);
    let mut tier_below = world.mirror_tier_below.lock();
    for &i in draw {
        let Some(Some(tex)) = textures.get(i).copied() else {
            continue;
        };
        let Some(size) = renderer.render_texture_size(scene, tex) else {
            continue;
        };
        let current = size.0.max(size.1);
        // Texture need in `cam`, per glass by UV share (sphere: footprint).
        let need_in = |cam: &Camera, aspect: f32, px: (u32, u32)| -> Option<f32> {
            if glasses[i].is_empty() {
                let c = places[i];
                let r = radii[i] as f64;
                let pts = [
                    c + cam.right().as_dvec3() * r,
                    c + cam.up().as_dvec3() * r,
                    c - cam.right().as_dvec3() * r,
                    c - cam.up().as_dvec3() * r,
                ];
                mirror_footprint_px(&pts, cam, aspect, px).map(|(w, h)| w.max(h))
            } else {
                glasses[i]
                    .iter()
                    .zip(glass_uv.get(i).map_or(&[][..], |v| v))
                    .filter_map(|(g, &(uw, uh))| {
                        mirror_glass_footprint_px(g, pos, rot, cam, aspect, px)
                            .map(|(w, h)| mirror_need(w, h, uw, uh))
                    })
                    .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            }
        };
        let mut primary_need: Option<f32> = None;
        let consider = |slot: &mut Option<f32>, m: Option<f32>| {
            if let Some(m) = m.filter(|m| *m > 0.0) {
                *slot = Some(slot.map_or(m, |x: f32| x.max(m)));
            }
        };
        for &(k, panel_px) in on_screen {
            if k == i {
                consider(&mut primary_need, Some(panel_px));
            }
        }
        if let Some((cam, aspect, px)) = &view {
            consider(&mut primary_need, need_in(cam, *aspect, *px));
        }
        let mut other: Option<f32> = None;
        // A consumer can sample this texture even if its own redraw is scheduled
        // on a later frame. Its footprint still constrains the tier.
        for &j in visible_plan {
            if j == i {
                continue;
            }
            let Some(Some(tj)) = textures.get(j).copied() else {
                continue;
            };
            let Some(sz) = renderer.render_texture_size(scene, tj) else {
                continue;
            };
            consider(&mut other, need_in(&views[j], MIRROR_ASPECT, sz));
        }
        let other_need = other.unwrap_or(0.0);
        let Some(desired) = mirror_desired_tier(
            primary_need,
            other_need,
            current,
            ceiling,
            glasses[i].is_empty(),
        ) else {
            if tier_below.len() <= i {
                tier_below.resize(i + 1, None);
            }
            tier_below[i] = None;
            continue;
        };
        let foot = primary_need.unwrap_or(0.0).max(other_need);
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

/// The window's lighting for a small picture of `px` pixels: nothing smaller than a few of its
/// pixels, and nothing much beyond what a mirror shows (the far distance below).
pub(crate) fn small_picture(
    renderer: &Renderer,
    lighting: &omsi_render::Lighting,
    px: f32,
) -> omsi_render::Lighting {
    let mut lighting = lighting.clone();
    lighting.min_obj_size = lighting.min_obj_size.max((12.0 / px).clamp(0.03, 0.09));
    // (no shadow pass of their own: the window's shadow maps are looked up, see
    // `Renderer::plan_shadow_cache`; the mirrors drawn as the Enhanced picture is show them)
    lighting.shadows = (renderer.options.mirror_shadows
        || (lighting.enhanced && !lighting.plain && renderer.options.mirror_enhanced))
        && lighting.shadows;
    lighting
}

/// A mirror's camera as it is drawn: the reflection camera's eye and aim (`mirror_view_in`),
/// the file's field of view, and the clipping of Omsi.exe's reflection pass (0x6f68a8: near
/// 0.1 m, far 100 km). Ours cut at 0.3 m and 450 m: what is close to an inside mirror's
/// camera - a handrail, the driver's head - vanished, and the street behind ended at the next
/// junction. The far end is the objects' own reach here, as in the main view.
pub(crate) fn mirror_camera(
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
