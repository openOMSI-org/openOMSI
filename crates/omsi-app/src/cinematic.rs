//! The cinematic camera: cuts between trackside, chase and orbit shots of the player's bus.

use super::*;
use glam::DVec3;
use omsi_scene::camera_arm;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Trackside,
    Chase,
    Orbit,
}

const ORBIT_AFTER_STILL: f32 = 2.0;
const PAN_RATE: f32 = 3.5;
const EYE_ABOVE_GROUND: f64 = 1.6;
const PASSED_BY: f64 = 25.0;
const TOO_FAR: f64 = 120.0;
const RECHECK: f32 = 0.25;
const BLOCKED_CUT: f32 = 0.75;

/// How long the view has been blocked: it starts over the moment the line is clear again.
pub(crate) fn blocked_after(blocked: f32, clear: bool, step: f32) -> f32 {
    if clear { 0.0 } else { blocked + step }
}

/// A stopped bus is orbited; otherwise trackside and chase shots alternate.
pub(crate) fn pick_kind(prev: Option<Kind>, still: f32) -> Kind {
    if still >= ORBIT_AFTER_STILL {
        Kind::Orbit
    } else if prev == Some(Kind::Trackside) {
        Kind::Chase
    } else {
        Kind::Trackside
    }
}

pub(crate) fn shot_length(kind: Kind, n: u32) -> f32 {
    match kind {
        Kind::Orbit => 9.0,
        _ => 4.5 + (n % 3) as f32 * 1.5,
    }
}

/// Places for a static camera beside the road ahead of the bus, best first (x, y only).
pub(crate) fn trackside_candidates(
    pos: DVec3,
    heading_deg: f64,
    speed_ms: f32,
    side: f64,
) -> [DVec3; 4] {
    let (s, c) = heading_deg.to_radians().sin_cos();
    let ahead = DVec3::new(s, c, 0.0);
    let right = DVec3::new(c, -s, 0.0);
    let far = (speed_ms as f64 * 6.0).clamp(30.0, 80.0);
    [
        pos + ahead * far + right * side * 7.0,
        pos + ahead * far * 0.65 + right * side * 7.0,
        pos + ahead * far - right * side * 7.0,
        pos + ahead * far * 0.65 - right * side * 7.0,
    ]
}

/// Yaw and pitch (degrees) that look from `from` at `to`.
pub(crate) fn look_at(from: DVec3, to: DVec3) -> (f32, f32) {
    let d = to - from;
    let yaw = d.x.atan2(d.y).to_degrees() as f32;
    let pitch = d.z.atan2(d.x.hypot(d.y)).to_degrees() as f32;
    (yaw.rem_euclid(360.0), pitch)
}

/// `cur` moved towards `target` along the short way round, by `1 - e^(-rate dt)` of it.
pub(crate) fn ease_angle(cur: f32, target: f32, rate: f32, dt: f32) -> f32 {
    let d = (target - cur + 540.0).rem_euclid(360.0) - 180.0;
    (cur + d * (1.0 - (-rate * dt).exp())).rem_euclid(360.0)
}

/// The lens, easing slowly in over the shot (`f` 0..1).
pub(crate) fn fov_for(kind: Kind, f: f32) -> f32 {
    let (a, b) = match kind {
        Kind::Trackside => (52.0, 40.0),
        Kind::Chase => (62.0, 56.0),
        Kind::Orbit => (54.0, 48.0),
    };
    a + (b - a) * f.clamp(0.0, 1.0)
}

pub(crate) struct Director {
    kind: Option<Kind>,
    t: f32,
    len: f32,
    n: u32,
    still: f32,
    anchor: DVec3,
    yaw: f32,
    pitch: f32,
    spin: f32,
    recheck: f32,
    blocked: f32,
}

impl Director {
    pub(crate) fn new() -> Self {
        Self {
            kind: None,
            t: 0.0,
            len: 0.0,
            n: 0,
            still: 0.0,
            anchor: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            spin: 1.0,
            recheck: 0.0,
            blocked: 0.0,
        }
    }

    pub(crate) fn frame(&mut self, dt: f32, p: &mut Player, world: &scene::World) -> Camera {
        let (at, heading, c) = p.vehicle.orbit_target();
        let pivot = camera_arm::lift_pivot(world, orbit_pivot(at, heading, c));
        let kmh = p.vehicle.physics.velocity_kmh();
        self.still = if kmh.abs() < 1.0 {
            self.still + dt
        } else {
            0.0
        };
        self.t += dt;
        let (s, co) = heading.to_radians().sin_cos();
        let passed = self.kind == Some(Kind::Trackside)
            && ((pivot - self.anchor).dot(DVec3::new(s, co, 0.0)) > PASSED_BY
                || pivot.distance(self.anchor) > TOO_FAR);
        if self.kind == Some(Kind::Trackside) {
            self.recheck += dt;
            if self.recheck >= RECHECK {
                let clear = clear_view(world, self.anchor, pivot);
                self.blocked = blocked_after(self.blocked, clear, self.recheck);
                self.recheck = 0.0;
            }
        }
        let stale = match self.kind {
            None => true,
            Some(Kind::Orbit) => self.t >= self.len || self.still == 0.0,
            Some(_) => {
                self.t >= self.len
                    || passed
                    || self.still >= ORBIT_AFTER_STILL
                    || self.blocked >= BLOCKED_CUT
            }
        };
        if stale {
            self.cut(pivot, heading, kmh / 3.6, world);
            p.arm.reset();
        }
        let f = self.t / self.len;
        let kind = self.kind.unwrap_or(Kind::Chase);
        let mut cam = Camera {
            position: pivot,
            yaw: self.yaw,
            pitch: self.pitch,
            roll: 0.0,
            fov_deg: fov_for(kind, f),
            near: 0.1,
            far: 6000.0,
        };
        match kind {
            Kind::Trackside => {
                let (yaw, pitch) = look_at(self.anchor, pivot);
                self.yaw = ease_angle(self.yaw, yaw, PAN_RATE, dt);
                self.pitch += (pitch - self.pitch) * (1.0 - (-PAN_RATE * dt).exp());
                cam.position = self.anchor;
                cam.yaw = self.yaw;
                cam.pitch = self.pitch;
            }
            Kind::Chase => {
                let want = heading as f32 + 22.0 * self.spin;
                self.yaw = ease_angle(self.yaw, want, 2.0, dt);
                cam.yaw = self.yaw;
                cam = p.camera_clipped(cam, world, 9.0, dt);
            }
            Kind::Orbit => {
                self.yaw = (self.yaw + 12.0 * self.spin * dt).rem_euclid(360.0);
                cam.yaw = self.yaw;
                cam = p.camera_clipped(cam, world, 12.0, dt);
            }
        }
        cam
    }

    fn cut(&mut self, pivot: DVec3, heading: f64, speed_ms: f32, world: &scene::World) {
        self.n += 1;
        self.spin = -self.spin;
        self.t = 0.0;
        self.recheck = 0.0;
        self.blocked = 0.0;
        let mut kind = pick_kind(self.kind, self.still);
        if kind == Kind::Trackside {
            let spot = trackside_candidates(pivot, heading, speed_ms, self.spin as f64)
                .into_iter()
                .find_map(|c| {
                    let g = world.ground_height(c.x, c.y)?;
                    let p = DVec3::new(c.x, c.y, g + EYE_ABOVE_GROUND);
                    clear_view(world, pivot, p).then_some(p)
                });
            match spot {
                Some(p) => self.anchor = p,
                None => kind = Kind::Chase,
            }
        }
        self.kind = Some(kind);
        self.len = shot_length(kind, self.n);
        match kind {
            Kind::Trackside => (self.yaw, self.pitch) = look_at(self.anchor, pivot),
            Kind::Chase => {
                self.yaw = heading as f32 + 22.0 * self.spin;
                self.pitch = 2.0;
            }
            Kind::Orbit => {
                self.yaw = heading as f32 + 150.0 * self.spin;
                self.pitch = -6.0;
            }
        }
    }
}

fn clear_view(world: &scene::World, from: DVec3, to: DVec3) -> bool {
    let d = to - from;
    let dist = d.length();
    if dist < 0.1 {
        return true;
    }
    let dir = d / dist;
    let right = dir.cross(DVec3::Z).normalize_or_zero();
    let up = right.cross(dir);
    camera_arm::free_length(world, from, dir, right, up, dist) >= dist - 0.05
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_is_cut_only_when_the_view_stays_blocked() {
        let mut blocked = 0.0;
        blocked = blocked_after(blocked, false, RECHECK);
        assert!(blocked < BLOCKED_CUT, "one blocked look is a lamp post");
        blocked = blocked_after(blocked, true, RECHECK);
        assert_eq!(blocked, 0.0);
        for _ in 0..3 {
            blocked = blocked_after(blocked, false, RECHECK);
        }
        assert!(blocked >= BLOCKED_CUT);
    }

    #[test]
    fn stopped_bus_is_orbited_and_moving_shots_alternate() {
        assert_eq!(pick_kind(None, 0.0), Kind::Trackside);
        assert_eq!(pick_kind(Some(Kind::Trackside), 0.0), Kind::Chase);
        assert_eq!(pick_kind(Some(Kind::Chase), 0.5), Kind::Trackside);
        assert_eq!(pick_kind(Some(Kind::Chase), 3.0), Kind::Orbit);
        assert_eq!(pick_kind(Some(Kind::Orbit), 0.0), Kind::Trackside);
    }

    #[test]
    fn trackside_spots_are_ahead_and_beside_the_road() {
        // heading 90: due east, so ahead is +x and right is -y
        let spots = trackside_candidates(DVec3::ZERO, 90.0, 10.0, 1.0);
        assert!((spots[0].x - 60.0).abs() < 1e-6 && (spots[0].y + 7.0).abs() < 1e-6);
        assert!(spots[1].x < spots[0].x && (spots[1].y - spots[0].y).abs() < 1e-6);
        assert!((spots[2].y - 7.0).abs() < 1e-6);
        let slow = trackside_candidates(DVec3::ZERO, 90.0, 0.0, 1.0);
        assert!((slow[0].x - 30.0).abs() < 1e-6);
    }

    #[test]
    fn look_at_points_the_camera_at_the_target() {
        let (yaw, pitch) = look_at(DVec3::ZERO, DVec3::new(0.0, 10.0, 0.0));
        assert!(yaw.abs() < 1e-4 && pitch.abs() < 1e-4);
        let (yaw, pitch) = look_at(DVec3::ZERO, DVec3::new(10.0, 0.0, 10.0));
        assert!((yaw - 90.0).abs() < 1e-4 && (pitch - 45.0).abs() < 1e-4);
    }

    #[test]
    fn angles_ease_the_short_way_round() {
        let a = ease_angle(350.0, 10.0, 5.0, 0.1);
        assert!(a > 350.0 || a < 10.0, "{a}");
        assert!((ease_angle(10.0, 10.0, 5.0, 0.1) - 10.0).abs() < 1e-4);
        assert!(ease_angle(0.0, 90.0, 5.0, 100.0) > 89.9);
    }

    #[test]
    fn lens_zooms_in_gently_within_a_shot() {
        for k in [Kind::Trackside, Kind::Chase, Kind::Orbit] {
            assert!(fov_for(k, 1.0) < fov_for(k, 0.0));
            assert_eq!(fov_for(k, 5.0), fov_for(k, 1.0));
        }
    }
}
