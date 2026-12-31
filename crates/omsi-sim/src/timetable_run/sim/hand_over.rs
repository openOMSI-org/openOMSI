//! The player's bus given to the timetable, as OMSI 2's "AI driver" button does: it goes on
//! with its trip from where it is, and with the tour's next trips after that.

use super::place::OnRoute;
use super::*;
use crate::ai_traffic::bus_service::given::Given;

/// How far (m) a step on another leg of the trip than the bus's own counts as further away
/// (a trip may run through the same street twice).
const OTHER_LEG: f64 = 6.0;

/// The way a given bus goes on along.
pub struct GivenTrip {
    /// Its trip from the bus on: `section` begins with its lane, `s` is its place on it.
    pub placing: Placing,
    /// It stands at its first stop.
    pub at_stop: bool,
}

impl ScheduleSim {
    /// The departure `duty`'s trip is.
    /// (None for an extra bus: the AI has a bus of its own on that trip.)
    pub fn duty_departure(&self, duty: &PlayerDuty) -> Option<usize> {
        let mut out = TourBuses::default();
        if !self.extra_bus {
            self.duty_bus(duty, &mut out);
        }
        out.0.values().map(|v| v.0).min_by_key(|&i| {
            let d = &self.departures[i];
            // (its own tour before one it stands in for)
            !(d.line.eq_ignore_ascii_case(&duty.line) && d.tour.eq_ignore_ascii_case(&duty.tour))
        })
    }

    /// Where on departure `i`'s way `bus`, of type `ty`, making for stop `next` of the trip,
    /// is; `at_stop`: it stands at that stop. None when it is not on that way, or the way is
    /// not loaded there.
    pub fn place_given(
        &mut self,
        i: usize,
        next: usize,
        at_stop: bool,
        bus: &Given,
        ty: &VehicleType,
        world: &dyn TimetableWorld,
        traffic: &mut TrafficSim,
    ) -> Option<GivenTrip> {
        let trip = &self.data.trips[self.departures[i].trip];
        let trip_name = trip.name.clone();
        let stations = trip_stations(trip);
        let departure = self.dep_time(i);
        let tt = self.calls_of(i, &stations);
        let leave: Vec<f64> = tt.stations.iter().map(|s| departure + s.1).collect();
        let (steps, numbers, track) = self.steps_now(&trip_name, &stations);
        // (their numbers in the trip as the map has it, whatever way round it is led)
        let station_steps: Vec<Option<usize>> = trip_station_steps(trip, track, usize::MAX)
            .into_iter()
            .map(|n| n.and_then(|n| numbers.iter().position(|k| *k == Some(n))))
            .collect();
        add_twins(traffic, &steps);
        let slots = self.slots(world, traffic, &steps, None);
        // between which steps the bus should be: those of the way to its next stop
        let entry = |k: usize| station_steps.get(k).copied().flatten();
        let mine = |k: usize| {
            if track {
                next.checked_sub(1).and_then(entry).is_none_or(|e| k >= e)
                    && entry(next).is_none_or(|e| k <= e)
            } else {
                steps[k].leg + 1 == next || steps[k].leg == next
            }
        };
        let (at, offset, _) = slots
            .iter()
            .enumerate()
            .filter_map(|(k, slot)| {
                let Slot::Lane(l) = slot else { return None };
                let (s, d) = bus.on_lane(&traffic.net.lanes[*l])?;
                Some((k, s, d + if mine(k) { 0.0 } else { OTHER_LEG }))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let mut p = Self::route_section(
            world,
            traffic,
            OnRoute {
                trip_name,
                stations,
                departure,
                tt,
                leave,
                steps,
                track,
                station_steps,
                slots,
                leg: next,
                frac: 0.0,
                at,
                offset: offset as f64,
            },
        );
        let rail =
            traffic.net.lanes[p.section[p.start_index]].kind == crate::traffic::LaneKind::Rail;
        // the stops before the next one are the player's: served or passed
        p.served.iter_mut().take(next).for_each(|s| *s = true);
        let past: Vec<(i64, f64)> = p
            .stations
            .iter()
            .copied()
            .zip(p.leave.iter().copied())
            .take(next)
            .collect();
        p.stops.retain(|st| !past.contains(&(st.4, st.3)));
        place_stops(&traffic.net, &p.section, 0, &mut p.stops, ty, rail);
        let from = p.start_index;
        let here = at_stop
            .then(|| {
                let id = (*p.stations.get(next)?, *p.leave.get(next)?);
                p.stops.iter().position(|st| (st.4, st.3) == id)
            })
            .flatten()
            .map(|k| p.stops.remove(k));
        p.stops
            .retain(|st| st.0 > from || (st.0 == from && st.1 > p.s));
        if let Some(st) = here {
            p.stops.insert(0, (from, p.s, st.2, st.3, st.4, st.5));
        }
        p.stops.iter_mut().for_each(|st| st.0 -= from);
        p.section.drain(..from);
        p.start_index = 0;
        Some(GivenTrip {
            placing: p,
            at_stop: here.is_some(),
        })
    }

    /// The player drives their tour no more: its trips after `from` (the departure its bus is
    /// on, given to the AI), or else those still to leave, are the AI's again.
    pub fn give_tour_back(&mut self, from: Option<usize>) {
        let mine: Vec<usize> = (0..self.departures.len())
            .filter(|&i| self.is_player_tour(i))
            .collect();
        self.player_tour = None;
        self.player_departure = None;
        self.purge_player_tour = false;
        self.find_twins();
        // (on a day their tour does not run: the AI drives this one trip to its end)
        let goes_on = from.filter(|&i| !self.runs(i));
        self.off_day_driven.extend(goes_on);
        let after = from.map_or(self.last_tod, |i| self.departures[i].time);
        let mut n = 0;
        for i in mine {
            let d = &self.departures[i];
            if Some(i) == from || d.one_off || d.time <= after || self.is_player_tour(i) {
                continue;
            }
            self.departures[i].spawned = false;
            n += 1;
        }
        log::info!("timetable: the player's tour is the AI's again: {n} departures to come");
    }
}

#[cfg(test)]
#[path = "hand_over_tests.rs"]
mod tests;
