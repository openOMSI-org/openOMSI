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
    // Track top-4 axles by descending `long`, plus min `long`, max `half_track`, and front wheel radius on the stack.
    let mut top = [(f32::NEG_INFINITY, 0.5f32); 4];
    let mut top_len = 0usize;
    let mut rear = f32::INFINITY;
    let mut half_track = 0.8f32;
    for a in &def.axles {
        half_track = half_track.max(a.max_width * 0.5);
        if a.long < rear {
            rear = a.long;
        }
        let mut pos = top_len.min(4);
        while pos > 0 && a.long.total_cmp(&top[pos - 1].0).is_gt() {
            if pos < 4 {
                top[pos] = top[pos - 1];
            }
            pos -= 1;
        }
        if pos < 4 {
            top[pos] = (a.long, a.wheel_diameter * 0.5);
        }
        if top_len < 4 {
            top_len += 1;
        }
    }
    let (front, rear, wheel_radius) = if top_len > 0 {
        (top[0].0, rear, top[0].1)
    } else {
        (3.0, -3.0, 0.5)
    };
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
    for (k, &(long, _)) in top[..top_len].iter().enumerate() {
        ys[k] = long;
    }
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

/// `OMSI_ROAD_DIRT=spray,film,dust,wet[,slush,mud]`: the dirt every vehicle carries, for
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
    })
}

/// The bodies of `v` and its rear sections, with its dirt.
fn bodies(v: &VehicleInstance) -> impl Iterator<Item = VehicleDirt> + '_ {
    let d = forced().unwrap_or(v.road_dirt);
    // (a body whose file says `[procedural_dirt_off]` keeps its own dirt instead)
    let mut front = body(&v.ty.def, v.position, v.body_rotation(), &d);
    wiper_fields(v, &mut front);
    std::iter::once(front)
        .filter(|_| !v.ty.def.procedural_dirt_off)
        .chain(
            v.trailers
                .iter()
                .filter(|t| !t.ty.def.procedural_dirt_off)
                .map(move |t| body(&t.ty.def, t.position, t.body_rotation(), &d)),
        )
}

/// One frame: the dirt of the `vehicles` nearest `eye` with any on them, or none (`on`: the
/// setting). Every picture draws it, Vanilla and Vanilla+ as well as Enhanced; with the
/// setting off the vehicles keep their own dirt overlays
/// (`omsi_sim::vehicle::road_dirt::set_procedural_dirt`).
/// The picture holds `DIRT_VEHICLES` bodies (`DIRT_VEHICLES_CLASSIC` in Vanilla and
/// Vanilla+, `Renderer::vehicle_dirt_room`); the vehicles are given them whole, nearest
/// first, and each is told whether it got them (`VehicleInstance::road_dirt_drawn`): one
/// that did not keeps its own dirt overlays, a clean one has nothing to lay on.
pub fn frame(r: &Renderer, on: bool, eye: DVec3, vehicles: &[(u64, &VehicleInstance)]) {
    omsi_sim::vehicle::road_dirt::set_procedural_dirt(on);
    if !on {
        for (_, v) in vehicles {
            v.road_dirt_drawn.store(false, Ordering::Relaxed);
        }
        r.set_vehicle_dirt(&[]);
        return;
    }
    let forced = forced().is_some();
    let mut dirty: Vec<(f64, &VehicleInstance)> = Vec::new();
    for (_, v) in vehicles {
        if v.road_dirt.clean() && !forced {
            v.road_dirt_drawn.store(true, Ordering::Relaxed);
        } else {
            dirty.push((v.position.distance_squared(eye), v));
        }
    }
    dirty.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut list: Vec<VehicleDirt> = Vec::with_capacity(r.vehicle_dirt_room().min(dirty.len() * 2));
    let room = r.vehicle_dirt_room();
    for (_, v) in dirty {
        let start = list.len();
        list.extend(bodies(v).filter(VehicleDirt::any));
        let fits = list.len() <= room;
        if !fits {
            list.truncate(start);
        }
        v.road_dirt_drawn.store(fits, Ordering::Relaxed);
    }
    r.set_vehicle_dirt(&list);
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
}
