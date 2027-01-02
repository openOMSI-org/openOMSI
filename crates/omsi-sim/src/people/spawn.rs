//! People coming and going: making somebody (`spawn`), taking them away, the pool they
//! are counted against, and the setting up of `PeopleSim`.

use super::*;

/// How far the player can see somebody standing (`seen`).
const SEEN_REACH: f64 = 230.0;
/// From this far off a new stroller may walk in even where the player looks: a person is
/// about a hundredth of the picture's height there. On a long straight street everything
/// ahead is in view, and with nobody let in there the pavements ahead stayed empty.
pub(super) const STROLL_IN_VIEW: f64 = 150.0;

fn select_spawn_variants(
    variants: &[usize],
    start_index: usize,
    near: &[(usize, usize)],
    type_key: usize,
    weather_variant: Option<usize>,
) -> (usize, usize, bool) {
    let everyday_variant = (0..variants.len())
        .map(|k| variants[(start_index + k) % variants.len()])
        .find(|variant| !near.contains(&(type_key, *variant)))
        .unwrap_or(variants[start_index]);
    let variant = weather_variant.unwrap_or(everyday_variant);
    (
        variant,
        everyday_variant,
        !near.contains(&(type_key, variant)),
    )
}

/// What a new person wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dress {
    /// The weather's; under them the everyday clothes given (a person of another player's
    /// game wears what they wear there), else any.
    ForWeather(Option<usize>),
    /// The figure's own first clothes: a player, who looks the same in every game.
    Player,
}

#[cfg(test)]
#[path = "avatar_clothing_tests.rs"]
mod avatar_clothing_tests;

/// The people's stream of the session with `seed`; without one (tests, tools) always the same.
pub(super) fn session_rng(seed: Option<u64>) -> u64 {
    seed.map(|s| omsi_script::mix_seed(s ^ 0x7061_7373_656e_6772) | 1)
        .unwrap_or(0x1234_5678_9ABC_DEF1)
}

impl PeopleSim {
    /// LAN uses the room id as the shared source of randomness.  This keeps the
    /// initial pedestrian selection and their generated identities identical on
    /// the host and clients; subsequent movement remains simulation-local.
    pub fn set_lan_seed(&mut self, seed: u64) {
        self.rng = (seed ^ 0xA5A5_5A5A_1F2E_3D4C) as u64 | 1;
        self.mood = Default::default();
    }

    /// `configured_people`: the `ai_max_humans` setting (see `max_people`).
    pub fn new(root: &Path, configured_people: usize) -> PeopleSim {
        let mut types = Vec::new();
        // `Humans/<group>/*.hum` of every content root (an installed map or mod brings its
        // own people); a file of the same group and name higher up replaces the stock one
        let mut roots = omsi_cfg::content_dirs("Humans");
        if roots.is_empty() {
            roots.push(root.join("Humans"));
        }
        // (group, file name, path), sorted by group and name as the single folder used to be
        let mut found: Vec<(std::ffi::OsString, std::ffi::OsString, std::path::PathBuf)> =
            Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for r in &roots {
            for (group, is_dir) in omsi_cfg::vfs::list_dir(r).unwrap_or_default() {
                if !is_dir {
                    continue;
                }
                let d = r.join(&group);
                for (n, _) in omsi_cfg::vfs::list_dir(&d).unwrap_or_default() {
                    let lower = n.to_string_lossy().to_ascii_lowercase();
                    if !lower.ends_with(".hum") || lower.contains("driver") {
                        continue;
                    }
                    if seen.insert(format!(
                        "{}/{lower}",
                        group.to_string_lossy().to_ascii_lowercase()
                    )) {
                        found.push((group.clone(), n.clone(), d.join(&n)));
                    }
                }
            }
        }
        found.sort();
        let files: Vec<std::path::PathBuf> = found.into_iter().map(|(_, _, p)| p).collect();
        for f in files {
            match HumanType::load(&f) {
                Ok(t) => types.push(Arc::new(t)),
                Err(e) => log::warn!("human {}: {e:#}", f.display()),
            }
        }
        log::info!("humans: {} types", types.len());
        if omsi_cfg::flags::OMSI_DEBUG_HUMANS.is_set() {
            for t in &types {
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for m in &t.meshes {
                    for v in &m.data.positions {
                        lo = lo.min(v.z);
                        hi = hi.max(v.z);
                    }
                }
                log::info!(
                    "  {} z {lo:.2}..{hi:.2}",
                    t.def.path.file_name().unwrap_or_default().to_string_lossy()
                );
            }
        }
        let people_limit = bounded_people_limit(configured_people);
        if people_limit != configured_people {
            log::warn!(
                "human pool limit {configured_people} adjusted to {people_limit} for safe spawning"
            );
        }
        PeopleSim {
            pool_types: types.len(),
            types,
            people: Vec::new(),
            clothing_conditions: ClothingConditions::default(),
            clothing_wanted: None,
            clothing_dirty: false,
            clothing_known: false,
            rng: session_rng(omsi_script::session_seed()),
            next_id: 1,
            time: 0.0,
            wall_cells: HashMap::new(),
            wall_key: (0, 0, 0, 0.0),
            cabins: HashMap::new(),
            player_cabin: None,
            player_next_stop: None,
            alightings: None,
            player_passes_first: false,
            seats: HashMap::new(),
            stops: HashMap::new(),
            odometer: HashMap::new(),
            bus_numbers: 0,
            pax_req: HashMap::new(),
            pax_busy: HashMap::new(),
            pax_places: HashMap::new(),
            desk_busy: None,
            pardons: 0,
            pardon_max: 0,
            shut_doors: Default::default(),
            door_knocks: Default::default(),
            cries: Vec::new(),
            missed_stop: Default::default(),
            started: false,
            strolling: false,
            ped: None,
            bodies: BodyOps::default(),
            served_stop: None,
            ai_visits: HashMap::new(),
            ai_riders_due: HashMap::new(),
            last_door_open: HashMap::new(),
            runner_rolls: HashMap::new(),
            holds: Vec::new(),
            ai_requests: Vec::new(),
            tickets: None,
            request: None,
            paid: None,
            change_due: None,
            money: None,
            under_bus: hashbrown::HashSet::new(),
            stop_request: false,
            ai_stop_requests: Vec::new(),
            pram_request: false,
            ai_pram_requests: Vec::new(),
            ramp_request: Vec::new(),
            ai_ramp_requests: Vec::new(),
            tip_up_held: HashMap::new(),
            tickets_sold: 0,
            ticket_cash: 0.0,
            sales: Vec::new(),
            ticket_hook: false,
            ticket_asks: Vec::new(),
            boarded: 0,
            served: 0,
            stepped_in: 0,
            content: 0,
            upset: 0,
            ticket_requests: 0,
            ticket_points: 0,
            sale_events: Vec::new(),
            entry_req: Vec::new(),
            exit_req: Vec::new(),
            entry_busy: Vec::new(),
            exit_busy: Vec::new(),
            footfalls: Vec::new(),
            density: 1.0,
            lan_population_boost: 1.0,
            varied_days: false,
            mood: crate::day_mood::DayMood::of_session(),
            today: Default::default(),
            wet: false,
            time_of_day: 12.0 * 3600.0,
            delay: 0.0,
            root: root.to_path_buf(),
            voice_lines: Vec::new(),
            voice_said: HashMap::new(),
            voices: 0,
            last_chat: -1e9,
            avatars: HashMap::new(),
            avatar_cmds: HashMap::new(),
            avatar_hidden: HashMap::new(),
            manual_door_requests: HashMap::new(),
            last_buses: Arc::new(Vec::new()),
            avatar_only: false,
            driver_away: false,
            stop_targets: None,
            due_dests: None,
            due_at: f64::NEG_INFINITY,
            stop_names: None,
            stop_target_objects: None,
            dialog: None,
            duty: None,
            ticket_inspection: Default::default(),
            stamped: Vec::new(),
            pedestrians: 14,
            max_people: people_limit,
            stroll_timer: 0.0,
            defer_populate: false,
            sway: Default::default(),
            demand: Default::default(),
            events: Default::default(),
            lost: Default::default(),
            loud: Default::default(),
            talk: Default::default(),
            school: Default::default(),
            questions: Default::default(),
            exact_fare: true,
            payment: None,
            card_sale: false,
            cash_till: false,
            late_tolerance: crate::people::model::LATE_TOLERANCE,
            stamp_reject: 0.0,
            horn_heard: None,
            rooms: 0,
            room_clock: 0.0,
            free_drive_fill: crate::people::free_drive::FreeDriveFill::Auto,
            transfer_percent: 0.0,
            visual_hailing: false,
            resting_buses: HashSet::new(),
            hail_requests_only: false,
            stops_anyway: HashMap::new(),
            duty_stops_anyway: None,
            belongings: false,
            visual_full_bus_reaction: false,
            bad_driving: true,
            sign_only: false,
            ask_early: false,
            ride_back: false,
            aisle_room: false,
            asides: 0,
            entry_doors: Default::default(),
            no_ticket: false,
            conductor: false,
            fares_no_ticket: 0,
            board_when_stopped: false,
            board_at_standstill: false,
            boarding: "auto".into(),
            rear_door_boarding: false,
            left_shut: HashMap::new(),
            stand_chance: 0.05,
            seat_look: 0.0,
            short_rides_stand: false,
            give_ticket: false,
            stand_near_stop: false,
            ticket_key: "T".into(),
            eye: None,
            center: DVec3::ZERO,
            message: None,
            tick_stats: (0, 0.0, 0.0),
            tick_stages: Vec::new(),
            bus_motion: HashMap::new(),
            map_humans_done: false,
            own_figures: Default::default(),
            tiles_seen: 0,
            mirror: false,
            lan_centers: Vec::new(),
            players_only: false,
            remote_now: Vec::new(),
            placed_now: Vec::new(),
            claims_out: Vec::new(),
            claimed: HashMap::new(),
            player_takes_on: false,
            player_arrival: Arrival::default(),
            handed_from: 0.0,
            mirror_wait: HashMap::new(),
            mirror_dest: HashMap::new(),
            comfort: RideComfort::default(),
            handed: Vec::new(),
            remote_at: Vec::new(),
            walkers_at: Vec::new(),
            remote_stood: Default::default(),
            scratch: Default::default(),
            stage_stats: Default::default(),
        }
    }

    /// The map's tiles changed: a stop gone with its tile takes the people waiting there
    /// with it; a stop nobody waits at is set up again with what its tiles hold now (its
    /// waiting places come with the objects round it, sub_620c0c).
    pub fn tiles_changed(&mut self, world: &dyn World) {
        let present: HashSet<i64> = world.bus_stops().iter().map(|s| s.0).collect();
        let bound = |st: &State| -> Option<i64> {
            match st {
                State::Pax(p) if p.inside.is_none() => p.stop,
                _ => None,
            }
        };
        let used: HashSet<i64> = self.people.iter().filter_map(|p| bound(&p.state)).collect();
        let gone: Vec<i64> = self
            .stops
            .keys()
            .copied()
            .filter(|id| !present.contains(id))
            .collect();
        let mut removed = 0usize;
        for i in (0..self.people.len()).rev() {
            let p = &self.people[i];
            let lost_stop = bound(&p.state).is_some_and(|s| gone.contains(&s));
            let lost_ground = p.place == Place::Ground
                && p.puppet.is_none()
                && !world.has_ground(p.position.x, p.position.y);
            if lost_stop || lost_ground {
                self.release(i);
                let p = self.people.swap_remove(i);
                if debug_pax() {
                    log::info!(
                        "t={:.1} pax {} taken away with its tile ({})",
                        self.time,
                        p.label(),
                        p.state.name()
                    );
                }
                self.retire(&p);
                removed += 1;
            }
        }
        for id in &gone {
            self.stops.remove(id);
        }
        let idle: Vec<i64> = self
            .stops
            .keys()
            .copied()
            .filter(|id| !used.contains(id))
            .collect();
        let rebuilt = idle.len();
        for id in idle {
            self.stops.remove(&id);
        }
        if debug_pax()
            || (omsi_cfg::flags::OMSI_PROFILE.is_set() && (removed > 0 || !gone.is_empty()))
        {
            log::info!(
                "people: tiles changed: {} stops gone, {rebuilt} set up again, {removed} people taken away",
                gone.len()
            );
        }
    }

    /// `limited`: said only when the same file has not been said for 10 s (greetings and
    /// complaints; the ticket asked for, "thanks" and the missing change always are).
    pub fn say_ex(&mut self, i: usize, name: &str, limited: bool) {
        self.say_line(i, name, limited, name.starts_with("Ticket_"));
    }

    /// The voice file of line `name` for person `i`: `<voice path>/<the .hum's voice>/
    /// <name>.wav`, where there is one.
    pub fn voice_file(&self, i: usize, name: &str) -> Option<std::path::PathBuf> {
        // (without a `[voicepath]` the pack's own folder: Berlin_1 and Berlin_86 carry the
        // voices themselves and name no path; the later packs point at theirs)
        let base = self.tickets.as_ref().and_then(|t| match &t.voice_path {
            Some(vp) if !vp.trim().is_empty() => {
                Some(omsi_cfg::resolve_path(&self.root, vp.trim()))
            }
            _ => t.path.parent().map(|p| p.to_path_buf()),
        })?;
        let voice = self.people[i].ty.def.voice.trim();
        if voice.is_empty() {
            return None;
        }
        let dir = omsi_cfg::resolve_path(&base, voice);
        let path = omsi_cfg::resolve_path(&dir, &format!("{name}.wav"));
        omsi_cfg::vfs::is_file(&path).then_some(path)
    }

    /// `say_ex`; `ticket`: the line is the ticket asked for (said whatever the voices
    /// setting but "nothing").
    pub fn say_line(&mut self, i: usize, name: &str, limited: bool, ticket: bool) {
        // (what the riders of the player's bus say is shown as well, as OMSI's dialog hints
        // do - whatever the voices setting, and with no voice files: #1806)
        if self.pax(i).is_some_and(|p| p.bus == Some(BusId::Player)) {
            self.dialog = Some(name.to_string());
            self.talk.complained(self.people[i].id, name, self.time);
        }
        // the player may have silenced them (settings), all but the ticket they ask for
        match self.voices {
            2 => return,
            1 if !ticket => return,
            _ => {}
        }
        // Greetings and complaints: one at a time for the whole bus. OMSI only keeps
        // the same file from being said twice within 10 s, and with a dozen people
        // boarding every other one said hello - the saloon never stopped talking, which
        // is not how the original sounds: a few words now and then.
        if limited && self.time - self.last_chat < CHAT_PAUSE && self.time >= self.last_chat {
            return;
        }
        let Some(path) = self.voice_file(i, name) else {
            return;
        };
        if limited {
            if let Some(&t) = self.voice_said.get(&path) {
                if self.time - t < 10.0 && self.time >= t {
                    return;
                }
            }
        }
        self.voice_said.insert(path.clone(), self.time);
        if limited {
            self.last_chat = self.time;
        }
        if debug_pax() {
            log::info!(
                "t={:.1} pax {} says {name}",
                self.time,
                self.people[i].label()
            );
        }
        self.voice_lines.push(VoiceLine {
            position: self.people[i].position + DVec3::new(0.0, 0.0, 1.6),
            speaker: self.people[i].id,
            own_bus: self.people[i].inside(BusId::Player),
            path,
        });
    }

    pub fn rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn rand_f(&mut self) -> f64 {
        (self.rand() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Whether the player could see somebody standing at `p`.
    pub fn seen(&self, p: DVec3) -> bool {
        match self.eye {
            None => (p - self.center).length() < 150.0,
            Some(e) => {
                let d = p + DVec3::Z * 0.9 - e.pos;
                let dist = d.length();
                if dist > SEEN_REACH {
                    return false;
                }
                dist < 3.0 || d.dot(e.fwd) / dist > e.cos_half
            }
        }
    }

    /// Whether the player would notice a stroller put down at `p`: in view, and near enough
    /// to make out. Until the first strollers are out nobody has seen the street without them.
    pub fn stroller_noticed(&self, p: DVec3) -> bool {
        let from = self.eye.map_or(self.center, |e| e.pos);
        self.strolling && self.seen(p) && (p - from).length() < STROLL_IN_VIEW
    }

    /// Could another LAN player see somebody standing at `p` (host)? Their view is not known
    /// here, only where they are: within the distance `seen` reaches. A dedicated server's own
    /// `seen` is its camera, where nobody plays: the people it took for the pool vanished in
    /// front of the players, passengers who had just stepped off a bus among them.
    pub fn near_a_lan_player(&self, p: DVec3) -> bool {
        self.lan_centers
            .iter()
            .any(|c| (p - *c).length() < SEEN_REACH)
    }

    /// The people of OMSI's pool there are now (everybody but avatars and other players'
    /// people mirrored here).
    pub fn pool_used(&self) -> usize {
        self.people
            .iter()
            .filter(|p| p.puppet.is_none() && !p.remote)
            .count()
    }

    /// Somebody walking the street whom nobody sees, who may be taken for a stop (not one put
    /// out to run for a bus, see `runners`).
    pub(super) fn free_for_a_stop(&self, p: &Person) -> bool {
        p.puppet.is_none()
            && !p.remote
            && matches!(
                p.state,
                State::Strolling(_) | State::Standing | State::Leaving { .. }
            )
            && !self.seen(p.position)
            && !self.near_a_lan_player(p.position)
            && !self.put_out(p.id)
    }

    /// Room in the pool for one more person; when it is full somebody walking the street out
    /// of sight is taken for it, as Omsi.exe takes a task-8 person for a stop (0x61bd44).
    pub fn pool_room(&mut self) -> bool {
        if self.pool_used() < bounded_people_limit(self.max_people) {
            return true;
        }
        let free = (0..self.people.len()).find(|&i| self.free_for_a_stop(&self.people[i]));
        match free {
            Some(i) => {
                self.release(i);
                let p = self.people.swap_remove(i);
                self.retire(&p);
                self.pool_used() < bounded_people_limit(self.max_people)
            }
            None => false,
        }
    }

    /// The key [`Self::cabins`] keeps the cabin of `v` under: its parts' files and which of
    /// them are turned round.
    pub fn cabin_key_of(v: &VehicleInstance) -> Vec<(PathBuf, bool)> {
        cabin_key(&train_parts(v))
            .into_iter()
            .map(|(p, t)| (p.to_path_buf(), t))
            .collect()
    }

    /// [`Self::cabin_for`] where it was made already (None also where it is not yet).
    pub fn cabin_made(&self, v: &VehicleInstance) -> Option<Arc<Cabin>> {
        let parts = train_parts(v);
        let key = cabin_key(&parts);
        self.cabins.get(&CabinKey(&key)).cloned().flatten()
    }

    /// The cabin of a vehicle with the parts coupled behind it.
    pub fn cabin_for(&mut self, v: &VehicleInstance) -> Option<Arc<Cabin>> {
        let parts = train_parts(v);
        // (looked up by the parts' paths as they are: asked a few times a bus a frame, the
        // key was copied path by path for each question)
        let borrowed = cabin_key(&parts);
        if let Some(c) = self.cabins.get(&CabinKey(&borrowed)) {
            return c.clone();
        }
        let key: Vec<(PathBuf, bool)> = borrowed
            .iter()
            .map(|(p, t)| (p.to_path_buf(), *t))
            .collect();
        let cabin = Cabin::load_train(&parts).map(|mut cabin| {
            // the vocabulary the bus already speaks, and recognition of a
            // complete system where nothing is declared (once: cached here)
            let types: Vec<&crate::VehicleType> = std::iter::once(&*v.ty)
                .chain(v.trailers.iter().map(|t| &*t.ty))
                .collect();
            let signals = super::access_signals::detect(&types);
            let declared =
                super::cabin::declared_accessible(types.iter().map(|ty| &ty.def.accessible));
            let ramp_declared = types.iter().any(|ty| ty.def.accessible_ramp.is_some());
            let name =
                v.ty.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
            cabin.apply_access_signals(signals, declared, ramp_declared, &name);
            Arc::new(cabin)
        });
        if let Some(c) = cabin.as_ref().filter(|c| c.parts.len() > 1) {
            log::info!(
                "passenger cabin of {}: {} sections joined ({} places, {} entries, {} exits, {} path points)",
                v.ty.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
                c.parts.len(),
                c.seats.len(),
                c.entries.len(),
                c.exits.len(),
                c.graph.points.len()
            );
        }
        self.cabins.insert(key, cabin.clone());
        cabin
    }

    /// Seats of the player's bus from its `[passengercabin]`, and the engine's side of the
    /// ticket printer: `GivenTicket` is -1 until the driver hands a ticket over (the stock
    /// `Ticketprinter.osc` never sets it, OMSI starts it at -1 - left at 0 the first
    /// passenger took ticket 0 without the driver doing anything).
    pub fn set_cabin(&mut self, vehicle: &mut VehicleInstance) {
        vehicle.set_engine_var("GivenTicket", -1.0);
        self.door_knocks = Default::default();
        match self.cabin_for(vehicle) {
            Some(c) => {
                log::info!(
                    "passenger cabin: {} places ({} seats), {} entries, {} exits, {} path points, desk {:?}",
                    c.seats.len(),
                    c.seats.iter().filter(|s| s.seated).count(),
                    c.entries.len(),
                    c.exits.len(),
                    c.graph.points.len(),
                    c.desk.map(|d| d.0)
                );
                if debug_pax() {
                    for (i, e) in c.entries.iter().enumerate() {
                        log::info!(
                            "  entry {i}: inside {:?} wait {:?} sells {}",
                            e.inside,
                            e.wait,
                            e.sells
                        );
                    }
                    for (i, e) in c.exits.iter().enumerate() {
                        log::info!("  exit {i}: inside {:?} wait {:?}", e.inside, e.wait);
                    }
                    for (i, s) in c.seats.iter().enumerate() {
                        log::info!(
                            "  seat {i}: pos {:?} floor {:?} rot {:.0} seated {}{}{}",
                            s.pos,
                            s.floor,
                            s.rot,
                            s.seated,
                            s.switch_var
                                .as_ref()
                                .map(|n| format!(" switched by {n} ({:?})", vehicle.var(n)))
                                .unwrap_or_default(),
                            s.taken_var
                                .as_ref()
                                .map(|n| format!(" occupancy into {n}"))
                                .unwrap_or_default()
                        );
                    }
                }
                self.seats.insert(BusId::Player, vec![false; c.seats.len()]);
                self.entry_req = vec![false; c.entries.len().max(1)];
                self.exit_req = vec![false; c.exits.len().max(1)];
                self.entry_busy = vec![false; c.entries.len()];
                self.exit_busy = vec![false; c.exits.len()];
                self.player_cabin = Some(c);
            }
            None => log::info!("{}: no passenger cabin", vehicle.ty.def.path.display()),
        }
    }

    pub fn spawn(
        &mut self,
        world: &dyn World,
        position: DVec3,
        heading: f64,
        state: State,
    ) -> Option<usize> {
        // All local creation paths share the pool, including test riders and crossing
        // pedestrians. Avatars and host mirrors use spawn_dressed directly and keep their
        // existing ownership; never evict somebody aboard a bus to make room.
        if !self.pool_room() {
            return None;
        }
        self.spawn_dressed(
            world,
            position,
            heading,
            state,
            None,
            Dress::ForWeather(None),
        )
    }

    /// A person dressed as `dress` says.
    pub(crate) fn spawn_dressed(
        &mut self,
        world: &dyn World,
        position: DVec3,
        heading: f64,
        state: State,
        kind: Option<usize>,
        dress: Dress,
    ) -> Option<usize> {
        self.use_map_humans(world);
        if self.types.is_empty() {
            return None;
        }
        // on the surface they will walk on, not on the bare terrain under a pavement
        // (they stood in the asphalt and climbed out of it when they started walking)
        let mut position = position;
        let drop = match state {
            State::Strolling(_) => walk::PATH_DROP,
            _ => 3.0,
        };
        if let Some(z) = world.walk_height_near(position.x, position.y, position.z) {
            if z - position.z < 3.0 && position.z - z < drop {
                position.z = z;
            }
        }
        // Not a twin of somebody standing near: two of the same figure in the same clothes
        // side by side at a stop was the first thing one noticed. A few tries for a figure
        // nobody near wears (then at least other clothes); with few figures installed some
        // repeat anyway.
        let near: Vec<(usize, usize)> = self
            .people
            .iter()
            .filter(|q| (q.position - position).truncate().length() < 30.0)
            .map(|q| (Arc::as_ptr(&q.ty) as usize, q.variant))
            .collect();
        let mut choice: Option<(usize, usize, usize)> = None;
        for attempt in 0..10 {
            let pick = (self.rand() % self.pool_types.clamp(1, self.types.len()) as u64) as usize;
            let idx = kind.map(|k| k % self.types.len()).unwrap_or(pick);
            let rand_v = self.rand();
            let t = &self.types[idx];
            let tk = Arc::as_ptr(t) as usize;
            // the default clothes or one of the `.cti` variants, alike likely
            let mut variants: Vec<usize> = (0..=t.variants.len())
                .filter(|variant| !t.is_weather_variant(*variant))
                .collect();
            if let Dress::ForWeather(Some(worn)) = dress
                && variants.contains(&worn)
            {
                variants = vec![worn];
            }
            if let Dress::Player = dress {
                variants = vec![0];
            }
            let v0_index = (rand_v % variants.len() as u64) as usize;
            let weather_variant = if let Dress::ForWeather(_) = dress {
                t.weather_variant(self.clothing_conditions)
            } else {
                None
            };
            let (variant, base_variant, variant_free) =
                select_spawn_variants(&variants, v0_index, &near, tk, weather_variant);
            // a clothing variant nobody near wears in this figure
            let var = variant_free.then_some(variant);
            let figure_free = !near.iter().any(|n| n.0 == tk);
            match var {
                Some(v) if figure_free || attempt >= 6 || kind.is_some() => {
                    choice = Some((idx, v, base_variant));
                    break;
                }
                Some(v) if choice.is_none() => choice = Some((idx, v, base_variant)),
                None if choice.is_none() && attempt == 9 => {
                    choice = Some((idx, variant, base_variant))
                }
                _ => {}
            }
        }
        let (idx, variant, base_variant) = choice.unwrap_or((0, 0, 0));
        let ty = self.types[idx].clone();
        // walking pace 1.1 m/s +- 0.2, as Omsi.exe draws it for everybody (0x625758:
        // sub_7f08b0(0.2, 1.1)); `[walk_param]` holds the stride, not a speed
        let pace = 1.1 + (self.rand_f() * 2.0 - 1.0) * 0.2;
        let age = ty.def.age.map(|a| a as f32).unwrap_or(40.0);
        let id = self.next_id;
        self.next_id += 1;
        // (a player has their hands free and stands on their own feet)
        let carry = match dress {
            Dress::Player => Carry::None,
            _ => self.pick_carry(id, &ty, age),
        };
        let pace = pace * carry.pace();
        // (the meshes and instances come when the view catches up: `view_sync::apply_people`)
        self.bodies.ops.push(BodyOp::Spawn {
            id,
            ty: ty.clone(),
            variant,
            position,
            player: matches!(dress, Dress::Player),
        });
        if debug_pax() {
            log::info!(
                "pax #{id} ({}) appears at ({:.1}, {:.1}, {:.1}): {}{}",
                ty.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
                position.x,
                position.y,
                position.z,
                state.name(),
                if self.seen(position) { " IN SIGHT" } else { "" }
            );
        }
        self.people.push(Person {
            id,
            ty,
            variant,
            base_variant,
            position,
            heading,
            lheading: 0.0,
            place: Place::Ground,
            vel: DVec2::ZERO,
            pace,
            activity: Activity::Stand,
            anim: OmsiAnim::default(),
            state,
            t_state: 0.0,
            interior: 0.0,
            tilt: Mat4::IDENTITY,

            age,
            stuck: 0.0,
            ghost: 0.0,
            stuck_total: 0.0,
            car_wait: 0.0,
            detour: 0.0,
            detour_side: 0.0,
            why: "",
            puppet: None,
            remote: false,
            carry,
        });
        Some(self.people.len() - 1)
    }

    /// A ticket of the pack for a passenger of `age`: those whose age
    /// range holds it, weighted by their probability - a day ticket's by the time of day
    /// as well (`day_ticket_factor`). `max_stations` plays no part in the choice.
    pub fn pick_ticket(&mut self, age: f32) -> Option<usize> {
        let r = self.rand_f() as f32;
        let day = day_ticket_factor(self.time_of_day);
        let t = self.tickets.as_ref()?;
        let weight = |tk: &omsi_content::tickets::Ticket| {
            if (tk.age_min as f32) > age || (tk.age_max as f32) < age {
                0.0
            } else if tk.day_ticket {
                tk.probability.max(0.0) * day
            } else {
                tk.probability.max(0.0)
            }
        };
        let total: f32 = t.tickets.iter().map(weight).sum();
        if total <= 0.0 {
            return None;
        }
        let mut x = r * total;
        for (i, tk) in t.tickets.iter().enumerate() {
            let w = weight(tk);
            if w > 0.0 && x < w {
                return Some(i);
            }
            x -= w;
        }
        None
    }

    pub fn free_seat(&mut self, bus: BusId, seat: usize) {
        if let Some(t) = self.seats.get_mut(&bus).and_then(|v| v.get_mut(seat)) {
            *t = false;
        }
    }

    /// The figures the map's `drivers.txt` names are drivers, not passengers: out of the
    /// pool when a map has no `humans.txt` list to draw from, or one that names nobody
    /// installed (a London driver rode a German bus as a passenger, #2223). Only when others
    /// remain; the figures put after the pool meanwhile (the player's own, other players')
    /// stay after it.
    pub(crate) fn leave_out_drivers(&mut self, map_dir: &std::path::Path) {
        let drivers: Vec<String> = ["drivers.txt", "drivers.cfg"]
            .iter()
            .flat_map(|f| omsi_map::ailists::load_list(&omsi_cfg::resolve_path(map_dir, f)))
            .map(|l| human_key(&l))
            .collect();
        if drivers.is_empty() {
            return;
        }
        let figures: Vec<Arc<HumanType>> = self
            .types
            .get(self.pool_types..)
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        let pool: Vec<Arc<HumanType>> = self.types[..self.pool_types.min(self.types.len())]
            .iter()
            .filter(|t| !drivers.contains(&human_key(&t.def.path.to_string_lossy())))
            .cloned()
            .collect();
        if !pool.is_empty() && pool.len() < self.pool_types {
            log::info!(
                "humans: {} of the map's drivers left out of the passengers",
                self.pool_types - pool.len()
            );
            self.pool_types = pool.len();
            self.types = pool;
            self.types.extend(figures);
        }
    }

    /// Keep only the people the map's `humans.txt` names, an entry listed twice counting
    /// twice, as OMSI draws a map's pedestrians and passengers from that list alone. A map
    /// without the file, or whose list names nobody to be found, keeps everybody.
    pub fn use_map_humans(&mut self, world: &dyn World) {
        if self.map_humans_done {
            return;
        }
        self.map_humans_done = true;
        let path = omsi_cfg::resolve_path(world.map_dir(), "humans.txt");
        let list = omsi_map::ailists::load_list(&path);
        // (the figures put after the pool meanwhile stay, after it)
        let figures: Vec<Arc<HumanType>> = self
            .types
            .get(self.pool_types..)
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        if list.is_empty() {
            // (no list: everybody installed, but not the map's drivers)
            self.leave_out_drivers(world.map_dir());
            return;
        }
        // the people installed already (any content root, mods too), matched by the path
        // below `Humans/`; an entry not among them (a pack nested deeper than the scan) is
        // loaded from its own path
        let key = human_key;
        let mut picked: Vec<Arc<HumanType>> = Vec::new();
        for line in &list {
            let want = key(line.trim());
            match self
                .types
                .iter()
                .find(|t| key(&t.def.path.to_string_lossy()) == want)
            {
                Some(t) => picked.push(t.clone()),
                None => picked.extend(map_human_types(world.root(), std::slice::from_ref(line))),
            }
        }
        // (a list that names nobody to be found keeps everybody: a map without people
        // looked broken)
        if picked.is_empty() {
            log::warn!(
                "humans.txt of the map names nobody installed: keeping all people (the map's drivers left out)"
            );
            self.leave_out_drivers(world.map_dir());
            return;
        }
        log::info!(
            "humans: {} of {} map entries loaded from {}",
            picked.len(),
            list.len(),
            path.display()
        );
        let own = super::own_figures::OwnFigures::of(&picked);
        if !own.is_empty() {
            log::info!("humans: {} figures of the map's own", own.len());
        }
        self.own_figures = Arc::new(own);
        self.pool_types = picked.len();
        self.types = picked;
        self.types.extend(figures);
    }

    /// People the moving bus has just knocked down. OMSI counts them in the driver's
    /// personnel file; they are only counted once and then walk away.
    pub fn run_over(&mut self, bus: &VehicleInstance) -> u32 {
        let moving = bus.physics.velocity_kmh().abs() >= 5.0;
        let Some(bb) = bus.ty.def.bounding_box.filter(|_| moving) else {
            self.under_bus.clear();
            return 0;
        };
        // (the box: its size and its centre in the bus frame - the size less the centre's
        // coordinate had been taken for the half size, and anyone standing in that box was
        // knocked down again every frame: 17 at once in one place, #1805)
        let (half_x, half_y, half_z) = (bb[0] / 2.0, bb[1] / 2.0, bb[2] / 2.0);
        let centre = Vec3::new(bb[3], bb[4], bb[5]);
        let inv = bus.body_rotation().transpose();
        let mut inside: hashbrown::HashSet<u32> = hashbrown::HashSet::new();
        let mut knocked = Vec::new();
        for (i, p) in self.people.iter().enumerate() {
            // (sub_62a6a0 at 0x62dc6c: the people waiting at a stop and those on the pavements)
            let counts = match &p.state {
                State::Pax(x) => x.task == Task::WaitingForBus,
                State::Strolling(_) | State::Standing | State::Leaving { .. } => true,
                State::Idle => false,
            };
            if p.place != Place::Ground || !counts {
                continue;
            }
            let local = inv.transform_vector3((p.position - bus.position).as_vec3()) - centre;
            if local.x.abs() < half_x + 0.2
                && local.y.abs() < half_y + 0.2
                && local.z.abs() < half_z + 1.0
            {
                inside.insert(p.id);
                if !self.under_bus.contains(&p.id) {
                    knocked.push(i);
                }
            }
        }
        self.under_bus = inside;
        let mut gone = Vec::new();
        for &i in knocked.iter().rev() {
            // a waiting passenger knocked down leaves the stop and walks off (sub_626818)
            if let State::Pax(x) = &self.people[i].state {
                let (at, h, stop) = (x.pos, x.yaw.to_degrees(), x.stop);
                self.release(i);
                // (or the stop sends the next one under the bus every frame, #4952)
                if let Some(s) = stop.and_then(|s| self.stops.get_mut(&s)) {
                    s.clock_ms = 0.0;
                }
                let world = None::<&dyn World>;
                let _ = world;
                self.walk_street_plain(i, at, h, stop, &mut gone);
            }
        }
        gone.sort_unstable();
        for i in gone.into_iter().rev() {
            let p = self.people.swap_remove(i);
            self.retire(&p);
        }
        knocked.len() as u32
    }

    /// `--riders n`: n passengers already in their places in the player's bus (a test
    /// start; OMSI's buses start empty), without a destination - they ride 1..20 km.
    pub fn seed_riders(&mut self, n: usize, bus: &VehicleInstance, world: &dyn World) {
        self.seed_riders_in(BusId::Player, n, bus, world);
    }

    /// (#4118) The riders a timetable bus has aboard: a few of its places taken (none to six
    /// in ten), each rider going on for a short way - they get off at the stops ahead, and
    /// the bus is let go of once they have. Decided once, when the bus first comes within
    /// `AI_RIDER_REACH` of the eye (`from_eye`), where its riders can be seen; seated a few
    /// a frame (`seating`, shared by the frame's buses), as every rider is a body of its own
    /// to draw; and never more riders in all the timetable buses than a tenth of the pool, so
    /// they cost little more than the people at the stops do. A bus with nobody left to seat,
    /// or a frame whose seats are all given, costs nothing more; the riders aboard are counted
    /// once a frame, only when somebody may sit down.
    pub(crate) fn seat_ai_riders(
        &mut self,
        id: u64,
        bus: &VehicleInstance,
        from_eye: f64,
        seating: &mut RiderSeating,
        world: &dyn World,
    ) {
        let due = match self.ai_riders_due.get(&id) {
            Some(&due) => due,
            None if from_eye <= AI_RIDER_REACH => {
                let Some(cabin) = self.cabin_for(bus) else {
                    return;
                };
                (self.rand_f() * 0.6 * cabin.seats.len() as f64).round() as usize
            }
            None => return,
        };
        if due == 0 || seating.budget == 0 {
            // (a new bus is still marked as decided, even while the frame's seats are given)
            self.ai_riders_due.entry(id).or_insert(due);
            return;
        }
        let cap = bounded_people_limit(self.max_people) / 10;
        let room = *seating
            .room
            .get_or_insert_with(|| cap.saturating_sub(self.ai_riders()));
        // (what the cap leaves out is not seated later, in sight)
        let want = due.min(seating.budget);
        let n = want.min(room);
        let left = if n < want { 0 } else { due - n };
        self.ai_riders_due.insert(id, left);
        if n > 0 {
            seating.budget -= n;
            seating.room = Some(room - n);
            self.seed_riders_in(BusId::Ai(id), n, bus, world);
        }
    }

    /// The riders aboard the timetable buses now.
    fn ai_riders(&self) -> usize {
        self.people
            .iter()
            .filter(|p| matches!(&p.state, State::Pax(x) if matches!(x.inside, Some(BusId::Ai(_)))))
            .count()
    }

    /// n riders already in their places in a bus, without a destination: the player's (a
    /// saved game's or a test's riders, 1..20 km) or a timetable bus's (0.5..5 km).
    fn seed_riders_in(&mut self, id: BusId, n: usize, bus: &VehicleInstance, world: &dyn World) {
        let Some(cabin) = self.cabin_for(bus) else {
            return;
        };
        let trailers = part_frames(bus, &cabin);
        let rot = bus.body_rotation();
        let off = places_off(bus, &cabin);
        let km = self.odometer.get(&id).copied().unwrap_or(0.0);
        for _ in 0..n {
            let roomy = self.roomy(Carry::None, id, &cabin, &off);
            let Some(k) = self
                .reserve_place(id, &cabin.seats, &roomy)
                .or_else(|| self.reserve_place(id, &cabin.seats, &off))
            else {
                break;
            };
            let walk = 1.1 + (self.rand_f() as f32 * 2.0 - 1.0) * 0.2;
            let r = self.rand_f() as f32;
            let mut pax = Pax::new(walk, self.rand_f());
            pax.bus = Some(id);
            pax.inside = Some(id);
            pax.seat = Some(k);
            // (as many as would rather stand keep standing)
            pax.stands = (self.rand_f() as f32) < self.stand_chance;
            pax.km_start = km;
            pax.ride_km = match id {
                BusId::Player => r * 19.0 + 1.0,
                BusId::Ai(_) => r * 4.5 + 0.5,
            };
            pax.restored = id == BusId::Player;
            pax.task = Task::InBusToPlace;
            let at = train_point(bus.position, &rot, &trailers, cabin.seats[k].pos);
            let Some(i) = self.spawn(world, at, bus.heading, State::Pax(Box::new(pax))) else {
                self.free_seat(id, k);
                break;
            };
            let mut k = k;
            if self.people[i].carry == Carry::Wheelchair && !cabin.accessible {
                // a wheelchair user is never put aboard a bus that does not declare
                // itself accessible, however they came to be seeded in it
                self.people[i].carry = Carry::None;
            } else if self.people[i].carry == Carry::Wheelchair && cabin.has_bay() {
                // a declared bay is the wheelchair user's place, and the only one: no
                // bay free, they ride without the wheelchair, as with no room by a door
                match self.reserve_bay(id, &cabin.seats, &off) {
                    Some(bay) => {
                        self.free_seat(id, k);
                        k = bay;
                        if let Some(p) = self.pax_mut(i) {
                            p.seat = Some(k);
                            p.access_phase = AccessPhase::Riding;
                        }
                    }
                    None => self.people[i].carry = Carry::None,
                }
            } else if self.people[i].carry == Carry::Pram && cabin.has_bay() {
                // a pram seeded aboard rides in the bay where one is declared, as
                // boarding does; no bay free, the standing place by a door, and
                // neither free, they ride without the pram
                match self
                    .reserve_bay(id, &cabin.seats, &off)
                    .or_else(|| self.reserve_room(Carry::Pram, id, &cabin.seats, &off, &cabin))
                {
                    Some(by_door) => {
                        self.free_seat(id, k);
                        k = by_door;
                        if let Some(p) = self.pax_mut(i) {
                            p.seat = Some(k);
                        }
                    }
                    None => self.people[i].carry = Carry::None,
                }
            } else if self.people[i].carry == Carry::Rollator && !cabin.seats[k].seated {
                // a rollator user sits with it folded away where a seat is free,
                // rather than stand in the aisle with it; never the bay
                if let Some(sit) = self.reserve_sitting(id, &cabin.seats, &off) {
                    if cabin.seats[sit].seated {
                        self.free_seat(id, k);
                        k = sit;
                        if let Some(p) = self.pax_mut(i) {
                            p.seat = Some(k);
                        }
                    } else {
                        self.free_seat(id, sit);
                    }
                }
            } else if self.people[i].carry.needs_space()
                && (cabin.seats[k].seated
                    || (self.people[i].carry == Carry::Pram
                        && super::belongings::in_aisle(&cabin.seats[k])))
            {
                // a pram or a wheelchair stands by a door; no such place free, they have neither
                match self.reserve_room(self.people[i].carry, id, &cabin.seats, &off, &cabin) {
                    Some(by_door) => {
                        self.free_seat(id, k);
                        k = by_door;
                        if let Some(p) = self.pax_mut(i) {
                            p.seat = Some(k);
                        }
                    }
                    None => self.people[i].carry = Carry::None,
                }
            }
            let s = cabin.seats[k].clone();
            let (seatheight, carry) = (self.people[i].ty.def.seat_height, self.people[i].carry);
            if let Some(p) = self.pax_mut(i) {
                p.task = Task::SittingInBus;
                p.st = 0;
                // seeded aboard a wheelchair or pram user: out by the
                // accessible door, as if they had boarded by it
                if carry == Carry::Wheelchair || (carry == Carry::Pram && s.wheelchair) {
                    p.access_door_point = cabin.accessible_door_point(Some(k));
                    if carry == Carry::Wheelchair {
                        p.access_phase = AccessPhase::Riding;
                    }
                }
                if s.seated {
                    p.seat_h = s.height;
                    p.pos = (s.pos - Vec3::Z * seatheight).as_dvec3();
                    p.pax_state = 2.0;
                } else {
                    p.pos = s.pos.as_dvec3();
                }
                p.yaw = super::belongings::riding_yaw(carry, &s, &cabin);
            }
            self.people[i].place = Place::Bus(id, s.pos);
        }
    }

    /// A destination for a rider put aboard by a saved game: one of the stops left on the
    /// player's trip (from the one it is due at on), as likely as people get off there - the
    /// draw a person waiting at a stop makes. None: no duty, or nobody gets off anywhere ahead.
    pub(crate) fn restored_dest(&mut self, world: &dyn World) -> Option<String> {
        let (trip, next, done) = self.duty.as_ref()?;
        if *done {
            return None;
        }
        let ahead: Vec<(String, f32)> = trip
            .stops
            .iter()
            .skip(*next)
            .filter(|s| s.2)
            .map(|s| (s.1.clone(), world.stop_exit_weight(s.0)))
            .filter(|s| s.1 > 0.0)
            .collect();
        self.draw_stop(&ahead)
    }

    /// One of the stops `ahead` (name, weight), as likely as its weight says.
    pub(super) fn draw_stop(&mut self, ahead: &[(String, f32)]) -> Option<String> {
        let total: f32 = ahead.iter().map(|s| s.1).sum();
        if total <= 0.0 {
            return None;
        }
        let mut r = self.rand_f() as f32 * total;
        for (name, w) in ahead {
            r -= w;
            if r <= 0.0 {
                return Some(name.clone());
            }
        }
        ahead.last().map(|s| s.0.clone())
    }

    /// Give back what a person holds (a waiting place, a seat) before they change plans.
    pub fn release(&mut self, i: usize) {
        let id = self.people[i].id;
        let State::Pax(x) = &mut self.people[i].state else {
            return;
        };
        let (stop, spot, bus, seat) = (x.stop, x.spot.take(), x.bus.or(x.inside), x.seat.take());
        if let (Some(s), Some(k)) = (stop, spot) {
            self.free_spot(s, k);
        }
        if let (Some(b), Some(k)) = (bus, seat) {
            self.free_seat(b, k);
        }
        if self.desk_busy == Some(id) {
            self.desk_busy = None;
            self.request = None;
            self.change_due = None;
            self.take_card_along();
        }
    }
}

/// A train's cabin key: each part's file and whether it runs turned round in the cabin. The
/// same files coupled the other way round make another cabin (its doors and seats turned).
fn cabin_key<'a>(parts: &[TrainPart<'a>]) -> Vec<(&'a Path, bool)> {
    parts.iter().map(|p| (p.0.path.as_path(), p.3)).collect()
}

/// The key of [`PeopleSim::cabins`] borrowed: it hashes as the `Vec<(PathBuf, bool)>` it
/// stands for (a slice hashes its length and then its items, a pair its two halves in turn,
/// and a `PathBuf` as its `Path`).
#[derive(Hash)]
struct CabinKey<'a>(&'a [(&'a Path, bool)]);

impl hashbrown::Equivalent<Vec<(PathBuf, bool)>> for CabinKey<'_> {
    fn equivalent(&self, key: &Vec<(PathBuf, bool)>) -> bool {
        self.0.len() == key.len()
            && self
                .0
                .iter()
                .zip(key)
                .all(|((a, s), (b, t))| *a == b.as_path() && s == t)
    }
}

#[cfg(test)]
mod cabin_key_tests {
    use super::*;

    /// A train's key borrowed finds what was kept under the owned one, and only that.
    #[test]
    fn a_borrowed_cabin_key_finds_the_owned_one() {
        let mut map: HashMap<Vec<(PathBuf, bool)>, u32> = HashMap::new();
        let (a, b) = (
            Path::new("Vehicles/MAN_SD200/MAN_SD80.bus"),
            Path::new("Vehicles/MAN_NL_NG/MAN_GN92_trail.bus"),
        );
        map.insert(vec![(a.to_path_buf(), false)], 1);
        map.insert(vec![(a.to_path_buf(), false), (b.to_path_buf(), false)], 2);
        map.insert(vec![(a.to_path_buf(), false), (b.to_path_buf(), true)], 3);
        assert_eq!(map.get(&CabinKey(&[(a, false)])), Some(&1));
        assert_eq!(map.get(&CabinKey(&[(a, false), (b, false)])), Some(&2));
        assert_eq!(map.get(&CabinKey(&[(a, false), (b, true)])), Some(&3));
        assert_eq!(map.get(&CabinKey(&[(b, false), (a, false)])), None);
        assert_eq!(map.get(&CabinKey(&[(a, true)])), None);
        assert_eq!(map.get(&CabinKey(&[])), None);
    }

    /// The same tram coupled to itself straight and back to back makes two cabins, whichever
    /// train asks first: the turned car's doors and seats are not taken from the straight one.
    #[test]
    fn the_same_cars_coupled_either_way_round_have_cabins_of_their_own() {
        let dir = std::env::temp_dir().join(format!("omsi-cabin-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write(
            "tram.bus",
            "[model]
model.cfg
[script]
1
main.osc
[passengercabin]
cabin.cfg
[paths]
paths.cfg
             [coupling_front]
0
7.5
0.3

[coupling_back]
0
-7.5
0.3
",
        );
        write("model.cfg", "");
        write(
            "main.osc",
            "{init}
{end}
",
        );
        write(
            "paths.cfg",
            "[pathpnt]
1.2
3
0.4
[pathpnt]
0
-3
0.5
[pathlink]
0
1
",
        );
        write(
            "cabin.cfg",
            "[entry]
0
[exit]
0
",
        );
        let ty = Arc::new(crate::VehicleType::load(&dir, &dir.join("tram.bus")).unwrap());
        let train = |turned: bool| {
            let mut v =
                VehicleInstance::new(ty.clone(), crate::VehicleHost::new(Default::default()));
            v.attach_trailer_ex(ty.clone(), turned);
            v
        };
        let (straight, turned) = (train(false), train(true));
        for order in [[&straight, &turned], [&turned, &straight]] {
            let mut people = PeopleSim::new(&dir, 0);
            for v in order {
                let cabin = people.cabin_for(v).expect("cabin");
                assert_eq!(cabin.parts.len(), 2);
                assert_eq!(cabin.parts[1].turned, v.trailers[0].reversed);
                // the second car's door: at its own front, which is the train's far end
                // when it is turned round
                let y = cabin.entries[1].inside.y;
                if v.trailers[0].reversed {
                    assert!(y < -15.0, "the turned car's door at the tail: {y}");
                } else {
                    assert!(
                        y > -15.0,
                        "the straight car's door ahead of its middle: {y}"
                    );
                }
            }
            assert_eq!(people.cabins.len(), 2);
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// A human file's path below `Humans/`, lower case with forward slashes: how a map's
/// lists (`humans.txt`, `drivers.txt`) and the installed people are matched.
pub(super) fn human_key(p: &str) -> String {
    let p = p.replace('\\', "/").to_ascii_lowercase();
    match p.rfind("humans/") {
        Some(k) => p[k + 7..].to_string(),
        None => p,
    }
}

#[cfg(test)]
mod spawn_clothing_tests {
    use super::*;

    #[test]
    fn keeps_the_selected_everyday_variant_when_no_weather_outfit_applies() {
        let variants = [0, 1, 2];
        let near = [(7, 0)];
        assert_eq!(
            select_spawn_variants(&variants, 0, &near, 7, None),
            (1, 1, true)
        );
    }

    #[test]
    fn weather_outfit_keeps_its_everyday_fallback() {
        let variants = [0, 1, 2];
        let near = [(7, 0)];
        assert_eq!(
            select_spawn_variants(&variants, 0, &near, 7, Some(4)),
            (4, 1, true)
        );
    }
}
