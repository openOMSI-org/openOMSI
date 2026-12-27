//! The cameras of the plugins (`omsi.texture.camera`): each drawn into its texture at its own
//! rate, one a frame.

use glam::{DVec3, Vec3};
use omsi_plugin::api::visuals::{LightFrame, PluginCamera, Visuals};
use omsi_render::{Lighting, Renderer, Scene};
use omsi_scene::plugin_meshes::{MeshKey, PluginMeshes};
use omsi_sim::VehicleInstance;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct PluginCameras {
    drawn: HashMap<MeshKey, Instant>,
}

impl PluginCameras {
    pub(crate) fn draw(
        &mut self,
        visuals: &Visuals,
        meshes: &PluginMeshes,
        bus: Option<&VehicleInstance>,
        lighting: &Lighting,
        r: &mut Renderer,
        scene: &mut Scene,
    ) {
        let waited = |k: &MeshKey| {
            self.drawn
                .get(k)
                .map_or(f32::MAX, |t| t.elapsed().as_secs_f32())
        };
        let due = (visuals.cameras())
            .filter(|(k, c)| c.rate > 0.0 && waited(k) >= 1.0 / c.rate)
            .max_by(|a, b| waited(a.0).total_cmp(&waited(b.0)));
        let Some((key, c)) = due else { return };
        let (Some(texture), Some(at)) = (meshes.camera_picture(key, scene), eye(c, bus)) else {
            return;
        };
        self.drawn.retain(|k, _| visuals.has_texture(k.0, &k.1));
        self.drawn.insert(key.clone(), Instant::now());
        let Some((w, h)) = r.render_texture_size(scene, texture) else {
            return;
        };
        let seen = omsi_vehicle::Camera {
            fov: c.fov,
            ..Default::default()
        };
        let camera = crate::camera_util::mirror_camera(at, &seen, r);
        let mut lighting = crate::camera_util::small_picture(r, lighting, h as f32);
        lighting.ambient = lighting.ambient.max(Vec3::splat(c.light));
        r.render_to_texture(scene, texture, &camera, &lighting, w as f32 / h as f32);
    }
}

/// Where a camera is on the map: its place, yaw, pitch and roll.
fn eye(c: &PluginCamera, bus: Option<&VehicleInstance>) -> Option<(DVec3, f32, f32, f32)> {
    let pos = DVec3::from_array(c.pos);
    if c.frame == LightFrame::World {
        return Some((pos, c.yaw, c.pitch, 0.0));
    }
    let v = bus?;
    let cam = omsi_vehicle::Camera {
        pos: pos.as_vec3().to_array(),
        fov: c.fov,
        yaw: c.yaw,
        pitch: c.pitch,
        fixed: true,
        ..Default::default()
    };
    match c.section {
        0 => Some(v.camera_world_full(&cam)),
        n => Some(v.trailers.get(n - 1)?.camera_world_full(&cam)),
    }
}
