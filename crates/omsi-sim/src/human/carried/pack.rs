//! A backpack made to fit whoever wears it: sized to their back and laid against it, its top
//! at the shoulders, with straps run over their own shoulders and under their arms. The
//! straps of the model itself, which fit nobody in particular, are drawn on the lap only.

use super::mesh::Shape;
use crate::human::{HEAD, HIP, HumanType, MAIN, UPPER};
use glam::{Mat4, Vec3};
use hashbrown::HashMap;
use omsi_geometry::MeshData;
use std::f32::consts::PI;

/// The model's own size (docs/MODDING.md): how far its top is over its origin and its foot
/// below (m).
pub(super) const TOP: f32 = 0.15;
const FOOT: f32 = 0.29;
/// The hips to the shoulders of somebody it fits as it is (m).
const BACK: f32 = 0.52;
/// A strap: half its width over the shoulder and under the arm, half its thickness, and how
/// deep it lies in the clothes (m).
const WIDE: [f32; 2] = [0.024, 0.012];
const THICK: f32 = 0.004;
/// What reaches further forward than this is a strap (m).
const AHEAD: f32 = 0.03;

/// How a backpack sits on one figure (all in its rest pose).
pub struct Fit {
    /// Where the pack is on the back, its size in it.
    pub at: Mat4,
    pub size: f32,
    /// How far the belly is in front of the hips (m).
    pub belly: f32,
    pub straps: MeshData,
}

/// The fits by figure (`Arc` address).
pub type Fits = HashMap<usize, Fit>;

/// The skin or the clothes of the trunk, without the head and its hair, the arms or the legs.
struct Trunk {
    tris: Vec<[Vec3; 3]>,
    /// The triangles in each slice across x, and across z.
    slices: [Vec<Vec<u32>>; 2],
}

/// The slices of a trunk: how thick each is, and where the first one starts (m).
const SLICE: f32 = 0.02;
const FIRST: [f32; 2] = [-0.6, 0.0];
const SLICES: [usize; 2] = [60, 110];

fn slice(axis: usize, at: f32) -> usize {
    (((at - FIRST[axis]) / SLICE).max(0.0) as usize).min(SLICES[axis] - 1)
}

impl Trunk {
    fn of(ty: &HumanType) -> Trunk {
        let mut out = Vec::new();
        for m in &ty.meshes {
            let on = |i: &u32| {
                let inf = &m.skin[*i as usize];
                let share = |slots: &[usize]| -> f32 {
                    (0..inf.n as usize)
                        .filter(|&k| slots.contains(&(inf.slot[k] as usize)))
                        .map(|k| inf.weight[k])
                        .sum()
                };
                share(&[HEAD]) < 0.5 && share(&[MAIN, HIP, UPPER[0], UPPER[1]]) > 0.5
            };
            let tris = m.data.indices.chunks_exact(3);
            out.extend(
                tris.filter(|t| t.iter().all(on))
                    .map(|t| [t[0], t[1], t[2]].map(|i| m.data.positions[i as usize])),
            );
        }
        Trunk::new(out)
    }

    fn new(tris: Vec<[Vec3; 3]>) -> Trunk {
        let mut slices = SLICES.map(|n| vec![Vec::new(); n]);
        for (i, t) in tris.iter().enumerate() {
            let (low, high) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            for (axis, low, high) in [(0, low.x, high.x), (1, low.z, high.z)] {
                // (a little wider: a ray may pass just beside an edge)
                for s in &mut slices[axis][slice(axis, low - 1e-3)..=slice(axis, high + 1e-3)] {
                    s.push(i as u32);
                }
            }
        }
        Trunk { tris, slices }
    }

    /// How far from `from` the outermost of it is along `way` (m), which keeps
    /// its x or its z.
    fn out(&self, from: Vec3, way: Vec3) -> Option<f32> {
        let hit = |t: &[Vec3; 3]| {
            let (a, b) = (t[1] - t[0], t[2] - t[0]);
            let p = way.cross(b);
            let det = a.dot(p);
            if det.abs() < 1e-9 {
                return None;
            }
            let s = from - t[0];
            let u = s.dot(p) / det;
            let q = s.cross(a);
            let v = way.dot(q) / det;
            let d = b.dot(q) / det;
            (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001 && (0.0..0.4).contains(&d)).then_some(d)
        };
        debug_assert!(way.x == 0.0 || way.z == 0.0);
        let near = match way.z == 0.0 {
            true => &self.slices[1][slice(1, from.z)],
            false => &self.slices[0][slice(0, from.x)],
        };
        let near = near.iter().map(|&i| &self.tris[i as usize]);
        near.filter_map(hit).max_by(f32::total_cmp)
    }
}

/// Fit a backpack to `ty`.
pub fn fit(ty: &HumanType) -> Fit {
    let r = &ty.rig;
    let trunk = Trunk::of(ty);
    let sh = r.shoulder[1];
    let size = ((sh.z - r.hip[1].z) / BACK).clamp(0.55, 1.05);
    let origin = sh.z + 0.02 * r.scale - TOP * size;
    // the back's outline where the pack lies on it, and the pack leant against it
    let mid = Vec3::new(0.0, r.waist.y, 0.0);
    let row = |z: f32| -> f32 {
        let across = [-0.08, 0.0, 0.08].map(|x| {
            let from = mid + Vec3::new(x * size, 0.0, z);
            trunk.out(from, -Vec3::Y).map(|d| from.y - d)
        });
        let back = across.into_iter().flatten().fold(f32::INFINITY, f32::min);
        if back.is_finite() {
            back
        } else {
            mid.y - 0.12 * r.scale
        }
    };
    let rows: Vec<(f32, f32)> = (0..9)
        .map(|k| (TOP * 0.6 - (TOP * 0.6 + FOOT * 0.95) * k as f32 / 8.0) * size)
        .map(|dz| (dz, row(origin + dz)))
        .collect();
    let least = |upper: bool| {
        let half = rows.iter().filter(|r| (r.0 > -0.07 * size) == upper);
        half.min_by(|a, b| a.1.total_cmp(&b.1)).copied()
    };
    let lean = match (least(true), least(false)) {
        (Some(a), Some(b)) => ((a.1 - b.1) / (a.0 - b.0).max(0.05)).clamp(-0.1, 0.1),
        _ => 0.0,
    };
    let rests = rows.iter().map(|(dz, y)| y - lean * dz);
    let y = rests.fold(f32::INFINITY, f32::min) + 0.006;
    let at = Mat4::from_translation(Vec3::new(0.0, y, origin))
        * Mat4::from_rotation_x(-lean)
        * Mat4::from_scale(Vec3::splat(size));
    let low = Vec3::new(0.0, r.hip[1].y, r.hip[1].z + 0.14 * r.scale);
    Fit {
        at,
        size,
        belly: trunk.out(low, Vec3::Y).unwrap_or(0.12 * r.scale),
        straps: straps(r.scale, sh, mid.y, &trunk, &at),
    }
}

/// Both straps, from the pack's top over the shoulder, down the chest and under the arm to its
/// foot.
fn straps(scale: f32, sh: Vec3, mid: f32, trunk: &Trunk, pack: &Mat4) -> MeshData {
    let mut s = Shape::default();
    for side in [-1.0f32, 1.0] {
        let x = side * sh.x * 0.56;
        let turn = Vec3::new(x, mid, sh.z - 0.1 * scale);
        // each point of its way: from inside the body outwards
        let over = (0..=11).map(|k| {
            let a = PI * (0.86 - 0.86 * k as f32 / 11.0);
            (turn, Vec3::new(0.0, a.cos(), a.sin()))
        });
        let under = (1..=12).map(|k| {
            let t = k as f32 / 12.0;
            let a = t * PI * 0.84;
            let from = Vec3::new(x * (1.0 - 0.45 * t), mid, turn.z - (0.03 + 0.2 * t) * scale);
            (from, Vec3::new(side * a.sin(), a.cos(), 0.0))
        });
        let ways: Vec<(Vec3, Vec3)> = over
            .chain(under)
            .filter_map(|(from, way)| {
                // (over the clothes across all of its width)
                let across = match way.x == 0.0 {
                    true => Vec3::X * WIDE[0] * scale,
                    false => Vec3::Z * WIDE[1] * scale,
                };
                let edges = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|e| trunk.out(from + across * e, way));
                let out = edges.into_iter().flatten().max_by(f32::total_cmp)?;
                Some((from + way * out, way))
            })
            .collect();
        if ways.len() < 12 {
            continue;
        }
        let end = |p: Vec3| (pack.transform_point3(p), -Vec3::Y);
        let mut way = vec![end(Vec3::new(side * 0.07, -0.01, 0.1))];
        way.extend(ways);
        way.push(end(Vec3::new(side * 0.13, -0.01, -0.24)));
        // (a strap is taut: it runs straight over hollows and creases)
        for _ in 0..3 {
            let was = way.clone();
            for k in 1..way.len() - 1 {
                let even = (was[k - 1].0 + was[k + 1].0) * 0.5;
                let out = (even - was[k].0).dot(was[k].1);
                way[k].0 = was[k].0.lerp(even, 0.5) - was[k].1 * (out * 0.5).min(0.0);
                let n = was[k - 1].1 + was[k].1 * 2.0 + was[k + 1].1;
                way[k].1 = n.normalize_or(was[k].1);
            }
        }
        ribbon(&mut s, &way, scale);
    }
    s.finish()
}

/// A flat band along `way` (each a point of the body and the way out of it).
fn ribbon(s: &mut Shape, way: &[(Vec3, Vec3)], scale: f32) {
    let last = way.len() - 1;
    let mut before: Option<[[u32; 2]; 4]> = None;
    for k in 0..=last {
        let along = (way[(k + 1).min(last)].0 - way[k.saturating_sub(1)].0).normalize_or(Vec3::Z);
        let out = (way[k].1 - along * along.dot(way[k].1)).normalize_or(Vec3::Y);
        let across = along.cross(out);
        let t = k as f32 / last as f32;
        let narrow = ((t - 0.5) * 6.0).clamp(0.0, 1.0);
        let wide = (WIDE[0] + (WIDE[1] - WIDE[0]) * narrow) * scale;
        let thick = THICK * scale;
        let c = way[k].0 + out * thick;
        // (each side of the band has its own two edges)
        let sides = [
            (out, across),
            (across, -out),
            (-out, -across),
            (-across, out),
        ];
        let now = sides.map(|(n, e)| {
            let (dn, de) = match n.dot(out).abs() > 0.5 {
                true => (thick, wide),
                false => (wide, thick),
            };
            [-1.0, 1.0].map(|f| s.vertex(c + n * dn + e * de * f, n))
        });
        if let Some(was) = before {
            for ([a, b], [d, e]) in was.into_iter().zip(now) {
                s.tri(0, a, b, e);
                s.tri(0, a, e, d);
            }
        }
        before = Some(now);
    }
}

/// `mesh` without its shoulder straps, and those: the loose parts of it that reach forward of
/// the back. None where it has none of their own.
pub(super) fn cut_straps(mesh: &MeshData) -> Option<(MeshData, MeshData)> {
    // (the vertices at one place are one: a model has them again for every face's normal)
    let mut places: HashMap<[i32; 3], u32> = HashMap::new();
    let at: Vec<u32> = mesh
        .positions
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let key = (*p * 2e4).round().as_ivec3().to_array();
            *places.entry(key).or_insert(i as u32)
        })
        .collect();
    let mut root: Vec<u32> = (0..mesh.positions.len() as u32).collect();
    fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for t in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| find(&mut root, at[i as usize]));
        root[b as usize] = a;
        let c = find(&mut root, c);
        root[c as usize] = a;
    }
    let part: Vec<u32> = at.iter().map(|i| find(&mut root, *i)).collect();
    let mut ahead: HashMap<u32, f32> = HashMap::new();
    for (p, k) in mesh.positions.iter().zip(&part) {
        let most = ahead.entry(*k).or_insert(f32::MIN);
        *most = most.max(p.y);
    }
    let strap = |t: &[u32]| ahead[&part[t[0] as usize]] > AHEAD;
    let only = |straps: bool| {
        let mut out = MeshData {
            one_sided: mesh.one_sided,
            ..Default::default()
        };
        let mut new = vec![u32::MAX; mesh.positions.len()];
        for &(first, count, slot) in &mesh.ranges {
            let start = out.indices.len() as u32;
            let tris = &mesh.indices[first as usize..(first + count) as usize];
            for i in tris
                .chunks_exact(3)
                .filter(|t| strap(t) == straps)
                .flatten()
            {
                let i = *i as usize;
                if new[i] == u32::MAX {
                    new[i] = out.positions.len() as u32;
                    out.positions.push(mesh.positions[i]);
                    out.normals.push(mesh.normals[i]);
                    out.uvs.push(mesh.uvs[i]);
                }
                out.indices.push(new[i]);
            }
            out.ranges
                .push((start, out.indices.len() as u32 - start, slot));
        }
        out
    };
    let (body, straps) = (only(false), only(true));
    // (a model all in one piece is left as it is)
    let cut = !straps.indices.is_empty() && straps.indices.len() * 2 < mesh.indices.len();
    cut.then_some((body, straps))
}

#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;
