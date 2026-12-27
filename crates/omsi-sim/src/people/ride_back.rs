//! Riders who get in shortly before the last stop, stay in the bus there and ride back on the
//! player's next trip (`PeopleSim::ride_back`).

use super::*;

/// How many stops before the trip's last one they get in at the earliest, and the share of
/// those getting in there who ride back.
const STOPS_BEFORE_LAST: usize = 3;
const RIDE_BACK_CHANCE: f64 = 0.25;
/// The next trip leaves from about where this one ends (m).
const SAME_PLACE: f64 = 300.0;

fn same_trip(a: &DutyTrip, b: &DutyTrip) -> bool {
    a.name == b.name && a.departure == b.departure
}

impl PeopleSim {
    /// Person `i` gets into `bus`: near the end of the player's trip some go to a stop of the
    /// next trip instead, one this trip does not call at any more.
    pub(super) fn maybe_ride_back(&mut self, i: usize, bus: BusId, world: &dyn World) {
        if !self.ride_back || bus != BusId::Player {
            return;
        }
        let Some((ahead, back)) = self.stops_back(i, world) else {
            return;
        };
        if self.rand_f() >= RIDE_BACK_CHANCE {
            return;
        }
        if let Some(dest) = self.draw_stop(&ahead) {
            let p = self.pax_mut(i).unwrap();
            p.dest = Some(dest);
            p.rides_back = Some(back);
        }
    }

    /// The stops person `i`, getting in now, may ride back to by weight, and that trip.
    fn stops_back(
        &self,
        i: usize,
        world: &dyn World,
    ) -> Option<(Vec<(String, f32)>, Arc<DutyTrip>)> {
        let p = self.pax(i).filter(|p| !p.is_inspector)?;
        let id = p.stop?;
        let stop = self.stops.get(&id)?;
        let (trip, next, false) = self.duty.as_ref()? else {
            return None;
        };
        let back = trip.next_trip.clone()?;
        // (the duty counts a stop served 35 m on)
        let from = next.saturating_sub(1);
        let calls = || (from..trip.stops.len()).filter(|k| trip.stops[*k].2);
        // (by its number first: the stop before may have the same name)
        let here = (calls().find(|k| trip.stops[*k].0 == id))
            .or_else(|| calls().find(|k| stop.is_named(&trip.stops[*k].1)))?;
        let left: Vec<_> = trip.stops[here + 1..].iter().filter(|s| s.2).collect();
        if !(1..=STOPS_BEFORE_LAST).contains(&left.len()) {
            return None;
        }
        let place = |id: i64| self.stops.get(&id).map(|s| s.pos);
        let (end, start) = (place(left.last()?.0), place(back.stops.first()?.0));
        if (end.zip(start)).is_some_and(|(a, b)| (a - b).length() > SAME_PLACE) {
            return None;
        }
        let ahead = (back.stops.iter().skip(1))
            .filter(|(_, name, calls)| {
                *calls
                    && !stop.is_named(name)
                    && !left.iter().any(|(_, n, _)| n.trim() == name.trim())
            })
            .map(|(id, name, _)| (name.clone(), world.stop_exit_weight(*id)))
            .filter(|s| s.1 > 0.0)
            .collect();
        Some((ahead, back))
    }

    /// Whether rider `i` of `bus` stays in whatever the stops say: riding back, until the bus
    /// has left on that trip. From then on they are a rider like any other, who got in there.
    pub(super) fn stays_for_way_back(&mut self, i: usize, bus: BusId, km: f64) -> bool {
        let Some(back) = self.pax(i).and_then(|p| p.rides_back.clone()) else {
            return false;
        };
        let (stays, left) = match &self.duty {
            Some((trip, next, _)) if bus == BusId::Player => {
                let on_it = same_trip(trip, &back);
                let before = (trip.next_trip.as_ref()).is_some_and(|t| same_trip(t, &back));
                (before || (on_it && *next == 0), on_it)
            }
            _ => (false, false),
        };
        if !stays {
            let p = self.pax_mut(i).unwrap();
            p.rides_back = None;
            if left {
                p.boarded_km = Some(km);
            }
        }
        // (still at the stop they left just now)
        stays || left
    }
}

#[cfg(test)]
#[path = "ride_back_tests.rs"]
mod ride_back_tests;
