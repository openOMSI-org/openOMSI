//! The game's insides: every event at once, every scenery object for a plugin that may change
//! the world, the bus's geometry and meshes of a plugin's own.
use omsi_plugin::{
    BusMesh, GameEvent, HeldControls, HostConfig, InfoValue, MeshGeometry, PluginIo, Plugins,
    SceneObject,
};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Default)]
struct Game {
    vars: HashMap<String, f32>,
    objects: HashMap<i64, (String, HashMap<String, f32>)>,
    meshes: Vec<MeshGeometry>,
    events: Vec<GameEvent>,
    held: Option<HeldControls>,
    motion: Option<([f64; 3], bool)>,
    placed: Vec<(i64, Option<[f64; 3]>, Option<f64>, Option<bool>, bool)>,
    spawned: Vec<String>,
}

impl PluginIo for Game {
    fn system(&mut self, _: &str) -> Option<f32> {
        None
    }
    fn set_system(&mut self, _: &str, _: f32) {}
    fn has_vehicle(&self) -> bool {
        true
    }
    fn var(&mut self, n: &str) -> Option<f32> {
        self.vars.get(n).copied()
    }
    fn set_var(&mut self, n: &str, v: f32) {
        self.vars.insert(n.into(), v);
    }
    fn string(&mut self, _: &str) -> Option<String> {
        None
    }
    fn set_string(&mut self, _: &str, _: &str) {}
    fn fire(&mut self, _: &str, _: bool) {}
    fn dt(&self) -> f32 {
        0.5
    }
    fn events(&self) -> Vec<GameEvent> {
        self.events.clone()
    }
    fn object_owned_by(&self, id: i64, plugin: &str) -> bool {
        self.objects.get(&id).is_some_and(|o| o.0 == plugin)
    }
    fn object_var(&mut self, id: i64, name: &str) -> Option<f32> {
        self.objects.get(&id)?.1.get(name).copied()
    }
    fn object_set_var(&mut self, id: i64, name: &str, v: f32) -> bool {
        match self.objects.get_mut(&id).and_then(|o| o.1.get_mut(name)) {
            Some(slot) => {
                *slot = v;
                true
            }
            None => false,
        }
    }
    fn scene_objects(&self, _: f64, _: f64, _: f64) -> Vec<SceneObject> {
        let mut v: Vec<SceneObject> = self
            .objects
            .keys()
            .map(|id| SceneObject {
                id: *id,
                file: Some("Sceneryobjects/Gate/gate.sco".into()),
                pos: [1.0, 2.0, 0.0],
                heading: 0.0,
                scripted: true,
            })
            .collect();
        v.sort_by_key(|o| o.id);
        v
    }
    fn bus_meshes(&self) -> Vec<BusMesh> {
        self.meshes
            .iter()
            .enumerate()
            .map(|(i, m)| BusMesh {
                index: i,
                file: format!("mesh{i}.o3d"),
                vertices: m.positions.len(),
                triangles: m.indices.len() / 3,
                changed: false,
                inside: true,
                clickable: false,
                mirror: false,
            })
            .collect()
    }
    fn bus_body(&self, section: usize) -> Option<omsi_plugin::BusBody> {
        (section == 0).then_some(omsi_plugin::BusBody {
            size: [2.5, 12.0, 3.0],
            middle: [0.0, 0.5, 1.5],
            turned: false,
            eye: Some([-0.6, 5.0, 2.0]),
        })
    }
    fn bus_raycast(&mut self, ray: omsi_plugin::BusRay) -> Option<omsi_plugin::BusHit> {
        (ray.inside && ray.max >= 2.0).then_some(omsi_plugin::BusHit {
            distance: 1.5,
            mesh: 3,
            normal: [0.0, -1.0, 0.0],
        })
    }
    fn scene_clearance(&self, _: [f64; 3], h: f64, reach: f64, _: [f64; 2]) -> Option<f64> {
        (h == 180.0).then_some(reach * 0.5)
    }
    fn bus_mesh_get(&self, i: usize) -> Option<MeshGeometry> {
        self.meshes.get(i).cloned()
    }
    fn bus_hold_controls(&mut self, c: HeldControls) -> bool {
        self.held = Some(c);
        true
    }
    fn bus_set_motion(&mut self, v: Option<[f64; 3]>, add: bool, _: Option<[f64; 3]>) -> bool {
        self.motion = v.map(|v| (v, add));
        true
    }
    fn object_edit(
        &mut self,
        id: i64,
        pos: Option<[f64; 3]>,
        heading: Option<f64>,
        hidden: Option<bool>,
        reset: bool,
    ) -> bool {
        self.placed.push((id, pos, heading, hidden, reset));
        true
    }
    fn traffic_spawn(&mut self, _: [f64; 3], model: Option<&str>, _: Option<f32>) -> Option<u64> {
        self.spawned.push(model.unwrap_or("any").to_string());
        Some(77)
    }
    fn bus_mesh_set(&mut self, i: usize, g: MeshGeometry) -> Result<(), String> {
        let m = self.meshes.get_mut(i).ok_or("no such mesh")?;
        if g.indices.is_empty() && g.positions.len() != m.positions.len() {
            return Err("another number of vertices".into());
        }
        m.positions = g.positions;
        if !g.indices.is_empty() {
            m.indices = g.indices;
        }
        Ok(())
    }
}

fn run(tag: &str, src: &str, game: &mut Game, frames: usize) -> Plugins {
    let d = std::env::temp_dir().join(format!("omsi-insides-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(format!("{tag}.lua")), src).unwrap();
    let mut p = Plugins::load(&[d], &HostConfig::default());
    assert_eq!(p.lua.len(), 1);
    for _ in 0..frames {
        p.frame(game);
    }
    p
}

#[test]
fn every_event_at_once() {
    let mut g = Game::default();
    g.vars.insert("seen".into(), 0.0);
    g.vars.insert("named".into(), 0.0);
    g.events.push(GameEvent {
        name: "ticket_sold",
        args: vec![InfoValue::Num(2.5)],
    });
    let _p = run(
        "all",
        r#"
        omsi.on("*", function(name, a)
          if name == "ticket_sold" then omsi.set_var("seen", a) ; omsi.set_var("named", 1) end
        end)
        "#,
        &mut g,
        1,
    );
    assert_eq!(g.vars["named"], 1.0);
    assert_eq!(g.vars["seen"], 2.5);
}

#[test]
fn a_plugin_of_the_folder_reaches_every_object() {
    let mut g = Game::default();
    g.vars.insert("count".into(), 0.0);
    g.objects.insert(
        8,
        (
            "object:gate-1".into(),
            HashMap::from([("open".into(), 0.0)]),
        ),
    );
    let _p = run(
        "objects",
        r#"
        function on_frame()
          local list = omsi.scene.objects(0, 0, 50)
          omsi.set_var("count", #list)
          omsi.object.set_var(list[1].id, "open", 1)
        end
        "#,
        &mut g,
        1,
    );
    assert_eq!(g.vars["count"], 1.0);
    assert_eq!(
        g.objects[&8].1["open"], 1.0,
        "not its own object, but it may change the world"
    );
}

#[test]
fn the_bus_geometry_reads_and_changes() {
    let mut g = Game::default();
    g.vars.insert("verts".into(), 0.0);
    g.vars.insert("bad".into(), 0.0);
    g.meshes.push(MeshGeometry {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![[0.0, 0.0]; 3],
        indices: vec![0, 1, 2],
    });
    let _p = run(
        "geometry",
        r#"
        function on_frame()
          local m = omsi.bus.meshes()[1]
          omsi.set_var("verts", m.vertices)
          local g = omsi.bus.mesh_get(m.index)
          g.positions[3] = 0.5                        -- z of the first vertex
          assert(omsi.bus.mesh_set(m.index, { positions = g.positions }))
          local ok = omsi.bus.mesh_set(m.index, { positions = { 0, 0, 0 } })
          omsi.set_var("bad", ok and 0 or 1)
          local fine, why = pcall(omsi.bus.mesh_set, m.index, { positions = g.positions, indices = { 0, 1, 9 } })
          if not fine then omsi.set_var("bad", 2) end
        end
        "#,
        &mut g,
        1,
    );
    assert_eq!(g.vars["verts"], 3.0);
    assert_eq!(g.meshes[0].positions[0], [0.0, 0.0, 0.5]);
    assert_eq!(g.vars["bad"], 2.0, "an index past the vertices is an error");
}

#[test]
fn meshes_of_its_own_are_checked_and_go_with_the_plugin() {
    let mut g = Game::default();
    g.vars.insert("ok".into(), 0.0);
    g.vars.insert("bad".into(), 0.0);
    let mut p = run(
        "own",
        r#"
        function on_frame()
          local ok = omsi.mesh.set("tri", {
            positions = { 0, 0, 0,  1, 0, 0,  0, 1, 0 },
            indices = { 0, 1, 2 },
            color = { 1, 0, 0 },
          })
          omsi.set_var("ok", ok and 1 or 0)
          local fine = pcall(omsi.mesh.set, "bad", { positions = { 0, 0, 0 }, indices = { 0, 1 } })
          omsi.set_var("bad", fine and 0 or 1)
        end
        "#,
        &mut g,
        1,
    );
    assert_eq!(g.vars["ok"], 1.0);
    assert_eq!(g.vars["bad"], 1.0);
    let changes = p.hub.meshes.borrow_mut().changes(false);
    assert_eq!(changes.len(), 1);
    let m = changes[0].1.as_ref().unwrap();
    assert_eq!(m.indices, vec![0, 1, 2]);
    assert_eq!(m.color, [1.0, 0.0, 0.0, 1.0]);
    p.finalize();
    let gone = p.hub.meshes.borrow_mut().changes(false);
    assert!(
        gone.iter().all(|(_, m)| m.is_none()) && !gone.is_empty(),
        "taken away when it stops"
    );
}

#[allow(dead_code)]
fn _unused(_: PathBuf) {}

#[test]
fn lights_and_textures_of_its_own() {
    let mut g = Game::default();
    g.vars.insert("bad".into(), 0.0);
    g.vars.insert("escape".into(), 0.0);
    let mut p = run(
        "lights",
        r#"
        function on_frame()
          assert(omsi.light.set("lamp", { x = 1, y = 2, z = 3, radius = 20, color = { 1, 0.5, 0 }, direction = { 0, 0, -1 }, cone = 40 }))
          assert(omsi.texture.create("sign", 2, 1, string.char(255, 0, 0, 255, 0, 0, 255, 255)))
          local fine = pcall(omsi.texture.create, "bad", 2, 2, "abc")
          omsi.set_var("bad", fine and 0 or 1)
          local ok = omsi.texture.load("x", "../../etc/passwd")
          omsi.set_var("escape", ok and 0 or 1)
          assert(omsi.mesh.set("board", { positions = { 0,0,0, 1,0,0, 0,1,0 }, uvs = { 0,0, 1,0, 0,1 }, indices = { 0, 1, 2 }, texture = "sign" }))
        end
        "#,
        &mut g,
        1,
    );
    assert_eq!(g.vars["bad"], 1.0, "the pixels must fit the size");
    assert_eq!(g.vars["escape"], 1.0, "never a file outside the plugin");
    {
        let v = p.hub.visuals.borrow();
        let l = v.lights.values().next().unwrap();
        assert_eq!(l.pos, [1.0, 2.0, 3.0]);
        assert_eq!(l.cone[1], 40.0);
    }
    let tex = p.hub.visuals.borrow_mut().texture_changes(false);
    assert_eq!(tex.len(), 1);
    let m = p.hub.meshes.borrow_mut().changes(false);
    assert_eq!(m[0].1.as_ref().unwrap().texture.as_deref(), Some("sign"));
    p.finalize();
    assert!(
        p.hub.visuals.borrow().lights.is_empty(),
        "gone with the plugin"
    );
}

#[test]
fn a_reversing_camera_of_its_own() {
    let mut g = Game::default();
    for v in ["ok", "third", "large"] {
        g.vars.insert(v.into(), 0.0);
    }
    let mut p = run(
        "rear",
        r#"
        n = 0
        function on_frame()
          n = n + 1
          local b = omsi.bus.body()
          assert(b.width == 2.5 and b.y == 0.5 and b.eye.x < 0 and not b.turned)
          assert(omsi.bus.body(1) == nil)
          local d, mesh, nx, ny = omsi.bus.raycast(b.eye, { 0, 1, 0 }, 3, { inside = true })
          assert(d == 1.5 and mesh == 3 and ny == -1)
          assert(omsi.bus.raycast(b.eye, { 0, 1, 0 }) == nil)
          assert(omsi.scene.clearance({ 0, 0, 0 }, 180, 3) == 1.5)
          assert(omsi.scene.clearance({ 0, 0, 0 }, 0, 3) == nil)
          assert(omsi.texture.camera("rear", 64, 36, { x = 0, y = -6, z = 2.8, yaw = 180, pitch = -50, rate = n }))
          assert(omsi.texture.camera("door", 64, 64, { x = 1, y = 2, z = 2 }))
          omsi.set_var("third", omsi.texture.camera("more", 64, 64, { x = 1, y = 2, z = 2 }) and 0 or 1)
          omsi.set_var("large", pcall(omsi.texture.camera, "rear", 2048, 64, { x = 0, y = 0, z = 0 }) and 0 or 1)
          assert(omsi.mesh.set("screen", { positions = { 0,0,0, 1,0,0, 0,1,0 }, indices = { 0, 1, 2 }, texture = "rear", glow = true }))
          omsi.set_var("ok", n)
        end
        "#,
        &mut g,
        2,
    );
    assert_eq!(
        (g.vars["ok"], g.vars["third"], g.vars["large"]),
        (2.0, 1.0, 1.0)
    );
    let mut v = p.hub.visuals.borrow_mut();
    let rear = v.cameras().find(|(k, _)| k.1 == "rear").unwrap().1;
    assert_eq!((rear.rate, rear.yaw, rear.fov), (2.0, 180.0, 60.0));
    assert_eq!(v.texture_changes(false).len(), 2, "moved, not made again");
    drop(v);
    assert!(
        p.hub.meshes.borrow_mut().changes(false)[0]
            .1
            .as_ref()
            .unwrap()
            .glow
    );
    p.finalize();
    assert_eq!(p.hub.visuals.borrow().cameras().count(), 0);
}

#[test]
fn it_drives_moves_and_spawns() {
    let mut g = Game::default();
    g.vars.insert("car".into(), 0.0);
    let _p = run(
        "drive",
        r#"
        function on_frame()
          omsi.bus.hold_controls({ throttle = 0.4, steering = -0.2 }, 2)
          omsi.bus.push({ 0, 5, 0 })
          omsi.object.place(8, { x = 10, heading = 90 })
          omsi.object.hide(9)
          omsi.set_var("car", omsi.traffic.spawn({ 0, 0, 0 }, { model = "Golf" }))
        end
        "#,
        &mut g,
        1,
    );
    let h = g.held.unwrap();
    assert_eq!(
        (h.throttle, h.brake, h.steering, h.seconds),
        (Some(0.4), None, Some(-0.2), 2.0)
    );
    assert_eq!(g.motion, Some(([0.0, 5.0, 0.0], true)));
    let (id, pos, heading, hidden, reset) = g.placed[0];
    assert_eq!((id, heading, hidden, reset), (8, Some(90.0), None, false));
    let pos = pos.unwrap();
    assert!(
        pos[0] == 10.0 && pos[1].is_nan() && pos[2].is_nan(),
        "a missing coordinate stays"
    );
    assert_eq!(g.placed[1], (9, None, None, Some(true), false));
    assert_eq!(g.spawned, ["Golf"]);
    assert_eq!(g.vars["car"], 77.0);
}
