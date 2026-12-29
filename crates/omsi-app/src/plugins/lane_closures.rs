//! Only the machine running the traffic simulation may change lane access.
use omsi_net::Role;
use omsi_sim::{ai_traffic::TrafficSim, traffic::LaneKey};

pub(super) fn apply(
    role: Option<Role>,
    sim: Option<&mut TrafficSim>,
    owner: u64,
    lanes: &[(i32, i32, i64, u16)],
) -> bool {
    if matches!(role, Some(Role::Client)) {
        return false;
    }
    let Some(sim) = sim else {
        return false;
    };
    sim.set_lane_closures(
        owner,
        lanes.iter().map(|&(x, y, id, path)| LaneKey {
            tile: (x, y),
            id,
            path,
        }),
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_plugin::{PluginIo, api::Value, lua::LuaPlugin};
    use omsi_sim::{
        ai_traffic::setup::RandomTypes,
        traffic::{LINK_TOLERANCE, Lane, LaneBuilder, LaneKind, Network},
    };

    struct Game {
        role: Role,
        sim: TrafficSim,
        result: Option<bool>,
    }

    impl PluginIo for Game {
        fn system(&mut self, _: &str) -> Option<f32> {
            None
        }
        fn set_system(&mut self, _: &str, _: f32) {}
        fn has_vehicle(&self) -> bool {
            false
        }
        fn var(&mut self, _: &str) -> Option<f32> {
            None
        }
        fn set_var(&mut self, _: &str, _: f32) {}
        fn string(&mut self, _: &str) -> Option<String> {
            None
        }
        fn set_string(&mut self, _: &str, _: &str) {}
        fn fire(&mut self, _: &str, _: bool) {}
        fn traffic_set_lane_closures(
            &mut self,
            owner: u64,
            lanes: &[(i32, i32, i64, u16)],
        ) -> bool {
            let ok = apply(Some(self.role), Some(&mut self.sim), owner, lanes);
            self.result = Some(ok);
            ok
        }
    }

    fn lane(path: u16) -> Lane {
        let mut lane = LaneBuilder::arc(
            glam::DVec3::new(4. * path as f64, 0., 0.),
            0.,
            100.,
            0.,
            0.,
            LaneKind::Street,
            3.,
        );
        lane.key = Some(LaneKey {
            tile: (-1, 0),
            id: 42,
            path,
        });
        lane
    }

    #[test]
    fn lane_closures_reject_clients_and_isolate_same_named_plugins_across_tile_reload() {
        let root = std::env::temp_dir().join(format!("omsi-lanes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("lanes.lua");
        std::fs::write(
            &path,
            r#"
            omsi.on("frame", function(n)
                local lanes = {}
                if n >= 0 then lanes[1] = {tx=-1, ty=0, id=42, path=n} end
                omsi.traffic.set_lane_closures(lanes)
            end)
        "#,
        )
        .unwrap();
        let random = RandomTypes {
            types: vec![],
            groups: vec![],
            group_curves: false,
            group_uvg: vec![],
            uvg_defaults: vec![],
        };
        let sim = TrafficSim::assemble(
            &root,
            Network::default(),
            random,
            vec![],
            Default::default(),
            (vec![], vec![]),
            vec![],
            (1., 0),
            0,
        );
        let mut game = Game {
            role: Role::Client,
            sim,
            result: None,
        };
        let mut a = LuaPlugin::load(&path, &mut game).unwrap();
        let mut b = LuaPlugin::load(&path, &mut game).unwrap();
        std::fs::remove_file(&path).unwrap();
        let _ = std::fs::remove_dir(&root);
        assert_eq!(a.state().name, b.state().name);
        assert_ne!(a.state().owner, b.state().owner);
        let send = |game: &mut Game, plugin: &mut LuaPlugin, n: i64| {
            game.result = None;
            plugin.emit(game, "frame", vec![Value::Int(n)]);
            game.result.expect("the Lua call reached the app")
        };
        game.sim.net.extend(vec![lane(1), lane(2)], LINK_TOLERANCE);
        assert!(!send(&mut game, &mut a, 1));
        assert!(!game.sim.lane_closed(0));
        game.role = Role::Host;
        assert!(send(&mut game, &mut a, 1));
        assert!(send(&mut game, &mut b, 2));
        assert!(game.sim.lane_closed(0) && game.sim.lane_closed(1));

        // Model an absent tile, then stream the same keys back in a different order.
        game.sim.net = Network::default();
        game.sim.time += 3.;
        assert!(send(&mut game, &mut b, 2));
        assert!(!game.sim.lane_closed(0));
        game.sim.net.extend(vec![lane(2), lane(1)], LINK_TOLERANCE);
        assert!(game.sim.lane_closed(0) && game.sim.lane_closed(1));
        game.sim.time += 3.;
        game.sim.tick(0.02, None);
        assert!(game.sim.lane_closed(0) && !game.sim.lane_closed(1));
        assert!(send(&mut game, &mut a, 1));
        assert!(send(&mut game, &mut b, -1));
        assert!(!game.sim.lane_closed(0) && game.sim.lane_closed(1));
        game.role = Role::Client;
        assert!(!send(&mut game, &mut a, -1));
        assert!(game.sim.lane_closed(1));
        game.role = Role::Host;
        assert!(send(&mut game, &mut a, -1));
        assert!(!game.sim.lane_closed(1));
    }
}
