//! `.bus` / `.ovh` road vehicle definitions (unit `mc_roadvehicle`) and `.zug` train lists.

use omsi_cfg::CfgFile;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VehicleKind {
    /// `.bus`
    #[default]
    Bus,
    /// `.ovh` `[type]` 0 = car/other road vehicle, 1 = ?, 2 = rail, 3 = aircraft/helicopter…
    Other(i32),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Camera {
    pub pos: [f32; 3],
    pub dist: f32,
    pub fov: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// `[add_camera_reflexion_2]` extra parameter.
    pub extra: Option<f32>,
    /// `[add_camera_reflexion_static]` (openOMSI): a camera for a screen (CCTV), not a mirror
    /// - it looks where its yaw and pitch point, whoever looks at its picture.
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axle {
    pub long: f32,
    pub max_width: f32,
    pub min_width: f32,
    pub wheel_diameter: f32,
    pub spring: f32,
    pub max_force: f32,
    pub damper: f32,
    pub driven: bool,
    pub inertia_inv: f32,
}

impl Default for Axle {
    fn default() -> Self {
        Self {
            long: 0.0,
            max_width: 2.0,
            min_width: 1.5,
            wheel_diameter: 1.0,
            spring: 0.0,
            max_force: 0.0,
            damper: 0.0,
            driven: false,
            inertia_inv: 0.0,
        }
    }
}

/// How an axle's strut works (an openOMSI extension; OMSI 2 knows one kind, the coil spring with
/// a damper, which is what an axle without a `[suspension]` block gets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SuspensionKind {
    /// A steel coil spring and a hydraulic damper (OMSI 2's strut).
    #[default]
    Coil,
    /// Leaf springs: the spring stiffens as it is loaded and the leaves rub on each other, which
    /// adds dry friction to the damping.
    Leaf,
    /// Air bellows with a levelling valve: the ride height is held whatever the load, the bellows
    /// stiffen as they are compressed.
    Air,
    /// A coil spring that stiffens as it is compressed.
    Progressive,
}

impl SuspensionKind {
    pub fn from_name(s: &str) -> Option<SuspensionKind> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "coil" | "spring" | "steel" => SuspensionKind::Coil,
            "leaf" | "leaf_spring" | "ressort" => SuspensionKind::Leaf,
            "air" | "airbag" | "bellows" | "pneumatic" => SuspensionKind::Air,
            "progressive" => SuspensionKind::Progressive,
            _ => return None,
        })
    }
}

/// `[suspension]`: the strut of one axle (or of all, without `axle`).
///
/// ```text
/// [suspension]
/// axle 1               // index in the order of the [newachse] blocks; left out: every axle
/// type leaf            // coil | leaf | air | progressive
/// friction 2500        // N, dry friction of the leaves (leaf)
/// progression 0.8      // how much stiffer at 10 cm of compression (leaf, progressive, air)
/// level_time 4         // s, the levelling valve's time constant (air)
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Suspension {
    pub axle: Option<usize>,
    pub kind: SuspensionKind,
    pub friction: f32,
    pub progression: f32,
    pub level_time: f32,
}

impl Suspension {
    /// Reads the `key value` lines of the block.
    pub fn parse(lines: &[&str]) -> Suspension {
        let mut s = Suspension {
            axle: None,
            kind: SuspensionKind::Coil,
            friction: 0.0,
            progression: 0.0,
            level_time: 4.0,
        };
        let mut explicit_progression = false;
        for l in lines {
            let l = l.split("//").next().unwrap_or("").trim();
            let Some((k, v)) = l.split_once(char::is_whitespace) else {
                continue;
            };
            let (k, v) = (k.to_ascii_lowercase(), v.trim());
            let num = || {
                v.split_whitespace()
                    .next()
                    .and_then(|w| w.replace(',', ".").parse::<f32>().ok())
            };
            match k.as_str() {
                "axle" => s.axle = v.parse().ok(),
                "type" | "kind" => s.kind = SuspensionKind::from_name(v).unwrap_or_default(),
                "friction" => s.friction = num().unwrap_or(0.0).max(0.0),
                "progression" => {
                    s.progression = num().unwrap_or(0.0).max(0.0);
                    explicit_progression = true;
                }
                "level_time" => s.level_time = num().unwrap_or(4.0).clamp(0.2, 120.0),
                _ => {}
            }
        }
        // (typical values when the block gives none)
        if !explicit_progression {
            s.progression = match s.kind {
                SuspensionKind::Leaf => 0.8,
                SuspensionKind::Air => 0.35,
                SuspensionKind::Progressive => 0.5,
                SuspensionKind::Coil => 0.0,
            };
        }
        if s.kind == SuspensionKind::Leaf && s.friction == 0.0 {
            s.friction = 1500.0;
        }
        s
    }

    /// The strut of axle `index` among `list`: the last block that names it, else the last that
    /// names none.
    pub fn for_axle(list: &[Suspension], index: usize) -> Option<Suspension> {
        list.iter()
            .rev()
            .find(|s| s.axle == Some(index))
            .or_else(|| list.iter().rev().find(|s| s.axle.is_none()))
            .copied()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Attachment {
    pub ops: Vec<(String, Vec<f32>)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScriptSet {
    pub varlists: Vec<PathBuf>,
    pub stringvarlists: Vec<PathBuf>,
    pub scripts: Vec<PathBuf>,
    pub constfiles: Vec<PathBuf>,
}

/// A device (a ticket printer, a validator) fitted into a vehicle when it was read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FittedDevice {
    pub def: Vehicle,
    /// Its place in the list the player fitted.
    pub number: usize,
    /// Where its `[texttexture]`s and `[scripttexture]`s begin among the vehicle's.
    pub first_text_texture: usize,
    pub first_script_texture: usize,
    /// The same device is fitted before it: the two share one set of scripts and displays.
    pub again: bool,
    /// The vehicle's parts taken out for it, by their files.
    pub hidden: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Coupling {
    pub pos: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ControlCable {
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vehicle {
    pub path: PathBuf,
    /// Not in the file: see [`FittedDevice`].
    pub devices: Vec<FittedDevice>,
    /// `[device_kind]` of a `.device` file: `printer`, `validator`, `computer` or `display`.
    pub device_kind: String,
    pub kind: VehicleKind,
    pub manufacturer: String,
    pub type_name: String,
    pub default_paint: String,
    /// The file has a `[friendlyname]`: OMSI offers exactly these in its vehicle list.
    /// Rear sections of articulated buses, trailers and most AI-only variants have none.
    pub has_friendly_name: bool,
    pub friendly_name_inv: Vec<String>,
    pub description: String,
    pub ai_veh_type: i32,
    /// `[accessible]` (openOMSI; OMSI 2 skips it): the mod declares this vehicle
    /// wheelchair-accessible (`1`) or not (`0`) - step-free or with its own ramp/lift,
    /// a door and a standing place a wheelchair can use. `None`: the file does not say,
    /// and the vehicle counts as not accessible (see
    /// `omsi_sim::people::cabin::ACCESSIBLE_WHEN_UNDECLARED`).
    pub accessible: Option<bool>,
    /// `[accessible_ramp]` (openOMSI): how a wheelchair gets in where `[accessible]` is
    /// `1` - 0 step-free (level boarding, the default), 1 a ramp the mod deploys, 2 a
    /// lift. With 1 or 2 the passenger waits for the script to report `PAX_Ramp_Ready`.
    pub accessible_ramp: Option<i32>,
    /// `[accessible_platform]` (openOMSI): the `[mesh_ident]` of the lift platform mesh
    /// a wheelchair user stands on while it moves (only with `[accessible_ramp]` 2).
    pub accessible_platform: Option<String>,
    /// `[accessible_ramp_trigger]` (openOMSI): the trigger fired when a wheelchair user
    /// asks for the ramp or lift; `ramplift_wunsch` where the file names none.
    pub accessible_ramp_trigger: Option<String>,
    pub number_file: Option<String>,
    /// `[registration_automatic]`: prefix and postfix around the fleet number.
    pub registration_automatic: Option<(String, String)>,
    /// `[registration_list]`: the file of plates (line by line beside the `[number]` list),
    /// then the prefix and postfix for a number the file has no plate for.
    pub registration_list: Option<(String, String, String)>,
    pub registration_free: bool,
    /// The plate mode the last of those keywords set (TRoadVehicle +0x28d): 0 none, 1 free,
    /// 2 list, 3 automatic; and the prefix and postfix the list and automatic modes share
    /// (+0x2a4, +0x2a8: the later keyword's).
    pub registration_mode: u8,
    pub registration_affix: (String, String),
    pub km_counter_init: Option<(i32, f32)>,
    pub sound: Option<String>,
    pub sound_ai: Option<String>,
    pub model: Option<String>,
    pub paths: Option<String>,
    pub passenger_cabin: Option<String>,
    pub scripts: ScriptSet,
    pub script_share: bool,
    pub cameras_driver: Vec<Camera>,
    pub cameras_pax: Vec<Camera>,
    pub cameras_reflexion: Vec<Camera>,
    pub view_schedule: Option<usize>,
    pub view_ticketselling: Option<usize>,
    pub camera_std: usize,
    pub camera_outside_center: [f32; 3],
    pub mass: f32,
    pub moment_of_inertia: [f32; 3],
    pub bounding_box: Option<[f32; 6]>,
    /// How far the model's body reaches, `[left, right, rear, front]` (m), once it is loaded.
    pub body_reach: Option<[f32; 4]>,
    /// The road dirt of the enhanced picture (openOMSI, #1386; OMSI 2 skips the keywords):
    /// `[procedural_dirt_off]` - this vehicle gathers none and keeps its own dirt textures
    /// whatever the setting; `[procedural_dirt_rate] <factor>` - how fast it gathers it
    /// (1 as any vehicle, 0 never); `[procedural_dirt_box]` - the box the dirt is laid out on,
    /// as `[boundingbox]` (sizes, then the middle), where that one does not fit the body.
    pub procedural_dirt_off: bool,
    pub procedural_dirt_rate: Option<f32>,
    pub procedural_dirt_box: Option<[f32; 6]>,
    /// The `[damage_*]` keywords of the realistic damage (openOMSI; OMSI 2 skips them), see
    /// `damage_spec`.
    pub damage: crate::damage_spec::DamageSpec,
    /// `[cog]`: centre of gravity (x right, y forward, z up) of the physics object.
    pub cog: Option<[f32; 3]>,
    /// `[schwerpunkt]`: height of the centre of gravity.
    pub cog_height: f32,
    pub rolling_resistance: f32,
    pub rot_pnt_long: f32,
    pub inv_min_turn_radius: f32,
    pub ai_delta_height: f32,
    pub axles: Vec<Axle>,
    /// `[suspension]` blocks (openOMSI): the kind of strut per axle.
    pub suspensions: Vec<Suspension>,
    /// `[rail_traction]`, `[rail_brake]` and `[rail_coupler]` (openOMSI): the traction curve, the
    /// brake system and the couplers of a rail vehicle (see `rail_spec`).
    pub rail_traction: Option<crate::rail_spec::RailTraction>,
    pub rail_brake: Option<crate::rail_spec::RailBrake>,
    pub rail_coupler: Option<crate::rail_spec::RailCoupler>,
    /// `[rail_power]`: where the vehicle gets its current (`Auto`: from its shape).
    pub rail_power: crate::rail_spec::PowerKind,
    /// `[vehicle_script]` (openOMSI): Lua (`.lua`) or compiled (`.oop`) scripts that belong to the
    /// vehicle and run while it is the player's, with the plugin API (see `omsi_plugin`).
    pub script_files: Vec<PathBuf>,
    pub attachments: Vec<Attachment>,
    pub coupling_front: Option<Coupling>,
    pub coupling_back: Option<Coupling>,
    pub couple_front: Option<(String, bool)>,
    pub couple_back: Option<(String, bool)>,
    pub couple_front_open_for_sound: bool,
    pub coupling_front_character: Option<[f32; 4]>,
    pub control_cable_front: Vec<ControlCable>,
    pub control_cable_back: Vec<ControlCable>,
    pub rowdy_factor: Option<(f32, f32)>,
    pub boogies: Option<f32>,
    /// `[rail_class]` (an openOMSI extension): `tram`, `metro` or `train`, when the file's
    /// shape does not tell.
    pub rail_class: Option<String>,
    /// The modes the file declares with `[bus_transport]`, `[tram_transport]`,
    /// `[railway_transport]`, `[metro_transport]` and `[trolleybus_transport]` (openOMSI
    /// keywords); empty when it declares none (`omsi_sim::transport::modes_of` then works
    /// the mode out from the file's shape).
    pub transport: omsi_cfg::transport::ModeSet,
    /// `[pantograph_var]` / `[pantograph_trigger]` (openOMSI keywords): the script variable that
    /// says the pantograph is raised (1) or down (0), and the mouse-event trigger that toggles it.
    /// Without them a rail vehicle's pantograph is found by its mesh (see the game's
    /// `detect_pantograph`).
    pub pantograph_var: Option<String>,
    pub pantograph_trigger: Option<String>,
    /// The game found `pantograph_var` from the model; the file did not declare it.
    pub pantograph_detected: bool,
    pub sinus: Option<[f32; 4]>,
    pub rail_body_osc: Option<[f32; 7]>,
    pub contact_shoes: Vec<[f32; 6]>,
    /// openOMSI's trolleybus gear: `[trolley_pole]`, `[trolley_rheostat]`, `[trolley_async]`
    /// and the like (see `omsi_trolley::TrolleyDef`).
    pub trolley: omsi_trolley::TrolleyDef,
    pub ai_brake_performance: Option<[f32; 5]>,
    pub fixed: bool,
    pub unknown_keywords: Vec<(String, usize)>,
}

fn read_list(r: &mut omsi_cfg::CfgReader, base: &Path) -> Vec<PathBuf> {
    let n = r.count();
    (0..n)
        .map(|_| r.str().to_string())
        .filter(|s| !s.trim().is_empty())
        .map(|s| omsi_cfg::resolve_path(base, &s))
        .collect()
}

fn read_camera(r: &mut omsi_cfg::CfgReader, extra: bool) -> Camera {
    let pos = r.f32s::<3>();
    let dist = r.f32();
    let fov = r.f32();
    let yaw = r.f32();
    let pitch = r.f32();
    let extra = if extra { Some(r.f32()) } else { None };
    Camera {
        pos,
        dist,
        fov,
        yaw,
        pitch,
        extra,
        fixed: false,
    }
}

pub fn parse_attachment(r: &mut omsi_cfg::CfgReader) -> Attachment {
    let mut a = Attachment::default();
    loop {
        let save = r.pos();
        let l = r.str();
        let w = l.trim().to_ascii_lowercase();
        match w.as_str() {
            "attach_trans" => a.ops.push((w, r.f32s::<3>().to_vec())),
            "attach_rot_x" | "attach_rot_y" | "attach_rot_z" => a.ops.push((w, vec![r.f32()])),
            _ => {
                if r.keyword(l).is_some() || r.at_end() {
                    r.seek(save);
                    break;
                }
            }
        }
    }
    a
}

fn parse_axle(r: &mut omsi_cfg::CfgReader) -> Axle {
    let mut a = Axle::default();
    // Old files (the stock AI cars, the Manta) list the values without their keywords, one
    // per line: long, max width, min width, wheel diameter, spring, max force, damper,
    // driven, inertia. Read that way, the Golf's wheels are 0.503 m, not the default 1 m
    // that made every AI car's wheels turn at half their speed.
    let first = r
        .lines()
        .get(r.pos())
        .map(|l| l.trim().to_string())
        .unwrap_or_default();
    if r.keyword(&first).is_none() && first.parse::<f32>().is_ok() {
        let mut vals = Vec::new();
        while vals.len() < 9 && !r.at_end() {
            let save = r.pos();
            match r.word().parse::<f32>() {
                Ok(v) => vals.push(v),
                Err(_) => {
                    r.seek(save);
                    break;
                }
            }
        }
        let slots: [&mut f32; 7] = [
            &mut a.long,
            &mut a.max_width,
            &mut a.min_width,
            &mut a.wheel_diameter,
            &mut a.spring,
            &mut a.max_force,
            &mut a.damper,
        ];
        for (slot, v) in slots.into_iter().zip(vals.iter()) {
            *slot = *v;
        }
        if let Some(d) = vals.get(7) {
            a.driven = *d != 0.0;
        }
        if let Some(i) = vals.get(8) {
            a.inertia_inv = *i;
        }
        return a;
    }
    loop {
        let save = r.pos();
        let l = r.str();
        let w = l.trim().to_ascii_lowercase();
        match w.as_str() {
            "achse_long" => a.long = r.f32(),
            "achse_maxwidth" => a.max_width = r.f32(),
            "achse_minwidth" => a.min_width = r.f32(),
            "achse_raddurchmesser" => a.wheel_diameter = r.f32(),
            "achse_feder" => a.spring = r.f32(),
            "achse_maxforce" => a.max_force = r.f32(),
            "achse_daempfer" => a.damper = r.f32(),
            "achse_antrieb" => {
                let w = r.word();
                a.driven = w
                    .parse::<f32>()
                    .map(|x| x != 0.0)
                    .unwrap_or(w.eq_ignore_ascii_case("true"));
            }
            "achse_inertia_inv" => a.inertia_inv = r.f32(),
            _ => {
                if r.keyword(l).is_some() || r.at_end() {
                    r.seek(save);
                    break;
                }
                // comment line between the parameters: skip
            }
        }
    }
    a
}

/// A `[boundingbox]` cut down to what reaches `[left, right, rear, front]`, never made bigger.
pub fn cut_box(mut bb: [f32; 6], [left, right, rear, front]: [f32; 4]) -> [f32; 6] {
    for (size, middle, lo, hi) in [(0, 3, left, right), (1, 4, rear, front)] {
        let half = bb[size] * 0.5;
        let (lo, hi) = (lo.max(bb[middle] - half), hi.min(bb[middle] + half));
        if hi > lo {
            (bb[size], bb[middle]) = (hi - lo, (hi + lo) * 0.5);
        }
    }
    bb
}

impl Vehicle {
    pub fn load(path: &Path) -> Result<Vehicle, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        Ok(Self::parse(&f))
    }

    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }

    /// The `[boundingbox]` other vehicles and walls are met with: cut down to the body where it
    /// stands out of it, never made bigger. (Rail vehicles keep theirs: platforms count on it.)
    pub fn crash_box(&self) -> Option<[f32; 6]> {
        let bb = self.bounding_box?;
        let reach = self.body_reach.filter(|_| !self.is_rail());
        Some(reach.map_or(bb, |reach| cut_box(bb, reach)))
    }

    /// Whether the vehicle is offered for driving. OMSI 2 lists the `.bus`/`.ovh` files
    /// that carry a `[friendlyname]` (every stock bus does; the GN92's rear section, most
    /// `_KI` AI variants and the AI cars do not), so a rear section never shows up as a
    /// bus of its own.
    pub fn is_selectable(&self) -> bool {
        self.has_friendly_name
    }

    /// The file of the vehicle coupled behind this one (`[couple_back]`), wherever it lives.
    pub fn couple_back_path(&self) -> Option<PathBuf> {
        self.couple_back
            .as_ref()
            .map(|(f, _)| omsi_cfg::resolve_path(self.dir(), f))
    }

    /// A part that is only ever coupled behind another vehicle: the rear section of an
    /// articulated bus (it has a front coupling and no name of its own).
    pub fn is_rear_section(&self) -> bool {
        self.coupling_front.is_some() && !self.has_friendly_name
    }

    /// The vehicle's mass in kg: `[mass]` is tonnes, whatever its size (Omsi.exe reads it as
    /// it stands, 0x7b4214, and works with it times 1000 throughout its physics, 0x7e2574 -
    /// the BR 132's 122 is a locomotive of 122 t).
    pub fn mass_kg(&self) -> f32 {
        self.mass * 1000.0
    }

    /// A rail vehicle: a car of a `.zug` runs on rails, which Omsi.exe stands end to end by
    /// their model bodies (its cars' declared coupling points need not be at the cars' ends).
    /// A road vehicle, a trailer or an articulated-bus rear section keeps its declared
    /// `[coupling_front]` / `[coupling_back]`.
    ///
    /// Rails are what the file says they are: a `[boogies]`, a `[contact_shoe]` or a
    /// `[rail_body_osc]` (`rail_drive::is_rail` reads the same three; a rail car has all of
    /// a bogie, and Omsi.exe's `[type] 2` marks the same vehicles).
    pub fn is_rail(&self) -> bool {
        matches!(self.kind, VehicleKind::Other(2))
            || self.boogies.is_some()
            || !self.contact_shoes.is_empty()
            || self.rail_body_osc.is_some()
    }

    /// The kind of rail vehicle this is, `None` for a road vehicle: a `[rail_class]` the file
    /// gives outright; else a `[contact_shoe]` (a third rail) is a metro; a car over 45 t, or a
    /// locomotive (four driven axles over 60 t), a railway train; the rest, light cars on
    /// bogies however long, trams. (A modern tram of 40 m is lighter than a 20 m coach.)
    pub fn rail_mode(&self) -> Option<omsi_cfg::transport::TransportMode> {
        use omsi_cfg::transport::TransportMode;
        if !self.is_rail() {
            return None;
        }
        if let Some(m) = self
            .rail_class
            .as_deref()
            .and_then(TransportMode::from_name)
            .filter(|m| m.is_rail())
        {
            return Some(m);
        }
        // (a car with a pantograph takes its current from the wire: the NF6D's shoe is no
        // third-rail collector)
        if !self.contact_shoes.is_empty() && self.pantograph_var.is_none() {
            return Some(TransportMode::Metro);
        }
        let heavy = self.mass_kg() > 45_000.0;
        let loco = self.axles.iter().filter(|a| a.driven).count() >= 4 && self.mass_kg() > 60_000.0;
        Some(if heavy || loco {
            TransportMode::Railway
        } else {
            TransportMode::Tram
        })
    }

    /// The modes of the vehicle and whether its file declared them (`[bus_transport]` and
    /// the like). A file that names none is judged by its shape, so every OMSI 2 vehicle keeps
    /// working: a rail vehicle by [`Vehicle::rail_mode`], a vehicle with `[trolley_pole]` gear a
    /// bus and a trolleybus (it also runs where only buses are expected, as it always did),
    /// anything else a bus.
    pub fn transport_modes(&self) -> (omsi_cfg::transport::ModeSet, bool) {
        use omsi_cfg::transport::{ModeSet, TransportMode};
        if !self.transport.is_empty() {
            return (self.transport, true);
        }
        let inferred = match self.rail_mode() {
            Some(m) => ModeSet::of(m),
            None if !self.trolley.poles.is_empty() => {
                [TransportMode::Bus, TransportMode::Trolleybus]
                    .into_iter()
                    .collect()
            }
            None => ModeSet::of(TransportMode::Bus),
        };
        (inferred, false)
    }

    pub fn parse(file: &CfgFile) -> Vehicle {
        let is_ovh = file
            .path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ovh"))
            .unwrap_or(false);
        let mut v = Vehicle {
            path: file.path.clone(),
            kind: if is_ovh {
                VehicleKind::Other(0)
            } else {
                VehicleKind::Bus
            },
            mass: 1.0,
            ..Default::default()
        };
        let base = file.dir().to_path_buf();
        let mut r = file.reader().disabled_blocks();
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "type" => v.kind = VehicleKind::Other(r.i32()),
                "friendlyname" => {
                    v.has_friendly_name = true;
                    v.manufacturer = r.str().to_string();
                    v.type_name = r.str().to_string();
                    v.default_paint = r.str().to_string();
                }
                "device_kind" => v.device_kind = r.str().to_string(),
                "friendlyname_inv" => {
                    v.friendly_name_inv = (0..3).map(|_| r.str().to_string()).collect()
                }
                "description" => v.description = r.until("[end]").join("\n"),
                "ai_veh_type" => v.ai_veh_type = r.i32(),
                "number" => v.number_file = Some(r.str().to_string()),
                // Omsi.exe (TRoadVehicle.LoadFromFile 0x7cddf5, 0x7cde6e) reads these lines
                // as they come, whatever they say: the automatic mode's prefix and postfix
                // (the stock "B-V " with its space), the list mode's file, prefix and postfix.
                // The lines end where the next block starts, so a file that leaves them out
                // (the Urumqi AI cars' `[registration_automatic]` straight before `[model]`)
                // reads them as empty instead of taking the keyword for one of them.
                "registration_automatic" => {
                    let pre = r.param_line().to_string();
                    let post = r.param_line().to_string();
                    v.registration_automatic = Some((pre.clone(), post.clone()));
                    v.registration_mode = 3;
                    v.registration_affix = (pre, post);
                }
                "registration_list" => {
                    let file = r.param_line().trim().to_string();
                    let pre = r.param_line().to_string();
                    let post = r.param_line().to_string();
                    v.registration_list = Some((file, pre.clone(), post.clone()));
                    v.registration_mode = 2;
                    v.registration_affix = (pre, post);
                }
                "registration_free" => {
                    v.registration_free = true;
                    v.registration_mode = 1;
                }
                "kmcounter_init" => {
                    let y = r.i32();
                    let km = r.f32();
                    v.km_counter_init = Some((y, km));
                }
                "sound" => v.sound = Some(r.str().to_string()),
                "sound_ai" => v.sound_ai = Some(r.str().to_string()),
                "model" => v.model = Some(r.str().to_string()),
                "paths" => v.paths = Some(r.str().to_string()),
                "passengercabin" => v.passenger_cabin = Some(r.str().to_string()),
                "varnamelist" => v.scripts.varlists.extend(read_list(&mut r, &base)),
                "stringvarnamelist" => v.scripts.stringvarlists.extend(read_list(&mut r, &base)),
                "script" => v.scripts.scripts.extend(read_list(&mut r, &base)),
                "constfile" => v.scripts.constfiles.extend(read_list(&mut r, &base)),
                "scriptshare" => v.script_share = true,
                "add_camera_driver" => v.cameras_driver.push(read_camera(&mut r, false)),
                "add_camera_pax" => v.cameras_pax.push(read_camera(&mut r, false)),
                "add_camera_reflexion" => v.cameras_reflexion.push(read_camera(&mut r, false)),
                "add_camera_reflexion_2" => v.cameras_reflexion.push(read_camera(&mut r, true)),
                "add_camera_reflexion_static" => v.cameras_reflexion.push(Camera {
                    fixed: true,
                    ..read_camera(&mut r, false)
                }),
                "view_schedule" => v.view_schedule = Some(v.cameras_driver.len().saturating_sub(1)),
                "view_ticketselling" => {
                    v.view_ticketselling = Some(v.cameras_driver.len().saturating_sub(1))
                }
                "set_camera_std" => v.camera_std = r.usize(),
                "set_camera_outside_center" => v.camera_outside_center = r.f32s::<3>(),
                "rail_class" => v.rail_class = Some(r.str().to_string()),
                k2 if omsi_cfg::transport::TransportMode::from_keyword(k2).is_some() => {
                    v.transport.declare_keyword(k2);
                }
                "pantograph_var" => v.pantograph_var = Some(r.str().to_string()),
                "pantograph_trigger" => v.pantograph_trigger = Some(r.str().to_string()),
                "mass" => v.mass = r.f32(),
                "momentofintertia" => v.moment_of_inertia = r.f32s::<3>(),
                "boundingbox" => {
                    // (the sizes as magnitudes: a mod's box given -2.62 m wide crossed the
                    // bounds of the walkers' clamp about it and the game stopped, #986)
                    let mut bb = r.f32s::<6>();
                    for x in &mut bb[..3] {
                        *x = x.abs();
                    }
                    v.bounding_box = Some(bb);
                }
                k2 if k2.starts_with("damage_") => {
                    v.damage.read(k2, &mut r);
                }
                "procedural_dirt_off" => v.procedural_dirt_off = true,
                "accessible" => v.accessible = Some(r.i32() != 0),
                "accessible_ramp" => v.accessible_ramp = Some(r.i32()),
                "accessible_platform" => v.accessible_platform = Some(r.str().to_string()),
                "accessible_ramp_trigger" => v.accessible_ramp_trigger = Some(r.str().to_string()),
                "procedural_dirt_rate" => {
                    let x = r.f32();
                    v.procedural_dirt_rate = Some(if x.is_finite() {
                        x.clamp(0.0, 20.0)
                    } else {
                        1.0
                    });
                }
                "procedural_dirt_box" => {
                    let mut bb = r.f32s::<6>();
                    for x in &mut bb[..3] {
                        *x = x.abs();
                    }
                    v.procedural_dirt_box = Some(bb);
                }
                "cog" => v.cog = Some(r.f32s::<3>()),
                "schwerpunkt" => v.cog_height = r.f32(),
                "rollwiderstand" => v.rolling_resistance = r.f32(),
                "rot_pnt_long" => v.rot_pnt_long = r.f32(),
                "inv_min_turnradius" => v.inv_min_turn_radius = r.f32(),
                "ai_deltaheight" => v.ai_delta_height = r.f32(),
                "newachse" => v.axles.push(parse_axle(&mut r)),
                "new_attachment" => v.attachments.push(parse_attachment(&mut r)),
                "coupling_front" => v.coupling_front = Some(Coupling { pos: r.f32s::<3>() }),
                "coupling_back" => v.coupling_back = Some(Coupling { pos: r.f32s::<3>() }),
                "couple_front" | "couple_back" | "couple" => {
                    let f = r.str().to_string();
                    let save = r.pos();
                    let b = r.word();
                    let flag = if b.eq_ignore_ascii_case("true") {
                        true
                    } else if b.eq_ignore_ascii_case("false") {
                        false
                    } else {
                        r.seek(save);
                        false
                    };
                    if k == "couple_back" {
                        v.couple_back = Some((f, flag));
                    } else {
                        v.couple_front = Some((f, flag));
                    }
                }
                "couple_front_open_for_sound" => v.couple_front_open_for_sound = true,
                "coupling_front_character" => v.coupling_front_character = Some(r.f32s::<4>()),
                "control_cable_front" => v.control_cable_front.push(ControlCable {
                    lines: (0..5).map(|_| r.str().to_string()).collect(),
                }),
                "control_cable_back" => v.control_cable_back.push(ControlCable {
                    lines: (0..5).map(|_| r.str().to_string()).collect(),
                }),
                "rowdy_factor" => {
                    let a = r.f32();
                    let b = r.f32();
                    v.rowdy_factor = Some((a, b));
                }
                "boogies" => v.boogies = Some(r.f32()),
                "sinus" => v.sinus = Some(r.f32s::<4>()),
                "rail_body_osc" => v.rail_body_osc = Some(r.f32s::<7>()),
                "contact_shoe" => v.contact_shoes.push(r.f32s::<6>()),
                "ai_brakeperformance" => v.ai_brake_performance = Some(r.f32s::<5>()),
                "fixed" => v.fixed = true,
                "rail_power" => v.rail_power = crate::rail_spec::PowerKind::from_name(r.str()),
                "rail_traction" => {
                    v.rail_traction =
                        Some(crate::rail_spec::RailTraction::parse(&r.rest_of_block()))
                }
                "rail_brake" => {
                    v.rail_brake = Some(crate::rail_spec::RailBrake::parse(&r.rest_of_block()))
                }
                "rail_coupler" => {
                    v.rail_coupler = Some(crate::rail_spec::RailCoupler::parse(&r.rest_of_block()))
                }
                "suspension" => {
                    let lines = r.rest_of_block();
                    v.suspensions.push(Suspension::parse(&lines));
                }
                "vehicle_script" => {
                    let rel = r.str().trim().to_string();
                    if !rel.is_empty() {
                        v.script_files.push(omsi_cfg::resolve_path(&base, &rel));
                    }
                }
                k2 if omsi_trolley::TrolleyDef::keywords().contains(&k2) => {
                    let lines = r.rest_of_block();
                    v.trolley.take_block(k2, &lines);
                }
                _ => v.unknown_keywords.push((k, r.block_line())),
            }
        }
        v
    }
}

/// Content paths name files case-insensitively (a mod writes `[couple_back]` however it
/// likes, and a case-insensitive file system hands the spelling back unchanged).
pub fn same_file(a: &Path, b: &Path) -> bool {
    let (x, y) = (
        a.canonicalize().unwrap_or_else(|_| a.to_path_buf()),
        b.canonicalize().unwrap_or_else(|_| b.to_path_buf()),
    );
    x.to_string_lossy()
        .eq_ignore_ascii_case(&y.to_string_lossy())
}

/// The next vehicle of a consist from one with definition `def` (turned round: `rev`),
/// towards the back of the train or its front, and whether that one is turned round - as
/// Omsi.exe builds a consist (0x70a174): towards the back a vehicle goes on with its
/// `[couple_back]`, or with its `[couple_front]` when it is itself turned round (towards the
/// front the other way about); the coupled one is turned round when the coupling says so,
/// against the one it hangs on; a coupling back to its own file that turns nothing round
/// is not followed. (Following `[couple_back]` whatever the way, the Berlin A3's unit - the
/// S car and its K car turned round, whose `[couple_back]` names the S car - went on S, K,
/// S, K, S, none of them turned.)
pub fn next_coupled(def: &Vehicle, rev: bool, toward_back: bool) -> Option<(PathBuf, bool)> {
    let (file, flag) = if toward_back != rev {
        def.couple_back.as_ref()
    } else {
        def.couple_front.as_ref()
    }?;
    let path = omsi_cfg::resolve_path(def.dir(), file);
    let same = path.file_name().map(|f| f.to_ascii_lowercase())
        == def.path.file_name().map(|f| f.to_ascii_lowercase());
    if !flag && same {
        return None;
    }
    Some((path, flag ^ rev))
}

/// How many coupled parts one vehicle may have behind it. A consist that closes on itself
/// stops on its own (see [`chain_has_part`]); this only guards against a coupling chain that
/// keeps growing through different files.
pub const MAX_COUPLED_PARTS: usize = 32;

/// Whether the vehicle file `path` is already one of the parts of the consist `seen` - the
/// same file, not the same spelling, so a chain that comes round again ends there instead of
/// growing. The NF6D tram closes on itself: its rear cab car `[couple_back]`s the
/// articulation its front car starts with, and the whole unit is eleven parts long.
pub fn chain_has_part(seen: &[PathBuf], path: &Path) -> bool {
    seen.iter().any(|s| same_file(s, path))
}

/// Of the vehicle files of one vehicle folder (every content root's copy together), the
/// ones offered for driving, loaded and in the given order: those with a `[friendlyname]`
/// - OMSI's own rule - that no other file of the folder couples behind itself. The second
/// part keeps a rear section out of the list even when a mod copied the front section's
/// name into it: a coupled part only ever comes with its front.
pub fn offered_vehicles(files: &[PathBuf]) -> Vec<(PathBuf, Vehicle)> {
    let loaded: Vec<(PathBuf, Vehicle)> = files
        .iter()
        .filter(|f| {
            f.extension()
                .map(|e| e.eq_ignore_ascii_case("bus") || e.eq_ignore_ascii_case("ovh"))
                .unwrap_or(false)
        })
        .filter_map(|f| Vehicle::load(f).ok().map(|v| (f.clone(), v)))
        .collect();
    let coupled: Vec<PathBuf> = loaded
        .iter()
        .filter_map(|(_, v)| v.couple_back_path())
        .collect();
    loaded
        .into_iter()
        .filter(|(f, v)| {
            v.is_selectable()
                && !(!v.is_rail()
                    && v.coupling_front.is_some()
                    && coupled.iter().any(|c| same_file(c, f)))
        })
        .collect()
}

/// The vehicles that couple `rear` behind them (`[couple_back]`), looked for in its folder
/// and in the same folder of every other content root; for the rear section of an
/// articulated bus, the front section it belongs to. A chain (front → middle → rear) is
/// followed to its selectable front.
pub fn front_sections_of(rear: &Path) -> Vec<PathBuf> {
    fn direct(rear: &Path) -> Vec<(PathBuf, Vehicle)> {
        let Some(dir) = rear.parent() else {
            return Vec::new();
        };
        // the folder under every content root (archives read in place too)
        let mut dirs = vec![dir.to_path_buf()];
        for d in omsi_cfg::mirrored_dirs(dir) {
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        let mut out = Vec::new();
        for d in dirs {
            let mut files: Vec<PathBuf> = omsi_cfg::vfs::read_dir_paths(&d)
                .into_iter()
                .filter(|p| {
                    p.extension()
                        .map(|e| e.eq_ignore_ascii_case("bus") || e.eq_ignore_ascii_case("ovh"))
                        .unwrap_or(false)
                })
                .collect();
            files.sort();
            for f in files {
                if same_file(&f, rear) {
                    continue;
                }
                let Ok(v) = Vehicle::load(&f) else { continue };
                if v.couple_back_path()
                    .map(|p| same_file(&p, rear))
                    .unwrap_or(false)
                {
                    out.push((f, v));
                }
            }
        }
        out
    }
    let mut out = Vec::new();
    let mut todo = vec![rear.to_path_buf()];
    let mut seen: Vec<PathBuf> = Vec::new();
    while let Some(p) = todo.pop() {
        if seen.iter().any(|s| same_file(s, &p)) || seen.len() > 8 {
            continue;
        }
        seen.push(p.clone());
        for (f, v) in direct(&p) {
            if v.is_selectable() {
                out.push(f);
            } else {
                todo.push(f);
            }
        }
    }
    out
}

/// `.zug`: pairs of lines (vehicle file, reverse flag).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Train {
    pub cars: Vec<(String, bool)>,
}

impl Train {
    pub fn load(path: &Path) -> Result<Train, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        let mut t = Train::default();
        let lines: Vec<&String> = f.lines.iter().filter(|l| !l.trim().is_empty()).collect();
        for pair in lines.chunks(2) {
            let file = pair[0].trim().to_string();
            let rev = pair.get(1).map(|s| s.trim() == "1").unwrap_or(false);
            t.cars.push((file, rev));
        }
        Ok(t)
    }
}

/// A `[number]` list (`.org`): one fleet number a line - every line, the first as well.
/// (The stock `.bus` files describe a first line naming a repaint; Omsi.exe 2.3 reads none:
/// 0x614f90 takes each non-empty line for a number.)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NumberList {
    pub numbers: Vec<String>,
}

impl NumberList {
    pub fn load(path: &Path) -> Result<NumberList, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        let numbers = f
            .lines
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Ok(NumberList { numbers })
    }
}

impl Vehicle {
    /// The fleet numbers of the `[number]` list with the plate `[registration_list]`'s file
    /// gives each - line by line beside it, empty lines counted (0x614f90) - and no plate
    /// where that file has none.
    pub fn numbers_with_plates(&self) -> std::sync::Arc<[(String, String)]> {
        let Some(list) = self.number_file.as_ref() else {
            return std::sync::Arc::new([]);
        };
        // (read once per bus: the AI asks it for every bus it puts on the road; shared, so a
        // look-up copies no list - one plate asked for copied all of them)
        static CACHE: std::sync::OnceLock<
            std::sync::Mutex<
                std::collections::HashMap<std::path::PathBuf, std::sync::Arc<[(String, String)]>>,
            >,
        > = std::sync::OnceLock::new();
        if let Some(v) = CACHE
            .get_or_init(Default::default)
            .lock()
            .ok()
            .and_then(|c| c.get(&self.path).cloned())
        {
            return v;
        }
        let out: std::sync::Arc<[(String, String)]> = self.read_numbers_with_plates(list).into();
        if let Ok(mut c) = CACHE.get_or_init(Default::default).lock() {
            c.insert(self.path.clone(), out.clone());
        }
        out
    }

    fn read_numbers_with_plates(&self, list: &str) -> Vec<(String, String)> {
        let Ok(numbers) = CfgFile::read(&omsi_cfg::resolve_path(self.dir(), list)) else {
            return Vec::new();
        };
        let plates = self
            .registration_list
            .as_ref()
            .and_then(|(f, _, _)| CfgFile::read(&omsi_cfg::resolve_path(self.dir(), f)).ok());
        numbers
            .lines
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.trim().is_empty())
            .map(|(i, n)| {
                let plate = plates
                    .as_ref()
                    .and_then(|p| p.lines.get(i))
                    .map(|p| p.trim_end().to_string())
                    .unwrap_or_default();
                (n.trim().to_string(), plate)
            })
            .collect()
    }

    /// The plate of fleet number `number`, as Omsi.exe gives it to an AI bus not in the
    /// `[registration_free]` mode (0x7e7a80, from the depot buses' 0x70a174): the
    /// `[registration_list]` file's plate of that number when it has one, whatever the mode,
    /// else prefix, number and postfix of the list or automatic mode - the number alone
    /// without a mode.
    pub fn plate_of_number(&self, number: &str) -> String {
        self.plate_from(number, self.registration_list.is_some())
    }

    /// The plate the player's bus gets for fleet number `number`: the `[registration_list]`
    /// file's plate when it has one for that number, whatever keyword came last, as the AI's
    /// (#133, #1584, #1591). Taken from the list only in the list mode - a repaint's
    /// `[registration_list]` followed by the template's `[registration_automatic]` - the
    /// player's bus showed the German prefix and its fleet number where OMSI 2 shows the
    /// plate, and a Hong Kong number `ATENU1035@@UC 6645@@S` came out as `ATENU1035`.
    pub fn chosen_plate_of_number(&self, number: &str) -> String {
        self.plate_from(number, self.registration_list.is_some())
    }

    fn plate_from(&self, number: &str, list: bool) -> String {
        if list {
            if let Some((_, p)) = self
                .numbers_with_plates()
                .iter()
                .find(|(n, p)| n == number.trim() && !p.is_empty())
            {
                return p.clone();
            }
        }
        let (pre, post) = (&self.registration_affix.0, &self.registration_affix.1);
        format!("{pre}{}{post}", number.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspension_blocks_pick_the_strut_of_each_axle() {
        let v = Vehicle::parse(&CfgFile::from_str(
            "x.bus",
            "[mass]\n10\n[suspension]\ntype air\nlevel_time 6\n[suspension]\naxle 1\ntype leaf // rear\nfriction 3000\n[boundingbox]\n2.5\n11\n3.7\n0\n0\n2\n",
        ));
        assert_eq!(v.suspensions.len(), 2);
        assert!(
            v.bounding_box.is_some(),
            "the block does not swallow its neighbour"
        );
        let front = Suspension::for_axle(&v.suspensions, 0).unwrap();
        let rear = Suspension::for_axle(&v.suspensions, 1).unwrap();
        assert_eq!((front.kind, front.level_time), (SuspensionKind::Air, 6.0));
        assert_eq!((rear.kind, rear.friction), (SuspensionKind::Leaf, 3000.0));
        assert!(Suspension::for_axle(&[], 0).is_none());
    }

    #[test]
    fn a_vehicle_declares_its_transport_modes() {
        let v = Vehicle::parse(&CfgFile::from_str(
            "x.bus",
            "[mass]\n10\n[Tram_Transport]\n[boogies]\n1\n",
        ));
        assert_eq!(v.transport.describe(), "tram");
        assert!(v.unknown_keywords.is_empty());
        assert!(
            Vehicle::parse(&CfgFile::from_str("x.bus", "[mass]\n10\n"))
                .transport
                .is_empty()
        );
    }

    /// `[mass]` is tonnes however large (Omsi.exe works with it times 1000): a locomotive of
    /// 122 t is not 122 kg.
    #[test]
    fn a_vehicle_declares_whether_it_is_accessible() {
        let parse = |text: &str| Vehicle::parse(&CfgFile::from_str("x.bus", text));
        assert_eq!(parse("[mass]\n10\n").accessible, None);
        let yes = parse("[mass]\n10\n[accessible]\n1\n");
        assert_eq!(yes.accessible, Some(true));
        assert!(yes.unknown_keywords.is_empty());
        assert_eq!(parse("[accessible]\n0\n").accessible, Some(false));
        // the ramp/lift declaration beside it, and its defaults where it is absent
        let lift = parse(
            "[accessible]\n1\n[accessible_ramp]\n2\n[accessible_platform]\nlift_platform\n\
             [accessible_ramp_trigger]\nrampe_wunsch\n",
        );
        assert_eq!(lift.accessible_ramp, Some(2));
        assert_eq!(lift.accessible_platform.as_deref(), Some("lift_platform"));
        assert_eq!(
            lift.accessible_ramp_trigger.as_deref(),
            Some("rampe_wunsch")
        );
        assert!(lift.unknown_keywords.is_empty());
        let plain = parse("[accessible]\n1\n");
        assert_eq!(plain.accessible_ramp, None);
        assert_eq!(plain.accessible_platform, None);
        assert_eq!(plain.accessible_ramp_trigger, None);
    }

    #[test]
    fn mass_is_tonnes_however_large() {
        let mass = |text: &str| Vehicle::parse(&CfgFile::from_str("x.ovh", text)).mass_kg();
        assert_eq!(mass("[mass]\n10.9\n"), 10_900.0);
        assert_eq!(mass("[mass]\n122\n"), 122_000.0);
        // a file without `[mass]`: 1 t, as before
        assert_eq!(mass("[friendlyname]\nx\n"), 1000.0);
    }

    #[test]
    fn vehicle_scripts_are_listed_beside_the_file() {
        let v = Vehicle::parse(&CfgFile::from_str(
            "Vehicles/Bus/x.bus",
            "[mass]\n10\n[vehicle_script]\nscripts/main.lua\n[vehicle_script]\nextra.oop\n",
        ));
        assert_eq!(v.script_files.len(), 2);
        assert!(
            v.script_files[0].ends_with("scripts/main.lua")
                && v.script_files[1].ends_with("extra.oop")
        );
    }

    #[test]
    fn axles_with_and_without_keywords() {
        let keyed = "[newachse]\nachse_long\n2.943\nachse_raddurchmesser\n1.023\n1.05\nachse_feder\n240\nachse_antrieb\n0\n[newachse]\n-2.577\n2.4\n1.4\n1.023\n280\n116\n20\n1\n0.015\n\n[mass]\n10.9\n[cog]\n0\n0.2\n0.8\n";
        let v = Vehicle::parse(&CfgFile::from_str("x.bus", keyed));
        assert_eq!(v.axles.len(), 2);
        assert_eq!(
            (
                v.axles[0].long,
                v.axles[0].wheel_diameter,
                v.axles[0].spring,
                v.axles[0].driven
            ),
            (2.943, 1.023, 240.0, false)
        );
        let b = &v.axles[1];
        assert_eq!(
            (
                b.long,
                b.max_width,
                b.min_width,
                b.wheel_diameter,
                b.spring,
                b.max_force,
                b.damper,
                b.driven,
                b.inertia_inv
            ),
            (-2.577, 2.4, 1.4, 1.023, 280.0, 116.0, 20.0, true, 0.015)
        );
        assert_eq!(v.mass, 10.9);
        assert_eq!(v.cog, Some([0.0, 0.2, 0.8]));
    }

    /// The trolleybus blocks: their lines are `key value`, and the keywords around them are read as ever.
    #[test]
    fn trolley_blocks_are_read_and_do_not_swallow_their_neighbours() {
        let text = "[mass]\n11\n[trolley_pole]\nside left\npos -0.3 1.0 4.1\nlength 6.7\nmotor 1\n[trolley_pole]\nside right\npos 0.3 1.0 4.1\n[trolley_async]\nmax_force 28000\n[trolley_battery]\nkwh 3\n[boundingbox]\n2.5\n11\n3.7\n0\n0\n2\n";
        let v = Vehicle::parse(&CfgFile::from_str("x.bus", text));
        assert_eq!(v.mass, 11.0);
        assert_eq!(v.trolley.poles.len(), 2);
        assert_eq!(v.trolley.poles[0].side, -1);
        assert!(v.trolley.poles[0].motor && !v.trolley.poles[1].motor);
        assert!(
            matches!(&v.trolley.drive, Some(omsi_trolley::DriveKind::Async(a)) if a.max_force == 28000.0)
        );
        assert_eq!(v.trolley.battery.as_ref().map(|b| b.kwh), Some(3.0));
        assert_eq!(v.bounding_box.map(|b| b[1]), Some(11.0));
        // an ordinary vehicle has none of it
        assert!(
            Vehicle::parse(&CfgFile::from_str("y.bus", "[mass]\n11\n"))
                .trolley
                .is_empty()
        );
    }

    /// `[add_camera_reflexion_static]` is one more reflection camera, numbered with the
    /// mirrors, that keeps its direction.
    #[test]
    fn a_static_reflexion_camera_counts_with_the_mirrors() {
        let text = "[add_camera_reflexion]\n-1.2\n5.5\n2\n0\n30\n201\n-2\n\n[add_camera_reflexion_static]\n0.9\n-1\n2.6\n0\n70\n90\n-40\n\n[add_camera_reflexion_2]\n1.2\n5.5\n2\n0\n30\n159\n-2\n0.2\n";
        let v = Vehicle::parse(&CfgFile::from_str("x.bus", text));
        let c = &v.cameras_reflexion;
        assert_eq!(c.len(), 3);
        assert_eq!(
            c.iter().map(|c| c.fixed).collect::<Vec<_>>(),
            [false, true, false]
        );
        assert_eq!(
            (c[1].pos, c[1].fov, c[1].yaw, c[1].pitch, c[1].extra),
            ([0.9, -1.0, 2.6], 70.0, 90.0, -40.0, None)
        );
        assert_eq!(c[2].extra, Some(0.2));
    }

    #[test]
    fn a_bounding_box_given_negative_is_its_size() {
        let v = Vehicle::parse(&CfgFile::from_str(
            "x.bus",
            "[boundingbox]\n-2.62\n12.2\n-3.4\n0\n-0.3\n1.7\n",
        ));
        assert_eq!(v.bounding_box, Some([2.62, 12.2, 3.4, 0.0, -0.3, 1.7]));
    }

    /// The road dirt's keywords (openOMSI): off, its rate and its own box; none of them,
    /// the vehicle as any other.
    #[test]
    fn procedural_dirt_keywords() {
        let v = Vehicle::parse(&CfgFile::from_str(
            "x.bus",
            "[procedural_dirt_off]\n\n[procedural_dirt_rate]\n0,5\n\n[procedural_dirt_box]\n2.5\n-12\n3\n0\n0\n1.6\n",
        ));
        assert!(v.procedural_dirt_off);
        assert_eq!(v.procedural_dirt_rate, Some(0.5));
        assert_eq!(v.procedural_dirt_box, Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.6]));
        let plain = Vehicle::parse(&CfgFile::from_str("x.bus", "[mass]\n10\n"));
        assert!(!plain.procedural_dirt_off);
        assert_eq!(plain.procedural_dirt_rate, None);
        assert_eq!(plain.procedural_dirt_box, None);
    }

    #[test]
    fn a_share_of_the_drive_is_a_driven_axle() {
        let text = "[newachse]\nachse_long\n-2.9\nachse_antrieb\n0.2\n[newachse]\nachse_long\n2.9\nachse_antrieb\n0\n";
        let v = Vehicle::parse(&CfgFile::from_str("x.bus", text));
        assert_eq!(
            v.axles.iter().map(|a| a.driven).collect::<Vec<_>>(),
            vec![true, false]
        );
    }

    #[test]
    fn rear_sections_are_not_listed_and_lead_to_their_front() {
        let dir = std::env::temp_dir().join(format!("omsi_vehicle_couple_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("G Main.bus"), "[friendlyname]\nMB\nO530G\nDefault\n\n[coupling_back]\n0\n-4\n0.3\n\n[couple_back]\ng trail.BUS\nfalse\n").unwrap();
        std::fs::write(
            dir.join("G Trail.bus"),
            "[scriptshare]\n\n[coupling_front]\n0\n4\n0.3\n",
        )
        .unwrap();
        std::fs::write(dir.join("Solo.bus"), "[friendlyname]\nMB\nO530\nDefault\n").unwrap();
        std::fs::write(dir.join("Solo_KI.bus"), "[model]\nx.cfg\n").unwrap();
        let main = Vehicle::load(&dir.join("G Main.bus")).unwrap();
        let trail = Vehicle::load(&dir.join("G Trail.bus")).unwrap();
        let ki = Vehicle::load(&dir.join("Solo_KI.bus")).unwrap();
        assert!(main.is_selectable() && !main.is_rear_section());
        assert!(!trail.is_selectable() && trail.is_rear_section() && trail.script_share);
        assert!(!ki.is_selectable() && !ki.is_rear_section());
        // the case of the [couple_back] name does not matter
        assert!(
            main.couple_back_path()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with("g trail.bus")
        );
        let fronts = front_sections_of(&dir.join("G Trail.bus"));
        assert_eq!(fronts.len(), 1);
        assert_eq!(fronts[0].file_name().unwrap(), "G Main.bus");
        assert!(front_sections_of(&dir.join("Solo.bus")).is_empty());
        // a rear section that carries the front's [friendlyname] is still not offered
        std::fs::write(
            dir.join("L Main.bus"),
            "[friendlyname]\nMB\nO530GL\nDefault\n\n[couple_back]\nL Trail.bus\nfalse\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("L Trail.bus"),
            "[friendlyname]\nMB\nO530GL\nDefault\n\n[coupling_front]\n0\n4\n0.3\n",
        )
        .unwrap();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        let offered: Vec<String> = offered_vehicles(&files)
            .iter()
            .map(|(f, _)| f.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(offered, vec!["G Main.bus", "L Main.bus", "Solo.bus"]);
        assert_eq!(front_sections_of(&dir.join("L Trail.bus")).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An `.ovh` that leaves the registration affixes out (`[registration_automatic]` with
    /// nothing but a blank line before `[model]`, as the Urumqi AI cars write it): the
    /// `[model]` is a keyword, not the postfix, so the vehicle keeps its model.
    #[test]
    fn an_empty_registration_affix_keeps_the_next_keyword() {
        let v = Vehicle::parse(&CfgFile::from_str(
            "x.ovh",
            "[registration_free]\n\n[registration_automatic]\n\n[model]\nmodel\\model.cfg\n\n[sound]\ns.cfg\n",
        ));
        assert_eq!(v.registration_mode, 3);
        assert_eq!(v.registration_affix, (String::new(), String::new()));
        assert_eq!(v.model.as_deref(), Some("model\\model.cfg"));
        // the stock shape (prefix "B-V ", blank postfix) is unchanged
        let s = Vehicle::parse(&CfgFile::from_str(
            "y.bus",
            "[registration_automatic]\nB-V \n\n[model]\nm.cfg\n",
        ));
        assert_eq!(s.registration_affix, ("B-V ".to_string(), String::new()));
        assert_eq!(s.model.as_deref(), Some("m.cfg"));
    }

    /// A repaint's own `[registration_list]` followed by the template's
    /// `[registration_automatic]`: the list's plate still wins (Omsi.exe 0x7e7a80 reads the
    /// list file whatever the mode), prefix + number only where the list has none.
    #[test]
    fn list_plate_wins_over_a_later_automatic_mode() {
        let dir = std::env::temp_dir().join(format!("omsi_vehicle_regs_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Nos.org"), "E1\nE2\n").unwrap();
        std::fs::write(dir.join("Regs.org"), "AB12 CDE\n").unwrap();
        std::fs::write(dir.join("x.bus"), "[number]\nNos.org\n\n[registration_list]\nRegs.org\n\n\n\n[registration_automatic]\nB-V \n\n").unwrap();
        let v = Vehicle::load(&dir.join("x.bus")).unwrap();
        assert_eq!(v.registration_mode, 3);
        assert_eq!(v.plate_of_number("E1"), "AB12 CDE");
        assert_eq!(v.plate_of_number("E2"), "B-V E2");
        // the player's bus too (#1584): the list's plate, prefix + number where it has none
        assert_eq!(v.chosen_plate_of_number("E1"), "AB12 CDE");
        assert_eq!(v.chosen_plate_of_number("E2"), "B-V E2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rail_vehicle_is_recognized_by_type_or_rail_features() {
        let v_type2 = Vehicle::parse(&CfgFile::from_str("train.ovh", "[type]\n2\n"));
        assert!(v_type2.is_rail());

        let v_bogie = Vehicle::parse(&CfgFile::from_str("tram.ovh", "[boogies]\n5.0\n0\n1\n"));
        assert!(v_bogie.is_rail());

        let v_bus = Vehicle::parse(&CfgFile::from_str(
            "bus.bus",
            "[friendlyname]\nMAN\nSD200\nStandard\n",
        ));
        assert!(!v_bus.is_rail());
    }

    #[test]
    fn ai_vehicle_with_indented_friendlyname_is_not_selectable() {
        let text = "\t[friendlyname]\r\nSolaris\r\nUrbino\r\nWhite\r\n\t[type]\r\n0\r\n";
        let v = Vehicle::parse(&CfgFile::from_str("test.ovh", text));
        assert!(!v.is_selectable());
    }

    #[test]
    fn rail_vehicles_with_couplings_are_offered() {
        let dir = std::env::temp_dir().join(format!("omsi-rail-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        // Lead rail car with front and rear couplings
        std::fs::write(dir.join("Tram_1.ovh"), "[friendlyname]\nTatra\nKT4D\nDefault\n[type]\n2\n[coupling_front]\n0\n5\n0.3\n[coupling_back]\n0\n-5\n0.3\n").unwrap();
        // Consist vehicle coupling Tram_1
        std::fs::write(
            dir.join("Tram_Consist.ovh"),
            "[couple_back]\nTram_1.ovh\nfalse\n",
        )
        .unwrap();
        let files = vec![dir.join("Tram_1.ovh"), dir.join("Tram_Consist.ovh")];
        let offered = offered_vehicles(&files);
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].0.file_name().unwrap(), "Tram_1.ovh");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
