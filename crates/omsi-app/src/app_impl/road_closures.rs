//! The barriers of the map's closed roads (#5336, `omsi_sim::road_closures`), put up where
//! the tiles have brought the roads.

use super::*;
use omsi_scene::barriers;
use omsi_scene::plugin_meshes::{Mesh, MeshKey, PluginMeshes};

#[derive(Default)]
pub(crate) struct Barriers {
    paint: PluginMeshes,
    /// The state of the roads they were put up on, and how many there are.
    seen: Option<(String, u64)>,
    count: usize,
}

impl App {
    /// Once a frame; the barriers are only looked at anew when the roads have changed.
    pub(crate) fn step_barriers(&mut self) {
        let state = &mut self.menus.game_panels.barriers;
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        let data = self.world.as_ref().map(|w| w.data());
        let closures = data.as_ref().map(|d| &d.map.closures);
        let Some(closures) = closures.filter(|c| !c.is_empty() || state.count > 0) else {
            return;
        };
        let traffic = self.session.traffic.as_ref();
        let nav = self.menus.navigator.as_ref();
        // (without traffic the navigator has the map's roads)
        let (net, version) = match (traffic, nav) {
            (Some(t), _) => (Some(&t.net), t.lanes_generation),
            (None, Some(n)) => (n.map_net(), n.global_version + (1 << 40)),
            _ => (None, 0),
        };
        let now = Some((self.args.map.clone(), version));
        let anew = state.seen != now;
        state.seen = now;
        let before = state.count;
        let count = &mut state.count;
        let changes = |all: bool| -> Vec<(MeshKey, Option<Mesh>)> {
            if !all && !anew {
                return Vec::new();
            }
            let up = net.map(|n| closures.barriers(n)).unwrap_or_default();
            let mut out: Vec<_> = (up.iter().enumerate())
                .flat_map(|(n, b)| barriers::meshes(n, b))
                .collect();
            // (those there are no more: another map)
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
