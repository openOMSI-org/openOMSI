//! The sleeve of the driver's own view, from the cuff over the elbow to the shoulder.

use glam::{Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_texture::Image;
use std::f32::consts::TAU;
use std::sync::LazyLock;

const RINGS: usize = 44;
const AROUND: usize = 24;
/// How long the cuff is, and the piece of sleeve the picture shows once (m).
const CUFF: f32 = 0.055;
const LENGTH: f32 = 0.64;
/// How far behind the wrist joint the cuff ends (m).
const FROM_WRIST: f32 = 0.022;
/// The forearm's length (m).
pub(in crate::driver) const FORE: f32 = 0.27;
const TEXTURE: (u32, u32) = (256, 512);

/// The arm a sleeve is on; `thumb` is the way the wrist's thumb side points.
pub(super) struct Arm {
    pub wrist: Vec3,
    pub elbow: Vec3,
    pub shoulder: Vec3,
    pub thumb: Vec3,
}

/// The middle of the arm `s` metres from the cuff's edge, the elbow rounded.
fn middle(arm: &Arm, s: f32) -> Vec3 {
    let fore = arm.elbow - arm.wrist;
    let long = fore.length().max(0.12);
    let (down, up) = (
        fore / long,
        (arm.shoulder - arm.elbow).normalize_or(Vec3::Z),
    );
    let bend = 0.06f32.min(long * 0.4);
    let at = s + FROM_WRIST - long;
    if at <= -bend {
        arm.wrist + down * (s + FROM_WRIST)
    } else if at >= bend {
        arm.elbow + up * at
    } else {
        let t = (at + bend) / (2.0 * bend);
        let (a, c) = (arm.elbow - down * bend, arm.elbow + up * bend);
        a.lerp(arm.elbow, t).lerp(arm.elbow.lerp(c, t), t)
    }
}

/// Half the sleeve's width and height `s` metres from its edge.
fn half(s: f32, long: f32) -> Vec2 {
    let ease = |a: f32, b: f32| {
        let t = ((s - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let cuff = Vec2::new(0.0385, 0.0335);
    let fore = Vec2::new(0.044, 0.042);
    let upper = Vec2::new(0.052, 0.054);
    let plain = cuff + (fore - cuff) * ease(CUFF, 0.2) + (upper - fore) * ease(long - 0.1, long);
    // (the band is stiffer and stands a little off the cloth gathered into it)
    plain * (1.0 + 0.05 * (1.0 - ease(CUFF - 0.002, CUFF + 0.004)))
}

fn folds(s: f32, round: f32, long: f32) -> f32 {
    let from_cuff = ((s - CUFF) / 0.05).clamp(0.0, 1.0);
    let near_cuff = (1.0 - (s - CUFF) / 0.09).clamp(0.0, 1.0);
    let elbow = (1.0 - ((s + FROM_WRIST - long) / 0.13).abs()).clamp(0.0, 1.0);
    let slack = 0.0008 + 0.0014 * near_cuff + 0.0034 * elbow;
    let a = (s * 150.0 + 1.6 * (round + 0.5).sin() + 0.7 * (3.0 * round).sin()).sin();
    let b = (s * 92.0 - 2.1 * (round - 1.1).sin() + 1.3).sin();
    from_cuff * slack * (0.65 * a + 0.55 * b)
}

/// Where each ring is: closer together at the cuff's edges and round the elbow.
fn ring_at(k: usize) -> f32 {
    const CLOSE: [f32; 9] = [0.03, 0.0, 0.0012, 0.004, 0.028, 0.05, 0.0545, 0.0565, 0.062];
    match CLOSE.get(k) {
        Some(s) => *s,
        None => {
            let t = (k + 1 - CLOSE.len()) as f32 / (RINGS - CLOSE.len()) as f32;
            0.062 + t * (LENGTH - 0.062)
        }
    }
}

/// The sleeve's shape, without its places.
pub(super) fn mesh() -> MeshData {
    let mut m = MeshData::default();
    for k in 0..RINGS {
        for a in 0..=AROUND {
            m.uvs
                .push(Vec2::new(a as f32 / AROUND as f32, ring_at(k) / LENGTH));
        }
    }
    let row = AROUND as u32 + 1;
    for k in 0..RINGS as u32 - 1 {
        for a in 0..AROUND as u32 {
            let i = k * row + a;
            m.indices
                .extend([i, i + 1, i + row, i + 1, i + row + 1, i + row]);
        }
    }
    m.positions = vec![Vec3::ZERO; m.uvs.len()];
    m.normals = vec![Vec3::Z; m.uvs.len()];
    m.ranges = vec![(0, m.indices.len() as u32, 0)];
    m
}

pub(super) fn uvs() -> &'static [Vec2] {
    static UVS: LazyLock<Vec<Vec2>> = LazyLock::new(|| mesh().uvs);
    &UVS
}

/// A vertex of the sleeve round the arm's middle: how far out to the thumb's side and up, and
/// its normal there and along the arm.
struct Rib {
    out: Vec2,
    normal: Vec3,
}

/// Every vertex, worked out once: the forearm is always as long.
fn ribs() -> &'static [Rib] {
    static RIBS: LazyLock<Vec<Rib>> = LazyLock::new(|| {
        let mut ribs = Vec::with_capacity(RINGS * (AROUND + 1));
        for k in 0..RINGS {
            let s = ring_at(k);
            // (the first ring is the lining, seen inside the opening; the second its edge)
            let inside = [0.86, 0.93].get(k).copied().unwrap_or(1.0);
            for a in 0..=AROUND {
                let round = a as f32 / AROUND as f32 * TAU;
                let shape = |s: f32| half(s, FORE) * inside + folds(s, round, FORE);
                let r = shape(s);
                let way = Vec2::from_angle(round);
                // (its slope along the arm and round it, from the shape itself)
                let ds = (shape(s + 0.002).x - shape(s - 0.002).x) / 0.004;
                let da = (folds(s, round + 0.05, FORE) - folds(s, round - 0.05, FORE)) / 0.1 / r.x;
                let n = (way - way.perp() * da).extend(-ds.clamp(-1.5, 1.5));
                ribs.push(Rib {
                    out: way * r,
                    normal: if k == 0 {
                        -way.extend(0.0)
                    } else {
                        n.normalize_or(way.extend(0.0))
                    },
                });
            }
        }
        ribs
    });
    &RIBS
}

/// The sleeve on `arm`.
pub(super) fn drape(arm: &Arm, pos: &mut Vec<Vec3>, nrm: &mut Vec<Vec3>) {
    pos.clear();
    nrm.clear();
    let mut wide = arm.thumb;
    for (k, ring) in ribs().chunks_exact(AROUND + 1).enumerate() {
        let s = ring_at(k);
        let c = middle(arm, s);
        let along = (middle(arm, s + 0.004) - middle(arm, s - 0.004)).normalize_or(Vec3::Y);
        wide = (wide - along * along.dot(wide)).normalize_or(along.any_orthonormal_vector());
        let high = along.cross(wide);
        for r in ring {
            pos.push(c + wide * r.out.x + high * r.out.y);
            nrm.push(wide * r.normal.x + high * r.normal.y + along * r.normal.z);
        }
    }
}

/// The cloth in `colour` (sRGB, 0..1): its weave, the cuff's seams, a button and the shade
/// inside the opening.
pub(super) fn cloth(colour: Vec3) -> Image {
    let (w, h) = TEXTURE;
    let mut seed = 0x9e37_79b9u32;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let s = (y as f32 + 0.5) / h as f32 * LENGTH;
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let grain = (seed >> 24) as f32 / 255.0 - 0.5;
            let weave = if (x + y) % 2 == 0 { 0.025 } else { -0.025 };
            let mut light = 1.0 + 0.07 * grain + weave;
            light *= 1.0 + 70.0 * folds(s, u * TAU, FORE);
            let line = |at: f32, wide: f32| (1.0 - ((s - at) / wide).abs()).clamp(0.0, 1.0);
            light *= 1.0 - 0.45 * line(CUFF + 0.001, 0.003);
            let stitch = if (x / 3) % 2 == 0 { 0.22 } else { -0.1 };
            light *= 1.0 + stitch * (line(0.006, 0.0014) + line(CUFF - 0.006, 0.0014)).min(1.0);
            light *= 1.0 - 0.3 * (1.0 - ((u - 0.62) * w as f32 / 1.5).abs()).clamp(0.0, 1.0);
            let button = Vec2::new((u - 0.56) * 0.22, s - CUFF * 0.5).length();
            let mut c = colour * light;
            if button < 0.0058 {
                let hole = (Vec2::new(((u - 0.56) * 0.22).abs(), (s - CUFF * 0.5).abs())
                    - Vec2::splat(0.0014))
                .length();
                let edge = ((button - 0.0042) / 0.0012).clamp(0.0, 1.0);
                let shade = if hole < 0.0009 {
                    0.45
                } else {
                    1.0 - 0.3 * edge
                };
                c = (colour * 0.55 + Vec3::splat(0.3)) * shade;
            }
            rgba.extend(c.to_array().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
            rgba.push(255);
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
        has_alpha: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bent_sleeve_has_no_holes_and_faces_outwards() {
        let arm = Arm {
            wrist: Vec3::new(-0.2, 0.5, 1.0),
            elbow: Vec3::new(-0.3, 0.25, 0.95),
            shoulder: Vec3::new(-0.18, 0.05, 1.2),
            thumb: Vec3::X,
        };
        let (m, mut pos, mut nrm) = (mesh(), Vec::new(), Vec::new());
        drape(&arm, &mut pos, &mut nrm);
        assert_eq!(pos.len(), m.uvs.len());
        assert!(pos.iter().chain(&nrm).all(|v| v.is_finite()));
        for k in 2..RINGS {
            let ring = &pos[k * (AROUND + 1)..(k + 1) * (AROUND + 1)];
            let c = middle(&arm, ring_at(k));
            assert!(ring[0].distance(ring[AROUND]) < 1e-4, "ring {k} is closed");
            for (p, n) in ring.iter().zip(&nrm[k * (AROUND + 1)..]) {
                assert!((0.02..0.08).contains(&p.distance(c)), "ring {k}");
                assert!(n.dot(*p - c) > 0.0, "ring {k}");
            }
        }
    }
}
