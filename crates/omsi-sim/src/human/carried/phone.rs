//! The phone somebody looks at or talks into, in the right hand of the *Natural* pose
//! (`Pose::phone`).

use super::super::{HAND, Hold, Pose as Body, smoothstep};
use super::mesh::Shape;
use super::{HumanType, SLOTS, hold, mix};
use glam::{Affine3A, Mat4, Vec2, Vec3};
use omsi_geometry::MeshData;
use std::f32::consts::PI;

/// Half the phone's width, length and thickness (m).
const HALF: Vec3 = Vec3::new(0.036, 0.075, 0.0045);
/// The corners' radius, the rounding of the edges and the rim around the display (m).
const CORNER: f32 = 0.0105;
const EDGE: f32 = 0.0016;
const RIM: f32 = 0.0026;
/// How far its top leans from the thumb's side to the fingertips (radians), looked at and at
/// the ear, and how far its middle is up from the hand's (m).
const LEANS: [f32; 2] = [0.28, 0.96];
const UP: f32 = 0.02;

/// The cases' colours (linear): mostly black and grey, some with a colour of their own.
pub const CASES: [[f32; 3]; 10] = [
    [0.012, 0.012, 0.014],
    [0.016, 0.016, 0.02],
    [0.05, 0.052, 0.058],
    [0.3, 0.31, 0.33],
    [0.62, 0.61, 0.58],
    [0.02, 0.035, 0.09],
    [0.3, 0.015, 0.02],
    [0.45, 0.2, 0.22],
    [0.05, 0.16, 0.15],
    [0.2, 0.13, 0.32],
];

/// Which of `CASES` person `id` has, and which of `screens` pictures is on it.
pub fn look(id: u32, screens: usize) -> (usize, usize) {
    (
        (mix(id, 4111) % CASES.len() as u64) as usize,
        (mix(id, 4127) % screens.max(1) as u64) as usize,
    )
}

/// A phone out: where it is in the person's model frame, and whether it is at the ear (its
/// display off).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Out {
    pub at: Mat4,
    pub calls: bool,
    /// The fingers round it, and how far they are closed (0 … 1).
    pub grip: (Hold, f32),
}

impl Out {
    /// See `carried::Pose::fall`.
    pub fn fall(&mut self, stood: &[Affine3A; SLOTS], bones: &[Affine3A; SLOTS]) {
        self.at = super::moved(stood, bones, HAND[1]) * self.at;
    }
}

/// The phone in the hand of `body`: None while no phone is out.
pub fn place(ty: &HumanType, body: &Body, bones: &[Affine3A; SLOTS]) -> Option<Out> {
    let [looks, calls] = body.phone();
    if looks.max(calls) < 0.3 {
        return None;
    }
    let lean = LEANS[0] + (LEANS[1] - LEANS[0]) * calls / (looks + calls);
    let grip = ty.rig.hands[1].slab(2.0 * HALF.x / lean.cos(), 2.0 * HALF.z, None);
    Some(Out {
        at: in_hand(ty, bones, &grip, lean, UP)?,
        calls: calls > looks,
        grip: (grip, smoothstep(0.1, 0.7, looks.max(calls))),
    })
}

/// Where something flat lies in the right hand that holds it as `grip`: z away from the hand,
/// y from the thumb's side, leaning by `lean` (radians) to the fingertips; its middle `up`
/// along that (m).
pub(super) fn in_hand(
    ty: &HumanType,
    bones: &[Affine3A; SLOTS],
    grip: &Hold,
    lean: f32,
    up: f32,
) -> Option<Mat4> {
    let [fingers, palm, thumb] = ty.rig.hands[1].axes(bones, 1);
    let across = fingers * grip.along.x + palm * grip.along.y;
    let z = palm * grip.along.x - fingers * grip.along.y;
    let y = thumb * lean.cos() + across * lean.sin();
    let at = hold::wrist_at(&ty.rig, bones, 1) + grip.reach(fingers, palm) + y * up;
    let at = Mat4::from_cols(
        y.cross(z).extend(0.0),
        y.extend(0.0),
        z.extend(0.0),
        at.extend(1.0),
    );
    at.is_finite().then_some(at)
}

/// The outline of a rectangle of half sizes `half` with round corners, anticlockwise: its
/// points and the ways out from them.
fn outline(half: Vec2, r: f32) -> Vec<(Vec2, Vec2)> {
    const STEPS: usize = 4;
    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
    let mut out = Vec::with_capacity(4 * (STEPS + 1));
    for (k, (x, y)) in corners.into_iter().enumerate() {
        let c = Vec2::new(x, y) * (half - Vec2::splat(r));
        for i in 0..=STEPS {
            let a = PI * 0.5 * (k as f32 + i as f32 / STEPS as f32);
            let n = Vec2::new(a.cos(), a.sin());
            out.push((c + n * r, n));
        }
    }
    out
}

/// A slab of an outline: `rings` from one edge to the other, each how far it is drawn in,
/// its height, and how much its normal leans up (-1 … 1).
fn skin(s: &mut Shape, slot: usize, c: Vec3, half: Vec2, r: f32, rings: &[(f32, f32, f32)]) {
    let n = outline(half, r).len() as u32;
    let mut last: Option<u32> = None;
    for &(inset, z, lean) in rings {
        let mut first = None;
        for (p, out) in outline(half - Vec2::splat(inset), (r - inset).max(1e-4)) {
            let side = (1.0 - lean * lean).max(0.0).sqrt();
            let normal = (out * side).extend(lean);
            let id = s.vertex(c + p.extend(z), normal);
            first.get_or_insert(id);
        }
        let first = first.unwrap_or(0);
        if let Some(last) = last {
            for k in 0..n {
                let j = (k + 1) % n;
                s.tri(slot, last + k, last + j, first + j);
                s.tri(slot, last + k, first + j, first + k);
            }
        }
        last = Some(first);
    }
}

/// A flat face of an outline, looking up (`up` 1) or down (-1). The first of its vertices.
fn face(s: &mut Shape, slot: usize, c: Vec3, half: Vec2, r: f32, up: f32) -> u32 {
    let ring = outline(half, r);
    let n = ring.len() as u32;
    let mid = s.vertex(c, Vec3::Z * up);
    for (p, _) in ring {
        s.vertex(c + p.extend(0.0), Vec3::Z * up);
    }
    for k in 0..n {
        let (a, b) = (mid + 1 + k, mid + 1 + (k + 1) % n);
        match up > 0.0 {
            true => s.tri(slot, mid, a, b),
            false => s.tri(slot, mid, b, a),
        }
    }
    mid
}

/// The phone, its length along y, the display up (material slots: 0 the case, 1 the black
/// glass around the display and over the cameras, 2 the display, its picture upright).
pub fn mesh() -> MeshData {
    let mut s = Shape::default();
    let (half, h) = (Vec2::new(HALF.x, HALF.y), HALF.z);
    let e = EDGE;
    // the case, its edges rounded, and its back
    let rings = [
        (e, -h, -1.0),
        (e * 0.3, -h + e * 0.3, -0.7),
        (0.0, -h + e, 0.0),
        (0.0, h - e, 0.0),
        (e * 0.3, h - e * 0.3, 0.7),
        (e, h, 1.0),
    ];
    skin(&mut s, 0, Vec3::ZERO, half, CORNER, &rings);
    face(
        &mut s,
        0,
        Vec3::Z * -h,
        half - Vec2::splat(e),
        CORNER - e,
        -1.0,
    );
    // the front: a black rim, and the display in it
    skin(
        &mut s,
        1,
        Vec3::ZERO,
        half,
        CORNER,
        &[(e, h, 1.0), (RIM, h, 1.0)],
    );
    let shown = half - Vec2::splat(RIM);
    let first = face(&mut s, 2, Vec3::Z * h, shown, CORNER - RIM, 1.0);
    let last = first + outline(shown, CORNER - RIM).len() as u32;
    // the cameras on the back, in the corner beside the index finger
    let at = Vec3::new(-0.0175, 0.0535, -h);
    let island = Vec2::new(0.0125, 0.0155);
    let raised = [(0.0, -0.0016, -0.3), (0.0, 0.0, 0.0)];
    skin(&mut s, 0, at, island, 0.005, &raised);
    face(&mut s, 1, at - Vec3::Z * 0.0016, island, 0.005, -1.0);
    for y in [-0.007, 0.007] {
        let lens = at + Vec3::new(0.0, y, -0.0016);
        let ring = Vec2::splat(0.0052);
        let edge = [
            (0.0014, -0.0012, -1.0),
            (0.0, -0.0012, -0.7),
            (0.0, 0.0, 0.0),
        ];
        skin(&mut s, 0, lens, ring, 0.0051, &edge);
        face(
            &mut s,
            1,
            lens - Vec3::Z * 0.0012,
            ring - Vec2::splat(0.0014),
            0.0037,
            -1.0,
        );
    }
    let mut mesh = s.finish();
    for k in first as usize..=last as usize {
        let p = mesh.positions[k];
        mesh.uvs[k] = Vec2::new(p.x / shown.x * 0.5 + 0.5, 0.5 - p.y / shown.y * 0.5);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle faces the way its normals say, or half the phone would be see-through.
    #[test]
    fn the_phone_is_closed_and_light() {
        let m = mesh();
        let tris = m.indices.len() / 3;
        assert!(tris < 700, "{tris} triangles");
        assert_eq!(m.ranges.len(), 3);
        for t in m.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
            let n = (b - a).cross(c - a);
            let said = t.iter().map(|&i| m.normals[i as usize]).sum::<Vec3>();
            assert!(n.dot(said) > -1e-9, "{a} {b} {c}");
        }
        for (p, n) in m.positions.iter().zip(&m.normals) {
            assert!((n.length() - 1.0).abs() < 1e-3, "{n}");
            assert!(p.x.abs() <= HALF.x + 1e-5 && p.y.abs() <= HALF.y + 1e-5);
        }
    }

    #[test]
    fn the_picture_fills_the_display_upright() {
        let m = mesh();
        let (first, count, _) = m.ranges[2];
        let ids = &m.indices[first as usize..(first + count) as usize];
        let top = ids
            .iter()
            .map(|&i| i as usize)
            .max_by(|a, b| m.positions[*a].y.total_cmp(&m.positions[*b].y));
        assert!(m.uvs[top.unwrap()].y.abs() < 1e-4);
        let right = ids
            .iter()
            .map(|&i| i as usize)
            .max_by(|a, b| m.positions[*a].x.total_cmp(&m.positions[*b].x));
        assert!((m.uvs[right.unwrap()].x - 1.0).abs() < 1e-4);
    }
}
