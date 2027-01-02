//! The timetable without a picture: the game's ScheduleSim (calendar, Chrono, trip routing, AI
//! bus service), its buses, trams, trains and aircraft put out and taken off by `dispatch`.

use crate::dispatch::{self, Yard};
use omsi_net::LanSession;
use omsi_sim::SimClock;
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::ai_traffic::control::Removal;
use omsi_sim::ai_traffic::signal_routes::SignalRoutes;
use omsi_sim::people::PeopleSim;
use omsi_sim::timetable_run::{Placed, ScheduleSim, TransitJob};
use omsi_sim::world_data::{WorldCell, WorldData};
use std::path::Path;
use std::sync::Arc;

/// Conservative default for servers without an explicit AI timetable budget.
pub const MAX_EXPERIMENTAL_SCHEDULED: usize = 12;
/// Bound explicitly configured native timetable fleets without silently
/// overriding server.cfg values such as ai_max_scheduled=60.
pub const MAX_CONFIGURED_SCHEDULED: usize = 64;

/// The legacy server.cfg defines 0 as "no configured limit". A native
/// experimental host defaults to 12 for bounded CPU testing, but honours
/// positive configured limits up to 64. Use the same helper on boot and reload.
pub fn scheduled_budget(setting: Option<u32>) -> usize {
    setting
        .filter(|&count| count > 0)
        .map(|count| (count as usize).min(MAX_CONFIGURED_SCHEDULED))
        .unwrap_or(MAX_EXPERIMENTAL_SCHEDULED)
}

pub struct CpuTimetable {
    pub sim: ScheduleSim,
    elapsed: f32,
    starting: bool,
    max: usize,
    modes: omsi_cfg::transport::ModeSet,
    plates: Vec<String>,
    /// The tracks of the map's `transport` folder, while they are being found.
    transit: Option<TransitJob>,
    /// The map's railway signals, until the traffic has them.
    signal_routes: Option<SignalRoutes>,
}

impl CpuTimetable {
    pub fn new(
        root: &Path,
        world: &Arc<WorldCell>,
        modes: omsi_cfg::transport::ModeSet,
        clock: &SimClock,
        limit: usize,
    ) -> Self {
        let snapshot = world.snapshot();
        let sim = ScheduleSim::new(root, &*snapshot, clock);
        log::info!(
            "native timetable: {} trips, {} lines, {} scheduled vehicles maximum",
            sim.data.trips.len(),
            sim.data.lines.len(),
            limit.min(MAX_CONFIGURED_SCHEDULED)
        );
        let transit = find_tracks(root, &sim, &snapshot);
        let signals = omsi_cfg::resolve_path(&snapshot.map.map_dir, "signalroutes.cfg");
        let signals = omsi_cfg::CfgFile::read(&signals)
            .map(|f| omsi_map::ailists::parse_signalroutes(&f))
            .unwrap_or_default();
        Self {
            sim,
            transit,
            signal_routes: Some(SignalRoutes::new(&signals)),
            elapsed: 0.0,
            starting: true,
            max: limit.min(MAX_CONFIGURED_SCHEDULED),
            modes,
            plates: snapshot
                .map
                .chrono_dirs
                .iter()
                .rev()
                .chain(std::iter::once(&snapshot.map.map_dir))
                .map(|d| omsi_cfg::resolve_path(d, "registrations.txt"))
                .find(|p| omsi_cfg::vfs::is_file(p))
                .map(|p| omsi_map::ailists::load_registrations(&p))
                .unwrap_or_default(),
        }
    }

    /// Once per simulated second, queue departures and place at most one
    /// genuinely routable scheduled bus on the CPU map.
    /// Applies only to future departures. Existing buses may finish their trip
    /// rather than being despawned in front of clients on a config reload.
    pub fn set_limit(&mut self, max: usize) {
        self.max = max.min(MAX_CONFIGURED_SCHEDULED);
    }

    /// Mirror the graphical host: remove only timetable-owned buses and
    /// restart departures at the new authoritative simulation time.
    pub(crate) fn restart(&mut self, traffic: &mut TrafficSim, day_time: f64) {
        let mut removed = 0;
        for id in self.sim.car_ids() {
            removed += usize::from(traffic.take_off_id(id, Removal::TakenOver).is_some());
            self.sim.forget_car(id);
        }
        self.sim.restart_clock(day_time, removed);
        self.starting = true;
        self.elapsed = 0.0;
    }

    /// The tours the players drive leave the timetable, as with a game that hosts.
    pub(crate) fn follow_players(&mut self, lan: &LanSession, people: &mut PeopleSim) {
        self.sim.set_lan_tours(omsi_lan::duties::tours(lan));
        omsi_lan::duties::progress(lan, people, &mut self.sim);
    }

    pub fn tick(
        &mut self,
        world: &Arc<WorldCell>,
        traffic: &mut TrafficSim,
        clock: &SimClock,
        dt: f32,
    ) {
        self.elapsed += dt;
        if self.elapsed < 1.0 {
            return;
        }
        self.elapsed %= 1.0;
        let snapshot = world.snapshot();
        let now = traffic.day_time;
        if let Some(blocks) = self.transit.as_ref().and_then(|t| t.poll(&mut self.sim)) {
            traffic.set_blocks(blocks);
            self.transit = None;
        }
        if let Some(routes) = self.signal_routes.take() {
            traffic.signal_routes = routes;
        }
        let objects = snapshot.objects.iter().map(|(id, place)| (*id, place.0));
        traffic
            .signal_routes
            .set_places(traffic.lanes_generation, objects);
        for id in self.sim.begin_tick(now) {
            traffic.take_off_id(id, Removal::TakenOver);
        }
        self.sim.queue_due(
            &*snapshot,
            traffic,
            now,
            if self.starting { 20.0 * 60.0 } else { 30.0 },
        );
        self.starting = false;
        let modes = self.modes;
        let plates = std::mem::take(&mut self.plates);
        let yard = Yard {
            world,
            clock,
            modes,
            plates: &plates,
        };
        // (nobody is put into a player's vehicle)
        traffic.keep_clear = traffic
            .others
            .iter()
            .map(|o| dispatch::room(&o.1))
            .collect();
        self.handover(&*snapshot, traffic, &yard, now);
        let mut tried = 0;
        // (counted on the road: the timetable remembers for a while the ones that have gone)
        let out = traffic.cars.iter().filter(|c| c.is_bus() && !c.gone);
        let room = self.max.saturating_sub(out.count());
        while room > 0 && tried < 6 {
            let Some(i) = self.sim.next_pending() else {
                break;
            };
            tried += 1;
            let result = dispatch::put_out(&mut self.sim, traffic, &yard, i, now);
            self.sim.settle(i, &result, now);
            if matches!(result, Placed::Spawned) {
                break;
            }
        }
        self.plates = plates;
    }

    fn handover(
        &mut self,
        world: &dyn omsi_sim::timetable_run::TimetableWorld,
        traffic: &mut TrafficSim,
        yard: &Yard,
        now: f64,
    ) {
        let done: Vec<u64> = traffic
            .cars
            .iter()
            .filter(|c| c.trip_done())
            .map(|c| c.id)
            .collect();
        for id in done {
            let Some(ci) = traffic.cars.iter().position(|car| car.id == id) else {
                continue;
            };
            if self.sim.tour_held(id, now) {
                continue;
            }
            let next = self.sim.next_of_car(id);
            let mut taken = false;
            if let Some(i) = next {
                if self.sim.may_take_on(i, now) {
                    let placed = match self.sim.place_departure(i, world, traffic, now, Some(ci)) {
                        Ok(route) => {
                            let reverse = self.sim.trip_of(i).train_reverse;
                            dispatch::turn_train(traffic, yard, ci, &route.section, reverse);
                            let way =
                                omsi_sim::timetable_run::tour_way(traffic, ci, &route.section);
                            let seen = hop_seen(traffic, ci, &way);
                            self.sim.take_trip_on(i, ci, route, traffic, now, way, seen)
                        }
                        Err(placed) => placed,
                    };
                    if matches!(placed, Placed::Spawned) {
                        self.sim.taken_on(i);
                        taken = true;
                    } else if matches!(placed, Placed::Early) {
                        continue;
                    }
                }
                if !taken {
                    self.sim.not_taken_on(i);
                }
            }
            if !taken && next.is_none() {
                // (the tour's last trip is over: it goes at once, as Omsi.exe's does)
                traffic.take_off_id(id, Removal::TakenOver);
                self.sim.forget_car(id);
            } else if !taken {
                traffic.release(ci);
            }
        }
        self.sim.requeue_orphans(traffic);
    }
}

/// Look for the tracks of the map's `transport` folder on the whole map, read apart from the
/// tiles the players are on (a worker's own copy, a few tiles at a time).
fn find_tracks(root: &Path, sim: &ScheduleSim, data: &WorldData) -> Option<TransitJob> {
    let mut issues = Vec::new();
    let transit = omsi_transit::TransitData::load(&data.map.map_dir, &mut issues);
    for issue in &issues {
        log::warn!("transport: {issue}");
    }
    let (root, file) = (root.to_path_buf(), data.map.map_dir.join("global.cfg"));
    let (date, objects) = (data.map.date, data.objects.clone());
    TransitJob::start(sim, Arc::new(transit), move || {
        let places = objects.iter().map(|(id, place)| (*id, place.0)).collect();
        let lanes = match crate::world::HostWorld::open(&root, &file, date) {
            Ok(mut map) => {
                let keys: Vec<_> = map.global.tiles.iter().map(|t| (t.x, t.y)).collect();
                let lanes = |key| map.lanes_for_tile(key).unwrap_or_default();
                keys.into_iter().flat_map(lanes).collect()
            }
            Err(why) => {
                log::warn!("transport: the map's tracks cannot be read: {why:#}");
                Vec::new()
            }
        };
        (lanes, places)
    })
}

/// Would a player see the tour's bus `ci` jump to the start of its next trip (`way` a hop)?
/// The server has no camera: a jump within `HOP_SEEN_M` of a player's eyes, at either end,
/// counts as seen, and the bus waits as a game's waits until nobody looks.
fn hop_seen(traffic: &TrafficSim, ci: usize, way: &omsi_sim::timetable_run::TourWay) -> bool {
    const HOP_SEEN_M: f64 = 400.0;
    let omsi_sim::timetable_run::TourWay::Hop(_, to) = way else {
        return false;
    };
    let from = traffic.cars[ci].vehicle.position;
    traffic.lan_eyes.iter().any(|eye| {
        (eye.pos - from).truncate().length() < HOP_SEEN_M
            || (eye.pos - *to).truncate().length() < HOP_SEEN_M
    })
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn legacy_zero_and_missing_limits_use_the_experimental_safety_cap() {
        assert_eq!(scheduled_budget(None), MAX_EXPERIMENTAL_SCHEDULED);
        assert_eq!(scheduled_budget(Some(0)), MAX_EXPERIMENTAL_SCHEDULED);
        assert_eq!(scheduled_budget(Some(5)), 5);
        assert_eq!(scheduled_budget(Some(12)), 12);
        assert_eq!(scheduled_budget(Some(60)), 60);
        assert_eq!(scheduled_budget(Some(64)), MAX_CONFIGURED_SCHEDULED);
        assert_eq!(scheduled_budget(Some(10_000)), MAX_CONFIGURED_SCHEDULED);
    }
}
