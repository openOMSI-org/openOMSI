//! Where the parts of something on four legs are.

use super::PARTS;
use super::model::{Joints, Model};
use crate::shape::{Patch, Ring, Shape, ring};
use glam::{DVec3, Mat4, Vec3};
use omsi_geometry::MeshData;
use std::f32::consts::TAU;

/// How far a leg swings at a walk and at full speed (radians).
const SWING: (f32, f32) = (0.36, 0.72);
/// How far forward the hind legs lie when it sits (radians).
const FOLDED: f32 = 1.5;
const LEAD: Patch = Patch::new(0.5, 0.5, 0.5, 0.5);

fn swing(speed: f32) -> f32 {
    SWING.0 + (SWING.1 - SWING.0) * crate::ramp(1.0, 4.5, speed)
}

/// Steps a second at `speed` on legs `long` metres long, so that the feet do not slide.
pub fn steps(speed: f32, long: f32) -> f32 {
    speed / (4.0 * swing(speed) * long.max(0.05))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stance {
    pub speed: f32,
    pub gait: f32,
    /// 0 on its legs, 1 sitting.
    pub sitting: f32,
    /// The head up (radians) and to the left.
    pub nod: f32,
    pub turn: f32,
    /// The tail up, and to the side.
    pub tail: f32,
    pub wag: f32,
}

impl Stance {
    /// Each part's place about the feet.
    pub fn parts(&self, j: &Joints, heading: f64) -> [Option<Mat4>; PARTS] {
        let sit = self.sitting * self.sitting * (3.0 - 2.0 * self.sitting);
        let turn = Mat4::from_rotation_x;
        let go = Mat4::from_translation;
        let folded = FOLDED * sit;
        let seat = 0.07 * j.hind.z - turn(FOLDED).transform_vector3(j.hock).z;
        let hip = j.hind + Vec3::Z * (seat - j.hind.z) * sit;
        let reach = j.front.y - j.hind.y;
        let slope = ((j.front.z - hip.z) / reach).clamp(-0.9, 0.9).asin() * sit;
        let bob = 0.012 * j.front.z / 0.4 * (self.gait * TAU * 2.0).sin() * self.speed.min(1.0);
        let trunk = Mat4::from_rotation_z(-heading as f32)
            * go(Vec3::new(0.0, hip.y, hip.z + bob))
            * turn(slope)
            * go(Vec3::new(0.0, -j.hind.y, -j.hind.z));
        let fast = crate::ramp(2.2, 3.6, self.speed);
        let amount = swing(self.speed) * crate::ramp(0.03, 0.5, self.speed);
        let leg = |side: f32, hind: bool| {
            let walk = match (hind, side > 0.0) {
                (true, false) => 0.0,
                (false, false) => 0.25,
                (true, true) => 0.5,
                (false, true) => 0.75,
            };
            let run = if hind { 0.0 } else { 0.5 } + 0.04 * side;
            let phase = (self.gait + walk + (run - walk) * fast) * TAU;
            let (top, knee) = if hind {
                (j.hind, j.hock)
            } else {
                (j.front, j.knee)
            };
            let bend = phase.cos().max(0.0) * amount;
            let (upper, lower) = if hind {
                (folded - slope, 0.25 * sit - 0.7 * bend)
            } else {
                (-slope, -1.5 * bend)
            };
            let lift = if hind { 0.3 } else { 0.5 } * bend;
            let first = trunk
                * go(top * Vec3::new(side, 1.0, 1.0))
                * turn(upper + amount * phase.sin() + lift);
            [Some(first), Some(first * go(knee) * turn(lower))]
        };
        let [a, b] = leg(1.0, false);
        let [c, d] = leg(-1.0, false);
        let [e, f] = leg(1.0, true);
        let [g, h] = leg(-1.0, true);
        let head = trunk
            * go(j.head)
            * turn(-0.75 * slope)
            * Mat4::from_rotation_z(self.turn)
            * turn(self.nod);
        let tail = trunk
            * go(j.tail)
            * Mat4::from_rotation_z(self.wag)
            * turn(-self.tail * (1.0 - sit) - slope * 0.9 * sit);
        let body = trunk * go(j.trunk);
        [
            Some(body),
            Some(head),
            Some(tail),
            a,
            b,
            c,
            d,
            e,
            f,
            g,
            h,
            None,
        ]
    }
}

/// The lead from the `collar` on a pet's trunk to a hand `to` from its feet.
pub fn lead(trunk: Mat4, collar: Vec3, to: DVec3) -> Mat4 {
    let collar = trunk.transform_point3(collar);
    let way = to.as_vec3() - collar;
    let long = way.length().max(0.01);
    let y = way / long;
    let x = y.cross(Vec3::Z).normalize_or(Vec3::X);
    let z = x.cross(y);
    Mat4::from_cols(
        x.extend(0.0),
        (y * long).extend(0.0),
        z.extend(0.0),
        collar.extend(1.0),
    )
}

/// The meshes of `m` in the order of the parts.
pub fn meshes(m: Model) -> Vec<MeshData> {
    let rope: Vec<Ring> = (0..=8)
        .map(|i| {
            let t = i as f32 / 8.0;
            ring(0.0, t, -0.5 * t * (1.0 - t), 0.005, 0.005)
        })
        .collect();
    let rope = Shape::default().tube(&rope, 4, LEAD, (0.88, 0.88)).mesh();
    let [[upper, lower], [thigh, shank]] = m.legs;
    vec![
        m.trunk,
        m.head,
        m.tail,
        upper.clone(),
        lower.clone(),
        upper,
        lower,
        thigh.clone(),
        shank.clone(),
        thigh,
        shank,
        rope,
    ]
}
