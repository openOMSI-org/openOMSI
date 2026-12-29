//! The barriers of a closed road (`omsi_sim::road_closures`): two striped boards on feet
//! across the lane and the round sign "closed to all vehicles" over them, in plain colours.

use crate::plugin_meshes::{Mesh, MeshKey};
use omsi_sim::road_closures::Barrier;

const RED: [f32; 4] = [0.75, 0.03, 0.03, 1.0];
const WHITE: [f32; 4] = [0.9, 0.9, 0.9, 1.0];
const GREY: [f32; 4] = [0.35, 0.35, 0.37, 1.0];
/// A stripe's width (m).
const STRIPE: f32 = 0.5;

/// Triangles in one colour, x across the road, y along it.
#[derive(Default)]
struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Shape {
    fn face(&mut self, corners: [[f32; 3]; 4], normal: [f32; 3]) {
        let n = self.positions.len() as u32;
        self.positions.extend(corners);
        self.normals.extend([normal; 4]);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| n + i));
    }

    /// A box between two corners, without its underside.
    fn solid(&mut self, a: [f32; 3], b: [f32; 3]) {
        let ([x0, y0, z0], [x1, y1, z1]) = (a, b);
        let side = |x: f32| [[x, y0, z0], [x, y1, z0], [x, y1, z1], [x, y0, z1]];
        let front = |y: f32| [[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]];
        self.face(side(x0), [-1.0, 0.0, 0.0]);
        self.face(side(x1), [1.0, 0.0, 0.0]);
        self.face(front(y0), [0.0, -1.0, 0.0]);
        self.face(front(y1), [0.0, 1.0, 0.0]);
        let top = [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]];
        self.face(top, [0.0, 0.0, 1.0]);
    }

    /// A round plate at height `z`, seen from both sides, `y` before and behind the post.
    fn plate(&mut self, z: f32, radius: f32, y: f32) {
        const CORNERS: u32 = 24;
        for y in [-y, y] {
            let normal = [0.0, y.signum(), 0.0];
            let n = self.positions.len() as u32;
            for i in 0..CORNERS {
                let (s, c) = (i as f32 / CORNERS as f32 * std::f32::consts::TAU).sin_cos();
                self.positions.push([c * radius, y, z + s * radius]);
                self.normals.push(normal);
            }
            let fan = (1..CORNERS - 1).flat_map(|i| [n, n + i, n + i + 1]);
            self.indices.extend(fan);
        }
    }

    fn mesh(self, b: &Barrier, color: [f32; 4]) -> Mesh {
        Mesh {
            positions: self.positions,
            normals: self.normals,
            uvs: Vec::new(),
            indices: self.indices,
            color,
            on_bus: false,
            origin: b.at.to_array(),
            rotation: [0.0, 0.0, b.heading],
            two_sided: true,
            texture: None,
            glow: false,
        }
    }
}

/// The meshes of barrier number `n`.
pub fn meshes(n: usize, b: &Barrier) -> [(MeshKey, Option<Mesh>); 3] {
    let (mut red, mut white, mut grey) = (Shape::default(), Shape::default(), Shape::default());
    let half = b.width * 0.5;
    let stripes = (b.width / STRIPE).round().max(1.0) as usize;
    let wide = b.width / stripes as f32;
    for z in [0.45, 0.95] {
        for i in 0..stripes {
            let x = -half + i as f32 * wide;
            let shape = if i % 2 == 0 { &mut red } else { &mut white };
            shape.solid([x, -0.02, z], [x + wide, 0.02, z + 0.25]);
        }
    }
    for x in [-half + 0.2, half - 0.2] {
        grey.solid([x - 0.03, -0.05, 0.0], [x + 0.03, -0.02, 1.2]);
        grey.solid([x - 0.1, -0.4, 0.0], [x + 0.1, 0.4, 0.1]);
    }
    grey.solid([-0.03, -0.05, 0.0], [0.03, -0.02, 2.1]);
    red.plate(1.8, 0.3, 0.06);
    white.plate(1.8, 0.21, 0.07);
    let key = |part: &str| (0, format!("barrier {n} {part}"));
    [
        (key("red"), Some(red.mesh(b, RED))),
        (key("white"), Some(white.mesh(b, WHITE))),
        (key("grey"), Some(grey.mesh(b, GREY))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_barrier_spans_its_lane() {
        let b = Barrier {
            at: glam::DVec3::new(10.0, 20.0, 1.0),
            heading: 90.0,
            width: 3.0,
        };
        for (_, mesh) in meshes(0, &b) {
            let m = mesh.unwrap();
            assert_eq!(m.positions.len(), m.normals.len());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
            assert!(
                m.positions
                    .iter()
                    .all(|p| p[0].abs() <= 1.5001 && p[2] >= 0.0)
            );
        }
    }
}
