//! A rider who wants something of the driver gets up, walks to the front, says it there, waits
//! for the answer and goes back to their place, which stays theirs meanwhile.

use super::talk::Moment;
use super::talk_facts::doors_open;
use super::*;

/// How long (s) they wait for their own words, for the driver's answer, and after the last one.
const FOR_WORDS: f64 = 20.0;
const FOR_ANSWER: f64 = 18.0;
const AFTERWARDS: f64 = 5.0;
/// Nobody is on the way, or at the front, for longer than this (s).
const LONGEST_WAY: f64 = 45.0;
const LONGEST_STAY: f64 = 90.0;
/// A path point this near to the driver's place (m) serves where the bus has no cash desk.
const BESIDE_THE_DRIVER: f32 = 2.5;
const YOUNGEST: f32 = 10.0;

#[derive(Clone, Debug)]
pub(super) struct Visit {
    pub who: u32,
    pub moment: Moment,
    began: f64,
    set_out: bool,
    there: Option<f64>,
    /// What they came for has been taken up, and they have said it.
    told: bool,
    said: bool,
    /// What they asked, while the driver has not answered.
    pub asked: Option<String>,
    leaves: f64,
}

impl Visit {
    pub fn new(who: u32, moment: Moment, time: f64) -> Visit {
        Visit {
            who,
            moment,
            began: time,
            set_out: false,
            there: None,
            told: false,
            said: false,
            asked: None,
            leaves: f64::INFINITY,
        }
    }

    pub fn is_there(&self) -> bool {
        self.there.is_some()
    }

    /// They stand at the driver and have not said yet what they came for.
    pub fn is_ready(&self) -> bool {
        self.is_there() && !self.told
    }

    pub fn told(&mut self, time: f64) {
        (self.told, self.leaves) = (true, time + FOR_WORDS);
    }

    pub fn driver_spoke(&mut self, time: f64) {
        if self.is_there() {
            self.leaves = self.leaves.max(time + FOR_WORDS);
        }
    }

    /// After their first words they wait for an answer; the next ones are their last, unless
    /// the driver goes on.
    pub fn spoke(&mut self, text: &str, time: f64) {
        if !self.told {
            return;
        }
        let first = !std::mem::replace(&mut self.said, true);
        self.asked = first.then(|| text.to_string());
        self.leaves = time + if first { FOR_ANSWER } else { AFTERWARDS };
    }

    pub fn goes_back(&mut self) {
        self.leaves = f64::NEG_INFINITY;
    }

    fn is_over(&self, time: f64) -> bool {
        match self.there {
            Some(t) => time >= self.leaves || time - t > LONGEST_STAY || time < t,
            None => time - self.began > LONGEST_WAY || self.leaves < time || time < self.began,
        }
    }
}

impl PeopleSim {
    /// Who may go to the driver now: settled in their place, with a free way, and not about to
    /// get off.
    pub(super) fn may_go_to_driver(&self, bus: &BusNow) -> Vec<u32> {
        if doors_open(bus) || self.desk_busy.is_some() || self.talk.visit.is_some() {
            return Vec::new();
        }
        let Some(desk) = desk_of(&bus.cabin) else {
            return Vec::new();
        };
        let free = |p: &&Person| {
            let State::Pax(x) = &p.state else {
                return false;
            };
            let settled = x.task == Task::SittingInBus && x.st == 0 && x.aside.is_none();
            let settled = settled && x.inside == Some(bus.id);
            let handy = !p.carry.needs_space() && p.carry != Carry::Rollator && p.age >= YOUNGEST;
            let trip = self.trip(p, &self.talk.ride, None);
            let stays = x.stop_request_at.is_none() && !trip.there && trip.stops_left != Some(1);
            settled
                && handy
                && stays
                && x.seat.is_some()
                && way_to(&bus.cabin, x.pos, desk).is_some()
        };
        self.people.iter().filter(free).map(|p| p.id).collect()
    }

    /// Once a second: somebody who wants to sets out, and one who is gone is forgotten.
    pub(super) fn step_visit(&mut self, bus: &BusNow) {
        let Some(visit) = &self.talk.visit else {
            return;
        };
        let (id, set_out) = (visit.who, visit.set_out);
        let i = self.people.iter().position(|p| p.id == id);
        let pax = i.and_then(|i| self.pax(i));
        let still = pax.is_some_and(|x| match set_out {
            true => x.task == Task::InBusToPlace,
            false => x.task == Task::SittingInBus,
        });
        if set_out && still {
            return;
        }
        let way = || {
            let (i, x) = i.zip(pax).filter(|_| still)?;
            Some((i, x.seat?, way_to(&bus.cabin, x.pos, desk_of(&bus.cabin)?)?))
        };
        let Some((i, seat, (_, desk))) = way() else {
            self.talk.visit = None;
            return;
        };
        if debug_pax() {
            log::info!("t={:.1} pax #{id} goes to the driver", self.time);
        }
        self.move_to_place(i, seat, bus);
        self.pax_mut(i).unwrap().pt_target = Some(desk);
        if let Some(visit) = self.talk.visit.as_mut() {
            visit.set_out = true;
        }
    }

    /// Whether passenger `i` is on the way to the driver or stands there.
    pub(super) fn visits_driver(&self, i: usize) -> bool {
        let who = self.talk.visit.as_ref().filter(|v| v.set_out);
        who.is_some_and(|v| v.who == self.people[i].id)
    }

    /// Passenger `i` on their visit, in place of the way to a seat.
    pub(super) fn visit_driver(
        &mut self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) {
        let (time, on) = (self.time, self.talk.on);
        let bus = self.pax(i).and_then(|p| p.inside);
        let Some(bn) = bus.and_then(|b| bus_ix.get(&b)).map(|k| &buses[*k]) else {
            return;
        };
        let trip = self.trip(&self.people[i], &self.talk.ride, None);
        let gets_off = trip.there || trip.stops_left == Some(1);
        let Some(visit) = self.talk.visit.as_ref() else {
            return;
        };
        let asked_to_go = gets_off || doors_open(bn) || !on || bn.id != BusId::Player;
        if visit.is_over(time) || asked_to_go {
            if debug_pax() {
                let (id, there) = (visit.who, visit.is_there());
                log::info!("t={time:.1} pax #{id} leaves the driver (was there: {there})");
            }
            self.talk.visit = None;
            let seat = self.pax(i).and_then(|p| p.seat);
            self.pax_mut(i).unwrap().look_driver = false;
            match seat {
                _ if gets_off => self.set_task(i, Task::InBusToExit, buses, bus_ix, world),
                Some(seat) => self.move_to_place(i, seat, bn),
                None => self.set_task(i, Task::SittingInBus, buses, bus_ix, world),
            }
            return;
        }
        if self.pax(i).unwrap().st != 7 {
            return;
        }
        if let Some(visit) = self.talk.visit.as_mut() {
            visit.there.get_or_insert(time);
        }
        let driver = bn.cabin.data.driver_positions.first();
        let p = self.pax_mut(i).unwrap();
        if let Some(d) = driver {
            let to = (Vec3::from(d.pos).as_dvec3() - p.pos).truncate();
            p.target_yaw = to.x.atan2(to.y);
        }
        p.pax_state = 0.0;
        p.look_driver = true;
    }
}

/// The path point nearest `at` and the one at the driver, if a way joins them.
fn way_to(cabin: &Cabin, at: DVec3, desk: usize) -> Option<(usize, usize)> {
    let at = at.as_vec3();
    let from = cabin.omsi_nearest(at, &cabin.all_points(), false, false, None, None)?;
    let to = cabin.in_group(vec![Some(desk)], cabin.group_at(Some(from)))[0]?;
    (from == to || cabin.route_next(from, to).is_some()).then_some((from, to))
}

/// Where somebody stands who speaks with the driver: at the cash desk, or the path point beside
/// the driver's place.
fn desk_of(cabin: &Cabin) -> Option<usize> {
    let desk = cabin.sale.and_then(|s| s.0);
    desk.or_else(|| {
        let at = Vec3::from(cabin.data.driver_positions.first()?.pos).truncate();
        let far = |k: &usize| cabin.graph.points[*k].truncate().distance(at);
        let near = (0..cabin.graph.points.len()).min_by(|a, b| far(a).total_cmp(&far(b)))?;
        (far(&near) < BESIDE_THE_DRIVER).then_some(near)
    })
}

#[cfg(test)]
#[path = "at_the_driver_tests.rs"]
mod tests;
