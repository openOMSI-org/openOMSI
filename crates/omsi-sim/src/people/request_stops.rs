//! Which stops a bus calls at only when somebody asks: with `hail_requests_only` the people
//! waiting signal at those alone (#4969).

use super::{BusId, PeopleSim};
use crate::ai_traffic::TrafficSim;

impl PeopleSim {
    /// Note the stops each bus serves in any case. A bus without a timetable (free drive) has
    /// none: nothing says it stops, so people signal to it.
    pub(super) fn list_stops_anyway(&mut self, traffic: Option<&TrafficSim>) {
        self.stops_anyway.clear();
        if !self.hail_requests_only || !(self.visual_hailing || self.visual_full_bus_reaction) {
            return;
        }
        if let (Some((trip, ..)), Some((name, departure, stops))) =
            (&self.duty, &self.duty_stops_anyway)
        {
            if trip.name == *name && trip.departure == *departure {
                self.stops_anyway.insert(BusId::Player, stops.clone());
            }
        }
        for car in traffic.iter().flat_map(|t| &t.cars) {
            if let Some(bus) = &car.bus {
                self.stops_anyway
                    .insert(BusId::Ai(car.id), bus.stops_anyway());
            }
        }
    }

    /// Whether people at `stop` have to signal for `bus` to call there.
    pub(super) fn on_request(&self, bus: BusId, stop: i64) -> bool {
        self.stops_anyway
            .get(&bus)
            .is_none_or(|stops| !stops.contains(&stop))
    }
}
