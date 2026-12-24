//! The box the picture knows a vehicle's own body by, its panes included.

use super::VehicleInstance;
use super::VehicleType;
use super::is_rain_layer;

/// The furthest a pane may stand out of the `[boundingbox]` and still be taken in (m).
const REACH: f32 = 1.0;

impl VehicleType {
    /// `body_box`, its ends moved out to the panes that stand beyond them. Some mods declare a
    /// box shorter than the body (the Jelcz 120M3's ends 0.43 m behind its windscreen), and the
    /// picture took such a windscreen for another vehicle's: it drew the traffic's rain on it,
    /// which no wiper clears (#4924). The collisions keep the declared box.
    fn glazed_box(&self) -> Option<[f32; 6]> {
        let mut bb = self.body_box()?;
        let (rear, front) = (bb[4] - bb[1] * 0.5, bb[4] + bb[1] * 0.5);
        let (mut lo, mut hi) = (rear, front);
        for (vm, (a, b)) in self.meshes.iter().zip(&self.mesh_boxes) {
            let ahead = b.y > hi && b.y <= front + REACH;
            let behind = a.y < lo && a.y >= rear - REACH;
            // (the box first: it leaves next to no mesh whose material is looked at)
            if !(ahead || behind) || !vm.overrides.iter().any(is_pane) {
                continue;
            }
            if ahead {
                hi = b.y;
            }
            if behind {
                lo = a.y;
            }
        }
        if (lo, hi) != (rear, front) {
            bb[1] = hi - lo;
            bb[4] = (hi + lo) * 0.5;
        }
        Some(bb)
    }
}

impl VehicleInstance {
    /// Its type's box with the panes in (`VehicleType::glazed_box`), worked out once.
    pub fn glazed_box(&self) -> Option<[f32; 6]> {
        *self.glazed_box.get_or_init(|| self.ty.glazed_box())
    }
}

/// Window glass: a layer of rain, or a blended material that mirrors its surroundings.
fn is_pane(m: &omsi_model::MaterialDef) -> bool {
    m.alphascale.as_deref().is_some_and(is_rain_layer) || (m.alpha == 2 && m.envmap.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec3};

    /// A bus with the Jelcz 120M3's `[boundingbox]` and `meshes`: each from `y0` to `y1`.
    fn bus(meshes: &[(f32, f32, omsi_model::MaterialDef)]) -> VehicleType {
        VehicleType {
            def: omsi_vehicle::Vehicle {
                bounding_box: Some([2.5, 11.8, 3.0, -0.05, -0.5, 2.28]),
                ..Default::default()
            },
            model: Default::default(),
            model_dir: Default::default(),
            program: Default::default(),
            meshes: meshes
                .iter()
                .map(|(_, _, m)| crate::vehicle::VehicleMesh {
                    def_index: 0,
                    data: Default::default(),
                    file: Default::default(),
                    stamp: 0,
                    materials: Vec::new(),
                    overrides: vec![m.clone()],
                    pivot: Mat4::IDENTITY,
                    viewpoint: 0,
                    skin: Vec::new(),
                    keep_winding: false,
                })
                .collect(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: meshes
                .iter()
                .map(|(y0, y1, _)| (Vec3::new(-1.2, *y0, 1.5), Vec3::new(1.2, *y1, 2.7)))
                .collect(),
        }
    }

    fn rain() -> omsi_model::MaterialDef {
        omsi_model::MaterialDef {
            alphascale: Some("Rain_Window_Wiped_Wetness".into()),
            ..Default::default()
        }
    }

    fn glass() -> omsi_model::MaterialDef {
        omsi_model::MaterialDef {
            alpha: 2,
            envmap: Some(("envmap.bmp".into(), 0.15)),
            ..Default::default()
        }
    }

    fn ends(ty: &VehicleType) -> (f32, f32) {
        let bb = ty.glazed_box().unwrap();
        // (nothing but its length changes)
        assert_eq!(
            [bb[0], bb[2], bb[3], bb[5]],
            [2.5, 3.0, -0.05, 2.28],
            "{bb:?}"
        );
        (bb[4] - bb[1] * 0.5, bb[4] + bb[1] * 0.5)
    }

    fn near(got: (f32, f32), want: (f32, f32)) {
        assert!(
            (got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4,
            "{got:?}, not {want:?}"
        );
    }

    #[test]
    fn a_windscreen_ahead_of_a_short_box_is_the_vehicles_own() {
        near(ends(&bus(&[(5.6, 5.83, rain())])), (-6.4, 5.83));
        near(
            ends(&bus(&[(5.6, 5.83, glass()), (-6.7, -6.5, glass())])),
            (-6.7, 5.83),
        );
        // the declared box stays the body's
        let ty = bus(&[(5.6, 5.83, rain())]);
        assert_eq!(ty.body_box(), ty.def.bounding_box);
    }

    #[test]
    fn only_panes_near_the_box_move_its_ends() {
        // a windscreen inside, a mirror's arm ahead, a stray pane far off
        let ty = bus(&[
            (5.1, 5.3, rain()),
            (5.2, 5.9, Default::default()),
            (5.0, 40.0, glass()),
        ]);
        assert_eq!(ty.glazed_box(), ty.def.bounding_box);
    }
}
