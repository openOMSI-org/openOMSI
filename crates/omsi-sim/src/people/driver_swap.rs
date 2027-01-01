use super::*;
use crate::collision::Obb;

const AVATAR_DOOR_REQ_REACH: f64 = 8.0;
const AVATAR_DOOR_HOLD_REACH: f64 = 6.0;
const AVATAR_LEVEL_TOL: f64 = 2.5;
const AVATAR_WAIT_SPEED: f64 = 0.5;
const AVATAR_WALK_SPEED: f64 = 0.2;
const DRIVER_HIT_BOX: [f32; 6] = [0.84, 0.84, 1.44, 0.0, 0.0, 0.25];

impl PeopleSim {
    // Manual-door AI buses stay shut at a stop unless PAX_Entry*_Req is raised for a lone player.
    pub(super) fn avatar_stop_entry_requests(&mut self, buses: &[BusNow]) {
        if !self.people.iter().any(|p| {
            p.puppet.is_some()
                && matches!(p.place, Place::Ground)
                && p.position.is_finite()
                && p.vel.length() < AVATAR_WAIT_SPEED
        }) {
            return;
        }
        let waiting: Vec<DVec3> = self
            .people
            .iter()
            .filter(|p| {
                p.puppet.is_some()
                    && matches!(p.place, Place::Ground)
                    && p.position.is_finite()
                    && p.vel.length() < AVATAR_WAIT_SPEED
            })
            .map(|p| p.position)
            .collect();
        for bn in buses {
            if !matches!(bn.id, BusId::Ai(_)) || bn.speed.abs() > 0.5 {
                continue;
            }
            let Some(stop) = bn.served else { continue };
            let entry_open = bn
                .walk_open
                .as_ref()
                .map(|(e, _)| e)
                .unwrap_or(&bn.entry_open);
            if entry_open.iter().any(|&open| open) {
                continue;
            }
            let mut chosen: Option<usize> = None;
            for &pos in &waiting {
                let side = self.preferred_entry_side(stop, bn, pos);
                let nearest = |check_side: bool| {
                    bn.cabin
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, door)| {
                            door.point.is_some()
                                && (!check_side || entry_on_platform_side(side, door.side))
                        })
                        .filter_map(|(k, door)| {
                            let world = bn.world(door.outside);
                            let d = (world - pos).truncate().length();
                            (d <= AVATAR_DOOR_REQ_REACH
                                && (world.z - pos.z).abs() < AVATAR_LEVEL_TOL)
                                .then_some((k, d))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(k, _)| k)
                };
                if let Some(k) = nearest(true).or_else(|| nearest(false)) {
                    chosen = Some(k);
                    break;
                }
            }
            if let Some(k) = chosen {
                if let Some((entry, _)) = self.pax_req.get_mut(&bn.id) {
                    if let Some(req) = entry.get_mut(k) {
                        *req = true;
                    }
                }
            }
        }
    }

    pub(super) fn avatar_door_holds(
        &self,
        buses: &[BusNow],
        out: &mut Vec<(u64, Option<i64>, f32)>,
    ) {
        if !self.people.iter().any(|p| {
            p.puppet.is_some()
                && matches!(p.place, Place::Ground)
                && p.position.is_finite()
                && p.vel.length() > AVATAR_WALK_SPEED
        }) {
            return;
        }
        for bn in buses {
            let BusId::Ai(id) = bn.id else { continue };
            if bn.speed.abs() > 0.5 {
                continue;
            }
            let Some(stop) = bn.served else { continue };
            if out.iter().any(|h| h.0 == id && h.1 == Some(stop)) {
                continue;
            }
            let entry_open = bn
                .walk_open
                .as_ref()
                .map(|(e, _)| e)
                .unwrap_or(&bn.entry_open);
            let approaching = self.people.iter().any(|p| {
                p.puppet.is_some()
                    && matches!(p.place, Place::Ground)
                    && p.position.is_finite()
                    && p.vel.length() > AVATAR_WALK_SPEED
                    && bn.cabin.entries.iter().enumerate().any(|(k, door)| {
                        if !entry_open.get(k).copied().unwrap_or(false) {
                            return false;
                        }
                        let world = bn.world(door.outside);
                        let to_door = (world - p.position).truncate();
                        to_door.length() <= AVATAR_DOOR_HOLD_REACH
                            && (world.z - p.position.z).abs() < AVATAR_LEVEL_TOL
                            && p.vel.dot(to_door) > 0.0
                    })
            });
            if approaching {
                out.push((id, Some(stop), 2.5));
            }
        }
    }

    pub fn driver_swap_hit(
        &mut self,
        v: &VehicleInstance,
        origin: DVec3,
        dir: Vec3,
        reach: f64,
    ) -> bool {
        let cabin = self.cabin_for(v);
        let seat_local = super::avatar::driver_seat(v, cabin.as_deref());
        let rot = v.body_rotation();
        let seat_world = match cabin.as_deref() {
            Some(c) => train_point(v.position, &rot, &part_frames(v, c), seat_local),
            None => v.position + rot.transform_point3(seat_local).as_dvec3(),
        };
        ray_hits_driver(seat_world, v.heading, origin, dir.as_dvec3(), reach)
    }
}

fn entry_on_platform_side(wanted: Option<f32>, door_side: f32) -> bool {
    wanted.is_none_or(|side| side == door_side)
}

pub fn ray_hits_driver(
    seat_world: DVec3,
    heading_deg: f64,
    origin: DVec3,
    dir: DVec3,
    reach: f64,
) -> bool {
    if !reach.is_finite()
        || reach <= 0.0
        || !origin.is_finite()
        || !dir.is_finite()
        || !seat_world.is_finite()
        || dir.length_squared() < 1e-12
    {
        return false;
    }
    let d = dir.normalize();
    let b = Obb::from_box(DRIVER_HIT_BOX, seat_world, heading_deg);
    let (sh, ch) = b.heading.sin_cos();
    let local = |v: DVec2| DVec2::new(v.x * ch - v.y * sh, v.x * sh + v.y * ch);
    let lo = local(origin.truncate() - b.center);
    let ld = local(d.truncate());
    let (mut t0, mut t1) = (0.0f64, reach);
    for (p, v, lo_b, hi_b) in [
        (lo.x, ld.x, -b.half.x, b.half.x),
        (lo.y, ld.y, -b.half.y, b.half.y),
        (origin.z, d.z, b.z0, b.z1),
    ] {
        if v.abs() < 1e-9 {
            if p < lo_b || p > hi_b {
                return false;
            }
            continue;
        }
        let (a, c) = ((lo_b - p) / v, (hi_b - p) / v);
        t0 = t0.max(a.min(c));
        t1 = t1.min(a.max(c));
        if t0 > t1 {
            return false;
        }
    }
    true
}

#[cfg(test)]
#[path = "driver_swap_tests.rs"]
mod tests;
