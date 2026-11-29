//! The game's side of the plugins' reach into its insides: every scenery object
//! (`scene.objects`) and the geometry of the player's bus (`bus.meshes`, `bus.mesh_*`). A
//! changed mesh is a copy of the bus's own, kept with its collision dents
//! (`VehicleRender::damaged`), so dents and plugins change the same copy.

use crate::App;
use omsi_plugin::{BusMesh, MeshGeometry, SceneObject};

pub(crate) fn scene_objects(app: &App, x: f64, y: f64, r: f64) -> Vec<SceneObject> {
    super::duty::objects_near(app, x, y, r)
        .into_iter()
        .map(|(id, p)| SceneObject {
            id,
            file: None,
            pos: [p[0], p[1], p[2]],
            heading: p[3],
            scripted: app.session.scenery.find(id).is_some(),
        })
        .collect()
}

pub(crate) fn bus_meshes(app: &App) -> Vec<BusMesh> {
    let Some(p) = app.player.as_ref() else {
        return Vec::new();
    };
    p.vehicle
        .ty
        .meshes
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let own = p.render.damaged.iter().find(|(k, _, _)| *k == i);
            let data = own.map(|(_, _, d)| d).unwrap_or(&m.data);
            BusMesh {
                index: i,
                file: m.file.to_string_lossy().into_owned(),
                vertices: data.positions.len(),
                triangles: data.indices.len() / 3,
                changed: own.is_some(),
            }
        })
        .collect()
}

fn geometry(d: &omsi_geometry::MeshData) -> MeshGeometry {
    MeshGeometry {
        positions: d.positions.iter().map(|p| p.to_array()).collect(),
        normals: d.normals.iter().map(|n| n.to_array()).collect(),
        uvs: d.uvs.iter().map(|u| u.to_array()).collect(),
        indices: d.indices.clone(),
    }
}

pub(crate) fn bus_mesh_get(app: &App, i: usize) -> Option<MeshGeometry> {
    let p = app.player.as_ref()?;
    if let Some((_, _, d)) = p.render.damaged.iter().find(|(k, _, _)| *k == i) {
        return Some(geometry(d));
    }
    omsi_scene::gpu_mesh_of(&p.vehicle.ty, i).map(|d| geometry(&d))
}

pub(crate) fn bus_mesh_set(app: &mut App, i: usize, g: MeshGeometry) -> Result<(), String> {
    let (Some(r), Some(scene), Some(p)) = (
        app.renderer.as_ref(),
        app.scene.as_mut(),
        app.player.as_mut(),
    ) else {
        return Err("no bus is drawn".into());
    };
    let ty = p.vehicle.ty.clone();
    let vm = ty
        .meshes
        .get(i)
        .ok_or_else(|| format!("the bus has no mesh {i}"))?;
    if !vm.skin.is_empty() {
        return Err("a skinned mesh (bellows) follows its bones and cannot be changed".into());
    }
    let &instance = p.render.instances.get(i).ok_or("the mesh is not drawn")?;
    let k = match p.render.damaged.iter().position(|(m, _, _)| *m == i) {
        Some(k) => k,
        None => {
            let data = omsi_scene::gpu_mesh_of(&ty, i).ok_or("the mesh has no geometry")?;
            let id = r.add_mesh(scene, &data);
            r.set_instance_mesh(scene, instance, id);
            p.render.damaged.push((i, id, data));
            p.render.damaged.len() - 1
        }
    };
    let (_, id, data) = &mut p.render.damaged[k];
    let v = |a: &[f32; 3]| glam::Vec3::from_array(*a);
    if g.indices.is_empty() {
        if g.positions.len() != data.positions.len() {
            return Err(format!(
                "the mesh has {} vertices, not {}: give indices to make it anew",
                data.positions.len(),
                g.positions.len()
            ));
        }
        data.positions = g.positions.iter().map(v).collect();
        if !g.uvs.is_empty() {
            data.uvs = g.uvs.iter().map(|u| glam::Vec2::from_array(*u)).collect();
        }
        if g.normals.is_empty() {
            omsi_geometry::compute_normals_d3d(data);
        } else {
            data.normals = g.normals.iter().map(v).collect();
        }
        r.update_mesh(scene, *id, &data.positions, &data.normals, &data.uvs);
    } else {
        let n = g.positions.len();
        data.positions = g.positions.iter().map(v).collect();
        data.uvs = if g.uvs.len() == n {
            g.uvs.iter().map(|u| glam::Vec2::from_array(*u)).collect()
        } else {
            vec![glam::Vec2::ZERO; n]
        };
        data.indices = g.indices;
        // (drawn with its first material: the triangles are no longer the model's)
        data.ranges = vec![(0, data.indices.len() as u32, 0)];
        if g.normals.len() == n {
            data.normals = g.normals.iter().map(v).collect();
        } else {
            omsi_geometry::compute_normals_d3d(data);
        }
        let new = r.add_mesh(scene, data);
        r.set_instance_mesh(scene, instance, new);
        r.free_mesh(scene, *id);
        *id = new;
    }
    Ok(())
}

pub(crate) fn bus_mesh_reset(app: &mut App, i: usize) -> bool {
    let (Some(r), Some(scene), Some(p)) = (
        app.renderer.as_ref(),
        app.scene.as_mut(),
        app.player.as_mut(),
    ) else {
        return false;
    };
    let Some(k) = p.render.damaged.iter().position(|(m, _, _)| *m == i) else {
        return false;
    };
    let Some(fresh) = omsi_scene::gpu_mesh_of(&p.vehicle.ty, i) else {
        return false;
    };
    let Some(&instance) = p.render.instances.get(i) else {
        return false;
    };
    let new = r.add_mesh(scene, &fresh);
    r.set_instance_mesh(scene, instance, new);
    let (_, old, data) = &mut p.render.damaged[k];
    r.free_mesh(scene, *old);
    *old = new;
    *data = fresh;
    true
}
