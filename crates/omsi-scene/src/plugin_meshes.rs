//! The plugins' own meshes (`omsi.mesh`) as scene meshes: each one its triangles in one colour,
//! lit and shaded as any mesh of the scene. Only the meshes that changed are made again (their
//! vertices rewritten when the shape keeps its triangles); one tied to the bus follows the
//! bus's drawn pose.

use std::collections::HashMap;

use glam::{DVec3, Mat4, Quat, Vec2, Vec3};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::VehicleInstance;

/// A plugin's mesh as the scene draws it (see `omsi_plugin::api::meshes::PluginMesh`).
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub color: [f32; 4],
    pub on_bus: bool,
    pub origin: [f64; 3],
    /// Pitch, roll, heading (degrees; heading clockwise from north).
    pub rotation: [f32; 3],
    pub two_sided: bool,
}

/// A mesh's key: its plugin's and the plugin's own id for it.
pub type MeshKey = (u64, String);

struct Drawn {
    mesh: MeshId,
    instance: usize,
    material: MaterialId,
    drawn: Mesh,
}

/// What the scene holds of the plugins' meshes.
#[derive(Default)]
pub struct PluginMeshes {
    scene: u64,
    drawn: HashMap<MeshKey, Drawn>,
    /// Hidden instances of meshes taken away, for the next ones made.
    idle: Vec<usize>,
}

fn rotation(r: [f32; 3]) -> Mat4 {
    Mat4::from_quat(
        Quat::from_rotation_z((-r[2]).to_radians())
            * Quat::from_rotation_x(r[0].to_radians())
            * Quat::from_rotation_y(r[1].to_radians()),
    )
}

fn data(m: &Mesh) -> omsi_geometry::MeshData {
    let positions: Vec<Vec3> = m.positions.iter().map(|p| Vec3::from_array(*p)).collect();
    let uvs = if m.uvs.len() == positions.len() {
        m.uvs.iter().map(|u| Vec2::from_array(*u)).collect()
    } else {
        vec![Vec2::ZERO; positions.len()]
    };
    let count = m.indices.len() as u32;
    let mut d = omsi_geometry::MeshData {
        positions,
        normals: Vec::new(),
        uvs,
        ranges: vec![(0, count, 0)],
        indices: m.indices.clone(),
        one_sided: !m.two_sided,
    };
    if m.normals.len() == d.positions.len() {
        d.normals = m.normals.iter().map(|n| Vec3::from_array(*n)).collect();
    } else {
        omsi_geometry::compute_normals(&mut d);
    }
    d
}

impl PluginMeshes {
    /// Brings the scene up to the plugins' meshes. `changes(all)` gives the meshes changed
    /// since it was last asked (`None`: taken away), or every mesh when `all` (a new scene).
    /// `bus` is the player's bus as drawn now.
    pub fn sync(
        &mut self,
        changes: impl FnOnce(bool) -> Vec<(MeshKey, Option<Mesh>)>,
        bus: Option<&VehicleInstance>,
        r: &Renderer,
        scene: &mut Scene,
    ) {
        let all = self.scene != scene.serial;
        if all {
            self.drawn.clear();
            self.idle.clear();
            self.scene = scene.serial;
        }
        for (key, mesh) in changes(all) {
            match mesh {
                Some(m) => self.make(key, m, r, scene),
                None => {
                    if let Some(d) = self.drawn.remove(&key) {
                        r.set_params(scene, d.instance, &[], false, &[]);
                        r.free_mesh(scene, d.mesh);
                        r.free_material(scene, d.material);
                        self.idle.push(d.instance);
                    }
                }
            }
        }
        let pose = bus.map(|v| (v.position, v.body_rotation()));
        for d in self.drawn.values().filter(|d| d.drawn.on_bus) {
            match pose {
                Some((pos, rot)) => {
                    let local = rot
                        * Mat4::from_translation(DVec3::from_array(d.drawn.origin).as_vec3())
                        * rotation(d.drawn.rotation);
                    r.set_transform(scene, d.instance, pos, local);
                    r.set_params(scene, d.instance, &[], true, &[]);
                }
                None => r.set_params(scene, d.instance, &[], false, &[]),
            }
        }
    }

    fn make(&mut self, key: MeshKey, m: Mesh, r: &Renderer, scene: &mut Scene) {
        if m.positions.is_empty() || m.indices.len() < 3 {
            return;
        }
        if self.drawn.get(&key).is_some_and(|d| d.drawn == m) {
            return;
        }
        let geometry = data(&m);
        let alpha = if m.color[3] < 1.0 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
        let (origin, local) = if m.on_bus {
            (DVec3::ZERO, Mat4::IDENTITY)
        } else {
            (DVec3::from_array(m.origin), rotation(m.rotation))
        };
        match self.drawn.remove(&key) {
            Some(mut d) => {
                let same_shape = d.drawn.indices == m.indices
                    && d.drawn.positions.len() == m.positions.len()
                    && d.drawn.two_sided == m.two_sided;
                if same_shape {
                    r.update_mesh(
                        scene,
                        d.mesh,
                        &geometry.positions,
                        &geometry.normals,
                        &geometry.uvs,
                    );
                } else {
                    r.free_mesh(scene, d.mesh);
                    d.mesh = r.add_mesh(scene, &geometry);
                    r.set_instance_mesh(scene, d.instance, d.mesh);
                }
                if d.drawn.color != m.color {
                    r.free_material(scene, d.material);
                    d.material = r.add_material(scene, None, alpha, m.color, false);
                    r.set_material(scene, d.instance, 0, d.material);
                }
                r.set_transform(scene, d.instance, origin, local);
                r.set_params(scene, d.instance, &[], true, &[]);
                d.drawn = m;
                self.drawn.insert(key, d);
            }
            None => {
                let mesh = r.add_mesh(scene, &geometry);
                let material = r.add_material(scene, None, alpha, m.color, false);
                let instance = match self.idle.pop() {
                    Some(i) => {
                        r.set_instance_mesh(scene, i, mesh);
                        r.set_material(scene, i, 0, material);
                        r.set_transform(scene, i, origin, local);
                        r.set_params(scene, i, &[], true, &[]);
                        i
                    }
                    None => r.add_instance(scene, mesh, origin, local, vec![material]),
                };
                self.drawn.insert(
                    key,
                    Drawn {
                        mesh,
                        instance,
                        material,
                        drawn: m,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_normals_are_worked_out_and_uvs_filled() {
        let m = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: vec![0, 1, 2],
            color: [1.0; 4],
            on_bus: false,
            origin: [0.0; 3],
            rotation: [0.0; 3],
            two_sided: true,
        };
        let d = data(&m);
        assert_eq!(d.normals.len(), 3);
        assert!((d.normals[0] - Vec3::Z).length() < 1e-5);
        assert_eq!(d.uvs.len(), 3);
        assert!(!d.one_sided);
    }

    #[test]
    fn a_heading_turns_clockwise_from_north() {
        // heading 90: east; the model's forward (y) points along +x
        let m = rotation([0.0, 0.0, 90.0]);
        assert!((m.transform_vector3(Vec3::Y) - Vec3::X).length() < 1e-5);
    }
}
