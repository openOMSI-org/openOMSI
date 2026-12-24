//! The other players' buses round this one (LAN play): what it runs into like any other
//! vehicle, and the blow it takes when one of them ran into it.

use super::{DynamicImpact, VehicleInstance};
use crate::collision::Obb;
use crate::rigid::{CRASH_SPEED, RESTITUTION};
use glam::{DVec2, DVec3, Vec2, Vec3};

/// The players' keys among the moving obstacles start here, clear of the AI cars' ids.
const PEER_KEY: u64 = 1 << 40;

#[derive(Default)]
pub struct Peers {
    pub boxes: Vec<Obb>,
    /// Players this bus has just had an accident with: touching them again is the same one.
    pub settled: Vec<u32>,
    pub(super) hits: Vec<(u32, DynamicImpact)>,
    /// How long (s) this driver still answers for nothing: another player ran into the bus.
    pub(super) blameless: f32,
}

pub fn peer_box(body: Obb, velocity: DVec2, mass: f32, player: u32) -> Obb {
    body.moving(velocity, mass, PEER_KEY + player as u64)
}

fn peer_of(obstacle_id: i64) -> Option<u32> {
    u32::try_from(-2 - obstacle_id - PEER_KEY as i64).ok()
}

/// A blow of another player's bus, as that player's game saw it (world frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blow {
    pub point: DVec3,
    /// The way it pushes this bus (unit, level).
    pub push: DVec3,
    /// How fast the two closed (m/s).
    pub speed: f32,
    /// This bus's own speed along `push` before it (m/s; negative when it was coming on).
    pub before: f32,
    /// The other bus's mass (kg).
    pub mass: f32,
}

/// The other bus is the striker from this part of the closing speed on; around a half (head
/// on) both are.
const STRIKER: f32 = 0.6;

/// The jolt of a blow and what it throws the bus into are over after this time (s).
const BLAMELESS: f32 = 2.0;

/// The part of the closing `speed` that `o` brought, pushed along `push` by the hit.
fn brought_by(o: &Obb, push: Vec2, speed: f32) -> f32 {
    -o.velocity.as_vec2().dot(push) / speed.max(0.01)
}

/// How much of a crash's energy one of two players' buses takes, by the part of the closing
/// speed the other one brought (0..1): the one run into is hurt three times as much as the
/// one that ran into it, two that meet head on alike.
pub fn crash_toll(brought_by_other: f32) -> f32 {
    0.5 + brought_by_other.clamp(0.0, 1.0)
}

/// What a crash between two vehicles destroys (J).
pub fn crash_energy(speed: f32, a: f32, b: f32) -> f32 {
    let e = if speed > 1.0 { RESTITUTION } else { 0.0 };
    0.5 * speed * speed * (1.0 - e * e) / (1.0 / a.max(1.0) + 1.0 / b.max(1.0))
}

impl VehicleInstance {
    /// Whether a hit with `o` is no accident to count here: one already told, or one the
    /// other player brought about, whose game tells it with the speeds of the moment.
    pub(super) fn told_by(&self, o: &Obb, push: Vec2, speed: f32) -> bool {
        peer_of(o.id).is_some_and(|id| {
            self.peers.settled.contains(&id) || brought_by(o, push, speed) > STRIKER
        })
    }

    /// What this bus takes of a crash of `energy` with `o`, which it pushes along `push`.
    pub(super) fn taken_of(&self, energy: f32, o: &Obb, push: Vec2, speed: f32) -> f32 {
        if peer_of(o.id).is_none() {
            return energy;
        }
        // (the rigid body counts in what it gave the other bus)
        let energy = energy.min(crash_energy(speed, self.physics.mass_kg, o.mass));
        energy * crash_toll(brought_by(o, push, speed))
    }

    pub(super) fn hand_impact(&mut self, impact: DynamicImpact) {
        match peer_of(impact.obstacle_id) {
            // (a push with no energy moves an AI car; a player's bus is moved by its own game)
            Some(id) if impact.energy > 0.0 => {
                self.peers.settled.push(id);
                self.peers.hits.push((id, impact));
            }
            Some(_) => {}
            None => self.dynamic_impacts.push(impact),
        }
    }

    /// The other player's bus brought `brought` (0..1) of the closing speed of a crash.
    pub fn run_into_by_player(&mut self, brought: f32) {
        if brought > STRIKER {
            self.peers.blameless = BLAMELESS;
        }
    }

    /// Another player has just run into this bus: its driver loses no points for it.
    pub fn blameless(&self) -> bool {
        self.peers.blameless > 0.0
    }

    pub fn take_peer_hits(&mut self) -> Vec<(u32, DynamicImpact)> {
        std::mem::take(&mut self.peers.hits)
    }

    /// A point of the world on (or in) this body, in its frame: the other game had it where
    /// the bus was, or on a rear section, which here hangs on the front one.
    fn on_body(&self, point: DVec3) -> Vec3 {
        let bb = self.damage_box();
        let (half, mid) = (
            Vec3::new(bb[0], bb[1], bb[2]) * 0.5,
            Vec3::new(bb[3], bb[4], bb[5]),
        );
        self.body_rotation()
            .inverse()
            .transform_point3((point - self.position).as_vec3())
            .clamp(mid - half, mid + half)
    }

    /// Thrown by another player's bus: up to the speed the two part at, so a bus its own
    /// step already stopped against the other is not thrown twice.
    pub fn thrown_by(&mut self, blow: &Blow) {
        let n = blow.push.as_vec3().with_z(0.0).normalize_or_zero();
        let e = if blow.speed > 1.0 { RESTITUTION } else { 0.0 };
        let at = self.position
            + self
                .body_rotation()
                .transform_point3(self.on_body(blow.point))
                .as_dvec3();
        let gain =
            |k: f32| (1.0 + e) * blow.speed * k / (k + 1.0 / blow.mass.max(1.0)) + blow.before;
        if let Some(rb) = self.rigid.as_mut() {
            let r = (at - rb.position).as_vec3().with_z(0.0);
            let k = rb.inv_mass_at(r, n);
            let now = (rb.velocity + rb.orientation.mul_vec3(rb.omega).cross(r)).dot(n);
            rb.apply_impulse(r, n * ((gain(k) - now).max(0.0) / k));
            if blow.speed >= CRASH_SPEED {
                rb.holding = false;
            }
        } else {
            let h = self.heading.to_radians();
            let along = Vec3::new(h.sin() as f32, h.cos() as f32, 0.0).dot(n);
            let now = self.physics.speed * along;
            self.physics.speed +=
                along * (gain(1.0 / self.physics.mass_kg.max(1.0)) - now).max(0.0);
        }
    }

    /// The dents, scripts and broken glass of a blow given in the world's frame.
    pub fn dented_by(&mut self, point: DVec3, push: DVec3, speed: f32, energy: f32) {
        let point = self.on_body(point);
        let push = self
            .body_rotation()
            .inverse()
            .transform_vector3(push.as_vec3());
        self.receive_dynamic_impact(point, push, speed, energy);
    }
}

#[cfg(test)]
#[path = "tests/peers.rs"]
mod tests;
