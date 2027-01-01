//! The shapes and coats of dogs and cats. They look along +y, their feet at the origin.

use crate::shape::{Patch, Ring, Shape, picture, rgb, ring, speckle};
use glam::Vec3;
use omsi_geometry::MeshData;

const TRUNK: Patch = Patch::new(0.0, 0.0, 0.5, 0.5);
const HEAD: Patch = Patch::new(0.5, 0.0, 0.5, 0.5);
const LIMB: Patch = Patch::new(0.0, 0.5, 0.25, 0.5);
const TAIL: Patch = Patch::new(0.25, 0.5, 0.25, 0.5);
const PLAIN: Patch = Patch::new(0.5, 0.5, 0.5, 0.5);
const NOSE: (f32, f32) = (0.12, 0.12);
const EYE: (f32, f32) = (0.38, 0.38);
const EAR: (f32, f32) = (0.62, 0.62);
const COLLAR: (f32, f32) = (0.88, 0.88);

pub const PICTURE: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Retriever,
    Shepherd,
    Terrier,
    Cat,
}

/// Every pet there is: its kind and its coat.
pub const LOOKS: [(Kind, usize); 11] = [
    (Kind::Retriever, 0),
    (Kind::Retriever, 1),
    (Kind::Retriever, 2),
    (Kind::Shepherd, 3),
    (Kind::Terrier, 4),
    (Kind::Terrier, 5),
    (Kind::Cat, 6),
    (Kind::Cat, 7),
    (Kind::Cat, 8),
    (Kind::Cat, 9),
    (Kind::Cat, 10),
];
pub const DOGS: usize = 6;

/// Where the parts turn on each other, and how long the legs are (m).
#[derive(Clone, Copy, Debug)]
pub struct Joints {
    /// The middle of the trunk, the head and the tail on it.
    pub trunk: Vec3,
    pub head: Vec3,
    pub tail: Vec3,
    /// The right front and hind leg.
    pub front: Vec3,
    pub hind: Vec3,
    /// Where the lead is tied, on the trunk.
    pub collar: Vec3,
    /// From the top of a leg to its knee or hock.
    pub knee: Vec3,
    pub hock: Vec3,
}

pub struct Model {
    pub joints: Joints,
    pub trunk: MeshData,
    pub head: MeshData,
    pub tail: MeshData,
    /// Front and hind: the part above the knee and the one below it.
    pub legs: [[MeshData; 2]; 2],
}

fn scaled(rings: &[Ring], by: f32, pivot: Vec3) -> Vec<Ring> {
    rings
        .iter()
        .map(|r| Ring {
            at: (r.at - pivot) * by,
            wide: r.wide * by,
            high: r.high * by,
        })
        .collect()
}

/// A dog 0.6 m high at the shoulder; the others are made from it.
fn dog(size: f32, pricked: bool, bushy: f32, leg: f32, slim: f32, long: f32) -> Model {
    let low = 0.4 * (1.0 - leg);
    let joints = Joints {
        trunk: Vec3::new(0.0, 0.0, 0.47),
        head: Vec3::new(0.0, 0.4 * long, 0.66),
        tail: Vec3::new(0.0, -0.33 * long, 0.53),
        front: Vec3::new(0.075 * slim, 0.2 * long, 0.4),
        hind: Vec3::new(0.075 * slim, -0.24 * long, 0.42),
        collar: Vec3::new(0.0, 0.33 * long, 0.66),
        knee: Vec3::new(0.0, -0.015, -0.2 * leg),
        hock: Vec3::new(0.0, -0.055, -0.27 * leg),
    };
    let trunk = [
        ring(0.0, -0.35, 0.5, 0.03, 0.04),
        ring(0.0, -0.325, 0.495, 0.075, 0.085),
        ring(0.0, -0.25, 0.48, 0.1, 0.108),
        ring(0.0, -0.13, 0.48, 0.09, 0.098),
        ring(0.0, 0.0, 0.47, 0.098, 0.115),
        ring(0.0, 0.13, 0.455, 0.108, 0.135),
        ring(0.0, 0.23, 0.465, 0.1, 0.135),
        ring(0.0, 0.3, 0.505, 0.082, 0.115),
        ring(0.0, 0.35, 0.57, 0.063, 0.085),
        ring(0.0, 0.39, 0.63, 0.053, 0.065),
        ring(0.0, 0.415, 0.665, 0.045, 0.05),
    ]
    .map(|r| Ring {
        at: r.at * Vec3::new(1.0, long, 1.0),
        wide: r.wide * slim,
        ..r
    });
    let collar = [
        ring(0.0, 0.345, 0.563, 0.0, 0.0),
        ring(0.0, 0.347, 0.566, 0.068 * slim, 0.088),
        ring(0.0, 0.36, 0.588, 0.065 * slim, 0.082),
        ring(0.0, 0.362, 0.591, 0.0, 0.0),
    ]
    .map(|r| Ring {
        at: r.at * Vec3::new(1.0, long, 1.0),
        ..r
    });
    let muzzle = if size < 0.8 { 0.86 } else { 1.0 };
    let skull = [
        ring(0.0, -0.035, -0.01, 0.035, 0.04),
        ring(0.0, 0.0, 0.01, 0.055, 0.06),
        ring(0.0, 0.045, 0.024, 0.062, 0.062),
        ring(0.0, 0.085, 0.02, 0.055, 0.053),
        ring(0.0, 0.11, 0.004, 0.04, 0.04),
        ring(0.0, 0.16 * muzzle, -0.006, 0.033, 0.033),
        ring(0.0, 0.205 * muzzle, -0.009, 0.029, 0.027),
        ring(0.0, 0.222 * muzzle, -0.009, 0.016, 0.016),
    ];
    let mut head = Shape::default()
        .tube(&scaled(&skull, size, Vec3::ZERO), 12, HEAD, (0.0, 1.0))
        .ball(
            Vec3::new(0.0, 0.222 * muzzle, 0.004) * size,
            0.0125 * size,
            PLAIN,
            NOSE,
        );
    for side in [-1.0f32, 1.0] {
        let eye = Vec3::new(0.037 * side, 0.095, 0.036) * size;
        head = head.ball(eye, 0.0095 * size, PLAIN, EYE);
        let ear: &[Ring] = if pricked {
            &[
                ring(0.036 * side, 0.02, 0.06, 0.03, 0.016),
                ring(0.045 * side, 0.015, 0.1, 0.022, 0.011),
                ring(0.05 * side, 0.018, 0.145, 0.004, 0.004),
            ]
        } else {
            &[
                ring(0.045 * side, 0.02, 0.066, 0.012, 0.022),
                ring(0.066 * side, 0.022, 0.05, 0.009, 0.032),
                ring(0.076 * side, 0.028, 0.012, 0.008, 0.034),
                ring(0.074 * side, 0.034, -0.03, 0.005, 0.016),
            ]
        };
        head = head.tube(&scaled(ear, size, Vec3::ZERO), 7, HEAD, (0.02, 0.16));
    }
    let tail = [
        ring(0.0, 0.03, 0.0, 0.028, 0.028),
        ring(0.0, -0.05, -0.02, 0.024 * bushy, 0.026 * bushy),
        ring(0.0, -0.14, -0.05, 0.023 * bushy, 0.027 * bushy),
        ring(0.0, -0.22, -0.055, 0.017 * bushy, 0.019 * bushy),
        ring(0.0, -0.29, -0.03, 0.006, 0.006),
    ];
    let upper = [
        ring(0.0, -0.01, 0.07, 0.035, 0.055),
        ring(0.0, -0.01, 0.0, 0.037, 0.056),
        ring(0.0, -0.022, -0.09 * leg, 0.028, 0.038),
        ring(0.0, -0.015, -0.2 * leg, 0.022, 0.024),
    ];
    let lower = [
        ring(0.0, 0.0, 0.01, 0.022, 0.024),
        ring(0.0, -0.002, -0.07 * leg, 0.018, 0.019),
        ring(0.0, 0.002, -0.155 * leg, 0.017, 0.018),
        ring(0.0, 0.018, -0.18 * leg, 0.023, 0.018),
        ring(0.0, 0.042, -0.19 * leg, 0.02, 0.01),
    ];
    let thigh = [
        ring(0.0, 0.0, 0.07, 0.036, 0.07),
        ring(0.0, 0.01, 0.0, 0.042, 0.075),
        ring(0.0, 0.025, -0.11 * leg, 0.032, 0.05),
        ring(0.0, 0.0, -0.19 * leg, 0.022, 0.03),
        ring(0.0, -0.055, -0.27 * leg, 0.017, 0.02),
    ];
    let shank = [
        ring(0.0, -0.005, 0.01, 0.016, 0.02),
        ring(0.0, 0.0, -0.05 * leg, 0.016, 0.018),
        ring(0.0, 0.008, -0.105 * leg, 0.017, 0.018),
        ring(0.0, 0.022, -0.13 * leg, 0.022, 0.017),
        ring(0.0, 0.046, -0.14 * leg, 0.019, 0.01),
    ];
    build(
        Parts {
            joints,
            trunk: &trunk,
            collar: Some(&collar),
            head,
            tail: &tail,
            legs: [[&upper, &lower], [&thigh, &shank]],
        },
        size,
        low,
    )
}

fn cat() -> Model {
    let size = 1.0;
    let joints = Joints {
        trunk: Vec3::new(0.0, 0.0, 0.21),
        head: Vec3::new(0.0, 0.2, 0.268),
        tail: Vec3::new(0.0, -0.185, 0.235),
        front: Vec3::new(0.03, 0.11, 0.17),
        hind: Vec3::new(0.034, -0.125, 0.18),
        collar: Vec3::ZERO,
        knee: Vec3::new(0.0, -0.008, -0.082),
        hock: Vec3::new(0.0, -0.032, -0.115),
    };
    let trunk = [
        ring(0.0, -0.198, 0.222, 0.014, 0.018),
        ring(0.0, -0.18, 0.217, 0.036, 0.042),
        ring(0.0, -0.13, 0.21, 0.049, 0.054),
        ring(0.0, -0.05, 0.208, 0.05, 0.054),
        ring(0.0, 0.03, 0.207, 0.05, 0.055),
        ring(0.0, 0.1, 0.21, 0.046, 0.055),
        ring(0.0, 0.145, 0.222, 0.038, 0.048),
        ring(0.0, 0.18, 0.244, 0.032, 0.037),
        ring(0.0, 0.205, 0.264, 0.029, 0.03),
    ];
    let skull = [
        ring(0.0, -0.018, 0.0, 0.022, 0.022),
        ring(0.0, 0.0, 0.008, 0.036, 0.034),
        ring(0.0, 0.026, 0.014, 0.043, 0.038),
        ring(0.0, 0.05, 0.01, 0.038, 0.033),
        ring(0.0, 0.066, 0.002, 0.026, 0.023),
        ring(0.0, 0.08, -0.004, 0.019, 0.015),
        ring(0.0, 0.088, -0.005, 0.009, 0.008),
    ];
    let mut head = Shape::default().tube(&skull, 12, HEAD, (0.0, 1.0)).ball(
        Vec3::new(0.0, 0.0875, 0.0015),
        0.0045,
        PLAIN,
        EAR,
    );
    for side in [-1.0f32, 1.0] {
        let eye = Vec3::new(0.0185 * side, 0.061, 0.0165);
        let ear = [
            ring(0.023 * side, 0.016, 0.036, 0.0185, 0.01),
            ring(0.028 * side, 0.014, 0.056, 0.012, 0.007),
            ring(0.031 * side, 0.013, 0.076, 0.0015, 0.0015),
        ];
        head = head
            .ball(eye, 0.0068, PLAIN, EYE)
            .tube(&ear, 7, HEAD, (0.02, 0.16));
    }
    let tail = [
        ring(0.0, 0.02, -0.005, 0.014, 0.014),
        ring(0.0, -0.05, 0.0, 0.0135, 0.0135),
        ring(0.0, -0.13, 0.02, 0.0125, 0.0125),
        ring(0.0, -0.2, 0.06, 0.0115, 0.0115),
        ring(0.0, -0.245, 0.115, 0.01, 0.01),
        ring(0.0, -0.25, 0.14, 0.004, 0.004),
    ];
    let upper = [
        ring(0.0, 0.0, 0.03, 0.016, 0.026),
        ring(0.0, 0.0, 0.0, 0.0165, 0.025),
        ring(0.0, -0.01, -0.045, 0.0125, 0.016),
        ring(0.0, -0.008, -0.082, 0.0105, 0.0115),
    ];
    let lower = [
        ring(0.0, 0.0, 0.005, 0.0105, 0.0115),
        ring(0.0, 0.0, -0.04, 0.009, 0.0095),
        ring(0.0, 0.002, -0.073, 0.0095, 0.0095),
        ring(0.0, 0.01, -0.081, 0.0125, 0.0085),
        ring(0.0, 0.021, -0.084, 0.0105, 0.005),
    ];
    let thigh = [
        ring(0.0, 0.0, 0.03, 0.016, 0.032),
        ring(0.0, 0.006, 0.0, 0.02, 0.036),
        ring(0.0, 0.014, -0.045, 0.0155, 0.026),
        ring(0.0, 0.0, -0.08, 0.011, 0.016),
        ring(0.0, -0.032, -0.115, 0.009, 0.01),
    ];
    let shank = [
        ring(0.0, -0.002, 0.005, 0.009, 0.01),
        ring(0.0, 0.0, -0.025, 0.0085, 0.0095),
        ring(0.0, 0.006, -0.05, 0.0095, 0.0095),
        ring(0.0, 0.014, -0.058, 0.012, 0.0085),
        ring(0.0, 0.026, -0.061, 0.0105, 0.005),
    ];
    build(
        Parts {
            joints,
            trunk: &trunk,
            collar: None,
            head,
            tail: &tail,
            legs: [[&upper, &lower], [&thigh, &shank]],
        },
        size,
        0.0,
    )
}

struct Parts<'a> {
    joints: Joints,
    trunk: &'a [Ring],
    collar: Option<&'a [Ring]>,
    head: Shape,
    tail: &'a [Ring],
    legs: [[&'a [Ring]; 2]; 2],
}

/// The model of `p`, `size` times as big; its body is `low` nearer the ground first.
fn build(p: Parts, size: f32, low: f32) -> Model {
    let mut trunk = Shape::default().tube(
        &scaled(p.trunk, size, p.joints.trunk),
        14,
        TRUNK,
        (0.0, 1.0),
    );
    if let Some(c) = p.collar {
        trunk = trunk.tube(&scaled(c, size, p.joints.trunk), 12, PLAIN, COLLAR);
    }
    let down = |v: Vec3| (v - Vec3::Z * low) * size;
    let limb = |rings: &[Ring], pivot: Vec3, along| {
        Shape::default()
            .tube(&scaled(rings, size, pivot), 8, LIMB, along)
            .mesh()
    };
    let [[upper, lower], [thigh, shank]] = p.legs;
    Model {
        trunk: trunk.mesh(),
        head: p.head.mesh(),
        tail: Shape::default()
            .tube(&scaled(p.tail, size, Vec3::ZERO), 8, TAIL, (0.0, 1.0))
            .mesh(),
        legs: [
            [
                limb(upper, Vec3::ZERO, (0.0, 0.5)),
                limb(lower, Vec3::ZERO, (0.5, 1.0)),
            ],
            [
                limb(thigh, Vec3::ZERO, (0.0, 0.5)),
                limb(shank, Vec3::ZERO, (0.5, 1.0)),
            ],
        ],
        joints: Joints {
            trunk: down(p.joints.trunk),
            head: down(p.joints.head),
            tail: down(p.joints.tail),
            front: down(p.joints.front),
            hind: down(p.joints.hind),
            collar: (p.joints.collar - p.joints.trunk) * size,
            knee: p.joints.knee * size,
            hock: p.joints.hock * size,
        },
    }
}

pub fn model(kind: Kind) -> Model {
    match kind {
        Kind::Retriever => dog(1.0, false, 1.0, 1.0, 1.08, 0.88),
        Kind::Shepherd => dog(1.06, true, 1.6, 1.0, 1.0, 0.94),
        Kind::Terrier => dog(0.56, true, 0.8, 0.8, 1.2, 0.82),
        Kind::Cat => cat(),
    }
}

/// The picture of coat `coat` (`PICTURE` squared, RGBA).
pub fn coat(coat: usize) -> Vec<u8> {
    let step = crate::ramp;
    let (main, belly, dark) = match coat {
        0 => (rgb(206, 170, 116), rgb(228, 204, 164), rgb(176, 136, 84)),
        1 => (rgb(36, 34, 35), rgb(46, 43, 43), rgb(24, 22, 24)),
        2 => (rgb(84, 54, 38), rgb(98, 66, 48), rgb(62, 38, 26)),
        3 => (rgb(164, 116, 70), rgb(186, 146, 102), rgb(38, 32, 30)),
        4 => (rgb(232, 226, 214), rgb(240, 236, 228), rgb(128, 82, 50)),
        5 => (rgb(160, 104, 60), rgb(200, 158, 116), rgb(104, 64, 38)),
        6 => (rgb(134, 120, 100), rgb(178, 164, 142), rgb(58, 50, 42)),
        7 => (rgb(204, 132, 68), rgb(232, 196, 152), rgb(164, 88, 36)),
        8 => (rgb(32, 30, 32), rgb(38, 36, 38), rgb(22, 20, 22)),
        9 => (rgb(34, 33, 35), rgb(236, 234, 230), rgb(24, 23, 25)),
        _ => (rgb(122, 126, 134), rgb(144, 148, 156), rgb(98, 102, 110)),
    };
    let tabby = matches!(coat, 6 | 7);
    picture(PICTURE, |x, y| {
        let seed = coat as u32;
        let fur = 1.0 + 0.06 * speckle(x, y, 90.0, seed) + 0.05 * speckle(x, y, 24.0, seed + 9);
        let patches = speckle(x, y, 11.0, seed + 3);
        let limb = y >= 0.5 && x < 0.25;
        let tail = y >= 0.5 && (0.25..0.5).contains(&x);
        let (u, v) = if limb || tail {
            ((x * 4.0).fract(), (y * 2.0).fract())
        } else {
            ((x * 2.0).fract(), (y * 2.0).fract())
        };
        if y >= 0.5 && x >= 0.5 {
            return match u {
                u if u < 0.25 => rgb(26, 24, 25),
                u if u < 0.5 && coat >= DOGS => rgb(150, 156, 62),
                u if u < 0.5 => rgb(44, 28, 20),
                u if u < 0.75 => rgb(176, 120, 112),
                _ => [rgb(168, 36, 34), rgb(36, 62, 120), rgb(40, 40, 42)][coat % 3],
            };
        }
        let mut c = belly.lerp(main, step(0.12, 0.42, v));
        if limb {
            c = main.lerp(belly, step(0.5, 0.95, u) * 0.6);
        }
        match coat {
            0..=2 | 5 => c = c.lerp(dark, step(0.7, 1.0, v) * 0.5),
            3 => {
                let saddle = if limb {
                    0.0
                } else if tail {
                    step(0.3, 0.6, v)
                } else if y < 0.5 && x >= 0.5 {
                    step(0.55, 0.72, u).max(step(0.7, 0.85, v) * 0.5)
                } else {
                    step(0.42, 0.58, v + 0.06 * patches) * (1.0 - step(0.86, 0.97, u))
                };
                c = c.lerp(dark, saddle);
            }
            4 => {
                let head = x >= 0.5 && y < 0.5;
                let spot = if head {
                    step(0.35, 0.5, v) * (1.0 - step(0.5, 0.62, u))
                } else if limb {
                    0.0
                } else {
                    step(0.3, 0.42, patches) * step(0.35, 0.5, v)
                };
                c = c.lerp(dark, spot);
            }
            9 => {
                let white = if limb {
                    step(0.62, 0.7, u)
                } else if tail {
                    0.0
                } else {
                    let head = if x >= 0.5 {
                        step(0.5, 0.75, u) * 0.12
                    } else {
                        0.0
                    };
                    1.0 - step(0.3, 0.38, v - head + 0.05 * patches)
                };
                c = main.lerp(belly, white);
            }
            _ => {}
        }
        if tabby {
            let wave = 0.9 * speckle(x, y, 9.0, seed + 5);
            let line = if limb || tail {
                (u * 46.0 + wave).sin()
            } else {
                (u * 62.0 + wave * 2.0 + v * 2.0).sin()
            };
            let strong = if limb || tail { 1.0 } else { step(0.2, 0.5, v) };
            c = c.lerp(dark, step(0.15, 0.75, line) * 0.75 * strong);
        }
        c * fur
    })
}
