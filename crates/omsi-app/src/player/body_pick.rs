//! Local-space broad phase for repeated cab and body picks. The bounds stay
//! valid as parts move. Reloading the vehicle replaces the type and its cache.
use super::Player;
use glam::{Mat4, Vec3};
use omsi_geometry::MeshData;
use std::sync::{Arc, Weak};

#[derive(Default)]
pub(crate) struct BodyPick {
    ty: Weak<omsi_sim::VehicleType>,
    bounds: Vec<Vec<(Vec3, Vec3)>>,
    candidates: Vec<u32>,
}

impl Player {
    pub(super) fn body_mesh_hit(&self, i: usize, o: Vec3, d: Vec3, xf: &Mat4) -> Option<f32> {
        let ty = &self.vehicle.ty;
        let mesh = &ty.meshes[i].data;
        if mesh.indices.len() < BLOCK * 4 {
            return omsi_geometry::ray_mesh(o, d, mesh, xf);
        }
        let mut cache = self.body_pick.lock().unwrap_or_else(|e| e.into_inner());
        if cache.ty.as_ptr() != Arc::as_ptr(ty) {
            cache.ty = Arc::downgrade(ty);
            cache.bounds = vec![Vec::new(); ty.meshes.len()];
        }
        let BodyPick {
            bounds, candidates, ..
        } = &mut *cache;
        hit(mesh, &mut bounds[i], candidates, o, d, xf)
    }
}

const BLOCK: usize = 3 * 32;

fn hit(
    mesh: &MeshData,
    bounds: &mut Vec<(Vec3, Vec3)>,
    candidates: &mut Vec<u32>,
    o: Vec3,
    d: Vec3,
    xf: &Mat4,
) -> Option<f32> {
    if bounds.is_empty() {
        bounds.extend(mesh.indices.chunks(BLOCK).map(|chunk| {
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for &index in chunk {
                let v = mesh.positions[index as usize];
                lo = lo.min(v);
                hi = hi.max(v);
            }
            let pad = Vec3::splat(0.001);
            (lo - pad, hi + pad)
        }));
    }
    let inv = xf.inverse();
    let start = inv.transform_point3(o);
    let reciprocal = inv.transform_vector3(d).recip();
    candidates.clear();
    for (k, &(lo, hi)) in bounds.iter().enumerate() {
        let a = (lo - start) * reciprocal;
        let b = (hi - start) * reciprocal;
        // A parallel ray on a face gives 0 * infinity. Keep ambiguous
        // blocks for the exact test, in the model's original triangle order.
        if !a.is_nan() && !b.is_nan() && a.min(b).max_element().max(0.0) > a.max(b).min_element() {
            continue;
        }
        let first = k * BLOCK;
        let count = BLOCK.min(mesh.indices.len() - first) / 3;
        candidates.extend((0..count).map(|n| (first + 3 * n) as u32));
    }
    omsi_geometry::ray_triangles_inv(o, d, mesh, &inv, candidates)
}

#[test]
fn picks_match_full_scan_across_blocks_and_transforms() {
    let mut mesh = MeshData::default();
    for i in 0..137 {
        let p = Vec3::new((i % 7) as f32, 136.0 - i as f32, 0.);
        mesh.positions.extend([p, p + Vec3::X, p + Vec3::Z]);
        mesh.indices.extend([3 * i, 3 * i + 1, 3 * i + 2]);
    }
    let mut bounds = Vec::new();
    let mut candidates = Vec::new();
    for xf in [
        Mat4::IDENTITY,
        Mat4::from_rotation_z(0.4) * Mat4::from_scale(Vec3::new(1., 2., -1.)),
    ] {
        for x in [-2., 0., 0.25, 3.25, 5., 7., 10.] {
            for dir in [Vec3::Y, -Vec3::Y, Vec3::Z] {
                let o = xf.transform_point3(Vec3::new(x, -1., 0.25));
                let d = xf.transform_vector3(dir).normalize();
                assert_eq!(
                    hit(&mesh, &mut bounds, &mut candidates, o, d, &xf),
                    omsi_geometry::ray_mesh(o, d, &mesh, &xf)
                );
            }
        }
    }
}
