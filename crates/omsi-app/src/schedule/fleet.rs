//! The vehicles of the timetable on the GPU: the vehicle sets of the next departures (which
//! bus runs one is omsi-sim's `ScheduleSim::choose`) read and uploaded ahead.

use super::*;
use omsi_render::{Renderer, Scene};

/// How far ahead (s) the timetable reads and uploads the vehicles of its next departures: a
/// tour's bus missing on its layover stands at its first stop up to half an hour early.
pub(super) const FLEET_AHEAD: f64 = 35.0 * 60.0;

/// [`FLEET_AHEAD`], or `OMSI_FLEET_AHEAD` minutes (for tests).
pub(super) fn fleet_ahead() -> f64 {
    omsi_cfg::flags::OMSI_FLEET_AHEAD
        .parse::<f64>()
        .map(|m| m * 60.0)
        .unwrap_or(FLEET_AHEAD)
}

/// How near the player a trip's way must come for its vehicles to be read ahead: the tiles
/// are loaded to about 1.2 km round the player (a bus is only put on loaded tiles), and the
/// rest gives the reading and uploading time while the player drives towards the trip.
/// Every trip of the map was read ahead before: 131 vehicle sets, 108 s of the loading and
/// more graphics memory than an 8 GB card has, on a map of 1971 tiles.
pub(super) const FLEET_NEAR: f64 = 3000.0;

/// A vehicle set nobody has drawn for this long, and that no departure of the next
/// minutes wants, leaves the GPU.
pub(super) const FLEET_IDLE: std::time::Duration = std::time::Duration::from_secs(90);

/// The same while the textures are over their budget (or the card over the video memory):
/// a set nobody draws goes after a few seconds, before the budget makes the textures of what
/// is drawn smaller. Kept for 90 s whatever the memory, the sets of the buses gone by held
/// the card's memory while the scenery round the player lost its detail (#4031).
pub(super) const FLEET_IDLE_SHORT: std::time::Duration = std::time::Duration::from_secs(5);

/// Let go of the vehicle sets nobody uses that are neither in `keep` nor the random traffic's.
pub(crate) fn trim_fleet(
    world: &World,
    traffic: &Traffic,
    renderer: &Renderer,
    scene: &mut Scene,
    mut keep: HashSet<crate::scene::VehicleKey>,
) {
    keep.extend(
        traffic
            .random_sets()
            .into_iter()
            .map(|(t, s)| (t.def.path.clone(), s)),
    );
    // (OMSI_FLEET_IDLE=<s> shortens the wait, for tests)
    let idle = omsi_cfg::flags::OMSI_FLEET_IDLE
        .parse::<f32>()
        .map(std::time::Duration::from_secs_f32)
        .unwrap_or(if world.textures_over_budget() {
            FLEET_IDLE_SHORT
        } else {
            FLEET_IDLE
        });
    if world.trim_vehicle_sets(renderer, scene, &keep, idle) > 0 {
        crate::release_free_memory();
    }
}

impl Schedule {
    /// Upload the vehicles of the buses on the road at `day_time` and of the departures of the
    /// next minutes before the first frame, so that they spawn without a hitch; the rest of
    /// the fleet follows as its departures come near (see [`Schedule::tick`]). Uploading the
    /// whole fleet in every paint scheme up front took 109 sets and 640 MB on Ahlheim.
    ///
    /// Every type of the fleet is started once, which reads the files its scripts and
    /// displays need: done on the first bus of a type that comes along, those were frames of
    /// 60 to 170 ms in the middle of a drive.
    ///
    /// The texture budget is kept between the sets (`centers`: where the player starts): the
    /// whole fleet went up in one stage of the loading with no look at it, and 131 sets took
    /// an 8 GB card past its memory before the first frame, every texture after that one
    /// refused (1451 of them). The card running out of memory on the way is answered between
    /// the sets too, not at the first frame (`cut_at`: when the budget was cut last; see
    /// [`crate::memory::keep_texture_budget_while_loading`]).
    #[allow(clippy::too_many_arguments)]
    pub fn precache(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        traffic: Option<&mut crate::traffic::Traffic>,
        day_time: f64,
        centers: &[glam::DVec3],
        cut_at: &mut Option<std::time::Instant>,
    ) {
        let t0 = std::time::Instant::now();
        let Some(t) = traffic else { return };
        self.fleet_near = centers.to_vec();
        let sets = self.upcoming_sets(world, t, day_time, None);
        // a few sets at a time: read on the workers, uploaded, and the copies let go
        let mut most_held = 0usize;
        let mut shrunk = 0usize;
        for chunk in sets.chunks(3) {
            most_held = most_held.max(world.prefetch_vehicle_sets(renderer, chunk));
            for (ty, scheme) in chunk {
                world.precache_vehicle(renderer, scene, ty, *scheme);
            }
            shrunk += crate::memory::keep_texture_budget_while_loading(
                world, renderer, scene, centers, cut_at,
            );
            renderer.flush_uploads();
        }
        if shrunk > 0 {
            log::info!(
                "timetable fleet: {shrunk} textures made smaller or sent to be read again on the way to keep the texture budget"
            );
        }
        let t1 = std::time::Instant::now();
        let mut seen = std::collections::HashSet::new();
        for (ty, _, hof) in self.sim.depot_vehicles() {
            if !seen.insert(ty.def.path.clone()) {
                continue;
            }
            crate::traffic::warm_up(world, ty, hof.clone());
            t.prime_pull_out_room(ty, true);
            for (tr, _) in t.trailer_chain(ty) {
                if seen.insert(tr.def.path.clone()) {
                    crate::traffic::warm_up(world, &tr, None);
                }
            }
        }
        // (a train's further cars bring the cars of their own units, towards both ends: read
        // when the first such trip came near, they were a frame of 40 to 120 ms on a phone)
        for (ty, rev) in self.sim.train_cars() {
            for toward_back in [false, true] {
                for (part, _) in t.coupled_chain(ty, *rev, toward_back) {
                    if seen.insert(part.def.path.clone()) {
                        crate::traffic::warm_up(world, &part, None);
                    }
                }
            }
        }
        let pooled: Vec<Arc<VehicleType>> = self.sim.pooled_types();
        for ty in &pooled {
            if seen.insert(ty.def.path.clone()) {
                let hof = self.sim.pool_hof(ty.def.dir(), &*world.data());
                crate::traffic::warm_up(world, ty, hof);
            }
        }
        // what was read ahead and not used (textures of variants the AI never shows)
        world.forget_prefetched();
        crate::memory::give_back_all_freed_memory();
        self.fleet_check = day_time;
        log::info!(
            "timetable fleet: {} vehicle/paint sets of the first {:.0} minutes read and uploaded in {:.1} s (at most {:.0} MB read ahead at once), a first start of every type in {:.1} s",
            sets.len(),
            fleet_ahead() / 60.0,
            (t1 - t0).as_secs_f32(),
            most_held as f64 / 1e6,
            t1.elapsed().as_secs_f32()
        );
    }

    /// Whether every vehicle set of `c` is on the GPU. Where one is not (the clock was set
    /// far ahead, a type nothing read ahead), the sets are asked for and false is said: the
    /// departure is tried again once they are up, where building them on the frame it
    /// appears on cost 120 to 300 ms (the vehicle's meshes and textures all at once).
    pub(super) fn sets_ready(&mut self, c: &Choice, world: &World, traffic: &mut Traffic) -> bool {
        let missing: Vec<_> = Self::choice_sets(c, traffic)
            .into_iter()
            .filter(|(t, s)| !world.has_vehicle_set(&(t.def.path.clone(), *s)))
            .collect();
        if missing.is_empty() {
            return true;
        }
        for m in missing {
            if !self
                .fleet_wanted
                .iter()
                .any(|w| w.0.def.path == m.0.def.path && w.1 == m.1)
            {
                self.fleet_wanted.push(m);
            }
        }
        false
    }

    /// The vehicle sets a choice is drawn with: the vehicle, its rear sections, a train's
    /// further cars.
    pub(super) fn choice_sets(
        c: &Choice,
        traffic: &mut Traffic,
    ) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut out = vec![(c.ty.clone(), c.scheme)];
        for (t, _) in traffic.trailer_chain(&c.ty) {
            let s = c.scheme.filter(|i| *i < t.paint_schemes.len());
            out.push((t, s));
        }
        if let Some(cars) = &c.train {
            // Every vehicle of the train as `spawn_new_bus` and `turn_train` draw it: the
            // further cars with the vehicles of their units (bogies, the second half of a
            // twin car) unpainted, and - for a trip that runs the train turned round, or
            // when it is turned for its next trip - its last vehicle leading in the train's
            // paint. Only the lead and its own chain were read ahead, so an S-Bahn's other
            // halves were built on the frame it appeared, and again after every quiet
            // spell had let them go (#2365, #2464).
            let mut all: Vec<Arc<VehicleType>> = vec![c.ty.clone()];
            all.extend(traffic.trailer_chain(&c.ty).into_iter().map(|(t, _)| t));
            for (t, rev) in cars.iter().skip(1) {
                all.extend(
                    traffic
                        .coupled_chain(t, *rev, false)
                        .into_iter()
                        .map(|(t, _)| t),
                );
                all.push(t.clone());
                all.extend(
                    traffic
                        .coupled_chain(t, *rev, true)
                        .into_iter()
                        .map(|(t, _)| t),
                );
            }
            for t in all {
                out.push((t.clone(), None));
                if c.scheme.is_some() {
                    out.push((t, c.scheme));
                }
            }
        }
        out
    }

    /// The vehicle sets of the trips on the road at `day_time` and of the departures of the
    /// next [`FLEET_AHEAD`] seconds that come near the player. The ways of trips not seen yet
    /// are worked out until `until`; a trip left for later counts as coming near.
    pub(super) fn upcoming_sets(
        &mut self,
        world: &World,
        traffic: &mut Traffic,
        day_time: f64,
        until: Option<std::time::Instant>,
    ) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut out = Vec::new();
        let mut seen: HashSet<crate::scene::VehicleKey> = HashSet::new();
        for i in self.sim.upcoming(day_time, fleet_ahead()) {
            if !self.comes_near(i, until) {
                continue;
            }
            // (while driving, vehicles not in memory yet are waited for, not read here)
            if until.is_some() && !self.sim.vehicles_read(i, &*world.data()) {
                continue;
            }
            let Some(c) = self.sim.choose(i, &*world.data()) else {
                continue;
            };
            for (ty, scheme) in Self::choice_sets(&c, traffic) {
                if seen.insert((ty.def.path.clone(), scheme)) {
                    out.push((ty, scheme));
                }
            }
        }
        out
    }

    /// Whether the trip of departure `i` comes within [`FLEET_NEAR`] of the player (see
    /// `fleet_near`); a trip whose way the timetable does not give, or whose way is not
    /// worked out yet and `until` has passed, is taken as coming near.
    fn comes_near(&mut self, i: usize, until: Option<std::time::Instant>) -> bool {
        if self.fleet_near.is_empty() {
            return true;
        }
        let trip = self.sim.trip_index(i);
        if !self.trip_tiles.contains_key(&trip) {
            if until.is_some_and(|t| std::time::Instant::now() >= t) {
                return true;
            }
            let t0 = std::time::Instant::now();
            let tiles = self.sim.trip_tiles(i);
            if omsi_cfg::flags::OMSI_PROFILE.is_set() && t0.elapsed().as_secs_f64() > 0.005 {
                log::info!(
                    "timetable fleet: the way of trip {} worked out in {:.1} ms",
                    self.sim.trip_of(i).name,
                    t0.elapsed().as_secs_f64() * 1000.0
                );
            }
            self.trip_tiles.insert(trip, tiles);
        }
        let tiles = &self.trip_tiles[&trip];
        if tiles.is_empty() {
            return true;
        }
        let ts = omsi_map::tile_size();
        tiles.iter().any(|&(x, y)| {
            let (x0, y0) = (x as f64 * ts, y as f64 * ts);
            self.fleet_near.iter().any(|c| {
                let dx = (x0 - c.x).max(c.x - (x0 + ts)).max(0.0);
                let dy = (y0 - c.y).max(c.y - (y0 + ts)).max(0.0);
                dx * dx + dy * dy <= FLEET_NEAR * FLEET_NEAR
            })
        })
    }

    /// Keep the GPU's fleet to the vehicles of the next minutes: read the sets of the
    /// coming departures on the workers and upload them (one a frame) well before they are
    /// due, and let go of the sets nobody uses any more.
    pub(super) fn fleet(
        &mut self,
        world: &World,
        traffic: &mut Traffic,
        renderer: &Renderer,
        scene: &mut Scene,
        day_time: f64,
    ) {
        let ready = self.fleet_ready.lock().pop();
        if let Some(key) = ready {
            if let Some(ty) = self.fleet_reading.remove(&key) {
                let t = std::time::Instant::now();
                world.precache_vehicle(renderer, scene, &ty, key.1);
                if omsi_cfg::flags::OMSI_PROFILE.is_set() {
                    log::info!(
                        "timetable fleet: {} (scheme {:?}) uploaded ahead in {:.1} ms",
                        ty.def
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                        key.1,
                        t.elapsed().as_secs_f64() * 1000.0
                    );
                }
            }
        }
        if (day_time - self.fleet_check).abs() < 5.0 && self.fleet_wanted.is_empty() {
            return;
        }
        self.fleet_check = day_time;
        // (the sets a departure found missing go first: they are what the next tries wait for)
        let mut sets = std::mem::take(&mut self.fleet_wanted);
        // (the trips' ways worked out for 2 ms a look at most: a dozen trips coming into the
        // window at once took a frame of half a second)
        let until = std::time::Instant::now() + std::time::Duration::from_millis(2);
        sets.extend(self.upcoming_sets(world, traffic, day_time, Some(until)));
        let keep: HashSet<crate::scene::VehicleKey> = sets
            .iter()
            .map(|(t, s)| (t.def.path.clone(), *s))
            .chain(self.fleet_reading.keys().cloned())
            .collect();
        trim_fleet(world, traffic, renderer, scene, keep);
        let prefetch = world.vehicle_prefetch(renderer);
        for (ty, scheme) in sets {
            let key = (ty.def.path.clone(), scheme);
            if self.fleet_reading.contains_key(&key) || world.has_vehicle_set(&key) {
                continue;
            }
            // two at a time: a set's repaints are compressed from pictures of tens of
            // megabytes (the rest follows at the next look, five seconds on)
            if self.fleet_reading.len() >= 2 {
                break;
            }
            self.fleet_reading.insert(key.clone(), ty.clone());
            let (p, ready) = (prefetch.clone(), self.fleet_ready.clone());
            // (off the frame's pool: see `threads`)
            crate::threads::background_pool().spawn(move || {
                p.prefetch(&ty, scheme);
                ready.lock().push(key);
            });
        }
    }
}
