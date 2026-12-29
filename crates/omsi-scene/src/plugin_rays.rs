//! What a plugin's ray meets of the player's bus (`omsi.bus.raycast`).

use glam::{Mat4, Vec3};
use omsi_sim::vehicle::MeshProps;
use omsi_sim::{VehicleInstance, VehicleType};
use std::collections::HashMap;

/// In the model's frame of `section` (0: the bus, 1, 2, ...: coupled behind it).
pub struct Ray {
    pub from: Vec3,
    pub dir: Vec3,
    pub max: f32,
    pub section: usize,
    pub inside: bool,
    pub glass: bool,
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub distance: f32,
    pub mesh: usize,
    pub normal: Vec3,
}

/// A sphere round each mesh of the bus's sections, so that a ray looks at a few of them only.
#[derive(Default)]
pub struct Spheres {
    of: Option<u64>,
    round: HashMap<usize, Vec<(Vec3, f32)>>,
}

/// Bit 2 of `[viewpoint]`: seen from inside.
pub fn drawn_inside(v: &VehicleInstance, i: usize) -> bool {
    let at = v.ty.meshes[i].viewpoint;
    v.mesh_props.get(i).is_some_and(|p| p.visible) && (at == 0 || at & 2 != 0)
}

impl Spheres {
    /// `bus`: a number of the vehicle's own, the spheres are kept while it stays.
    pub fn cast(&mut self, bus: u64, v: &VehicleInstance, ray: &Ray) -> Option<Hit> {
        let (ty, moved, shown): (&VehicleType, &[Mat4], &[MeshProps]) = match ray.section {
            0 => (&v.ty, &v.mesh_transforms, &v.mesh_props),
            n => {
                let t = v.trailers.get(n - 1)?;
                (&t.ty, &t.mesh_transforms, &t.mesh_props)
            }
        };
        if self.of != Some(bus) {
            self.of = Some(bus);
            self.round.clear();
        }
        let round = self.round.entry(ray.section).or_insert_with(|| {
            (ty.meshes.iter())
                .map(|m| omsi_geometry::bounding_sphere(&m.data.positions))
                .collect()
        });
        let (o, d) = (ray.from, ray.dir.try_normalize()?);
        let mut best: Option<Hit> = None;
        for (i, m) in ty.meshes.iter().enumerate() {
            let glass = || (ty.model.meshes[m.def_index].materials.iter()).any(|m| m.alpha == 2);
            let hidden = shown.get(i).is_some_and(|p| !p.visible);
            if hidden
                || (ray.inside && ray.section == 0 && !drawn_inside(v, i))
                || (!ray.glass && glass())
            {
                continue;
            }
            let back = moved.get(i).copied().unwrap_or(Mat4::IDENTITY).inverse();
            let (lo, ld) = (back.transform_point3(o), back.transform_vector3(d));
            let scale = ld.length();
            let Some(&(middle, r)) = round.get(i).filter(|_| scale > 1e-6) else {
                continue;
            };
            if !omsi_geometry::ray_near_sphere(lo, ld / scale, middle, r) {
                continue;
            }
            let Some(hit) = omsi_geometry::ray_mesh_hit(lo, ld, &m.data, &Mat4::IDENTITY) else {
                continue;
            };
            if hit.t > best.map_or(ray.max, |b| b.distance) {
                continue;
            }
            let [a, b, c] =
                [0, 1, 2].map(|k| m.data.positions[m.data.indices[hit.index + k] as usize]);
            let out = back.transpose().transform_vector3((b - a).cross(c - a));
            let out = out.normalize_or(-d);
            best = Some(Hit {
                distance: hit.t,
                mesh: i,
                normal: if out.dot(d) > 0.0 { -out } else { out },
            });
        }
        best
    }
}
