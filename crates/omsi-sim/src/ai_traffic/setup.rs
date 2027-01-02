//! Making the traffic of its parts: the network, the random traffic's types, the light
//! programs (see omsi-app's `traffic::setup` for taking them from the loaded world).

use super::*;

/// The `OMSI_TRACE_AI` file, with its header written.
pub fn open_trace() -> Option<std::io::BufWriter<std::fs::File>> {
    use std::io::Write;
    let path = omsi_cfg::flags::OMSI_TRACE_AI.os()?;
    let mut f = std::io::BufWriter::new(
        std::fs::File::create(path)
            .map_err(|e| log::warn!("OMSI_TRACE_AI: {e}"))
            .ok()?,
    );
    writeln!(f, "t,id,type,x,y,z,heading,pitch,bank,steer,speed,lane,s,blinker,turn,lane_heading,lateral,at_station,acc,yielding,light_hold,passing,front,rear,half_width,scheduled,why,why_gap,phase,lane_z").ok()?;
    Some(f)
}

/// Tiles by their grid position.
pub type Tiles = Vec<(i32, i32)>;

/// The random traffic's vehicle types (with weight, the lanes they run on and their group),
/// its groups with their density curves and the paths' density rules for them.
pub struct RandomTypes {
    pub types: Vec<(Arc<VehicleType>, f32, LaneKind, usize)>,
    pub groups: Vec<omsi_map::ailists::UnschedGroup>,
    pub group_curves: bool,
    pub group_uvg: Vec<Option<usize>>,
    pub uvg_defaults: Vec<i32>,
}

impl TrafficSim {
    /// Make the population deterministic for a LAN room.  The room's session id is
    /// shared by the host and every client, so the same map/time produces the same
    /// initial cars instead of each process inventing a different world.
    pub fn set_lan_seed(&mut self, seed: u64) {
        self.rng = seed | 1;
        self.scheme_salt = seed;
        self.speed_cameras.seed = seed | 1;
        self.mood = Default::default();
        self.scheme_sets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn ai_schemes(&self, ty: &VehicleType) -> Vec<usize> {
        let mut sets = self.scheme_sets.lock().unwrap_or_else(|e| e.into_inner());
        sets.entry(ty.def.path.clone())
            .or_insert_with(|| {
                let parts: Vec<String> = ty
                    .def
                    .path
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                    .collect();
                let from = parts
                    .iter()
                    .rposition(|p| p == "vehicles")
                    .unwrap_or(parts.len().saturating_sub(1));
                let fnv = parts[from..]
                    .join("/")
                    .bytes()
                    .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
                    });
                let drawn = ty.traffic_schemes();
                spread_schemes(drawn.len(), omsi_script::mix_seed(self.scheme_salt ^ fnv))
                    .into_iter()
                    .map(|i| drawn[i])
                    .collect()
            })
            .clone()
    }

    /// The random traffic's paint for `ty`, drawn by `pick`: never the paint the player's own
    /// bus of that file shows (#3477) - the next one the traffic draws, or the draw itself
    /// when every paint it draws is the player's.
    pub fn ai_scheme(&self, ty: &VehicleType, pick: u64) -> Option<usize> {
        let set = self.ai_schemes(ty);
        if set.is_empty() {
            return None;
        }
        let at = (pick % set.len() as u64) as usize;
        if let Some(mine) = self.player_livery.as_ref().filter(|p| p.is_bus_of(ty)) {
            for step in 0..set.len() {
                let i = set[(at + step) % set.len()];
                let name = ty
                    .paint_schemes
                    .get(i)
                    .map(|s| s.name.as_str())
                    .unwrap_or("");
                if !mine.is_paint(name) {
                    return Some(i);
                }
            }
        }
        Some(set[at])
    }

    /// Tell the traffic what the bus the player drives shows (`omsi_sim::livery`); None when
    /// there is none (on foot, or no traffic). The AI's random buses of that file take another
    /// paint, number and plate from then on (#3477).
    pub fn set_player_livery(&mut self, livery: Option<crate::livery::PlayerLivery>) {
        self.player_livery = livery;
    }

    /// The traffic made of its parts: the linked network, the random traffic's types,
    /// the light programs (and which crossing object has which), the parked cars and
    /// tiles the network came from, the map's density curve and the options' share of
    /// random traffic and number of timetable vehicles. Nothing in it needs a world or a
    /// GPU (see `Traffic::new`).
    #[allow(clippy::too_many_arguments)]
    pub fn assemble(
        root: &Path,
        net: Network,
        random: RandomTypes,
        lights: Vec<TrafficLightController>,
        controller_of_object: HashMap<i64, usize>,
        (parked_cars, lane_tiles): (Vec<(DVec3, f64)>, Tiles),
        density_curve: Vec<(f32, f32)>,
        (unsched_factor, max_scheduled): (f32, u32),
        target: usize,
    ) -> TrafficSim {
        let RandomTypes {
            types,
            groups,
            group_curves,
            group_uvg,
            uvg_defaults,
        } = random;
        let parked: HashMap<usize, Vec<(f32, f32)>> = HashMap::new();
        let light_log = omsi_cfg::flags::OMSI_DEBUG_LIGHTS.var().map(String::from);
        let light_prev = lights.iter().map(|c| vec![-100; c.lights.len()]).collect();
        let lanes = 0..net.lanes.len();
        let mut t = TrafficSim {
            net,
            lane_closures: Default::default(),
            incidents: Default::default(),
            street_weight: 0.0,
            parked,
            parked_waiting: Vec::new(),
            drive_through_parked: false,
            yield_out_lane_change: omsi_cfg::flags::OMSI_AI_YIELD_OUT_CHANGE.is_set(),
            laws: Default::default(),
            lane_tiles: lane_tiles.into_iter().collect(),
            lanes_generation: 0,
            types,
            groups,
            group_curves,
            extended: Vec::new(),
            group_uvg,
            uvg_defaults: Arc::new(uvg_defaults),
            cars: Vec::new(),
            trolley_wires: None,
            dormant: Vec::new(),
            dormant_age: HashMap::new(),
            dormant_stuck: HashMap::new(),
            dormant_time: 0.0,
            lane_weight_sums: (0, Vec::new()),
            // the session's own traffic (as the scripts' `random`, see
            // `omsi_script::set_session_seed`): which cars come, where and when differs from
            // session to session as in OMSI, and OMSI_SEED=n repeats one exactly. Without a
            // session seed (tests, tools) always the same. A LAN room sets its own after
            // (`set_lan_seed`).
            rng: omsi_script::session_seed()
                .map(|s| omsi_script::mix_seed(s ^ 0x7472_6166_6669_6321) | 1)
                .unwrap_or(0x9E37_79B9_7F4A_7C15),
            scheme_salt: omsi_script::session_seed().unwrap_or(0),
            scheme_sets: Default::default(),
            player_livery: None,
            target,
            lights_only: false,
            spawn_radius: BASE_SPAWN_RADIUS,
            time: 0.0,
            time_rest: 0.0,
            camera: None,
            lights,
            controller_of_object,
            trailer_types: HashMap::new(),
            coupled_chains: HashMap::new(),
            root: root.to_path_buf(),
            held_at_red: 0,
            joiners: Vec::new(),
            stop_wishes: None,
            bus_loads: hashbrown::HashMap::new(),
            passenger_weight: crate::people::PassengerWeight::Off,
            player_still: 0.0,
            player_at_stop: false,
            since_player_at_stop: f32::MAX,
            day_time: 0.0,
            time_scale: 1.0,
            weekday: 0,
            holidays: (false, false),
            night: false,
            daylight: None,
            next_id: 1,
            last_overtaker: None,
            first_turner: None,
            first_red: None,
            first_yield: None,
            first_passer: None,
            density_curve,
            player_density_curve: Vec::new(),
            unsched_factor,
            varied_days: false,
            mood: crate::day_mood::DayMood::of_session(),
            wet: false,
            max_scheduled,
            early_waits: Default::default(),
            queue_styles: false,
            reaction_factor: 1.0,
            honk_factor: 1.0,
            recklessness: 0.0,
            cyclists: Default::default(),
            overtaking: Default::default(),
            drivers_greet: false,
            greeting_flash: Default::default(),
            no_timetable_buses: false,
            viewer: None,
            aboard: None,
            road_ended: None,
            occluders: None,
            walkers: Vec::new(),
            people: Vec::new(),
            initial: true,
            last_dt: 0.0,
            lamp_dt: 0.0,
            trace: open_trace(),
            logged_hard: Default::default(),
            light_log,
            light_prev,
            debug_population: omsi_cfg::flags::OMSI_DEBUG_POPULATION.is_set(),
            framed_spawns: Vec::new(),
            player: None,
            player_priority: false,
            other_priority: Default::default(),
            emergency: Default::default(),
            player_turn: 0.0,
            player_blinker: 0,
            player_asker: Asker::PLAYER,
            player_rail: None,
            player_tail: Vec::new(),
            blocks: Default::default(),
            switch_board: Default::default(),
            signal_routes: Default::default(),
            player_signal_age: f32::MAX,
            player_signalling: 0.0,
            others_signal: HashMap::new(),
            pulling_out: Vec::new(),
            player_beam_on: 0.0,
            thanks: Default::default(),
            player_waved: 0.0,
            double_parking: 0.0,
            police: Default::default(),
            speed_cameras: Default::default(),
            horns: Default::default(),
            horn_heard: 0,
            honks_now: Vec::new(),
            way_users: Vec::new(),
            others: Vec::new(),
            other_blinkers: HashMap::new(),
            tick_split: [0.0; 3],
            frame_split: [0.0; 3],
            others_still: HashMap::new(),
            geo_prev: Vec::new(),
            index_of: HashMap::new(),
            frames_buf: Vec::new(),
            order_buf: Vec::new(),
            pull_out_rooms: HashMap::new(),
            removed_scheduled: Vec::new(),
            twinned: Default::default(),
            keep_clear: Vec::new(),
            mirror: false,
            count_near: None,
            lan_centers: Vec::new(),
            lan_eyes: Vec::new(),
            retired: Vec::new(),
            accident: Default::default(),
            honked: Vec::new(),
            stats: stats::TrafficStats::from_env(),
            scenery_through: Vec::new(),
            sim_accum: 0.0,
            scripts_due: true,
            step_scripts: true,
            frame_alpha: 1.0,
            poses: Default::default(),
            replayed: Default::default(),
            replayed_only: false,
            change_claims: Vec::new(),
            scenery_probe: None,
            others_now: Vec::new(),
            berths: Default::default(),
            removals: [0; Removal::COUNT],
            admission: Default::default(),
        };
        // (the lanes' spawn density from what the map makes of each group, and the weight of
        // the street lanes with it)
        t.set_spawn_densities(lanes.clone());
        t.street_weight = t.net.lanes.iter().filter_map(street_lane_weight).sum();
        t.sort_parked(parked_cars, lanes);
        t
    }
}
