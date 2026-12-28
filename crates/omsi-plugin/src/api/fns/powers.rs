//! More of the game for plugins: lights in the world (`light.*`), textures of their own for
//! their meshes (`texture.*`), the bus's motion, service and controls, and changing the bus.
//! Each needs the game's own permission for what it changes (`ui`, `vehicle_write`).

use super::{def, o, p, rec};
use crate::api::visuals::{
    LightFrame, MAX_CAMERA_SIDE, MAX_SIDE, PluginCamera, PluginLight, TextureSource,
};
use crate::api::{ApiError, ApiFn, Value};
use crate::io::HeldControls;

const NEW: &str = "unreleased";

fn err(f: &str, m: impl Into<String>) -> ApiError {
    ApiError(format!("omsi.{f}: {}", m.into()))
}

fn three(v: Option<&Value>) -> Option<[f64; 3]> {
    let v = v.filter(|v| !v.is_nil())?;
    let items = v.items();
    let at = |i: usize, k: &str| items.get(i).or_else(|| v.get(k)).and_then(Value::as_f64);
    Some([at(0, "x")?, at(1, "y")?, at(2, "z")?]).filter(|a| a.iter().all(|x| x.is_finite()))
}

fn num(v: &Value, k: &str, d: f64) -> f64 {
    v.get(k)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .unwrap_or(d)
}

fn light(v: &Value) -> Result<PluginLight, ApiError> {
    const F: &str = "light.set";
    if !v.is_table() {
        return Err(err(F, "the light is a table"));
    }
    let pos = three(v.get("pos")).or_else(|| {
        Some([
            v.get("x")?.as_f64()?,
            v.get("y")?.as_f64()?,
            v.get("z")?.as_f64()?,
        ])
    });
    let pos = pos.ok_or_else(|| err(F, "the light needs a position: x, y, z (or pos)"))?;
    let mut color = [1.0f32; 3];
    if let Some(c) = v.get("color").filter(|c| !c.is_nil()) {
        let n: Vec<f64> = c.items().iter().filter_map(Value::as_f64).collect();
        if n.len() < 3 {
            return Err(err(F, "color is {r, g, b}, each 0 to 1"));
        }
        for i in 0..3 {
            color[i] = n[i].clamp(0.0, 1.0) as f32;
        }
    }
    let direction = three(v.get("direction"))
        .unwrap_or([0.0; 3])
        .map(|x| x as f32);
    let cone = num(v, "cone", 30.0).clamp(1.0, 89.0) as f32;
    let inner = num(v, "inner", (cone * 0.7) as f64).clamp(0.0, cone as f64) as f32;
    let frame = match v.get("frame").and_then(Value::as_str) {
        None | Some("world") => LightFrame::World,
        Some("bus") => LightFrame::Bus,
        Some(o) => {
            return Err(err(
                F,
                format!("frame is \"world\" or \"bus\", not \"{o}\""),
            ));
        }
    };
    Ok(PluginLight {
        pos,
        radius: num(v, "radius", 10.0).clamp(0.1, 500.0) as f32,
        color,
        intensity: num(v, "intensity", 1.0).clamp(0.0, 100.0) as f32,
        direction,
        cone: [inner, cone],
        frame,
    })
}

/// Pixels from a string of RGBA bytes, or a list of numbers 0-255.
fn pixels(f: &str, v: &Value, w: u32, h: u32) -> Result<Vec<u8>, ApiError> {
    let want = (w as usize) * (h as usize) * 4;
    let data = match v {
        Value::Bytes(b) => b.clone(),
        Value::Str(s) => s.as_bytes().to_vec(),
        Value::List(l) => l
            .iter()
            .map(|x| {
                x.as_i64()
                    .filter(|n| (0..=255).contains(n))
                    .map(|n| n as u8)
            })
            .collect::<Option<Vec<u8>>>()
            .ok_or_else(|| err(f, "pixels are numbers 0 to 255"))?,
        Value::Nil => vec![255; want],
        _ => {
            return Err(err(
                f,
                "pixels are a string of RGBA bytes or a list of numbers",
            ));
        }
    };
    if data.len() != want {
        return Err(err(
            f,
            format!("{w}x{h} needs {want} bytes (RGBA), not {}", data.len()),
        ));
    }
    Ok(data)
}

fn size(f: &str, a: &crate::api::Args, i: usize) -> Result<u32, ApiError> {
    let n = a.int(i)?;
    u32::try_from(n)
        .ok()
        .filter(|n| (1..=MAX_SIDE).contains(n))
        .ok_or_else(|| err(f, format!("a side is 1 to {MAX_SIDE} pixels")))
}

fn opt_unit(v: &Value, k: &str, lo: f64) -> Option<f32> {
    v.get(k)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(lo, 1.0) as f32)
}

/// A file of the plugin's own folder, or of its data folder (`data/...`), never outside.
fn own_file(c: &mut crate::api::Ctx<'_>, rel: &str) -> Result<std::path::PathBuf, String> {
    let s = c.state();
    if let Some(rest) = rel.strip_prefix("data/") {
        return crate::api::paths::inside(&s.data_dir, rest);
    }
    let folder = s
        .folder
        .clone()
        .ok_or("the plugin has no folder of files")?;
    crate::api::paths::inside(&folder, rel)
}

fn camera(f: &str, v: &Value) -> Result<PluginCamera, ApiError> {
    let pos = three(Some(v)).ok_or_else(|| err(f, "camera is {x, y, z, ...}"))?;
    let n = |k: &str, d: f64| match v.get(k).filter(|x| !x.is_nil()) {
        None => Ok(d as f32),
        Some(x) => (x.as_f64().filter(|x| x.is_finite()))
            .map(|x| x as f32)
            .ok_or_else(|| err(f, format!("{k} must be a number"))),
    };
    let frame = match v.get("frame").and_then(Value::as_str) {
        None | Some("bus") => LightFrame::Bus,
        Some("world") => LightFrame::World,
        Some(o) => {
            return Err(err(
                f,
                format!("frame is \"world\" or \"bus\", not \"{o}\""),
            ));
        }
    };
    Ok(PluginCamera {
        frame,
        section: n("section", 0.0)?.max(0.0) as usize,
        pos,
        yaw: n("yaw", 0.0)?,
        pitch: n("pitch", 0.0)?.clamp(-89.0, 89.0),
        fov: n("fov", 60.0)?.clamp(5.0, 120.0),
        rate: n("rate", 15.0)?.clamp(0.0, 30.0),
        light: n("light", 0.0)?.clamp(0.0, 1.0),
    })
}

pub(crate) static FNS: &[ApiFn] = &[
    def!(
        "light.set",
        "scene",
        [p("id", "string"), p("light", "table")],
        "true, or false and the reason",
        "Puts light `id` of the plugin into the world, or changes it: `{x, y, z, radius, color, intensity, direction, cone, inner, frame}` - a point light, or a spot light along `direction` with a cone of `cone` degrees (full strength within `inner`). `frame` `\"bus\"` measures the position (and direction) in the player's bus's frame, so the light moves with it. Up to 256 lights a plugin; they light the scene as the game's own lamps do.",
        NEW,
        Ui,
        true,
        |c, a| {
            let id = a.str(0)?;
            let l = light(a.get(1))?;
            let owner = c.state().owner;
            let ok = c.state().hub.visuals.borrow_mut().set_light(owner, &id, l);
            Ok::<_, ApiError>(super::core::ok_or_reason(if ok {
                Ok(())
            } else {
                Err("the plugin has 256 lights already".into())
            }))
        }
    ),
    def!(
        "light.remove",
        "scene",
        [p("id", "string")],
        "boolean",
        "Takes light `id` of the plugin away.",
        NEW,
        Ui,
        false,
        |c, a| {
            let id = a.str(0)?;
            let owner = c.state().owner;
            c.state().hub.visuals.borrow_mut().remove_light(owner, &id)
        }
    ),
    def!(
        "texture.load",
        "scene",
        [p("id", "string"), p("file", "string")],
        "true, or false and the reason",
        "Makes texture `id` of the plugin from a picture file of its own folder (or its data folder: `data/...`): png, jpg, bmp, tga or dds. Its meshes draw with it by `texture = id`.",
        NEW,
        Ui,
        true,
        |c, a| {
            let (id, file) = (a.str(0)?, a.str(1)?);
            let path = match own_file(c, &file) {
                Ok(p) => p,
                Err(e) => return Ok::<_, ApiError>(super::core::ok_or_reason(Err(e))),
            };
            if !path.is_file() {
                return Ok(super::core::ok_or_reason(Err(format!("no file {file}"))));
            }
            let owner = c.state().owner;
            let ok = c.state().hub.visuals.borrow_mut().set_texture(
                owner,
                &id,
                TextureSource::File(path),
            );
            Ok(super::core::ok_or_reason(if ok {
                Ok(())
            } else {
                Err("the plugin has 256 textures already".into())
            }))
        }
    ),
    def!(
        "texture.create",
        "scene",
        [
            p("id", "string"),
            p("width", "integer"),
            p("height", "integer"),
            o("pixels", "string")
        ],
        "true, or false and the reason",
        "Makes texture `id` of the plugin from pixels: `width` x `height` RGBA, a string of bytes (4 a pixel, row by row from the top) or a list of numbers 0-255; none: white. Draw text, dials or a live map into it and show it on a mesh. Up to 4096 pixels a side and 16 million pixels a plugin.",
        NEW,
        Ui,
        true,
        |c, a| {
            let id = a.str(0)?;
            let (w, h) = (
                size("texture.create", &a, 1)?,
                size("texture.create", &a, 2)?,
            );
            let rgba = pixels("texture.create", a.get(3), w, h)?;
            let owner = c.state().owner;
            let ok = c.state().hub.visuals.borrow_mut().set_texture(
                owner,
                &id,
                TextureSource::Pixels {
                    width: w,
                    height: h,
                    rgba,
                },
            );
            Ok::<_, ApiError>(super::core::ok_or_reason(if ok {
                Ok(())
            } else {
                Err("the plugin's textures would hold too many pixels".into())
            }))
        }
    ),
    def!(
        "texture.camera",
        "scene",
        [
            p("id", "string"),
            p("width", "integer"),
            p("height", "integer"),
            p("camera", "table")
        ],
        "true, or false and the reason",
        "Makes texture `id` of the plugin the live picture of a camera of its own: a reversing camera, a door camera, a television in the saloon. `camera` is `{x, y, z, yaw, pitch, fov, frame, section, rate, light}`: `frame` `\"bus\"` (the player's bus's model frame, the default; `section` 1, 2, ... a section coupled behind) or `\"world\"`, `yaw` degrees clockwise from the front (or north), `pitch` up, `fov` the vertical field of view (default 60), `rate` pictures a second (default 15, at most 30; 0 keeps the last one), `light` the least light in it, 0 to 1. Set it again to move it. Every picture draws the scene once more: set `rate` to 0 while nobody looks. At most 1024 pixels a side and 2 cameras a plugin.",
        NEW,
        Ui,
        true,
        |c, a| {
            const F: &str = "texture.camera";
            let id = a.str(0)?;
            let (width, height) = (size(F, &a, 1)?, size(F, &a, 2)?);
            if width.max(height) > MAX_CAMERA_SIDE {
                return Err(err(F, format!("at most {MAX_CAMERA_SIDE} pixels a side")));
            }
            let camera = camera(F, a.table(3)?)?;
            let owner = c.state().owner;
            let source = TextureSource::Camera {
                width,
                height,
                camera,
            };
            let ok = (c.state().hub.visuals.borrow_mut()).set_texture(owner, &id, source);
            Ok::<_, ApiError>(super::core::ok_or_reason(if ok {
                Ok(())
            } else {
                Err("the plugin has 2 cameras already, or too many textures".into())
            }))
        }
    ),
    def!(
        "texture.remove",
        "scene",
        [p("id", "string")],
        "boolean",
        "Takes texture `id` of the plugin away (its meshes are drawn untextured).",
        NEW,
        Ui,
        false,
        |c, a| {
            let id = a.str(0)?;
            let owner = c.state().owner;
            c.state()
                .hub
                .visuals
                .borrow_mut()
                .remove_texture(owner, &id)
        }
    ),
    def!(
        "bus.set_velocity",
        "vehicle",
        [p("velocity", "table"), o("spin", "table")],
        "boolean",
        "Sets how the player's bus moves from this step on: `velocity` `{x, y, z}` in m/s in the map's frame (x east, y north, z up), and with `spin` `{pitch, roll, yaw}` its turning in rad/s about its own axes. Launch it, stop it dead, make it jump. `false` when the bus has no such physics.",
        NEW,
        VehicleWrite,
        false,
        |c, a| {
            let v = three(Some(a.get(0)))
                .ok_or_else(|| err("bus.set_velocity", "velocity is {x, y, z}"))?;
            let spin = three(Some(a.get(1)));
            Ok::<_, ApiError>(c.io().bus_set_motion(Some(v), false, spin))
        }
    ),
    def!(
        "bus.push",
        "vehicle",
        [p("dv", "table")],
        "boolean",
        "Adds `{x, y, z}` m/s to the player's bus's speed in the map's frame at once: a shove, a gust, a ramp.",
        NEW,
        VehicleWrite,
        false,
        |c, a| {
            let v = three(Some(a.get(0))).ok_or_else(|| err("bus.push", "dv is {x, y, z}"))?;
            Ok::<_, ApiError>(c.io().bus_set_motion(Some(v), true, None))
        }
    ),
    def!(
        "bus.service",
        "vehicle",
        [p("what", "string")],
        "number or nil",
        "A workshop service for the player's bus at once: `\"refuel\"` (fills the tank, or charges the battery, as its scripts do; gives the tank's content), `\"wash\"` (gives the dirt left) or `\"repair\"` (every damage; gives 1). `nil` when the bus has no such service.",
        NEW,
        VehicleWrite,
        false,
        |c, a| {
            let what = a.str(0)?;
            if !matches!(what.as_str(), "refuel" | "wash" | "repair") {
                return Err(err(
                    "bus.service",
                    "what is \"refuel\", \"wash\" or \"repair\"",
                ));
            }
            Ok::<_, ApiError>(c.io().bus_service(&what))
        }
    ),
    def!(
        "bus.set_dirt",
        "vehicle",
        [p("dirt", "number")],
        "boolean",
        "How dirty the player's bus is, 0 (clean) to 1.",
        NEW,
        VehicleWrite,
        false,
        |c, a| {
            let d = a.num(0)?.clamp(0.0, 1.0) as f32;
            Ok::<_, ApiError>(c.io().bus_set_dirt(d))
        }
    ),
    def!(
        "bus.hold_controls",
        "vehicle",
        [p("controls", "table"), o("seconds", "number")],
        "boolean",
        "Holds the player's bus's pedals and steering for `seconds` (default 0.5; call it again each frame to keep driving): `{throttle, brake, clutch, steering}`, pedals 0 to 1, steering -1 (left) to 1 (right); a key left out stays the driver's. An autopilot, a driving school, a remote control. `bus.release_controls()` lets go.",
        NEW,
        VehicleWrite,
        false,
        |c, a| {
            let t = a.table(0)?;
            let held = HeldControls {
                throttle: opt_unit(t, "throttle", 0.0),
                brake: opt_unit(t, "brake", 0.0),
                clutch: opt_unit(t, "clutch", 0.0),
                steering: opt_unit(t, "steering", -1.0),
                seconds: a.opt_num(1)?.unwrap_or(0.5).clamp(0.0, 3600.0) as f32,
            };
            Ok::<_, ApiError>(c.io().bus_hold_controls(held))
        }
    ),
    def!(
        "bus.release_controls",
        "vehicle",
        [],
        "boolean",
        "The driver has the pedals and the steering again.",
        NEW,
        VehicleWrite,
        false,
        |c, a| c.io().bus_hold_controls(HeldControls::default())
    ),
    def!(
        "bus.change",
        "vehicle",
        [p("file", "string"), o("paint", "string")],
        "true, or false and the reason",
        "The player drives another bus: `file` a vehicle file under the game folder (`Vehicles/MAN_SD200/MAN_SD77.bus`, as `game.vehicles` lists them), in paint `paint` if given. It is loaded in the background and takes the current bus's place.",
        NEW,
        VehicleWrite,
        true,
        |c, a| {
            let file = a.str(0)?;
            let paint = a.opt_str(1)?;
            Ok::<_, ApiError>(super::core::ok_or_reason(
                c.io().bus_change(&file, paint.as_deref()),
            ))
        }
    ),
    def!(
        "object.place",
        "object",
        [p("id", "integer"), p("at", "table")],
        "boolean",
        "Moves scenery object `id` - any object a tile of the map places, as `scene.objects` lists them - to `{x, y, z, heading}` (each optional: a missing one stays), live: build a road block, open a gate, rearrange a square. On this game only, for this run (the object editor's Ctrl+S saves its own edits, not a plugin's).",
        NEW,
        WorldWrite,
        false,
        |c, a| {
            let id = a.int(0)?;
            let t = a.table(1)?;
            let pos = match (
                t.get("x").and_then(Value::as_f64),
                t.get("y").and_then(Value::as_f64),
                t.get("z").and_then(Value::as_f64),
            ) {
                (None, None, None) => None,
                (x, y, z) => Some([
                    x.unwrap_or(f64::NAN),
                    y.unwrap_or(f64::NAN),
                    z.unwrap_or(f64::NAN),
                ]),
            };
            let heading = t
                .get("heading")
                .and_then(Value::as_f64)
                .filter(|h| h.is_finite());
            Ok::<_, ApiError>(c.io().object_edit(id, pos, heading, None, false))
        }
    ),
    def!(
        "object.hide",
        "object",
        [p("id", "integer"), o("hidden", "bool")],
        "boolean",
        "Hides scenery object `id` (`hidden` false: shows it again): a tree that blocks a view, a wall to drive through. On this game only, for this run.",
        NEW,
        WorldWrite,
        false,
        |c, a| {
            let id = a.int(0)?;
            let hidden = a.flag(1, true);
            Ok::<_, ApiError>(c.io().object_edit(id, None, None, Some(hidden), false))
        }
    ),
    def!(
        "object.reset",
        "object",
        [p("id", "integer")],
        "boolean",
        "Scenery object `id` where and as the map has it again.",
        NEW,
        WorldWrite,
        false,
        |c, a| {
            let id = a.int(0)?;
            Ok::<_, ApiError>(c.io().object_edit(id, None, None, None, true))
        }
    ),
    def!(
        "scene.raycast",
        "map",
        [p("from", "table"), p("dir", "table"), o("max", "number")],
        "x, y, z or nothing",
        "Where a ray from `from` `{x, y, z}` along `dir` `{x, y, z}` first meets the ground of the loaded tiles, within `max` metres (default 400, at most 2000): what the camera looks at, where a thrown object lands, the ground under a point.",
        NEW,
        None,
        true,
        |c, a| {
            let from =
                three(Some(a.get(0))).ok_or_else(|| err("scene.raycast", "from is {x, y, z}"))?;
            let dir =
                three(Some(a.get(1))).ok_or_else(|| err("scene.raycast", "dir is {x, y, z}"))?;
            let max = a.opt_num(2)?.unwrap_or(400.0).clamp(0.0, 2000.0);
            Ok::<_, ApiError>(super::multi(
                c.io()
                    .scene_raycast(from, dir, max)
                    .map(|p| p.map(Value::Num)),
            ))
        }
    ),
    def!(
        "scene.clearance",
        "map",
        [
            p("from", "table"),
            p("heading", "number"),
            p("reach", "number"),
            o("options", "table")
        ],
        "number or nil",
        "How far it is from `from` `{x, y, z}` (map metres) towards `heading` (degrees clockwise from north) to the first solid thing within `reach` metres (at most 50): the map's objects, the traffic, other players' buses and the people on foot, not the player's own bus. `options`: `width` of the strip looked at (default 1) and its `height` over `from` (default 2). `nil` when it is clear: a parking sensor, a brake assistant.",
        NEW,
        None,
        false,
        |c, a| {
            const F: &str = "scene.clearance";
            let from = three(Some(a.get(0))).ok_or_else(|| err(F, "from is {x, y, z}"))?;
            let (heading, reach) = (a.num(1)?, a.num(2)?);
            let o = |k: &str, d: f64| a.get(3).get(k).and_then(Value::as_f64).unwrap_or(d);
            let (width, height) = (o("width", 1.0), o("height", 2.0));
            if ![heading, reach, width, height]
                .iter()
                .all(|x| x.is_finite())
            {
                return Err(err(F, "the numbers must be finite"));
            }
            Ok::<_, ApiError>(c.io().scene_clearance(
                from,
                heading,
                reach.clamp(0.0, 50.0),
                [width.clamp(0.05, 20.0), height.clamp(0.05, 20.0)],
            ))
        }
    ),
    def!(
        "people.spawn",
        "people",
        [p("at", "table"), o("to", "table")],
        "the person's id, or nil",
        "A person of the map's kinds appears at `{x, y, z, heading}` (on the walkway there) and, with `to` `{x, y, z}`, walks there and stands: a crowd at an event, a passenger at a stop, a pedestrian crossing. `nil` when the people are off or full.",
        NEW,
        TrafficWrite,
        false,
        |c, a| {
            let at = a.table(0)?;
            let pos =
                three(Some(at)).ok_or_else(|| err("people.spawn", "at is {x, y, z, heading}"))?;
            let heading = at.get("heading").and_then(Value::as_f64).unwrap_or(0.0);
            let to = three(Some(a.get(1)));
            Ok::<_, ApiError>(c.io().people_spawn(pos, heading, to))
        }
    ),
    def!(
        "traffic.spawn",
        "traffic",
        [p("at", "table"), o("options", "table")],
        "the car's id, or nil",
        "An AI car appears on the street lane nearest `at` `{x, y, z}` and drives on as the traffic does: `options.model` picks one of the map's traffic types whose file names it (`\"Golf\"`, `Vehicles/Cars/Polizei`), any without; `options.speed` its speed at first, km/h. A traffic jam, a police escort, a car that cuts in. `nil` without a lane or traffic there.",
        NEW,
        TrafficWrite,
        false,
        |c, a| {
            let pos =
                three(Some(a.get(0))).ok_or_else(|| err("traffic.spawn", "at is {x, y, z}"))?;
            let o = a.get(1);
            let model = o.get("model").and_then(Value::to_text);
            let speed = o
                .get("speed")
                .and_then(Value::as_f64)
                .filter(|s| s.is_finite() && *s >= 0.0)
                .map(|s| s as f32);
            Ok::<_, ApiError>(
                c.io()
                    .traffic_spawn(pos, model.as_deref(), speed)
                    .map(|id| id as i64),
            )
        }
    ),
    def!(
        "game.vehicles",
        "game",
        [],
        "list of `{file, name}`",
        "The vehicles installed, as the game's vehicle menu lists them (`file` for `bus.change`).",
        NEW,
        None,
        false,
        |c, a| {
            Value::List(
                c.io()
                    .vehicle_files()
                    .into_iter()
                    .map(|(f, n)| rec(vec![("file", f.into()), ("name", n.into())]))
                    .collect(),
            )
        }
    ),
];
