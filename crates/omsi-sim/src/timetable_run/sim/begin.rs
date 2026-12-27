//! A new vehicle for a trip: where on its way it begins, the stops it still has, and the trip
//! it is on. The game and the dedicated server put their timetable vehicles out with it.

use super::*;
use crate::traffic::Network;

/// A stop on a route: its lane's place in it, how far along the lane, the bay's offset, the
/// departure, the stop's object, the side.
type RouteStop = (usize, f32, f32, f64, i64, f32);

/// Where a trip's vehicle begins (`begins`).
#[derive(Debug, PartialEq)]
pub enum Begins {
    /// On the lane of this place in the section, so far along it (m).
    At(usize, f32),
    /// It would stand in the road for its whole layover: it is put out at this time.
    Later(f64),
}

/// Where a new vehicle whose trip's step is `at` (place in `section`, metres along the lane)
/// begins. One a few metres short of its next stop (`stops`, placed on the section) stands at
/// it, half a metre short, so that it is served: starting before it, it had to pull over into
/// the stop - often a lane over - in less than its own length. `layover`: a road vehicle's
/// departure and the time of day, for one that has to drive up to its first stop first.
pub fn begins(
    net: &Network,
    section: &[usize],
    at: (usize, f32),
    stops: &[RouteStop],
    layover: Option<(f64, f64)>,
) -> Begins {
    let (mut k, mut s) = at;
    while k + 1 < section.len() && s > net.lanes[section[k]].length() {
        s -= net.lanes[section[k]].length();
        k += 1;
    }
    let Some(&(ri, ss, ..)) = stops.iter().find(|st| st.0 > k || (st.0 == k && st.1 > s)) else {
        return Begins::At(k, s);
    };
    let mut d = ss - s;
    for i in k..ri {
        if !net.parallel(section[i], section[i + 1]) {
            d += net.lanes[section[i]].length();
        }
    }
    if d < 25.0 {
        return Begins::At(ri, (ss - 0.5).max(0.0));
    }
    let later = layover.and_then(|(departure, now)| {
        super::take_on::drive_up_at(departure, d).filter(|&at| now < at)
    });
    match later {
        Some(at) => Begins::Later(at),
        None => Begins::At(k, s),
    }
}

/// The stops a vehicle beginning `s` metres along lane `start` of the section still has, on the
/// route from that lane on.
pub fn stops_ahead(stops: Vec<RouteStop>, start: usize, s: f32) -> Vec<RouteStop> {
    stops
        .into_iter()
        .filter(|(ri, ss, ..)| *ri > start || (*ri == start && *ss > s))
        .map(|(ri, ss, lat, t, id, side)| (ri - start, ss, lat, t, id, side))
        .collect()
}

impl ScheduleSim {
    /// Timetable bus `ci`, put on the road `s` metres into its first lane, is on departure
    /// `i`'s trip: its terminus, its stops' kinds and its displays. `open`: more of the way
    /// comes with the tiles (`carry_later`).
    pub fn enter_trip(
        &self,
        i: usize,
        traffic: &mut TrafficSim,
        ci: usize,
        s: f32,
        day_time: f64,
        open: bool,
    ) {
        let names = self.trip_stop_names(self.trip_index(i));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let trip = self.trip_of(i);
        let stations = trip_stations(&trip);
        let (line, terminus) = (self.display_line(i), trip.terminus.clone());
        let (always, early, holds) = self.special_stops(i);
        let car = &mut traffic.cars[ci];
        // on its layover while the trip's first station is still ahead of it (it may lie on
        // a part of the track that is not loaded): it waits there for its departure
        if let Some(b) = car.bus.as_mut() {
            b.put_on_trip(stations.first().copied(), self.departs_at(i), day_time, s);
            b.route_open = open;
            b.terminus = terminus.clone();
            b.last_stop = stations.last().copied();
            b.always = always;
            b.serve_early = early;
            b.holds = holds;
        }
        // the bus scripts read the line/terminus for their displays
        if let Some(k) = car.vehicle.ty.program.str_var("Linie") {
            car.vehicle.state.str_vars[k as usize] = line.clone();
        }
        let hof = car.vehicle.host.hof.clone();
        set_ai_destination(&mut car.vehicle, hof.as_deref(), &line, &terminus, &names);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stops_a_vehicle_has_passed_are_not_its_any_more() {
        let stop = |ri, s| (ri, s, 0.0, 0.0, 1, 1.0);
        let all = vec![stop(0, 5.0), stop(1, 5.0), stop(1, 30.0), stop(3, 0.0)];
        assert_eq!(stops_ahead(all, 1, 20.0), [stop(0, 30.0), stop(2, 0.0)]);
    }

    #[test]
    fn a_vehicle_begins_on_its_way_or_at_the_stop_just_ahead() {
        use crate::traffic::{LaneBuilder, LaneKind};
        let at = |y| glam::DVec3::new(0.0, y, 0.0);
        let lane = |y| LaneBuilder::arc(at(y), 0.0, 100.0, 0.0, 0.0, LaneKind::Street, 3.0);
        let mut net = Network {
            lanes: vec![lane(0.0), lane(100.0), lane(200.0)],
            ..Default::default()
        };
        net.link(1.5);
        let way = [0, 1, 2];
        let stop = [(1, 90.0, 0.0, 0.0, 1, 1.0)];
        let on = |s, layover| begins(&net, &way, (0, s), &stop, layover);
        // (120 m along the way are 20 m into its second lane)
        assert_eq!(on(120.0, None), Begins::At(1, 20.0));
        assert_eq!(on(170.0, None), Begins::At(1, 89.5), "at the stop");
        assert_eq!(on(195.0, None), Begins::At(1, 95.0), "past it");
        // ten minutes early and 70 m before its first stop: later, and then at once
        let Begins::Later(when) = on(120.0, Some((600.0, 0.0))) else {
            panic!("it would stand in the road");
        };
        assert!((400.0..600.0).contains(&when), "{when}");
        assert_eq!(on(120.0, Some((600.0, when))), Begins::At(1, 20.0));
    }
}
