//! How far a vehicle's body reaches at the height of its bumpers: its `[boundingbox]` is cut
//! down to it where vehicles are crashed into (`omsi_vehicle::Vehicle::crash_box`).

use super::VehicleMesh;

/// A body that covers less of its box than this is not all there (meshes missing or unread).
const COVERED: f32 = 0.8;
const CLEAR: f32 = 0.02;
const BUMPER_FROM: f32 = 0.35;

/// `[left, right, rear, front]` of the body around `bb`, or None where the meshes do not
/// account for the box. The mirrors, higher up, and the shadow, on the ground, are not in it.
pub(super) fn body_reach(meshes: &[VehicleMesh], bb: [f32; 6]) -> Option<[f32; 4]> {
    let top = (bb[2] * 0.45).clamp(0.85, 1.6);
    let mut reach = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for mesh in meshes {
        let at = |i: &u32| mesh.data.positions.get(*i as usize).copied();
        for corners in mesh.data.indices.chunks_exact(3) {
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
    let covers = reach[1] - reach[0] >= COVERED * bb[0] && reach[3] - reach[2] >= COVERED * bb[1];
    covers.then(|| {
        let [left, right, rear, front] = reach;
        [left - CLEAR, right + CLEAR, rear - CLEAR, front + CLEAR]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec3};

    /// A mesh of two triangles standing from corner to corner of a box.
    fn block(lo: [f32; 3], hi: [f32; 3]) -> VehicleMesh {
        let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
        VehicleMesh {
            def_index: 0,
            data: omsi_geometry::MeshData {
                positions: vec![lo, hi, lo.with_z(hi.z), hi.with_z(lo.z)],
                indices: vec![0, 1, 2, 0, 1, 3],
                ..Default::default()
            },
            file: Default::default(),
            stamp: 0,
            materials: Vec::new(),
            overrides: Vec::new(),
            pivot: Mat4::IDENTITY,
            viewpoint: 0,
            skin: Vec::new(),
            keep_winding: false,
        }
    }

    fn crash_box(meshes: &[VehicleMesh], bb: [f32; 6]) -> [f32; 6] {
        let def = omsi_vehicle::Vehicle {
            bounding_box: Some(bb),
            body_reach: body_reach(meshes, bb),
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
}
