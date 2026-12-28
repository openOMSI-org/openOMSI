//! The plugins' own meshes (`omsi.mesh`) as scene meshes: each one its triangles in one colour,
//! lit and shaded as any mesh of the scene. Only the meshes that changed are made again (their
//! vertices rewritten when the shape keeps its triangles); one tied to the bus follows the
//! bus's drawn pose.

use std::collections::{HashMap, HashSet};

use glam::{DVec3, Mat4, Quat, Vec2, Vec3};
use omsi_render::{AlphaMode, MaterialId, MeshId, PointLight, Renderer, Scene, TextureId};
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
    /// The key of one of its plugin's textures (`omsi.texture`).
    pub texture: Option<MeshKey>,
    /// Shown in its own colours whatever the light round it.
    pub glow: bool,
}

/// A plugin's light (`omsi.light`) as the scene lights it.
#[derive(Debug, Clone, PartialEq)]
pub struct Light {
    pub pos: [f64; 3],
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
    /// Zero: a point light.
    pub direction: [f32; 3],
    /// Inner and outer half angle, degrees.
    pub cone: [f32; 2],
    pub on_bus: bool,
}

/// A plugin's texture's picture, as the scene uploads it.
pub enum Picture {
    File(std::path::PathBuf),
    Pixels(omsi_texture::Image),
    /// What a camera sees, drawn into it by the game: its width and height.
    Camera(u32, u32),
}

/// The plugins' lights into this frame's lights (after the game's own were collected).
pub fn push_lights<'a>(
    scene: &mut Scene,
    lights: impl Iterator<Item = &'a Light>,
    bus: Option<&VehicleInstance>,
) {
    let pose = bus.map(|v| (v.position, v.body_rotation()));
    for l in lights {
        let (position, direction) = if l.on_bus {
            let Some((pos, rot)) = pose else { continue };
            (
                pos + rot
                    .transform_vector3(Vec3::from_array([
                        l.pos[0] as f32,
                        l.pos[1] as f32,
                        l.pos[2] as f32,
                    ]))
                    .as_dvec3(),
                rot.transform_vector3(Vec3::from_array(l.direction)),
            )
        } else {
            (DVec3::from_array(l.pos), Vec3::from_array(l.direction))
        };
        let spot = direction.length_squared() > 1e-6;
        scene.lights.push(PointLight {
            position,
            radius: l.radius,
            color: l.color,
            intensity: l.intensity,
            direction: if spot {
                direction.normalize()
            } else {
                Vec3::ZERO
            },
            cone: if spot {
                [l.cone[0].to_radians().cos(), l.cone[1].to_radians().cos()]
            } else {
                [0.0, 0.0]
            },
            ..Default::default()
        });
    }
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
    /// The scene is new and its meshes are still to be made.
    make_all: bool,
    drawn: HashMap<MeshKey, Drawn>,
    /// Hidden instances of meshes taken away, for the next ones made.
    idle: Vec<usize>,
    textures: HashMap<MeshKey, TextureId>,
    /// The textures that are a camera's picture, which covers what is behind it.
    cameras: HashSet<TextureId>,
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

fn material(
    textures: &HashMap<MeshKey, TextureId>,
    cameras: &HashSet<TextureId>,
    m: &Mesh,
    r: &Renderer,
    scene: &mut Scene,
) -> MaterialId {
    let tex = m.texture.as_ref().and_then(|t| textures.get(t)).copied();
    let seen_through = tex.is_some_and(|t| !cameras.contains(&t));
    let alpha = if m.color[3] < 1.0 || seen_through {
        AlphaMode::Blend
    } else {
        AlphaMode::Opaque
    };
    r.add_material(scene, tex, alpha, m.color, m.glow)
}

/// A button on a plugin's device in the cab is drawn as long as the bus is, however small.
fn judged_with_the_bus(on_bus: bool, instance: usize, r: &Renderer, scene: &mut Scene) {
    let radius = if on_bus { 8.0 } else { 0.0 };
    r.set_object_culling(scene, instance, radius, 1.0, false);
}

impl PluginMeshes {
    /// Forgets what was made in another scene (its ids mean other things in this one); true
    /// when there is every texture to make again.
    fn starts_over_in(&mut self, serial: u64) -> bool {
        let new = self.scene != serial;
        if new {
            *self = Self {
                scene: serial,
                make_all: true,
                ..Default::default()
            };
        }
        new
    }

    /// Whether every mesh is to be made, also when the textures met the new scene first.
    fn makes_all_in(&mut self, serial: u64) -> bool {
        self.starts_over_in(serial);
        std::mem::take(&mut self.make_all)
    }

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
        let all = self.makes_all_in(scene.serial);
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

    /// Brings the plugins' textures up to date: `changes(all)` as for the meshes. A mesh whose
    /// texture changed is made again with it.
    pub fn sync_textures(
        &mut self,
        changes: impl FnOnce(bool) -> Vec<(MeshKey, Option<Picture>)>,
        r: &Renderer,
        scene: &mut Scene,
    ) {
        let all = self.starts_over_in(scene.serial);
        let mut touched = Vec::new();
        for (key, pic) in changes(all) {
            if let Some(t) = self.textures.get(&key) {
                self.cameras.remove(t);
            }
            let img = match pic {
                None => None,
                Some(Picture::Camera(w, h)) => {
                    if let Some(old) = self.textures.remove(&key) {
                        r.free_texture(scene, old);
                    }
                    let t = r.add_render_texture(scene, w, h);
                    self.cameras.insert(t);
                    self.textures.insert(key.clone(), t);
                    touched.push(key);
                    continue;
                }
                Some(Picture::Pixels(i)) => Some(i),
                Some(Picture::File(p)) => match omsi_texture::decode_file(&p) {
                    Ok(i) => Some(i),
                    Err(e) => {
                        log::warn!("plugin texture {}: {e:?}", p.display());
                        None
                    }
                },
            };
            match (self.textures.get(&key).copied(), img) {
                (Some(t), Some(i)) => {
                    r.free_texture(scene, t);
                    let t = r.add_texture(scene, &i, true);
                    self.textures.insert(key.clone(), t);
                }
                (None, Some(i)) => {
                    let t = r.add_texture(scene, &i, true);
                    self.textures.insert(key.clone(), t);
                }
                (Some(t), None) => {
                    r.free_texture(scene, t);
                    self.textures.remove(&key);
                }
                (None, None) => {}
            }
            touched.push(key);
        }
        // (their meshes take the new picture: made again)
        let again: Vec<MeshKey> = self
            .drawn
            .iter()
            .filter(|(_, d)| {
                d.drawn
                    .texture
                    .as_ref()
                    .is_some_and(|t| touched.contains(t))
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in again {
            if let Some(d) = self.drawn.get_mut(&k) {
                r.free_material(scene, d.material);
                d.material = material(&self.textures, &self.cameras, &d.drawn, r, scene);
                r.set_material(scene, d.instance, 0, d.material);
            }
        }
    }

    fn material(&self, m: &Mesh, r: &Renderer, scene: &mut Scene) -> MaterialId {
        material(&self.textures, &self.cameras, m, r, scene)
    }

    /// The texture a plugin's camera is drawn into.
    pub fn camera_picture(&self, key: &MeshKey, scene: &Scene) -> Option<TextureId> {
        let t = self
            .textures
            .get(key)
            .filter(|_| self.scene == scene.serial)?;
        self.cameras.contains(t).then_some(*t)
    }

    fn make(&mut self, key: MeshKey, m: Mesh, r: &Renderer, scene: &mut Scene) {
        if m.positions.is_empty() || m.indices.len() < 3 {
            return;
        }
        if self.drawn.get(&key).is_some_and(|d| d.drawn == m) {
            return;
        }
        let geometry = data(&m);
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
                if d.drawn.color != m.color
                    || d.drawn.texture != m.texture
                    || d.drawn.glow != m.glow
                {
                    r.free_material(scene, d.material);
                    d.material = self.material(&m, r, scene);
                    r.set_material(scene, d.instance, 0, d.material);
                }
                if d.drawn.on_bus != m.on_bus {
                    judged_with_the_bus(m.on_bus, d.instance, r, scene);
                }
                r.set_transform(scene, d.instance, origin, local);
                r.set_params(scene, d.instance, &[], true, &[]);
                d.drawn = m;
                self.drawn.insert(key, d);
            }
            None => {
                let mesh = r.add_mesh(scene, &geometry);
                let material = self.material(&m, r, scene);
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
                judged_with_the_bus(m.on_bus, instance, r, scene);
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
            texture: None,
            glow: false,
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

    #[test]
    fn a_cameras_picture_is_forgotten_with_its_scene() {
        let mut p = PluginMeshes::default();
        assert!(p.starts_over_in(1));
        p.cameras.insert(3);
        assert!(!p.starts_over_in(1) && p.cameras.contains(&3));
        assert!(p.starts_over_in(2) && p.cameras.is_empty());
    }

    #[test]
    fn a_new_scene_gets_every_mesh_after_its_textures() {
        let mut p = PluginMeshes::default();
        assert!(p.starts_over_in(1) && p.makes_all_in(1));
        assert!(!p.starts_over_in(1) && !p.makes_all_in(1));
        assert!(p.starts_over_in(2) && p.makes_all_in(2));
        assert!(p.makes_all_in(3));
    }
}
