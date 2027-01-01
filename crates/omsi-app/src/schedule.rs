//! Scheduled AI buses: the map's timetable lines (`TTData`) put buses on their tracks at the
//! tour departure times; they follow the track lanes and stop at the trip's stations.
//!
//! The timetable itself is omsi-sim's `timetable_run` (`ScheduleSim`: the departures and
//! which are due, the tours' vehicles, the routes on the lanes, the departure boards; the
//! trip times, the IBIS, the player's duty), which does not touch the GPU. `Schedule` holds
//! it (`Deref` to `ScheduleSim`) with what the GPU needs: `fleet` reads and uploads the
//! vehicles ahead, `dispatch` and `spawn` put the buses on the road and take them off.

mod dispatch;
mod fleet;
pub(crate) use fleet::trim_fleet;
mod given;
mod spawn;
#[cfg(test)]
pub(crate) mod tests;

use crate::scene::World;
use crate::traffic::Traffic;
use crate::view_sync::traffic::TrafficView;
use hashbrown::{HashMap, HashSet};
use omsi_sim::VehicleType;
use std::path::Path;
use std::sync::Arc;

use omsi_sim::timetable_run::*;

#[cfg(test)]
pub(crate) use omsi_sim::timetable_run::set_player_destination_at;
pub(crate) use omsi_sim::timetable_run::{
    BlindPick, has_roller_blind, hhmm, ibis_stop_index, player_ibis, set_ai_destination,
    set_ai_destination_at, set_player_destination_directly, set_player_destination_with_display,
    shown_destination, turn_roller_blind,
};
pub use omsi_sim::timetable_run::{PlannedStop, PlannedTrip, PlayerDuty};

/// The timetable (`ScheduleSim`, which everything of the timetable reads through `Deref`)
/// with the vehicle sets it reads and uploads ahead for the GPU.
pub struct Schedule {
    pub sim: ScheduleSim,
    next_number: usize,
    /// Vehicle sets being read ahead on the workers, with the type to upload them with, and
    /// those read and waiting for their upload.
    fleet_reading: HashMap<crate::scene::VehicleKey, Arc<VehicleType>>,
    fleet_ready: Arc<parking_lot::Mutex<Vec<crate::scene::VehicleKey>>>,
    /// Time of day of the last look at the next departures' vehicles.
    fleet_check: f64,
    /// Vehicle sets a departure needed that were not on the GPU: read ahead before the
    /// departure is tried again (see `Schedule::sets_ready`), not built on the frame it
    /// is put on the road.
    fleet_wanted: Vec<(Arc<VehicleType>, Option<usize>)>,
    /// Where the player is (the frame sets it): the fleet reads ahead only the vehicles of
    /// the trips that come within `fleet::FLEET_NEAR` of it. Empty: every trip's.
    pub(crate) fleet_near: Vec<glam::DVec3>,
    /// The tiles each trip runs over (by its index in the timetable), worked out once.
    trip_tiles: HashMap<usize, Vec<(i32, i32)>>,
    /// Seconds until the next look for due departures (see `frame_traffic`).
    pub(crate) tick_t: f32,
    /// The tracks of the map's transport routes, being found on a worker once the map's whole
    /// network is read.
    transit_job: Option<omsi_sim::timetable_run::TransitJob>,
}

impl std::ops::Deref for Schedule {
    type Target = ScheduleSim;
    fn deref(&self) -> &ScheduleSim {
        &self.sim
    }
}

impl std::ops::DerefMut for Schedule {
    fn deref_mut(&mut self) -> &mut ScheduleSim {
        &mut self.sim
    }
}

impl Schedule {
    /// `clock` gives the date: tours carry a validity mask (bits 0-6 Monday…Sunday, 7 public
    /// holiday, 8 school days, 9 school holidays) that selects which run today.
    pub fn new(root: &Path, world: &World, clock: &omsi_sim::SimClock) -> Schedule {
        let mut sim = ScheduleSim::new(root, &*world.data(), clock);
        sim.set_extra_bus(crate::settings::Settings::load().extra_bus);
        Schedule {
            sim,
            next_number: 0,
            fleet_reading: HashMap::new(),
            fleet_ready: Default::default(),
            fleet_check: f64::NEG_INFINITY,
            fleet_wanted: Vec::new(),
            fleet_near: Vec::new(),
            trip_tiles: HashMap::new(),
            // (a second after the population's, never in the same frame)
            tick_t: 1.0,
            transit_job: None,
        }
    }

    /// Find the tracks of the trips made from the map's transport routes and the lanes of its
    /// signalling blocks: the whole map's network is read on a worker (the navigator reads the
    /// same), the trips and blocks routed over it, and the result taken by `poll_transit`. The
    /// trips' departures wait until then.
    pub fn start_transit(&mut self, world: Arc<World>) {
        if self.transit_job.is_none() {
            let transit = world.transit.clone();
            self.transit_job =
                omsi_sim::timetable_run::TransitJob::start(&self.sim, transit, move || {
                    let m = world.navigation_map();
                    (m.lanes, m.places.into_iter().collect())
                });
        }
    }

    /// Install what the worker found, if it has finished: the trips' tracks go into the
    /// timetable, the blocks are returned for the traffic.
    pub fn poll_transit(&mut self) -> Option<Vec<omsi_sim::ai_traffic::blocks::BlockDef>> {
        let defs = self.transit_job.as_ref()?.poll(&mut self.sim)?;
        self.transit_job = None;
        Some(defs)
    }

    /// The lanes a trip runs on (for the navigator): its track, else the station links
    /// between its stops, as far as the tiles have brought them - and whether that is all.
    pub fn trip_route(
        &self,
        world: &World,
        traffic: &Traffic,
        trip_name: &str,
    ) -> (Vec<usize>, bool) {
        self.sim.trip_route(&*world.data(), &traffic.sim, trip_name)
    }

    /// The lanes a trip is driven on (see `ScheduleSim::trip_way`).
    pub fn trip_way(&self, world: &World, traffic: &mut Traffic, trip_name: &str) -> Vec<usize> {
        self.sim
            .trip_way(&*world.data(), &mut traffic.sim, trip_name)
    }

    /// `OMSI_CHECK_TRIPS=1`: the routes of every trip on the loaded lanes checked (see
    /// `ScheduleSim::check_routes`).
    pub fn check_routes(&self, world: &World, traffic: &mut Traffic) {
        self.sim.check_routes(&*world.data(), &mut traffic.sim)
    }

    /// Assign the player a tour of a line (see `ScheduleSim::player_duty`).
    pub fn player_duty(
        &mut self,
        world: &World,
        line: &str,
        tour: &str,
        now: f64,
        trip: Option<&str>,
        whole_tour: bool,
    ) -> Result<PlayerDuty, String> {
        self.sim
            .player_duty(&*world.data(), line, tour, now, trip, whole_tour)
    }

    /// Make the departure boards of the stops whose displays are near
    /// (`World::timetable_boards`), and hand the scenery the time of day. The boards are
    /// made at most once a second: the buses due at each stop in the next two hours,
    /// soonest first - the timetable buses with the delay they run with, and the player's.
    pub fn update_boards(
        &mut self,
        world: &World,
        traffic: Option<&Traffic>,
        duty: Option<&PlayerDuty>,
        clock: &omsi_sim::SimClock,
    ) {
        let now = clock.time;
        let mut boards = world.timetable_boards.lock();
        boards.clock = Some(clock.clone());
        // (a stop a page asks for anew is made at once, not up to a second later: the boards of
        // the map's own displays may just have been made without it)
        let new_name = boards
            .wanted_names
            .iter()
            .any(|k| !boards.departures.contains_key(k));
        if (self.sim.boards_fresh(now) && !new_name)
            || (boards.wanted.is_empty() && boards.wanted_names.is_empty())
        {
            return;
        }
        let (wanted, wanted_names) = (boards.wanted.clone(), boards.wanted_names.clone());
        let (by_stop, departures) =
            self.sim
                .make_boards(traffic.map(|t| &t.sim), wanted, wanted_names, duty, clock);
        boards.by_stop = std::sync::Arc::new(by_stop);
        boards.departures = std::sync::Arc::new(departures);
        boards.departures_gen = boards.departures_gen.wrapping_add(1);
    }
}

impl Schedule {
    /// The timetable buses on the road, for outside tools (`telemetry`): line, tour, trip file,
    /// next stop (map object), standing at it, delay, position and fleet number of each.
    pub fn telemetry_ai(&self, traffic: Option<&crate::traffic::Traffic>) -> serde_json::Value {
        let Some(t) = traffic else {
            return serde_json::Value::Array(Vec::new());
        };
        let list = self.sim.ai_bus_rows(&t.sim);
        serde_json::Value::Array(
            list.into_iter()
                .map(|b| {
                    serde_json::json!({
                        "id": b.id,
                        "line": b.line,
                        "tour": b.tour,
                        "trip": b.trip,
                        "terminus": b.terminus,
                        "depart": b.depart,
                        "next_stop_id": b.next_stop_id,
                        "at_stop": b.at_stop,
                        "trip_done": b.trip_done,
                        "delay_s": b.delay_s,
                        "x": b.x, "y": b.y,
                        "number": b.number,
                    })
                })
                .collect(),
        )
    }
}
