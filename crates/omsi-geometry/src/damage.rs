//! The geometry of collision damage (openOMSI's realistic damage): the dents pushed into a
//! body mesh, the cracks laid over a broken pane and the scratches laid over the paint.
//! Shared by both renderers; the simulation decides what is hit and how hard
//! (`omsi_sim::vehicle::damage`).
//!
//! Every piece is a pure function of the mesh it lies on and a seed, so that a car hit in a
//! replay or seen by a LAN guest gets the same damage.

use crate::MeshData;
use glam::{Mat4, Vec2, Vec3};

mod scuff;
pub use scuff::{Scuff, scuff_mesh};

/// Material slots of a crack or scratch overlay (`ranges`' third field; only scratches have
/// the last).
pub const SLOT_DARK: u32 = 0;
pub const SLOT_BRIGHT: u32 = 1;
pub const SLOT_FROST: u32 = 2;
pub const SLOT_RUB: u32 = 3;

/// A blow that pushes a body in, in the frame of the mesh it is applied to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dent {
    /// Where it hit.
    pub point: Vec3,
    /// Into the body, the way the blow went (unit).
    pub push: Vec3,
    /// How far the middle goes in (m).
    pub depth: f32,
    /// How far round the point the panel follows it (m).
    pub radius: f32,
    /// How far any vertex may be from where the model has it, all blows together (m).
    pub max_depth: f32,
    pub seed: u32,
    /// The driver's place, when the vehicle has one.
    pub keep: Option<KeepOut>,
}

/// A box of the vehicle's frame no dent reaches into: what stands in it stays, and what
/// stands round it is never pushed further than the box is away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeepOut {
    /// From the dented mesh's frame to the vehicle's.
    pub to_vehicle: Mat4,
    pub lo: Vec3,
    pub hi: Vec3,
}

impl KeepOut {
    fn gap(&self, p: Vec3) -> f32 {
        let p = self.to_vehicle.transform_point3(p);
        p.distance(p.clamp(self.lo, self.hi))
    }
}

fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 0x0080_0000 as f32 - 1.0
}

/// Smooth value noise in -1..1, one wave about every unit.
fn noise(p: Vec3, seed: u32) -> f32 {
    let b = p.floor();
    let f = p - b;
    let s = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (b.x as i32, b.y as i32, b.z as i32);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let mut v = [0.0f32; 4];
    for (k, item) in v.iter_mut().enumerate() {
        let (dy, dz) = ((k & 1) as i32, (k >> 1) as i32);
        *item = lerp(
            hash(x, y + dy, z + dz, seed),
            hash(x + 1, y + dy, z + dz, seed),
            s.x,
        );
    }
    lerp(lerp(v[0], v[1], s.y), lerp(v[2], v[3], s.y), s.z)
}

/// How far a point of the body moves for a dent: the panel round the blow goes in as a
/// rounded hollow, deepest in the middle and flattening out to nothing at `radius`; the
/// sheet buckles in ripples on the way down (strongest half-way out, where real panels
/// fold); points behind the surface (the inner panels and the frame) go with it up to a
/// radius deep, those standing out of the body before it much further, as the blow first
/// meets them. The same field for every mesh it touches: the seams stay together.
pub fn dent_offset(dent: &Dent, p: Vec3) -> Vec3 {
    let d = p - dent.point;
    let along = d.dot(dent.push);
    let lateral = d - dent.push * along;
    let along_weight = if along < 0.0 { 0.35 } else { 1.0 };
    let r2 = (lateral.length_squared() + (along * along_weight).powi(2))
        / (dent.radius * dent.radius).max(1e-6);
    if r2 >= 1.0 {
        return Vec3::ZERO;
    }
    let w = (1.0 - r2) * (1.0 - r2);
    let ripple_weight = 4.0 * w * (1.0 - w);
    let ripple = noise(p * (1.0 / 0.085), dent.seed) * 0.26
        + noise(p * (1.0 / 0.035), dent.seed ^ 0x55) * 0.08;
    // (the sheet drawn in towards the middle as it is pushed: a crumple, not a bulge)
    let gather = -lateral.normalize_or_zero() * (0.12 * ripple_weight);
    (dent.push * (w + ripple * ripple_weight) + gather) * dent.depth
}

/// Push `mesh` in by `dent`. `rest` is the mesh as the model has it (the same vertices):
/// no vertex is taken further from its place there than `max_depth` and `keep` allow, and
/// the normals of the vertices still in their place keep the model's own. False when
/// nothing moved.
pub fn apply_dent(mesh: &mut MeshData, rest: Option<&MeshData>, dent: &Dent) -> bool {
    if !(dent.depth > 0.0 && dent.radius > 0.0)
        || !dent.point.is_finite()
        || !dent.push.is_finite()
        || dent.push.length_squared() < 0.5
    {
        return false;
    }
    let rest = rest.filter(|r| r.positions.len() == mesh.positions.len());
    let mut changed = false;
    for (i, p) in mesh.positions.iter_mut().enumerate() {
        let off = dent_offset(dent, *p);
        if off.length_squared() < 1e-10 {
            continue;
        }
        let (place, cap) = match rest {
            Some(r) => (r.positions[i], dent.max_depth.max(0.0)),
            None => (*p, f32::MAX),
        };
        let cap = dent.keep.map_or(cap, |k| cap.min(k.gap(place)));
        let mut moved = *p + off;
        if moved.distance(place) > cap {
            moved = place + (moved - place).normalize_or_zero() * cap;
        }
        if moved.distance_squared(*p) > 1e-12 {
            *p = moved;
            changed = true;
        }
    }
    if changed {
        crate::compute_normals_d3d(mesh);
        if let Some(r) = rest {
            for (i, n) in mesh.normals.iter_mut().enumerate() {
                if mesh.positions[i].distance_squared(r.positions[i]) < 1e-10 {
                    if let Some(&rn) = r.normals.get(i) {
                        *n = rn;
                    }
                }
            }
        }
    }
    changed
}

/// A small xorshift for the shapes of cracks and scratches.
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Rng {
        Rng(seed.wrapping_mul(0x2545_f491) ^ 0x9e37_79b9 | 1)
    }
    /// 0..1
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    /// -1..1
    fn s(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }
}

fn clip_polygon_to_triangle(polygon: &[Vec2], triangle: [Vec2; 3]) -> Vec<Vec2> {
    let orientation = (triangle[1] - triangle[0])
        .perp_dot(triangle[2] - triangle[0])
        .signum();
    if orientation == 0.0 {
        return Vec::new();
    }
    let mut clipped = polygon.to_vec();
    for edge in 0..3 {
        if clipped.is_empty() {
            break;
        }
        let a = triangle[edge];
        let b = triangle[(edge + 1) % 3];
        let dist = |p: Vec2| (b - a).perp_dot(p - a) * orientation;
        let input = std::mem::take(&mut clipped);
        let mut prev = *input.last().expect("non-empty polygon");
        let mut prev_d = dist(prev);
        for cur in input {
            let cur_d = dist(cur);
            if (prev_d >= -1e-6) != (cur_d >= -1e-6) {
                let den = prev_d - cur_d;
                if den.abs() > 1e-8 {
                    clipped.push(prev.lerp(cur, (prev_d / den).clamp(0.0, 1.0)));
                }
            }
            if cur_d >= -1e-6 {
                clipped.push(cur);
            }
            prev = cur;
            prev_d = cur_d;
        }
    }
    clipped
}

/// One triangle of a pane in the pane's plane frame, and the plane it really lies in (a
/// curved windscreen's triangles stand off the frame's plane).
struct PaneTri {
    flat: [Vec2; 3],
    /// The least and greatest corner of `flat`, a millimetre wider than it.
    bounds: (Vec2, Vec2),
    normal: Vec3,
    point: Vec3,
}

/// The pane round a blow, flattened onto the plane of the triangle nearest to it.
struct Pane {
    origin: Vec3,
    x: Vec3,
    y: Vec3,
    normal: Vec3,
    tris: Vec<PaneTri>,
    /// How far the pane reaches from the blow (m).
    reach: f32,
}

fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

fn tri(mesh: &MeshData, t: &[u32]) -> Option<[Vec3; 3]> {
    Some([
        *mesh.positions.get(t[0] as usize)?,
        *mesh.positions.get(t[1] as usize)?,
        *mesh.positions.get(t[2] as usize)?,
    ])
}

/// The triangles (by their first index's place in `indices`, divided by 3) of the pane
/// round `point`: the triangle nearest to it and those joined to it, corner by corner, that
/// face much the same way. A bus's windows are often one mesh: each is an island of its own.
pub fn pane_island(mesh: &MeshData, point: Vec3) -> Vec<usize> {
    let tris: Vec<Option<[Vec3; 3]>> = mesh.indices.chunks_exact(3).map(|t| tri(mesh, t)).collect();
    let normal = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
    let Some((seed, _)) = tris
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let t = t.as_ref()?;
            (normal(t).length_squared() > 0.5).then(|| {
                (
                    i,
                    closest_point_on_triangle(point, t[0], t[1], t[2]).distance_squared(point),
                )
            })
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
    else {
        return Vec::new();
    };
    let facing = normal(tris[seed].as_ref().expect("the nearest is a triangle"));
    // (corners joined by where they are, to the millimetre: a pane's triangles may each
    // have their own vertices)
    let key = |p: Vec3| (p * 1000.0).round().as_ivec3();
    let mut by_corner: std::collections::HashMap<glam::IVec3, Vec<usize>> =
        std::collections::HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        if let Some(t) = t {
            for p in t {
                by_corner.entry(key(*p)).or_default().push(i);
            }
        }
    }
    let mut seen = vec![false; tris.len()];
    let mut island = vec![seed];
    seen[seed] = true;
    let mut k = 0;
    while k < island.len() {
        let t = tris[island[k]].expect("a triangle of the island");
        k += 1;
        for p in t {
            for &j in by_corner.get(&key(p)).map_or(&[][..], |v| &v[..]) {
                if seen[j] {
                    continue;
                }
                let Some(u) = tris[j].as_ref() else { continue };
                if normal(u).dot(facing).abs() < 0.7 {
                    continue;
                }
                seen[j] = true;
                island.push(j);
            }
        }
    }
    island.sort_unstable();
    island
}

/// `mesh` without the pane round `point` (see [`pane_island`]): a pane that fell out.
pub fn without_pane(mesh: &MeshData, point: Vec3) -> MeshData {
    let island = pane_island(mesh, point);
    let mut gone = vec![false; mesh.indices.len() / 3];
    for i in island {
        gone[i] = true;
    }
    let mut out = MeshData {
        indices: Vec::with_capacity(mesh.indices.len()),
        ranges: Vec::with_capacity(mesh.ranges.len()),
        ..mesh.clone()
    };
    for &(first, count, slot) in &mesh.ranges {
        let start = out.indices.len() as u32;
        for t in (first as usize / 3)..((first + count) as usize / 3) {
            if !gone.get(t).copied().unwrap_or(true) {
                out.indices
                    .extend_from_slice(&mesh.indices[t * 3..t * 3 + 3]);
            }
        }
        let n = out.indices.len() as u32 - start;
        if n > 0 {
            out.ranges.push((start, n, slot));
        }
    }
    out
}

impl Pane {
    fn around(pane: &MeshData, impact: Vec3) -> Option<Pane> {
        let mut nearest: Option<(f32, Vec3, Vec3)> = None;
        for t in pane.indices.chunks_exact(3) {
            let Some([a, b, c]) = tri(pane, t) else {
                continue;
            };
            let normal = (b - a).cross(c - a).normalize_or_zero();
            if normal.length_squared() < 0.5 {
                continue;
            }
            let closest = closest_point_on_triangle(impact, a, b, c);
            let d = closest.distance_squared(impact);
            if nearest.is_none_or(|n| d < n.0) {
                nearest = Some((d, closest, normal));
            }
        }
        let (_, origin, normal) = nearest?;
        let reference = if normal.z.abs() < 0.9 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let x = normal.cross(reference).normalize_or_zero();
        let y = normal.cross(x).normalize_or_zero();
        let flat = |p: Vec3| Vec2::new((p - origin).dot(x), (p - origin).dot(y));
        // the pane's own triangles: its island (a window of a mesh of all of them), those
        // turned much as this one and near its plane (a windscreen curves round the corners)
        let island = pane_island(pane, impact);
        let tris: Vec<PaneTri> = island
            .iter()
            .filter_map(|&k| {
                let [a, b, c] = tri(pane, &pane.indices[k * 3..k * 3 + 3])?;
                let n = (b - a).cross(c - a).normalize_or_zero();
                if n.dot(normal).abs() < 0.8
                    || [a, b, c]
                        .iter()
                        .any(|p| (*p - origin).dot(normal).abs() > 0.12)
                {
                    return None;
                }
                let flat = [flat(a), flat(b), flat(c)];
                let edge = Vec2::splat(0.001);
                Some(PaneTri {
                    flat,
                    bounds: (
                        flat[0].min(flat[1]).min(flat[2]) - edge,
                        flat[0].max(flat[1]).max(flat[2]) + edge,
                    ),
                    normal: n,
                    point: a,
                })
            })
            .collect();
        if tris.is_empty() {
            return None;
        }
        let reach = tris
            .iter()
            .flat_map(|t| t.flat.iter())
            .map(|p| p.length())
            .fold(0.0f32, f32::max);
        Some(Pane {
            origin,
            x,
            y,
            normal,
            tris,
            reach,
        })
    }

    /// A point of the flat frame lifted onto the triangle it lies in, just off its face.
    fn lift(&self, t: &PaneTri, p: Vec2, offset: f32) -> Vec3 {
        let on_frame = self.origin + self.x * p.x + self.y * p.y;
        let den = self.normal.dot(t.normal);
        let lift = if den.abs() > 1e-3 {
            (t.point - on_frame).dot(t.normal) / den
        } else {
            0.0
        };
        on_frame + self.normal * (lift + offset)
    }

    /// A polygon of the flat frame clipped to the pane and added as faces of `slot`.
    fn push_polygon(&self, out: &mut Layers, polygon: &[Vec2], slot: u32, offset: f32) {
        let (lo, hi) = polygon.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(*p), hi.max(*p)),
        );
        for t in &self.tris {
            if lo.cmpgt(t.bounds.1).any() || hi.cmplt(t.bounds.0).any() {
                continue;
            }
            let clipped = clip_polygon_to_triangle(polygon, t.flat);
            if clipped.len() < 3 {
                continue;
            }
            let area = clipped
                .iter()
                .enumerate()
                .map(|(i, p)| p.perp_dot(clipped[(i + 1) % clipped.len()]))
                .sum::<f32>()
                .abs();
            if area < 1e-10 {
                continue;
            }
            let points: Vec<Vec3> = clipped.iter().map(|p| self.lift(t, *p, offset)).collect();
            out.fan(slot, &points, t.normal);
        }
    }

    /// A crack line from `a` to `b` (flat frame) `width` wide.
    fn push_line(&self, out: &mut Layers, a: Vec2, b: Vec2, width: f32, slot: u32, offset: f32) {
        let side = (b - a).perp().normalize_or_zero() * (width * 0.5);
        if side.length_squared() < 1e-12 {
            return;
        }
        self.push_polygon(out, &[a + side, b + side, b - side, a - side], slot, offset);
    }

    /// A crack as glass shows it: a dark line and a thin bright edge beside it, where the
    /// light catches the broken faces.
    fn push_crack(&self, out: &mut Layers, a: Vec2, b: Vec2, width: f32) {
        self.push_line(out, a, b, width, SLOT_DARK, 0.00035);
        let side = (b - a).perp().normalize_or_zero() * (width * 0.45);
        self.push_line(out, a + side, b + side, width * 0.35, SLOT_BRIGHT, 0.00055);
    }
}

/// Faces sorted by material slot as they are made, joined into one mesh at the end.
#[derive(Default)]
struct Layers {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    slots: [Vec<u32>; 4],
}

impl Layers {
    fn fan(&mut self, slot: u32, points: &[Vec3], normal: Vec3) {
        let base = self.positions.len() as u32;
        for p in points {
            self.positions.push(*p);
            self.normals.push(normal);
        }
        let list = &mut self.slots[slot.min(3) as usize];
        for i in 1..points.len() as u32 - 1 {
            list.extend([base, base + i, base + i + 1]);
        }
    }

    fn quad(&mut self, slot: u32, q: [Vec3; 4], normal: Vec3) {
        self.fan(slot, &q, normal);
    }

    fn vertices(&self) -> usize {
        self.positions.len()
    }

    fn finish(self) -> MeshData {
        let mut mesh = MeshData {
            uvs: vec![Vec2::ZERO; self.positions.len()],
            positions: self.positions,
            normals: self.normals,
            one_sided: false,
            ..Default::default()
        };
        for (slot, list) in self.slots.into_iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            let first = mesh.indices.len() as u32;
            mesh.ranges.push((first, list.len() as u32, slot as u32));
            mesh.indices.extend(list);
        }
        mesh
    }
}

/// How a pane breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glass {
    /// Laminated (a windscreen): a web of cracks round a crushed spot, held in the frame
    /// by its plastic layer.
    Laminated,
    /// Tempered (side and rear windows): it lets go all at once and crumbles into small
    /// cubes over the whole pane.
    Tempered,
}

/// The overlay of cracks on a broken pane: `pane` is the pane's mesh, `impact` where it was
/// hit (the mesh's frame), `energy` the blow's (J). Empty when the pane is no surface.
pub fn glass_crack_mesh(
    pane: &MeshData,
    seed: u32,
    impact: Vec3,
    energy: f32,
    glass: Glass,
) -> MeshData {
    let Some(pane) = Pane::around(pane, impact) else {
        return MeshData::default();
    };
    let mut out = Layers::default();
    let mut rng = Rng::new(seed);
    let strength = (energy.max(0.0) / 20_000.0).sqrt();
    match glass {
        Glass::Laminated => laminated(&pane, &mut out, &mut rng, strength),
        Glass::Tempered => tempered(&pane, &mut out, &mut rng, strength),
    }
    out.finish()
}

/// The spot the blow crushed: a frosted, ragged patch.
fn crushed_spot(pane: &Pane, out: &mut Layers, rng: &mut Rng, radius: f32) {
    let n = 14;
    let ring: Vec<Vec2> = (0..n)
        .map(|k| {
            let a = std::f32::consts::TAU * k as f32 / n as f32;
            Vec2::new(a.cos(), a.sin()) * radius * (0.7 + 0.45 * rng.f())
        })
        .collect();
    pane.push_polygon(out, &ring, SLOT_FROST, 0.0002);
}

fn laminated(pane: &Pane, out: &mut Layers, rng: &mut Rng, strength: f32) {
    let radius = (strength * 0.24).clamp(0.05, 1.2).min(pane.reach);
    if radius < 0.03 {
        return;
    }
    crushed_spot(pane, out, rng, (0.012 + strength * 0.012).min(0.06));
    // the rays out from the blow, each a little crooked, some forking
    let rays = (9.0 + strength * 2.5).round().clamp(9.0, 18.0) as usize;
    let mut ray_paths: Vec<Vec<Vec2>> = Vec::with_capacity(rays);
    for k in 0..rays {
        let base = std::f32::consts::TAU * (k as f32 + 0.5 * rng.s()) / rays as f32;
        let length = radius * (0.55 + 0.45 * rng.f());
        let segments = 6;
        let mut angle = base;
        let mut path = vec![Vec2::ZERO];
        for s in 1..=segments {
            angle += rng.s() * 0.12;
            let at = Vec2::new(angle.cos(), angle.sin()) * (length * s as f32 / segments as f32);
            path.push(at);
        }
        for w in path.windows(2) {
            let width = 0.0019 * (1.0 - w[0].length() / (radius * 1.4)).max(0.35);
            pane.push_crack(out, w[0], w[1], width);
        }
        if rng.f() < 0.4 {
            let from = path[segments / 2 + (rng.f() * 2.0) as usize];
            let turn = if rng.f() < 0.5 { 0.55 } else { -0.55 };
            let a = angle + turn;
            let to = from + Vec2::new(a.cos(), a.sin()) * radius * (0.15 + 0.2 * rng.f());
            pane.push_crack(out, from, to, 0.0013);
        }
        ray_paths.push(path);
    }
    // the rings between the rays: arcs that sag in towards the blow, as a web's do
    let rings = (2.0 + strength * 0.6).round().clamp(2.0, 4.0) as usize;
    // (a point a share of the way along a ray, between its corners)
    let along = |p: &Vec<Vec2>, f: f32| -> Vec2 {
        let x = f.clamp(0.0, 1.0) * (p.len() - 1) as f32;
        let i = (x.floor() as usize).min(p.len() - 2);
        p[i].lerp(p[i + 1], x - i as f32)
    };
    for ring in 0..rings {
        // (closer together near the blow, where a web's rings are)
        let at = ((ring + 1) as f32 / (rings + 1) as f32).powf(1.3);
        for k in 0..rays {
            if rng.f() > 0.85 {
                continue;
            }
            let (a, b) = (&ray_paths[k], &ray_paths[(k + 1) % rays]);
            let (pa, pb) = (
                along(a, at * (0.9 + 0.2 * rng.f())),
                along(b, at * (0.9 + 0.2 * rng.f())),
            );
            if pa.distance(pb) > radius * 0.9 {
                continue;
            }
            let mid = (pa + pb) * 0.5 * (0.84 + 0.08 * rng.f());
            let width = 0.0012 * (1.0 - at * 0.4);
            pane.push_crack(out, pa, mid, width);
            pane.push_crack(out, mid, pb, width);
        }
    }
    // a hard blow sends long stress cracks out to the pane's edge
    if strength > 2.0 {
        let long = ((strength - 2.0) * 1.2).round().clamp(1.0, 4.0) as usize;
        for _ in 0..long {
            let mut angle = std::f32::consts::TAU * rng.f();
            let mut at = Vec2::new(angle.cos(), angle.sin()) * radius * 0.8;
            let step = (pane.reach / 10.0).max(0.04);
            for _ in 0..12 {
                angle += rng.s() * 0.18;
                let next = at + Vec2::new(angle.cos(), angle.sin()) * step;
                pane.push_crack(out, at, next, 0.0011);
                at = next;
                if at.length() > pane.reach {
                    break;
                }
            }
        }
    }
}

fn tempered(pane: &Pane, out: &mut Layers, rng: &mut Rng, strength: f32) {
    // the whole pane goes milky with the crumbs' faces...
    let r = pane.reach * 1.5 + 0.1;
    pane.push_polygon(
        out,
        &[
            Vec2::new(-r, -r),
            Vec2::new(r, -r),
            Vec2::new(r, r),
            Vec2::new(-r, r),
        ],
        SLOT_FROST,
        0.00025,
    );
    // ...and a net of cracks over all of it: crumbs a few centimetres across, smaller
    // round the blow
    let reach = pane.reach.min(2.5);
    let cell = 0.05;
    let n = ((2.0 * reach / cell).ceil() as i32).clamp(2, 100);
    let at = |i: i32, j: i32, rng: &mut Rng| -> Vec2 {
        let p = Vec2::new(
            -reach + i as f32 * cell + rng.s() * cell * 0.32,
            -reach + j as f32 * cell + rng.s() * cell * 0.32,
        );
        // (drawn in towards the blow: the crumbs are smaller there)
        let d = p.length();
        p * (0.55 + 0.45 * (d / reach.max(1e-3)).min(1.0)).max(0.3)
    };
    let mut points = vec![Vec2::ZERO; ((n + 1) * (n + 1)) as usize];
    for j in 0..=n {
        for i in 0..=n {
            points[(j * (n + 1) + i) as usize] = at(i, j, rng);
        }
    }
    let inside = |p: Vec2| pane.tris.iter().any(|t| point_in_triangle(p, t.flat, 0.06));
    for j in 0..=n {
        for i in 0..=n {
            let p = points[(j * (n + 1) + i) as usize];
            if !inside(p) {
                continue;
            }
            if i < n {
                let q = points[(j * (n + 1) + i + 1) as usize];
                pane.push_line(out, p, q, 0.0009, SLOT_BRIGHT, 0.0004);
            }
            if j < n && rng.f() < 0.92 {
                let q = points[((j + 1) * (n + 1) + i) as usize];
                pane.push_line(out, p, q, 0.0009, SLOT_BRIGHT, 0.0004);
            }
            // (a crumb's diagonal now and then: the cubes are no grid)
            if i < n && j < n && rng.f() < 0.15 {
                let q = points[((j + 1) * (n + 1) + i + 1) as usize];
                pane.push_line(out, p, q, 0.0007, SLOT_DARK, 0.00035);
            }
        }
        if out.vertices() > 60_000 {
            break;
        }
    }
    crushed_spot(pane, out, rng, (0.02 + strength * 0.01).min(0.07));
}

fn point_in_triangle(p: Vec2, t: [Vec2; 3], margin: f32) -> bool {
    let cross = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
    let area = cross(t[0], t[1], t[2]);
    if area.abs() < 1e-8 {
        return false;
    }
    let s = area.signum();
    (0..3).all(|k| {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        cross(a, b, p) * s >= -margin * (b - a).length()
    })
}

/// A scratch along the paint, in the frame of the mesh it is drawn on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scratch {
    /// Where it starts and ends (near the surface: the contact with what it slid along).
    pub from: Vec3,
    pub to: Vec3,
    /// Out of the body at the scratch: the surface is looked for from this side.
    pub outward: Vec3,
    /// How wide the scraped band is (m).
    pub width: f32,
    pub seed: u32,
}

/// Where a ray first meets the outside of `mesh` (faces turned towards `outward`), and the
/// surface's normal there.
fn ray_surface(
    mesh: &MeshData,
    candidates: &[[u32; 3]],
    origin: Vec3,
    dir: Vec3,
    max_t: f32,
    outward: Vec3,
) -> Option<(Vec3, Vec3)> {
    let mut best: Option<(f32, Vec3)> = None;
    for t in candidates {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        let e1 = b - a;
        let e2 = c - a;
        let pv = dir.cross(e2);
        let det = e1.dot(pv);
        if det.abs() < 1e-9 {
            continue;
        }
        let inv = 1.0 / det;
        let tv = origin - a;
        let u = tv.dot(pv) * inv;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let qv = tv.cross(e1);
        let v = dir.dot(qv) * inv;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let dist = e2.dot(qv) * inv;
        if dist < 0.0 || dist > max_t || best.is_some_and(|b| dist >= b.0) {
            continue;
        }
        let n = t.map(|i| mesh.normals.get(i as usize).copied().unwrap_or(Vec3::ZERO));
        let mut normal = (n[0] * (1.0 - u - v) + n[1] * u + n[2] * v).normalize_or_zero();
        if normal.length_squared() < 0.5 {
            normal = e1.cross(e2).normalize_or_zero();
        }
        if normal.dot(outward) < 0.0 {
            // a face seen from behind: the cab's inner lining, not the paint
            if mesh.normals.is_empty() {
                normal = -normal;
            } else {
                continue;
            }
        }
        best = Some((dist, normal));
    }
    best.map(|(t, n)| (origin + dir * t, n))
}

/// The overlay of a scratch on `surface`: a faint scuffed band, a few fine score lines in it,
/// some bright (bare metal), some dark (gouged paint), and a dark rub mark 20 to 40 cm long
/// somewhere along it, each following the surface's curve. Empty where the scratch finds no
/// outside surface of the mesh.
pub fn scratch_mesh(surface: &MeshData, s: &Scratch) -> MeshData {
    let length = s.from.distance(s.to);
    let outward = s.outward.normalize_or_zero();
    if !(length > 0.02) || outward.length_squared() < 0.5 || !s.from.is_finite() {
        return MeshData::default();
    }
    let dir = (s.to - s.from) / length;
    let reach = 0.35f32;
    let (lo, hi) = (
        s.from.min(s.to) - Vec3::splat(reach + s.width),
        s.from.max(s.to) + Vec3::splat(reach + s.width),
    );
    let candidates: Vec<[u32; 3]> = surface
        .indices
        .chunks_exact(3)
        .filter_map(|t| {
            let t = [t[0], t[1], t[2]];
            let p = t.map(|i| surface.positions.get(i as usize).copied());
            let [Some(a), Some(b), Some(c)] = p else {
                return None;
            };
            let (tlo, thi) = (a.min(b).min(c), a.max(b).max(c));
            (tlo.cmple(hi).all() && thi.cmpge(lo).all()).then_some(t)
        })
        .collect();
    if candidates.is_empty() {
        return MeshData::default();
    }
    let step = 0.02f32;
    let samples = ((length / step).ceil() as usize + 1).min(240);
    let hits: Vec<Option<(Vec3, Vec3)>> = (0..samples)
        .map(|k| {
            let q = s.from + dir * (length * k as f32 / (samples - 1) as f32);
            ray_surface(
                surface,
                &candidates,
                q + outward * reach,
                -outward,
                2.0 * reach,
                outward,
            )
        })
        .collect();
    let mut rng = Rng::new(s.seed);
    let mut out = Layers::default();
    // (the band, then the score lines in it)
    let mut lines: Vec<(f32, f32, u32, f32, f32, f32)> =
        vec![(0.0, s.width, SLOT_FROST, 0.0, 1.0, 0.0011)];
    let count = 4 + (s.seed % 5) as usize;
    for k in 0..count {
        // (spread across the band, each a little off its even place)
        let even = (k as f32 + 0.5) / count as f32 - 0.5;
        let offset = s.width * (0.85 * even + 0.08 * rng.s());
        let width = 0.0012 + 0.003 * rng.f() * (s.width / 0.05).clamp(0.4, 1.5);
        let slot = if k % 3 == 2 { SLOT_DARK } else { SLOT_BRIGHT };
        let start = 0.18 * rng.f();
        let end = 1.0 - 0.18 * rng.f();
        lines.push((offset, width, slot, start, end, 0.0014 + 0.0001 * k as f32));
    }
    // (thin see-through streaks one over another: dark in the middle, ragged at the edges)
    let rub = ((0.2 + 0.2 * rng.f()) / length).min(1.0);
    let rub_start = (1.0 - rub) * rng.f();
    let rub_width = 0.06 + 0.06 * rng.f();
    let streaks = 22 + (rng.f() * 14.0) as usize;
    for k in 0..streaks {
        let offset = rub_width * 0.25 * (rng.s() + rng.s());
        let width = 0.005 + 0.022 * rng.f();
        let start = rub_start + rub * 0.45 * rng.f();
        let end = rub_start + rub * (1.0 - 0.45 * rng.f());
        lines.push((
            offset,
            width,
            SLOT_RUB,
            start,
            end,
            0.002 + 0.00005 * k as f32,
        ));
    }
    for (offset, width, slot, start, end, lift) in lines {
        let wobble_seed = rng.0;
        let mut prev: Option<(Vec3, Vec3, f32)> = None;
        for k in 0..samples {
            let t = k as f32 / (samples - 1) as f32;
            let Some((p, n)) = hits[k].filter(|_| t >= start && t <= end) else {
                prev = None;
                continue;
            };
            let side = n.cross(dir).normalize_or_zero();
            if side.length_squared() < 0.5 {
                prev = None;
                continue;
            }
            let taper = ((t - start) / 0.08).min((end - t) / 0.08).clamp(0.15, 1.0);
            // (a hand's breadth of drift over the length, not a snake)
            let wobble = noise(Vec3::new(t * length * 2.5, offset * 40.0, 0.0), wobble_seed)
                * (width * 0.6).min(0.003);
            let centre = p + side * (offset + wobble) + n * lift;
            let half = side * (width * taper * 0.5);
            if let Some((pc, ph, _)) = prev {
                let quad = [pc - ph, centre - half, centre + half, pc + ph];
                out.quad(slot, quad, n);
            }
            prev = Some((centre, half, t));
            if out.vertices() > 40_000 {
                break;
            }
        }
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad_pane(half: f32, cells: usize) -> MeshData {
        let mut m = MeshData::default();
        for j in 0..=cells {
            for i in 0..=cells {
                let x = -half + 2.0 * half * i as f32 / cells as f32;
                let z = -half + 2.0 * half * j as f32 / cells as f32;
                m.positions.push(Vec3::new(x, 0.0, z));
                m.normals.push(-Vec3::Y);
                m.uvs.push(Vec2::ZERO);
            }
        }
        let w = cells as u32 + 1;
        for j in 0..cells as u32 {
            for i in 0..cells as u32 {
                let a = j * w + i;
                m.indices.extend([a, a + 1, a + w + 1, a, a + w + 1, a + w]);
            }
        }
        m.ranges.push((0, m.indices.len() as u32, 0));
        m
    }

    #[test]
    fn a_dent_pushes_the_panel_in_round_the_blow_and_not_beyond() {
        let mut m = quad_pane(1.0, 40);
        let rest = m.clone();
        let dent = Dent {
            point: Vec3::new(0.0, 0.0, 0.0),
            push: Vec3::Y,
            depth: 0.1,
            radius: 0.5,
            max_depth: 0.35,
            seed: 3,
            keep: None,
        };
        assert!(apply_dent(&mut m, Some(&rest), &dent));
        let centre = m.positions[20 * 41 + 20];
        assert!(centre.y > 0.07 && centre.y < 0.14, "{centre:?}");
        // a corner, a metre and more away, stays
        assert_eq!(m.positions[0], rest.positions[0]);
        assert_eq!(m.normals[0], rest.normals[0]);
        // the hollow is smooth: no vertex goes further than the cap
        for (p, r) in m.positions.iter().zip(&rest.positions) {
            assert!(p.distance(*r) <= 0.35 + 1e-5);
        }
    }

    #[test]
    fn blows_add_up_but_stop_at_the_greatest_depth() {
        let mut m = quad_pane(1.0, 20);
        let rest = m.clone();
        let dent = Dent {
            point: Vec3::ZERO,
            push: Vec3::Y,
            depth: 0.2,
            radius: 0.6,
            max_depth: 0.3,
            seed: 1,
            keep: None,
        };
        for _ in 0..5 {
            apply_dent(&mut m, Some(&rest), &dent);
        }
        let centre = m.positions[10 * 21 + 10];
        assert!((centre.y - 0.3).abs() < 1e-3, "{centre:?}");
    }

    #[test]
    fn no_number_of_blows_pushes_a_panel_into_the_drivers_place() {
        // the panel's frame stands two metres up the vehicle, the driver's place 12 cm behind it
        let to_vehicle = Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0));
        let keep = KeepOut {
            to_vehicle,
            lo: Vec3::new(-0.4, 0.12, 1.6),
            hi: Vec3::new(0.4, 1.0, 2.4),
        };
        let mut panel = quad_pane(1.0, 40);
        let rest = panel.clone();
        let mut wheel = quad_pane(0.25, 8);
        for p in &mut wheel.positions {
            p.y += 0.3;
        }
        let round = wheel.clone();
        for seed in 0..10 {
            let dent = Dent {
                point: Vec3::new(0.05 * seed as f32 - 0.2, 0.0, 0.0),
                push: Vec3::Y,
                depth: 0.35,
                radius: 1.6,
                max_depth: 0.35,
                seed,
                keep: Some(keep),
            };
            apply_dent(&mut panel, Some(&rest), &dent);
            assert!(!apply_dent(&mut wheel, Some(&round), &dent));
        }
        assert_eq!(wheel.positions, round.positions);
        let deep = |k: usize| panel.positions[k].distance(rest.positions[k]);
        let middle = deep(20 * 41 + 20);
        assert!(middle > 0.1 && middle <= 0.1201, "{middle}");
        assert!(deep(20 * 41 + 38) > 0.3, "beside the driver it goes in");
        assert!(panel.positions.iter().all(|p| {
            let q = to_vehicle.transform_point3(*p);
            !(q.cmpgt(keep.lo + 1e-3).all() && q.cmplt(keep.hi - 1e-3).all())
        }));
    }

    #[test]
    fn the_same_field_moves_two_meshes_alike_at_a_seam() {
        let dent = Dent {
            point: Vec3::ZERO,
            push: Vec3::Y,
            depth: 0.15,
            radius: 0.8,
            max_depth: 0.35,
            seed: 9,
            keep: None,
        };
        let p = Vec3::new(0.31, 0.0, 0.12);
        assert_eq!(dent_offset(&dent, p), dent_offset(&dent, p));
        assert_eq!(dent_offset(&dent, Vec3::new(0.9, 0.0, 0.0)), Vec3::ZERO);
    }

    fn within_pane(mesh: &MeshData, half: f32) -> bool {
        mesh.positions.iter().all(|p| {
            p.is_finite()
                && p.x.abs() <= half + 1e-3
                && p.z.abs() <= half + 1e-3
                && p.y.abs() < 0.002
        })
    }

    #[test]
    fn a_windscreen_cracks_in_a_web_that_grows_with_the_blow() {
        let pane = quad_pane(0.8, 2);
        let impact = Vec3::new(0.1, 0.0, -0.2);
        let light = glass_crack_mesh(&pane, 7, impact, 20_000.0, Glass::Laminated);
        let heavy = glass_crack_mesh(&pane, 7, impact, 300_000.0, Glass::Laminated);
        for m in [&light, &heavy] {
            assert!(!m.indices.is_empty());
            assert!(within_pane(m, 0.8));
            assert_eq!(m.indices.len() % 3, 0);
            assert!(m.ranges.iter().all(|r| r.1 % 3 == 0 && r.2 <= SLOT_FROST));
        }
        let radius = |m: &MeshData| {
            m.positions
                .iter()
                .map(|p| Vec2::new(p.x - impact.x, p.z - impact.z).length())
                .fold(0.0f32, f32::max)
        };
        assert!(radius(&heavy) > radius(&light));
        // the same seed, the same cracks
        assert_eq!(
            glass_crack_mesh(&pane, 7, impact, 20_000.0, Glass::Laminated).positions,
            light.positions
        );
    }

    #[test]
    fn a_side_window_crumbles_all_over() {
        let pane = quad_pane(0.6, 1);
        let m = glass_crack_mesh(
            &pane,
            3,
            Vec3::new(0.5, 0.0, 0.5),
            30_000.0,
            Glass::Tempered,
        );
        assert!(within_pane(&m, 0.6));
        // the net reaches the far corner from the blow
        assert!(m.positions.iter().any(|p| p.x < -0.45 && p.z < -0.45));
        assert!(m.ranges.iter().any(|r| r.2 == SLOT_FROST));
    }

    #[test]
    fn passing_over_far_triangles_changes_no_crack() {
        let mesh = quad_pane(0.6, 8);
        let near = Pane::around(&mesh, Vec3::new(0.3, 0.0, -0.2)).unwrap();
        let mut all = Pane::around(&mesh, Vec3::new(0.3, 0.0, -0.2)).unwrap();
        for t in &mut all.tris {
            t.bounds = (Vec2::splat(f32::MIN), Vec2::splat(f32::MAX));
        }
        let shatter = |pane: &Pane| {
            let mut out = Layers::default();
            tempered(pane, &mut out, &mut Rng::new(5), 1.2);
            out.finish()
        };
        let (near, all) = (shatter(&near), shatter(&all));
        assert!(near.positions == all.positions && near.indices == all.indices);
    }

    #[test]
    fn only_the_window_that_was_hit_breaks_and_falls_out() {
        // two windows in one mesh, a gap between them
        let mut m = quad_pane(0.5, 2);
        let mut other = quad_pane(0.5, 2);
        for p in &mut other.positions {
            p.x += 1.2;
        }
        let base = m.positions.len() as u32;
        m.positions.extend(other.positions);
        m.normals.extend(other.normals);
        m.uvs.extend(other.uvs);
        m.indices.extend(other.indices.iter().map(|i| i + base));
        m.ranges = vec![(0, m.indices.len() as u32, 0)];
        let hit = Vec3::new(1.3, 0.0, 0.1);
        assert_eq!(pane_island(&m, hit).len(), 8);
        let cracks = glass_crack_mesh(&m, 1, hit, 30_000.0, Glass::Tempered);
        assert!(
            cracks.positions.iter().all(|p| p.x > 0.69),
            "the other window stays whole"
        );
        let left = without_pane(&m, hit);
        assert_eq!(left.indices.len(), 24);
        assert!(left.indices.iter().all(|&i| i < base));
        assert_eq!(left.ranges, [(0, 24, 0)]);
    }

    #[test]
    fn a_scratch_follows_the_outside_of_a_curved_panel() {
        // a cylinder's side (radius 1, axis z), its outside facing out
        let mut m = MeshData::default();
        let (rings, segs) = (8u32, 32u32);
        for j in 0..=rings {
            for i in 0..=segs {
                let a = -0.8 + 1.6 * i as f32 / segs as f32;
                let z = j as f32 * 0.25;
                m.positions.push(Vec3::new(a.cos(), a.sin(), z));
                m.normals.push(Vec3::new(a.cos(), a.sin(), 0.0));
                m.uvs.push(Vec2::ZERO);
            }
        }
        let w = segs + 1;
        for j in 0..rings {
            for i in 0..segs {
                let a = j * w + i;
                m.indices.extend([a, a + 1, a + w + 1, a, a + w + 1, a + w]);
            }
        }
        let s = Scratch {
            from: Vec3::new(1.05, -0.5, 1.0),
            to: Vec3::new(1.05, 0.5, 1.0),
            outward: Vec3::X,
            width: 0.04,
            seed: 11,
        };
        let out = scratch_mesh(&m, &s);
        assert!(!out.indices.is_empty());
        for p in &out.positions {
            let r = Vec2::new(p.x, p.y).length();
            assert!((r - 1.0).abs() < 0.01, "{p:?} off the surface ({r})");
        }
        // from inside the shell nothing is found
        let inside = Scratch {
            outward: -Vec3::X,
            from: Vec3::new(0.5, -0.2, 1.0),
            to: Vec3::new(0.5, 0.2, 1.0),
            ..s
        };
        assert!(scratch_mesh(&m, &inside).indices.is_empty());
    }

    #[test]
    fn a_scratch_carries_one_dark_rub_mark_of_20_to_40_cm() {
        let m = quad_pane(1.0, 20);
        let mut lengths = Vec::new();
        for seed in 1..40 {
            let s = Scratch {
                from: Vec3::new(-0.5, 0.0, 0.0),
                to: Vec3::new(0.5, 0.0, 0.0),
                outward: -Vec3::Y,
                width: 0.04,
                seed: seed * 0x9e37,
            };
            let out = scratch_mesh(&m, &s);
            let &(first, count, _) = out.ranges.iter().find(|r| r.2 == SLOT_RUB).unwrap();
            let rub = &out.indices[first as usize..(first + count) as usize];
            let at = |i: &u32| out.positions[*i as usize];
            let (lo, hi) = rub.iter().map(at).fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
            let size = hi - lo;
            assert!((0.12..=0.41).contains(&size.x), "{size:?}");
            assert!((0.03..=0.15).contains(&size.z), "{size:?}");
            lengths.push(size.x);
        }
        let (short, long) = lengths
            .iter()
            .fold((f32::MAX, 0.0f32), |(a, b), &l| (a.min(l), b.max(l)));
        assert!(long - short > 0.08, "all alike: {short} {long}");
    }
}
