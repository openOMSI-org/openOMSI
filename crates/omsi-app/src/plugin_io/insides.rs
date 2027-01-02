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
            file: app.world.as_ref().and_then(|w| {
                w.edit_objects
                    .lock()
                    .get(&id)
                    .map(|o| o.sco.to_string_lossy().into_owned())
            }),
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
            let data = own.map(|(_, _, d)| &**d).unwrap_or(&m.data);
            BusMesh {
                index: i,
                file: m.file.to_string_lossy().into_owned(),
                vertices: data.positions.len(),
                triangles: data.indices.len() / 3,
                changed: own.is_some(),
                inside: omsi_scene::plugin_rays::drawn_inside(&p.vehicle, i),
                clickable: p.vehicle.ty.model.meshes[m.def_index].mouse_event.is_some(),
                mirror: (m.materials.iter())
                    .any(|m| omsi_scene::mirror_glass::mirror_index(&m.texture).is_some()),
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
            p.render.damaged.push((i, id, std::sync::Arc::new(data)));
            p.render.damaged.len() - 1
        }
    };
    let (_, id, data) = &mut p.render.damaged[k];
    let data = std::sync::Arc::make_mut(data);
    // (the dents added vertices to a mesh the plugin knows from before)
    if g.indices.is_empty()
        && g.positions.len() < data.positions.len()
        && let Some(model) = omsi_scene::gpu_mesh_of(&ty, i)
        && g.positions.len() == model.positions.len()
    {
        *data = model;
        let new = r.add_mesh(scene, data);
        r.set_instance_mesh(scene, instance, new);
        r.free_mesh(scene, std::mem::replace(id, new));
    }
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
    // (how it is now is how the plugin wants it: the next dent starts from there)
    p.render.bent.retain(|(m, _)| *m != i);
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
    *data = std::sync::Arc::new(fresh);
    p.render.bent.retain(|(m, _)| *m != i);
    true
}

pub(crate) fn bus_set_motion(
    app: &mut App,
    v: Option<[f64; 3]>,
    add: bool,
    spin: Option<[f64; 3]>,
) -> bool {
    let Some(rb) = app.player.as_mut().and_then(|p| p.vehicle.rigid.as_mut()) else {
        return false;
    };
    if let Some(v) = v {
        let v = glam::DVec3::from_array(v).as_vec3();
        rb.velocity = if add { rb.velocity + v } else { v };
    }
    if let Some(s) = spin {
        rb.omega = glam::DVec3::from_array(s).as_vec3();
    }
    true
}

pub(crate) fn bus_service(app: &mut App, what: &str) -> Option<f64> {
    let v = &mut app.player.as_mut()?.vehicle;
    match what {
        "refuel" => v.refuel().map(f64::from),
        "wash" => v.wash().map(f64::from),
        "repair" => v.repair().then_some(1.0),
        _ => None,
    }
}

pub(crate) fn bus_set_dirt(app: &mut App, dirt: f32) -> bool {
    match app.player.as_mut() {
        Some(p) => {
            p.vehicle.dirt = dirt.clamp(0.0, 1.0);
            true
        }
        None => false,
    }
}

pub(crate) fn bus_hold_controls(app: &mut App, c: omsi_plugin::HeldControls) -> bool {
    let Some(p) = app.player.as_mut() else {
        return false;
    };
    p.plugin_hold = (c.seconds > 0.0).then_some((c, c.seconds));
    true
}

pub(crate) fn bus_change(app: &mut App, file: &str, paint: Option<&str>) -> Result<(), String> {
    let file = file.replace('\\', "/");
    if file.contains("..") || std::path::Path::new(&file).is_absolute() {
        return Err("a vehicle file under the game folder".into());
    }
    app.place_vehicle(&file, paint.map(str::to_string), None);
    Ok(())
}

pub(crate) fn vehicle_files(app: &App) -> Vec<(String, String)> {
    app.menus
        .vehicle_list
        .iter()
        .map(|(name, file)| (file.clone(), name.clone()))
        .collect()
}

pub(crate) fn object_edit(
    app: &mut App,
    id: i64,
    pos: Option<[f64; 3]>,
    heading: Option<f64>,
    hidden: Option<bool>,
    reset: bool,
) -> bool {
    let (Some(w), Some(r), Some(scene)) =
        (app.world.clone(), app.renderer.as_ref(), app.scene.as_mut())
    else {
        return false;
    };
    let Some((base, xf)) = w.edit_objects.lock().get(&id).map(|o| (o.pos, o.xf)) else {
        return false;
    };
    let mut e = if reset {
        omsi_scene::ObjectEdit::default()
    } else {
        w.object_edits.lock().get(&id).copied().unwrap_or_default()
    };
    if let Some(p) = pos {
        let now = base + e.moved;
        let to = glam::DVec3::new(
            if p[0].is_finite() { p[0] } else { now.x },
            if p[1].is_finite() { p[1] } else { now.y },
            if p[2].is_finite() { p[2] } else { now.z },
        );
        e.moved = to - base;
    }
    if let Some(h) = heading {
        let f = xf.transform_vector3(glam::Vec3::Y);
        let own = (f.x as f64).atan2(f.y as f64).to_degrees();
        e.turned = h - own;
    }
    if let Some(hide) = hidden {
        e.deleted = hide;
    }
    w.apply_object_edit(r, scene, id, e);
    true
}

pub(crate) fn scene_raycast(
    app: &App,
    from: [f64; 3],
    dir: [f64; 3],
    max: f64,
) -> Option<[f64; 3]> {
    let w = app.world.as_ref()?;
    let f = glam::DVec3::from_array(dir).normalize_or_zero();
    if f == glam::DVec3::ZERO {
        return None;
    }
    let o = glam::DVec3::from_array(from);
    let mut t = 0.0;
    while t <= max {
        let p = o + f * t;
        if w.ground_height(p.x, p.y)
            .or_else(|| w.ground_terrain(p.x, p.y))
            .is_some_and(|g| p.z <= g)
        {
            return Some(p.to_array());
        }
        t += if t < 50.0 { 0.25 } else { 1.0 };
    }
    None
}

pub(crate) fn people_spawn(
    app: &mut App,
    pos: [f64; 3],
    heading: f64,
    to: Option<[f64; 3]>,
) -> Option<i64> {
    let w = app.world.clone()?;
    let h = app.session.humans.as_mut()?;
    let data = w.data.peek();
    let state = match to {
        Some(t) => omsi_sim::people::State::Leaving {
            to: glam::DVec3::from_array(t),
        },
        None => omsi_sim::people::State::Standing,
    };
    let i = h
        .sim
        .spawn(&**data, glam::DVec3::from_array(pos), heading, state)?;
    h.sim.people.get(i).map(|p| i64::from(p.id))
}

pub(crate) fn traffic_spawn(
    app: &mut App,
    pos: [f64; 3],
    model: Option<&str>,
    speed: Option<f32>,
) -> Option<u64> {
    let w = app.world.clone()?;
    let t = app.session.traffic.as_mut()?;
    t.plugin_spawn(&w, glam::DVec3::from_array(pos), model, speed)
}
