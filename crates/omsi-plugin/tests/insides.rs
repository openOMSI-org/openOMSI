//! The game's insides: every event at once, every scenery object for a plugin that may change
//! the world, the bus's geometry and meshes of a plugin's own.
use omsi_plugin::{
    BusMesh, GameEvent, HostConfig, InfoValue, MeshGeometry, PluginIo, Plugins, SceneObject,
};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Default)]
struct Game {
    vars: HashMap<String, f32>,
    objects: HashMap<i64, (String, HashMap<String, f32>)>,
    meshes: Vec<MeshGeometry>,
    events: Vec<GameEvent>,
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
            })
            .collect()
    }
    fn bus_mesh_get(&self, i: usize) -> Option<MeshGeometry> {
        self.meshes.get(i).cloned()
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
