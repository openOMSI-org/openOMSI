//! The animals of the street as plain state and shapes: what they do around the viewer, and
//! their models and pictures, made from code. Nothing here draws or knows the simulation.

pub mod pets;
pub mod pigeons;
pub mod shape;
pub mod sky;
#[cfg(test)]
mod town;

use glam::{DVec2, DVec3, Mat4};
use omsi_geometry::MeshData;

/// What the animals ask of the map.
pub trait Surroundings {
    /// The height of the ground at `at`, for somebody standing about `near` high.
    fn floor(&self, at: DVec2, near: f64) -> Option<f64>;
    /// Whether `p` is inside a house or under its roof.
    fn covered(&self, p: DVec3) -> bool;
    /// Whether an animal may sit at `p`: on a pavement or a square, off the carriageway.
    fn pavement(&self, p: DVec3) -> bool;
    /// Whether `p` is off the carriageways and rails.
    fn off_road(&self, p: DVec3) -> bool;
}

/// Something animals keep away from: everything within `radius` of the line `from`-`to`.
#[derive(Clone, Copy, Debug)]
pub struct Danger {
    pub from: DVec3,
    pub to: DVec3,
    pub radius: f64,
}

impl Danger {
    /// How far outside the danger `p` is (m, negative inside it).
    pub fn clear(&self, p: DVec3) -> f64 {
        let (a, b) = (self.from.truncate(), self.to.truncate());
        let (ab, ap) = (b - a, p.truncate() - a);
        let t = (ap.dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
        let flat = (ap - ab * t).length();
        let above = (p.z - self.from.z.max(self.to.z) - 3.0).max(0.0);
        let below = (self.from.z.min(self.to.z) - p.z - 2.0).max(0.0);
        flat.max(above).max(below) - self.radius
    }
}

/// One step of the animals' time.
pub struct Moment<'a> {
    pub dt: f32,
    pub eye: DVec3,
    pub dangers: &'a [Danger],
}

/// The air and the place, as they decide how many animals are about.
#[derive(Clone, Copy, Debug)]
pub struct Air {
    /// °C.
    pub temp: f32,
    /// The sun's height (degrees).
    pub sun: f32,
    /// Rain or snow falling (0..1).
    pub falling: f32,
    /// How built-up the place is (0..1).
    pub urban: f32,
}

/// An animal as it stands: its look and where each of its parts is, none for a part not shown.
#[derive(Clone, Copy, Debug)]
pub struct Figure<const PARTS: usize> {
    pub look: usize,
    pub at: DVec3,
    /// Relative to `at`.
    pub parts: [Option<Mat4>; PARTS],
}

/// What a kind of animal is made of.
pub struct Wardrobe {
    /// The meshes of each model, in the order of the parts.
    pub models: Vec<Vec<MeshData>>,
    /// Each look's model and picture (RGBA).
    pub looks: Vec<(usize, Vec<u8>)>,
    /// The pictures' width and height.
    pub picture: u32,
    /// How large one must look to be drawn, against another object.
    pub detail: f32,
}

/// A place an animal may stand at, level with `near`.
pub(crate) fn sits(s: &impl Surroundings, p: DVec2, near: f64) -> Option<DVec3> {
    stands(s, p, near).filter(|at| s.pavement(*at))
}

/// The same, on grass and in yards too.
pub(crate) fn stands(s: &impl Surroundings, p: DVec2, near: f64) -> Option<DVec3> {
    let at = p.extend(s.floor(p, near)?);
    ((at.z - near).abs() < 0.3 && !s.covered(at) && s.off_road(at)).then_some(at)
}

pub(crate) fn ramp(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Debug)]
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// 0..1.
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f32) as usize).min(n.saturating_sub(1))
    }

    /// A point of the ring between `near` and `far` metres: every distance is as likely.
    pub fn ring(&mut self, near: f64, far: f64) -> DVec2 {
        let r = near + (far - near) * f64::from(self.unit());
        DVec2::from_angle(f64::from(self.unit()) * std::f64::consts::TAU) * r
    }
}

/// The unit vector of a compass heading (radians clockwise from north).
pub(crate) fn ahead(heading: f64) -> DVec2 {
    DVec2::new(heading.sin(), heading.cos())
}

pub(crate) fn heading_of(v: DVec2) -> f64 {
    v.x.atan2(v.y)
}

/// `a` turned towards `b` by at most `most` (radians).
pub(crate) fn turned(a: f64, b: f64, most: f64) -> f64 {
    a + angle_to(a, b).clamp(-most, most)
}

pub(crate) fn angle_to(a: f64, b: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    (b - a + PI).rem_euclid(TAU) - PI
}
