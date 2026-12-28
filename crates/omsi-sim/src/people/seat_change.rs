//! Who stands in the bus sits down once a seat comes free, and somebody who does not need a
//! preferential seat gets up for a rider who does. OMSI's riders keep the place they were
//! given as they got in; here one that stands because the seats were full takes the nearest
//! seat given up near them. Who chose to stand (`stand_chance`, a short ride by the door)
//! goes on standing, and so does who gets off soon.

use super::*;

/// Seconds between two looks round the buses: one rider of a bus changes place at a time.
const LOOK_EVERY: f64 = 1.0;
/// How far a rider goes for a seat, and one who needs it (m along the aisle).
const REACH: f32 = 6.0;
const REACH_PRIORITY: f32 = 12.0;
/// The same deck: no farther up or down than this (m).
const DECK: f32 = 1.0;
/// Somebody on the way out this near the seat (m) has not left it yet.
const LEAVING: f64 = 0.8;
/// Who rides no farther than this (km) stays where they stand.
const NEARLY_THERE: f64 = 0.4;

/// A rider in their place, as the look finds them.
#[derive(Clone, Copy)]
struct Rider {
    i: usize,
    seat: usize,
    priority: bool,
    /// They stand, and would sit.
    wants: bool,
}

impl PeopleSim {
    /// Place `k` of the bus is passenger `i`'s, who boards. Given a standing place while a
    /// seat was free they chose it; with the seats full, some would rather stand all the same.
    pub(super) fn take_place(&mut self, i: usize, k: usize, bn: &BusNow, off: &[bool]) {
        let places = &bn.cabin.seats;
        let stands = places.get(k).is_some_and(|s| !s.seated) && !self.wants_priority_seat(i) && {
            let taken = self.seats.get(&bn.id);
            (0..places.len()).any(|s| sits_free(places, taken, off, s))
                || (self.rand_f() as f32) < self.stand_chance
        };
        let p = self.pax_mut(i).unwrap();
        p.seat = Some(k);
        p.stands = stands;
    }

    /// Once a second: a standing rider of each bus to a free seat, those who need one first.
    pub(super) fn seats_come_free(&mut self, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>) {
        if self.mirror || self.time < self.seat_look {
            return;
        }
        self.seat_look = self.time + LOOK_EVERY;
        let mut riders: HashMap<BusId, Vec<Rider>> = HashMap::new();
        for i in 0..self.people.len() {
            if let Some((bus, r)) = self.rider(i, buses, bus_ix) {
                riders.entry(bus).or_default().push(r);
            }
        }
        // (a bus where nobody would sit is done with here: most of them)
        riders.retain(|_, r| r.iter().any(|r| r.wants));
        for bn in buses {
            if let Some(riders) = riders.get(&bn.id) {
                if !self.sit_down(bn, riders) {
                    self.get_up_for(bn, riders);
                }
            }
        }
    }

    /// Person `i` as a rider settled in their place, neither walking nor on the way out.
    fn rider(
        &self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> Option<(BusId, Rider)> {
        let p = self.pax(i)?;
        if p.task != Task::SittingInBus || p.st != 0 || p.aside.is_some() || p.is_inspector {
            return None;
        }
        let bus = p.inside?;
        let bn = &buses[*bus_ix.get(&bus)?];
        let seat = p.seat?;
        let place = bn.cabin.seats.get(seat)?;
        let km = self.odometer.get(&bus).copied().unwrap_or(0.0);
        let by_distance = p.alt_seen || p.dest.is_none();
        let nearly_there = p.stop_request_at.is_some()
            || (by_distance && p.km_start + p.ride_km as f64 - km < NEARLY_THERE);
        if place.wheelchair || self.people[i].carry.needs_space() || nearly_there {
            return None;
        }
        let r = Rider {
            i,
            seat,
            priority: self.wants_priority_seat(i),
            wants: !place.seated && !p.stands,
        };
        Some((bus, r))
    }

    /// The nearest free seat and the rider it goes to; false where none is in reach.
    fn sit_down(&mut self, bn: &BusNow, riders: &[Rider]) -> bool {
        let places = &bn.cabin.seats;
        let taken = self.seats.get(&bn.id);
        let free: Vec<usize> = (0..places.len())
            .filter(|&k| sits_free(places, taken, &bn.places_off, k) && !self.being_left(bn, k))
            .collect();
        for priority in [true, false] {
            let seats = super::pax_stops::by_preference(free.clone(), places, priority);
            let best = (riders.iter())
                .filter(|r| r.wants && r.priority == priority)
                .flat_map(|r| seats.iter().map(move |&k| (r, k)))
                .filter_map(|(r, k)| Some((r, k, near(places, r, k)?)))
                .min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((r, k, _)) = best {
                self.change_place(r.i, r.seat, k, bn);
                return true;
            }
        }
        false
    }

    /// Nothing free: somebody on a preferential seat who has no need of it gives it to a
    /// standing rider who does, and stands in a free place or else in theirs.
    fn get_up_for(&mut self, bn: &BusNow, riders: &[Rider]) {
        let places = &bn.cabin.seats;
        let sitter = |r: &&Rider| places[r.seat].preferential && !r.priority;
        let best = (riders.iter())
            .filter(|r| r.wants && r.priority)
            .flat_map(|r| riders.iter().filter(sitter).map(move |s| (r, s)))
            .filter_map(|(r, s)| Some((*r, *s, near(places, r, s.seat)?)))
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((needs, sits, _)) = best else {
            return;
        };
        let taken = self.seats.get(&bn.id);
        let stand = (0..places.len())
            .filter(|&k| !places[k].seated && usable(places, taken, &bn.places_off, k))
            .filter_map(|k| Some((k, near(places, &sits, k)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match stand {
            Some((k, _)) => self.change_place(sits.i, sits.seat, k, bn),
            None => self.move_to_place(sits.i, needs.seat, bn),
        }
        if stand.is_some() {
            self.free_seat(bn.id, needs.seat);
        }
        if let Some(taken) = self.seats.get_mut(&bn.id) {
            taken[sits.seat] = true;
        }
        self.move_to_place(needs.i, sits.seat, bn);
    }

    /// Rider `i` gives up place `from` for the free place `to` and walks there.
    fn change_place(&mut self, i: usize, from: usize, to: usize, bn: &BusNow) {
        let n = bn.cabin.seats.len();
        let taken = self.seats.entry(bn.id).or_insert_with(|| vec![false; n]);
        if taken.len() < n {
            taken.resize(n, false);
        }
        taken[from] = false;
        taken[to] = true;
        if debug_pax() {
            log::info!(
                "t={:.1} {} goes from place {from} to {to} of {:?}",
                self.time,
                self.people[i].label(),
                bn.id
            );
        }
        self.move_to_place(i, to, bn);
    }

    /// Whether who sat on seat `k` is still getting up from it.
    fn being_left(&self, bn: &BusNow, k: usize) -> bool {
        let at = bn.cabin.seats[k].floor.as_dvec3().truncate();
        self.people.iter().any(|p| {
            matches!(&p.state, State::Pax(x) if x.inside == Some(bn.id)
                && x.task == Task::InBusToExit
                && x.pos.truncate().distance(at) < LEAVING)
        })
    }
}

/// A place anybody may take: not taken, not switched off (#721) and no wheelchair bay.
fn usable(places: &[Seat], taken: Option<&Vec<bool>>, off: &[bool], k: usize) -> bool {
    !places[k].wheelchair
        && !off.get(k).copied().unwrap_or(false)
        && !taken.is_some_and(|t| t.get(k).copied().unwrap_or(false))
}

fn sits_free(places: &[Seat], taken: Option<&Vec<bool>>, off: &[bool], k: usize) -> bool {
    places[k].seated && usable(places, taken, off, k)
}

/// How far place `k` is from rider `r`'s, where they would go there: on their deck, in the
/// sections they can walk to.
fn near(places: &[Seat], r: &Rider, k: usize) -> Option<f32> {
    let (a, b) = (&places[r.seat], &places[k]);
    let d = (a.floor - b.floor).truncate().length();
    let reach = if r.priority { REACH_PRIORITY } else { REACH };
    let same = a.group == b.group && (a.floor.z - b.floor.z).abs() < DECK;
    (same && d <= reach).then_some(d)
}

#[cfg(test)]
#[path = "seat_change_tests.rs"]
mod tests;
