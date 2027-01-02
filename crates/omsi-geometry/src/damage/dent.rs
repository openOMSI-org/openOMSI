//! The dents of a body: how the sheet metal crumples round a blow, and the faces made fine
//! enough to show it.

use super::{PlaceHasher, closest_point_on_triangle, hash, noise};
use crate::MeshData;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

/// The most vertices one blow adds to a mesh, and the most a mesh is cut up to.
const ADDED_VERTICES: usize = 80_000;
const MOST_VERTICES: usize = 400_000;

/// How much coarser than they should be the faces may stay, tried in turn: all the meshes of
/// a blow have to be cut alike, or a gap opens where they meet.
pub const COARSER: [f32; 3] = [1.0, 2.0, 4.0];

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

/// The folds of a crumpled sheet, each as (wavelength in radii, height in depths).
const FOLDS: [(f32, f32); 4] = [(0.66, 0.24), (0.47, 0.18), (0.33, 0.12), (0.24, 0.07)];

impl Dent {
    fn sound(&self) -> bool {
        self.depth > 0.0
            && self.radius > 0.0
            && self.point.is_finite()
            && self.push.is_finite()
            && self.push.length_squared() >= 0.5
    }

    /// The longest edge a face in the dent keeps (m).
    fn grain(&self) -> f32 {
        (self.radius / 20.0).clamp(0.03, 0.07)
    }
}

/// A dent with its folds laid out.
struct Crumple<'a> {
    dent: &'a Dent,
    /// Each fold's way across the sheet (in waves), where it starts and its height.
    folds: [(Vec3, f32, f32); 4],
}

impl Crumple<'_> {
    fn of(dent: &Dent) -> Crumple<'_> {
        let fold = |k: usize| {
            let (wave, height) = FOLDS[k];
            let random = |axis: i32| hash(k as i32, axis, 7, dent.seed);
            let way = Vec3::new(random(0), random(1), random(2));
            let way = (way - dent.push * way.dot(dent.push)).normalize_or(dent.push);
            (way / wave, random(3), height)
        };
        Crumple {
            dent,
            folds: std::array::from_fn(fold),
        }
    }

    fn offset(&self, p: Vec3) -> Vec3 {
        let dent = self.dent;
        let d = p - dent.point;
        let along = d.dot(dent.push);
        let lateral = d - dent.push * along;
        let behind = along * if along < 0.0 { 0.35 } else { 1.0 };
        let far = (lateral.length_squared() + behind * behind).sqrt() / dent.radius.max(1e-3);
        if far >= 1.0 {
            return Vec3::ZERO;
        }
        let at = d / dent.radius;
        let t = far * (1.12 + 0.12 * noise(at * 2.3, dent.seed));
        let s = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
        let w = (1.0 - s) * (1.0 - s) * (1.0 + 0.7 * s);
        let bend = 0.16 * noise(at * 1.9, dent.seed ^ 0x55);
        let folds: f32 = (self.folds.iter())
            .map(|&(way, start, height)| {
                let x = at.dot(way) + start + bend;
                (1.0 - 4.0 * (x - x.floor() - 0.5).abs()) * height
            })
            .sum();
        let gather = -lateral.normalize_or_zero() * (0.4 * w * (1.0 - w));
        // (no fold stands out of the body: blow after blow it would grow)
        let deep = (w + folds * (3.2 * w * (1.0 - w) + 0.5 * w * w)).max(0.15 * w);
        (dent.push * deep + gather) * dent.depth
    }

    /// How far a point with its place at `place`, already moved by `moved`, is from it after
    /// this blow.
    fn add_to(&self, moved: Vec3, place: Vec3) -> Vec3 {
        let off = self.offset(place);
        if off == Vec3::ZERO {
            return moved;
        }
        let cap = self.dent.max_depth.max(0.0);
        let cap = (self.dent.keep).map_or(cap, |k| cap.min(k.gap(place)));
        (moved + off).clamp_length_max(cap.max(moved.length()))
    }
}

/// How far a point of the body moves for a dent: the middle is pressed in flat, a steep
/// shoulder round it runs out into a long shallow hollow with a ragged outline, and the sheet
/// breaks into flat facets between sharp folds. Points behind the surface (the inner panels
/// and the frame) go with it up to a radius deep, those standing out of the body before it
/// much further, as the blow first meets them. The same field for every mesh it touches, the
/// glass too: the seams stay together.
pub fn dent_offset(dent: &Dent, p: Vec3) -> Vec3 {
    Crumple::of(dent).offset(p)
}

/// [`cut_finer`] and [`push_in`] for a mesh no other meets. False when nothing moved.
pub fn apply_dent(mesh: &mut MeshData, moved: &mut Vec<Vec3>, dent: &Dent, glass: &[u32]) -> bool {
    COARSER
        .iter()
        .any(|&coarser| cut_finer(mesh, moved, dent, coarser).is_some());
    push_in(mesh, moved, dent, glass)
}

/// What [`cut_finer`] did to a mesh.
pub struct Cut {
    vertices: usize,
    /// The faces as they were, when any was cut.
    faces: Option<(Vec<u32>, Vec<(u32, u32, u32)>)>,
}

impl Cut {
    pub fn undo(self, mesh: &mut MeshData, moved: &mut Vec<Vec3>) {
        drop_vertices(mesh, moved, self.vertices);
        if let Some((indices, ranges)) = self.faces {
            (mesh.indices, mesh.ranges) = (indices, ranges);
        }
    }
}

fn drop_vertices(mesh: &mut MeshData, moved: &mut Vec<Vec3>, from: usize) {
    mesh.positions.truncate(from);
    mesh.normals.truncate(from);
    mesh.uvs.truncate(from);
    moved.truncate(from);
}

fn fit(moved: &mut Vec<Vec3>, mesh: &MeshData) {
    if moved.len() != mesh.positions.len() {
        moved.clear();
        moved.resize(mesh.positions.len(), Vec3::ZERO);
    }
}

/// Push `mesh` in by `dent`. `moved` is how far each vertex is from where the model has it
/// (empty or of another length: none has moved), and is kept up with the mesh: no vertex goes
/// further than `max_depth` and `keep` allow. The slots `glass` bend alike, but mirror the sky
/// as the smoother sheet a pane is. False when nothing moved.
pub fn push_in(mesh: &mut MeshData, moved: &mut Vec<Vec3>, dent: &Dent, glass: &[u32]) -> bool {
    if !dent.sound() {
        return false;
    }
    fit(moved, mesh);
    let crumple = Crumple::of(dent);
    let step = dent.grain() * 0.4;
    let mut smooth = vec![false; mesh.positions.len()];
    for &(first, count, _) in mesh.ranges.iter().filter(|r| glass.contains(&r.2)) {
        let drawn = first as usize..first.saturating_add(count) as usize;
        for &i in mesh.indices.get(drawn).unwrap_or_default() {
            if let Some(smooth) = smooth.get_mut(i as usize) {
                *smooth = true;
            }
        }
    }
    let mut changed = false;
    for (i, p) in mesh.positions.iter_mut().enumerate() {
        let (was, place) = (moved[i], *p - moved[i]);
        let now = crumple.add_to(was, place);
        if now.distance_squared(was) < 1e-10 {
            continue;
        }
        changed = true;
        *p = place + now;
        moved[i] = now;
        if let Some(n) = mesh.normals.get_mut(i) {
            let (a, b) = n.any_orthonormal_pair();
            let slope = |way: Vec3| way * step + crumple.add_to(was, place + way * step) - now;
            let turned = slope(a).cross(slope(b)).normalize_or_zero();
            let turned = turned * turned.dot(a.cross(b)).signum();
            if turned.length_squared() > 0.5 && turned.dot(*n) > 0.05 {
                let share = if smooth[i] { 0.2 } else { 1.0 };
                *n = n.lerp(turned, share).normalize_or(*n);
            }
        }
    }
    changed
}

type Edges<K, V> = HashMap<K, V, BuildHasherDefault<PlaceHasher>>;
type Place = [u32; 3];

fn edge_between(a: Vec3, b: Vec3) -> (Place, Place) {
    let (a, b) = (
        a.to_array().map(f32::to_bits),
        b.to_array().map(f32::to_bits),
    );
    (a.min(b), a.max(b))
}

/// Cut the faces in reach of `dent` until none has an edge longer than its grain (times
/// `coarser`), those of both sides of an edge alike. A cut moves nothing: the mesh looks as
/// before. None, and the mesh as it was, when that takes too many vertices.
pub fn cut_finer(
    mesh: &mut MeshData,
    moved: &mut Vec<Vec3>,
    dent: &Dent,
    coarser: f32,
) -> Option<Cut> {
    fit(moved, mesh);
    let vertices = mesh.positions.len();
    let uncut = Some(Cut {
        vertices,
        faces: None,
    });
    if !dent.sound() {
        return uncut;
    }
    let grain = (dent.grain() * coarser).powi(2);
    let place = |mesh: &MeshData, moved: &[Vec3], t: [u32; 3]| {
        t.map(|i| mesh.positions[i as usize] - moved[i as usize])
    };
    let too_large = |[a, b, c]: [Vec3; 3]| {
        let longest = (a.distance_squared(b))
            .max(b.distance_squared(c))
            .max(c.distance_squared(a));
        let kept = |k: KeepOut| [a, b, c].into_iter().all(|p| k.gap(p) == 0.0);
        longest > grain
            && !dent.keep.is_some_and(kept)
            && closest_point_on_triangle(dent.point, a, b, c).distance_squared(dent.point)
                < dent.radius * dent.radius
    };
    if mesh.indices.iter().any(|&i| i as usize >= vertices) {
        return uncut;
    }
    // the faces that may be cut: those too large, and those that touch the box they fill
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for t in mesh.indices.chunks_exact(3) {
        let t = place(mesh, moved, [t[0], t[1], t[2]]);
        if too_large(t) {
            lo = t.into_iter().fold(lo, Vec3::min);
            hi = t.into_iter().fold(hi, Vec3::max);
        }
    }
    if lo.x > hi.x {
        return uncut;
    }
    let mut kept: Vec<Vec<u32>> = Vec::with_capacity(mesh.ranges.len());
    let mut near: Vec<(usize, [u32; 3])> = Vec::new();
    for (r, &(first, count, _)) in mesh.ranges.iter().enumerate() {
        let all = &mesh.indices;
        let range =
            (first as usize).min(all.len())..(first.saturating_add(count) as usize).min(all.len());
        let mut rest = Vec::with_capacity(range.len());
        for t in all[range].chunks_exact(3) {
            let t = [t[0], t[1], t[2]];
            let [a, b, c] = place(mesh, moved, t);
            if a.min(b).min(c).cmple(hi).all() && a.max(b).max(c).cmpge(lo).all() {
                near.push((r, t));
            } else {
                rest.extend(t);
            }
        }
        kept.push(rest);
    }
    loop {
        let mut cut: Edges<(Place, Place), ()> = Edges::default();
        for &(_, t) in &near {
            let [a, b, c] = place(mesh, moved, t);
            if too_large([a, b, c]) {
                for (a, b) in [(a, b), (b, c), (c, a)] {
                    if a.distance_squared(b) > grain {
                        cut.insert(edge_between(a, b), ());
                    }
                }
            }
        }
        if cut.is_empty() {
            break;
        }
        // (no more vertices come than faces have a cut edge)
        let most = (vertices + ADDED_VERTICES).min(MOST_VERTICES);
        let coming = (near.iter().map(|&(_, t)| place(mesh, moved, t)))
            .flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)])
            .filter(|&(a, b)| cut.contains_key(&edge_between(a, b)))
            .count();
        if mesh.positions.len() + coming > most {
            drop_vertices(mesh, moved, vertices);
            return None;
        }
        let mut middles: Edges<(u32, u32), u32> = Edges::default();
        let mut next = Vec::with_capacity(near.len() * 2);
        for (r, t) in near {
            let [a, b, c] = place(mesh, moved, t);
            let mut middle = |a: Vec3, b: Vec3, i: u32, j: u32| {
                cut.contains_key(&edge_between(a, b)).then(|| {
                    *(middles.entry((i.min(j), i.max(j))))
                        .or_insert_with(|| halve(mesh, moved, i, j))
                })
            };
            let m = [
                middle(a, b, t[0], t[1]),
                middle(b, c, t[1], t[2]),
                middle(c, a, t[2], t[0]),
            ];
            cut_face(t, m, |t| next.push((r, t)));
        }
        near = next;
    }
    for (r, t) in near {
        kept[r].extend(t);
    }
    let faces = (std::mem::take(&mut mesh.indices), mesh.ranges.clone());
    for (range, list) in mesh.ranges.iter_mut().zip(kept) {
        *range = (mesh.indices.len() as u32, list.len() as u32, range.2);
        mesh.indices.extend(list);
    }
    Some(Cut {
        vertices,
        faces: Some(faces),
    })
}

/// A new vertex half-way between two.
fn halve(mesh: &mut MeshData, moved: &mut Vec<Vec3>, i: u32, j: u32) -> u32 {
    let (i, j) = (i as usize, j as usize);
    let new = mesh.positions.len() as u32;
    // (the place halved, not the position: both sides of a seam get the same one)
    let (a, b) = (mesh.positions[i] - moved[i], mesh.positions[j] - moved[j]);
    moved.push((moved[i] + moved[j]) * 0.5);
    mesh.positions.push((a + b) * 0.5 + moved[new as usize]);
    if mesh.normals.len() == new as usize {
        let n = mesh.normals[i] + mesh.normals[j];
        mesh.normals.push(n.normalize_or(mesh.normals[i]));
    }
    if mesh.uvs.len() == new as usize {
        mesh.uvs.push((mesh.uvs[i] + mesh.uvs[j]) * 0.5);
    }
    new
}

/// Face `t` cut at the middles of its edges that have one (`m`: of the edge after each corner).
fn cut_face(t: [u32; 3], m: [Option<u32>; 3], mut put: impl FnMut([u32; 3])) {
    if let [Some(ab), Some(bc), Some(ca)] = m {
        put([t[0], ab, ca]);
        put([ab, t[1], bc]);
        put([ca, bc, t[2]]);
        return put([ab, bc, ca]);
    }
    for k in 0..3 {
        let [a, b, c] = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]];
        let (Some(ab), None) = (m[k], m[(k + 2) % 3]) else {
            continue;
        };
        put([ab, b, m[(k + 1) % 3].unwrap_or(c)]);
        if let Some(bc) = m[(k + 1) % 3] {
            put([a, ab, bc]);
            return put([a, bc, c]);
        }
        return put([a, ab, c]);
    }
    put(t);
}

/// `mesh` as it was before the blows that moved its vertices by `moved` (see [`apply_dent`]).
pub fn unbent(mesh: &MeshData, moved: &[Vec3]) -> MeshData {
    let mut out = mesh.clone();
    for (p, m) in out.positions.iter_mut().zip(moved) {
        *p -= *m;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::quad_pane;
    use super::*;

    #[test]
    fn a_dent_pushes_the_panel_in_round_the_blow_and_not_beyond() {
        let mut m = quad_pane(1.0, 40);
        let rest = m.clone();
        let mut moved = Vec::new();
        let dent = Dent {
            point: Vec3::new(0.0, 0.0, 0.0),
            push: Vec3::Y,
            depth: 0.1,
            radius: 0.5,
            max_depth: 0.35,
            seed: 3,
            keep: None,
        };
        assert!(apply_dent(&mut m, &mut moved, &dent, &[]));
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
        let mut moved = Vec::new();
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
            apply_dent(&mut m, &mut moved, &dent, &[]);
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
        let mut moved = Vec::new();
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
            apply_dent(&mut panel, &mut moved, &dent, &[]);
            assert!(!apply_dent(&mut wheel, &mut Vec::new(), &dent, &[]));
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

    /// A flat panel of two triangles, beside another with vertices of its own.
    fn two_panels() -> MeshData {
        let mut m = quad_pane(3.0, 1);
        let other = quad_pane(3.0, 1);
        (m.positions).extend(other.positions.iter().map(|p| *p + Vec3::X * 6.0));
        m.normals.extend(other.normals);
        m.uvs.extend(other.uvs);
        m.indices.extend(other.indices.iter().map(|i| i + 4));
        m.ranges = vec![(0, 6, 0), (6, 6, 1)];
        m
    }

    fn blow(point: Vec3) -> Dent {
        Dent {
            point,
            push: Vec3::Y,
            depth: 0.2,
            radius: 0.8,
            max_depth: 0.35,
            seed: 5,
            keep: None,
        }
    }

    #[test]
    fn a_panel_of_two_triangles_crumples_and_its_seam_stays_closed() {
        let mut m = two_panels();
        let mut moved = Vec::new();
        for x in [2.9, 3.2] {
            assert!(apply_dent(
                &mut m,
                &mut moved,
                &blow(Vec3::new(x, 0.0, 0.4)),
                &[1]
            ));
        }
        assert!(m.positions.len() > 300 && m.positions.len() < 12_000);
        assert_eq!(m.positions.len(), moved.len());
        assert_eq!((m.normals.len(), m.uvs.len()), (moved.len(), moved.len()));
        assert!(m.positions.iter().any(|p| p.y > 0.2));
        let steepest = |range: (u32, u32, u32)| {
            (m.indices[range.0 as usize..(range.0 + range.1) as usize].iter())
                .map(|&i| m.normals[i as usize].y.abs())
                .fold(1.0, f32::min)
        };
        let (sheet, glass) = (steepest(m.ranges[0]), steepest(m.ranges[1]));
        assert!(sheet < 0.9 && glass > sheet, "{sheet} {glass}");
        let mut shared = HashMap::new();
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| m.positions[t[k] as usize]);
            for (a, b) in [(a, b), (b, c), (c, a)] {
                shared.entry(edge_between(a, b)).or_insert((0, a, b)).0 += 1;
            }
        }
        let rim = |p: Vec3| p.z.abs() > 2.999 || p.x < -2.999 || p.x > 8.999;
        for (times, a, b) in shared.into_values() {
            assert!(times == 2 || rim(a) && rim(b), "an open edge {a} {b}");
        }
    }

    #[test]
    fn a_blow_moves_no_face_out_of_its_reach_and_can_be_taken_back() {
        let mut m = two_panels();
        let flat = m.clone();
        let mut moved = Vec::new();
        apply_dent(&mut m, &mut moved, &blow(Vec3::new(0.3, 0.0, 0.2)), &[]);
        for (p, by) in m.positions.iter().zip(&moved) {
            assert!(*by == Vec3::ZERO || (*p - *by).distance(Vec3::new(0.3, 0.0, 0.2)) < 0.81);
        }
        let back = unbent(&m, &moved);
        assert!(back.positions.iter().all(|p| p.y.abs() < 1e-6));
        assert_eq!(back.positions[..8], flat.positions[..]);
        let area = |m: &MeshData| {
            (m.indices.chunks_exact(3))
                .map(|t| [0, 1, 2].map(|k| m.positions[t[k] as usize]))
                .map(|[a, b, c]| (b - a).cross(c - a).y * 0.5)
                .sum::<f32>()
        };
        assert!(
            (area(&back) - area(&flat)).abs() < 1e-2,
            "no face lost or doubled"
        );
        assert_eq!(
            m.ranges.iter().map(|r| r.1).sum::<u32>(),
            m.indices.len() as u32
        );
    }

    #[test]
    fn cracks_and_crumbs_lie_on_the_pane_as_it_was_bent() {
        use super::super::{Glass, glass_crack_mesh, glass_rim_mesh};
        let hit = Vec3::new(0.2, 0.0, 0.1);
        let mut pane = quad_pane(0.6, 1);
        let mut moved = Vec::new();
        let dent = Dent {
            max_depth: 0.1,
            ..blow(Vec3::new(0.5, 0.0, 0.1))
        };
        apply_dent(&mut pane, &mut moved, &dent, &[]);
        let rest = unbent(&pane, &moved);
        let rim = glass_rim_mesh(&rest, Some(&pane), 1, hit);
        for m in [
            glass_crack_mesh(&rest, Some(&pane), 1, hit, 90_000.0, Glass::Laminated),
            glass_crack_mesh(&rest, Some(&pane), 1, hit, 90_000.0, Glass::Tempered),
            rim,
        ] {
            assert!(m.positions.iter().any(|p| p.y > 0.05));
            for p in m.positions.iter().step_by(37) {
                let off = (pane.indices.chunks_exact(3))
                    .map(|t| [0, 1, 2].map(|k| pane.positions[t[k] as usize]))
                    .map(|[a, b, c]| closest_point_on_triangle(*p, a, b, c).distance(*p))
                    .fold(f32::MAX, f32::min);
                assert!(off < 0.001, "{p} is {off} m off the glass");
            }
        }
    }

    #[test]
    fn a_mesh_too_large_to_cut_is_left_as_it_was() {
        let one = two_panels();
        let (mut many, mut moved) = (one.clone(), Vec::new());
        for copy in 1..1000 {
            many.positions.extend_from_slice(&one.positions);
            many.normals.extend_from_slice(&one.normals);
            many.uvs.extend_from_slice(&one.uvs);
            many.indices
                .extend(one.indices.iter().map(|i| i + copy * 8));
        }
        many.ranges = vec![(0, many.indices.len() as u32, 0)];
        let before = many.clone();
        let dent = blow(Vec3::new(3.0, 0.0, 0.2));
        assert!(cut_finer(&mut many, &mut moved, &dent, 1.0).is_none());
        assert_eq!(many.positions, before.positions);
        assert_eq!(
            (&many.indices, &many.ranges),
            (&before.indices, &before.ranges)
        );
        let (mut few, mut moved) = (two_panels(), Vec::new());
        let cut = cut_finer(&mut few, &mut moved, &dent, 1.0).unwrap();
        assert!(few.positions.len() > 8);
        cut.undo(&mut few, &mut moved);
        assert_eq!((few.positions.len(), moved.len()), (8, 8));
        assert_eq!(few.indices, two_panels().indices);
    }
}
