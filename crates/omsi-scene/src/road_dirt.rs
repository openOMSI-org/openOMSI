//! The vehicles' road dirt for every picture (openOMSI, #1386, the `procedural_dirt`
//! setting): each frame the vehicles nearest the camera hand the renderer what dirt they
//! carry (`omsi_sim::vehicle::RoadDirt`) and the shape to lay it out on, their box and their
//! wheels (`omsi_render::VehicleDirt`). An articulated bus's rear sections carry the dirt
//! of their front section.

use glam::{DVec3, Vec3};
use omsi_render::{Renderer, VehicleDirt, WIPER_PLACES, WIPERS_PER_BODY, WiperField};
use omsi_sim::VehicleInstance;
use omsi_sim::vehicle::RoadDirt;
use std::sync::atomic::Ordering;

/// The shape of one body (`def`) at `origin` turned by `rotation` (model frame to world),
/// carrying `dirt`.
fn body(
    def: &omsi_vehicle::Vehicle,
    origin: DVec3,
    rotation: glam::Mat4,
    dirt: &RoadDirt,
) -> VehicleDirt {
    let mut top = [f32::NEG_INFINITY; 4];
    let mut top_len = 0usize;
    let mut rear = f32::INFINITY;
    let mut half_track = 0.0f32;
    let mut wheel_radius = 0.5f32;
    for a in &def.axles {
        half_track = half_track.max(a.max_width * 0.5);
        if a.long < rear {
            rear = a.long;
        }
        if top_len == 0 || a.long.total_cmp(&top[0]).is_gt() {
            wheel_radius = a.wheel_diameter * 0.5;
        }
        let mut pos = top_len.min(4);
        while pos > 0 && a.long.total_cmp(&top[pos - 1]).is_gt() {
            if pos < 4 {
                top[pos] = top[pos - 1];
            }
            pos -= 1;
        }
        if pos < 4 {
            top[pos] = a.long;
        }
        top_len = (top_len + 1).min(4);
    }
    let (front, rear) = if top_len == 0 {
        (3.0, -3.0)
    } else {
        (top[0], rear)
    };
    let half_track = half_track.max(0.8);
    // the `.bus`'s `[procedural_dirt_box]` or `[boundingbox]` (sizes, then the middle);
    // without one, round the axles
    let (min, max) = match def.procedural_dirt_box.or(def.bounding_box) {
        Some(b) if b[..3].iter().all(|s| *s > 0.3) => {
            let (s, c) = (Vec3::new(b[0], b[1], b[2]), Vec3::new(b[3], b[4], b[5]));
            (c - s * 0.5, c + s * 0.5)
        }
        _ => (
            Vec3::new(-half_track - 0.15, rear - 2.5, 0.0),
            Vec3::new(half_track + 0.15, front + 2.5, 3.0),
        ),
    };
    let mut ys = [0.0; 4];
    ys[..top_len].copy_from_slice(&top[..top_len]);
    VehicleDirt {
        origin,
        right: rotation.transform_vector3(Vec3::X),
        forward: rotation.transform_vector3(Vec3::Y),
        min,
        max,
        axles: ys,
        axle_count: top_len as u32,
        wheel_radius,
        half_track,
        spray: dirt.spray,
        film: dirt.film,
        dust: dirt.dust,
        wet: dirt.wet,
        slush: dirt.slush,
        mud: dirt.mud,
        snow: dirt.snow,
        snow_ahead: 1.0,
        ..Default::default()
    }
}

/// The glass the wipers of `v` have swept (`omsi_sim::vehicle::WiperSweep`), for its body.
fn wiper_fields(v: &VehicleInstance, body: &mut VehicleDirt) {
    let mut n = 0;
    for w in v.wiper_sweeps.iter().filter(|w| w.swept()) {
        if n == WIPERS_PER_BODY {
            break;
        }
        let mut field = WiperField {
            clear: w.clear,
            ..Default::default()
        };
        for (k, place) in w.places().iter().take(WIPER_PLACES).enumerate() {
            field.places[k] = *place;
            field.count = k as u32 + 1;
        }
        body.wipers[n] = field;
        n += 1;
    }
    body.wiper_count = n as u32;
}

/// `OMSI_ROAD_DIRT=spray,film,dust,wet[,slush,mud,snow]`: the dirt every vehicle carries, for
/// pictures of it without the hour of driving it takes.
fn forced() -> Option<RoadDirt> {
    let v = omsi_cfg::flags::OMSI_ROAD_DIRT.var()?;
    let x: Vec<f32> = v
        .split(',')
        .map(|s| s.trim().parse().unwrap_or(0.0))
        .collect();
    let at = |k: usize| x.get(k).copied().unwrap_or(0.0).clamp(0.0, 1.0);
    Some(RoadDirt {
        spray: at(0),
        film: at(1),
        dust: at(2),
        wet: at(3),
        slush: at(4),
        mud: at(5),
        snow: at(6),
    })
}

/// The bodies of `v` and its rear sections, with its snow and, with the setting `on`, its dirt.
fn bodies(
    v: &VehicleInstance,
    on: bool,
    forced_dirt: Option<RoadDirt>,
) -> impl Iterator<Item = VehicleDirt> + '_ {
    let d = forced_dirt.unwrap_or(v.road_dirt);
    // (a body whose file says `[procedural_dirt_off]` keeps its own dirt instead)
    let of = move |def: &omsi_vehicle::Vehicle| {
        if on && !def.procedural_dirt_off {
            d
        } else {
            RoadDirt {
                snow: d.snow,
                ..Default::default()
            }
        }
    };
    let def = &v.ty.def;
    let mut front = body(def, v.position, v.body_rotation(), &of(def));
    wiper_fields(v, &mut front);
    std::iter::once(front).chain(v.trailers.iter().map(move |t| {
        let def = &t.ty.def;
        body(def, t.position, t.body_rotation(), &of(def))
    }))
}

/// One frame: the dirt of the `vehicles` nearest `eye` with any on them, or only the snow
/// clinging to them (`on`: the setting; the key 0 is the player's, whose windscreen wears its
/// snow on its wiper films). Every picture draws it, Vanilla and Vanilla+ as well as Enhanced;
/// with the setting off the vehicles keep their own dirt overlays
/// (`omsi_sim::vehicle::road_dirt::set_procedural_dirt`).
/// The picture holds `DIRT_VEHICLES` bodies (`DIRT_VEHICLES_CLASSIC` in Vanilla and
/// Vanilla+, `Renderer::vehicle_dirt_room`); the vehicles are given them whole, nearest
/// first, and each is told whether it got them (`VehicleInstance::road_dirt_drawn`): one
/// that did not keeps its own dirt overlays, a clean one has nothing to lay on.
pub fn frame(r: &Renderer, on: bool, eye: DVec3, vehicles: &[(u64, &VehicleInstance)]) {
    omsi_sim::vehicle::road_dirt::set_procedural_dirt(on);
    let forced_dirt = forced();
    let mut dirty: Vec<(f64, u64, &VehicleInstance)> = Vec::new();
    for &(key, v) in vehicles {
        if forced_dirt.is_none() && (v.road_dirt.clean() || !on && v.road_dirt.snow <= 0.0) {
            v.road_dirt_drawn.store(on, Ordering::Relaxed);
        } else {
            dirty.push((v.position.distance_squared(eye), key, v));
        }
    }
    dirty.sort_by(|a, b| a.0.total_cmp(&b.0));
    let list = allot(
        dirty.into_iter().map(|(_, key, v)| (key, v)),
        r.vehicle_dirt_room(),
        |key, v| {
            let mut b: Vec<_> = bodies(v, on, forced_dirt)
                .filter(VehicleDirt::any)
                .collect();
            // shortcut: without the setting no wiper field is kept, so no windscreen takes
            // snow; track the sweeps by the snow too when that is missed
            if key == 0 || !on {
                b.iter_mut().for_each(|b| b.snow_ahead = 0.0);
            }
            b
        },
    );
    r.set_vehicle_dirt(&list);
}

/// The bodies of `vehicles` (nearest first) that fit in `room`, whole vehicles only, each
/// told whether it got its place.
fn allot<'a>(
    vehicles: impl Iterator<Item = (u64, &'a VehicleInstance)>,
    room: usize,
    bodies_of: impl Fn(u64, &VehicleInstance) -> Vec<VehicleDirt>,
) -> Vec<VehicleDirt> {
    let mut list: Vec<VehicleDirt> = Vec::with_capacity(room);
    for (key, v) in vehicles {
        let b = bodies_of(key, v);
        let fits = list.len() + b.len() <= room;
        if fits {
            list.extend(b);
        }
        v.road_dirt_drawn.store(fits, Ordering::Relaxed);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_is_laid_out_by_its_box_and_axles() {
        let mut def = omsi_vehicle::Vehicle::default();
        def.bounding_box = Some([2.5, 12.0, 3.0, 0.0, -1.0, 1.5]);
        for long in [0.0, 5.5] {
            def.axles.push(omsi_vehicle::Axle {
                long,
                max_width: 2.1,
                wheel_diameter: 1.0,
                ..Default::default()
            });
        }
        let dirt = RoadDirt {
            spray: 0.5,
            ..Default::default()
        };
        let b = body(&def, DVec3::new(1.0, 2.0, 3.0), glam::Mat4::IDENTITY, &dirt);
        assert_eq!(b.min, Vec3::new(-1.25, -7.0, 0.0));
        assert_eq!(b.max, Vec3::new(1.25, 5.0, 3.0));
        assert_eq!(b.axle_count, 2);
        assert_eq!(b.axles[..2], [5.5, 0.0]);
        assert_eq!(b.wheel_radius, 0.5);
        assert_eq!(b.spray, 0.5);
        assert_eq!(b.forward, Vec3::Y);
    }

    #[test]
    fn body_tracks_top_four_axles_and_widest_track_across_six_axles() {
        let mut def = omsi_vehicle::Vehicle::default();
        // 6 unsorted axles: widest (2.6) is the rearmost (-4.0, outside top 4);
        // frontmost (6.2) has diameter 1.2 and is in the middle of the input list.
        let specs = [
            (-4.0f32, 2.6f32, 0.8f32),
            (1.5, 2.0, 0.9),
            (6.2, 2.2, 1.2),
            (-1.0, 2.1, 0.85),
            (3.4, 2.0, 1.0),
            (0.2, 2.0, 0.95),
        ];
        for (long, max_width, wheel_diameter) in specs {
            def.axles.push(omsi_vehicle::Axle {
                long,
                max_width,
                wheel_diameter,
                ..Default::default()
            });
        }
        let b = body(
            &def,
            DVec3::ZERO,
            glam::Mat4::IDENTITY,
            &RoadDirt::default(),
        );
        assert_eq!(b.axle_count, 4);
        assert_eq!(b.axles, [6.2, 3.4, 1.5, 0.2]);
        assert!((b.wheel_radius - 0.6).abs() < 1e-6);
        assert!((b.half_track - 1.3).abs() < 1e-6);
        // Without a bounding box, min.y/max.y wrap [rear - 2.5, front + 2.5].
        assert!((b.min.y - (-6.5)).abs() < 1e-6);
        assert!((b.max.y - 8.7).abs() < 1e-6);
    }
}
