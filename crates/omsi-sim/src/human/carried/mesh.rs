//! Pieces made from a few tubes, boxes and rings, when no model of them is found.

use super::*;
use glam::{Quat, Vec2};
use omsi_geometry::MeshData;

/// The colours of bags and fabrics, then the dark trims, the metal and the tyres, of the
/// slots below.
pub const COLOURS: [[f32; 3]; 8] = [
    [0.07, 0.07, 0.08],
    [0.30, 0.17, 0.09],
    [0.52, 0.11, 0.11],
    [0.11, 0.17, 0.34],
    [0.68, 0.60, 0.46],
    [0.19, 0.31, 0.21],
    [0.42, 0.43, 0.46],
    [0.78, 0.76, 0.70],
];
pub const TRIMS: [[f32; 3]; 3] = [[0.05, 0.05, 0.06], [0.6, 0.61, 0.64], [0.025, 0.025, 0.025]];

/// Generated geometry: tubes, boxes and rings, in up to four material slots (0 the piece's
/// colour, 1 dark trims, 2 metal, 3 tyres).
#[derive(Default)]
pub(super) struct Shape {
    pos: Vec<Vec3>,
    nrm: Vec<Vec3>,
    idx: [Vec<u32>; 4],
}

const MAIN: usize = 0;
const DARK: usize = 1;
const METAL: usize = 2;
const TYRE: usize = 3;

impl Shape {
    pub(super) fn vertex(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.pos.push(p);
        self.nrm.push(n);
        (self.pos.len() - 1) as u32
    }

    pub(super) fn tri(&mut self, slot: usize, a: u32, b: u32, c: u32) {
        self.idx[slot].extend([a, b, c]);
    }

    /// A box of half sizes `half` about `c`, turned by `rot`.
    pub(super) fn cuboid(&mut self, slot: usize, c: Vec3, half: Vec3, rot: Quat) {
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = sign;
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let corner = |a: f32, b: f32| {
                    let mut q = n * half;
                    q[u] = a * half[u];
                    q[v] = b * half[v];
                    c + rot * q
                };
                let nn = rot * n;
                // (seen from outside, the corners go the same way round on every side)
                let k = [(-1.0, -sign), (1.0, -sign), (1.0, sign), (-1.0, sign)]
                    .map(|(a, b)| self.vertex(corner(a, b), nn));
                self.tri(slot, k[0], k[1], k[2]);
                self.tri(slot, k[0], k[2], k[3]);
            }
        }
    }

    /// A round tube of radius `r` from `a` to `b` (open ends: too thin to see into).
    pub(super) fn tube(&mut self, slot: usize, a: Vec3, b: Vec3, r: f32) {
        const SIDES: usize = 6;
        let axis = (b - a).normalize_or(Vec3::Z);
        let (u, v) = axis.any_orthonormal_pair();
        let base = self.pos.len() as u32;
        for k in 0..SIDES {
            let t = k as f32 / SIDES as f32 * 2.0 * PI;
            let n = u * t.cos() + v * t.sin();
            self.vertex(a + n * r, n);
            self.vertex(b + n * r, n);
        }
        for k in 0..SIDES as u32 {
            let j = (k + 1) % SIDES as u32;
            self.tri(slot, base + 2 * k, base + 2 * j, base + 2 * j + 1);
            self.tri(slot, base + 2 * k, base + 2 * j + 1, base + 2 * k + 1);
        }
    }

    /// A ring (a wheel's tyre, a push rim) about `axis` through `c`.
    fn ring(&mut self, slot: usize, c: Vec3, axis: Vec3, big: f32, small: f32, seg: usize) {
        const SIDES: usize = 5;
        let axis = axis.normalize_or(Vec3::X);
        let (u, v) = axis.any_orthonormal_pair();
        let base = self.pos.len() as u32;
        for i in 0..seg {
            let a = i as f32 / seg as f32 * 2.0 * PI;
            let out = u * a.cos() + v * a.sin();
            for k in 0..SIDES {
                let b = k as f32 / SIDES as f32 * 2.0 * PI;
                let n = out * b.cos() + axis * b.sin();
                self.vertex(c + out * big + n * small, n);
            }
        }
        let at = |i: usize, k: usize| base + ((i % seg) * SIDES + k % SIDES) as u32;
        for i in 0..seg {
            for k in 0..SIDES {
                let (a, b, c2, d) = (at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1));
                self.tri(slot, a, b, c2);
                self.tri(slot, a, c2, d);
            }
        }
    }

    /// The spokes of a wheel: `n` tubes from its hub to its rim.
    fn spokes(&mut self, c: Vec3, axis: Vec3, r: f32, n: usize) {
        let (u, v) = axis.normalize_or(Vec3::X).any_orthonormal_pair();
        for k in 0..n {
            let a = k as f32 / n as f32 * PI;
            let d = u * a.cos() + v * a.sin();
            self.tube(METAL, c - d * r, c + d * r, 0.004);
        }
    }

    /// A curved sheet (a pram's hood): the arc of radius `r` about the x axis through `c`
    /// from angle `a0` to `a1` (0 forward, π/2 up), `half` wide.
    fn hood(&mut self, slot: usize, c: Vec3, r: f32, half: f32, a0: f32, a1: f32) {
        const SEG: usize = 8;
        let base = self.pos.len() as u32;
        for i in 0..=SEG {
            let a = a0 + (a1 - a0) * i as f32 / SEG as f32;
            let n = Vec3::new(0.0, a.cos(), a.sin());
            self.vertex(c + n * r - Vec3::X * half, n);
            self.vertex(c + n * r + Vec3::X * half, n);
        }
        for i in 0..SEG as u32 {
            let k = base + 2 * i;
            self.tri(slot, k, k + 2, k + 3);
            self.tri(slot, k, k + 3, k + 1);
        }
    }

    /// All of it higher by `dz` (m).
    pub(super) fn lift(&mut self, dz: f32) {
        self.pos.iter_mut().for_each(|p| p.z += dz);
    }

    /// Another shape, moved and turned by `by`.
    pub(super) fn add(&mut self, other: Shape, by: &Affine3A) {
        let base = self.pos.len() as u32;
        self.pos
            .extend(other.pos.iter().map(|p| by.transform_point3(*p)));
        self.nrm
            .extend(other.nrm.iter().map(|n| by.transform_vector3(*n)));
        for (list, more) in self.idx.iter_mut().zip(other.idx) {
            list.extend(more.iter().map(|i| i + base));
        }
    }

    pub(super) fn finish(self) -> MeshData {
        let mut ranges = Vec::new();
        let mut indices = Vec::new();
        for (slot, list) in self.idx.iter().enumerate() {
            if !list.is_empty() {
                ranges.push((indices.len() as u32, list.len() as u32, slot as u32));
                indices.extend(list);
            }
        }
        MeshData {
            uvs: vec![Vec2::ZERO; self.pos.len()],
            positions: self.pos,
            normals: self.nrm,
            ranges,
            indices,
            one_sided: false,
        }
    }
}

/// Mirrored on x: the same for the left (x < 0) and the right.
fn both(f: &mut impl FnMut(f32)) {
    f(-1.0);
    f(1.0);
}

/// The mesh of a piece, in its own frame (x right, y forward, z up; see `pose` for where
/// its origin is).
pub fn build(piece: Piece) -> MeshData {
    let mut s = Shape::default();
    let q0 = Quat::IDENTITY;
    let v = Vec3::new;
    match piece {
        // (hanging from the grip, the origin; long side along the way walked)
        Piece::Handbag => {
            s.cuboid(MAIN, v(0.0, 0.0, -0.27), v(0.06, 0.15, 0.11), q0);
            s.cuboid(DARK, v(0.0, 0.0, -0.165), v(0.063, 0.152, 0.012), q0);
            s.cuboid(METAL, v(0.064, 0.0, -0.2), v(0.004, 0.022, 0.014), q0);
            both(&mut |x| s.tube(DARK, v(0.0, 0.09 * x, -0.16), v(0.0, 0.025 * x, 0.0), 0.008));
            s.tube(DARK, v(0.0, -0.025, 0.0), v(0.0, 0.025, 0.0), 0.008);
        }
        Piece::ShoppingBag => {
            s.cuboid(MAIN, v(0.0, 0.0, -0.33), v(0.08, 0.19, 0.2), q0);
            s.cuboid(DARK, v(0.0, 0.0, -0.33), v(0.082, 0.1, 0.08), q0);
            both(&mut |x| s.tube(DARK, v(0.0, 0.1 * x, -0.13), v(0.0, 0.02 * x, 0.0), 0.006));
        }
        Piece::Briefcase => {
            s.cuboid(MAIN, v(0.0, 0.0, -0.21), v(0.05, 0.21, 0.15), q0);
            both(&mut |x| s.cuboid(METAL, v(0.0, 0.12 * x, -0.055), v(0.052, 0.015, 0.008), q0));
            both(&mut |x| {
                s.tube(
                    DARK,
                    v(0.0, 0.06 * x, -0.06),
                    v(0.0, 0.05 * x, -0.005),
                    0.009,
                )
            });
            s.tube(DARK, v(0.0, -0.05, -0.005), v(0.0, 0.05, -0.005), 0.011);
        }
        // (the origin on the back between the shoulder blades, the body in front: +y)
        Piece::Backpack => {
            s.cuboid(MAIN, v(0.0, -0.09, -0.08), v(0.15, 0.085, 0.22), q0);
            s.cuboid(MAIN, v(0.0, -0.065, 0.14), v(0.145, 0.06, 0.02), q0);
            s.cuboid(DARK, v(0.0, -0.19, -0.16), v(0.11, 0.025, 0.1), q0);
            s.tube(DARK, v(-0.04, -0.06, 0.17), v(0.04, -0.06, 0.17), 0.008);
            both(&mut |x| {
                s.cuboid(DARK, v(0.08 * x, 0.0, 0.15), v(0.025, 0.04, 0.008), q0);
                s.cuboid(DARK, v(0.09 * x, -0.005, -0.12), v(0.02, 0.008, 0.1), q0);
            });
        }
        // (on its wheels at the origin, the handle up z to `SUITCASE`, the case behind it: -y)
        Piece::Suitcase => {
            s.cuboid(MAIN, v(0.0, -0.13, 0.32), v(0.2, 0.115, 0.27), q0);
            s.cuboid(DARK, v(0.0, -0.13, 0.32), v(0.203, 0.118, 0.012), q0);
            s.cuboid(DARK, v(0.0, -0.13, 0.6), v(0.06, 0.02, 0.012), q0);
            both(&mut |x| {
                s.tube(
                    METAL,
                    v(0.11 * x, -0.015, 0.58),
                    v(0.11 * x, -0.015, SUITCASE),
                    0.008,
                );
                s.ring(TYRE, v(0.17 * x, -0.03, 0.035), Vec3::X, 0.025, 0.012, 10);
            });
            s.tube(
                DARK,
                v(-0.12, -0.015, SUITCASE),
                v(0.12, -0.015, SUITCASE),
                0.014,
            );
        }
        // (the grip at the origin, the shaft down -z, the crook forward)
        Piece::Cane => {
            s.tube(DARK, v(0.0, 0.0, 0.0), v(0.0, 0.0, -CANE + 0.03), 0.011);
            s.tube(DARK, v(0.0, -0.03, 0.01), v(0.0, 0.1, 0.01), 0.013);
            s.tube(TYRE, v(0.0, 0.0, -CANE + 0.03), v(0.0, 0.0, -CANE), 0.016);
        }
        // (the floor under the middle of the grips at the origin, the frame in front)
        Piece::Rollator => {
            let (h, x0) = (ROLLATOR_GRIP, ROLLATOR_HALF);
            both(&mut |x| {
                s.tube(DARK, v(x0 * x, -0.06, h), v(x0 * x, 0.07, h), 0.017);
                s.tube(METAL, v(x0 * x, 0.0, h), v(0.26 * x, -0.06, 0.1), 0.012);
                s.tube(
                    METAL,
                    v(x0 * x, 0.03, h - 0.06),
                    v(0.25 * x, 0.52, 0.1),
                    0.012,
                );
                s.ring(TYRE, v(0.27 * x, -0.06, 0.095), Vec3::X, 0.075, 0.02, 14);
                s.ring(TYRE, v(0.26 * x, 0.52, 0.095), Vec3::X, 0.075, 0.02, 14);
                s.tube(DARK, v(x0 * x, 0.06, h), v(x0 * x, 0.1, h - 0.1), 0.005);
            });
            s.tube(METAL, v(-0.24, 0.24, 0.52), v(0.24, 0.24, 0.52), 0.01);
            s.cuboid(MAIN, v(0.0, 0.24, 0.56), v(0.2, 0.12, 0.012), q0);
            s.cuboid(DARK, v(0.0, 0.3, 0.42), v(0.17, 0.09, 0.07), q0);
        }
        // (the floor under the middle of the push bar at the origin, the pram in front)
        Piece::Pram => {
            let h = PRAM_BAR;
            s.tube(DARK, v(-PRAM_HALF, 0.0, h), v(PRAM_HALF, 0.0, h), 0.02);
            both(&mut |x| {
                s.tube(METAL, v(0.23 * x, 0.0, h), v(0.25 * x, 0.18, 0.14), 0.012);
                s.tube(
                    METAL,
                    v(0.23 * x, 0.06, h - 0.2),
                    v(0.22 * x, 0.7, 0.11),
                    0.012,
                );
                s.tube(METAL, v(0.24 * x, 0.15, 0.3), v(0.22 * x, 0.6, 0.3), 0.009);
                s.ring(TYRE, v(0.27 * x, 0.18, 0.14), Vec3::X, 0.12, 0.025, 16);
                s.ring(TYRE, v(0.24 * x, 0.7, 0.11), Vec3::X, 0.09, 0.022, 14);
                s.spokes(v(0.27 * x, 0.18, 0.14), Vec3::X, 0.12, 3);
            });
            s.cuboid(MAIN, v(0.0, 0.45, 0.62), v(0.21, 0.27, 0.12), q0);
            s.cuboid(DARK, v(0.0, 0.45, 0.745), v(0.212, 0.272, 0.01), q0);
            s.hood(MAIN, v(0.0, 0.3, 0.74), 0.18, 0.215, PI * 0.5, PI);
            s.cuboid(DARK, v(0.0, 0.42, 0.28), v(0.18, 0.2, 0.05), q0);
        }
        // (the floor under the middle of the seat at the origin, facing +y)
        Piece::Wheelchair => {
            let seat = WHEELCHAIR_SEAT;
            s.cuboid(MAIN, v(0.0, 0.02, seat - 0.03), v(0.22, 0.21, 0.03), q0);
            s.cuboid(
                MAIN,
                v(0.0, -0.22, seat + 0.22),
                v(0.22, 0.015, 0.2),
                Quat::from_rotation_x(-0.08),
            );
            s.cuboid(
                DARK,
                v(0.0, FOOTREST_Y, FOOTREST_Z - 0.01),
                v(0.17, 0.08, 0.01),
                q0,
            );
            s.tube(
                METAL,
                v(-0.31, WHEEL_Y, WHEEL_Z),
                v(0.31, WHEEL_Y, WHEEL_Z),
                0.012,
            );
            both(&mut |x| {
                s.tube(
                    METAL,
                    v(0.23 * x, -0.22, seat - 0.04),
                    v(0.23 * x, -0.25, seat + 0.45),
                    0.012,
                );
                s.tube(
                    METAL,
                    v(0.23 * x, -0.25, seat + 0.45),
                    v(0.23 * x, -0.35, seat + 0.45),
                    0.012,
                );
                s.tube(
                    DARK,
                    v(0.23 * x, -0.3, seat + 0.45),
                    v(0.23 * x, -0.36, seat + 0.45),
                    0.017,
                );
                s.tube(
                    METAL,
                    v(0.23 * x, -0.22, seat - 0.04),
                    v(0.23 * x, 0.24, seat - 0.04),
                    0.012,
                );
                s.tube(
                    METAL,
                    v(0.21 * x, 0.24, seat - 0.04),
                    v(0.19 * x, 0.42, 0.15),
                    0.011,
                );
                s.tube(
                    METAL,
                    v(0.25 * x, -0.12, seat - 0.04),
                    v(0.25 * x, -0.12, seat + 0.17),
                    0.01,
                );
                s.cuboid(
                    DARK,
                    v(0.25 * x, 0.0, seat + 0.18),
                    v(0.025, 0.13, 0.015),
                    q0,
                );
                s.tube(
                    METAL,
                    v(0.2 * x, 0.3, seat - 0.04),
                    v(0.2 * x, 0.32, 0.07),
                    0.01,
                );
                s.ring(TYRE, v(0.2 * x, 0.32, 0.065), Vec3::X, 0.05, 0.016, 10);
                let wheel = v(0.3 * x, WHEEL_Y, WHEEL_Z);
                s.ring(TYRE, wheel, Vec3::X, WHEEL_Z - 0.02, 0.02, 24);
                s.ring(
                    METAL,
                    v(RIM_X * x, WHEEL_Y, WHEEL_Z),
                    Vec3::X,
                    RIM_R,
                    0.009,
                    20,
                );
                s.spokes(wheel, Vec3::X, WHEEL_Z - 0.03, 6);
            });
        }
    }
    s.finish()
}
