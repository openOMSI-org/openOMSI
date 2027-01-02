//! The birds of the sky: geese, swifts and rooks. They look along +y, a wing's root at the
//! origin.

use crate::Wardrobe;
use crate::shape::{Patch, Ring, Shape, picture, rgb, ring, speckle};
use glam::Vec3;
use omsi_geometry::MeshData;

const BODY: Patch = Patch::new(0.0, 0.0, 1.0, 0.5);
const WING: Patch = Patch::new(0.0, 0.5, 1.0, 0.5);
const PICTURE: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Goose,
    Swift,
    Rook,
}

pub const KINDS: [Kind; 3] = [Kind::Goose, Kind::Swift, Kind::Rook];

struct Build {
    /// Where the right wing is on the body.
    shoulder: Vec3,
    body: &'static [[f32; 4]],
    /// The tail's start, length and width; how deep it is forked.
    tail: [f32; 4],
    /// A wing's length and width, how far its tip lies back, and how soon it narrows.
    wing: [f32; 4],
}

/// `body`: the place along the bird, its height and the half width and height there (m).
const GOOSE: Build = Build {
    shoulder: Vec3::new(0.06, 0.06, 0.04),
    body: &[
        [-0.32, 0.02, 0.02, 0.015],
        [-0.22, 0.01, 0.07, 0.055],
        [-0.08, 0.0, 0.105, 0.1],
        [0.07, 0.0, 0.1, 0.1],
        [0.18, 0.015, 0.065, 0.065],
        [0.26, 0.03, 0.034, 0.036],
        [0.42, 0.045, 0.024, 0.026],
        [0.5, 0.055, 0.032, 0.034],
        [0.55, 0.05, 0.026, 0.026],
        [0.61, 0.04, 0.008, 0.008],
    ],
    tail: [-0.26, 0.16, 0.11, 0.0],
    wing: [0.76, 0.24, 0.2, 3.4],
};
const SWIFT: Build = Build {
    shoulder: Vec3::new(0.012, 0.018, 0.006),
    body: &[
        [-0.06, 0.0, 0.006, 0.005],
        [-0.035, 0.0, 0.013, 0.012],
        [0.0, 0.0, 0.019, 0.018],
        [0.035, 0.001, 0.018, 0.017],
        [0.06, 0.002, 0.014, 0.013],
        [0.075, 0.001, 0.005, 0.005],
    ],
    tail: [-0.045, 0.045, 0.02, 0.5],
    wing: [0.2, 0.05, 0.13, 1.5],
};
const ROOK: Build = Build {
    shoulder: Vec3::new(0.035, 0.03, 0.02),
    body: &[
        [-0.15, 0.005, 0.015, 0.012],
        [-0.1, 0.0, 0.04, 0.034],
        [0.0, 0.0, 0.056, 0.052],
        [0.08, 0.002, 0.048, 0.046],
        [0.13, 0.01, 0.032, 0.033],
        [0.165, 0.015, 0.029, 0.029],
        [0.19, 0.012, 0.014, 0.014],
        [0.235, 0.004, 0.003, 0.003],
    ],
    tail: [-0.11, 0.14, 0.07, 0.0],
    wing: [0.42, 0.16, 0.07, 4.0],
};

fn build(kind: Kind) -> &'static Build {
    match kind {
        Kind::Goose => &GOOSE,
        Kind::Swift => &SWIFT,
        Kind::Rook => &ROOK,
    }
}

/// How much larger than life a bird is: at its own size a screen has no pixels for it.
pub fn size(kind: Kind) -> f32 {
    match kind {
        Kind::Goose => 1.15,
        Kind::Swift => 2.0,
        Kind::Rook => 1.35,
    }
}

pub fn shoulder(kind: Kind) -> Vec3 {
    build(kind).shoulder
}

fn meshes(kind: Kind) -> Vec<MeshData> {
    let b = build(kind);
    let rings: Vec<Ring> = b
        .body
        .iter()
        .map(|[y, z, wide, high]| ring(0.0, *y, *z, *wide, *high))
        .collect();
    let [start, long, wide, fork] = b.tail;
    let body = Shape::default()
        .tube(&rings, 8, BODY, (0.0, 1.0))
        .sheet(2, 4, WING, |u, v| {
            let side = 2.0 * v - 1.0;
            let end = long * (1.0 - fork * (1.0 - side.abs()));
            Vec3::new(side * wide * (0.45 + 0.55 * u), start - end * u, 0.004)
        })
        .mesh();
    let [span, chord, back, narrow] = b.wing;
    let wing = |side: f32| {
        Shape::default()
            .sheet(8, 3, WING, |u, v| {
                let bend = ((u - 0.35).max(0.0) / 0.65).powf(1.6);
                let lead = 0.1 * chord * (u * 3.0).min(1.0) - back * bend;
                let width = chord * (1.0 - u.powf(narrow)).max(0.0).sqrt() + 0.01 * chord;
                let arch = 0.1 * chord * (1.0 - (2.0 * v - 0.7).powi(2)) * (1.0 - u);
                let droop = span * (0.1 * u - 0.14 * u * u);
                Vec3::new(
                    side * span * u,
                    0.35 * chord + lead - width * v,
                    arch + droop,
                )
            })
            .mesh()
    };
    vec![body, wing(1.0), wing(-1.0)]
}

fn plumage(kind: Kind) -> Vec<u8> {
    let step = crate::ramp;
    picture(PICTURE, |x, y| {
        let (along, across) = (x, (y * 2.0).fract());
        let grain = 1.0 + 0.1 * speckle(x, y, 20.0, kind as u32);
        let c = match (kind, y < 0.5) {
            (Kind::Goose, true) => {
                let trunk = rgb(150, 140, 128).lerp(rgb(104, 92, 80), step(0.4, 0.7, across));
                let neck = trunk.lerp(rgb(96, 82, 70), step(0.5, 0.62, along));
                neck.lerp(rgb(214, 124, 52), step(0.93, 0.95, along))
            }
            (Kind::Goose, false) => {
                rgb(122, 112, 102).lerp(rgb(56, 50, 46), step(0.5, 0.8, across))
            }
            (Kind::Swift, _) => rgb(52, 46, 42),
            (Kind::Rook, true) => rgb(30, 30, 36).lerp(rgb(120, 116, 112), step(0.9, 0.95, along)),
            (Kind::Rook, false) => rgb(32, 32, 38),
        };
        c * grain
    })
}

/// The models and plumages, one look a kind.
pub fn wardrobe() -> Wardrobe {
    Wardrobe {
        models: KINDS.map(meshes).into(),
        looks: KINDS.iter().map(|k| (*k as usize, plumage(*k))).collect(),
        picture: PICTURE,
        detail: 0.08,
    }
}
