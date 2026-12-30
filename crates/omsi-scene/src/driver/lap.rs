//! The driver's lap in the driver's own view, under the hands of that view: a copy of the figure
//! sitting back, cut off at the waist. The figure itself leans over the wheel for the mirrors.

use super::cab_fold::fold_above_waist;
use super::*;

pub(super) struct Lap {
    meshes: Vec<(MeshId, usize)>,
    /// The height of the seat it was bent for.
    pub height: f32,
    shown: bool,
}

impl Lap {
    pub(super) fn new(
        figure: &DriverFigure,
        renderer: &Renderer,
        scene: &mut Scene,
        at: DVec3,
    ) -> Lap {
        let bones = figure.omsi_seat_bones();
        let hip = Vec3::Z * figure.ty.def.seat_height;
        let mut materials = figure.own.1.iter().copied();
        let mut meshes = Vec::new();
        for m in &figure.ty.meshes {
            let mats: Vec<MaterialId> = materials.by_ref().take(m.materials.len()).collect();
            let mut data = m.data.clone();
            skin(m, &bones, &mut data.positions, &mut data.normals);
            fold_above_waist(m, &mut data.positions, hip);
            let mesh = renderer.add_mesh(scene, &data);
            let inst = renderer.add_instance(scene, mesh, at, Mat4::IDENTITY, mats);
            renderer.set_params(scene, inst, &[], false, &[]);
            renderer.set_window_only(scene, inst, true);
            meshes.push((mesh, inst));
        }
        Lap {
            meshes,
            height: figure.hip.z - figure.floor.z,
            shown: false,
        }
    }

    pub(super) fn instances(&self) -> impl Iterator<Item = usize> + '_ {
        self.meshes.iter().map(|m| m.1)
    }

    pub(super) fn show(&mut self, renderer: &Renderer, scene: &mut Scene, on: bool) {
        if self.shown == on {
            return;
        }
        self.shown = on;
        for inst in self.instances() {
            renderer.set_params(scene, inst, &[], on, &[]);
        }
    }

    pub(super) fn release(self, renderer: &Renderer, scene: &mut Scene) {
        for (mesh, inst) in self.meshes {
            renderer.set_window_only(scene, inst, false);
            renderer.remove_instance(scene, inst);
            renderer.free_mesh(scene, mesh);
        }
    }
}
