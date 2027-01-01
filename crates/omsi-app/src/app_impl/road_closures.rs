//! The barriers of the map's closed roads (#5336, `omsi_sim::road_closures`), put up where
//! the tiles have brought the roads.

use super::*;
use omsi_scene::barriers;
use omsi_scene::plugin_meshes::{Mesh, MeshKey, PluginMeshes};

#[derive(Default)]
pub(crate) struct Barriers {
    paint: PluginMeshes,
    seen: Option<(String, u64, u64)>,
    count: usize,
}

impl App {
    pub(crate) fn step_barriers(&mut self) {
        let state = &mut self.menus.game_panels.barriers;
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        let data = self.world.as_ref().map(|w| w.data());
        let closures = data.as_ref().map(|d| &d.map.closures);
        let traffic = self.session.traffic.as_ref();
        let has_closures = closures.is_some_and(|c| !c.is_empty());
        let has_incidents = traffic.is_some_and(|t| !t.incidents.is_empty());
        if !has_closures && !has_incidents && state.count == 0 {
            return;
        }
        let nav = self.menus.navigator.as_ref();
        // (without traffic the navigator has the map's roads)
        let (net, version) = match (traffic, nav) {
            (Some(t), _) => (Some(&t.net), t.lanes_generation),
            (None, Some(n)) => (n.map_net(), n.global_version + (1 << 40)),
            _ => (None, 0),
        };
        let inc_gen = traffic.map_or(0, |t| t.incidents.generation());
        let now = Some((self.args.map.clone(), version, inc_gen));
        let anew = state.seen != now;
        state.seen = now;
        let before = state.count;
        let count = &mut state.count;
        let changes = |all: bool| -> Vec<(MeshKey, Option<Mesh>)> {
            if !all && !anew {
                return Vec::new();
            }
            let mut up = net
                .zip(closures)
                .map(|(n, c)| c.barriers(n))
                .unwrap_or_default();
            if let Some(t) = traffic {
                up.extend(t.incidents.barriers());
            }
            let mut out: Vec<_> = (up.iter().enumerate())
                .flat_map(|(n, b)| barriers::meshes(n, b))
                .collect();
            let gone = (up.len()..before).flat_map(|n| barriers::meshes(n, &taken_away()));
            out.extend(gone.map(|(key, _)| (key, None)));
            *count = up.len();
            out
        };
        state.paint.sync(changes, None, r, scene);
    }
}

/// A barrier that is only taken away: its place does not matter.
fn taken_away() -> omsi_sim::road_closures::Barrier {
    omsi_sim::road_closures::Barrier {
        at: glam::DVec3::ZERO,
        heading: 0.0,
        width: 3.0,
    }
}
