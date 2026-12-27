//! How far a vehicle's body, or an object, really reaches: its `[boundingbox]` is cut down to it
//! where it is run into (`omsi_vehicle::cut_box`).

use omsi_geometry::MeshData;

/// A body that covers less of its box than this is not all there (meshes missing or unread).
const COVERED: f32 = 0.8;
const CLEAR: f32 = 0.02;
const BUMPER_FROM: f32 = 0.35;
/// The roof of a bus: an object higher up is not met by one.
const ROOF: f32 = 3.2;

/// `[left, right, rear, front]` of the body around `bb`, or None where the meshes do not
/// account for the box. The mirrors, higher up, and the shadow, on the ground, are not in it.
pub fn body_reach<'a>(
    meshes: impl Iterator<Item = &'a MeshData>,
    bb: [f32; 6],
) -> Option<[f32; 4]> {
    let reach = reach_below(meshes, (bb[2] * 0.45).clamp(0.85, 1.6))?;
    let covers = reach[1] - reach[0] >= COVERED * bb[0] && reach[3] - reach[2] >= COVERED * bb[1];
    covers.then_some(reach)
}

/// `[left, right, rear, front]` of what a bus can touch of an object.
pub fn object_reach<'a>(meshes: impl Iterator<Item = &'a MeshData>) -> Option<[f32; 4]> {
    reach_below(meshes, ROOF)
}

fn reach_below<'a>(meshes: impl Iterator<Item = &'a MeshData>, top: f32) -> Option<[f32; 4]> {
    let mut reach = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for mesh in meshes {
        let at = |i: &u32| mesh.positions.get(*i as usize).copied();
        for corners in mesh.indices.chunks_exact(3) {
            let [Some(a), Some(b), Some(c)] = [0, 1, 2].map(|k| at(&corners[k])) else {
                continue;
            };
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
            if lo.z < top && hi.z > BUMPER_FROM {
                reach[0] = reach[0].min(lo.x);
                reach[1] = reach[1].max(hi.x);
                reach[2] = reach[2].min(lo.y);
                reach[3] = reach[3].max(hi.y);
            }
        }
    }
    let [left, right, rear, front] = reach;
    (left <= right).then_some([left - CLEAR, right + CLEAR, rear - CLEAR, front + CLEAR])
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    /// A mesh of two triangles standing from corner to corner of a box.
    fn block(lo: [f32; 3], hi: [f32; 3]) -> MeshData {
        let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
        MeshData {
            positions: vec![lo, hi, lo.with_z(hi.z), hi.with_z(lo.z)],
            indices: vec![0, 1, 2, 0, 1, 3],
            ..Default::default()
        }
    }

    fn crash_box(meshes: &[MeshData], bb: [f32; 6]) -> [f32; 6] {
        let def = omsi_vehicle::Vehicle {
            bounding_box: Some(bb),
            body_reach: body_reach(meshes.iter(), bb),
            ..Default::default()
        };
        def.crash_box().unwrap()
    }

    fn sides(bb: [f32; 6]) -> [f32; 4] {
        let (x, y) = (bb[0] * 0.5, bb[1] * 0.5);
        [bb[3] - x, bb[3] + x, bb[4] - y, bb[4] + y]
    }

    const AUDI_A4: [f32; 6] = [1.95, 4.7, 1.9, 0.0, 0.1, 1.06];

    /// The Audi A4 of the AI traffic: its box stands 26 cm ahead of its nose, 10 cm out at
    /// the sides, and ends short of its tail.
    #[test]
    fn a_box_ahead_of_the_nose_is_cut_to_it_and_never_grows() {
        let body = block([-0.88, -2.41, 0.2], [0.88, 2.19, 1.4]);
        let mirrors = block([-1.05, 0.6, 0.9], [1.05, 0.8, 1.1]);
        let shadow = block([-1.4, -2.9, 0.0], [1.4, 2.9, 0.01]);
        let bb = crash_box(&[body, mirrors, shadow], AUDI_A4);
        for (got, want) in sides(bb).into_iter().zip([-0.90, 0.90, -2.25, 2.21]) {
            assert!((got - want).abs() < 1e-4, "{bb:?}");
        }
        assert_eq!([bb[2], bb[5]], [1.9, 1.06]);
    }

    #[test]
    fn a_model_without_its_body_leaves_the_box_alone() {
        let seats = block([-0.6, -1.0, 0.4], [0.6, 1.0, 1.0]);
        assert_eq!(crash_box(&[seats], AUDI_A4), AUDI_A4);
        assert_eq!(crash_box(&[], AUDI_A4), AUDI_A4);
    }

    /// The stock bus stop pole: its box reaches 20 cm past the post on the side without the
    /// sign, and the lamp far above it is out of a bus's way.
    #[test]
    fn a_stop_sign_is_met_at_its_post() {
        let post = block([-0.05, -0.04, 0.0], [0.05, 0.04, 2.6]);
        let sign = block([-0.05, -0.02, 2.0], [0.49, 0.02, 2.5]);
        let lamp = block([-2.0, -0.2, 5.0], [0.0, 0.2, 5.2]);
        let reach = object_reach([&post, &sign, &lamp].into_iter()).unwrap();
        let bb = omsi_vehicle::cut_box([0.5, 0.1, 2.6, 0.0, 0.0, 1.3], reach);
        for (got, want) in sides(bb).into_iter().zip([-0.07, 0.25, -0.05, 0.05]) {
            assert!((got - want).abs() < 1e-4, "{bb:?}");
        }
        assert_eq!(object_reach([&lamp].into_iter()), None);
    }
}
