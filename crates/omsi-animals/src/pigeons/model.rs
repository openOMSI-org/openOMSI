//! The town pigeon's shape and plumage. It looks along +y, its feet at the origin.

use crate::shape::{Patch, Ring, Shape, picture, rgb, ring, speckle};
use glam::Vec3;
use omsi_geometry::MeshData;

const PLUMAGE: Patch = Patch::new(0.0, 0.0, 0.5, 0.5);
const TAIL: Patch = Patch::new(0.0, 0.3, 0.075, 0.2);
const SPREAD: Patch = Patch::new(0.5, 0.0, 0.5, 0.5);
const FOLDED: Patch = Patch::new(0.0, 0.5, 0.5, 0.5);
const PLAIN: Patch = Patch::new(0.5, 0.5, 0.5, 0.5);
const LEG: (f32, f32) = (0.12, 0.12);
const EYE: (f32, f32) = (0.38, 0.38);
const BEAK: (f32, f32) = (0.62, 0.62);
const CERE: (f32, f32) = (0.88, 0.88);

/// The body is drawn this much higher than it stands (m).
const LOW: f32 = 0.024;

/// Where the head turns on the body, the body on the legs and a wing on the body (right).
pub const NECK: Vec3 = Vec3::new(0.0, 0.088, 0.196 - LOW);
pub const HIP: Vec3 = Vec3::new(0.0, 0.0, 0.1 - LOW);
pub const SHOULDER: Vec3 = Vec3::new(0.03, 0.05, 0.025);

/// How many plumages there are ([`plumage`]).
pub const LOOKS: usize = 5;
pub const PICTURE: u32 = 128;

/// The meshes of a pigeon.
pub struct Model {
    /// On the ground: the body with its wings folded, about the hip.
    pub body: MeshData,
    pub legs: MeshData,
    /// Neck and head, about the neck.
    pub head: MeshData,
    /// In the air: body, head and tail in one, about its middle.
    pub flying: MeshData,
    /// A wing, its root at the origin: the right one along +x, the left one along -x.
    pub wings: [MeshData; 2],
}

fn about(rings: &[Ring], pivot: Vec3) -> Vec<Ring> {
    rings
        .iter()
        .map(|r| Ring {
            at: r.at - Vec3::Z * LOW - pivot,
            ..*r
        })
        .collect()
}

fn skull(shape: Shape, by: Vec3) -> Shape {
    let by = by + Vec3::Z * LOW;
    let beak = [
        ring(0.0, 0.02, 0.0, 0.0065, 0.006),
        ring(0.0, 0.03, -0.0015, 0.0045, 0.0045),
        ring(0.0, 0.041, -0.005, 0.0015, 0.002),
    ];
    let cere = [
        ring(0.0, 0.019, 0.003, 0.005, 0.004),
        ring(0.0, 0.026, 0.0035, 0.004, 0.0035),
    ];
    let mut shape =
        shape
            .tube(&about(&beak, -by), 6, PLAIN, BEAK)
            .tube(&about(&cere, -by), 6, PLAIN, CERE);
    for side in [-1.0, 1.0] {
        let eye = by + Vec3::new(0.0145 * side, 0.007, 0.003 - LOW);
        shape = shape.ball(eye, 0.0042, PLAIN, EYE);
    }
    shape
}

fn head() -> MeshData {
    let rings = [
        ring(0.0, 0.068, 0.17, 0.026, 0.026),
        ring(0.0, 0.088, 0.196, 0.029, 0.029),
        ring(0.0, 0.096, 0.217, 0.021, 0.022),
        ring(0.0, 0.1, 0.234, 0.0175, 0.02),
        ring(0.0, 0.107, 0.249, 0.0172, 0.0185),
        ring(0.0, 0.119, 0.256, 0.015, 0.0145),
        ring(0.0, 0.13, 0.254, 0.008, 0.008),
    ];
    let shape = Shape::default().tube(&about(&rings, NECK), 10, PLUMAGE, (0.74, 1.0));
    skull(shape, Vec3::new(0.0, 0.108, 0.25 - LOW) - NECK).mesh()
}

fn body() -> MeshData {
    let trunk = [
        ring(0.0, -0.178, 0.092, 0.024, 0.003),
        ring(0.0, -0.13, 0.103, 0.026, 0.007),
        ring(0.0, -0.085, 0.116, 0.029, 0.02),
        ring(0.0, -0.045, 0.127, 0.044, 0.037),
        ring(0.0, 0.0, 0.138, 0.055, 0.051),
        ring(0.0, 0.04, 0.152, 0.056, 0.055),
        ring(0.0, 0.068, 0.17, 0.045, 0.046),
        ring(0.0, 0.084, 0.187, 0.032, 0.034),
    ];
    let mut shape = Shape::default().tube(&about(&trunk, HIP), 12, PLUMAGE, (0.0, 0.78));
    for side in [-1.0f32, 1.0] {
        let wing = [
            ring(0.03 * side, 0.066, 0.166, 0.012, 0.016),
            ring(0.05 * side, 0.045, 0.156, 0.013, 0.034),
            ring(0.055 * side, 0.01, 0.147, 0.012, 0.042),
            ring(0.05 * side, -0.035, 0.139, 0.011, 0.037),
            ring(0.037 * side, -0.08, 0.128, 0.009, 0.026),
            ring(0.021 * side, -0.125, 0.116, 0.006, 0.014),
            ring(0.011 * side, -0.155, 0.108, 0.003, 0.005),
        ];
        shape = shape.tube(&about(&wing, HIP), 8, FOLDED, (0.0, 1.0));
    }
    shape.mesh()
}

fn legs() -> MeshData {
    let mut shape = Shape::default();
    for side in [-1.0f32, 1.0] {
        let x = 0.021 * side;
        let leg = [
            ring(x, 0.0, 0.08, 0.012, 0.014),
            ring(x, -0.008, 0.056, 0.007, 0.008),
            ring(x, -0.01, 0.04, 0.0036, 0.0036),
            ring(x, 0.004, 0.004, 0.0034, 0.0034),
        ];
        shape = shape.tube(&leg, 5, PLAIN, LEG);
        for way in [-0.55f32, 0.0, 0.55, 3.14] {
            let long = if way > 3.0 { 0.014 } else { 0.028 };
            let (s, c) = way.sin_cos();
            let toe = [
                ring(x, 0.004, 0.004, 0.0034, 0.0034),
                ring(x + s * long, 0.004 + c * long, 0.002, 0.0014, 0.0014),
            ];
            shape = shape.tube(&toe, 4, PLAIN, LEG);
        }
    }
    shape.mesh()
}

fn flying() -> MeshData {
    let trunk = [
        ring(0.0, -0.09, 0.0, 0.018, 0.012),
        ring(0.0, -0.06, 0.0, 0.032, 0.026),
        ring(0.0, -0.01, -0.003, 0.05, 0.044),
        ring(0.0, 0.04, -0.003, 0.052, 0.048),
        ring(0.0, 0.085, 0.004, 0.038, 0.038),
        ring(0.0, 0.115, 0.012, 0.024, 0.025),
        ring(0.0, 0.138, 0.018, 0.0175, 0.019),
        ring(0.0, 0.155, 0.02, 0.014, 0.014),
        ring(0.0, 0.166, 0.018, 0.007, 0.007),
    ];
    let shape = Shape::default()
        .tube(&trunk, 12, PLUMAGE, (0.16, 1.0))
        .sheet(3, 6, TAIL, |u, v| {
            let a = (v - 0.5) * 1.15;
            let r = 0.02 + 0.105 * (1.0 - u) * (1.0 - 0.25 * a * a);
            Vec3::new(a.sin() * r, -0.06 - a.cos() * r, 0.002)
        });
    skull(shape, Vec3::new(0.0, 0.143, 0.02)).mesh()
}

fn wing(side: f32) -> MeshData {
    Shape::default()
        .sheet(9, 4, SPREAD, |u, v| {
            let lead = 0.045 * (u * 2.1).min(1.0) - 0.11 * ((u - 0.48).max(0.0) / 0.52).powf(1.7);
            let chord = 0.125 * (1.0 - 0.18 * u) * (1.0 - u.powf(4.5)).max(0.0).sqrt() + 0.004;
            let arch = 0.016 * (1.0 - (2.0 * v - 0.7).powi(2)) * (1.0 - 0.6 * u);
            Vec3::new(
                side * 0.3 * u,
                lead + 0.01 - chord * v,
                arch + 0.03 * u - 0.045 * u * u,
            )
        })
        .mesh()
}

pub fn model() -> Model {
    Model {
        body: body(),
        legs: legs(),
        head: head(),
        flying: flying(),
        wings: [wing(1.0), wing(-1.0)],
    }
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    crate::ramp(a, b, x)
}

/// The picture of plumage `look` (`PICTURE` squared, RGBA).
pub fn plumage(look: usize) -> Vec<u8> {
    let (pale, back, dark) = match look {
        0 | 1 => (rgb(150, 158, 170), rgb(122, 130, 144), rgb(44, 47, 55)),
        2 => (rgb(112, 118, 128), rgb(96, 102, 113), rgb(40, 42, 49)),
        3 => (rgb(66, 69, 78), rgb(58, 61, 70), rgb(34, 35, 41)),
        _ => (rgb(214, 208, 200), rgb(150, 112, 88), rgb(110, 74, 56)),
    };
    let checkered = look == 2;
    picture(PICTURE, |x, y| {
        let (u, v) = (x.fract_in_half(), y.fract_in_half());
        let grain = 1.0 + 0.05 * speckle(x, y, 60.0, look as u32);
        let c = match (x < 0.5, y < 0.5) {
            (true, true) => {
                let mut c = pale.lerp(back, step(0.3, 0.8, v));
                let tail = 1.0 - step(0.16, 0.24, u);
                c = c.lerp(back * 0.9, tail);
                c = c.lerp(dark, (1.0 - step(0.03, 0.05, u)).max(0.0));
                let rump = step(0.2, 0.26, u) * (1.0 - step(0.34, 0.42, u)) * step(0.6, 0.8, v);
                c = c.lerp(rgb(196, 200, 206), rump * if look < 2 { 0.8 } else { 0.2 });
                let hood = step(0.55, 0.7, u);
                c = c.lerp(back * 0.68, hood);
                let sheen = step(0.66, 0.73, u) * (1.0 - step(0.82, 0.88, u));
                let green = rgb(62, 112, 92);
                let purple = rgb(112, 76, 118);
                let band = green.lerp(purple, 1.0 - step(0.72, 0.78, u));
                c.lerp(band, sheen * if look == 4 { 0.35 } else { 0.75 })
            }
            (false, true) => {
                let mut c = pale;
                let bar =
                    |at: f32| step(at - 0.05, at - 0.02, v) * (1.0 - step(at + 0.05, at + 0.08, v));
                let bars = (bar(0.5) + bar(0.74)).min(1.0) * (1.0 - step(0.42, 0.55, u));
                c = c.lerp(dark, bars * if look == 3 { 0.3 } else { 0.95 });
                c = c.lerp(back * 0.72, step(0.5, 0.85, u) * step(0.15, 0.5, v));
                let quills = (u * 42.0).sin() * 0.06 * step(0.35, 0.6, v);
                c.lerp(dark, step(0.86, 1.0, v) * 0.5) * (1.0 + quills)
            }
            (true, false) => {
                let mut c = pale;
                let slant = u + 0.12 * (v - 0.5);
                let bar = |at: f32| {
                    step(at - 0.045, at - 0.025, slant)
                        * (1.0 - step(at + 0.025, at + 0.045, slant))
                };
                let bars = (bar(0.5) + bar(0.66)).min(1.0);
                c = c.lerp(dark, bars * if look == 3 { 0.3 } else { 0.95 });
                if checkered && slant < 0.5 {
                    let check = (u * 46.0).sin() * (v * 30.0).sin();
                    c = c.lerp(dark, step(0.1, 0.5, check) * 0.8);
                }
                c.lerp(dark, step(0.76, 0.86, slant))
            }
            (false, false) => match u {
                u if u < 0.25 => rgb(176, 78, 72),
                u if u < 0.5 => rgb(206, 104, 40),
                u if u < 0.75 => rgb(58, 54, 56),
                _ => rgb(214, 210, 204),
            },
        };
        c * grain
    })
}

trait Halves {
    fn fract_in_half(self) -> f32;
}

impl Halves for f32 {
    fn fract_in_half(self) -> f32 {
        (self * 2.0).fract()
    }
}
