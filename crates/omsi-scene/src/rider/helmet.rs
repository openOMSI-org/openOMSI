//! The cyclists' helmets: one mesh for all of them, brought to the size of each head.

use glam::{DVec3, Mat4, Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::{HumanType, head_slot};
use omsi_texture::{Image, gpu::TextureData};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const SHELLS: [[u8; 3]; 5] = [
    [220, 221, 221],
    [28, 28, 30],
    [150, 22, 24],
    [26, 66, 140],
    [205, 188, 50],
];
const FOAM: [u8; 3] = [20, 20, 22];
/// The head the mesh is made for: half its width and length and its height over the brows, and
/// how far the chin is under them (m).
const HEAD: Vec3 = Vec3::new(0.08, 0.1, 0.115);
const CHIN: f32 = -0.12;
/// A head longer or wider than this has a hat or a lot of hair on it (m).
const LARGEST: Vec2 = Vec2::new(0.2, 0.235);
/// How thick it is over the head, and how deep the openings are (m).
const THICK: Vec3 = Vec3::new(0.02, 0.032, 0.024);
const DEEP: f32 = 0.014;
/// Steps from the front over the top to the back, and round the rim.
const OVER: usize = 28;
const ROUND: usize = 40;
/// The openings of one half: their middle and half width, across (rad).
const OPENINGS: [(f32, f32); 3] = [(0.27, 0.085), (0.62, 0.085), (0.98, 0.07)];
/// Where they begin and end, from the front over the top (rad).
const LONG: [(f32, f32); 2] = [(0.42, 1.38), (1.56, 2.62)];

/// What brings the mesh onto the head of `ty`, in the model's own frame; none for a head it does
/// not go on.
pub(super) fn fit(ty: &HumanType) -> Option<Mat4> {
    let points: Vec<Vec3> = (ty.meshes.iter())
        .flat_map(|m| m.data.positions.iter().zip(&m.skin))
        .filter(|(_, inf)| {
            (0..inf.n as usize).any(|k| inf.slot[k] as usize == head_slot() && inf.weight[k] > 0.5)
        })
        .map(|(p, _)| *p)
        .collect();
    let top = points.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for p in points.iter().filter(|p| p.z > top - 0.12) {
        (lo, hi) = (lo.min(*p), hi.max(*p));
    }
    let size = hi - lo;
    if !(0.1..LARGEST.x).contains(&size.x) || !(0.12..LARGEST.y).contains(&size.y) {
        return None;
    }
    let half = (size * 0.5).max(HEAD * 0.9).with_z(HEAD.z);
    let middle = ((lo + hi) * 0.5).with_z(top - HEAD.z);
    Some(Mat4::from_translation(middle) * Mat4::from_scale((half + THICK) / (HEAD + THICK)))
}

/// How wide the openings are at `over` (0 … 1): round at both ends.
fn wide(over: f32) -> f32 {
    LONG.iter()
        .find(|(from, to)| (*from..*to).contains(&over))
        .map_or(0.0, |(from, to)| {
            (1.0 - (2.0 * (over - from) / (to - from) - 1.0).powi(4))
                .max(0.0)
                .sqrt()
        })
}

/// The edges of ribs and openings across the shell at `over`, a rib first and last.
fn edges(over: f32) -> [f32; 14] {
    let mut out = [FRAC_PI_2; 14];
    for (k, (at, half)) in OPENINGS.iter().enumerate() {
        let half = half * wide(over);
        (out[7 + 2 * k], out[8 + 2 * k]) = (at - half, at + half);
        (out[6 - 2 * k], out[5 - 2 * k]) = (half - at, -at - half);
    }
    out[0] = -FRAC_PI_2;
    out
}

#[derive(Default)]
struct Shape {
    mesh: MeshData,
}

impl Shape {
    /// The place `across` (rad, right) and `over` on the shell, `sunk` under it.
    fn put(&mut self, across: f32, over: f32, sunk: f32) -> u32 {
        let outer = HEAD + THICK;
        let dir = Vec3::new(
            across.sin(),
            across.cos() * over.cos(),
            across.cos() * over.sin(),
        );
        let mut p = dir * (outer - Vec3::splat(sunk));
        // (the rim is over the brows in front and lower at the back)
        let slope = if dir.y > 0.0 { 0.046 } else { 0.024 };
        p.z += slope * dir.y * (1.0 - dir.z);
        self.vertex(p, (dir / outer).normalize())
    }

    fn vertex(&mut self, p: Vec3, normal: Vec3) -> u32 {
        self.mesh.positions.push(p);
        self.mesh.normals.push(normal);
        self.mesh.positions.len() as u32 - 1
    }
}

fn helmet() -> MeshData {
    let mut shape = Shape::default();
    let (mut shell, mut foam) = (Vec::new(), Vec::new());
    let quad = |q: [u32; 4]| [q[0], q[2], q[1], q[1], q[2], q[3]];
    for step in 0..OVER {
        let at = [step, step + 1].map(|k| k as f32 / OVER as f32 * PI);
        let rows = at.map(edges);
        for band in 0..13 {
            if band % 2 == 0 {
                let n = if band == 0 || band == 12 { 6 } else { 3 };
                for i in 0..n {
                    let q = [(i, 0), (i + 1, 0), (i, 1), (i + 1, 1)].map(|(i, r)| {
                        let (from, to) = (rows[r][band], rows[r][band + 1]);
                        shape.put(from + (to - from) * i as f32 / n as f32, at[r], 0.0)
                    });
                    shell.extend(quad(q));
                }
            } else if wide(at[0]) + wide(at[1]) > 0.0 {
                for [a, b] in [
                    [(0, 0.0), (0, DEEP)],
                    [(0, DEEP), (1, DEEP)],
                    [(1, DEEP), (1, 0.0)],
                ] {
                    let q = [(a, 0), (b, 0), (a, 1), (b, 1)]
                        .map(|((edge, sunk), r)| shape.put(rows[r][band + edge], at[r], sunk));
                    foam.extend(quad(q));
                }
            }
        }
    }
    for k in 0..ROUND {
        let q = [(k, 0.0), (k, 0.02), (k + 1, 0.0), (k + 1, 0.02)].map(|(k, sunk)| {
            let a = k as f32 / ROUND as f32 * TAU;
            let over = if a.cos() >= 0.0 { 0.0 } else { PI };
            shape.put(a.sin().asin(), over, sunk)
        });
        foam.extend(quad(q));
    }
    // the straps: from before and behind the ear to under it, and on to the chin
    let (wide, rim) = (HEAD.x + 0.004, -0.005);
    for side in [-1.0f32, 1.0] {
        let at = |x: f32, y: f32, z: f32| Vec3::new(side * x, y, z);
        let ear = at(wide * 0.93, 0.0, -0.085);
        let chin = at(0.0, 0.045, CHIN - 0.004);
        let along = Vec3::Y * 0.007;
        for (from, to) in [
            (at(wide, 0.06, rim + 0.02), ear),
            (at(wide, -0.05, rim), ear),
            (ear, chin),
        ] {
            let q = [from - along, from + along, to - along, to + along];
            foam.extend(quad(q.map(|p| shape.vertex(p, Vec3::X * side))));
        }
    }
    let mut mesh = shape.mesh;
    // (the picture is two dots: the shell and the foam)
    mesh.uvs = vec![Vec2::new(0.25, 0.5); mesh.positions.len()];
    for &k in &foam {
        mesh.uvs[k as usize].x = 0.75;
    }
    mesh.indices = shell;
    mesh.indices.extend(foam);
    mesh.ranges = vec![(0, mesh.indices.len() as u32, 0)];
    mesh
}

/// The mesh all helmets share, and a material for each colour.
pub struct Helmets {
    mesh: MeshId,
    looks: [MaterialId; SHELLS.len()],
}

impl Helmets {
    pub fn new(renderer: &Renderer, scene: &mut Scene) -> Helmets {
        let looks = SHELLS.map(|shell| {
            let [a, b, c] = shell;
            let [d, e, f] = FOAM;
            let dots = Image {
                width: 2,
                height: 1,
                rgba: vec![a, b, c, 255, d, e, f, 255],
                has_alpha: false,
            };
            let tex = renderer.add_texture_data(scene, &TextureData::from_image(dots));
            renderer.add_material(scene, Some(tex), AlphaMode::Opaque, [1.0; 4], false)
        });
        let mesh = renderer.add_mesh(scene, &helmet());
        Helmets { mesh, looks }
    }

    /// One more of them, hidden until it is on a head.
    pub(super) fn another(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        pick: u32,
        at: DVec3,
    ) -> usize {
        let look = self.looks[(pick / 7) as usize % self.looks.len()];
        let inst = renderer.add_instance(scene, self.mesh, at, Mat4::IDENTITY, vec![look]);
        renderer.set_params(scene, inst, &[], false, &[]);
        inst
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_covers_the_skull_and_leaves_the_face_free() {
        let mesh = helmet();
        assert!(mesh.indices.len() / 3 < 3000);
        for (p, uv) in mesh.positions.iter().zip(&mesh.uvs) {
            let on = *p / HEAD;
            assert!(uv.x > 0.5 || on.length() > 1.05, "inside the head at {on}");
            assert!(
                uv.x > 0.5 || on.y < 1.0 || p.z > 0.03,
                "over the eyes at {on}"
            );
        }
    }
}
