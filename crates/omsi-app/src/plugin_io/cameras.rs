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
        let ready = |k: &MeshKey, c: &PluginCamera| {
            let texture = meshes.camera_picture(k, scene)?;
            Some((
                texture,
                r.render_texture_size(scene, texture)?,
                eye(c, bus)?,
            ))
        };
        let due = next(visuals.cameras(), waited, ready);
        let Some((key, c, (texture, (w, h), at))) = due else {
            return;
        };
        self.drawn.retain(|k, _| visuals.has_texture(k.0, &k.1));
        self.drawn.insert(key.clone(), Instant::now());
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

/// The camera whose turn it is: the one waiting longest of those that can be drawn now, so that
/// one that cannot does not hold up the others.
fn next<'a, T>(
    cameras: impl Iterator<Item = (&'a MeshKey, &'a PluginCamera)>,
    waited: impl Fn(&MeshKey) -> f32,
    ready: impl Fn(&MeshKey, &PluginCamera) -> Option<T>,
) -> Option<(&'a MeshKey, &'a PluginCamera, T)> {
    cameras
        .filter(|(k, c)| c.rate > 0.0 && waited(k) >= 1.0 / c.rate)
        .filter_map(|(k, c)| Some((k, c, ready(k, c)?)))
        .max_by(|a, b| waited(a.0).total_cmp(&waited(b.0)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_that_cannot_be_drawn_does_not_hold_up_the_others() {
        let camera = |section, rate| PluginCamera {
            frame: LightFrame::Bus,
            section,
            pos: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            fov: 60.0,
            rate,
            light: 0.0,
        };
        let key = |n: u64| (n, "camera".to_owned());
        let all = [
            (key(1), camera(1, 25.0)),
            (key(2), camera(0, 25.0)),
            (key(3), camera(0, 25.0)),
            (key(4), camera(0, 0.0)),
        ];
        let waited = |k: &MeshKey| [f32::MAX, 0.1, 0.2, 9.0][k.0 as usize - 1];
        // (no section behind the bus)
        let ready = |_: &MeshKey, c: &PluginCamera| (c.section == 0).then_some(());
        let turn = next(all.iter().map(|(k, c)| (k, c)), waited, ready);
        assert_eq!(turn.unwrap().0.0, 3);
        assert!(next(all.iter().take(1).map(|(k, c)| (k, c)), waited, ready).is_none());
    }
}
