//! The game's insides: meshes a plugin makes in the world (`mesh.*`), every scenery object
//! (`scene.objects`), and the geometry of the player's bus (`bus.meshes`, `bus.mesh_*`).
//! What only changes the game needs the game's own permissions (`ui`, `vehicle_write`);
//! reading needs none, as everywhere.

use super::{def, o, p, rec};
use crate::api::meshes::{MAX_VERTICES, MeshFrame, PluginMesh};
use crate::api::{ApiError, ApiFn, Value};
use crate::io::{BusRay, MeshGeometry};

const NEW: &str = "unreleased";

fn err(f: &str, msg: impl Into<String>) -> ApiError {
    ApiError(format!("omsi.{f}: {}", msg.into()))
}

/// A flat list of numbers, `n` to an item (`{x1, y1, z1, x2, ...}`), or a list of tables.
fn tuples<const N: usize>(
    f: &str,
    what: &str,
    v: Option<&Value>,
) -> Result<Vec<[f32; N]>, ApiError> {
    let Some(v) = v.filter(|v| !v.is_nil()) else {
        return Ok(Vec::new());
    };
    let items = v.items();
    if !v.is_table() {
        return Err(err(f, format!("{what} must be a table")));
    }
    let mut out = Vec::with_capacity(items.len() / N + 1);
    if items.first().is_some_and(Value::is_table) {
        for (i, t) in items.iter().enumerate() {
            let xs = t.items();
            let mut a = [0f32; N];
            for (k, slot) in a.iter_mut().enumerate() {
                *slot = xs
                    .get(k)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| err(f, format!("{what}[{}] must hold {N} numbers", i + 1)))?
                    as f32;
            }
            out.push(a);
        }
    } else {
        if items.len() % N != 0 {
            return Err(err(
                f,
                format!("a flat list of {what} has {N} numbers each"),
            ));
        }
        for c in items.chunks(N) {
            let mut a = [0f32; N];
            for (k, slot) in a.iter_mut().enumerate() {
                *slot = c[k]
                    .as_f64()
                    .ok_or_else(|| err(f, format!("{what} must be numbers")))?
                    as f32;
            }
            out.push(a);
        }
    }
    if out.iter().flatten().any(|x| !x.is_finite()) {
        return Err(err(f, format!("{what} must be finite numbers")));
    }
    Ok(out)
}

fn indices(f: &str, v: Option<&Value>, verts: usize) -> Result<Vec<u32>, ApiError> {
    let Some(v) = v.filter(|v| !v.is_nil()) else {
        return Err(err(f, "indices are needed: three a triangle"));
    };
    let mut out = Vec::with_capacity(v.items().len());
    for i in v.items() {
        let n = i
            .as_i64()
            .filter(|n| *n >= 0 && (*n as usize) < verts)
            .ok_or_else(|| {
                err(
                    f,
                    format!("an index must be 0 to {} (from 0)", verts.saturating_sub(1)),
                )
            })?;
        out.push(n as u32);
    }
    if out.is_empty() || out.len() % 3 != 0 {
        return Err(err(f, "indices come three a triangle"));
    }
    Ok(out)
}

/// The geometry of a table `{positions, normals, uvs, indices}`.
fn geometry(f: &str, v: &Value, need_indices: bool) -> Result<MeshGeometry, ApiError> {
    let positions = tuples::<3>(f, "positions", v.get("positions"))?;
    if positions.is_empty() {
        return Err(err(f, "positions are needed"));
    }
    if positions.len() > MAX_VERTICES {
        return Err(err(f, format!("at most {MAX_VERTICES} vertices a mesh")));
    }
    let normals = tuples::<3>(f, "normals", v.get("normals"))?;
    let uvs = tuples::<2>(f, "uvs", v.get("uvs"))?;
    for (name, n) in [("normals", normals.len()), ("uvs", uvs.len())] {
        if n != 0 && n != positions.len() {
            return Err(err(f, format!("{name}: one per vertex, or none")));
        }
    }
    let indices = if need_indices || v.get("indices").is_some_and(|i| !i.is_nil()) {
        indices(f, v.get("indices"), positions.len())?
    } else {
        Vec::new()
    };
    Ok(MeshGeometry {
        positions,
        normals,
        uvs,
        indices,
    })
}

fn three(v: Option<&Value>, d: [f64; 3]) -> [f64; 3] {
    let Some(v) = v else { return d };
    let items = v.items();
    let at = |i: usize, k: &str| items.get(i).or_else(|| v.get(k)).and_then(Value::as_f64);
    [
        at(0, "x").unwrap_or(d[0]),
        at(1, "y").unwrap_or(d[1]),
        at(2, "z").unwrap_or(d[2]),
    ]
}

fn plugin_mesh(v: &Value) -> Result<PluginMesh, ApiError> {
    const F: &str = "mesh.set";
    if !v.is_table() {
        return Err(err(F, "the mesh is a table"));
    }
    let g = geometry(F, v, true)?;
    let mut color = [0.8, 0.8, 0.8, 1.0];
    if let Some(c) = v.get("color").filter(|c| !c.is_nil()) {
        let n: Vec<f64> = c.items().iter().filter_map(Value::as_f64).collect();
        if !(n.len() == 3 || n.len() == 4) || n.len() != c.items().len() {
            return Err(err(F, "color is {r, g, b} or {r, g, b, a}, each 0 to 1"));
        }
        for (i, x) in n.iter().enumerate() {
            color[i] = x.clamp(0.0, 1.0) as f32;
        }
    }
    let frame = match v.get("frame").and_then(Value::as_str) {
        None | Some("world") => MeshFrame::World,
        Some("bus") => MeshFrame::Bus,
        Some(other) => {
            return Err(err(
                F,
                format!("frame is \"world\" or \"bus\", not \"{other}\""),
            ));
        }
    };
    let origin = three(v.get("origin"), [0.0; 3]);
    let rot = three(v.get("rotation"), [0.0; 3]);
    if origin.iter().chain(rot.iter()).any(|x| !x.is_finite()) {
        return Err(err(F, "origin and rotation must be finite numbers"));
    }
    Ok(PluginMesh {
        positions: g.positions,
        normals: g.normals,
        uvs: g.uvs,
        indices: g.indices,
        color,
        frame,
        origin,
        rotation: rot.map(|x| x as f32),
        two_sided: v.get("two_sided").is_none_or(Value::truthy),
        texture: v.get("texture").and_then(Value::to_text),
        glow: v.get("glow").is_some_and(Value::truthy),
    })
}

fn flat<const N: usize>(v: &[[f32; N]]) -> Value {
    Value::List(v.iter().flatten().map(|x| Value::Num(*x as f64)).collect())
}

pub(crate) static FNS: &[ApiFn] = &[
    def!(
        "mesh.set",
        "scene",
        [p("id", "string"), p("mesh", "table")],
        "true, or false and the reason",
        "Makes mesh `id` of the plugin in the world, or changes it: any triangles, lit and shaded as the scene round them. `mesh` is `{positions, indices, normals, uvs, color, frame, origin, rotation, two_sided, texture, glow}`: `positions` a flat list `{x1, y1, z1, x2, ...}` (or of `{x, y, z}`) in metres from `origin`, `indices` three a triangle (from 0), `normals` and `uvs` one per vertex or none (the normals are then worked out), `color` `{r, g, b[, a]}` 0 to 1, `frame` `\"world\"` (map coordinates, the default) or `\"bus\"` (the player's bus's frame: x right, y forward, z up, moving with it), `rotation` `{pitch, roll, heading}` in degrees, `texture` the id of one of the plugin's textures (`texture.load`, `texture.create`, `texture.camera`), `glow` true for a mesh that shows its own colours whatever the light round it (a screen, a lamp). With `two_sided` false a triangle is seen from the side its corners run clockwise. At most 262144 vertices a mesh, 1048576 and 4096 meshes a plugin. Set it again to change it.",
        NEW,
        Ui,
        true,
        |c, a| {
            let id = a.str(0)?;
            let mesh = plugin_mesh(a.get(1))?;
            let owner = c.state().owner;
            let ok = c.state().hub.meshes.borrow_mut().set(owner, &id, mesh);
            Ok::<_, ApiError>(super::core::ok_or_reason(if ok {
                Ok(())
            } else {
                Err("the plugin has too many meshes or vertices".into())
            }))
        }
    ),
    def!(
        "mesh.remove",
        "scene",
        [p("id", "string")],
        "boolean",
        "Takes mesh `id` of the plugin away.",
        NEW,
        Ui,
        false,
        |c, a| {
            let id = a.str(0)?;
            let owner = c.state().owner;
            c.state().hub.meshes.borrow_mut().remove(owner, &id)
        }
    ),
    def!(
        "mesh.clear",
        "scene",
        [],
        "integer",
        "Takes every mesh of the plugin away; how many there were.",
        NEW,
        Ui,
        false,
        |c, a| {
            let owner = c.state().owner;
            c.state().hub.meshes.borrow_mut().remove_owner(owner) as i64
        }
    ),
    def!(
        "mesh.list",
        "scene",
        [],
        "list of strings",
        "The ids of the plugin's meshes.",
        NEW,
        None,
        false,
        |c, a| {
            let owner = c.state().owner;
            let ids = c.state().hub.meshes.borrow().ids(owner);
            Value::List(ids.into_iter().map(Value::from).collect())
        }
    ),
    def!(
        "scene.objects",
        "object",
        [p("x", "number"), p("y", "number"), o("radius", "number")],
        "list of `{id, file, x, y, z, heading, scripted}`",
        "Every scenery object placed within `radius` m (default 100, at most 2000) of x, y on the loaded tiles, with its `.sco` file where the game knows it. A plugin that may change the world (`world_write`, not a vehicle's or an object's script) reaches each one with `object.var`, `object.set_var`, `object.trigger`, `object.set_mesh` and `object.set_visible`; `scripted` says whether it has variables and animations to change.",
        NEW,
        None,
        false,
        |c, a| {
            let (x, y) = (a.num(0)?, a.num(1)?);
            let r = a.opt_num(2)?.unwrap_or(100.0).clamp(0.0, 2000.0);
            let list = c.io().scene_objects(x, y, r);
            Ok::<_, ApiError>(Value::List(
                list.into_iter()
                    .map(|o| {
                        rec(vec![
                            ("id", o.id.into()),
                            ("file", Value::opt(o.file)),
                            ("x", o.pos[0].into()),
                            ("y", o.pos[1].into()),
                            ("z", o.pos[2].into()),
                            ("heading", o.heading.into()),
                            ("scripted", o.scripted.into()),
                        ])
                    })
                    .collect(),
            ))
        }
    ),
    def!(
        "bus.meshes",
        "vehicle",
        [],
        "list of `{index, file, vertices, triangles, changed, inside, clickable, mirror}`",
        "The meshes of the player's bus in its model's order (`index` from 0, as `bus.mesh_get` takes it); `changed` when a plugin changed its geometry, `inside` when it is drawn now for who sits in the bus, `clickable` for a switch or a lever, `mirror` when it shows one of the mirrors.",
        NEW,
        None,
        false,
        |c, a| {
            Value::List(
                c.io()
                    .bus_meshes()
                    .into_iter()
                    .map(|m| {
                        rec(vec![
                            ("index", (m.index as i64).into()),
                            ("file", m.file.into()),
                            ("vertices", (m.vertices as i64).into()),
                            ("triangles", (m.triangles as i64).into()),
                            ("changed", m.changed.into()),
                            ("inside", m.inside.into()),
                            ("clickable", m.clickable.into()),
                            ("mirror", m.mirror.into()),
                        ])
                    })
                    .collect(),
            )
        }
    ),
    def!(
        "bus.body",
        "vehicle",
        [o("section", "integer")],
        "table or nil",
        "The size of the player's bus, or of `section` 1, 2, ... coupled behind it, from its collision box: `{width, length, height, x, y, z, turned, eye}` in metres in the model's frame, `x, y, z` the middle of the box, `turned` when the section is coupled back to front, `eye` `{x, y, z}` the driver's eye at the standard seat (the bus only).",
        NEW,
        None,
        false,
        |c, a| {
            let section = a.opt_int(0)?.unwrap_or(0);
            let b = usize::try_from(section)
                .ok()
                .and_then(|s| c.io().bus_body(s));
            Ok::<_, ApiError>(b.map(|b| {
                let n = |x: f32| Value::Num(x as f64);
                let mut out = vec![
                    ("width", n(b.size[0])),
                    ("length", n(b.size[1])),
                    ("height", n(b.size[2])),
                    ("x", n(b.middle[0])),
                    ("y", n(b.middle[1])),
                    ("z", n(b.middle[2])),
                    ("turned", b.turned.into()),
                ];
                if let Some(e) = b.eye {
                    let eye = [("x", n(e[0])), ("y", n(e[1])), ("z", n(e[2]))];
                    out.push(("eye", Value::map(eye)));
                }
                rec(out)
            }))
        }
    ),
    def!(
        "bus.raycast",
        "vehicle",
        [
            p("from", "table"),
            p("dir", "table"),
            o("max", "number"),
            o("options", "table")
        ],
        "distance, mesh index, nx, ny, nz or nothing",
        "What a ray from `from` `{x, y, z}` along `dir` `{x, y, z}` first meets of the player's bus itself, both in its model's frame (x right, y forward, z up), within `max` metres (default 20): how far, which mesh (as `bus.meshes` numbers them) and the way the surface there faces. `options`: `section` (1, 2, ...: a section coupled behind, in its own frame), `inside` true for what is drawn from inside the bus only, `glass` true to stop at the windows too. Meshes hidden at the moment are passed through. The shape is the model's own: dents and `bus.mesh_set` do not change it.",
        NEW,
        None,
        true,
        |c, a| {
            const F: &str = "bus.raycast";
            let point = |v: &Value, what: &str| {
                let p = three(Some(v), [f64::NAN; 3]);
                match p.iter().all(|x| x.is_finite()) {
                    true => Ok(p.map(|x| x as f32)),
                    false => Err(err(F, format!("{what} is {{x, y, z}}"))),
                }
            };
            let (from, dir) = (point(a.get(0), "from")?, point(a.get(1), "dir")?);
            let max = a.opt_num(2)?.unwrap_or(20.0).clamp(0.0, 100.0) as f32;
            let flag = |k: &str| a.get(3).get(k).is_some_and(Value::truthy);
            let section = a.get(3).get("section").and_then(Value::as_i64);
            let ray = BusRay {
                from,
                dir,
                max,
                section: section.and_then(|s| usize::try_from(s).ok()).unwrap_or(0),
                inside: flag("inside"),
                glass: flag("glass"),
            };
            Ok::<_, ApiError>(super::multi(c.io().bus_raycast(ray).map(|h| {
                let [x, y, z] = h.normal.map(|x| Value::Num(x as f64));
                [
                    Value::Num(h.distance as f64),
                    Value::Int(h.mesh as i64),
                    x,
                    y,
                    z,
                ]
            })))
        }
    ),
    def!(
        "bus.mesh_get",
        "vehicle",
        [p("index", "integer")],
        "`{positions, normals, uvs, indices}` or nil",
        "The geometry of mesh `index` of the player's bus as it is drawn now, in the bus's frame (x right, y forward, z up, metres): flat lists of 3, 3 and 2 numbers a vertex, three indices a triangle (from 0).",
        NEW,
        None,
        false,
        |c, a| {
            let i = a.int(0)?;
            let g = usize::try_from(i).ok().and_then(|i| c.io().bus_mesh_get(i));
            g.map(|g| {
                rec(vec![
                    ("positions", flat(&g.positions)),
                    ("normals", flat(&g.normals)),
                    ("uvs", flat(&g.uvs)),
                    (
                        "indices",
                        Value::List(g.indices.iter().map(|i| Value::Int(*i as i64)).collect()),
                    ),
                ])
            })
        }
    ),
    def!(
        "bus.mesh_set",
        "vehicle",
        [p("index", "integer"), p("mesh", "table")],
        "true, or false and the reason",
        "Draws mesh `index` of the player's bus with other geometry: `{positions, normals, uvs, indices}` as `bus.mesh_get` gives it. With the same number of vertices and no `indices` only the vertices move (a dent, a bend, a door that warps); with `indices` the mesh is made anew. Missing normals are worked out, missing uvs kept. Only this bus changes, not others of its type; the change lasts until `bus.mesh_reset` or the player leaves the bus. A dent adds vertices to the mesh: read it again with `bus.mesh_get` before you move the vertices of a bus that crashed. With as many vertices as the model has, the mesh is drawn from the model again and loses its dents.",
        NEW,
        VehicleWrite,
        true,
        |c, a| {
            let i = a.int(0)?;
            let g = geometry("bus.mesh_set", a.get(1), false)?;
            let i = usize::try_from(i).map_err(|_| err("bus.mesh_set", "index is 0 or more"))?;
            Ok::<_, ApiError>(super::core::ok_or_reason(c.io().bus_mesh_set(i, g)))
        }
    ),
    def!(
        "bus.mesh_reset",
        "vehicle",
        [p("index", "integer")],
        "boolean",
        "Mesh `index` of the player's bus as its model has it again (collision dents included).",
        NEW,
        VehicleWrite,
        false,
        |c, a| {
            let i = a.int(0)?;
            usize::try_from(i).is_ok_and(|i| c.io().bus_mesh_reset(i))
        }
    ),
];
