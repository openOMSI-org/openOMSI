//! Passengers at the stops: the buses standing there, who boards which, the waiting places.

use super::*;

// For a two-sided stop, choose the passenger's physical side before the doors
// open. A stop box may lie on the centreline or behind a platform.
fn platform_side(local_x: f32) -> Option<f32> {
    (local_x.is_finite() && local_x.abs() > 0.75).then(|| local_x.signum())
}

fn boarding_side(side: u8, left_hand: bool, local_x: f32) -> Option<f32> {
    match side {
        0 | 1 => Some(if left_hand != (side == 1) { -1.0 } else { 1.0 }),
        _ => platform_side(local_x),
    }
}

pub(super) fn entry_on_platform(side: Option<f32>, door_side: f32) -> bool {
    side.is_none_or(|wanted| wanted == door_side)
}

/// Somebody waiting at a stop, as far as it decides which bus takes them there.
pub(super) struct Waiter<'a> {
    /// The line record of the stop they wait for, and where they go.
    pub line: Option<usize>,
    pub dest: Option<&'a str>,
    /// The bus they have just changed from.
    pub transfer_from: Option<BusId>,
    pub carry: Carry,
    pub position: DVec3,
}

/// How far a track lies from the pole of a stop of its own (m).
const TRACK_BESIDE: f64 = 10.0;

/// Whether some part of the train `bn` stands beside the stop `s` (`fwd`: the way it runs).
/// Omsi.exe asks no stop box of a rail vehicle, only that it is near (0x62bf3b): the box, two
/// metres either side of the pole, is a kerb's and leaves out a track beside a platform. Near
/// alone sent the people off to a tram held at a light before its platform, and over the
/// tracks to a train at another one.
fn alongside(bn: &BusNow, s: &PaxStop, fwd: DVec2) -> bool {
    let at = |p: DVec3| (p - s.pos).truncate().dot(fwd);
    let front = at(bn.pos) + bn.centre.y + bn.half.y;
    let rear = (bn.trailers.iter())
        .map(|t| at(t.pos) + t.centre.y - t.half.y)
        .fold(at(bn.pos) + bn.centre.y - bn.half.y, f64::min);
    let reach = (s.length as f64).max(10.0);
    let aside = (bn.pos - s.pos).truncate().perp_dot(fwd).abs();
    aside < TRACK_BESIDE && front > -reach && rear < reach
}

impl PeopleSim {
    pub(crate) fn visual_hail_range(d: DVec3, forward: DVec2) -> bool {
        d.is_finite()
            && d.length_squared() <= 60.0 * 60.0
            && d.truncate().dot(forward) <= 12.0
            && (d.x * forward.y - d.y * forward.x).abs() <= 14.0
            && d.z.abs() < 8.0
    }

    /// `walk_street` for somebody off a bus: where the stop has no pavement to go on
    /// along, they walk to `away` first (`State::Leaving`) instead of standing in the door.
    #[allow(clippy::too_many_arguments)]
    pub fn walk_street_from_bus(
        &mut self,
        i: usize,
        at: DVec3,
        heading: f64,
        stop: Option<i64>,
        away: DVec3,
        world: &dyn World,
        remove: &mut Vec<usize>,
    ) {
        self.walk_street(i, at, heading, stop, world, remove);
        if matches!(self.people[i].state, State::Standing) {
            self.people[i].state = State::Leaving { to: away };
        }
    }

    /// sub_626818 / task 8: on as a pedestrian along the pavement from the stop - or gone
    /// when there is none.
    pub fn walk_street(
        &mut self,
        i: usize,
        at: DVec3,
        heading: f64,
        stop: Option<i64>,
        world: &dyn World,
        remove: &mut Vec<usize>,
    ) {
        let _ = world;
        self.walk_street_plain(i, at, heading, stop, remove)
    }

    pub fn walk_street_plain(
        &mut self,
        i: usize,
        at: DVec3,
        heading: f64,
        stop: Option<i64>,
        remove: &mut Vec<usize>,
    ) {
        let lane = stop.and_then(|s| self.stops.get(&s)).and_then(|s| s.lane);
        let p = &mut self.people[i];
        p.position = at;
        p.heading = heading;
        p.place = Place::Ground;
        p.interior = 0.0;
        p.vel = DVec2::ZERO;
        p.t_state = 0.0;
        let _ = &remove;
        match (lane, self.ped.as_ref()) {
            (Some((l, s)), Some(_)) => {
                let leg = Leg {
                    lane: l,
                    a: s,
                    b: s,
                };
                p.state = State::Strolling(PedWalk::new(vec![leg], true, 0.0));
            }
            _ => p.state = State::Standing,
        }
    }
}

impl PeopleSim {
    /// Cosmetic recognition before door/path availability. Does not reserve a place,
    /// choose a task or change which bus anybody actually boards.
    pub fn visual_hail_bus(&self, i: usize, buses: &[BusNow]) -> Option<(BusId, bool, DVec3)> {
        let p = self.pax(i)?;
        // Passengers waiting at the stop can signal. Once a bus has been chosen they may
        // wait at the gather point or at a shut door with their feet still; those states
        // must signal too. Turning a walking pose would slide the feet sideways, so a
        // passenger on the way there (state 1) is left out (#4356).
        if p.inside.is_some()
            || !matches!(
                p.task,
                Task::WaitingForBus | Task::ToBus | Task::WalkingToBus
            )
            || (p.task != Task::WaitingForBus && !matches!(p.st, 2 | 3))
        {
            return None;
        }
        let committed = p.task != Task::WaitingForBus;
        let stop = p.stop?;
        let s = self.stops.get(&stop)?;
        let heading = s.heading.to_radians();
        let forward = DVec2::new(heading.sin(), heading.cos());
        // A passenger still waiting matches by route; one committed to a bus hails that
        // bus only, as before the foot-sliding fix (#4356).
        let termini = if committed {
            None
        } else {
            Some(&s.lines.get(p.line?)?.1)
        };
        buses
            .iter()
            .filter(|b| {
                if matches!(b.takes, Takes::Nobody) {
                    return false;
                }
                let d = b.pos - s.pos;
                // (a tram is driven both ways: ahead is where it goes)
                let dir = if b.cabin.rail {
                    b.fwd() * if b.speed < -0.1 { -1.0 } else { 1.0 }
                } else {
                    forward
                };
                if !Self::visual_hail_range(d, dir)
                    || (b.pos - self.people[i].position).length_squared() > 60.0 * 60.0
                    || (!b.cabin.rail && b.fwd().dot(forward) <= 0.0)
                    || b.served.is_some_and(|id| id != stop)
                {
                    return false;
                }
                if b.route.as_ref().is_some_and(|r| r.is_last_stop(s)) {
                    return false;
                }
                match termini {
                    Some(termini) => b.terminus.as_deref().is_some_and(|term| {
                        fit(stop, s, p.dest.as_deref(), termini, term, &b.takes)
                            .or_else(|| b.route.as_ref().and_then(|r| r.takes_waiting_for(termini)))
                            .is_some()
                    }),
                    None => p.bus == Some(b.id),
                }
            })
            // (a bus on its break comes after every other: nobody signals to it, #5006)
            .min_by(|a, b| {
                let resting = |b: &BusNow| self.resting_buses.contains(&b.id);
                resting(a).cmp(&resting(b)).then_with(|| {
                    (a.pos - self.people[i].position)
                        .length_squared()
                        .total_cmp(&(b.pos - self.people[i].position).length_squared())
                })
            })
            .map(|b| (b.id, b.speed.abs() > 0.08, b.pos))
    }

    /// Respect the map's side setting, as the vehicle's AI door scripts do.
    /// At two-sided stops, use this passenger's side rather than the stop box.
    pub(super) fn preferred_entry_side(
        &self,
        stop: i64,
        bn: &BusNow,
        position: DVec3,
    ) -> Option<f32> {
        let s = self.stops.get(&stop)?;
        let left = LEFT_HAND.load(std::sync::atomic::Ordering::Relaxed);
        let wanted = boarding_side(s.side, left, bn.to_local(position).x);
        if s.side == 0
            && wanted.is_some_and(|w| {
                !bn.cabin
                    .entries
                    .iter()
                    .any(|d| d.point.is_some() && d.side == w)
            })
        {
            // Ordinary kerb stops (side 0) must allow buses with entries only on the opposite
            // side (e.g. RHD buses on LHD maps, or LHT maps without a global [lht] tag) to serve
            // passengers through their existing doors (#4062).
            return None;
        }
        // (the stop's side is the one of the way it faces; a rail vehicle that stands there
        // the other way round has the platform on its other hand)
        let h = s.heading.to_radians();
        let turned =
            bn.cabin.rail && s.side < 2 && bn.fwd().dot(DVec2::new(h.sin(), h.cos())) < 0.0;
        wanted.map(|x| if turned { -x } else { x })
    }

    /// The passenger of person `i`, if it is one.
    pub fn pax(&self, i: usize) -> Option<&Pax> {
        match &self.people[i].state {
            State::Pax(p) => Some(p),
            _ => None,
        }
    }

    pub fn pax_mut(&mut self, i: usize) -> Option<&mut Pax> {
        match &mut self.people[i].state {
            State::Pax(p) => Some(p),
            _ => None,
        }
    }

    /// The duty goes on to trip `name` of `departure`. Where the people never saw the trip
    /// before it end (the bus drove straight to the next trip's stand), it counts as over for
    /// this frame, so that its riders get off, and this is true: the new trip comes next frame.
    pub fn end_duty_trip_unseen(&mut self, name: &str, departure: f64) -> bool {
        match &mut self.duty {
            Some((trip, next, done @ false))
                if *next > 0 && (trip.name != name || trip.departure != departure) =>
            {
                *done = true;
                true
            }
            _ => false,
        }
    }

    /// The stops as the buses see them this frame (sub_61f93c / sub_61f238), and the
    /// odometers of the buses.
    pub fn register_buses(&mut self, buses: &[BusNow], dt: f32) -> HashMap<BusId, BusAtStops> {
        let mut out: HashMap<BusId, BusAtStops> = HashMap::new();
        self.player_takes_on = buses
            .iter()
            .find(|b| b.id == BusId::Player)
            .is_some_and(|b| {
                let open = b.entry_open.contains(&true);
                self.player_arrival
                    .step(b.speed, open, dt as f64, self.handed_from, 1.0)
            });
        for s in self.stops.values_mut() {
            s.buses.clear();
        }
        let mut ids: Vec<i64> = self.stops.keys().copied().collect();
        ids.sort_unstable();
        for bn in buses {
            if bn.speed.abs() >= 3.0 {
                self.left_shut.remove(&bn.id);
            }
            let km = self.odometer.entry(bn.id).or_insert(0.0);
            *km += bn.speed.abs() * dt as f64 / 1000.0;
            // An AI bus can reach its scheduled berth before the passenger
            // stop object loads. Its all-exit instruction still applies.
            let mut reg = BusAtStops {
                all_exit: bn.served.is_some() && bn.terminus.is_none(),
                ..Default::default()
            };
            let mut request_distance = 500.0;
            let planned = match bn.id {
                BusId::Player => self.player_next_stop.as_ref(),
                BusId::Ai(_) => bn.next_stop.as_ref(),
            }
            .map(|stop| stop.id);
            let mut next_facing = false;
            for id in &ids {
                let s = &self.stops[id];
                let d = bn.pos - s.pos;
                let dist = d.length();
                // (the stop to request is wanted only by a bus whose next stop nobody knows; a
                // stop beyond that and out of reach costs nothing more, as before)
                let wants_request = bn.next_stop.is_none() && dist < request_distance;
                if !wants_request && !(dist < 60.0) {
                    continue;
                }
                let sh = s.heading.to_radians();
                let (s_fwd, s_right) = (
                    DVec2::new(sh.sin(), sh.cos()),
                    DVec2::new(sh.cos(), -sh.sin()),
                );
                let facing = bn.fwd().dot(s_fwd) > 0.0;
                // (a rail vehicle is driven from either end: any stop serves it, the ones it
                // faces first, and what lies ahead is where it moves)
                let same_way = facing || bn.cabin.rail;
                let ahead = if bn.cabin.rail {
                    bn.fwd() * if bn.speed < -0.1 { -1.0 } else { 1.0 }
                } else {
                    s_fwd
                };
                // Without a route, use the nearest stop ahead, not the one just left.
                if wants_request && same_way && d.truncate().dot(ahead) <= 25.0 {
                    request_distance = dist;
                    reg.request_next = Some(RequestStop {
                        id: *id,
                        name: s.name.clone(),
                        alias: s.alias.clone(),
                        pos: s.pos,
                    });
                }
                if !(dist < 60.0) {
                    continue;
                }
                reg.near.push(*id);
                // Adjacent platforms can both face the same way. Once the player's
                // planned stop is in reach, a higher object id must not replace it.
                // Keep the geometric fallback until then, and the AI's exact match.
                let matches_trip = match bn.id {
                    BusId::Player => planned.is_none() || reg.next != planned,
                    BusId::Ai(_) => planned.is_none() || planned == Some(*id),
                };
                if same_way && matches_trip && (facing || reg.next.is_none() || !next_facing) {
                    reg.next = Some(*id);
                    next_facing = facing;
                }
                // Active timetable service belongs to one platform, not every nearby
                // stop with the same destination (including the opposite carriageway).
                if bn.served.is_some_and(|served| served != *id) {
                    continue;
                }
                // a bus not in service, or at its own terminus, empties and takes nobody
                // (0x61f3e3); one in free drive only lets its riders off. So does one at the
                // last stop of the IBIS route it is set to, whatever the destination shown.
                let ends_route = bn.route.as_ref().is_some_and(|r| r.is_last_stop(s));
                match if ends_route {
                    AtStop::Empties
                } else {
                    at_stop(*id, s, bn.terminus.as_deref(), &bn.takes)
                } {
                    AtStop::Empties => {
                        reg.all_exit = true;
                        continue;
                    }
                    AtStop::Passes => continue,
                    AtStop::Serves => {}
                }
                // An AI bus actively boarding this exact timetable stop is at its berth,
                // even when the pole/stop box is offset across a BRT platform. The old
                // 2 m box rejected it, leaving passengers waiting forever.
                let scheduled_here = bn.served == Some(*id);
                if same_way || scheduled_here {
                    let lateral = d.truncate().dot(s_right);
                    let along = d.truncate().dot(s_fwd);
                    let in_box = scheduled_here
                        || (bn.cabin.rail && alongside(bn, s, s_fwd))
                        || (lateral.abs() < 2.0 && along.abs() < (s.length as f64 - 5.0).max(0.0));
                    self.stops.get_mut(id).unwrap().buses.push((bn.id, in_box));
                }
            }
            // a timetable bus boarding at a stop none of these know: its riders get off at
            // its timetable's stop (#1593)
            if reg.next.is_none() {
                reg.next = bn.served;
            }
            out.insert(bn.id, reg);
        }
        out
    }

    /// sub_61c33c: the bus at stop `stop` person `i` gets into, and why: with a line record,
    /// the nearest of the buses listed whose terminus goes there - else the nearest whose
    /// duty takes them there (`fit`); without, the first listed.
    pub fn bus_for(
        &self,
        i: usize,
        stop: i64,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> Option<(BusId, Fit)> {
        let p = self.pax(i)?;
        let who = Waiter {
            line: p.line,
            dest: p.dest.as_deref(),
            transfer_from: p.transfer_from,
            carry: self.people[i].carry,
            position: self.people[i].position,
        };
        self.bus_taking(&who, stop, buses, bus_ix)
    }

    /// `bus_for`, for somebody who need not be a passenger here yet (a LAN host's person).
    pub(super) fn bus_taking(
        &self,
        p: &Waiter,
        stop: i64,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> Option<(BusId, Fit)> {
        let s = self.stops.get(&stop)?;
        // A wheelchair user only gets into a bus whose mod declares it accessible
        // (`[accessible]`); an undeclared bus is let go, however much room it has.
        let wheelchair = p.carry == Carry::Wheelchair;
        match p.line.and_then(|k| s.lines.get(k)) {
            None => s.buses.iter().find_map(|(id, _)| {
                if p.transfer_from == Some(*id) {
                    return None;
                }
                let bn = bus_ix.get(id).map(|k| &buses[*k])?;
                if wheelchair && !bn.cabin.accessible {
                    return None;
                }
                let side = self.preferred_entry_side(stop, bn, p.position);
                bn.cabin
                    .entries
                    .iter()
                    .any(|door| door.point.is_some() && entry_on_platform(side, door.side))
                    .then_some((*id, Fit::Any))
            }),
            Some((_, termini)) => best_bus(s.buses.iter().filter_map(|(id, _)| {
                if p.transfer_from == Some(*id) {
                    return None;
                }
                let bn = bus_ix.get(id).map(|k| &buses[*k])?;
                if wheelchair && !bn.cabin.accessible {
                    return None;
                }
                let side = self.preferred_entry_side(stop, bn, p.position);
                if !bn
                    .cabin
                    .entries
                    .iter()
                    .any(|door| door.point.is_some() && entry_on_platform(side, door.side))
                {
                    return None;
                }
                // (or the destination of another route of its service ending where its own
                // does: a circular's people wait for the stop it ends at)
                let f = fit(stop, s, p.dest, termini, bn.terminus.as_deref()?, &bn.takes)
                    .or_else(|| bn.route.as_ref().and_then(|r| r.takes_waiting_for(termini)))?;
                Some((*id, f, (bn.pos - p.position).length()))
            })),
        }
    }

    /// The floor person `i` stands on while waiting at a stop, or walking back to their place
    /// there: the floor of their waiting place (a seat's `[passpos]` is the hip, its floor
    /// the seat's height lower, as `Task::WalkingToBusstop` aims for it), else the stop's
    /// own height. None for anybody else. The ground only lifts a standing place's floor (see
    /// `raised_by_ground`), never lowers it: at a sloped kerb it found the road.
    pub fn waiting_height(&self, i: usize) -> Option<f64> {
        let p = self.pax(i)?;
        // (the bus comes, and they are still at their place)
        let at_place = p.task == Task::ToBus && p.spot.is_some();
        if p.inside.is_some()
            || !(at_place || matches!(p.task, Task::WaitingForBus | Task::WalkingToBusstop))
        {
            return None;
        }
        let s = self.stops.get(&p.stop?)?;
        Some(match p.spot.and_then(|k| s.spots.get(k)) {
            Some(sp) => place_floor(sp, s.pos.z),
            None => s.pos.z,
        })
    }

    /// Whether person `i` waits on (or walks back to) a seat at their stop: its floor is the
    /// bench's own, which a pavement beside it must not lift.
    pub fn waits_seated(&self, i: usize) -> bool {
        let Some(p) = self.pax(i) else { return false };
        let spot = p
            .stop
            .and_then(|s| self.stops.get(&s))
            .zip(p.spot)
            .and_then(|(s, k)| s.spots.get(k));
        spot.is_some_and(|sp| sp.height != 0.0)
    }

    /// Moves `i` from a bench to a standing place, or to one with room for what they push, if
    /// one is free: put there before anybody knew they push anything.
    pub fn change_spot(&mut self, i: usize) {
        let carry = self.people[i].carry;
        let Some((s, k)) = self.pax(i).and_then(|p| p.stop.zip(p.spot)) else {
            return;
        };
        let Some(sp) = self.stops.get(&s).and_then(|s| s.spots.get(k)) else {
            return;
        };
        let bench = carry.stands() && sp.height != 0.0;
        if !bench && (carry.floor_reach().is_none() || !self.tight_spot(Some(i), carry, sp)) {
            return;
        }
        if let Some(swap) = self.take_spot(s, carry) {
            self.free_spot(s, k);
            self.pax_mut(i).unwrap().spot = Some(swap);
        }
    }

    /// Whether the bus stands in the stop's box (the flag of its entry, sub_61ee18).
    pub fn in_stop_box(&self, stop: i64, bus: BusId) -> bool {
        self.stops
            .get(&stop)
            .is_some_and(|s| s.buses.iter().any(|b| b.0 == bus && b.1))
    }

    pub fn listed_at(&self, stop: i64, bus: BusId) -> bool {
        self.stops
            .get(&stop)
            .is_some_and(|s| s.buses.iter().any(|b| b.0 == bus))
    }

    /// sub_7e910c: a free place of the bus (none free: nobody gets on). `off`: the places
    /// its scripts have switched off (#721), which nobody takes. Unlike OMSI's pick among
    /// all the free places, a seat comes first: a standing place only by `stand_chance`
    /// or once the seats are full.
    pub fn reserve_place(&mut self, bus: BusId, places: &[Seat], off: &[bool]) -> Option<usize> {
        self.reserve_place_as(bus, places, off, false)
    }

    /// `reserve_place` for somebody who may need a preferential seat (`priority`,
    /// see `wants_priority_seat`): they sit wherever a seat is free, a preferential
    /// one first. Anybody else leaves the preferential seats (`{preferential}`) to
    /// them while an ordinary seat is free.
    pub fn reserve_place_as(
        &mut self,
        bus: BusId,
        places: &[Seat],
        off: &[bool],
        priority: bool,
    ) -> Option<usize> {
        let n = places.len();
        let seats = self.seats.entry(bus).or_insert_with(|| vec![false; n]);
        if seats.len() < n {
            seats.resize(n, false);
        }
        // a wheelchair bay is no ordinary place, however full the bus: only a
        // wheelchair user, or a pram giving way to one, takes it (see `access`)
        let (sit, stand): (Vec<usize>, Vec<usize>) = (0..n)
            .filter(|k| {
                !seats[*k] && !places[*k].wheelchair && !off.get(*k).copied().unwrap_or(false)
            })
            .partition(|k| places[*k].seated);
        let sit = by_preference(sit, places, priority);
        let free = if stand.is_empty()
            || (!sit.is_empty() && (priority || self.rand_f() as f32 >= self.stand_chance))
        {
            sit
        } else {
            stand
        };
        if free.is_empty() {
            return None;
        }
        let k = free[(self.rand() as usize) % free.len()];
        self.seats.get_mut(&bus).unwrap()[k] = true;
        Some(k)
    }

    /// A free standing place for somebody with a pram or a wheelchair: by a door of the bus
    /// (an exit, else an entry), else anywhere there is room to stand. A place the piece
    /// fits in, faced the way the place faces, comes before a nearer one facing a wall
    /// (see `belongings::place_fits`); where only such a place is free it is still taken,
    /// and the rider turns inwards there (`belongings::riding_yaw`). A pram never gets a
    /// place in the aisle.
    pub fn reserve_room(
        &mut self,
        carry: Carry,
        bus: BusId,
        places: &[Seat],
        off: &[bool],
        cabin: &Cabin,
    ) -> Option<usize> {
        let doors: Vec<Door> = cabin.exits.iter().chain(&cabin.entries).cloned().collect();
        let masked = (carry == Carry::Pram).then(|| super::belongings::off_for_pram(places, off));
        let off = masked.as_deref().unwrap_or(off);
        let fits: Vec<bool> = places
            .iter()
            .map(|s| super::belongings::place_fits(carry, s, cabin))
            .collect();
        let shut: Vec<bool> = (0..places.len())
            .map(|k| off.get(k).copied().unwrap_or(false) || !fits[k])
            .collect();
        self.reserve_by_a_door(bus, places, &shut, &doors)
            .or_else(|| self.reserve_by_a_door(bus, places, off, &doors))
            .or_else(|| {
                let taken = self.seats.get(&bus);
                let k = (0..places.len()).find(|&k| {
                    !places[k].seated
                        && !places[k].wheelchair
                        && !off.get(k).copied().unwrap_or(false)
                        && !taken.is_some_and(|t| t.get(k).copied().unwrap_or(false))
                })?;
                let seats = self
                    .seats
                    .entry(bus)
                    .or_insert_with(|| vec![false; places.len()]);
                if seats.len() < places.len() {
                    seats.resize(places.len(), false);
                }
                seats[k] = true;
                Some(k)
            })
    }

    pub fn reserve_by_a_door(
        &mut self,
        bus: BusId,
        places: &[Seat],
        off: &[bool],
        doors: &[Door],
    ) -> Option<usize> {
        let taken = self.seats.get(&bus);
        let free = |k: usize| {
            !taken.is_some_and(|t| t.get(k).copied().unwrap_or(false))
                && !off.get(k).copied().unwrap_or(false)
        };
        let gap = |s: &Seat| {
            doors
                .iter()
                .filter(|d| d.point.is_some() && d.group == s.group)
                .map(|d| d.inside.truncate().distance(s.pos.truncate()))
                .fold(f32::INFINITY, f32::min)
        };
        let k = (0..places.len())
            .filter(|&k| !places[k].seated && !places[k].wheelchair && free(k))
            .min_by(|&a, &b| gap(&places[a]).total_cmp(&gap(&places[b])))?;
        if !gap(&places[k]).is_finite() {
            return None;
        }
        let n = places.len();
        let seats = self.seats.entry(bus).or_insert_with(|| vec![false; n]);
        if seats.len() < n {
            seats.resize(n, false);
        }
        seats[k] = true;
        Some(k)
    }

    /// Whether person `i` is one a preferential seat is for: somebody walking with a
    /// cane or a rollator, of `PRIORITY_SEAT_AGE` or over, a child under `SMALL_CHILD_AGE`,
    /// or whose `.hum` says so (`[priority_seat]`: expecting, a leg in plaster).
    pub fn wants_priority_seat(&self, i: usize) -> bool {
        self.people.get(i).is_some_and(|p| {
            matches!(p.carry, Carry::Cane | Carry::Rollator)
                || !(SMALL_CHILD_AGE..PRIORITY_SEAT_AGE).contains(&p.age)
                || p.ty.def.priority_seat
        })
    }

    /// A place for somebody who sits if they can - a rollator user, who folds it away
    /// beside them rather than walk the aisle with it: a seat first, a standing place
    /// only where no seat is free, and never a wheelchair bay or the room by a door a
    /// pram or a wheelchair needs.
    pub fn reserve_sitting(&mut self, bus: BusId, places: &[Seat], off: &[bool]) -> Option<usize> {
        let n = places.len();
        let seats = self.seats.entry(bus).or_insert_with(|| vec![false; n]);
        if seats.len() < n {
            seats.resize(n, false);
        }
        let free = |k: usize, seats: &[bool]| {
            !seats[k] && !places[k].wheelchair && !off.get(k).copied().unwrap_or(false)
        };
        let sit: Vec<usize> = (0..n)
            .filter(|&k| places[k].seated && free(k, seats))
            .collect();
        // a rollator user is one a preferential seat is for
        let sit = by_preference(sit, places, true);
        let pool = if sit.is_empty() {
            (0..n)
                .filter(|&k| !places[k].seated && free(k, seats))
                .collect()
        } else {
            sit
        };
        if pool.is_empty() {
            return None;
        }
        let k = pool[(self.rand() as usize) % pool.len()];
        self.seats.get_mut(&bus).unwrap()[k] = true;
        Some(k)
    }

    /// A free wheelchair bay (`{wheelchair}`): the only place a wheelchair user takes
    /// where the cabin declares any, so the number of bays is how many ride - and
    /// where a pram rides until a wheelchair user needs it (`access`). None free (or
    /// switched off, #721): they wait for the next accessible bus.
    pub fn reserve_bay(&mut self, bus: BusId, places: &[Seat], off: &[bool]) -> Option<usize> {
        let taken = self.seats.get(&bus);
        let k = (0..places.len()).find(|&k| {
            places[k].wheelchair
                && !off.get(k).copied().unwrap_or(false)
                && !taken.is_some_and(|t| t.get(k).copied().unwrap_or(false))
        })?;
        let seats = self
            .seats
            .entry(bus)
            .or_insert_with(|| vec![false; places.len()]);
        if seats.len() < places.len() {
            seats.resize(places.len(), false);
        }
        seats[k] = true;
        Some(k)
    }

    /// sub_5ce4e0: stamp (stamper_prop) or buy (ticketbuy_prop) at a bus that has a
    /// validator / a cash desk, else nothing to do; the ticket bought (sub_5ce2dc).
    pub fn decide_pax_ticket(&mut self, i: usize, bn: &BusNow) -> (u8, u8) {
        let Some(tp) = self.tickets.clone() else {
            return (TICKET_NONE, 0);
        };
        // (pupils have a pass, but for a few who left it at home)
        if self.pax(i).is_some_and(|p| p.pupil) && self.rand() % 12 != 0 {
            return (TICKET_NONE, 0);
        }
        let mut r = self.rand_f() as f32;
        if !bn.cabin.stampers.is_empty() {
            if r < tp.stamper_prop {
                return (TICKET_STAMP, 0);
            }
            r -= tp.stamper_prop;
        }
        // (the sale also needs the option on, `boarding` not "walk")
        if bn.cabin.sale.is_some()
            && r < tp.ticketbuy_prop
            && !self.boarding.eq_ignore_ascii_case("walk")
        {
            let age = self.people[i].age;
            if let Some(t) = self.pick_ticket(age) {
                return (TICKET_BUY, (t + 1).min(255) as u8);
            }
            return (TICKET_BUY, 0);
        }
        (TICKET_NONE, 0)
    }

    pub fn free_spot(&mut self, stop: i64, k: usize) {
        if let Some(t) = self.stops.get_mut(&stop).and_then(|s| s.taken.get_mut(k)) {
            *t = false;
        }
    }

    /// sub_61c8d8: a free waiting place of the stop, at random; `stand`: no seat.
    pub fn take_spot(&mut self, stop: i64, carry: Carry) -> Option<usize> {
        // Stops a few metres apart (both sides of a bus station's platform, a stop and its
        // copy for another line) find the same objects' places, and each kept its own list of
        // who stands where (as Omsi.exe's 0x61c8d8 does), so two or three people stood in
        // one another. A place somebody of another stop stands on is not free (nor one of the
        // stop's own a few centimetres from a taken one: objects placed twice).
        let s = self.stops.get(&stop)?;
        let (pos, reach) = (s.pos, 40.0_f64.max(s.length as f64 + 15.0) * 2.0);
        let elsewhere: Vec<DVec3> = self
            .stops
            .iter()
            .filter(|(_, o)| (o.pos - pos).length() < reach)
            .flat_map(|(_, o)| {
                o.spots
                    .iter()
                    .zip(&o.taken)
                    .filter(|(_, t)| **t)
                    .map(|(sp, _)| sp.pos)
            })
            .collect();
        let s = self.stops.get(&stop)?;
        let free: Vec<usize> = s
            .taken
            .iter()
            .enumerate()
            .filter(|(k, t)| {
                !**t && !(carry.stands() && s.spots[*k].height != 0.0)
                    && !elsewhere
                        .iter()
                        .any(|q| (*q - s.spots[*k].pos).truncate().length() < 0.4)
            })
            .map(|(k, _)| k)
            .collect();
        if free.is_empty() {
            return None;
        }
        let roomy: Vec<usize> = (free.iter().copied())
            .filter(|&k| !self.tight_spot(None, carry, &s.spots[k]))
            .collect();
        let free = if roomy.is_empty() { free } else { roomy };
        let k = free[(self.rand() as usize) % free.len()];
        self.stops.get_mut(&stop).unwrap().taken[k] = true;
        Some(k)
    }
}

/// The age from which somebody takes a preferential seat first: 60, as Brazil's
/// Estatuto do Idoso has it (Isaac's buses are mostly Brazilian).
pub const PRIORITY_SEAT_AGE: f32 = 60.0;
/// Under this age a child has a preferential seat too.
pub const SMALL_CHILD_AGE: f32 = 5.0;

/// The free seats `sit` somebody picks among: the preferential ones where `priority`
/// and one is free, else the ordinary ones where one is free - a preferential seat is
/// still taken once it is all there is.
pub(super) fn by_preference(sit: Vec<usize>, places: &[Seat], priority: bool) -> Vec<usize> {
    let (pref, plain): (Vec<usize>, Vec<usize>) =
        sit.into_iter().partition(|&k| places[k].preferential);
    match (priority, pref.is_empty(), plain.is_empty()) {
        (true, false, _) | (false, _, true) => pref,
        _ => plain,
    }
}

#[cfg(test)]
#[path = "brt_tests.rs"]
pub(crate) mod brt_tests;

#[cfg(test)]
#[path = "visual_hail_tests.rs"]
mod visual_hail_tests;

#[cfg(test)]
#[path = "preferential_tests.rs"]
mod preferential_tests;

/// The heading (degrees, 0 along +y) of somebody stepping out at `at` of a bus standing at
/// `bus` with its front along `fwd`: straight away from the side of the bus they are on.
/// `h` when they are not beside it (on its axis).
pub(super) fn away_from_side(bus: DVec3, fwd: DVec2, at: DVec3, h: f64) -> f64 {
    let d = (at - bus).truncate();
    let side = d - fwd * d.dot(fwd);
    if side.length() < 0.1 {
        return h;
    }
    side.x.atan2(side.y).to_degrees().rem_euclid(360.0)
}

#[cfg(test)]
mod away_tests {
    use super::*;

    #[test]
    fn people_getting_off_face_away_from_the_bus() {
        // a bus heading north (+y): its right-hand doors open to the east
        let h = away_from_side(
            DVec3::ZERO,
            DVec2::new(0.0, 1.0),
            DVec3::new(1.4, 3.0, 0.0),
            0.0,
        );
        assert!((h - 90.0).abs() < 1e-6, "{h}");
        // heading east (+x), doors on the right open to the south
        let h = away_from_side(
            DVec3::new(10.0, 10.0, 0.0),
            DVec2::new(1.0, 0.0),
            DVec3::new(7.0, 8.6, 0.0),
            0.0,
        );
        assert!((h - 180.0).abs() < 1e-6, "{h}");
        // left-hand doors (driving on the left): to the west of a bus heading north
        let h = away_from_side(
            DVec3::ZERO,
            DVec2::new(0.0, 1.0),
            DVec3::new(-1.4, -2.0, 0.0),
            0.0,
        );
        assert!((h - 270.0).abs() < 1e-6, "{h}");
    }
}

/// Where somebody off a bus walks to where no pavement is: 2.5 to 5 m out from the door
/// (`out`: away from the bus's side, unit) and up to 7 m to either side along the bus
/// (`along`, unit), by the person's number, so that a busload spreads out instead of
/// crowding the doorway.
pub(super) fn away_point(door: DVec3, out: DVec3, along: DVec3, id: u32) -> DVec3 {
    let r = |k: u32| {
        (id.wrapping_mul(2_654_435_761)
            .wrapping_add(k.wrapping_mul(40_503))
            % 1000) as f64
            / 1000.0
    };
    door + out * (2.5 + 2.5 * r(1)) + along * (14.0 * r(2) - 7.0)
}

/// A number in [0, 1) for passenger `i`'s `tries`-th scan at `time` (#1435).
pub(super) fn scan_roll(i: usize, tries: u8, time: f64) -> f32 {
    let mut h = ((i as u64) << 8 | tries as u64) ^ time.to_bits();
    h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}
