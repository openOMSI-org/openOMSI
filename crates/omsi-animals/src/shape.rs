//! Smooth shapes from a few numbers: tubes of changing thickness, and thin sheets.

use glam::{Vec2, Vec3};
use omsi_geometry::MeshData;

/// A cross-section of a tube: its middle and its half width and half height (m).
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    pub at: Vec3,
    pub wide: f32,
    pub high: f32,
}

pub const fn ring(x: f32, y: f32, z: f32, wide: f32, high: f32) -> Ring {
    Ring {
        at: Vec3::new(x, y, z),
        wide,
        high,
    }
}

/// The part of a picture a shape is painted with: its corner and size (0..1).
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    pub corner: Vec2,
    pub size: Vec2,
}

impl Patch {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Patch {
        Patch {
            corner: Vec2::new(x, y),
            size: Vec2::new(w, h),
        }
    }

    fn at(&self, u: f32, v: f32) -> Vec2 {
        self.corner + self.size * Vec2::new(0.02 + 0.96 * u, 0.02 + 0.96 * v)
    }
}

#[derive(Default)]
pub struct Shape(MeshData);

impl Shape {
    /// A closed tube through `rings`. The picture runs along it, `along.0` at the first ring
    /// to `along.1` at the last, and from the belly to the back, alike on both sides.
    pub fn tube(mut self, rings: &[Ring], sides: usize, patch: Patch, along: (f32, f32)) -> Self {
        let long: f32 = rings.windows(2).map(|w| w[0].at.distance(w[1].at)).sum();
        let first = self.0.positions.len() as u32;
        let mut far = 0.0;
        for (i, r) in rings.iter().enumerate() {
            let (before, after) = (
                rings[i.saturating_sub(1)].at,
                rings[(i + 1).min(rings.len() - 1)].at,
            );
            far += if i > 0 { before.distance(r.at) } else { 0.0 };
            let way = (after - before).normalize_or(Vec3::Y);
            let across = (Vec3::X - way * way.x).normalize_or(Vec3::Y);
            let up = across.cross(way);
            let t = along.0 + (along.1 - along.0) * far / long.max(1e-6);
            for k in 0..sides {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                self.0
                    .positions
                    .push(r.at + across * (s * r.wide) - up * (c * r.high));
                self.0.uvs.push(patch.at(t, 0.5 - 0.5 * c));
            }
        }
        let n = sides as u32;
        for i in 0..rings.len().saturating_sub(1) as u32 {
            for k in 0..n {
                let (a, b) = (first + i * n + k, first + i * n + (k + 1) % n);
                self.0.indices.extend([a, a + n, b, b, a + n, b + n]);
            }
        }
        for (ring, end) in [(0, 0), (rings.len() - 1, 1)] {
            let base = first + ring as u32 * n;
            for k in 1..n - 1 {
                let (b, c) = (base + k, base + k + 1);
                let tri = if end == 0 { [base, b, c] } else { [base, c, b] };
                self.0.indices.extend(tri);
            }
        }
        self
    }

    /// A ball.
    pub fn ball(self, at: Vec3, radius: f32, patch: Patch, spot: (f32, f32)) -> Self {
        let rings: Vec<Ring> = (0..=4)
            .map(|i| {
                let a = (i as f32 / 4.0 * 2.0 - 1.0) * 1.45;
                Ring {
                    at: at + Vec3::Y * (radius * a.sin()),
                    wide: radius * a.cos(),
                    high: radius * a.cos(),
                }
            })
            .collect();
        self.tube(&rings, 6, patch, spot)
    }

    /// A thin sheet of `n` by `m` fields, `point(u, v)` giving its places.
    pub fn sheet(
        mut self,
        n: usize,
        m: usize,
        patch: Patch,
        point: impl Fn(f32, f32) -> Vec3,
    ) -> Self {
        let first = self.0.positions.len() as u32;
        for i in 0..=n {
            for j in 0..=m {
                let (u, v) = (i as f32 / n as f32, j as f32 / m as f32);
                self.0.positions.push(point(u, v));
                self.0.uvs.push(patch.at(u, v));
            }
        }
        let w = m as u32 + 1;
        for i in 0..n as u32 {
            for j in 0..m as u32 {
                let a = first + i * w + j;
                self.0
                    .indices
                    .extend([a, a + w, a + 1, a + 1, a + w, a + w + 1]);
            }
        }
        self
    }

    /// The mesh, seen from both sides, its surface smooth.
    pub fn mesh(mut self) -> MeshData {
        let m = &mut self.0;
        m.normals = vec![Vec3::ZERO; m.positions.len()];
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
            let n = (b - a).cross(c - a);
            for i in t {
                m.normals[*i as usize] += n;
            }
        }
        for n in &mut m.normals {
            *n = n.normalize_or(Vec3::Z);
        }
        m.ranges = vec![(0, m.indices.len() as u32, 0)];
        self.0
    }
}

pub(crate) fn rgb(r: u8, g: u8, b: u8) -> Vec3 {
    Vec3::new(f32::from(r), f32::from(g), f32::from(b)) / 255.0
}

/// A square picture: `paint(x, y)` gives the colour (sRGB, 0..1) of each place of it.
pub fn picture(size: u32, paint: impl Fn(f32, f32) -> Vec3) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let at = |v: u32| (v as f32 + 0.5) / size as f32;
            let c = (paint(at(x), at(y)).clamp(Vec3::ZERO, Vec3::ONE) * 255.0).to_array();
            rgba.extend(c.map(|v| v.round() as u8));
            rgba.push(255);
        }
    }
    rgba
}

/// Speckles of about `1 / fine` in size, -1..1.
pub fn speckle(x: f32, y: f32, fine: f32, seed: u32) -> f32 {
    let cell = |x: i32, y: i32| {
        let h = (x as u32)
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add((y as u32).wrapping_mul(0x85EB_CA77))
            .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
        let h = (h ^ (h >> 15)).wrapping_mul(0x2545_F491);
        ((h ^ (h >> 13)) & 0xFFFF) as f32 / 32_767.5 - 1.0
    };
    let (x, y) = (x * fine, y * fine);
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let (i, j) = (i as i32, j as i32);
    let low = cell(i, j) * (1.0 - u) + cell(i + 1, j) * u;
    let high = cell(i, j + 1) * (1.0 - u) + cell(i + 1, j + 1) * u;
    low * (1.0 - v) + high * v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tube_is_closed_and_its_surface_looks_outwards() {
        let rings = [
            ring(0.0, 0.0, 0.0, 0.1, 0.1),
            ring(0.0, 0.5, 0.0, 0.3, 0.3),
            ring(0.0, 1.0, 0.0, 0.1, 0.1),
        ];
        let m = Shape::default()
            .tube(&rings, 8, Patch::new(0.0, 0.0, 1.0, 1.0), (0.0, 1.0))
            .mesh();
        let mut edges = std::collections::HashMap::new();
        for t in m.indices.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a, b)).or_insert(0) += 1;
            }
        }
        assert!(
            edges
                .iter()
                .all(|((a, b), n)| edges.get(&(*b, *a)) == Some(n))
        );
        let middle = Vec3::new(0.0, 0.5, 0.0);
        for (p, n) in m.positions.iter().zip(&m.normals) {
            assert!((*p - middle).dot(*n) > 0.0, "{p} {n}");
        }
    }
}
