//! The other players' buses round this one (LAN play): what it runs into like any other
//! vehicle, and the blow it takes when one of them ran into it.

use super::{DynamicImpact, VehicleInstance};
use crate::collision::Obb;
use crate::rigid::RESTITUTION;
use glam::{DVec2, DVec3, Mat4, Vec2, Vec3};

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
    /// A blow on a rear section, which throws it in the next step.
    pub(super) thrown: Option<(usize, Blow)>,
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

impl Blow {
    /// How fast the struck point goes along `push` once the two part, for its inverse mass.
    pub(super) fn leaves(&self, inv_mass: f32) -> f32 {
        let e = if self.speed > 1.0 { RESTITUTION } else { 0.0 };
        (1.0 + e) * self.speed * inv_mass / (inv_mass + 1.0 / self.mass.max(1.0)) + self.before
    }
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

    /// The body of the train nearest to a point of the world (0: the front one) and the point
    /// on (or in) it: the other game had it where the bus was a moment ago.
    fn on_train(&self, point: DVec3) -> (usize, DVec3) {
        let on = |bb: [f32; 6], position: DVec3, turn: Mat4| {
            let (half, mid) = (
                Vec3::new(bb[0], bb[1], bb[2]) * 0.5,
                Vec3::new(bb[3], bb[4], bb[5]),
            );
            let p = turn
                .inverse()
                .transform_point3((point - position).as_vec3())
                .clamp(mid - half, mid + half);
            position + turn.transform_point3(p).as_dvec3()
        };
        let front = on(self.damage_box(), self.position, self.body_rotation());
        let off = |at: DVec3| at.distance_squared(point);
        self.trailers
            .iter()
            .enumerate()
            .filter_map(|(k, t)| Some((k + 1, on(t.ty.body_box()?, t.position, t.body_rotation()))))
            .fold((0, front), |a, b| if off(b.1) < off(a.1) { b } else { a })
    }

    /// Thrown by another player's bus: up to the speed the two part at, so a bus its own
    /// step already stopped against the other is not thrown twice.
    pub fn thrown_by(&mut self, blow: &Blow) {
        let n = blow.push.as_vec3().with_z(0.0).normalize_or_zero();
        let (body, at) = self.on_train(blow.point);
        let rails = self.on_rails();
        if self.throw_sections(body > 0, at, n, |m| blow.leaves(m)) {
            return;
        }
        let Some(rb) = self.rigid.as_mut() else {
            let h = self.heading.to_radians();
            let along = Vec3::new(h.sin() as f32, h.cos() as f32, 0.0).dot(n);
            let now = self.physics.speed * along;
            self.physics.speed +=
                along * (blow.leaves(1.0 / self.physics.mass_kg.max(1.0)) - now).max(0.0);
            return;
        };
        let towed = body
            .checked_sub(1)
            .filter(|k| !rails && self.trailers[*k].can_be_thrown());
        if let Some(k) = towed {
            let (point, push) = (at, n.as_dvec3());
            self.peers.thrown = Some((
                k,
                Blow {
                    point,
                    push,
                    ..*blow
                },
            ));
        } else {
            rb.thrown(at, n, |m| blow.leaves(m));
        }
    }

    /// The dents, scripts and broken glass of a blow given in the world's frame.
    pub fn dented_by(&mut self, point: DVec3, push: DVec3, speed: f32, energy: f32) {
        let to_front = self.body_rotation().inverse();
        let point = to_front.transform_point3((self.on_train(point).1 - self.position).as_vec3());
        let push = to_front.transform_vector3(push.as_vec3());
        self.receive_dynamic_impact(point, push, speed, energy);
    }
}

#[cfg(test)]
#[path = "tests/peers.rs"]
mod tests;
