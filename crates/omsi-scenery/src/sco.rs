//! `.sco` scenery object definitions (unit `mc_complMapObj`).

use crate::PathDef;
use omsi_cfg::{CfgFile, Entry};
use omsi_model::Model;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderType {
    #[default]
    Normal,
    PreSurface,
    Surface,
    OnSurface,
    BeforeNormal,
    AfterNormal,
    AfterVehicles,
}

impl RenderType {
    /// Drawn as a layer of the ground (`presurface`, `surface`, `on_surface`). The numbered
    /// types (1, 3, 4) only say when an object is drawn - before the others, after them,
    /// after the vehicles - and are standing objects like any other: the lamp posts, the
    /// traffic light poles and the shelters of many mods say `3`, and taken as ground they
    /// cast no shadow and had the terrain cut away under them.
    pub fn is_ground_layer(self) -> bool {
        matches!(
            self,
            RenderType::PreSurface | RenderType::Surface | RenderType::OnSurface
        )
    }
}

/// Parse the OMSI `[rendertype]` spelling used by both a .sco and its model.cfg.
pub fn parse_render_type(value: &str) -> RenderType {
    match value.trim().to_ascii_lowercase().as_str() {
        "presurface" => RenderType::PreSurface,
        "surface" => RenderType::Surface,
        "on_surface" => RenderType::OnSurface,
        "1" => RenderType::BeforeNormal,
        "3" => RenderType::AfterNormal,
        "4" => RenderType::AfterVehicles,
        _ => RenderType::Normal,
    }
}

/// One `[phase]` of a light: the value the lamp scripts read as `TrafficLightPhase`
/// (0..2 red, 3..5 red and yellow, 6..8 green, 9..11 yellow, 12 dark - see the stock
/// `ampel1.osc`) and how many seconds it lasts. A last phase of 0 s lasts until the
/// `[traffic_lights_group]` cycle starts again.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrafficLightPhase {
    pub state: i32,
    pub duration: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrafficLight {
    pub name: String,
    /// `[approachdist_for]` and `[approach_min_delay]` after this light: whose requests count.
    pub askers: LightAskers,
    pub phases: Vec<TrafficLightPhase>,
    /// `[approachdist]` written after this light: how far before its stop line a vehicle
    /// registers a request (m).
    pub approach_dist: Option<f32>,
}

/// Which vehicles may ask a traffic light (openOMSI's own lines after `[approachdist]`,
/// ignored by OMSI 2): without them any vehicle does.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LightAskers {
    pub who: AskerKind,
    /// `[approach_min_delay]`: only one on a timetable at least this late (s; below 0 also
    /// one that much early).
    pub min_delay: Option<f32>,
}

/// The word after `[approachdist_for]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AskerKind {
    #[default]
    Any,
    /// `bus`: the players' vehicles, timetable buses, and buses of the random traffic.
    Bus,
    /// `scheduled`: whoever drives a timetable trip.
    Scheduled,
    /// `player`: a player's vehicle.
    Player,
}

/// A `[traffic_light_time]` program of a crossing: the whole light program the object runs
/// between two times of day, both written as `HHMM` (`730 900`: 07:30 until 09:00;
/// `2200 500`: from 22:00 to 05:00 the next morning), on one line or one per line. The `[traffic_light]`s, their
/// `[phase]`s, `[approachdist]`, `[traffic_lights_group]`, `[traffic_light_stop]` and
/// `[traffic_light_jump]`s written after the line belong to it; the lights before it are the
/// crossing's own program, run at every time no window holds. A file without the line loads
/// exactly as it always did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrafficLightTime {
    /// Start of the window, seconds of the day.
    pub from: f32,
    /// End of it, seconds of the day; below `from` the window runs across midnight.
    pub to: f32,
    pub group: Option<f32>,
    pub lights: Vec<TrafficLight>,
    pub stop: Vec<[f32; 3]>,
    pub jump: Vec<[f32; 4]>,
}

/// A time of day written the way the stock timetables write it (`730` = 07:30), in seconds
/// of the day, wrapped into a day.
pub fn hhmm_seconds(value: f32) -> f32 {
    let n = value.round() as i64;
    let (h, m) = (n / 100, n % 100);
    (h * 3600 + m * 60).rem_euclid(86_400) as f32
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SplineHelper {
    pub spline: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
    pub length: f32,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Attachment {
    pub ops: Vec<(String, Vec<f32>)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReflexionCamera {
    pub values: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapLight {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TriggerBox {
    pub size: [f32; 3],
    pub center: [f32; 3],
    pub reverb: Option<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScriptSet {
    pub varlists: Vec<PathBuf>,
    pub stringvarlists: Vec<PathBuf>,
    pub scripts: Vec<PathBuf>,
    pub constfiles: Vec<PathBuf>,
    /// `[lua_script]` (openOMSI): Lua or compiled (`.oop`) scripts that drive every placed
    /// object of the type (see `omsi_plugin` and `docs/OBJECT_SCRIPTS.md`).
    pub lua: Vec<PathBuf>,
    /// `[lua_range]`: how close the camera must be for them to run (m); 0: the game's.
    pub lua_range: f32,
    /// `[lua_rate]`: how often a frame of theirs runs (per second); 0: every frame.
    pub lua_rate: f32,
}

/// What `[tunnel]` of a scenery object says (openOMSI's own keyword):
///
/// ```text
/// [tunnel]
/// 60      length (m) along the object's own Y axis, centred on its origin (default 20)
/// 9       half width (m) of the tube, how far to the side it is inside (default 7)
/// 6.5     height (m) of the tube over the object's origin, the floor (default: the half width)
/// ```
///
/// All the lines may be left out. Inside, the sun and sky light is kept out and the ambience
/// sounds as in a tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tunnel {
    pub length: f32,
    pub half_width: f32,
    pub height: f32,
}

impl Tunnel {
    pub const DEFAULT_LENGTH: f32 = 20.0;
    pub const DEFAULT_HALF_WIDTH: f32 = 7.0;
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SceneryObject {
    pub path: PathBuf,
    pub friendly_name: String,
    pub groups: Vec<String>,
    pub only_editor: bool,
    /// `[tunnel]` (openOMSI): the object is (a part of) a tunnel - see [`Tunnel`].
    pub tunnel: Option<Tunnel>,
    pub complexity: i32,
    pub render_type: RenderType,
    /// Whether `[rendertype]` appeared in this .sco, which takes precedence over model.cfg.
    pub render_type_explicit: bool,
    pub light_map_mapping: bool,
    pub no_map_lighting: bool,
    pub night_map_mode: i32,
    pub fixed: bool,
    pub abs_height: bool,
    pub collision_mesh: Option<String>,
    pub crossing_height_deformation: Option<String>,
    pub no_collision: bool,
    pub surface: bool,
    /// Whether this .sco supplied `[surface]`; otherwise the model.cfg value may be inherited.
    pub surface_explicit: bool,
    pub switch: Option<i32>,
    pub switch_dir: Vec<i32>,
    /// `[switchdir]` of each `[path]` (parallel to `paths`): the position of the points
    /// (the script's `Switch` variable) that sends a train along it.
    pub path_switch_dir: Vec<Option<i32>>,
    /// `[blockpath] n mode` after a `[path]` (OMSI keeps them with the path, the original):
    /// the other paths of the object that this one blocks while it is taken.
    pub path_blocks: Vec<Vec<(i32, i32)>>,
    /// `[crossingproblem]` after a `[path]`: a vehicle on it keeps the junction clear.
    pub path_crossing_problem: Vec<bool>,
    pub traffic_lights_group: Option<f32>,
    pub traffic_lights: Vec<TrafficLight>,
    pub approach_dist: Option<f32>,
    /// `[traffic_light_stop] light time if_request`: the cycle clock halts at `time` (see
    /// `omsi_sim::traffic::LightStop`).
    pub traffic_light_stop: Vec<[f32; 3]>,
    /// `[traffic_light_jump] light time if_request jump_to`.
    pub traffic_light_jump: Vec<[f32; 4]>,
    /// `[traffic_light_time] from to` programs (openOMSI's own line, ignored by OMSI 2):
    /// the light programs of the other times of day, in file order.
    pub traffic_light_times: Vec<TrafficLightTime>,
    pub spline_helpers: Vec<SplineHelper>,
    pub paths: Vec<PathDef>,
    /// `[use_traffic_light]` index per path (parallel to `paths`, -1 when none).
    pub path_traffic_light: Vec<i32>,
    pub block_paths: Vec<(i32, i32)>,
    pub crossing_problem: bool,
    pub model_file: Option<String>,
    pub script_share: bool,
    pub scripts: ScriptSet,
    pub sound: Option<String>,
    pub sound_ai: Option<String>,
    pub paths_file: Option<String>,
    pub passenger_cabin: Option<String>,
    pub is_bus_stop: bool,
    pub is_entry_point: bool,
    pub is_car_park: bool,
    pub is_traffic_light: bool,
    pub is_signal: bool,
    pub is_help_arrow: bool,
    /// `[openomsi_no_shadow]`: the sun draws no shadow of it (what stands under a roof, woods far off).
    pub no_sun_shadow: bool,
    pub is_depot: bool,
    pub is_petrol_station: bool,
    pub tree: Option<(String, f32, f32, f32, f32)>,
    pub reflexion_cameras: Vec<ReflexionCamera>,
    pub mass: Option<f32>,
    pub moment_of_inertia: Option<[f32; 3]>,
    pub cog: Option<[f32; 3]>,
    pub bounding_box: Option<[f32; 6]>,
    pub crash_mode_pole: Option<(f32, f32)>,
    pub attachments: Vec<Attachment>,
    pub map_lights: Vec<MapLight>,
    /// `[tunnellight]` (openOMSI): the same as `[maplight]`, and it burns round the clock.
    pub tunnel_lights: Vec<MapLight>,
    pub rail_enh: Vec<[f32; 8]>,
    /// (the `[path]` before it in the file, the rail)
    pub third_rail: Vec<(usize, [f32; 6])>,
    pub trigger_boxes: Vec<TriggerBox>,
    pub joinable: bool,
    pub model: Model,
    pub unknown_keywords: Vec<(String, usize)>,
}

fn read_list(r: &mut omsi_cfg::CfgReader, base: &Path) -> Vec<PathBuf> {
    let n = r.count();
    (0..n)
        .map(|_| omsi_cfg::resolve_path(base, r.str()))
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

impl SceneryObject {
    /// Whether the map stores this object's height as it stands (not over the terrain):
    /// Omsi.exe sets that flag (+0x194) at the end of loading the .sco for `[absheight]` and
    /// for every object with a traffic path (0x7b8c66: the path ends `[path]` made, built by
    /// 0x7ba0d0) - crossings, but also a road piece or an invisible AI-path object of a mod
    /// that has no `[splinehelper]`. Put on the terrain as well, such a road stood the
    /// height of the hill above (or under) the ground.
    pub fn absolute_height(&self) -> bool {
        self.abs_height || !self.paths.is_empty()
    }

    /// Cutter filenames and their source folders. A separate model.cfg does not replace
    /// the object's own [terrainhole] declarations, which are not render-mesh overrides.
    pub fn terrain_hole_sources<'a>(
        &'a self,
        model: &'a Model,
    ) -> impl Iterator<Item = (&'a Path, &'a str)> {
        let model_dir = model.path.parent().unwrap_or_else(|| Path::new(""));
        let sco_dir = self.path.parent().unwrap_or_else(|| Path::new(""));
        model
            .terrain_hole_meshes()
            .map(move |f| (model_dir, f))
            .chain(
                self.model_file
                    .iter()
                    .flat_map(move |_| self.model.terrain_hole_meshes().map(move |f| (sco_dir, f))),
            )
    }

    pub fn load(path: &Path) -> Result<SceneryObject, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        Ok(Self::parse(&f))
    }

    /// Inherit render and surface tags from a referenced model.cfg when the .sco wrapper
    /// did not author the corresponding tag. This mirrors OMSI's scenery-definition merge.
    pub fn inherit_model_tags(&mut self, model: &Model) {
        if !self.render_type_explicit {
            if let Some(value) = model.render_type.as_deref() {
                self.render_type = parse_render_type(value);
            }
        }
        if !self.surface_explicit {
            if let Some(surface) = model.surface {
                self.surface = surface;
                if surface {
                    self.fixed = true;
                }
            }
        }
    }

    pub fn parse(file: &CfgFile) -> SceneryObject {
        // Tram switches ship with an indented `[surface]`. The C++ handler trims
        // this tag and applies the same surface lift as to adjacent spline rails.
        // Normalize only this placement tag; indented mesh/animation commands must
        // retain their existing semantics, including disabled blocks.
        let normalized;
        let file = if file
            .lines
            .iter()
            .any(|line| line != "[surface]" && line.trim() == "[surface]")
        {
            normalized = CfgFile {
                path: file.path.clone(),
                lines: file
                    .lines
                    .iter()
                    .map(|line| {
                        if line.trim() == "[surface]" {
                            "[surface]".to_string()
                        } else {
                            line.clone()
                        }
                    })
                    .collect(),
            };
            &normalized
        } else {
            file
        };
        let mut o = SceneryObject {
            path: file.path.clone(),
            complexity: 0,
            model: Model {
                path: file.path.clone(),
                detail_factor: 1.0,
                tex_detail_factor: 1.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let base = file.dir().to_path_buf();
        let mut r = file.reader().disabled_blocks();
        // The `[traffic_light_time]` program the reader is inside, if any: the light keywords
        // after its line fill that program instead of the object's own one.
        let mut timed: Option<usize> = None;
        let tokens: Vec<&str> = ATTACH_TOKENS
            .iter()
            .chain(omsi_model::ANIM_TOKENS)
            .copied()
            .collect();
        while let Some(e) = r.next_entry(&tokens) {
            let k = match e {
                Entry::Keyword(k) => k,
                Entry::Token(t) if ATTACH_TOKENS.contains(&t) => {
                    let values = if t == "attach_trans" {
                        r.f32s::<3>().to_vec()
                    } else {
                        vec![r.f32()]
                    };
                    if let Some(a) = o.attachments.last_mut() {
                        a.ops.push((t.to_string(), values));
                    }
                    continue;
                }
                Entry::Token(t) => {
                    o.model.handle_token(t, &mut r);
                    continue;
                }
            };
            match k.as_str() {
                "friendlyname" => o.friendly_name = r.str().to_string(),
                "groups" => {
                    let n = r.count();
                    o.groups = (0..n).map(|_| r.str().to_string()).collect();
                }
                "onlyeditor" => o.only_editor = true,
                "tunnel" => {
                    // (both numbers are optional: the lines that follow are read only while
                    // they are numbers, so a bare `[tunnel]` leaves the next keyword alone)
                    let mut opt = |r: &mut omsi_cfg::CfgReader<'_>| {
                        let mut peek = r.clone();
                        let l = peek.line().trim();
                        if l.parse::<f32>().is_ok() {
                            Some(r.f32())
                        } else {
                            None
                        }
                    };
                    let length = opt(&mut r)
                        .filter(|v| *v > 0.0)
                        .unwrap_or(Tunnel::DEFAULT_LENGTH);
                    let half_width = opt(&mut r)
                        .filter(|v| *v > 0.0)
                        .unwrap_or(Tunnel::DEFAULT_HALF_WIDTH);
                    let height = opt(&mut r).filter(|v| *v > 0.0).unwrap_or(half_width);
                    o.tunnel = Some(Tunnel {
                        length,
                        half_width,
                        height,
                    });
                }
                "complexity" => o.complexity = r.i32(),
                "rendertype" => {
                    o.render_type = parse_render_type(r.word());
                    o.render_type_explicit = true;
                }
                "lightmapmapping" => o.light_map_mapping = true,
                "nomaplighting" => o.no_map_lighting = true,
                "nightmapmode" => o.night_map_mode = r.i32(),
                "fixed" => o.fixed = true,
                "absheight" => o.abs_height = true,
                // OMSI knows only this spelling: the 72 stock buildings written
                // `[collisionmesh]` (the Staaken checkpoints on the Heerstraße among them)
                // have no collision shape in OMSI and are driven through
                "collision_mesh" => o.collision_mesh = Some(r.str().to_string()),
                "crossing_heightdeformation" => {
                    o.crossing_height_deformation = Some(r.str().to_string())
                }
                "nocollision" => o.no_collision = true,
                // (and `[fixed]` with it, as Omsi.exe sets both at 0x7b6823)
                "surface" => {
                    // A bare tag means true. Peek so an immediately following
                    // keyword (e.g. `[mesh]`) is not consumed as its optional value.
                    o.surface = r.clone().word() != "0";
                    o.surface_explicit = true;
                    o.fixed = true;
                }
                "switch" => o.switch = Some(r.i32()),
                "switchdir" => {
                    let d = r.i32();
                    o.switch_dir.push(d);
                    if let Some(last) = o.path_switch_dir.last_mut() {
                        *last = Some(d);
                    }
                }
                "splinehelper" => {
                    let spline = r.str().to_string();
                    let v = r.f32s::<6>();
                    o.spline_helpers.push(SplineHelper {
                        spline,
                        x: v[0],
                        y: v[1],
                        z: v[2],
                        heading: v[3],
                        length: v[4],
                        radius: v[5],
                    });
                }
                "path" => {
                    let v = r.f32s::<12>();
                    o.paths.push(PathDef {
                        kind: v[8] as i32,
                        start: [v[0], v[1], v[2]],
                        end: [v[3], v[4], v[5]],
                        width: v[9],
                        direction: v[10] as i32,
                        params: v.to_vec(),
                    });
                    o.path_traffic_light.push(-1);
                    o.path_switch_dir.push(None);
                    o.path_blocks.push(Vec::new());
                    o.path_crossing_problem.push(false);
                }
                "path_2" => {
                    let v = r.f32s::<14>();
                    o.paths.push(PathDef {
                        kind: v[8] as i32,
                        start: [v[0], v[1], v[2]],
                        end: [v[3], v[4], v[5]],
                        width: v[9],
                        direction: v[10] as i32,
                        params: v.to_vec(),
                    });
                    o.path_traffic_light.push(-1);
                    o.path_switch_dir.push(None);
                    o.path_blocks.push(Vec::new());
                    o.path_crossing_problem.push(false);
                }
                "use_traffic_light" => {
                    let i = r.i32();
                    if let Some(last) = o.path_traffic_light.last_mut() {
                        *last = i;
                    }
                }
                "blockpath" => {
                    let a = r.i32();
                    let b = r.i32();
                    o.block_paths.push((a, b));
                    if let Some(last) = o.path_blocks.last_mut() {
                        last.push((a, b));
                    }
                }
                "crossingproblem" => {
                    o.crossing_problem = true;
                    if let Some(last) = o.path_crossing_problem.last_mut() {
                        *last = true;
                    }
                }
                "model" => o.model_file = Some(r.str().to_string()),
                "scriptshare" => o.script_share = true,
                "varnamelist" => o.scripts.varlists.extend(read_list(&mut r, &base)),
                "stringvarnamelist" => o.scripts.stringvarlists.extend(read_list(&mut r, &base)),
                "script" => o.scripts.scripts.extend(read_list(&mut r, &base)),
                "lua_script" => {
                    let p = omsi_cfg::resolve_path(&base, r.str().trim());
                    if !p.as_os_str().is_empty() {
                        o.scripts.lua.push(p);
                    }
                }
                "lua_range" => o.scripts.lua_range = r.f32().max(0.0),
                "lua_rate" => o.scripts.lua_rate = r.f32().max(0.0),
                "constfile" => o.scripts.constfiles.extend(read_list(&mut r, &base)),
                "sound" => o.sound = Some(r.str().to_string()),
                "sound_ai" => o.sound_ai = Some(r.str().to_string()),
                "paths" => o.paths_file = Some(r.str().to_string()),
                "passengercabin" => o.passenger_cabin = Some(r.str().to_string()),
                "busstop" => o.is_bus_stop = true,
                "entrypoint" => o.is_entry_point = true,
                "carpark_p" => o.is_car_park = true,
                "trafficlight" => o.is_traffic_light = true,
                "signal" => o.is_signal = true,
                "helparrow" => o.is_help_arrow = true,
                "openomsi_no_shadow" => o.no_sun_shadow = true,
                "depot" => o.is_depot = true,
                "petrolstation" => o.is_petrol_station = true,
                "tree" => {
                    let t = r.str().to_string();
                    let v = r.f32s::<4>();
                    o.tree = Some((t, v[0], v[1], v[2], v[3]));
                }
                "add_camera_reflexion" => o.reflexion_cameras.push(ReflexionCamera {
                    values: r.f32s::<7>().to_vec(),
                }),
                "add_camera_reflexion_2" => o.reflexion_cameras.push(ReflexionCamera {
                    values: r.f32s::<8>().to_vec(),
                }),
                "mass" => o.mass = Some(r.f32()),
                "momentofintertia" => o.moment_of_inertia = Some(r.f32s::<3>()),
                "cog" => o.cog = Some(r.f32s::<3>()),
                "boundingbox" => {
                    // (the sizes as magnitudes, as a vehicle's: a box given negative
                    // crossed the bounds of the walkers' clamp about it, #986)
                    let mut bb = r.f32s::<6>();
                    for x in &mut bb[..3] {
                        *x = x.abs();
                    }
                    o.bounding_box = Some(bb);
                }
                "crashmode_pole" => {
                    let a = r.f32();
                    let b = r.f32();
                    o.crash_mode_pole = Some((a, b));
                }
                "new_attachment" => o.attachments.push(Attachment::default()),
                "maplight" => {
                    let v = r.f32s::<7>();
                    o.map_lights.push(MapLight {
                        pos: [v[0], v[1], v[2]],
                        color: [v[3], v[4], v[5]],
                        radius: v[6],
                    });
                }
                // (openOMSI's own: a `[maplight]` that burns by day as well, in a tunnel's dark)
                "tunnellight" => {
                    let v = r.f32s::<7>();
                    o.tunnel_lights.push(MapLight {
                        pos: [v[0], v[1], v[2]],
                        color: [v[3], v[4], v[5]],
                        radius: v[6],
                    });
                }
                "rail_enh" => o.rail_enh.push(r.f32s::<8>()),
                "third_rail" => {
                    let rail = r.f32s::<6>();
                    if let Some(path) = o.paths.len().checked_sub(1) {
                        o.third_rail.push((path, rail));
                    }
                }
                "triggerbox_new" => {
                    let v = r.f32s::<6>();
                    o.trigger_boxes.push(TriggerBox {
                        size: [v[0], v[1], v[2]],
                        center: [v[3], v[4], v[5]],
                        reverb: None,
                    });
                }
                "triggerbox_setreverb" => {
                    let a = r.f32();
                    let b = r.f32();
                    if let Some(t) = o.trigger_boxes.last_mut() {
                        t.reverb = Some((a, b));
                    }
                }
                "joinable" => o.joinable = true,
                _ => {
                    if !traffic_light_keyword(&k, &mut r, &mut o, &mut timed)
                        && !o.model.handle_keyword(&k, &mut r)
                    {
                        o.unknown_keywords.push((k, r.block_line()));
                    }
                }
            }
        }
        o.model.tidy_visible();
        o
    }
    /// A path without [switchdir] that starts where a path with one ends takes that path's
    /// value, so the continuation of a branch is active whenever the branch is.
    pub fn inherit_switch_dirs(&self) -> Vec<Option<i32>> {
        let paths = &self.paths;
        let mut out = self.path_switch_dir.clone();
        for _ in 0..paths.len() {
            let mut changed = false;
            for i in 0..paths.len() {
                if out[i].is_some() {
                    continue;
                }
                for j in 0..paths.len() {
                    if i == j || out[j].is_none() {
                        continue;
                    }
                    let (e, h) = path_end(&paths[j]);
                    let close = (e[0] - paths[i].start[0]).hypot(e[1] - paths[i].start[1]) < 0.05
                        && (paths[i].start[2] - paths[j].start[2]).abs() < 0.05
                        && angle_gap(h, paths[i].end[0].to_radians()).abs() < 0.05;
                    if close {
                        out[i] = out[j];
                        changed = true;
                        break;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        out
    }
}

/// Shortest signed difference `a - b` between two headings in radians, in [-PI, PI).
fn angle_gap(a: f32, b: f32) -> f32 {
    (a - b + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn path_end(p: &PathDef) -> ([f32; 2], f32) {
    let th0 = p.end[0].to_radians();
    let (r, len) = (p.end[1], p.end[2]);
    if r == 0.0 {
        (
            [p.start[0] + len * th0.sin(), p.start[1] + len * th0.cos()],
            th0,
        )
    } else {
        let th1 = th0 + len / r;
        (
            [
                p.start[0] + r * (th0.cos() - th1.cos()),
                p.start[1] + r * (th1.sin() - th0.sin()),
            ],
            th1,
        )
    }
}

/// The `[new_attachment]` sub-commands (`attach_trans x y z`, `attach_rot_x a` …). The
/// original compares them with whole lines like keywords and applies them to the last
/// attachment wherever they stand after it: the stock `Timetable_Terminus_Pole_S.sco` lifts
/// its point to 2.68 m with an `attach_trans` after its `[complexity]` block (read as part of
/// the `[new_attachment]` block only, the timetable hung at the foot of the pole).
pub const ATTACH_TOKENS: &[&str] = &[
    "attach_trans",
    "attach_rot_x",
    "attach_rot_y",
    "attach_rot_z",
];

/// The `if_request` line of a `[traffic_light_stop]` / `[traffic_light_jump]` as 1.0 or
/// 0.0. Omsi.exe compares the raw line with "0" (0x7b8485, 0x7b85d7): anything else - `1`,
/// `-1`, `0.0`, a word - sets the flag.
fn request_flag(line: &str) -> f32 {
    if line == "0" { 0.0 } else { 1.0 }
}

/// The traffic-light keywords that fill either the crossing's own program or, after a
/// `[traffic_light_time]` line, that time window's program. Returns whether `k` was one of
/// them; an unknown keyword leaves the reader untouched for the model parser.
fn traffic_light_keyword(
    k: &str,
    r: &mut omsi_cfg::CfgReader<'_>,
    o: &mut SceneryObject,
    timed: &mut Option<usize>,
) -> bool {
    match k {
        "traffic_lights_group" => {
            let g = r.f32();
            match *timed {
                Some(i) => o.traffic_light_times[i].group = Some(g),
                None => o.traffic_lights_group = Some(g),
            }
        }
        "traffic_light_time" => {
            // Both times on their own line (`730 900`), or one per line as the rest
            // of the format writes its numbers.
            let line = r.word();
            let mut v: Vec<f32> = line
                .split_whitespace()
                .map(|t| t.replace(',', ".").parse::<f32>().unwrap_or(0.0))
                .collect();
            if v.len() < 2 {
                v.push(r.f32());
            }
            o.traffic_light_times.push(TrafficLightTime {
                from: hhmm_seconds(v[0]),
                to: hhmm_seconds(v[1]),
                ..Default::default()
            });
            *timed = Some(o.traffic_light_times.len() - 1);
        }
        "traffic_light" => {
            let l = TrafficLight {
                name: r.str().to_string(),
                phases: Vec::new(),
                askers: LightAskers::default(),
                approach_dist: None,
            };
            match *timed {
                Some(i) => o.traffic_light_times[i].lights.push(l),
                None => o.traffic_lights.push(l),
            }
        }
        "phase" => {
            let state = r.i32();
            let duration = r.f32();
            let light = match *timed {
                Some(i) => o.traffic_light_times[i].lights.last_mut(),
                None => o.traffic_lights.last_mut(),
            };
            if let Some(t) = light {
                t.phases.push(TrafficLightPhase { state, duration });
            }
        }
        "approachdist" => {
            // belongs to the light before it (a request button or a detector loop)
            let d = r.f32();
            o.approach_dist = Some(d);
            let light = match *timed {
                Some(i) => o.traffic_light_times[i].lights.last_mut(),
                None => o.traffic_lights.last_mut(),
            };
            if let Some(t) = light {
                t.approach_dist = Some(d);
            }
        }
        "approachdist_for" | "approach_min_delay" => {
            let line = r.word().trim().to_ascii_lowercase();
            let light = match *timed {
                Some(i) => o.traffic_light_times[i].lights.last_mut(),
                None => o.traffic_lights.last_mut(),
            };
            let Some(t) = light else { return true };
            if k == "approach_min_delay" {
                t.askers.min_delay = line.replace(',', ".").parse().ok();
                return true;
            }
            t.askers.who = match line.as_str() {
                "bus" => AskerKind::Bus,
                "scheduled" => AskerKind::Scheduled,
                "player" => AskerKind::Player,
                _ => AskerKind::Any,
            };
        }
        "traffic_light_stop" => {
            let v = light_point(r);
            match *timed {
                Some(i) => o.traffic_light_times[i].stop.push(v),
                None => o.traffic_light_stop.push(v),
            }
        }
        "traffic_light_jump" => {
            let [light, time, if_request] = light_point(r);
            let v = [light, time, if_request, r.f32()];
            match *timed {
                Some(i) => o.traffic_light_times[i].jump.push(v),
                None => o.traffic_light_jump.push(v),
            }
        }
        _ => return false,
    }
    true
}

/// The light, the time and the `if_request` flag a `[traffic_light_stop]` or
/// `[traffic_light_jump]` starts with.
fn light_point(r: &mut omsi_cfg::CfgReader<'_>) -> [f32; 3] {
    let light = r.f32();
    let time = r.f32();
    [light, time, request_flag(r.line())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_stop_asks_for_a_request_unless_its_line_is_exactly_0() {
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[traffic_light_stop]\n0\n12\n-1\n[traffic_light_stop]\n1\n20\n0\n\
             [traffic_light_jump]\n0\n30\n0.0\n5\n[traffic_light_jump]\n1\n40\n0\n7\n",
        ));
        assert_eq!(o.traffic_light_stop, [[0.0, 12.0, 1.0], [1.0, 20.0, 0.0]]);
        assert_eq!(
            o.traffic_light_jump,
            [[0.0, 30.0, 1.0, 5.0], [1.0, 40.0, 0.0, 7.0]]
        );
    }

    #[test]
    fn a_light_says_who_may_ask_it() {
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[traffic_light]\na\n[phase]\n6\n10\n[approachdist]\n80\n[approachdist_for]\nBus\n\
             [approach_min_delay]\n60\n[traffic_light]\nb\n[phase]\n0\n10\n\
             [traffic_light_time]\n730 900\n[traffic_light]\na\n[approachdist_for]\nscheduled\n",
        ));
        let bus = LightAskers {
            who: AskerKind::Bus,
            min_delay: Some(60.0),
        };
        assert_eq!(o.traffic_lights[0].askers, bus);
        assert_eq!(o.traffic_lights[0].approach_dist, Some(80.0));
        assert_eq!(o.traffic_lights[1].askers, LightAskers::default());
        let timed = &o.traffic_light_times[0].lights[0];
        assert_eq!(timed.askers.who, AskerKind::Scheduled);
    }

    #[test]
    fn lua_scripts_of_an_object_are_read_with_range_and_rate() {
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/gate.sco",
            "[mesh]\narm.o3d\n[lua_script]\ngate.lua\n[lua_range]\n120\n[lua_rate]\n20\n",
        ));
        assert_eq!(o.scripts.lua.len(), 1);
        assert!(o.scripts.lua[0].ends_with("gate.lua"));
        assert_eq!((o.scripts.lua_range, o.scripts.lua_rate), (120.0, 20.0));
        let plain = SceneryObject::parse(&CfgFile::from_str("objects/x.sco", "[mesh]\na.o3d\n"));
        assert!(plain.scripts.lua.is_empty() && plain.scripts.lua_range == 0.0);
    }

    #[test]
    fn a_count_larger_than_the_file_reads_only_what_is_there() {
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[groups]\n1000000000000\nA\nB\n",
        ));
        assert_eq!(o.groups, ["A", "B"]);
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[groups]\n2\nA\nB\n[onlyeditor]\n",
        ));
        assert_eq!(o.groups, ["A", "B"]);
        assert!(o.only_editor);
    }

    #[test]
    fn several_plain_visible_blocks_keep_the_last_as_omsi_does() {
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[mesh]\na.o3d\n[visible]\nExclamation\n1\n[visible]\nTrafficLightApproach\n1\n",
        ));
        let m = &o.model.meshes[0];
        let var = |e: f32, t: f32| move |n: &str| Some(if n == "Exclamation" { e } else { t });
        assert_eq!(m.visible_by(var(0.0, 1.0)), Some(true));
        assert_eq!(m.visible_by(var(1.0, 0.0)), Some(false));
    }

    #[test]
    fn terrain_hole_sources_keep_inline_and_referenced_declarations() {
        let inline = SceneryObject::parse(&CfgFile::from_str(
            "objects/cutting.sco",
            "[terrainhole]\ncut.o3d\n[mesh]\nvisible.o3d\n[terrainhole]\nend.o3d\n",
        ));
        assert_eq!(
            inline
                .terrain_hole_sources(&inline.model)
                .collect::<Vec<_>>(),
            [
                (Path::new("objects"), "cut.o3d"),
                (Path::new("objects"), "end.o3d"),
            ]
        );
        let wrapper = SceneryObject::parse(&CfgFile::from_str(
            "objects/cutting.sco",
            "[terrainhole]\ncut.o3d\n[model]\nmodel/model.cfg\n",
        ));
        let model = Model::parse(&CfgFile::from_str(
            "objects/model/model.cfg",
            "[terrainhole]\nend.o3d\n[mesh]\nvisible.o3d\n",
        ));
        assert_eq!(
            wrapper.terrain_hole_sources(&model).collect::<Vec<_>>(),
            [
                (Path::new("objects/model"), "end.o3d"),
                (Path::new("objects"), "cut.o3d"),
            ]
        );
    }

    /// The stock timetable pole: the `attach_trans` after `[complexity]` belongs to the
    /// attachment; an indented or differently spelled one does not.
    #[test]
    fn attachment_sub_commands() {
        let text = "[new_attachment]\n\n\nComplexity:\n0 - very important object\n\n[complexity]\n2\n\nattach_trans\n0.042\n0\n2.68\n\n[mesh]\npole.o3d\n\n[new_attachment]\n\tattach_rot_z\n\t90\nAttach_rot_x\n45\nattach_rot_x\n-10\n";
        let o = SceneryObject::parse(&CfgFile::from_str("Timetable_Terminus_Pole_S.sco", text));
        assert_eq!(o.complexity, 2);
        assert_eq!(o.model.meshes.len(), 1);
        assert_eq!(o.attachments.len(), 2);
        assert_eq!(
            o.attachments[0].ops,
            vec![("attach_trans".to_string(), vec![0.042, 0.0, 2.68])]
        );
        assert_eq!(
            o.attachments[1].ops,
            vec![("attach_rot_x".to_string(), vec![-10.0])]
        );
    }

    #[test]
    fn animations_and_disabled_blocks_in_a_scenery_object() {
        let text = "[mesh]\nbarrier.o3d\n[newanim]\norigin_rot_y\n90\n[mouseevent]\nopen\nanim_rot\nbarrier\n85\n-<DISABLED>-\n[mesh]\nold.o3d\n-<ENABLED>-\n[fixed]\n";
        let o = SceneryObject::parse(&CfgFile::from_str("barrier.sco", text));
        assert_eq!(o.model.meshes.len(), 1);
        let a = &o.model.meshes[0].animations[0];
        assert_eq!(a.origins, vec![omsi_model::AnimOrigin::RotY(90.0)]);
        assert_eq!((a.variable.as_str(), a.factor), ("barrier", 85.0));
        assert!(o.fixed);
    }

    #[test]
    fn render_type_names_and_numeric_queues_match_omsi() {
        for (value, expected) in [
            ("presurface", RenderType::PreSurface),
            ("surface", RenderType::Surface),
            ("on_surface", RenderType::OnSurface),
            ("1", RenderType::BeforeNormal),
            ("3", RenderType::AfterNormal),
            ("4", RenderType::AfterVehicles),
            ("0", RenderType::Normal),
        ] {
            let text = format!("[rendertype]\n{value}\n");
            assert_eq!(
                SceneryObject::parse(&CfgFile::from_str("phase.sco", &text)).render_type,
                expected
            );
        }
    }

    #[test]
    fn referenced_model_cfg_render_tags_are_inherited_unless_the_sco_overrides_them() {
        let model = Model::parse(&CfgFile::from_str(
            "model.cfg",
            "[rendertype]\nsurface\n[surface]\n1\n",
        ));
        let mut inherited = SceneryObject::parse(&CfgFile::from_str("junction.sco", ""));
        inherited.inherit_model_tags(&model);
        assert_eq!(inherited.render_type, RenderType::Surface);
        assert!(inherited.surface);
        assert!(inherited.fixed);

        let mut explicit = SceneryObject::parse(&CfgFile::from_str(
            "junction.sco",
            "[rendertype]\n0\n[surface]\n0\n",
        ));
        explicit.inherit_model_tags(&model);
        assert_eq!(explicit.render_type, RenderType::Normal);
        assert!(!explicit.surface);
    }

    #[test]
    fn an_object_with_a_path_keeps_the_height_the_map_gives_it() {
        let path = "[path]\n0\n0\n0\n0\n0\n10\n0\n0\n0\n3.5\n0\n0\n";
        let road = SceneryObject::parse(&CfgFile::from_str(
            "road.sco",
            &format!("[mesh]\nroad.o3d\n{path}"),
        ));
        assert!(!road.abs_height && road.spline_helpers.is_empty());
        assert!(
            road.absolute_height(),
            "a road piece without [splinehelper]"
        );
        let house = SceneryObject::parse(&CfgFile::from_str("house.sco", "[mesh]\nhouse.o3d\n"));
        assert!(!house.absolute_height());
        let lifted = SceneryObject::parse(&CfgFile::from_str(
            "bridge.sco",
            "[absheight]\n[mesh]\nb.o3d\n",
        ));
        assert!(lifted.absolute_height());
    }

    #[test]
    fn indented_switch_surface_tag_preserves_the_surface_lift() {
        let text = "[rendertype]\nsurface\n[absheight]\n\n\t[surface]\n[mesh]\nWeiche_L_Asphalt.o3d\n\t[mesh]\nignored.o3d\n";
        let o = SceneryObject::parse(&CfgFile::from_str("switch.sco", text));
        assert!(o.surface && o.surface_explicit && o.fixed && o.abs_height);
        assert_eq!(o.render_type, RenderType::Surface);
        assert_eq!(o.model.meshes.len(), 1);
        assert_eq!(o.model.meshes[0].file, "Weiche_L_Asphalt.o3d");

        let o = SceneryObject::parse(&CfgFile::from_str(
            "switch.sco",
            " \t[surface] \t\n0\n[mesh]\nswitch.o3d\n",
        ));
        assert!(o.surface_explicit);
        assert!(!o.surface);
        assert_eq!(o.model.meshes.len(), 1);

        let o = SceneryObject::parse(&CfgFile::from_str(
            "switch.sco",
            "-<DISABLED>-\n\t[surface]\n1\n-<ENABLED>-\n[mesh]\nswitch.o3d\n",
        ));
        assert!(!o.surface_explicit && !o.surface);
        assert_eq!(o.model.meshes.len(), 1);
    }

    #[test]
    fn a_continuation_across_the_north_heading_inherits_the_switch_dir() {
        let o = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[path]\n0\n0\n0.449\n359\n0\n10\n0\n0\n2\n2.5\n2\n0\n[switchdir]\n1\n\
             [path]\n-0.1745\n9.9985\n0.449\n1\n0\n5\n0\n0\n2\n2.5\n2\n0\n",
        ));
        assert_eq!(o.path_switch_dir, [Some(1), None]);
        assert_eq!(o.inherit_switch_dirs(), [Some(1), Some(1)]);

        // control: the same joint with a 20° kink is no continuation
        let kinked = SceneryObject::parse(&CfgFile::from_str(
            "objects/x.sco",
            "[path]\n0\n0\n0.449\n359\n0\n10\n0\n0\n2\n2.5\n2\n0\n[switchdir]\n1\n\
             [path]\n-0.1745\n9.9985\n0.449\n20\n0\n5\n0\n0\n2\n2.5\n2\n0\n",
        ));
        assert_eq!(kinked.inherit_switch_dirs(), [Some(1), None]);
    }
}
