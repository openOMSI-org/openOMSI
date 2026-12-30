//! The geometry of collision damage (openOMSI's realistic damage): the dents pushed into a
//! body mesh, the cracks laid over a broken pane and the scratches laid over the paint.
//! Shared by both renderers; the simulation decides what is hit and how hard
//! (`omsi_sim::vehicle::damage`).
//!
//! Every piece is a pure function of the mesh it lies on and a seed, so that a car hit in a
//! replay or seen by a LAN guest gets the same damage.

use crate::MeshData;
use glam::{Mat4, Vec2, Vec3};

mod glass;
mod scuff;
pub use glass::glass_rim_mesh;
pub use scuff::{Scuff, scuff_mesh};

/// Material slots of a crack or scratch overlay (`ranges`' third field; the last is a
/// scratch's rub mark, or the crumbs of a broken pane that catch the light).
pub const SLOT_DARK: u32 = 0;
pub const SLOT_BRIGHT: u32 = 1;
pub const SLOT_FROST: u32 = 2;
pub const SLOT_RUB: u32 = 3;
pub const SLOT_GLINT: u32 = 3;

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

fn in_triangle(p: Vec2, t: [Vec2; 3]) -> bool {
    let side = |a: Vec2, b: Vec2| (b - a).perp_dot(p - a);
    let sides = [side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0])];
    sides.iter().all(|s| *s > 0.0) || sides.iter().all(|s| *s < 0.0)
}

/// `polygon` cut to `triangle`, left in `clipped` (`input`: room to work in).
fn clip_polygon_to_triangle(
    polygon: &[Vec2],
    triangle: [Vec2; 3],
    clipped: &mut Vec<Vec2>,
    input: &mut Vec<Vec2>,
) {
    clipped.clear();
    let orientation = (triangle[1] - triangle[0])
        .perp_dot(triangle[2] - triangle[0])
        .signum();
    if orientation == 0.0 {
        return;
    }
    clipped.extend_from_slice(polygon);
    for edge in 0..3 {
        if clipped.is_empty() {
            break;
        }
        let a = triangle[edge];
        let b = triangle[(edge + 1) % 3];
        let dist = |p: Vec2| (b - a).perp_dot(p - a) * orientation;
        std::mem::swap(clipped, input);
        clipped.clear();
        let mut prev = *input.last().expect("non-empty polygon");
        let mut prev_d = dist(prev);
        for &cur in input.iter() {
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
    /// Which way along `normal` its overlays lie off it (1 or -1).
    side: f32,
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

type Bounds = (Vec3, Vec3);

#[derive(Clone, Copy)]
struct Face {
    corners: [Vec3; 3],
    normal: Vec3,
    /// The way it is seen from: the vertices' normal, which its winding may run against.
    seen: Vec3,
    slot: u32,
}

/// A mesh's triangles.
struct Faces {
    /// (None for one with no size)
    tris: Vec<Option<Face>>,
}

/// Which triangles of one material meet at each corner: a list for each place, in one array.
struct Joints {
    /// Each triangle's three places (`NONE` for one left out).
    places: Vec<[u32; 3]>,
    /// Each place's last corner (three to a triangle), and the one before each corner.
    last: Vec<u32>,
    before: Vec<u32>,
}

const NONE: u32 = u32::MAX;

/// Standard hashing took 20 ms of the frame of a blow on a phone.
#[derive(Default)]
struct PlaceHasher(u64);

impl std::hash::Hasher for PlaceHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u32(b.into());
        }
    }

    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(v)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_i32(&mut self, v: i32) {
        self.write_u32(v as u32);
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

impl Faces {
    // (corners joined by where they are, to the millimetre: a pane's triangles may each
    // have their own vertices)
    fn corner(p: Vec3) -> glam::IVec3 {
        (p * 1000.0).round().as_ivec3()
    }

    fn of(mesh: &MeshData) -> Faces {
        let mut tris = vec![None; mesh.indices.len() / 3];
        for &(first, count, slot) in &mesh.ranges {
            for i in (first as usize / 3)..((first + count) as usize / 3).min(tris.len()) {
                let corners = &mesh.indices[i * 3..i * 3 + 3];
                tris[i] = tri(mesh, corners).and_then(|c| {
                    let normal = (c[1] - c[0]).cross(c[2] - c[0]).normalize_or_zero();
                    (normal.length_squared() > 0.5).then_some(Face {
                        corners: c,
                        normal,
                        seen: *mesh.normals.get(corners[0] as usize).unwrap_or(&normal),
                        slot,
                    })
                });
            }
        }
        Faces { tris }
    }

    /// The joints of the triangles that pass `keep`: those of a whole body take too long.
    fn joints(&self, keep: impl Fn(&Face) -> bool) -> Joints {
        let mut known = std::collections::HashMap::<
            _,
            u32,
            std::hash::BuildHasherDefault<PlaceHasher>,
        >::default();
        let mut joints = Joints {
            places: vec![[NONE; 3]; self.tris.len()],
            last: Vec::new(),
            before: vec![NONE; self.tris.len() * 3],
        };
        for (i, t) in self.tris.iter().enumerate() {
            for t in t.iter().filter(|t| keep(t)) {
                for (k, p) in t.corners.into_iter().enumerate() {
                    let new = joints.last.len() as u32;
                    let place = *known.entry((Self::corner(p), t.slot)).or_insert(new);
                    if place == new {
                        joints.last.push(NONE);
                    }
                    let corner = i * 3 + k;
                    joints.places[i][k] = place;
                    joints.before[corner] =
                        std::mem::replace(&mut joints.last[place as usize], corner as u32);
                }
            }
        }
        joints
    }

    /// The point of triangle `i` nearest to `point`, and how far that is (squared).
    fn distance(&self, i: usize, point: Vec3) -> Option<(f32, usize, Vec3)> {
        let [a, b, c] = self.tris[i]?.corners;
        let on = closest_point_on_triangle(point, a, b, c);
        Some((on.distance_squared(point), i, on))
    }

    fn nearest(
        &self,
        among: impl Iterator<Item = usize>,
        point: Vec3,
    ) -> Option<(f32, usize, Vec3)> {
        among
            .filter_map(|i| self.distance(i, point))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The triangles joined to `seed`, corner by corner, that face much the same way.
    fn island(&self, joints: &Joints, seed: usize) -> Vec<usize> {
        let Some(Face { normal: facing, .. }) = self.tris[seed] else {
            return Vec::new();
        };
        let mut seen = vec![false; self.tris.len()];
        seen[seed] = true;
        let mut island = vec![seed];
        let mut k = 0;
        while k < island.len() {
            let places = joints.places[island[k]];
            k += 1;
            for place in places.into_iter().filter(|&p| p != NONE) {
                let mut corner = joints.last[place as usize];
                while corner != NONE {
                    let j = corner as usize / 3;
                    corner = joints.before[corner as usize];
                    let alike = |t: Face| t.normal.dot(facing).abs() >= 0.7;
                    if !seen[j] && self.tris[j].is_some_and(alike) {
                        seen[j] = true;
                        island.push(j);
                    }
                }
            }
        }
        island.sort_unstable();
        island
    }

    fn bounds(&self, island: &[usize]) -> Bounds {
        let corners = island.iter().filter_map(|&i| self.tris[i]);
        corners.flat_map(|t| t.corners).fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        )
    }

    /// The sheets of the pane whose island is `own`, that one first: a window is often drawn
    /// as its glass, the print on it, the rain and its inner face, one just over another.
    fn sheets(&self, own: Vec<usize>) -> Vec<Vec<usize>> {
        let (lo, hi) = self.bounds(&own);
        // (one that runs on outside the pane's box is no sheet of it, and is seen to)
        let joints = self.joints(|t| {
            let [a, b, c] = t.corners;
            a.min(b).min(c).cmple(hi + 0.03).all() && a.max(b).max(c).cmpge(lo - 0.03).all()
        });
        let mut seen = vec![false; self.tris.len()];
        own.iter().for_each(|&i| seen[i] = true);
        let mut sheets = vec![own];
        for (i, t) in self.tris.iter().enumerate() {
            let inside = |p: Vec3| p.cmpge(lo - 0.03).all() && p.cmple(hi + 0.03).all();
            if seen[i] || !t.is_some_and(|t| t.corners.into_iter().all(inside)) {
                continue;
            }
            let island = self.island(&joints, i);
            island.iter().for_each(|&i| seen[i] = true);
            let (a, b) = self.bounds(&island);
            if a.distance(lo) < 0.03 && b.distance(hi) < 0.03 {
                sheets.push(island);
            }
        }
        sheets
    }

    /// The sheets of the pane triangle `seed` is of.
    fn pane(&self, seed: usize) -> Vec<Vec<usize>> {
        let slot = self.tris[seed].map(|t| t.slot);
        let joints = self.joints(|t| Some(t.slot) == slot);
        self.sheets(self.island(&joints, seed))
    }
}

/// The triangles (by their first index's place in `indices`, divided by 3) of the pane
/// round `point`: the triangle nearest to it and those joined to it, corner by corner, that
/// face much the same way, with every sheet lying on them. A bus's windows are often one mesh:
/// each is a pane of its own.
pub fn pane_island(mesh: &MeshData, point: Vec3) -> Vec<usize> {
    let faces = Faces::of(mesh);
    let nearest = faces.nearest(0..faces.tris.len(), point);
    let mut island = nearest.map_or_else(Vec::new, |n| faces.pane(n.1).concat());
    island.sort_unstable();
    island
}

/// A pane of a mesh a blow reached.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StruckPane {
    /// The point of the pane nearest to the blow, just inside its edge.
    pub point: Vec3,
    /// The pane's least and greatest corner.
    pub bounds: (Vec3, Vec3),
}

/// The panes of `mesh` (faces of the materials `slots`, or of any) a blow at `point` reaches,
/// the nearest first: that one up to half a metre beyond `radius` (a blow lies on the body's
/// box, a curved pane well inside it), and the others within it. Strips too narrow for a
/// window only count alone.
pub fn panes_near(
    mesh: &MeshData,
    slots: Option<&[u32]>,
    point: Vec3,
    radius: f32,
) -> Vec<StruckPane> {
    let faces = Faces::of(mesh);
    let glass = |t: Face| slots.is_none_or(|s| s.contains(&t.slot));
    let mut near: Vec<_> = (0..faces.tris.len())
        .filter(|&i| faces.tris[i].is_some_and(glass))
        .filter_map(|i| faces.distance(i, point))
        .filter(|n| n.0 <= (radius + 0.5).powi(2))
        .collect();
    if near.is_empty() {
        return Vec::new();
    }
    let joints = faces.joints(|t| glass(*t));
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut taken = vec![false; faces.tris.len()];
    let (mut panes, mut strip) = (Vec::new(), None);
    for (distance, seed, on) in near {
        if !panes.is_empty() && distance > radius * radius {
            break;
        }
        if taken[seed] {
            continue;
        }
        let own = faces.island(&joints, seed);
        // (the end of a windscreen that curves round the corner is no pane of its own)
        let part_of_another = own.iter().any(|&i| taken[i]);
        for &i in &own {
            taken[i] = true;
        }
        if part_of_another {
            continue;
        }
        let [a, b, c] = faces.tris[seed].expect("a triangle with a size").corners;
        let pane = StruckPane {
            point: on.lerp((a + b + c) / 3.0, 0.02),
            bounds: faces.bounds(&own),
        };
        let mut size = (pane.bounds.1 - pane.bounds.0).to_array();
        size.sort_by(f32::total_cmp);
        if size[1] >= 0.2 {
            for i in faces.sheets(own).concat() {
                taken[i] = true;
            }
            panes.push(pane);
        } else {
            strip.get_or_insert(pane);
        }
    }
    if panes.is_empty() {
        panes.extend(strip);
    }
    panes
}

/// `mesh` without the triangles `island` (see [`pane_island`]) of `whole`, the mesh before any
/// pane fell out of it: a pane that falls. None if it is already gone.
pub fn without_pane(mesh: &MeshData, whole: &MeshData, island: &[usize]) -> Option<MeshData> {
    let gone: std::collections::HashSet<&[u32]> = (island.iter())
        .filter_map(|&t| whole.indices.get(t * 3..t * 3 + 3))
        .collect();
    let mut out = MeshData {
        indices: Vec::with_capacity(mesh.indices.len()),
        ranges: Vec::with_capacity(mesh.ranges.len()),
        ..mesh.clone()
    };
    for &(first, count, slot) in &mesh.ranges {
        let start = out.indices.len() as u32;
        for t in (first as usize / 3)..((first + count) as usize / 3) {
            let corners = &mesh.indices[t * 3..t * 3 + 3];
            if !gone.contains(corners) {
                out.indices.extend_from_slice(corners);
            }
        }
        let n = out.indices.len() as u32 - start;
        if n > 0 {
            out.ranges.push((start, n, slot));
        }
    }
    (out.indices.len() < mesh.indices.len()).then_some(out)
}

impl Pane {
    /// The pane round `impact` as cracks are laid on it: on each side it is seen from, over
    /// the outermost of its sheets, which would cover them.
    fn sides(mesh: &MeshData, impact: Vec3) -> Vec<Pane> {
        let faces = Faces::of(mesh);
        let Some((_, seed, on)) = faces.nearest(0..faces.tris.len(), impact) else {
            return Vec::new();
        };
        let Some(Face { normal, .. }) = faces.tris[seed] else {
            return Vec::new();
        };
        let sheets: Vec<_> = (faces.pane(seed).into_iter())
            .filter_map(|s| {
                let (_, i, at) = faces.nearest(s.iter().copied(), on)?;
                let to_normal = faces.tris[i]?.seen.dot(normal) >= 0.0;
                Some(((at - on).dot(normal), to_normal, s, at))
            })
            .collect();
        [(normal, true), (-normal, false)]
            .into_iter()
            .filter(|(_, side)| sheets.iter().any(|s| s.1 == *side))
            .filter_map(|(way, side)| {
                let far = |offset: f32| if side { offset } else { -offset };
                let outermost = sheets.iter().max_by(|a, b| far(a.0).total_cmp(&far(b.0)));
                let (_, _, sheet, at) = outermost?;
                Some(Pane::of(&faces, sheet, *at)?.facing(way))
            })
            .collect()
    }

    /// The same pane with what is laid on it on the side towards `way`.
    fn facing(mut self, way: Vec3) -> Pane {
        self.side = if self.normal.dot(way) < 0.0 {
            -1.0
        } else {
            1.0
        };
        self
    }

    fn of(faces: &Faces, island: &[usize], impact: Vec3) -> Option<Pane> {
        let (_, seed, origin) = faces.nearest(island.iter().copied(), impact)?;
        let facing = faces.tris[seed]?.normal;
        // the way the glass faces round the blow: the nearest triangle may be its bevelled edge
        let normal = (island.iter().filter_map(|&k| faces.tris[k]))
            .map(|t| {
                let [a, b, c] = t.corners;
                let away = closest_point_on_triangle(origin, a, b, c).distance_squared(origin);
                let weight = (b - a).cross(c - a).length() / (0.05 + away);
                t.normal * weight * t.normal.dot(facing).signum()
            })
            .sum::<Vec3>()
            .normalize_or(facing);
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
        let tris: Vec<PaneTri> = island
            .iter()
            .filter_map(|&k| {
                let Face {
                    corners: [a, b, c],
                    normal: n,
                    ..
                } = faces.tris[k]?;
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
            side: 1.0,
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
        on_frame + self.normal * (lift + offset * self.side)
    }

    /// A polygon of the flat frame clipped to the pane and added as faces of `slot`.
    fn push_polygon(&self, out: &mut Layers, polygon: &[Vec2], slot: u32, offset: f32) {
        let (lo, hi) = polygon.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(*p), hi.max(*p)),
        );
        let [mut cut, mut spare] = std::mem::take(&mut out.room);
        for t in &self.tris {
            if lo.cmpgt(t.bounds.1).any() || hi.cmplt(t.bounds.0).any() {
                continue;
            }
            // (most crumbs lie in one triangle of a pane: nothing to clip)
            let clipped = if polygon.iter().all(|p| in_triangle(*p, t.flat)) {
                polygon
            } else {
                clip_polygon_to_triangle(polygon, t.flat, &mut cut, &mut spare);
                &cut[..]
            };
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
            let points = clipped.iter().map(|p| self.lift(t, *p, offset));
            out.fan(slot, points, t.normal);
        }
        out.room = [cut, spare];
    }

    /// A crack line from `a` to `b` (flat frame) `width` wide.
    fn push_line(&self, out: &mut Layers, a: Vec2, b: Vec2, width: f32, slot: u32, offset: f32) {
        let side = (b - a).perp().normalize_or_zero() * (width * 0.5);
        if side.length_squared() < 1e-12 {
            return;
        }
        self.push_polygon(out, &[a + side, b + side, b - side, a - side], slot, offset);
    }

    /// A crack as glass shows it: a line that catches the light (`lit`), or a dark one with
    /// a thin bright edge.
    fn push_crack(&self, out: &mut Layers, a: Vec2, b: Vec2, width: f32, lit: bool) {
        if lit {
            self.push_line(out, a, b, width, SLOT_BRIGHT, 0.00055);
            return;
        }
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
    /// Lists used again for each polygon cut: a pane has thousands.
    room: [Vec<Vec2>; 2],
}

/// What `lay` puts on each side of the pane round `impact`, as one mesh.
fn lay_on_sides(
    mesh: &MeshData,
    impact: Vec3,
    lay: impl Fn(&Pane, &mut Layers) + Sync,
) -> MeshData {
    let sides = Pane::sides(mesh, impact).into_iter();
    let mut sides: Vec<_> = sides.map(|s| (s, Layers::default())).collect();
    let helpers = sides.len().saturating_sub(1);
    omsi_cfg::par::frame_each(&mut sides, helpers, |(side, out)| lay(side, out));
    let mut sides = sides.into_iter().map(|(_, out)| out);
    let mut all = sides.next().unwrap_or_default();
    sides.for_each(|out| all.append(out));
    all.finish()
}

impl Layers {
    fn append(&mut self, other: Layers) {
        let base = self.positions.len() as u32;
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        for (own, more) in self.slots.iter_mut().zip(other.slots) {
            own.extend(more.into_iter().map(|i| base + i));
        }
    }

    fn fan(&mut self, slot: u32, points: impl Iterator<Item = Vec3>, normal: Vec3) {
        let base = self.positions.len() as u32;
        self.positions.extend(points);
        self.normals.resize(self.positions.len(), normal);
        let list = &mut self.slots[slot.min(3) as usize];
        for i in 1..self.positions.len() as u32 - base - 1 {
            list.extend([base, base + i, base + i + 1]);
        }
    }

    fn quad(&mut self, slot: u32, q: [Vec3; 4], normal: Vec3) {
        self.fan(slot, q.into_iter(), normal);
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
    let strength = (energy.max(0.0) / 20_000.0).sqrt();
    lay_on_sides(pane, impact, |side, out| match glass {
        Glass::Laminated => glass::laminated(side, out, &mut Rng::new(seed), strength),
        Glass::Tempered => glass::tempered(side, out, seed, strength),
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
            assert!(m.ranges.iter().all(|r| r.1 % 3 == 0 && r.2 <= SLOT_GLINT));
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

    /// Panes a metre wide in the plane y = 0, the middle of each at `middles`, in one mesh.
    fn panes_at(middles: &[f32]) -> MeshData {
        let mut m = MeshData::default();
        for x in middles {
            let pane = quad_pane(0.5, 2);
            let base = m.positions.len() as u32;
            m.positions
                .extend(pane.positions.iter().map(|p| *p + Vec3::X * *x));
            m.normals.extend(pane.normals);
            m.uvs.extend(pane.uvs);
            m.indices.extend(pane.indices.iter().map(|i| i + base));
        }
        m.ranges = vec![(0, m.indices.len() as u32, 0)];
        m
    }

    #[test]
    fn a_blow_reaches_the_nearest_pane_and_those_within_its_radius() {
        let m = panes_at(&[0.0, 1.1, 2.2]);
        let middles = |x: f32, radius: f32| {
            let struck = panes_near(&m, None, Vec3::new(x, 0.0, 0.1), radius);
            for p in &struck {
                let on = pane_island(&m, p.point);
                assert!(on.iter().all(|t| {
                    let x = m.positions[m.indices[t * 3] as usize].x;
                    (p.bounds.0.x..=p.bounds.1.x).contains(&x)
                }));
            }
            (struck.iter().map(|p| (p.bounds.0.x + p.bounds.1.x) * 0.5))
                .map(|x| (x * 10.0).round() as i32)
                .collect::<Vec<_>>()
        };
        assert_eq!(middles(0.54, 0.6), [0, 11]);
        assert_eq!(middles(1.2, 0.3), [11]);
        assert_eq!(middles(1.2, 1.5), [11, 22, 0]);
        assert_eq!(middles(-1.2, 0.3), [0]);
        assert!(middles(-4.0, 0.6).is_empty());
    }

    #[test]
    fn the_glass_of_a_door_breaks_without_its_frame() {
        // two panels side by side with common corners: the glass and the sheet metal
        let mut m = panes_at(&[0.0, 1.0]);
        m.ranges = vec![(0, 24, 4), (24, 24, 7)];
        let hit = Vec3::new(0.9, 0.0, 0.0);
        let struck = panes_near(&m, Some(&[4]), hit, 1.0);
        assert_eq!(struck.len(), 1);
        assert!(struck[0].bounds.1.x < 0.51);
        let left = without_pane(&m, &m, &pane_island(&m, struck[0].point)).unwrap();
        assert_eq!(left.ranges, [(0, 24, 7)]);
    }

    #[test]
    fn the_sheets_a_window_is_drawn_with_are_one_pane() {
        // the glass, the print and the rain on it, and another window beside them
        let mut m = panes_at(&[0.0, 0.0, 0.0, 1.2]);
        for (k, p) in m.positions.iter_mut().enumerate() {
            p.y = [0.0, 0.0007, 0.0014, 0.0][k / 9];
        }
        m.normals[..9].fill(Vec3::Y);
        m.ranges = vec![(0, 24, 0), (24, 24, 2), (48, 24, 5), (72, 24, 0)];
        let struck = panes_near(&m, Some(&[0]), Vec3::new(0.3, 0.02, 0.0), 0.2);
        assert_eq!(struck.len(), 1);
        let cracks = glass_crack_mesh(&m, 1, struck[0].point, 60_000.0, Glass::Tempered);
        let above = cracks.positions.iter().filter(|p| p.y > 0.0014).count();
        let below = cracks.positions.iter().filter(|p| p.y < 0.0).count();
        assert_eq!(above + below, cracks.positions.len(), "none between them");
        assert!(above > 1000 && below > 1000);
        let left = without_pane(&m, &m, &pane_island(&m, struck[0].point)).unwrap();
        assert_eq!(left.ranges, [(0, 24, 0)]);
        assert!(left.indices.iter().all(|&i| i >= 27));
    }

    #[test]
    fn a_blow_on_the_bevelled_edge_of_a_pane_breaks_all_of_it() {
        let mut m = quad_pane(0.5, 2);
        for z in [-0.5, 0.5] {
            m.positions.push(Vec3::new(0.51, 0.009, z));
            m.normals.push(-Vec3::Y);
            m.uvs.push(Vec2::ZERO);
        }
        m.indices.extend([2, 9, 10, 2, 10, 8]);
        m.ranges[0].1 += 6;
        let hit = Vec3::new(0.6, 0.0, 0.0);
        let cracks = glass_crack_mesh(&m, 1, hit, 60_000.0, Glass::Tempered);
        let far = cracks.positions.iter().filter(|p| p.x < -0.3).count();
        assert!(far > 500, "{far}");
    }

    #[test]
    fn a_fallen_pane_leaves_crumbs_round_its_frame_only() {
        let pane = quad_pane(0.6, 3);
        let rim = glass_rim_mesh(&pane, 4, Vec3::new(0.2, 0.0, 0.1));
        assert!(within_pane(&rim, 0.6));
        let deepest = rim
            .positions
            .iter()
            .map(|p| 0.6 - p.x.abs().max(p.z.abs()))
            .fold(0.0f32, f32::max);
        assert!((0.03..0.2).contains(&deepest), "{deepest}");
        for side in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
            assert!(rim.positions.iter().any(|p| p.dot(side) > 0.59), "{side}");
        }
    }

    #[test]
    fn the_crumbs_of_any_pane_stay_a_reasonable_mesh() {
        for half in [0.15, 0.6, 3.0] {
            let pane = quad_pane(half, 2);
            let m = glass_crack_mesh(&pane, 5, Vec3::ZERO, 90_000.0, Glass::Tempered);
            assert!(m.positions.len() < 60_000, "{half}: {}", m.positions.len());
        }
    }

    #[test]
    fn passing_over_far_triangles_changes_no_crack() {
        let mesh = quad_pane(0.6, 8);
        let near = Pane::sides(&mesh, Vec3::new(0.3, 0.0, -0.2)).remove(0);
        let mut all = Pane::sides(&mesh, Vec3::new(0.3, 0.0, -0.2)).remove(0);
        for t in &mut all.tris {
            t.bounds = (Vec2::splat(f32::MIN), Vec2::splat(f32::MAX));
        }
        let shatter = |pane: &Pane| {
            let mut out = Layers::default();
            glass::tempered(pane, &mut out, 5, 1.2);
            out.finish()
        };
        let (near, all) = (shatter(&near), shatter(&all));
        assert!(near.positions == all.positions && near.indices == all.indices);
    }

    #[test]
    fn only_the_window_that_was_hit_breaks_and_falls_out() {
        // two windows in one mesh, a gap between them
        let m = panes_at(&[0.0, 1.2]);
        let base = m.positions.len() as u32 / 2;
        let hit = Vec3::new(1.3, 0.0, 0.1);
        assert_eq!(pane_island(&m, hit).len(), 8);
        let cracks = glass_crack_mesh(&m, 1, hit, 30_000.0, Glass::Tempered);
        assert!(
            cracks.positions.iter().all(|p| p.x > 0.69),
            "the other window stays whole"
        );
        let left = without_pane(&m, &m, &pane_island(&m, hit)).unwrap();
        assert!(without_pane(&left, &m, &pane_island(&m, hit)).is_none());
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
