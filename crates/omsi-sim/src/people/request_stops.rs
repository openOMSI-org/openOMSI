//! Which stops a bus calls at only when somebody asks: with `hail_requests_only` the people
//! waiting signal at those alone (#4969).

use super::{BusId, PeopleSim};
use crate::ai_traffic::TrafficSim;

impl PeopleSim {
    /// Note the stops each bus serves in any case. A bus without a timetable (free drive) has
    /// none: nothing says it stops, so people signal to it.
    pub(super) fn list_stops_anyway(&mut self, traffic: Option<&TrafficSim>) {
        self.stops_anyway.clear();
        if !self.hail_requests_only || !self.visual_hailing {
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

    /// Whether person `i` signals to `bus`: it calls at their stop only when somebody asks.
    /// For the raised hand alone; that a bus comes in full is seen at every stop.
    pub(crate) fn signals_to(&self, i: usize, bus: BusId) -> bool {
        let Some(stops) = self.stops_anyway.get(&bus) else {
            return true;
        };
        let stop = self.pax(i).and_then(|p| p.stop);
        stop.is_none_or(|stop| !stops.contains(&stop))
    }
}
