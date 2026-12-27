//! Trace touching open rims through their incident triangle fans.
use glam::DVec3;
use std::collections::{HashMap, HashSet};

type Key = (i64, i64, i64);
type Edge = (Key, Key);

fn edge(a: Key, b: Key) -> Edge {
    if a < b { (a, b) } else { (b, a) }
}

/// Rotate around `b` through adjacent faces until the next open edge is reached.
/// This also works with mixed triangle winding and welded UV seams. At an edge shared
/// by more than two faces there is no unique continuation, so only that walk is rejected.
fn successor(
    (mut a, b): Edge,
    mut face: usize,
    faces: &[[Key; 3]],
    edges: &HashMap<Edge, Vec<usize>>,
) -> Option<(Edge, usize)> {
    for _ in 0..faces.len() {
        let c = *faces[face].iter().find(|&&p| p != a && p != b)?;
        match edges.get(&edge(b, c))?.as_slice() {
            [_] => return Some(((b, c), face)),
            [first, second] => {
                face = if *first == face { *second } else { *first };
                a = c;
            }
            _ => return None,
        }
    }
    None
}

pub(super) fn trace_faces(
    faces: &[[Key; 3]],
    edges: &HashMap<Edge, Vec<usize>>,
    places: &HashMap<Key, DVec3>,
) -> Vec<Vec<DVec3>> {
    let mut starts: Vec<_> = edges
        .iter()
        .filter_map(|(&e, owners)| (owners.len() == 1).then_some(e))
        .collect();
    starts.sort_unstable();
    let mut used = HashSet::new();
    let mut rings = Vec::new();
    for start in starts {
        let mut current = start;
        let mut face = edges[&start][0];
        let mut ring = Vec::new();
        while used.insert(edge(current.0, current.1)) {
            ring.push(places[&current.0]);
            let Some((next, owner)) = successor(current, face, faces, edges) else {
                break;
            };
            current = next;
            face = owner;
            // A repeated vertex alone does not close the rim: separate triangle fans
            // can meet there. Close only on the same directed starting edge.
            if current == start {
                if ring.len() >= 3 {
                    rings.push(ring);
                }
                break;
            }
        }
    }
    rings
}

/// The outline a cutter's rim cuts: 3 cm inside it and 3 mm under it, as in OMSI 2's `.hole`
/// files, so that the ground ends under the edge of what stands in the hole.
pub fn inset_rim(rim: &[DVec3]) -> Vec<DVec3> {
    const INSET: f64 = 0.03;
    const DROP: f64 = 0.003;
    let n = rim.len();
    let area = |ring: &[DVec3]| -> f64 {
        (0..n)
            .map(|i| {
                (ring[i] - ring[0])
                    .truncate()
                    .perp_dot((ring[(i + 1) % n] - ring[0]).truncate())
            })
            .sum()
    };
    let turn = area(rim).signum();
    let inward = |i: usize| {
        let d = (rim[(i + 1) % n] - rim[i % n]).truncate();
        d.normalize_or_zero().perp() * turn
    };
    let down = DVec3::Z * DROP;
    let inset: Vec<DVec3> = (0..n)
        .map(|i| {
            let (a, b) = (inward(i + n - 1), inward(i));
            let aside = (a + b) * INSET / (1.0 + a.dot(b)).max(0.2);
            rim[i] + aside.extend(0.0) - down
        })
        .collect();
    let folded = (0..n).any(|i| {
        let edge = |ring: &[DVec3]| (ring[(i + 1) % n] - ring[i]).truncate();
        edge(rim).dot(edge(&inset)) < 0.0
    });
    if folded {
        return rim.iter().map(|p| *p - down).collect();
    }
    inset
}

/// Whether no part of a cutter's rims lies under the saved ground (never where the ground is
/// unknown). OMSI 2 cuts nothing for such a cutter, so a tunnel mouth on level ground stays open.
pub fn rims_above_ground(rims: &[Vec<DVec3>], ground_at: &dyn Fn(f64, f64) -> Option<f64>) -> bool {
    let above = |p: DVec3| ground_at(p.x, p.y).is_some_and(|ground| p.z > ground);
    rims.iter().all(|rim| {
        (0..rim.len()).all(|i| {
            let (a, b) = (rim[i], rim[(i + 1) % rim.len()]);
            let steps = a.truncate().distance(b.truncate()).ceil().max(1.0) as usize;
            (0..steps).all(|k| above(a.lerp(b, k as f64 / steps as f64)))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{inset_rim, rims_above_ground};
    use crate::{
        MeshData, SplineCurve, hole_mesh_outlines, hole_mesh_rims, spline_hole_outlines,
        spline_hole_rims,
    };
    use glam::{DVec2, DVec3, Mat4, Vec3};
    use omsi_map::MapSpline;
    use omsi_scenery::Spline;

    fn face(mesh: &mut MeshData, corners: [Vec3; 3]) {
        // Distinct vertices for every face are ordinary material/UV seams.
        let base = mesh.positions.len() as u32;
        mesh.positions.extend(corners);
        mesh.indices.extend([base, base + 1, base + 2]);
    }

    fn quad(mesh: &mut MeshData, [a, b, c, d]: [Vec3; 4]) {
        face(mesh, [a, b, c]);
        face(mesh, [d, c, a]); // Deliberately mixed winding.
    }

    #[test]
    fn touching_profile_fans_keep_separate_rims_through_uv_seams() {
        let a = Vec3::new(40.0, 40.0, 2.0);
        let profiles = [
            [
                a,
                a + Vec3::X * 10.0,
                a + Vec3::new(10.0, 6.0, 0.0),
                a + Vec3::Y * 6.0,
            ],
            [
                a,
                a - Vec3::X * 10.0,
                a - Vec3::new(10.0, 5.0, 0.0),
                a - Vec3::Y * 5.0,
            ],
            [
                a,
                a + Vec3::new(-4.0, 4.0, 0.0),
                a + Vec3::new(-4.0, 4.0, 6.0),
                a + Vec3::Z * 6.0,
            ],
        ];
        let mut mesh = MeshData::default();
        for points in profiles {
            quad(&mut mesh, points);
        }
        let transform = Mat4::from_rotation_x(0.3);
        let origin = DVec3::new(1e6, 2e6, 30.0);
        let rims = hole_mesh_rims(&mesh, &transform, origin);
        assert_eq!(rims.len(), 3); // Six open edges meet at the welded shared corner.
        for points in profiles {
            let expected = points.map(|p| origin + transform.transform_point3(p).as_dvec3());
            assert!(
                rims.iter()
                    .any(|r| r.len() == 4 && expected.iter().all(|p| r.contains(p)))
            );
        }
        assert_eq!(rims, hole_mesh_rims(&mesh, &transform, origin));
    }

    #[test]
    fn ambiguous_face_junction_does_not_discard_an_independent_open_rim() {
        let [a, b] = [Vec3::ZERO, Vec3::X];
        let mut mesh = MeshData::default();
        for c in [Vec3::Y, -Vec3::Y, Vec3::Z] {
            face(&mut mesh, [a, b, c]);
        }
        let separate = [
            Vec3::new(10.0, 10.0, 2.0),
            Vec3::new(12.0, 10.0, 2.0),
            Vec3::new(10.0, 12.0, 2.0),
        ];
        face(&mut mesh, separate);
        let rims = hole_mesh_rims(&mesh, &Mat4::IDENTITY, DVec3::ZERO);
        assert_eq!(rims.len(), 1);
        assert_eq!(rims[0].len(), 3);
        assert!(separate.iter().all(|p| rims[0].contains(&p.as_dvec3())));
    }

    #[test]
    fn spline_rims_keep_authored_height_cant_mirror_and_end_modes() {
        let def = Spline {
            half_cant_width: Some(2.0),
            terrain_hole_profiles: vec![vec![[-2.0, 0.25, -0.5], [2.0, 0.75, -0.25]]],
            ..Default::default()
        };
        let curve = SplineCurve::from_map(
            &MapSpline {
                pos: [40.0, 40.0, 10.0],
                length: 20.0,
                grad_start: 10.0,
                grad_end: 10.0,
                cant_start: 10.0,
                cant_end: 10.0,
                ..Default::default()
            },
            DVec2::ZERO,
        );
        for mirror in [false, true] {
            for mode in 1..=4 {
                let rims = spline_hole_rims(&def, &curve, mirror, mode);
                let projected: Vec<Vec<_>> = rims
                    .iter()
                    .map(|r| r.iter().map(|p| p.truncate()).collect())
                    .collect();
                assert_eq!(spline_hole_outlines(&def, &curve, mirror, mode), projected);
                for p in &rims[0] {
                    let x = p.x - 40.0;
                    let authored_x = if mirror { -x } else { x };
                    let z = if authored_x < 0.0 { 0.25 } else { 0.75 };
                    assert!((p.z - (10.0 + (p.y - 40.0) * 0.1 + z - x * 0.1)).abs() < 1e-6);
                }
                let min_y = rims[0].iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
                let max_y = rims[0]
                    .iter()
                    .map(|p| p.y)
                    .fold(f64::NEG_INFINITY, f64::max);
                assert_eq!(min_y, if mode > 2 { 40.0 } else { 39.5 });
                assert_eq!(max_y, if mode & 1 == 0 { 60.0 } else { 60.5 });
            }
        }
    }

    #[test]
    fn automatic_holes_reject_inverted_wire_profiles_but_keep_authored_narrow_cuts() {
        use omsi_scenery::sli::{SplineProfile, SplineProfilePoint};
        let profile = |x0, x1, z| SplineProfile {
            points: [x0, x1]
                .into_iter()
                .map(|x| SplineProfilePoint {
                    x,
                    z,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut def = Spline {
            profiles: vec![
                profile(-2.0, 2.0, 0.0),
                profile(0.0, 0.02, 5.0), // The two 3 cm insets invert a thin wire.
                profile(0.0, 0.06, 6.0), // An exactly collapsed trough also has no width.
            ],
            ..Default::default()
        };
        let curve = SplineCurve::from_map(
            &MapSpline {
                pos: [40.0, 40.0, 10.0],
                length: 20.0,
                ..Default::default()
            },
            DVec2::ZERO,
        );
        assert_eq!(crate::terrain_hole_profiles(&def).len(), 1);
        for mirror in [false, true] {
            let rims = spline_hole_rims(&def, &curve, mirror, 1);
            assert_eq!(rims.len(), 1);
        }
        // Width validity is independent of elevation: an authored elevated surface
        // with enough room for both insets still connects to the terrain.
        def.profiles.push(profile(3.0, 5.0, 20.0));
        assert_eq!(crate::terrain_hole_profiles(&def).len(), 2);
        let rims = spline_hole_rims(&def, &curve, false, 1);
        assert!(rims.iter().flatten().any(|p| p.z > 29.0));

        let authored = vec![vec![[0.0, 5.0, 0.0], [0.02, 5.0, 0.0]]];
        def.terrain_hole_profiles = authored.clone();
        assert_eq!(crate::terrain_hole_profiles(&def), authored);
        let rims = spline_hole_rims(&def, &curve, false, 1);
        assert_eq!(rims.len(), 1);
        assert!(rims[0].iter().any(|p| p.z == 15.0));
    }

    #[test]
    fn object_rims_weld_seams_keep_transformed_heights_and_reject_closed_meshes() {
        let a = Vec3::new(0.0, 0.0, -2.0);
        let b = Vec3::new(4.0, 0.0, -1.0);
        let c = Vec3::new(4.0, 3.0, 0.0);
        let d = Vec3::new(0.0, 3.0, 1.0);
        let mesh = MeshData {
            positions: vec![a, b, c, a, c, d],
            indices: vec![0, 1, 2, 3, 4, 5],
            ..Default::default()
        };
        let transform = Mat4::from_rotation_x(0.3);
        let origin = DVec3::new(1e6, 2e6, 50.0);
        let rims = hole_mesh_rims(&mesh, &transform, origin);
        assert_eq!(rims.len(), 1);
        assert_eq!(rims[0].len(), 4);
        for p in [a, b, c, d] {
            assert!(rims[0].contains(&(origin + transform.transform_point3(p).as_dvec3())));
        }
        let outline = hole_mesh_outlines(&mesh, &transform, origin);
        assert_eq!(outline[0].len(), 4);
        assert!(rims[0].iter().all(|p| outline[0].contains(&p.truncate())));
        let closed = MeshData {
            positions: vec![a, b, c, d],
            indices: vec![0, 1, 2, 0, 3, 1, 1, 3, 2, 0, 2, 3],
            ..Default::default()
        };
        assert!(hole_mesh_rims(&closed, &transform, origin).is_empty());
        let branched = MeshData {
            positions: vec![a, b, c, d, Vec3::new(-2.0, 1.0, 0.0)],
            indices: vec![0, 1, 2, 0, 3, 4],
            ..Default::default()
        };
        let rims = hole_mesh_rims(&branched, &transform, origin);
        assert_eq!(rims.len(), 2);
        assert!(rims.iter().all(|r| r.len() == 3));
    }

    /// `Tramtunnel_Loch.o3d` and OMSI 2's `.hole` file for it.
    #[test]
    fn a_cutter_cuts_three_centimetres_inside_its_rim() {
        let rim = [
            DVec3::new(-3.5927, 0.9, 4.75),
            DVec3::new(-3.5927, 0.2, 0.0),
            DVec3::new(3.5927, 0.2, 0.0),
            DVec3::new(3.5927, 0.9, 4.75),
        ];
        let expected = [
            DVec3::new(-3.5627, 0.87, 4.747),
            DVec3::new(-3.5627, 0.23, -0.003),
            DVec3::new(3.5627, 0.23, -0.003),
            DVec3::new(3.5627, 0.87, 4.747),
        ];
        let turned: Vec<_> = rim.iter().rev().copied().collect();
        for (got, want) in [
            (inset_rim(&rim), expected.to_vec()),
            (inset_rim(&turned), expected.iter().rev().copied().collect()),
        ] {
            assert!(
                got.iter().zip(&want).all(|(a, b)| a.distance(*b) < 1e-9),
                "{got:?}"
            );
        }
        let thin = [
            DVec3::ZERO,
            DVec3::X,
            DVec3::new(1.0, 0.04, 0.0),
            DVec3::Y * 0.04,
        ];
        assert!(
            inset_rim(&thin)
                .iter()
                .zip(&thin)
                .all(|(a, b)| a.truncate() == b.truncate())
        );
    }

    /// The portals of Grande Porto 2022 (#5404) stand on level ground, which OMSI 2 leaves whole;
    /// the one of #4848 stands in a hill, which it cuts.
    #[test]
    fn a_portal_on_level_ground_cuts_nothing_and_one_in_a_hill_does() {
        let portal = [vec![
            DVec3::new(-7.47, 9.1, 0.097),
            DVec3::new(-7.47, 5.63, 7.176),
            DVec3::new(7.47, 5.63, 7.176),
            DVec3::new(7.47, 9.1, 0.097),
            DVec3::new(7.47, 10.07, 0.097),
            DVec3::new(-7.47, 10.07, 0.097),
        ]];
        assert!(rims_above_ground(&portal, &|_, _| Some(0.0)));
        assert!(!rims_above_ground(&portal, &|_, y| Some(if y < 6.0 {
            8.0
        } else {
            0.0
        })));
        let ridge = |x: f64, _: f64| Some(1.0 - x.abs());
        assert!(!rims_above_ground(&portal, &ridge));
        assert!(!rims_above_ground(&portal, &|_, _| None));
    }
}
