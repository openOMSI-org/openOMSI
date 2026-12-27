//! In and out by the cab itself, where a vehicle has no passenger door by its driver: a tram's
//! or a train's cab has a door of its own that its files name nowhere (#5276).

use super::*;
use omsi_sim::VehicleInstance;

/// How far from the driver's place one still gets in at the cab (m, plan view).
const CAB_REACH: f64 = 3.8;
/// How far from it one still steps out of the cab.
const CAB_OUT_REACH: f64 = 2.5;

/// The driver's place of `v` on the cab's floor (the world): where its driver stands up, on
/// rails also the floor under the seat; without a passenger cabin to go by, behind the front.
fn cab_points(h: &mut Humans, v: &VehicleInstance) -> Vec<DVec3> {
    let mut at: Vec<glam::Vec3> = h.driver_stand(v).into_iter().collect();
    if v.ty.def.is_rail() {
        at.extend(h.driver_floor(v));
    }
    let at: Vec<DVec3> = (at.into_iter())
        .filter_map(|l| h.vehicle_cabin_world(v, l))
        .collect();
    if !at.is_empty() {
        return at;
    }
    let front = (v.ty.def.bounding_box).map_or(5.5, |b| b[1] * 0.5 + b[4]);
    let place = glam::Vec3::new(0.0, front - 1.8, 0.0);
    vec![v.position + v.body_rotation().transform_point3(place).as_dvec3()]
}

fn distance(h: &mut Humans, v: &VehicleInstance, pos: DVec3) -> f64 {
    (cab_points(h, v).into_iter())
        .map(|c| (c - pos).truncate().length())
        .fold(f64::INFINITY, f64::min)
}

/// Whether somebody outside at `pos` gets in at `v`'s cab.
pub(super) fn gets_in(h: &mut Humans, v: &VehicleInstance, pos: DVec3) -> bool {
    distance(h, v, pos) < CAB_REACH
}

/// How far `pos` is from where the driver of `v` gets in: the door by the seat, on rails or
/// without such a door the cab.
pub(super) fn entrance(h: &mut Humans, v: &VehicleInstance, pos: DVec3) -> f64 {
    let door = h
        .vehicle_driver_door(v)
        .map(|d| (d - pos).truncate().length());
    match door {
        Some(d) if !v.ty.def.is_rail() => d,
        Some(d) => d.min(distance(h, v, pos)),
        None => distance(h, v, pos),
    }
}

/// Where the driver of rail vehicle `v`, in it at `pos`, steps out beside the cab, on side
/// `side` (+1 its right) or, with no room there, on the other. None away from the cab.
pub(super) fn way_out(
    h: &mut Humans,
    world: Option<&crate::scene::World>,
    v: &VehicleInstance,
    others: &[Obb],
    side: f64,
    pos: DVec3,
) -> Option<DVec3> {
    if !v.ty.def.is_rail() || distance(h, v, pos) >= CAB_OUT_REACH {
        return None;
    }
    let seat = *cab_points(h, v).last()?;
    let hd = v.heading.to_radians();
    let right = DVec2::new(hd.cos(), -hd.sin());
    let half = v.ty.def.bounding_box.map_or(1.25, |b| b[0] as f64 * 0.5);
    let off = (seat - v.position).truncate().dot(right);
    [side, -side].into_iter().find_map(|s| {
        let xy = seat.truncate() + right * (s * (half + 0.6) - off);
        outside_at(world, v, others, DVec3::new(xy.x, xy.y, v.position.z))
    })
}
