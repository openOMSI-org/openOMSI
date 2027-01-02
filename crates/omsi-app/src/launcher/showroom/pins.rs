//! Match only the repaint variables the launcher offers. A hidden variant still
//! needs a handle so the player can switch it back on.
use super::{PreviewView, Showroom};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

fn project(matrix: Mat4, point: Vec3) -> Option<[f32; 3]> {
    let p = matrix * point.extend(1.);
    if !p.is_finite() || p.w <= 0. || p.z < 0. || p.z > p.w || p.x.abs() > p.w || p.y.abs() > p.w {
        return None;
    }
    Some([0.5 + 0.5 * p.x / p.w, 0.5 - 0.5 * p.y / p.w, p.w])
}

impl Showroom {
    /// Explicit toolbar views only. Selecting a Setvar never moves the camera.
    pub(crate) fn studio_view(&mut self, name: &str) {
        let (yaw, pitch) = match name {
            "studio-rear" => (0., 6.),
            "studio-roof" => (270., 88.),
            "studio-home" => (215., 8.),
            _ => {
                if let Some(view) = PreviewView::from_name(name) {
                    self.set_view(view);
                }
                return;
            }
        };
        self.set_view(PreviewView::Outside);
        self.yaw_to = self.yaw + (yaw - self.yaw + 180.).rem_euclid(360.) - 180.;
        self.pitch_to = pitch;
        self.zoom_to = 1.;
        self.dirty = true;
    }

    pub(crate) fn setvar_pins<'a>(
        &self,
        names: impl Iterator<Item = &'a str>,
    ) -> Vec<(&'a str, [f32; 2])> {
        let (Some(matrix), Some(vehicle)) = (
            self.pin_projection,
            self.shown.as_ref().and_then(|s| s.vehicle.as_ref()),
        ) else {
            return vec![];
        };
        let mut candidates: BTreeMap<_, _> = names
            .take(256)
            .map(|n| (n.to_ascii_lowercase(), (n, None::<[f32; 3]>)))
            .collect();
        let mut scan = |ty: &omsi_sim::VehicleType,
                        position: Vec3,
                        transform: &dyn Fn(usize) -> Mat4| {
            for (i, (mesh, (lo, hi))) in ty.meshes.iter().zip(&ty.mesh_boxes).enumerate() {
                let bit = if self.view == PreviewView::Outside {
                    1
                } else {
                    2
                };
                if (mesh.viewpoint != 0 && mesh.viewpoint & bit == 0) || lo == hi {
                    continue;
                }
                let Some(def) = ty.model.meshes.get(mesh.def_index) else {
                    continue;
                };
                for cond in def.visible_groups().flatten() {
                    let Some((_, best)) = candidates.get_mut(&cond.variable.to_ascii_lowercase())
                    else {
                        continue;
                    };
                    let world = position + transform(i).transform_point3((*lo + *hi) * 0.5);
                    // Repeated parts (e.g. four wheel covers) share a setting.
                    // Show the closest in-frame instance, not their average under the floor.
                    if let Some(p) = project(matrix, world)
                        && best.is_none_or(|b| p[2] < b[2])
                    {
                        *best = Some(p);
                    }
                }
            }
        };
        scan(&vehicle.ty, vehicle.position.as_vec3(), &|i| {
            vehicle.mesh_local_transform(i)
        });
        for part in &vehicle.trailers {
            scan(&part.ty, part.position.as_vec3(), &|i| {
                part.mesh_local_transform(i)
            });
        }
        candidates
            .into_values()
            .filter_map(|(n, p)| p.map(|[x, y, _]| (n, [x, y])))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picture_coordinates_are_top_left_and_clipped() {
        assert_eq!(
            project(Mat4::IDENTITY, Vec3::new(-0.5, 0.5, 0.2)),
            Some([0.25, 0.25, 1.0])
        );
        for p in [Vec3::X * 2., Vec3::NEG_Z, Vec3::Z * 2., Vec3::NAN] {
            assert!(project(Mat4::IDENTITY, p).is_none());
        }
        assert!(project(Mat4::ZERO, Vec3::ZERO).is_none());
    }
}
