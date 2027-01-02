//! Join straight sampling runs without modifying the underlying height field.
use glam::{DVec2, DVec3};
use std::collections::{BTreeMap, HashSet};

type Key = [u64; 3];
fn key(p: DVec3) -> Key {
    p.to_array().map(|v| if v == 0.0 { 0 } else { v.to_bits() })
}

/// Only degree-two, straight joins with identical sample widths may be removed.
/// Branches, corners, different shoulder widths and disconnected rims stay separate.
pub(super) fn runs(edges: Vec<([DVec3; 2], f64)>) -> Vec<([DVec3; 2], f64)> {
    let mut nodes = BTreeMap::<Key, Vec<usize>>::new();
    for (i, (points, _)) in edges.iter().enumerate() {
        for &p in points {
            nodes.entry(key(p)).or_default().push(i);
        }
    }
    let mut visited = vec![false; edges.len()];
    let mut result = Vec::new();
    for (i, &(mut points, width)) in edges.iter().enumerate() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        for end in 0..2 {
            loop {
                let adjacent = &nodes[&key(points[end])];
                if adjacent.len() != 2 {
                    break;
                }
                let Some(&next) = adjacent.iter().find(|&&j| !visited[j]) else {
                    break;
                };
                let (candidate, other_width) = edges[next];
                if width != other_width {
                    break;
                }
                let other = if key(candidate[0]) == key(points[end]) {
                    candidate[1]
                } else {
                    candidate[0]
                };
                let a = points[1 - end] - points[end];
                let b = other - points[end];
                if a.dot(b) >= 0.0 || a.cross(b).length() > 1e-12 * a.length() * b.length() {
                    break;
                }
                visited[next] = true;
                points[end] = other;
            }
        }
        result.push((points, width));
    }
    result
}

/// One probe kept in each square of `spacing`. Those on the tile's border all stay: the
/// neighbouring tile has the same ones.
pub(super) fn thin(points: &mut Vec<DVec2>, spacing: f64) {
    let side = super::super::tile_size();
    let mut taken = HashSet::new();
    points.retain(|&p| {
        let p = super::super::terrain_constraints::snap(p);
        let border = p.x <= 0.0 || p.y <= 0.0 || p.x >= side || p.y >= side;
        border || taken.insert((p / spacing).floor().as_i64vec2())
    });
}

/// Insert a dense probe only when the current piecewise-linear surface misses its
/// height budget. Recheck after edge flips; a bounded dense fallback preserves
/// correctness if refinement does not converge within sixteen passes.
pub(super) fn refine(
    cdt: &mut super::Cdt,
    mut points: Vec<DVec2>,
    height: impl Fn(DVec2) -> f64,
    max_error: impl Fn(DVec2, f64) -> f64,
) -> Result<(), spade::InsertionError> {
    use spade::Triangulation;
    for p in &mut points {
        *p = super::super::terrain_constraints::snap(*p);
    }
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    let mut probes: Vec<_> = points
        .into_iter()
        .map(|p| {
            let h = height(p);
            Probe::new(p, h, max_error(p, h))
        })
        .collect();
    // Neighboring tiles must keep the same clipped seam stations independently
    // of their interior refinement and edge flips.
    let side = super::super::tile_size();
    for &Probe { p, .. } in &probes {
        if p.x == 0.0 || p.y == 0.0 || p.x == side || p.y == side {
            super::insert(cdt, p)?;
        }
    }
    let mut cache = Vec::<Option<f64>>::new();
    for _ in 0..8 {
        // Pick the largest error per current face before mutating the mesh.
        // Greedy insertion from an empty fit over-refines straight shoulders.
        let mut selected = BTreeMap::<[u32; 3], (DVec2, f64, f64)>::new();
        for probe in &mut probes {
            probe.look(cdt, &height, &mut cache);
            let &mut Probe { p, h, off, .. } = probe;
            if off > probe.error {
                let candidate = selected.entry(probe.on).or_insert((p, h, off));
                if off > candidate.2 {
                    *candidate = (p, h, off);
                }
            }
        }
        if selected.is_empty() {
            return Ok(());
        }
        for (on, (p, h, _)) in selected {
            let v = insert(cdt, p, on)?;
            cache.resize(cdt.num_vertices(), None);
            cache[v.index()] = Some(h);
        }
    }
    // Once the coarse fit is established, resolve small remaining errors in one
    // sweep rather than subdividing an almost-flat face once per entire pass.
    for _ in 0..8 {
        let mut inserted = false;
        for probe in &mut probes {
            probe.look(cdt, &height, &mut cache);
            if probe.off > probe.error {
                let v = insert(cdt, probe.p, probe.on)?;
                cache.resize(cdt.num_vertices(), None);
                cache[v.index()] = Some(probe.h);
                inserted = true;
            }
        }
        if !inserted {
            return Ok(());
        }
    }
    for Probe { p, .. } in probes {
        super::insert(cdt, p)?;
    }
    Ok(())
}

/// A vertex beside what lies on these corners: to look from there, not from the last place.
fn near(on: [u32; 3]) -> Option<spade::handles::FixedVertexHandle> {
    (on[0] != u32::MAX).then(|| spade::handles::FixedVertexHandle::from_index(on[0] as usize))
}

fn insert(
    cdt: &mut super::Cdt,
    p: DVec2,
    on: [u32; 3],
) -> Result<spade::handles::FixedVertexHandle, spade::InsertionError> {
    use spade::{Point2, Triangulation};
    let Some(hint) = near(on) else {
        return super::insert(cdt, p);
    };
    let p = super::super::terrain_constraints::snap(p);
    cdt.insert_with_hint(Point2::new(p.x, p.y), hint)
}

type Face = spade::handles::FixedFaceHandle<spade::handles::InnerTag>;

fn corners(cdt: &super::Cdt, face: Face) -> [u32; 3] {
    use spade::Triangulation;
    cdt.face(face).vertices().map(|v| v.fix().index() as u32)
}

/// A point whose height the ground has to meet. What was found for it holds as long as the
/// face it lies in is still there: an insertion changes few of them.
struct Probe {
    p: DVec2,
    h: f64,
    error: f64,
    /// How far the ground is off here (m).
    off: f64,
    /// The corners of the face, edge or vertex it lies on, sorted.
    on: [u32; 3],
    face: Option<(Face, [u32; 3])>,
}

impl Probe {
    fn new(p: DVec2, h: f64, error: f64) -> Self {
        Self {
            p,
            h,
            error,
            off: f64::INFINITY,
            on: [u32::MAX; 3],
            face: None,
        }
    }

    fn look(
        &mut self,
        cdt: &super::Cdt,
        height: &impl Fn(DVec2) -> f64,
        cache: &mut Vec<Option<f64>>,
    ) {
        use spade::{Point2, PositionInTriangulation::*, Triangulation};
        if self.face.is_some_and(|(f, was)| corners(cdt, f) == was) {
            return;
        }
        let at = Point2::new(self.p.x, self.p.y);
        let found = match near(self.on) {
            Some(v) => cdt.locate_with_hint(at, v),
            None => cdt.locate(at),
        };
        let (face, weights) = match found {
            OnFace(f) => {
                let face = cdt.face(f);
                let (v, w) = (face.vertices(), face.barycentric_interpolation(at));
                (Some(f), [0, 1, 2].map(|i| Some((v[i].fix(), w[i]))))
            }
            OnEdge(e) => {
                let e = cdt.directed_edge(e);
                let w = e.project_point(at).relative_position();
                let inner = e.face().as_inner().or(e.rev().face().as_inner());
                let ends = [
                    Some((e.from().fix(), 1.0 - w)),
                    Some((e.to().fix(), w)),
                    None,
                ];
                (inner.map(|f| f.fix()), ends)
            }
            OnVertex(v) => {
                let mut around = cdt.vertex(v).out_edges();
                let inner = around.find_map(|e| e.face().as_inner());
                (inner.map(|f| f.fix()), [Some((v, 1.0)), None, None])
            }
            OutsideOfConvexHull(_) | NoTriangulation => (None, [None; 3]),
        };
        cache.resize(cdt.num_vertices(), None);
        let parts = weights.iter().flatten().map(|&(v, w)| {
            let h = cache[v.index()].get_or_insert_with(|| {
                let q = cdt.vertex(v).position();
                height(DVec2::new(q.x, q.y))
            });
            *h * w
        });
        let ground: f64 = parts.sum();
        self.off = match weights[0] {
            Some(_) => (ground - self.h).abs(),
            None => f64::INFINITY,
        };
        self.on = weights.map(|v| v.map_or(u32::MAX, |v| v.0.index() as u32));
        self.on.sort_unstable();
        self.face = face.map(|f| (f, corners(cdt, f)));
    }
}

/// A triangulated planar strip needs its boundary, not every station's diagonal.
/// Keep all true slope changes and ambiguous/non-manifold joins. This does not
/// simplify the source surfaces used for height or normal evaluation.
pub(super) fn creases<'a>(
    triangles: impl Iterator<Item = &'a [glam::DVec3; 3]>,
) -> Vec<[DVec2; 2]> {
    type Point = [u64; 3];
    type Edge = (usize, [DVec3; 2], DVec2, bool, bool);
    let mut edges = BTreeMap::<[Point; 2], Edge>::new();
    for &[a, b, c] in triangles {
        let (d, e) = (b - a, c - a);
        let det = d.truncate().perp_dot(e.truncate());
        if det.abs() < 1e-12 {
            continue;
        }
        let gradient = DVec2::new(d.z * e.y - e.z * d.y, d.x * e.z - e.x * d.z) / det;
        for [u, v, w] in [[a, b, c], [b, c, a], [c, a, b]] {
            let key = |p: glam::DVec3| p.to_array().map(|v| if v == 0.0 { 0 } else { v.to_bits() });
            let mut pair = [key(u), key(v)];
            let side = (v - u).truncate().perp_dot((w - u).truncate())
                * if pair[0] <= pair[1] { 1.0 } else { -1.0 };
            pair.sort_unstable();
            let edge = edges
                .entry(pair)
                .or_insert((0, [u, v], gradient, false, side > 0.0));
            // Duplicate/overlapping faces occupy the same side of an edge;
            // their common boundary must not be mistaken for an interior seam.
            if edge.0 > 0 {
                edge.3 |= edge.4 == (side > 0.0);
            }
            edge.0 += 1;
            edge.3 |= (edge.2 - gradient).abs().max_element() > 1e-10;
        }
    }
    runs(
        edges
            .into_values()
            .filter(|e| e.0 != 2 || e.3)
            .map(|e| (e.1, 0.0))
            .collect(),
    )
    .into_iter()
    .map(|(p, _)| p.map(|p| p.truncate()))
    .collect()
}
