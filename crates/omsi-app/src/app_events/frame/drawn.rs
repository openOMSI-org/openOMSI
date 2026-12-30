use super::*;
use crate::on_foot::AVATAR_KEY;
use omsi_sim::people::{BusId, remote_bus_player};

impl App {
    pub(super) fn frame_drawn(&mut self) {
        let sim = self.player_to_drawn_pose();
        let mut aboard = false;
        let behind = self.traffic_drawn_behind();
        if let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) {
            if let Some(t) = self.session.traffic.as_mut() {
                t.sim.show_between_at(behind);
                t.follow_drawn(&self.gfx.sim_view.traffic, r, scene);
            }
            let (traffic, player, remotes) = (
                self.session.traffic.as_ref(),
                self.player.as_ref(),
                &self.net.remotes.remotes,
            );
            let vehicle_of = |b: BusId| match b {
                BusId::Player => player.map(|p| &p.vehicle),
                BusId::Ai(id) => match remote_bus_player(id) {
                    Some(who) => remotes.get(&who).map(|rv| rv.vehicle()),
                    None => traffic
                        .and_then(|t| t.sim.cars.iter().find(|c| c.id == id))
                        .map(|c| &c.vehicle),
                },
            };
            let avatar = self
                .session
                .humans
                .as_ref()
                .and_then(|h| h.avatars.get(&AVATAR_KEY).copied());
            let moved = self
                .gfx
                .sim_view
                .people
                .follow_buses(vehicle_of, avatar, r, scene);
            if let (Some(h), Some(w), Some(p)) = (
                self.session.humans.as_mut(),
                self.world.as_ref(),
                self.player.as_ref(),
            ) {
                h.sync_money(&mut self.gfx.sim_view.people, w, r, scene, &p.vehicle);
            } else if self.player.is_none() {
                // (the bus removed, the player on foot: its ticket blocks go with it)
                crate::view_sync::people::drop_ticket_blocks(
                    &mut self.gfx.sim_view.people,
                    r,
                    scene,
                );
            }
            if let (Some(eye), Some(cam), Some(d)) = (
                self.session.on_foot.as_ref().and_then(|f| f.eye_aboard()),
                self.camera.as_mut(),
                moved,
            ) {
                cam.position = eye + d;
                aboard = true;
            }
            if let Some(t) = self.session.traffic.as_mut() {
                t.sim.show_actual();
            }
            if let Some(hub) = self.integrations.plugins.as_ref().map(|p| p.hub.clone()) {
                let changes = |all| {
                    hub.cables
                        .borrow_mut()
                        .changes(all)
                        .into_iter()
                        .map(|(k, c)| (k, c.map(scene_cable)))
                        .collect()
                };
                self.gfx.plugin_drawn.cables.sync(
                    changes,
                    self.player.as_ref().map(|p| &p.vehicle),
                    r,
                    scene,
                );
                let textures = |all| {
                    hub.visuals
                        .borrow_mut()
                        .texture_changes(all)
                        .into_iter()
                        .map(|(k, t)| (k, t.map(|(t, _)| scene_picture(t))))
                        .collect()
                };
                self.gfx.plugin_meshes.sync_textures(textures, r, scene);
                let meshes = |all| {
                    hub.meshes
                        .borrow_mut()
                        .changes(all)
                        .into_iter()
                        .map(|(k, m)| {
                            let owner = k.0;
                            (k, m.map(|m| scene_mesh(owner, m)))
                        })
                        .collect()
                };
                self.gfx.plugin_meshes.sync(
                    meshes,
                    self.player.as_ref().map(|p| &p.vehicle),
                    r,
                    scene,
                );
            }
        }
        self.lost_property_frame();
        self.player_back_to_sim_pose(sim);
        self.walker_to_drawn(aboard);
    }
}

/// A plugin's mesh as the scene draws it.
fn scene_mesh(
    owner: u64,
    m: omsi_plugin::api::meshes::PluginMesh,
) -> omsi_scene::plugin_meshes::Mesh {
    omsi_scene::plugin_meshes::Mesh {
        on_bus: m.frame == omsi_plugin::api::meshes::MeshFrame::Bus,
        positions: m.positions,
        normals: m.normals,
        uvs: m.uvs,
        indices: m.indices,
        color: m.color,
        origin: m.origin,
        rotation: m.rotation,
        two_sided: m.two_sided,
        texture: m.texture.map(|t| (owner, t)),
        glow: m.glow,
    }
}

/// A plugin's texture's picture as the scene uploads it.
fn scene_picture(
    t: omsi_plugin::api::visuals::TextureSource,
) -> omsi_scene::plugin_meshes::Picture {
    use omsi_plugin::api::visuals::TextureSource;
    match t {
        TextureSource::File(p) => omsi_scene::plugin_meshes::Picture::File(p),
        TextureSource::Camera { width, height, .. } => {
            omsi_scene::plugin_meshes::Picture::Camera(width, height)
        }
        TextureSource::Pixels {
            width,
            height,
            rgba,
        } => omsi_scene::plugin_meshes::Picture::Pixels(omsi_texture::Image {
            width,
            height,
            rgba,
            has_alpha: true,
        }),
    }
}

/// A plugin's cable as the scene draws it.
fn scene_cable(c: omsi_plugin::api::cables::Cable) -> omsi_scene::plugin_cables::Cable {
    omsi_scene::plugin_cables::Cable {
        on_bus: c.frame == omsi_plugin::api::cables::CableFrame::Bus,
        points: c.points,
        radius: c.radius,
        color: c.color,
    }
}
