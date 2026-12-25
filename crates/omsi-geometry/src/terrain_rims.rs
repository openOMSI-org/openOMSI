//! The ground round a hole. OMSI 2 cuts the ground's faces along the hole's rim and gives the new
//! corners the rim's height, not the ground's (its `.map.terrain_0.rdy` cache of the ground).

use super::terrain_constraints::{self, covered_bins, snap};
use super::terrain_fit::Cdt;
use super::{DVec2, DVec3, MeshData, Vec3, outline_crosses_itself, tile_size};
use spade::{Point2, Triangulation};
use std::collections::HashMap;

const BINS: usize = 60;
/// A rim this close to a corner of the ground goes through it (m); a face this thin is none.
const TOUCH: f64 = 1e-3;

type Edge = [DVec3; 2];

struct Ring<'a> {
    points: &'a [DVec3],
    lo: DVec2,
    hi: DVec2,
}

impl Ring<'_> {
    fn contains(&self, p: DVec2) -> bool {
        if p.cmplt(self.lo).any() || p.cmpgt(self.hi).any() {
            return false;
        }
        let mut inside = false;
        for (i, a) in self.points.iter().enumerate() {
            let b = self.points[(i + 1) % self.points.len()];
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
                inside = !inside;
            }
        }
        inside
    }
}

/// The edge's height at `p`, where `p` lies on it in plan.
fn height_on([a, b]: Edge, p: DVec2) -> Option<f64> {
    let d = (b - a).truncate();
    let t = ((p - a.truncate()).dot(d) / d.length_squared()).clamp(0.0, 1.0);
    let q = a.lerp(b, t);
    (q.truncate().distance(p) <= TOUCH).then_some(q.z)
}

/// The part of the edge over a counter-clockwise triangle.
fn clip([a, b]: Edge, corners: &[DVec3; 3]) -> Option<Edge> {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for i in 0..3 {
        let (p, q) = (corners[i].truncate(), corners[(i + 1) % 3].truncate());
        let side = |v: DVec3| (q - p).perp_dot(v.truncate() - p);
        let (s, e) = (side(a), side(b));
        if s < 0.0 && e < 0.0 {
            return None;
        }
        if s < 0.0 {
            lo = lo.max(s / (s - e));
        } else if e < 0.0 {
            hi = hi.min(s / (s - e));
        }
    }
    let part = (lo < hi).then(|| [a.lerp(b, lo), a.lerp(b, hi)])?;
    (part[0].truncate().distance(part[1].truncate()) > TOUCH).then_some(part)
}

fn is_sliver(p: &[DVec3; 3]) -> bool {
    let [a, b, c] = p.map(|v| v.truncate());
    let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
    (b - a).perp_dot(c - a).abs() <= TOUCH * longest
}

/// Cut the ground mesh of a tile along the rims (tile-local, at the ground's height datum) and
/// lay its edge on them. Returns the faces that no longer lie on the saved ground.
pub fn lay_ground_on_rims(mesh: &mut MeshData, rims: &[Vec<DVec3>]) -> Vec<[Vec3; 3]> {
    let side = tile_size();
    let rings: Vec<Ring> = rims
        .iter()
        .filter(|rim| rim.len() >= 3 && rim.iter().all(|p| p.is_finite()))
        .filter(|rim| {
            !outline_crosses_itself(&rim.iter().map(|p| p.truncate()).collect::<Vec<_>>())
        })
        .map(|rim| Ring {
            points: rim,
            lo: (rim.iter()).fold(DVec2::MAX, |m, p| m.min(p.truncate())),
            hi: (rim.iter()).fold(DVec2::MIN, |m, p| m.max(p.truncate())),
        })
        .filter(|r| r.hi.cmpge(DVec2::ZERO).all() && r.lo.cmple(DVec2::splat(side)).all())
        .collect();
    let [(0, count, slot)] = mesh.ranges[..] else {
        return Vec::new();
    };
    if rings.is_empty() || count as usize != mesh.indices.len() {
        return Vec::new();
    }
    let edges: Vec<Edge> = rings
        .iter()
        .flat_map(|r| {
            (0..r.points.len()).map(|i| [r.points[i], r.points[(i + 1) % r.points.len()]])
        })
        .filter(|[a, b]| a.truncate() != b.truncate())
        .collect();
    let mut spatial = vec![Vec::new(); BINS * BINS];
    for (i, e) in edges.iter().enumerate() {
        for cell in covered_bins(e.map(|p| p.truncate()), side, BINS) {
            spatial[cell].push(i);
        }
    }
    let bin = |v: f64| {
        (v / side * BINS as f64)
            .floor()
            .clamp(0.0, (BINS - 1) as f64) as usize
    };
    let near = |p: &[DVec3; 3]| {
        let lo = p[0].min(p[1]).min(p[2]) - TOUCH;
        let hi = p[0].max(p[1]).max(p[2]) + TOUCH;
        let mut found = Vec::new();
        for y in bin(lo.y)..=bin(hi.y) {
            for x in bin(lo.x)..=bin(hi.x) {
                found.extend_from_slice(&spatial[y * BINS + x]);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    };
    let in_hole = |p: &[DVec3; 3]| {
        let middle = ((p[0] + p[1] + p[2]) / 3.0).truncate();
        rings.iter().any(|r| r.contains(middle))
    };
    let faces: Vec<[u32; 3]> = (mesh.indices.chunks_exact(3))
        .map(|t| [t[0], t[1], t[2]])
        .collect();
    let corners = |mesh: &MeshData, t: &[u32; 3]| t.map(|i| mesh.positions[i as usize].as_dvec3());

    let mut on_rim: HashMap<u32, f64> = HashMap::new();
    for t in &faces {
        let p = corners(mesh, t);
        for e in near(&p) {
            for (i, p) in t.iter().zip(p) {
                if let Some(z) = height_on(edges[e], p.truncate()) {
                    let low = on_rim.entry(*i).or_insert(z);
                    *low = low.min(z);
                }
            }
        }
    }
    for (&i, &z) in &on_rim {
        mesh.positions[i as usize].z = z as f32;
    }

    let key = |p: DVec2| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64);
    let old = mesh.positions.len() as u32;
    let mut cut: HashMap<(i64, i64), u32> = HashMap::new();
    let mut indices = Vec::with_capacity(mesh.indices.len());
    let mut moved = Vec::new();
    for t in &faces {
        let p = corners(mesh, t);
        let parts: Vec<Edge> = (near(&p).into_iter())
            .filter_map(|e| clip(edges[e], &p))
            .collect();
        let whole = |indices: &mut Vec<u32>, moved: &mut Vec<_>| {
            indices.extend(t);
            if t.iter().any(|i| on_rim.contains_key(i)) {
                moved.push(p.map(|v| v.as_vec3()));
            }
        };
        if parts.is_empty() {
            if !in_hole(&p) {
                whole(&mut indices, &mut moved);
            }
            continue;
        }
        let mut cdt = Cdt::new();
        let plan: Vec<_> = parts.iter().map(|e| e.map(|v| v.truncate())).collect();
        let ready = (p.iter()).all(|v| {
            let q = snap(v.truncate());
            cdt.insert(Point2::new(q.x, q.y)).is_ok()
        }) && terrain_constraints::add(&mut cdt, &plan, side, 1).is_ok();
        if !ready {
            let at = p[0].truncate();
            log::warn!("the ground cell at {at:.1} could not be cut along a hole; it stays whole");
            whole(&mut indices, &mut moved);
            continue;
        }
        for face in cdt.inner_faces() {
            let at = face.positions().map(|q| {
                let q = DVec2::new(q.x, q.y);
                if let Some(k) = (0..3).find(|k| p[*k].truncate().distance(q) <= TOUCH) {
                    return (Some(t[k]), p[k]);
                }
                let z = (parts.iter())
                    .filter_map(|e| height_on(*e, q))
                    .reduce(f64::min);
                (None, q.extend(z.unwrap_or(p[0].z)))
            });
            let corners = at.map(|v| v.1);
            if is_sliver(&corners) || in_hole(&corners) {
                continue;
            }
            for (known, v) in at {
                indices.push(known.unwrap_or_else(|| {
                    *cut.entry(key(v.truncate())).or_insert_with(|| {
                        mesh.positions.push(v.as_vec3());
                        mesh.uvs.push((v.truncate() / side).as_vec2());
                        mesh.normals.push(Vec3::ZERO);
                        mesh.positions.len() as u32 - 1
                    })
                }));
            }
            moved.push(corners.map(|v| v.as_vec3()));
        }
    }
    for t in indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
        for &i in t.iter().filter(|i| **i >= old) {
            mesh.normals[i as usize] += (b - a).cross(c - a);
        }
    }
    for n in &mut mesh.normals[old as usize..] {
        *n = n.normalize_or(Vec3::Z);
    }
    mesh.ranges = vec![(0, indices.len() as u32, slot)];
    mesh.indices = indices;
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_terrain_mesh, hole_mesh_rims, merge_flat_ground};
    use glam::Mat4;
    use omsi_map::Terrain;
    use std::collections::HashMap;

    fn terrain(height: impl Fn(f64, f64) -> f64) -> Terrain {
        let mut t = Terrain::flat();
        let n = t.cells + 1;
        let cell = tile_size() / t.cells as f64;
        t.heights = (0..n * n)
            .map(|k| height((k % n) as f64 * cell, (k / n) as f64 * cell) as f32)
            .collect();
        t
    }

    fn laid(t: &Terrain, rims: &[Vec<DVec3>]) -> (MeshData, Vec<[Vec3; 3]>) {
        let mut mesh = build_terrain_mesh(t);
        merge_flat_ground(&mut mesh, rims);
        let moved = lay_ground_on_rims(&mut mesh, rims);
        (mesh, moved)
    }

    fn height(mesh: &MeshData, x: f32, y: f32) -> Option<f32> {
        let mut grid = crate::DriveGrid::default();
        for t in mesh.indices.chunks_exact(3) {
            grid.push_ground([t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]));
        }
        grid.build(tile_size() as f32);
        grid.probe(x, y, f32::MAX).below
    }

    /// No gap: an edge only one face has lies on the tile's border or on a rim, at its height.
    fn closed(mesh: &MeshData, rims: &[Vec<DVec3>]) {
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for t in mesh.indices.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let side = tile_size();
        for ((a, b), n) in edges {
            assert!(n <= 2);
            if n == 2 {
                continue;
            }
            let [a, b] = [a, b].map(|i| mesh.positions[i as usize].as_dvec3());
            let border = |v: fn(&DVec3) -> f64, at: f64| {
                (v(&a) - at).abs() < TOUCH && (v(&b) - at).abs() < TOUCH
            };
            if [0.0, side]
                .iter()
                .any(|s| border(|p| p.x, *s) || border(|p| p.y, *s))
            {
                continue;
            }
            let on_rim = |p: DVec3| {
                rims.iter().any(|r| {
                    (0..r.len()).any(|i| {
                        height_on([r[i], r[(i + 1) % r.len()]], p.truncate())
                            .is_some_and(|z| (z - p.z).abs() < 0.01)
                    })
                })
            };
            assert!(on_rim(a) && on_rim(b), "a gap from {a} to {b}");
        }
    }

    /// The cutter of a real tunnel (#4848): a sheet 15 m wide leaning 3.5 m over 7 m, with a
    /// strip of floor before its foot. The hill stands behind the strip, so its saved ground comes
    /// down over the road.
    #[test]
    fn a_hill_comes_down_to_the_foot_of_a_tunnel_and_leaves_the_road_free() {
        let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let cutter = MeshData {
            positions: vec![
                v(-7.5, 10.1, 0.1),
                v(7.5, 10.1, 0.1),
                v(7.5, 9.1, 0.1),
                v(-7.5, 9.1, 0.1),
                v(7.5, 5.6, 7.18),
                v(-7.5, 5.6, 7.18),
            ],
            indices: vec![0, 1, 2, 0, 2, 3, 3, 2, 4, 3, 4, 5],
            ..Default::default()
        };
        let origin = DVec3::new(151.3, 141.9, 0.0);
        for turn in [0.0f32, 0.2, 0.7] {
            let at = Mat4::from_rotation_z(turn);
            let out = at.transform_vector3(Vec3::Y).truncate().as_dvec2();
            let hill = terrain(|x, y| {
                let ahead = (DVec2::new(x, y) - origin.truncate()).dot(out);
                if ahead < 10.1 { 8.0 } else { 0.0 }
            });
            let rims = hole_mesh_rims(&cutter, &at, origin);
            let (mesh, _) = laid(&hill, &rims);
            closed(&mesh, &rims);
            let mut buried = 0;
            for across in [-3.0f32, 0.0, 3.0] {
                let p = at.transform_point3(v(across, 10.3, 0.0)) + origin.as_vec3();
                let ground = height(&mesh, p.x, p.y).unwrap();
                assert!(ground < 0.6, "{ground} m over the road");
                buried += (crate::terrain_height(&hill, p.x, p.y) > 1.5) as i32;
            }
            assert!(buried > 0);
        }
    }

    #[test]
    fn overlapping_and_grid_aligned_holes_leave_no_gap() {
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64, z: f64| {
            vec![
                DVec3::new(x0, y0, z),
                DVec3::new(x1, y0, z),
                DVec3::new(x1, y1, z + 1.0),
                DVec3::new(x0, y1, z + 1.0),
            ]
        };
        let t = terrain(|x, y| 10.0 + (x * 0.05).sin() * 3.0 + (y * 0.07).cos());
        for rims in [
            vec![rect(20.0, 20.0, 40.0, 40.0, 3.0)],
            vec![rect(21.3, 22.1, 22.7, 23.9, 3.0)],
            vec![
                rect(21.3, 22.1, 47.7, 33.9, 3.0),
                rect(30.1, 12.3, 36.6, 61.7, 5.0),
            ],
            vec![
                rect(21.3, 22.1, 30.0, 33.9, 3.0),
                rect(30.0, 22.1, 41.0, 33.9, 3.0),
            ],
            vec![rect(-7.0, 22.1, 12.0, 33.9, 3.0)],
        ] {
            let (mesh, moved) = laid(&t, &rims);
            closed(&mesh, &rims);
            assert!(!moved.is_empty());
            let middle = (rims[0][0] + rims[0][2]) / 2.0;
            assert!(height(&mesh, middle.x.max(1.0) as f32, middle.y as f32).is_none());
            assert_eq!(
                height(&mesh, 200.5, 201.0),
                height(&build_terrain_mesh(&t), 200.5, 201.0)
            );
        }
    }

    #[test]
    fn ground_without_a_hole_is_left_alone() {
        let t = terrain(|x, _| x * 0.01);
        let (mesh, moved) = laid(&t, &[]);
        assert!(moved.is_empty());
        closed(&mesh, &[]);
    }
}
