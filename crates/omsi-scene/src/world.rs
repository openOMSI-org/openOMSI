//! The `World`, its lights and lamps, the drive probe and the ground queries.
use super::*;

pub struct World {
    pub(super) _driven: Option<omsi_map::DrivenMap>,
    pub root: PathBuf,
    pub(super) _publisher_mounts: omsi_cfg::publisher::DependencyMounts,
    /// Cached map-scoped global texture roots for scene lookups.
    pub(super) publisher_texture_dirs: Vec<PathBuf>,
    pub global: GlobalCfg,
    /// The map's `transport` folder: stations, routes, wires, switches, depots, signals (empty
    /// for a map without one).
    pub transit: Arc<omsi_transit::TransitData>,
    pub trolley_net: Mutex<Option<Arc<omsi_trolley::WireNet>>>,
    pub map_dir: PathBuf,
    /// Indexed parked car lists of the map, loaded when a parking space uses one.
    pub(super) parklist: Mutex<HashMap<usize, Vec<String>>>,
    /// The game's settings and the session's weather as this world's loading and sounds
    /// read them (see `host::SceneSettings`).
    pub settings: crate::host::SceneSettings,
    /// Render textures of the player's mirrors (`reflexionN.bmp`), by camera index.
    pub mirror_textures: Mutex<Vec<Option<TextureId>>>,
    /// Redraw history for the current player bus, kept for the life of this map.
    pub mirror_refresh: Mutex<crate::camera_util::MirrorRefresh>,
    /// Width / height of the glass of the player bus mirror N (from the mesh that shows its
    /// picture), 0 when not known: the shape of the panels that copy the mirrors to the screen.
    pub mirror_aspect: Mutex<Vec<f32>>,
    /// Where the glass of the player bus mirror N is and which way the picture's u and v run
    /// over it (middle, position per u, position per v; the bus's frame), from the mesh that
    /// shows it: how the panels that copy the mirrors turn the picture.
    pub mirror_glass: Mutex<Vec<Vec<MirrorGlass>>>,
    /// Per mirror: since when its glass has stayed below the next smaller size tier
    /// (the mirrors' dynamic size hysteresis, see `render_mirrors` in the app).
    pub mirror_tier_below: Mutex<Vec<Option<std::time::Instant>>>,
    pub(super) object_types: Mutex<HashMap<String, Option<Arc<ObjectType>>>>,
    pub(super) spline_types: Mutex<HashMap<String, Option<Arc<SplineType>>>>,
    /// The types being read right now (see `OnceByKey`).
    pub(super) object_type_loads: super::open::OnceByKey<Option<Arc<ObjectType>>>,
    pub(super) spline_type_loads: super::open::OnceByKey<Option<Arc<SplineType>>>,
    pub textures: Arc<TextureCache>,
    /// Alpha coverage belongs to this world, including its background prefetches.
    pub(super) alpha_masks: Arc<vehicle_materials::AlphaMasks>,
    /// What the simulation reads of the map, as one snapshot replaced whole (no lock to
    /// read it): the loaded tiles' ground, the lists made from them (stops, waiting places,
    /// obstacles, parked cars' boxes, petrol stations, echoing places), where the objects
    /// stand, the index's stops (see `omsi_sim::world_data`).
    pub data: Arc<omsi_sim::world_data::WorldCell>,
    /// GPU resources per vehicle type (by .bus path) and paint scheme, shared by AI vehicles.
    pub(super) vehicle_gpu: Mutex<HashMap<VehicleKey, VehicleSet>>,
    /// GPU textures of vehicles by file: one bus spawned in twenty adverts used to upload
    /// its whole texture set twenty times (200 ms a spawn, 1.5 fps on Spandau).
    /// (With the number of sets holding each.)
    pub(super) vehicle_textures: Arc<Mutex<HashMap<PathBuf, (TextureId, usize)>>>,
    pub(super) player_textures: Arc<Mutex<hashbrown::HashSet<PathBuf>>>,
    pub(super) freetex_reloads: Arc<FreeTextureReloads>,
    /// GPU meshes of vehicles by (bus file, mesh index, the mesh file's stamp), shared across
    /// paint schemes (see `MeshKey`: a mesh rebuilt on disk is a new key, #2618).
    pub(super) vehicle_meshes: Arc<Mutex<HashMap<MeshKey, (MeshId, usize)>>>,
    /// Vehicle meshes and textures made on a worker, until their set is uploaded.
    pub(super) vehicle_ready: Arc<Mutex<PreparedVehicles>>,
    /// Textures uploaded as RGBA to spare a frame, being compressed on the workers, and the
    /// compressed ones waiting to be swapped in.
    pub(super) upgrades_pending: Mutex<hashbrown::HashSet<PathBuf>>,
    /// The textures prepared tiles decoded for their upload, while some prepared tile
    /// still holds them (see `decode_wanted_textures`).
    pub(super) decoded_in_flight: Mutex<HashMap<PathBuf, std::sync::Weak<TextureData>>>,
    pub(super) upgrades_done: Arc<Mutex<Vec<crate::freetex_reload::TextureUpgrade>>>,
    /// Roller-blind pictures (`[matl_freetex]`) uploaded as RGBA, to be compressed.
    pub(super) freetex_upgrades: Arc<Mutex<Vec<PathBuf>>>,
    /// OMSI's `[texmemlimit]`: bytes the scenery and vehicle textures may take on the GPU
    /// (0 = no limit), and what the budget's last look found (see `BudgetMemo`).
    pub(super) texture_limit: std::sync::atomic::AtomicU64,
    /// Bytes the game may hold on the graphics card all together - textures, meshes, render
    /// targets, the driver's (0 = only the driver's budget bounds it), see
    /// `World::set_video_memory_limit`.
    pub(super) video_memory_limit: std::sync::atomic::AtomicU64,
    pub(super) budget_checked: Mutex<super::props::BudgetMemo>,
    /// What the placed tiles hand the traffic: their crossings' light programs as they are
    /// numbered, and their lanes and parked cars when a tile is placed the first time (the
    /// traffic takes them at its step; see `omsi_sim::world_data::TrafficArrival`).
    pub traffic_inbox: Arc<omsi_sim::handover::Inbox<omsi_sim::world_data::TrafficArrival>>,
    /// The number of each crossing's light program, by the map object that owns it: the
    /// loader numbers the programs as it makes them (the programs go to `traffic_inbox`).
    pub controller_of_object: Mutex<HashMap<i64, usize>>,
    /// Placed traffic light lamps.
    pub light_objects: Mutex<Vec<LightObject>>,
    /// Placed objects with scripts / animations.
    pub scripted: Mutex<ScriptedSet>,
    /// The clock and the departure boards the scenery scripts read.
    pub timetable_boards: Mutex<StopBoards>,
    /// The map's `Holidays.txt`, read when first asked.
    pub calendar: std::sync::OnceLock<omsi_map::Calendar>,
    /// The map's `extended_trafficdens.txt` (#2206), read when first asked.
    pub extended_density: std::sync::OnceLock<Option<omsi_map::extended_dens::ExtendedDensity>>,
    /// The number plates of `registrations.txt` (the active chrono scenarios' first, the
    /// latest before, then the map's own: the original), read when first asked; blank lines
    /// are kept as empty plates (#1751).
    pub registrations: std::sync::OnceLock<Vec<String>>,
    /// The clock the run starts at: a scenery object placed before the simulation's clock
    /// reaches the boards runs its `{init}` on it (it ran on 09:00 of 1989).
    pub start_clock: Mutex<omsi_sim::SimClock>,
    /// `[crashmode_pole]` objects of the loaded tiles by collision key: where they stand and
    /// their instances, so that a post a vehicle knocked over can be laid on the ground
    /// (see [`World::lay_down_pole`]). A tile's posts leave with it: its instances are
    /// handed to other objects.
    pub poles: Mutex<HashMap<i64, (DVec3, Mat4, Vec<usize>)>>,
    /// Posts knocked over in this run and the way they fell: a tile loaded again lays them
    /// down again.
    pub(super) fallen_poles: Mutex<HashMap<i64, DVec3>>,
    /// The parked cars of the loaded tiles by collision key, so that one can pull out into
    /// the traffic (see [`World::depart_parked`]). They leave with their tile.
    pub parked_objects: Mutex<HashMap<i64, ParkedObject>>,
    /// The instances of the route arrows the map's author put up (`[helparrow]` objects) by
    /// tile: drawn only while OMSI 2's route arrows are on (see [`World::show_help_arrows`]).
    pub(super) help_arrows: Mutex<HashMap<(i32, i32), Vec<usize>>>,
    /// Where those that mark a stop stand, by tile (see [`World::map_marks_stop`]).
    pub(super) help_stops: Mutex<HashMap<(i32, i32), Vec<DVec3>>>,
    /// Whether they are drawn now.
    pub(super) help_arrows_shown: std::sync::atomic::AtomicBool,
    /// The name a sign's `[texttexture]` of the variable `openomsi_company` shows.
    pub company: Mutex<String>,
    /// `OMSI_CHECK_ROADS`: road points under the ground, and where (over every tile this
    /// world has cut, see [`World::cut_terrain`]).
    pub(super) over_road: std::sync::atomic::AtomicUsize,
    pub(super) over_road_at: std::sync::Mutex<Vec<(f64, f64, f32, f32)>>,
    /// Parked cars that drove off in this run: their space stays empty when the tile comes
    /// back.
    pub(super) departed: Mutex<std::collections::HashSet<i64>>,
    /// What a parked car that drove off left behind: its object and its boxes, for an AI
    /// car of the same kind that parks in the space again (`return_parked`).
    pub(super) departed_objects: Mutex<
        std::collections::HashMap<
            i64,
            (
                ParkedObject,
                Vec<omsi_sim::collision::Obb>,
                Vec<omsi_sim::collision::Obb>,
            ),
        >,
    >,
    /// The loaded tiles' own objects by map id, for the object editor (`crate::editor`).
    pub edit_objects: Mutex<HashMap<i64, EditObject>>,
    /// What the object editor did this run, by map id: kept over tile reloads until saved.
    pub object_edits: Mutex<HashMap<i64, ObjectEdit>>,
    /// The ground as the editor's brush has left it, by tile (read instead of the file).
    pub terrain_edits: Mutex<HashMap<(i32, i32), Terrain>>,
    /// Passenger cabins of waiting objects by file, read once.
    pub(super) waiting_cabins: Mutex<HashMap<PathBuf, Option<Arc<omsi_vehicle::PassengerCabin>>>>,
    /// Counts the changes of the loaded tiles (see [`World::refresh_tile_lists`]): whoever
    /// keeps what it derived from the stops, the waiting places or the ground looks again
    /// (the simulation reads it as `WorldData::lists.generation`).
    pub tiles_generation: std::sync::atomic::AtomicU64,
    /// Placed objects with particle systems (chimney smoke, the fireworks, a memorial's
    /// flame) by tile.
    pub particle_objects: Mutex<HashMap<(i32, i32), Vec<ParticleObject>>>,
    /// Those with nothing to do (`ParticleSet::quiet`), with their tile: asked again in
    /// turn, and new ones start here.
    pub particle_sleepers: Mutex<Vec<((i32, i32), ParticleObject)>>,
    /// The camera `omsi_sim::particles::set_eye` was last given.
    pub particle_eye: Mutex<Option<DVec3>>,
    /// The setting (`Fireworks as u8`), and the fireworks' particles in the air last frame.
    pub fireworks: std::sync::atomic::AtomicU8,
    pub fireworks_live: std::sync::atomic::AtomicUsize,
    /// The sleeper asked last (`update_particles`).
    pub particle_turn: std::sync::atomic::AtomicUsize,
    /// Parked cars standing in the loaded tiles, and the options' `[AIMaxCountParked]`
    /// (0 = every space the map fills, -1 = none): past it the spaces stay empty.
    pub parked_live: std::sync::atomic::AtomicUsize,
    /// The cars the cap held back (see `parked_share::ParkedHold`).
    pub(crate) parked_held: Mutex<crate::parked_share::ParkedHold>,
    pub parked_max: i64,
    /// The parking spaces of the tiles come in so far and how many tiles those were, and
    /// the map's tiles within the load radius now: the chance of a space getting its car
    /// under `parked_max` (see `parked_share`).
    pub parked_spaces: std::sync::atomic::AtomicU64,
    pub parked_tiles_seen: std::sync::atomic::AtomicU64,
    pub parked_area: std::sync::atomic::AtomicUsize,
    /// The loaded tiles' night light maps (`.map.LM.bmp`), for the light map atlas.
    pub light_maps: Mutex<HashMap<(i32, i32), Arc<omsi_texture::Image>>>,
    /// The map's `signalroutes.cfg` (unit `mc_fahrstrasse`): which track pieces each railway
    /// signal protects, its distant signal, the next signal and a speed limit.
    pub signal_routes: Vec<omsi_map::ailists::SignalRoute>,
    /// The objects `signal_routes` names as signals or distant signals (`set_signals`).
    pub(super) signal_ids: hashbrown::HashSet<i64>,
    /// Ticket pack (chrono folders may override the map's).
    pub ticket_pack: String,
    /// Fonts for text and script textures, shared by all vehicles.
    pub fonts: Arc<Mutex<omsi_sim::texttex::FontLibrary>>,
    /// Scenery material variants switched by `NightlightA`: (instance, slot, material on, off).
    pub night_slots: Mutex<Vec<(usize, usize, MaterialId, MaterialId)>>,
    /// Objects whose night textures follow a `[NightMapMode]` timetable (see `update_night_modes`).
    pub night_modes: Mutex<Vec<NightMode>>,
    /// Light coronas and point lights of placed scenery objects.
    pub static_coronas: Mutex<Vec<StaticCorona>>,
    pub static_lights: Mutex<Vec<omsi_render::PointLight>>,
    /// Those of them near the camera, gathered again only when it has moved on (see
    /// `lights::collect`).
    pub(crate) near_lights: Mutex<crate::lights::NearLights>,
    /// How bright the vehicles' `[spotlight_cookie]` lamps are as they fade (see
    /// `lights::vehicle_lights`).
    pub(crate) cookie_fades: Mutex<crate::lights::CookieFades>,
    /// What a season's second look costs, for the log (see `season_looks`).
    pub(crate) season_extra: Mutex<crate::season_looks::SeasonExtra>,
    /// The fallen leaves of the tiles.
    pub(super) litter: Mutex<HashMap<(i32, i32), Arc<crate::fallen_leaves::Litter>>>,
    pub(super) near_leaves: Mutex<crate::fallen_leaves::NearLeaves>,
    /// Where the `[tree]` pictures have leaves, by file.
    pub(super) tree_shapes: Mutex<HashMap<PathBuf, Arc<crate::tree_shape::TreeShape>>>,
    /// OMSI_CHECK_SPLINES: the ends of the splines staged (see `stage::SplineEnds`).
    pub spline_ends: Mutex<crate::stage::SplineEnds>,
    /// Every tile file of the map read once: splines for the spline attachment rows,
    /// objects for entry points and stops of tiles that are not loaded.
    pub(super) index: Mutex<Option<Arc<MapIndex>>>,
    /// What each loaded tile added (see [`TileState`]).
    pub tile_state: Mutex<HashMap<(i32, i32), TileState>>,
    /// The old selves of the tiles being read again, until the new ones stand.
    pub(super) leaving: Mutex<HashMap<(i32, i32), TileState>>,
    /// The tile the streamer left half uploaded: its textures are on the card before
    /// `tile_state` names it.
    pub(super) incoming_tile: Mutex<Option<(i32, i32)>>,
    /// Tiles that have been loaded at least once: their lanes, light programs and parked
    /// cars are in the lists for good.
    pub(super) seeded: Mutex<hashbrown::HashSet<(i32, i32)>>,
    /// The GPU side of the loaded tiles.
    pub(super) gpu: Mutex<GpuCache>,
    /// Types this installation lacks, logged once each (file, what it is).
    pub(super) missing: Mutex<hashbrown::HashMap<String, &'static str>>,
    /// Tiles read and typed that loaded tiles (or tiles on their way) depend on.
    pub(super) staged: Mutex<HashMap<(i32, i32), Arc<StagedTile>>>,
    pub(super) layout: Mutex<Option<Arc<TileLayout>>>,
    /// Scenery objects' sound configurations, read once per file.
    pub(super) sound_cfgs: Mutex<HashMap<PathBuf, Option<Arc<omsi_vehicle::SoundCfg>>>>,
}

/// A placed object's particle systems (`[smoke]`, `[particle_emitter]`).
pub struct ParticleObject {
    pub map_id: i64,
    pub pos: DVec3,
    pub rot: Mat4,
    pub set: omsi_sim::particles::ParticleSet,
    /// How far from `pos` the camera can be with an emitter still sending particles off.
    pub reach: f64,
    /// Rockets that burst in light: an emitter that glows sets a burst off from the
    /// particles of another. Chimneys, fountains and flames have none.
    pub fireworks: bool,
}

/// The fireworks of a map (the setting `fireworks`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fireworks {
    All,
    Fewer,
    Off,
}

impl Fireworks {
    pub fn from_setting(s: &str) -> Self {
        match s {
            "fewer" => Self::Fewer,
            "off" => Self::Off,
            _ => Self::All,
        }
    }

    /// The most particles all the fireworks together keep in the air.
    pub fn ceiling(self) -> usize {
        match self {
            Self::All => 30_000,
            Self::Fewer => 8_000,
            Self::Off => 0,
        }
    }
}

impl ParticleObject {
    /// A map's object, and the variables its emitters read.
    pub fn placed(
        map_id: i64,
        pos: DVec3,
        rot: Mat4,
        defs: Vec<omsi_model::ParticleSystemDef>,
    ) -> (ParticleObject, Vec<String>) {
        let mut names: Vec<String> = defs
            .iter()
            .flat_map(|d| d.variables())
            .map(str::to_string)
            .collect();
        names.sort_unstable();
        names.dedup();
        let set = omsi_sim::particles::ParticleSet::new(defs, (map_id as u64) ^ 0x51ed_2701)
            .out_of_step();
        (ParticleObject::new(map_id, pos, rot, set), names)
    }

    pub fn new(
        map_id: i64,
        pos: DVec3,
        rot: Mat4,
        set: omsi_sim::particles::ParticleSet,
    ) -> ParticleObject {
        let reach = set
            .emitters
            .iter()
            .map(|e| {
                let at = rot.transform_vector3(e.def.pos.into()).length();
                (e.def.calc_dist.max(50.0) + at) as f64
            })
            .fold(0.0, f64::max);
        let fireworks = set.emitters.iter().any(|e| {
            let d = &e.def;
            d.emissive && d.burst.is_some() && d.attach.is_some()
        });
        ParticleObject {
            map_id,
            pos,
            rot,
            set,
            reach,
            fireworks,
        }
    }

    /// Nothing in the air, and the camera too far for an emitter to send anything off.
    pub fn at_rest(&self, eye: DVec3) -> bool {
        self.pos.distance(eye) > self.reach + 1.0
            && self.set.emitters.iter().all(|e| e.particles.is_empty())
    }
}

/// A `[light_enh]`/`[light_enh_2]` of a placed scenery object.
#[derive(Debug, Clone)]
pub struct StaticCorona {
    pub corona: omsi_render::Corona,
    /// What switches it: a constant, the night flag, or an object variable (treated as on).
    pub switch: LightSwitch,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LightSwitch {
    Constant(f32),
    Night,
    Variable(String),
}

impl LightSwitch {
    pub fn parse(var: &str) -> LightSwitch {
        let v = var.trim();
        if let Ok(x) = v.parse::<f32>() {
            LightSwitch::Constant(x)
        } else if v.eq_ignore_ascii_case("NightlightA") || v.is_empty() {
            LightSwitch::Night
        } else {
            LightSwitch::Variable(v.to_string())
        }
    }
}

/// Resolve the three standard traffic-lamp channels without going through the scenery VM.
///
/// Stock `.sco` files use `red`, `yellow` and `green` in both `[visible]` and
/// `[light_enh_2]`.  Keeping this mapping at the renderer boundary is important: a missing
/// or platform-specific script load must not turn an unknown variable into an always-visible
/// mesh (which makes all three bulbs appear lit).  Non-standard channels, such as `Left`, are
/// still resolved by the object's script.
pub fn standard_traffic_lamp(
    var: &str,
    red: bool,
    yellow: bool,
    green: bool,
    approach: bool,
) -> Option<f32> {
    match var.trim().to_ascii_lowercase().as_str() {
        "red" | "rot" => Some(red as i32 as f32),
        "yellow" | "gelb" | "amber" => Some(yellow as i32 as f32),
        "green" | "gruen" | "grün" => Some(green as i32 as f32),
        "trafficlightapproach" => Some(approach as i32 as f32),
        _ => None,
    }
}

/// Resolve a lamp channel after its script has run. A zero script output is meaningful
/// (not a reason to use the stock phase), notably while a pedestrian lamp is blinking.
pub fn traffic_lamp_value(var: &str, scripted: Option<f32>, standard: Option<f32>) -> f32 {
    scripted
        .or_else(|| var.trim().parse::<f32>().ok())
        .or(standard)
        .unwrap_or(0.0)
}

/// Coronas and point lights of a model in the frame of `xf` (rotation) at `pos`.
/// `value_of` resolves the light variables (vehicle state or scenery switches), with the
/// lights' brightness as their `timeconst` has let it follow the switch (`fades`: one value
/// per `[light_enh_2]` of the model in order; missing = at once).
///
/// The lights of every detail level count, not only LOD 0's: a `[light_enh]` belongs to the
/// mesh before it, and 40 stock models (the Spandau neon, sodium and gas street lamps, the
/// Sv signals, the ICE and RE160 coaches) declare theirs after the far `[LOD] 0` mesh - their
/// glow still shows up close in OMSI. No stock model repeats a light in two levels.
#[cfg(test)]
pub fn model_lights_faded(
    model: &Model,
    mesh_transforms: &dyn Fn(usize) -> Mat4,
    pos: DVec3,
    value_of: &dyn Fn(&str) -> f32,
    fades: &[f32],
) -> Vec<omsi_render::Corona> {
    let mut out = Vec::new();
    model_lights_into(
        model,
        mesh_transforms,
        pos,
        value_of,
        fades,
        &[],
        &mut out,
        LampSource::Model(None),
    );
    out
}

/// [`model_lights_faded`] added to `out`: every vehicle's lamps are gathered every frame,
/// and a list of their own (and one of their owners) for each was only copied over.
pub fn model_lights_extend(
    model: &Model,
    mesh_transforms: &dyn Fn(usize) -> Mat4,
    pos: DVec3,
    value_of: &dyn Fn(&str) -> f32,
    fades: &[f32],
    out: &mut Vec<omsi_render::Corona>,
) {
    model_lights_into(
        model,
        mesh_transforms,
        pos,
        value_of,
        fades,
        &[],
        out,
        LampSource::Model(None),
    );
}

pub(crate) fn vehicle_model_lights_extend(
    model: &Model,
    mesh_transforms: &dyn Fn(usize) -> Mat4,
    pos: DVec3,
    value_of: &dyn Fn(&str) -> f32,
    fades: &[f32],
    out: &mut Vec<omsi_render::Corona>,
) {
    model_lights_into(
        model,
        mesh_transforms,
        pos,
        value_of,
        fades,
        &[],
        out,
        LampSource::Vehicle,
    );
}

/// Every light of a model in the order [`model_lights_owned`] numbers them: the mesh it
/// belongs to, its place and its direction (zero for a `[light_enh]` and an omni light).
/// Omsi.exe files each `[light_enh]`/`[light_enh_2]` with the `[mesh]` before it (the
/// model loader, 0x5f3140: the light goes into the current mesh's list, mesh +0x1b0) and
/// draws it where that mesh's animation takes it - the lamps along a level crossing's arm
/// rise with the arm.
pub fn model_light_sources(model: &Model) -> Vec<(usize, glam::Vec3, glam::Vec3)> {
    let mut out = Vec::new();
    for (i, md) in model.meshes.iter().enumerate() {
        for l in &md.light_enh {
            out.push((i, glam::Vec3::from(l.pos), glam::Vec3::ZERO));
        }
        for l in &md.light_enh_2 {
            out.push((
                i,
                glam::Vec3::from(l.pos),
                if l.omni {
                    glam::Vec3::ZERO
                } else {
                    glam::Vec3::from(l.dir)
                },
            ));
        }
    }
    out
}

/// The sprites of one lamp, a `[light_enh]` or a `[light_enh_2]` alike (Omsi.exe 0x5a0068):
/// its `glow`, left out with effect bit 4; with effect bit 1 a star (light_effect1.bmp)
/// turned to the viewer, 2.5 times the size and growing with the glow's strength
/// (corona.wgsl, flag bit 8); without bit 2 a halo round it in fog, seen from in front
/// (sizes and strengths in `lights::collect` and corona.wgsl, like the cone's) - `size` is
/// the light's size, `halo_cone` its outer and inner half cone angles (radians).
pub(super) fn push_lamp_sprites(
    out: &mut Vec<omsi_render::Corona>,
    glow: omsi_render::Corona,
    effect: u8,
    size: f32,
    halo_cone: (f32, f32),
) {
    if effect & 4 == 0 {
        out.push(glow);
    }
    if effect & 1 != 0 {
        out.push(omsi_render::Corona {
            size: size * 1.25,
            rotating: 2,
            flags: 8,
            texture: crate::lights::star_texture_id(),
            ..glow
        });
    }
    if effect & 2 == 0 {
        out.push(omsi_render::Corona {
            position: glow.position,
            size,
            color: glow.color,
            brightness: glow.brightness,
            direction: glow.direction,
            cone_cos: halo_cone.0,
            inner_cos: halo_cone.1,
            texture: crate::lights::glow_texture_id(),
            halo: true,
            vehicle_lamp: glow.vehicle_lamp,
            ..Default::default()
        });
    }
}

/// A lamp's colour from the model file (0..255, as a colour picker shows it) as linear
/// light, the way the slot colours are taken: passing the encoded bytes through made the
/// SD202's `255 150 0` stop-request lamp yellow instead of orange (#3802).
fn lamp_color(color: [f32; 3]) -> [f32; 3] {
    color.map(|c| crate::vehicle_materials::srgb_to_linear(c / 255.0))
}

/// [`model_lights_faded`], each sprite with the light it belongs to (the n-th light of the
/// model, `[light_enh]` and `[light_enh_2]` in file order - the order `value_of` is asked
/// in): one light gives several sprites (its glow, star, fog halo and cone).
pub fn model_lights_owned(
    model: &Model,
    mesh_transforms: &dyn Fn(usize) -> Mat4,
    pos: DVec3,
    value_of: &dyn Fn(&str) -> f32,
    fades: &[f32],
) -> Vec<(omsi_render::Corona, usize)> {
    model_lights_owned_with_texture_dirs(model, mesh_transforms, pos, value_of, fades, &[])
}

pub(super) fn model_lights_owned_with_texture_dirs(
    model: &Model,
    mesh_transforms: &dyn Fn(usize) -> Mat4,
    pos: DVec3,
    value_of: &dyn Fn(&str) -> f32,
    fades: &[f32],
    publisher_texture_dirs: &[PathBuf],
) -> Vec<(omsi_render::Corona, usize)> {
    let mut out = Vec::new();
    let mut owners: Vec<usize> = Vec::new();
    model_lights_into(
        model,
        mesh_transforms,
        pos,
        value_of,
        fades,
        publisher_texture_dirs,
        &mut out,
        LampSource::Model(Some(&mut owners)),
    );
    out.into_iter().zip(owners).collect()
}

enum LampSource<'a> {
    Model(Option<&'a mut Vec<usize>>),
    Vehicle,
}

fn is_exterior_lamp_channel(variable: &str) -> bool {
    // The lamp tags have no interior flag. Unknown mod channels keep their authored appearance.
    omsi_script::compile::with_lower(variable.trim(), |name| {
        matches!(
            name,
            "ai_light"
                | "ai_brakelight"
                | "ai_blinker_l"
                | "ai_blinker_r"
                | "lights_abbl"
                | "lights_main"
                | "lights_fern"
                | "lights_stand"
                | "lights_brems"
                | "lights_blinker_l"
                | "lights_blinker_r"
                | "lights_rueckfahr"
                | "lights_nebel"
                | "lights_nebelschluss"
        )
    })
}

/// The sprites of a model's lights added to `out`, and with `owners` the light each of them
/// belongs to (see [`model_lights_owned`]).
fn model_lights_into(
    model: &Model,
    mesh_transforms: &dyn Fn(usize) -> Mat4,
    pos: DVec3,
    value_of: &dyn Fn(&str) -> f32,
    fades: &[f32],
    publisher_texture_dirs: &[PathBuf],
    out: &mut Vec<omsi_render::Corona>,
    source: LampSource<'_>,
) {
    let (vehicle, mut owners) = match source {
        LampSource::Model(owners) => (false, owners),
        LampSource::Vehicle => (true, None),
    };
    let base = out.len();
    let mut seq = 0usize;
    let mut li = 0usize;
    let model_dir = model.path.parent().unwrap_or(std::path::Path::new(""));
    for (i, md) in model.meshes.iter().enumerate() {
        // most meshes carry no light, and their transform is not free (every mesh of every
        // AI car, every frame)
        if md.light_enh.is_empty() && md.light_enh_2.is_empty() {
            continue;
        }
        let first_li = li;
        li += md.light_enh_2.len();
        // Dark lamps need no animated mesh pose. Find it once on the first lit lamp.
        let mut pose = None;
        // A cab-only mesh can reuse an exterior lamp's script channel.
        let exterior_mesh = vehicle && (md.viewpoint == 0 || md.viewpoint & 0b101 != 0);
        for l in &md.light_enh {
            if let Some(o) = owners.as_deref_mut() {
                o.resize(out.len() - base, seq.wrapping_sub(1));
            }
            seq += 1;
            // Omsi.exe reads a `[light_enh]` into the same lamp as a `[light_enh_2]` (0x5f2bb6,
            // a TLampensetting) and draws it alike (0x5a0068): omnidirectional, turned to the
            // viewer, its four numbers the brightness factor, the z offset, the effect bits
            // and the fade time, then its own bitmap. Drawn as a bare licht.bmp glow on the
            // lamp, the stop request lamp of the MAN NL and SD202 (`D92_Haltewunsch.bmp`,
            // 5 cm to the front) showed as a ring round its dome (#1159). (Its fade time is
            // not followed: such a lamp is on or off at once.)
            let factor = l
                .values
                .first()
                .copied()
                .filter(|f| *f > 0.0)
                .unwrap_or(1.0);
            let b = (value_of(&l.variable) * factor).clamp(0.0, 2.0);
            if !(b > 0.0) || !b.is_finite() {
                continue;
            }
            let xf = pose.get_or_insert_with(|| mesh_transforms(i));
            let p = xf.transform_point3(glam::Vec3::from(l.pos)).as_dvec3() + pos;
            let effect = l.values.get(2).map(|v| *v as i32).unwrap_or(1).clamp(0, 7) as u8;
            // (the glow is as wide as the light's size: OMSI draws its sprite half that
            // either side of the lamp)
            let glow = omsi_render::Corona {
                position: p,
                size: (l.size * 0.5).max(0.0),
                color: lamp_color(l.color),
                brightness: b,
                vehicle_lamp: exterior_mesh && is_exterior_lamp_channel(&l.variable),
                direction: glam::Vec3::ZERO,
                cone_cos: -1.0,
                rotating: 2,
                z_offset: l.values.get(1).copied().unwrap_or(0.1).max(0.0),
                flags: effect & !1,
                texture: l
                    .texture
                    .as_deref()
                    .map(|b| {
                        crate::lights::corona_texture_id_with_texture_dirs(
                            model_dir,
                            b,
                            publisher_texture_dirs,
                        )
                    })
                    .filter(|t| *t != 0)
                    .unwrap_or_else(crate::lights::glow_texture_id),
                ..Default::default()
            };
            push_lamp_sprites(out, glow, effect, l.size, (0.0, 0.0));
        }
        for (k, l) in md.light_enh_2.iter().enumerate() {
            if let Some(o) = owners.as_deref_mut() {
                o.resize(out.len() - base, seq.wrapping_sub(1));
            }
            seq += 1;
            // the fading variable: 0 dark, 1 normal, 2 double (times the factor), as far as
            // the lamp has come on or gone out (`timeconst`). A factor of 0 keeps the lamp
            // dark: St-Servan's lamp posts declare their lamps with one, 8 m above the arms
            // the map stacks up into masts, and lit they floated in the sky (#3716).
            let b = match fades.get(first_li + k) {
                Some(f) => *f,
                None => (value_of(&l.variable) * l.factor).clamp(0.0, 2.0),
            };
            if !(b > 0.0) || !b.is_finite() {
                continue;
            }
            // a light left a number short in its file (London's GarageLights.sco has one with
            // no height) reads every value after it a line along: a 120 m size, a yellow
            // colour - a glow tens of metres across. No lamp is that big (the largest in the
            // stock content is under 10 m): it is not drawn
            if l.size > MAX_LAMP_SIZE {
                continue;
            }
            let xf = pose.get_or_insert_with(|| mesh_transforms(i));
            let p = xf.transform_point3(glam::Vec3::from(l.pos)).as_dvec3() + pos;
            let dir = if l.omni {
                glam::Vec3::ZERO
            } else {
                xf.transform_vector3(glam::Vec3::from(l.dir))
                    .normalize_or_zero()
            };
            let up = xf
                .transform_vector3(glam::Vec3::from(l.up))
                .normalize_or(glam::Vec3::Z);
            let half_cos = |deg: f32| (deg.max(1.0) * 0.5).min(180.0).to_radians().cos();
            let (outer, inner) = (
                l.cone_outer.max(l.cone_inner),
                l.cone_inner.min(l.cone_outer),
            );
            let flags = l
                .values
                .first()
                .map(|v| omsi_cfg::parse_f32(v) as i32)
                .unwrap_or(0)
                .clamp(0, 7) as u8;
            let color = lamp_color(l.color);
            // the original: the glow, the light's own bitmap (else licht.bmp) as wide as its
            // size, with its star and its halo in fog (`push_lamp_sprites`)
            let glow = omsi_render::Corona {
                position: p,
                size: (l.size * 0.5).max(0.0),
                color,
                brightness: b,
                vehicle_lamp: exterior_mesh && is_exterior_lamp_channel(&l.variable),
                direction: dir,
                cone_cos: half_cos(outer),
                inner_cos: if inner > 0.0 || inner == outer {
                    half_cos(inner)
                } else {
                    -2.0
                },
                // an omnidirectional light has no face to show: it turns to the viewer
                rotating: if l.omni {
                    2
                } else {
                    l.rotating.clamp(0, 2) as u8
                },
                up,
                z_offset: l.z_offset.max(0.0),
                flags: flags & !1,
                texture: l
                    .bitmap
                    .as_deref()
                    .map(|b| {
                        crate::lights::corona_texture_id_with_texture_dirs(
                            model_dir,
                            b,
                            publisher_texture_dirs,
                        )
                    })
                    .filter(|t| *t != 0)
                    .unwrap_or_else(crate::lights::glow_texture_id),
                ..Default::default()
            };
            push_lamp_sprites(
                out,
                glow,
                flags,
                l.size,
                (
                    (outer * 0.5).to_radians(),
                    (inner.max(0.0) * 0.5).to_radians(),
                ),
            );
            // the light's cone in fog (the original: built for a directional light
            // with the cone flag whose cone angles make sense; effect bit 2 leaves it out).
            // Its size and strength follow the weather and the viewer (`lights::collect`,
            // corona.wgsl), so the raw values go along: the light's size and brightness and
            // the half cone angles in radians.
            if l.cone
                && !l.omni
                && dir.length_squared() > 0.5
                && l.cone_inner >= 0.0
                && l.cone_outer >= l.cone_inner
                && flags & 2 == 0
            {
                out.push(omsi_render::Corona {
                    position: p,
                    size: l.size,
                    color: lamp_color(l.color),
                    brightness: b,
                    direction: dir,
                    cone_cos: (l.cone_outer * 0.5).to_radians(),
                    inner_cos: (l.cone_inner * 0.5).to_radians(),
                    texture: crate::lights::cone_texture_id(),
                    beam: true,
                    ..Default::default()
                });
            }
        }
    }
    if let Some(o) = owners {
        o.resize(out.len() - base, seq.wrapping_sub(1));
    }
}

#[cfg(test)]
#[test]
fn vehicle_coronas_keep_interior_lamps_on_the_original_path() {
    let model = omsi_model::Model {
        meshes: vec![
            omsi_model::MeshDef {
                light_enh: vec![
                    omsi_model::LightEnh {
                        pos: [-0.635, 5.435, 1.288],
                        color: [255.0, 150.0, 0.0],
                        size: 0.05,
                        variable: "haltewunschlampe_all".into(),
                        values: vec![1.0, 0.05, 3.0, 0.05],
                        texture: Some("D92_Haltewunsch.bmp".into()),
                    },
                    omsi_model::LightEnh {
                        pos: [1.0, -5.0, 1.0],
                        size: 0.1,
                        variable: "AI_Brakelight".into(),
                        values: vec![1.0, 0.05, 0.0],
                        ..Default::default()
                    },
                ],
                light_enh_2: vec![omsi_model::LightEnh2 {
                    pos: [1.0, 6.0, 1.0],
                    dir: [0.0, 1.0, 0.0],
                    size: 0.2,
                    variable: "lights_abbl".into(),
                    factor: 1.0,
                    cone: true,
                    cone_outer: 60.0,
                    ..Default::default()
                }],
                ..Default::default()
            },
            omsi_model::MeshDef {
                viewpoint: 2,
                light_enh: vec![omsi_model::LightEnh {
                    size: 0.05,
                    variable: "lights_blinker_l".into(),
                    values: vec![1.0, 0.05, 2.0],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut sprites = Vec::new();
    crate::vehicle_model_lights_extend(
        &model,
        &|_| glam::Mat4::IDENTITY,
        DVec3::ZERO,
        &|_| 1.0,
        &[],
        &mut sprites,
    );
    let [
        stop_glow,
        stop_star,
        brake_glow,
        brake_halo,
        head_glow,
        head_halo,
        head_beam,
        cab_indicator,
    ] = sprites.as_slice()
    else {
        panic!("unexpected vehicle lamp sprites: {sprites:?}");
    };
    assert!(!stop_glow.vehicle_lamp && !stop_star.vehicle_lamp);
    assert!(!cab_indicator.vehicle_lamp);
    assert!(brake_glow.vehicle_lamp && brake_halo.vehicle_lamp && brake_halo.halo);
    assert!(head_glow.vehicle_lamp && head_halo.vehicle_lamp && head_halo.halo);
    assert!(head_beam.beam && !head_beam.vehicle_lamp);
}

/// The size (m) past which a `[light_enh_2]` is a damaged one, not a lamp.
const MAX_LAMP_SIZE: f32 = 50.0;

/// An object whose top stays this low (m over its foot) is no wall for a vehicle body; with
/// a `[collision_mesh]` it is a step the wheels climb (a traffic island).
pub const LOW_OBJECT: f32 = 0.3;

pub use omsi_sim::world_data::{
    BURIED_FACE, LiveGround, PAINT_LAYER, WALL_TOP_STEP, probe_tile, tile_key,
};

/// Raster resolution of the per-tile surface mask (texels per tile edge).
pub const SURFACE_RASTER: usize = 512;

impl World {
    pub(super) fn resolve_map_asset(&self, rel: &str) -> PathBuf {
        map_asset_path(&self.root, &self.map_dir, &self._publisher_mounts, rel)
    }

    pub(super) fn texture_dirs(&self, root: &Path, content_dir: &Path) -> Vec<PathBuf> {
        let mut dirs = crate::terrain_paint::texture_dirs(root, content_dir);
        insert_publisher_texture_dirs(&mut dirs, &self.publisher_texture_dirs, root);
        dirs
    }

    pub(super) fn object_texture_dirs(&self, object: &ObjectType) -> Vec<PathBuf> {
        let mut dirs = object.texture_dirs(&self.root);
        insert_publisher_texture_dirs(&mut dirs, &self.publisher_texture_dirs, &self.root);
        dirs
    }

    /// The world the simulation reads as it is now, to keep (see `omsi_sim::world_data`).
    pub fn data(&self) -> Arc<omsi_sim::world_data::WorldData> {
        self.data.snapshot()
    }

    /// Terrain height alone at world x, y (no road surfaces).
    pub fn ground_terrain(&self, x: f64, y: f64) -> Option<f64> {
        self.data.peek().ground_terrain(x, y)
    }

    /// The map's facts: its AI lists (with the chrono patches), its date and the chrono
    /// folders in force on it (changed at midnight: `set_date`).
    pub fn map(&self) -> Arc<omsi_sim::world_data::MapFacts> {
        self.data.peek().map.clone()
    }

    /// The chrono folders in force on the map's date, in order.
    pub fn chrono_dirs(&self) -> Vec<PathBuf> {
        self.data.peek().map.chrono_dirs.clone()
    }

    /// The height a vehicle put down at (x, y) stands at (see `WorldData::stand_height`).
    pub fn stand_height(&self, x: f64, y: f64, near: f64) -> Option<f64> {
        self.data.peek().stand_height(x, y, near)
    }

    /// Where entry point `ep` stands (position, heading): its object, found on the tile
    /// the entry point names (global.cfg's `[entrypoints]` record holds the index of its
    /// tile in the `[map]` list, and the place within that tile). An object of that id on
    /// another tile (a map joined from two, whose ids repeat) is not it: the record's own
    /// place is taken then.
    pub fn entry_point_place(
        &self,
        ep: &omsi_map::global::EntryPoint,
    ) -> Option<(DVec3, [f64; 3])> {
        let s = tile_size();
        let tile = usize::try_from(ep.group)
            .ok()
            .and_then(|i| self.global.raw_tiles.get(i))
            .copied();
        if let Some(t) = tile {
            if let Some(p) = self.data.peek().objects.dup(t, ep.object_id) {
                return Some(*p);
            }
        }
        let found = self.data.peek().objects.get(&ep.object_id).copied();
        let recorded = tile
            .filter(|_| ep.pos.iter().chain(ep.quat.iter()).all(|v| v.is_finite()))
            .map(|(tx, ty)| {
                let heading = (2.0 * ep.quat[1].atan2(ep.quat[3]))
                    .to_degrees()
                    .rem_euclid(360.0);
                (
                    DVec3::new(
                        tx as f64 * s + ep.pos[0],
                        ty as f64 * s + ep.pos[1],
                        ep.pos[2],
                    ),
                    [heading, 0.0, 0.0],
                )
            });
        match (found, recorded) {
            // (an object may stand a little outside its tile's square: far off only is another)
            (Some(f), Some(r)) if (f.0.truncate() - r.0.truncate()).length() > 50.0 => {
                log::info!(
                    "entry point {} \"{}\": object {} stands at ({:.0}, {:.0}), on another tile than the entry point's ({:.0}, {:.0}): the entry point's own place",
                    ep.index,
                    ep.name,
                    ep.object_id,
                    f.0.x,
                    f.0.y,
                    r.0.x,
                    r.0.y
                );
                Some(r)
            }
            (Some(f), _) => Some(f),
            (None, r) => r,
        }
    }

    /// Ground height (road surface where present, else terrain) at world x, y.
    pub fn ground_height(&self, x: f64, y: f64) -> Option<f64> {
        self.data.peek().ground_height(x, y)
    }

    /// Whether the rain is kept off the road at world (x, y, z) (see `WorldData::roofed_at`).
    pub fn roofed_at(&self, x: f64, y: f64, z: f64) -> bool {
        self.data.peek().roofed_at(x, y, z)
    }

    /// The wetness a puddle would use at world (x, y) (see `WorldData::wet_road_at`).
    pub fn wet_road_at(&self, x: f64, y: f64, wetness: f32) -> f32 {
        self.data.peek().wet_road_at(x, y, wetness)
    }

    /// The ground under a point of the outside camera's arm (see `WorldData::camera_ground`).
    pub fn camera_ground(&self, x: f64, y: f64, top: f64) -> Option<f64> {
        self.data.peek().camera_ground(x, y, top)
    }

    /// The same without hedges, fences and walls (see `WorldData::camera_bare_ground`).
    pub fn camera_bare_ground(&self, x: f64, y: f64, top: f64) -> Option<f64> {
        self.data.peek().camera_bare_ground(x, y, top)
    }

    /// Local visible road plane under a vehicle (see `WorldData::puddle_surface`).
    pub fn puddle_surface(&self, position: DVec3) -> Option<(f64, glam::Vec3)> {
        self.data.peek().puddle_surface(position)
    }

    /// The ground painting of one tile: `texture/map/<tile>.map.<layer>.dds`, one 8-bit
    /// alpha mask per `[groundtex]` above the first that the editor's brush has touched on
    /// this tile. That is how OMSI puts asphalt under a car park, cobbles on a side street
    /// or a field into the meadow without placing a single object.
    ///
    /// The mask is stored like a picture (first row = north), the terrain mesh's v runs
    /// north with y, so the rows are turned over here.
    pub(super) fn load_ground_paint(&self, tile_path: &Path) -> Vec<(usize, Image)> {
        let Some(name) = tile_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for layer in 1..self.global.ground_textures.len() {
            let path =
                omsi_cfg::resolve_path(&self.map_dir, &format!("texture/map/{name}.{layer}.dds"));
            if !omsi_cfg::vfs::is_file(&path) {
                continue;
            }
            match omsi_texture::decode_file(&path) {
                Ok(img) => {
                    let (w, h) = (img.width as usize, img.height as usize);
                    let mut rgba = vec![0u8; w * h * 4];
                    for j in 0..h {
                        let src = &img.rgba[(h - 1 - j) * w * 4..][..w * 4];
                        rgba[j * w * 4..][..w * 4].copy_from_slice(src);
                    }
                    out.push((
                        layer,
                        Image {
                            width: img.width,
                            height: img.height,
                            rgba,
                            has_alpha: true,
                        },
                    ));
                }
                Err(e) => log::warn!("ground paint {}: {e}", path.display()),
            }
        }
        out
    }

    /// Height for somebody on foot (see `WorldData::walk_height`).
    pub fn walk_height(&self, x: f64, y: f64) -> Option<f64> {
        self.data.peek().walk_height(x, y)
    }

    /// The floor under somebody at height `near` at (x, y) (see `WorldData::walk_height_near`).
    pub fn walk_height_near(&self, x: f64, y: f64, near: f64) -> Option<f64> {
        self.data.peek().walk_height_near(x, y, near)
    }

    /// [`World::walk_height_near`] that also sees faces up to `reach` over `near` (see
    /// `WorldData::walk_height_reach`).
    pub fn walk_height_reach(&self, x: f64, y: f64, near: f64, reach: f64) -> Option<f64> {
        self.data.peek().walk_height_reach(x, y, near, reach)
    }

    /// The clock a scenery script starts on: the simulation's, else the run's start.
    pub fn script_clock(&self) -> omsi_sim::SimClock {
        self.timetable_boards
            .lock()
            .clock
            .clone()
            .unwrap_or_else(|| self.start_clock.lock().clone())
    }
}

pub(super) fn map_asset_path(
    root: &Path,
    map_dir: &Path,
    mounts: &omsi_cfg::publisher::DependencyMounts,
    rel: &str,
) -> PathBuf {
    mounts
        .resolve_map_alias(map_dir, rel)
        .unwrap_or_else(|| omsi_cfg::resolve_path(root, rel))
}

pub(super) fn insert_publisher_texture_dirs(
    dirs: &mut Vec<PathBuf>,
    publisher_texture_dirs: &[PathBuf],
    root: &Path,
) {
    if publisher_texture_dirs.is_empty() {
        return;
    }
    let global = omsi_cfg::resolve_path(root, "Texture");
    let at = dirs
        .iter()
        .position(|dir| *dir == global)
        .unwrap_or(dirs.len());
    dirs.splice(at..at, publisher_texture_dirs.iter().cloned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_particle_object_rests_only_where_its_emitters_send_nothing_off() {
        let mut def = omsi_model::ParticleSystemDef::from_smoke(&vec!["1".to_string(); 19]);
        (def.pos, def.calc_dist) = ([0.0, 30.0, 0.0], 200.0);
        let set = omsi_sim::particles::ParticleSet::new(vec![def], 1);
        let mut o = ParticleObject::new(1, DVec3::ZERO, Mat4::IDENTITY, set);
        // (230 m from the object, but 200 m from its emitter)
        assert!(!o.at_rest(DVec3::new(0.0, 230.0, 0.0)));
        assert!(o.at_rest(DVec3::new(0.0, 232.0, 0.0)));
        for _ in 0..60 {
            o.set.update(1.0 / 30.0, o.pos, o.rot, &|_| 0.0);
        }
        assert!(o.set.particles().count() > 0);
        assert!(!o.at_rest(DVec3::new(0.0, 5000.0, 0.0)));
    }

    #[test]
    fn only_rockets_that_burst_in_light_are_fireworks() {
        let object = |defs| {
            let set = omsi_sim::particles::ParticleSet::new(defs, 1);
            ParticleObject::new(1, DVec3::ZERO, Mat4::IDENTITY, set)
        };
        let smoke = omsi_model::ParticleSystemDef::from_smoke(&vec!["1".to_string(); 19]);
        let mut flame = smoke.clone();
        flame.emissive = true;
        let mut burst = flame.clone();
        burst.burst = Some(Default::default());
        burst.attach = Some((0, 1));
        assert!(!object(vec![smoke.clone()]).fireworks, "a chimney");
        assert!(
            !object(vec![flame.clone(), smoke.clone()]).fireworks,
            "a flame"
        );
        assert!(object(vec![smoke, burst]).fireworks);
    }
}
