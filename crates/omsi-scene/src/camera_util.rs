//! Camera geometry: the map's default camera, the ray under a window pixel and the angle of
//! a pixel, how far the outside camera may orbit, picking's bounding test, and where a
//! mirror's camera looks (as Omsi.exe aims it) and whether a view sees it.

use crate::World;
use glam::{DVec3, Vec3};
use omsi_render::Camera;

/// Default camera from `[mapcam]`: tile x, tile y, x, z, y, yaw, pitch, distance.
pub fn default_camera(world: &World) -> Camera {
    let mc = &world.global.map_cam;
    if mc.len() >= 8 {
        let tx = mc[0];
        let ty = mc[1];
        let x = tx * omsi_map::tile_size() + mc[2];
        let z = mc[3];
        let y = ty * omsi_map::tile_size() + mc[4];
        let yaw = mc[5] as f32;
        let pitch = mc[6] as f32;
        let dist = mc[7] as f32;
        let mut cam = Camera {
            position: DVec3::new(x, y, z),
            yaw,
            pitch,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 6000.0,
        };
        // the editor camera orbits the point at `dist`; step back along the view direction
        cam.position -= (cam.forward() * dist).as_dvec3();
        cam.position.z = cam.position.z.max(z + 5.0);
        cam
    } else {
        Camera {
            position: DVec3::new(150.0, 150.0, 60.0),
            yaw: 0.0,
            pitch: -20.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 6000.0,
        }
    }
}

/// Can the ray from `o` along `dir` (vehicle frame) come near mesh `i` of the type, posed
/// by `xf`? `widen` is the extra angle (radians) of the rays spread around it. The hover
/// test cast a ray at every triangle of the whole bus each frame - 0.7 ms of the main
/// thread on a fast machine, three times that on a slow one - while the mouse was over
/// nothing; a sphere per mesh passes most of them by.
pub fn ray_may_hit(
    ty: &omsi_sim::VehicleType,
    i: usize,
    xf: &glam::Mat4,
    o: Vec3,
    dir: Vec3,
    widen: f32,
) -> bool {
    let Some(&(c, r)) = ty.mesh_bounds.get(i) else {
        return true;
    };
    if r <= 0.0 {
        return true;
    }
    let scale = xf
        .x_axis
        .truncate()
        .length()
        .max(xf.y_axis.truncate().length())
        .max(xf.z_axis.truncate().length());
    let c = xf.transform_point3(c);
    let r = r * scale + (c - o).length() * widen + 0.01;
    omsi_geometry::ray_near_sphere(o, dir.normalize_or_zero(), c, r)
}

/// How far the outside camera sits from the bus: at the start, and the nearest and
/// farthest the wheel or +/- take it. The old 18 m default with a 200 m maximum was a
/// helicopter view; a bus is 11 m long and reads best from ten.
pub const ORBIT_DEFAULT: f32 = 10.0;

pub const ORBIT_MIN: f32 = 3.5;

pub const ORBIT_MAX: f32 = 40.0;

/// The angle one pixel subtends vertically, so that a pick tolerance can be stated in
/// pixels and mean the same at any window size or field of view.
pub fn pixel_angle(cam: &Camera, height: f32) -> f32 {
    2.0 * (cam.fov_deg.to_radians() * 0.5).tan() / height.max(1.0)
}

/// World-space ray through a window pixel: (camera position, unit direction).
pub fn cursor_ray(cam: &Camera, x: f32, y: f32, w: f32, h: f32) -> (DVec3, Vec3) {
    let (_, d) = cam.ray(
        x / w * 2.0 - 1.0,
        1.0 - y / h * 2.0,
        w / h.max(1.0),
        cam.position,
    );
    (cam.position, d)
}

/// Whether a mirror is in the picture of `view` (camera and aspect): its camera's place as
/// a sphere of the `[add_camera_reflexion_2]` radius (a point for `[add_camera_reflexion]`)
/// against the view's frustum, as Omsi.exe tests it (0x6f611f, 0x7f41ac) before it redraws
/// a mirror.
pub fn mirror_in_view(eye: DVec3, radius: f32, view: &(Camera, f32)) -> bool {
    let (cam, aspect) = view;
    let d = (eye - cam.position).as_vec3();
    let f = cam.forward();
    let (r, u) = (cam.right(), cam.up());
    let z = d.dot(f);
    if z < -radius {
        return false;
    }
    let tan_y = (cam.fov_deg.to_radians() * 0.5).tan();
    let tan_x = tan_y * aspect;
    let slack_x = radius * (1.0 + tan_x * tan_x).sqrt();
    let slack_y = radius * (1.0 + tan_y * tan_y).sqrt();
    d.dot(r).abs() <= z.max(0.0) * tan_x + slack_x && d.dot(u).abs() <= z.max(0.0) * tan_y + slack_y
}

/// The mirrors to draw and the order to draw them in: `seen`, plus every mirror `shows(j, i)`
/// (the picture of mirror `j` holds mirror `i`'s glass, or its camera) among the `count` of
/// the vehicle, but none of `skip` - and the mirrors a drawn mirror shows come first, because
/// a picture drawn before the mirror it shows would show the frame before.
///
/// A mirror reflected in another is drawn then although the main view does not hold it: the
/// interior mirror over the doors shows the door mirrors, and looking into it left them
/// standing still until they were looked at directly (#3043). One level only - a mirror shown
/// by a mirror shown by another waits for its turn like any other.
pub fn mirror_draw_plan(
    seen: &[usize],
    skip: &[usize],
    count: usize,
    mut shows: impl FnMut(usize, usize) -> bool,
) -> Vec<usize> {
    let mut plan: Vec<usize> = seen.to_vec();
    let direct = plan.len();
    for k in 0..direct {
        let j = seen[k];
        for i in 0..count {
            if i == j || plan.contains(&i) || skip.contains(&i) {
                continue;
            }
            if shows(j, i) {
                plan.push(i);
            }
        }
    }
    // (what a mirror of the plan shows goes before it; the order of the rest stays as it was)
    let keys: Vec<u8> = plan
        .iter()
        .map(|&i| u8::from(!plan.iter().any(|&j| j != i && shows(j, i))))
        .collect();
    let mut order: Vec<usize> = (0..plan.len()).collect();
    order.sort_by_key(|&k| keys[k]);
    order.into_iter().map(|k| plan[k]).collect()
}

/// The mirrors drawn in one turn: the ones of `plan` held by the chosen mirror, then that
/// mirror. The turn is taken by the mirror of `seen` - the mirrors in the picture - drawn the
/// longest ago (`last`: the turn each mirror was last drawn in), and not by the mirrors
/// `mirror_draw_plan` added for them: those are drawn with the mirror that shows them and must
/// not take a turn of their own as well (#4341). Picking `seen[k % seen.len()]` instead starved
/// a mirror whose glass came in and out of the picture: at the edge of the screen it lost
/// most of its turns, and one in view every other frame none at all (#4354).
pub fn mirror_turn_plan(
    seen: &[usize],
    plan: &[usize],
    last: &[usize],
    holds: impl Fn(usize, usize) -> bool,
) -> Vec<usize> {
    let mut draw = Vec::new();
    let Some(&picked) = seen
        .iter()
        .min_by_key(|&&i| last.get(i).copied().unwrap_or(0))
    else {
        return draw;
    };
    for &i in plan {
        if i != picked && holds(picked, i) {
            draw.push(i);
        }
    }
    draw.push(picked);
    draw
}

/// Mirror turns a second: each mirror in the picture (`seen`) at most `max_hz`, and `pictures`
/// a second in all with the mirrors they show (`planned` a round), a cap with no floor. A turn
/// costs one: those it brings along are paid for by fewer turns, not by its own.
pub fn mirror_turn_rate(seen: usize, planned: usize, pictures: f32, max_hz: f32) -> f32 {
    let seen = seen.max(1) as f32;
    (pictures * seen / (planned as f32).max(seen)).min(max_hz * seen)
}

/// The pictures one turn of each mirror of `seen` takes, together: as `mirror_turn_plan` draws
/// them, counting only the mirrors with a picture.
pub fn mirror_round_pictures(
    seen: &[usize],
    plan: &[usize],
    holds: impl Fn(usize, usize) -> bool,
    pictured: impl Fn(usize) -> bool,
) -> usize {
    seen.iter()
        .map(|&j| {
            plan.iter()
                .filter(|&&i| (i == j || holds(j, i)) && pictured(i))
                .count()
        })
        .sum()
}

/// A mirror's camera as Omsi.exe aims it, every frame (0x6f6468 -> 0x7ed0e8): the yaw and
/// pitch of an `[add_camera_reflexion]` are not where it looks but which way the mirror's
/// face is turned - (cos p sin y, cos p cos y, sin p) in the vehicle's frame (0x7edfd0); the
/// ray from the eye of the view being drawn to the mirror is reflected in that face, and the
/// camera looks along the reflection (yaw 90 - atan2(forward, right) and its elevation) from
/// the mirror - what a mirror shows whoever looks into it. `off` is the player's own turn of
/// the mirror (Ctrl+Alt+arrows), which turns the face. (The yaw was turned round instead,
/// which happened to fit a mirror facing straight back at the driver and no other: the left
/// mirrors, the kerb-side blind-spot mirrors and the door monitors of many buses looked into
/// the saloon or at the sky.)
pub fn mirror_view(
    v: &omsi_sim::VehicleInstance,
    c: &omsi_vehicle::Camera,
    eye: DVec3,
    off: [f32; 2],
) -> omsi_vehicle::Camera {
    mirror_view_in(v.position, v.body_rotation(), c, eye, off)
}

/// [`mirror_view`] for a camera of a body at `position`, turned by `rot` (a rear section's).
/// A `[add_camera_reflexion_static]` camera (`fixed`) is no mirror: it looks along its own
/// yaw and pitch (and the player's turn of it), wherever the eye is.
pub fn mirror_view_in(
    position: DVec3,
    rot: glam::Mat4,
    c: &omsi_vehicle::Camera,
    eye: DVec3,
    off: [f32; 2],
) -> omsi_vehicle::Camera {
    if c.fixed {
        return omsi_vehicle::Camera {
            yaw: c.yaw + off[0],
            pitch: (c.pitch + off[1]).clamp(-89.0, 89.0),
            ..c.clone()
        };
    }
    let at = position
        + rot
            .transform_point3(glam::Vec3::new(c.pos[0], c.pos[1], c.pos[2]))
            .as_dvec3();
    let d = rot.inverse().transform_vector3((at - eye).as_vec3());
    let Some(d) = d.try_normalize() else {
        return c.clone();
    };
    let (y, p) = (
        (c.yaw + off[0]).to_radians(),
        (c.pitch + off[1]).to_radians(),
    );
    let m = glam::Vec3::new(p.cos() * y.sin(), p.cos() * y.cos(), p.sin());
    let r = d - m * (2.0 * d.dot(m));
    omsi_vehicle::Camera {
        yaw: r.x.atan2(r.y).to_degrees(),
        pitch: mirror_pitch_deg(r),
        ..c.clone()
    }
}

/// The pitch Omsi.exe gives a mirror camera looking along `r` (0x7efc60, arcsine 0x45a3d4):
/// the arcsine of the rise over the run on the ground, kept within [-1, 1] - so 30 degrees
/// down looks 35.26 degrees down, and from 45 degrees down on straight down. (The elevation
/// of `r` itself turned the Lion's City's corner mirror up to the saloon from the kerb.)
fn mirror_pitch_deg(r: glam::Vec3) -> f32 {
    let run = r.x.hypot(r.y).max(f32::MIN_POSITIVE);
    (r.z / run).clamp(-1.0, 1.0).asin().to_degrees()
}

/// A mirror camera as the player has set it: moved by a shift (bus frame, m) and with
/// `dfov` degrees added to its field of view (a mirror that gives none draws with 50).
pub fn adjusted(c: &omsi_vehicle::Camera, s: [f32; 3], dfov: f32) -> omsi_vehicle::Camera {
    let fov = if dfov.abs() > 0.01 {
        (if c.fov > 1.0 { c.fov } else { 50.0 } + dfov).clamp(8.0, 110.0)
    } else {
        c.fov
    };
    omsi_vehicle::Camera {
        pos: [c.pos[0] + s[0], c.pos[1] + s[1], c.pos[2] + s[2]],
        fov,
        ..c.clone()
    }
}

/// A fresh occlusion proof removes only a direct-view root. Forced camera screens
/// and HUD panels keep updating independently of the mirror glass's visibility.
pub fn mirror_root_visible(fixed: bool, panel: bool, in_view: bool, hidden: bool) -> bool {
    fixed || panel || (in_view && !hidden)
}

/// Oversampling for a mirror's size tier: the texture must cover the glass's screen
/// footprint plus margin for filtering and for the part of the picture the glass does
/// not use. 1.75 at 1080p puts a ~200 px interior mirror in the 512 tier, a ~150 px
/// side mirror in 256-512.
const MIRROR_TIER_SS: f32 = 1.75;
/// How long a mirror's footprint must stay below the next tier down before its texture
/// shrinks (hysteresis against reallocating on every head turn). Growing is immediate.
const MIRROR_TIER_HOLD: std::time::Duration = std::time::Duration::from_millis(750);

/// Texture size a `foot_w` x `foot_h` footprint needs when the glass uses UV
/// extents `uv_w` x `uv_h`: `max(foot_w/uv_w, foot_h/uv_h)`. Unknown coverage
/// (extent <= 0) is INFINITY.
pub fn mirror_need(foot_w: f32, foot_h: f32, uv_w: f32, uv_h: f32) -> f32 {
    if uv_w <= 0.0 || uv_h <= 0.0 {
        return f32::INFINITY;
    }
    (foot_w / uv_w).max(foot_h / uv_h)
}

/// The size tier for a texture need of `need` pixels: the next power of two
/// covering `need * MIRROR_TIER_SS`, clamped to `[64, ceiling]`. The
/// `mirror_size` setting is the ceiling, not the size: at 2048 a cab mirror
/// whose glass is 200 px on screen (using the whole picture) is drawn at 512,
/// not 2048.
pub fn mirror_tier(need: f32, ceiling: u32) -> u32 {
    let need = need * MIRROR_TIER_SS;
    let mut t = 64u32;
    while (t as f32) < need && t < ceiling {
        t *= 2;
    }
    t.min(ceiling).max(64)
}

/// Desired tier from measured needs, or None: without a primary need (main
/// view or panel) there is no resize at all. Unknown UV coverage never shrinks.
pub fn mirror_desired_tier(
    primary_need: Option<f32>,
    other_need: f32,
    current: u32,
    ceiling: u32,
    uv_unknown: bool,
) -> Option<u32> {
    let desired = mirror_tier(primary_need?.max(other_need), ceiling);
    Some(if uv_unknown {
        desired.max(current)
    } else {
        desired
    })
}

/// Whether a mirror's texture may resize from `current` to `desired` now, and the
/// below-tier timestamp to keep afterwards (`MIRROR_TIER_HOLD` hysteresis): shrinking
/// waits out the hold measured from when the footprint first fell below the tier;
/// growing, staying, and a ceiling lowered under the current size apply at once and
/// clear the timestamp. `now` is passed in so the hold is testable without sleeping.
pub fn mirror_tier_due(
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
pub fn mirror_clipped_ndc(points: &[DVec3], cam: &Camera, aspect: f32) -> Vec<glam::Vec2> {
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

/// Screen footprint (width, height px) of `points` in `cam`: bbox of the clipped
/// part. None when the clipped polygon is empty.
pub fn mirror_footprint_px(
    points: &[DVec3],
    cam: &Camera,
    aspect: f32,
    px: (u32, u32),
) -> Option<(f32, f32)> {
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
    (w > 0.0 && h > 0.0).then_some((w, h))
}

/// NDC bbox of the part of the glass's actual triangles (`MirrorGlass::verts`/
/// `tris`, transformed by the vehicle's `pos`/`rot`) inside `cam`'s frustum:
/// every triangle clipped on its own in homogeneous coordinates, so the result
/// is the real surface's extent. None when no triangle crosses the picture.
/// With `early` set the first clipped vertex ends the pass - the bbox is
/// then partial, which is all `mirror_glass_in_view` asks.
fn mirror_glass_ndc_bbox(
    g: &crate::MirrorGlass,
    pos: DVec3,
    rot: glam::Mat4,
    cam: &Camera,
    aspect: f32,
    early: bool,
) -> Option<(f32, f32, f32, f32)> {
    let vp = cam.view_proj(aspect, cam.position);
    let clip: Vec<glam::Vec4> = g
        .verts
        .iter()
        .map(|&p| {
            let rel = (pos + rot.transform_vector3(p).as_dvec3() - cam.position).as_vec3();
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
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    let mut seen = false;
    for tri in &g.tris {
        let (Some(&a), Some(&b), Some(&c)) = (
            clip.get(tri[0] as usize),
            clip.get(tri[1] as usize),
            clip.get(tri[2] as usize),
        ) else {
            continue;
        };
        // a clipped triangle has at most 3 + 6 vertices
        let (mut poly, mut n) = ([a, b, c, a, b, c, a, b, c], 3usize);
        for plane in planes {
            if n == 0 {
                break;
            }
            let mut out = [glam::Vec4::ZERO; 9];
            let mut m = 0usize;
            let (mut prev, mut prev_d) = (poly[n - 1], plane(poly[n - 1]));
            for &cur in &poly[..n] {
                let cur_d = plane(cur);
                let crossing = |da: f32, db: f32| prev.lerp(cur, da / (da - db));
                match (prev_d >= 0.0, cur_d >= 0.0) {
                    (true, true) => {
                        out[m] = cur;
                        m += 1;
                    }
                    (true, false) => {
                        out[m] = crossing(prev_d, cur_d);
                        m += 1;
                    }
                    (false, true) => {
                        out[m] = crossing(prev_d, cur_d);
                        out[m + 1] = cur;
                        m += 2;
                    }
                    (false, false) => {}
                }
                prev = cur;
                prev_d = cur_d;
            }
            poly = out;
            n = m;
        }
        for v in &poly[..n] {
            if v.w.abs() > 1e-6 {
                seen = true;
                let (x, y) = ((v.x / v.w), (v.y / v.w));
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                if early {
                    return Some((x0, x1, y0, y1));
                }
            }
        }
    }
    seen.then_some((x0, x1, y0, y1))
}

/// Whether any of the glass's actual triangles crosses the picture of `cam`.
/// The real surface, not a sphere around the mirror: a sphere test kept
/// mirrors "in view" long after their glass had left the picture. Clipping
/// each triangle also catches a long edge crossing a picture corner when no
/// vertex, centre or edge midpoint is inside.
pub fn mirror_glass_in_view(
    g: &crate::MirrorGlass,
    pos: DVec3,
    rot: glam::Mat4,
    cam: &Camera,
    aspect: f32,
) -> bool {
    mirror_glass_ndc_bbox(g, pos, rot, cam, aspect, true).is_some()
}

/// Screen footprint (width, height px) of the glass's actual triangles in
/// `cam`: bbox of their clipped parts. None when nothing is in the picture.
pub fn mirror_glass_footprint_px(
    g: &crate::MirrorGlass,
    pos: DVec3,
    rot: glam::Mat4,
    cam: &Camera,
    aspect: f32,
    px: (u32, u32),
) -> Option<(f32, f32)> {
    let (x0, x1, y0, y1) = mirror_glass_ndc_bbox(g, pos, rot, cam, aspect, false)?;
    let w = (x1 - x0) * 0.5 * px.0.max(1) as f32;
    let h = (y1 - y0) * 0.5 * px.1.max(1) as f32;
    (w > 0.0 && h > 0.0).then_some((w, h))
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, Mat4, Vec3};

    /// Pitch for a ray going down or up by `deg` degrees, seen from a few headings.
    #[test]
    fn mirror_pitch_is_the_arcsine_of_rise_over_run() {
        for heading in [0.0f32, 40.0, 135.0, 260.0] {
            let pitch = |deg: f32| {
                let (h, e) = (heading.to_radians(), deg.to_radians());
                super::mirror_pitch_deg(glam::Vec3::new(
                    h.sin() * e.cos(),
                    h.cos() * e.cos(),
                    e.sin(),
                ))
            };
            let want = |deg: f32| deg.to_radians().tan().clamp(-1.0, 1.0).asin().to_degrees();
            for deg in [0.0, 12.0, -30.0, 44.0, -60.0] {
                assert!(
                    (pitch(deg) - want(deg)).abs() < 1e-3,
                    "{heading} {deg}: {}",
                    pitch(deg)
                );
            }
            assert!((pitch(-30.0) + 35.264).abs() < 1e-2);
        }
        assert_eq!(super::mirror_pitch_deg(glam::Vec3::NEG_Z), -90.0);
    }

    /// A mirror's camera looks along the eye's ray reflected in its face; a static one looks
    /// where it is pointed, wherever the eye is, turned by the player's offset.
    #[test]
    fn a_static_camera_does_not_follow_the_eye() {
        let mirror = omsi_vehicle::Camera {
            pos: [1.2, 5.0, 2.0],
            fov: 30.0,
            yaw: 180.0,
            ..Default::default()
        };
        let cctv = omsi_vehicle::Camera {
            fixed: true,
            yaw: 90.0,
            pitch: -40.0,
            ..mirror.clone()
        };
        let views = |c: &omsi_vehicle::Camera| {
            [DVec3::new(0.0, 4.0, 2.0), DVec3::new(-0.5, 3.0, 2.2)]
                .map(|eye| super::mirror_view_in(DVec3::ZERO, Mat4::IDENTITY, c, eye, [0.0; 2]))
                .map(|c| (c.yaw, c.pitch))
        };
        let [a, b] = views(&mirror);
        assert!((a.0 - b.0).abs() > 1.0, "{a:?} {b:?}");
        assert_eq!(views(&cctv), [(90.0, -40.0); 2]);
        let turned = super::mirror_view_in(
            DVec3::ZERO,
            Mat4::IDENTITY,
            &cctv,
            DVec3::ZERO,
            [5.0, -60.0],
        );
        assert_eq!((turned.yaw, turned.pitch), (95.0, -89.0));
    }

    /// The interior mirror over the doors (0) shows the two door mirrors (1, 2): with only the
    /// interior one in the picture, all three are drawn, the door mirrors first (#3043).
    #[test]
    fn a_mirror_seen_in_another_is_drawn_before_it() {
        let shows = |j: usize, i: usize| j == 0 && (i == 1 || i == 2);
        assert_eq!(super::mirror_draw_plan(&[0], &[], 3, shows), vec![1, 2, 0]);
        // (the door mirrors in the picture themselves: each drawn once, the interior one last)
        assert_eq!(
            super::mirror_draw_plan(&[0, 1, 2], &[], 3, shows),
            vec![1, 2, 0]
        );
        // (and a mirror the interior one does not show waits for its turn)
        assert_eq!(super::mirror_draw_plan(&[0], &[], 4, shows), vec![1, 2, 0]);
    }

    /// A mirror left out of the turns (`skip`: the panels drawn every frame) is not brought
    /// in by the one showing it.
    #[test]
    fn a_skipped_mirror_is_not_drawn_for_another_mirror() {
        let shows = |j: usize, i: usize| j == 0 && (i == 1 || i == 2);
        assert_eq!(super::mirror_draw_plan(&[0], &[2], 3, shows), vec![1, 0]);
        // (nothing shows anything: the plan is what was seen, in its order)
        assert_eq!(
            super::mirror_draw_plan(&[1, 0, 2], &[], 3, |_, _| false),
            vec![1, 0, 2]
        );
        assert!(super::mirror_draw_plan(&[], &[], 3, shows).is_empty());
    }

    /// The door mirrors (1, 2) are drawn with the interior mirror (0) that shows them. They do
    /// not take turns of their own as well: that drew some mirrors twice per refresh cycle while
    /// the interior mirror waited for its turn, and cost the frame rate (#4341).
    #[test]
    fn a_mirror_drawn_for_another_takes_no_turn_of_its_own() {
        let seen = [0];
        let plan = super::mirror_draw_plan(&seen, &[], 3, |j, i| j == 0 && (i == 1 || i == 2));
        let holds = |j: usize, i: usize| j == 0 && (i == 1 || i == 2);
        for last in [[0, 0, 0], [5, 9, 9]] {
            assert_eq!(
                super::mirror_turn_plan(&seen, &plan, &last, holds),
                vec![1, 2, 0]
            );
        }
        // (two mirrors in the picture: only they take turns; one shows nothing extra)
        let seen = [0, 3];
        let plan = super::mirror_draw_plan(&seen, &[], 4, |j, i| j == 0 && (i == 1 || i == 2));
        assert_eq!(
            super::mirror_turn_plan(&seen, &plan, &[], holds),
            vec![1, 2, 0]
        );
        assert_eq!(
            super::mirror_turn_plan(&seen, &plan, &[1, 1, 1, 0], |_, _| false),
            vec![3]
        );
        assert!(super::mirror_turn_plan(&[], &[], &[], holds).is_empty());
    }

    /// Two mirrors in the picture, one showing a third (the CW Iveco): 25 turns a second
    /// each (75 pictures in all), not the 3 to 10 Hz of every picture charged to the turns.
    #[test]
    fn a_mirror_showing_another_keeps_its_rate() {
        assert_eq!(super::mirror_turn_rate(2, 3, 75.0, 30.0), 50.0);
        assert_eq!(super::mirror_turn_rate(2, 2, 75.0, 30.0), 60.0);
        assert_eq!(super::mirror_turn_rate(1, 2, 75.0, 30.0), 30.0);
        assert_eq!(super::mirror_turn_rate(0, 0, 75.0, 30.0), 30.0);
    }

    /// Two mirrors in the picture both showing a third: a round draws it twice, so four
    /// pictures (75 a second: 37.5 turns), not three (50 turns, 100 pictures).
    #[test]
    fn a_mirror_shown_by_two_counts_twice() {
        let holds = |j: usize, i: usize| (j == 0 || j == 1) && i == 2;
        let plan = super::mirror_draw_plan(&[0, 1], &[], 3, holds);
        assert_eq!(
            super::mirror_round_pictures(&[0, 1], &plan, holds, |_| true),
            4
        );
        assert_eq!(
            super::mirror_round_pictures(&[0, 1], &plan, holds, |i| i != 2),
            2
        );
        assert_eq!(super::mirror_turn_rate(2, 4, 75.0, 30.0), 37.5);
        // no floor can lift it over the 75 pictures a second
        let (seen, planned) = (2, 4);
        let turns = super::mirror_turn_rate(seen, planned, 75.0, 30.0);
        assert!(turns / seen as f32 * planned as f32 <= 75.0);
    }

    /// Mirror 0 shows mirror 1, which shows mirror 2: both in the picture still take turns
    /// in alternation, so mirror 2 is redrawn too.
    #[test]
    fn mirrors_drawn_together_do_not_tie() {
        let holds = |j: usize, i: usize| (j == 0 && i == 1) || (j == 1 && i == 2);
        let seen = [0, 1];
        let plan = super::mirror_draw_plan(&seen, &[], 3, holds);
        let mut last = [0usize; 3];
        let mut picked = Vec::new();
        for turn in 1..=4 {
            let draw = super::mirror_turn_plan(&seen, &plan, &last, holds);
            let p = *draw.last().unwrap();
            last[p] = turn;
            picked.push(p);
        }
        assert_eq!(picked, vec![0, 1, 0, 1]);
    }

    /// The left mirror at the edge of the screen is in the picture every other frame: it
    /// still gets every other turn, and the right one is not drawn twice in a row (#4354).
    #[test]
    fn a_mirror_coming_in_and_out_of_the_picture_keeps_its_turns() {
        let mut last = [0usize; 2];
        let mut drawn = [0; 2];
        for turn in 1..=40 {
            let seen: &[usize] = if turn % 2 == 0 { &[0, 1] } else { &[1] };
            for i in super::mirror_turn_plan(seen, seen, &last, |_, _| false) {
                last[i] = turn;
                drawn[i] += 1;
            }
        }
        assert_eq!(drawn, [20, 20]);
    }
}

#[cfg(test)]
mod occluded_roots_tests {
    use super::*;
    #[test]
    fn forced_panels_and_fixed_cameras_survive_hidden_glass() {
        assert!(mirror_root_visible(true, false, false, true));
        assert!(mirror_root_visible(false, true, false, true));
        assert!(!mirror_root_visible(false, false, true, true));
        assert!(mirror_root_visible(false, false, true, false));
        assert!(!mirror_root_visible(false, false, false, false));
    }
    #[test]
    fn hidden_direct_roots_are_still_drawn_as_dependencies() {
        let roots: Vec<_> = (0..2)
            .filter(|&i| mirror_root_visible(false, false, true, i == 1))
            .collect();
        let plan = mirror_draw_plan(&roots, &[], 2, |from, to| from == 0 && to == 1);
        assert_eq!(roots, vec![0]);
        assert_eq!(plan, vec![1, 0]);
        assert_eq!(
            mirror_turn_plan(&roots, &plan, &[], |from, to| from == 0 && to == 1),
            vec![1, 0]
        );
    }
}

#[cfg(test)]
mod mirror_footprint_tests {
    use super::*;

    fn glass_camera() -> Camera {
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

    /// A quad of world points as an exact glass (two triangles, identity vehicle frame).
    fn glass_of(points: &[DVec3]) -> crate::MirrorGlass {
        crate::MirrorGlass {
            centre: Vec3::ZERO,
            du: Vec3::X,
            dv: Vec3::Z,
            uv_area: 1.0,
            uv_w: 1.0,
            uv_h: 1.0,
            verts: points.iter().map(|p| p.as_vec3()).collect(),
            tris: vec![[0, 1, 2], [0, 2, 3]],
            mesh: String::new(),
            slot: 0,
            part: 0,
            visible: Vec::new(),
        }
    }

    fn in_view(g: &crate::MirrorGlass, cam: &Camera) -> bool {
        mirror_glass_in_view(g, DVec3::ZERO, glam::Mat4::IDENTITY, cam, 1.0)
    }

    fn footprint(g: &crate::MirrorGlass, cam: &Camera) -> Option<(f32, f32)> {
        mirror_glass_footprint_px(g, DVec3::ZERO, glam::Mat4::IDENTITY, cam, 1.0, (1000, 1000))
    }

    #[test]
    fn a_glass_outside_the_picture_has_no_footprint() {
        let cam = glass_camera();
        for quad in [
            // wholly left of the picture
            [
                (-3.0, -0.5, 10.0),
                (-3.0, 0.5, 10.0),
                (-2.0, 0.5, 10.0),
                (-2.0, -0.5, 10.0),
            ],
            // wholly behind the camera
            [
                (-0.5, -0.5, -10.0),
                (-0.5, 0.5, -10.0),
                (0.5, 0.5, -10.0),
                (0.5, -0.5, -10.0),
            ],
        ] {
            let g = glass_of(
                &quad
                    .iter()
                    .map(|&(x, y, d)| at_ndc(&cam, x, y, d))
                    .collect::<Vec<_>>(),
            );
            assert!(!in_view(&g, &cam));
            assert_eq!(footprint(&g, &cam), None);
        }
    }

    #[test]
    fn a_long_edge_crossing_the_corner_puts_the_glass_in_view() {
        let cam = glass_camera();
        // a thin strip whose long edge enters the picture through the left side
        // and leaves through the top, across the top-left corner: every corner,
        // the centre and the edge midpoints are outside the NDC box, but the
        // strip itself crosses the corner
        let quad: Vec<DVec3> = [(-1.3, 0.575), (2.8, 4.075), (2.671, 4.227), (-1.429, 0.727)]
            .iter()
            .map(|&(x, y)| at_ndc(&cam, x, y, 10.0))
            .collect();
        let g = glass_of(&quad);
        assert!(in_view(&g, &cam));
        assert!(footprint(&g, &cam).is_some());
    }

    #[test]
    fn a_half_visible_glass_counts_its_visible_half() {
        let cam = glass_camera();
        let quad: Vec<DVec3> = [(-2.0, -0.5), (-2.0, 0.5), (0.0, 0.5), (0.0, -0.5)]
            .iter()
            .map(|&(x, y)| at_ndc(&cam, x, y, 10.0))
            .collect();
        // clipped bbox x -1..0, y -0.5..0.5: half the width, the full height
        let g = glass_of(&quad);
        let foot = footprint(&g, &cam).unwrap();
        assert!((foot.0 - 500.0).abs() < 1.0, "footprint {foot:?}");
        assert!((foot.1 - 500.0).abs() < 1.0, "footprint {foot:?}");
    }

    /// Cost guard for the exact per-triangle glass test at the installed
    /// fleet's worst component size (~540 triangles): a full pass must stay
    /// far below a frame's mirror budget. Run with `--ignored --nocapture`;
    /// the printed number is the record (0.19 ms when introduced).
    #[test]
    #[ignore]
    fn exact_glass_test_synthetic_cost() {
        let n = 540u32;
        let mut verts = vec![Vec3::new(0.0, 0.5, 0.0)];
        let mut tris = Vec::with_capacity(n as usize);
        for k in 0..n {
            let t = 2.0 * std::f32::consts::PI * k as f32 / n as f32;
            verts.push(Vec3::new(t.cos(), 0.0, t.sin()));
        }
        for k in 0..n {
            tris.push([0, 1 + k, 1 + (k + 1) % n]);
        }
        let g = crate::MirrorGlass {
            centre: Vec3::ZERO,
            du: Vec3::X,
            dv: Vec3::Z,
            uv_area: 1.0,
            uv_w: 1.0,
            uv_h: 1.0,
            verts,
            tris,
            mesh: String::new(),
            slot: 0,
            part: 0,
            visible: Vec::new(),
        };
        let cam = Camera {
            position: DVec3::new(0.0, -3.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 3000.0,
        };
        let reps = 100u32;
        let t0 = std::time::Instant::now();
        for _ in 0..reps {
            assert!(mirror_glass_in_view(
                &g,
                DVec3::ZERO,
                glam::Mat4::IDENTITY,
                &cam,
                1.0
            ));
        }
        let per_us = t0.elapsed().as_secs_f64() * 1e6 / reps as f64;
        eprintln!("540 tris: {per_us:.1} us/pass");
        assert!(
            per_us < 2_000.0,
            "exact glass test too slow: {per_us:.0} us/pass"
        );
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
    fn a_cropped_uv_glass_needs_the_texture_for_its_share_of_the_picture() {
        // the whole picture (uv 0..1): footprint alone decides, as before
        assert_eq!(mirror_tier(mirror_need(200.0, 200.0, 1.0, 1.0), 2048), 512);
        // a 200 px glass over UV 0..0.2 both axes: only a fifth of a 512 texture
        // covers it (~102 px) - the need is 200 / 0.2 = 1000 px, so the ceiling
        assert_eq!(mirror_tier(mirror_need(200.0, 200.0, 0.2, 0.2), 2048), 2048);
        // cropped on one axis only: that axis drives the size
        assert_eq!(mirror_tier(mirror_need(200.0, 100.0, 0.2, 1.0), 2048), 2048);
        assert_eq!(
            mirror_tier(mirror_need(100.0, 200.0, 1.0, 0.25), 2048),
            2048
        );
        // a quarter share on the small axis but a small footprint: still fits
        assert_eq!(mirror_tier(mirror_need(36.0, 36.0, 0.5, 0.5), 2048), 128);
        // unknown coverage (no glass noted): infinite need, never a shrink basis
        assert!(mirror_need(200.0, 200.0, 0.0, 1.0).is_infinite());
        assert!(mirror_need(200.0, 200.0, 1.0, 0.0).is_infinite());
    }

    #[test]
    fn without_a_primary_measurement_a_mirror_never_resizes() {
        // seen only as 5 px inside another mirror (VR/triple: no primary view):
        // no shrink to 64, and no grow from a large secondary need either
        assert_eq!(mirror_desired_tier(None, 5.0, 512, 2048, false), None);
        assert_eq!(mirror_desired_tier(None, 800.0, 512, 2048, false), None);
        // a primary need of 5 px does allow the shrink path
        assert_eq!(
            mirror_desired_tier(Some(5.0), 0.0, 512, 2048, false),
            Some(64)
        );
        // a larger secondary need wins over a small primary one
        assert_eq!(
            mirror_desired_tier(Some(5.0), 200.0, 512, 2048, false),
            Some(512)
        );
        // unknown UV coverage floors at the current size
        assert_eq!(
            mirror_desired_tier(Some(5.0), 0.0, 512, 2048, true),
            Some(512)
        );
        assert_eq!(
            mirror_desired_tier(Some(800.0), 0.0, 512, 2048, true),
            Some(2048)
        );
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
