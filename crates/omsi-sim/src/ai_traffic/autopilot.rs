//! The bus's autopilot (#1027), a first version: it drives the player's bus along its
//! trip's lanes, keeps to the limits, the lights and what is in its way, calls at the
//! stops and opens and shuts the doors there. It only works the pedals, the wheel, the
//! indicator, the door keys and the door release, as a driver would: the bus's own physics and scripts do
//! the rest.
//!
//! It changes lanes where the trip's way does. What it does not do yet: pull into a bay, go
//! round what stands in its way, or give way by the rules at a junction. There it only stops for whoever is, or is
//! about to be, on its way.

use super::model::{Footprint, PlayerBox};
use super::{TrafficSim, lights};
use crate::ai_motion::steer::pursue;
use crate::ai_traffic::laws::TrafficLaws;
use crate::collision::Obb;
use crate::people::pax::Task;
use crate::people::{BusId, PeopleSim, State};
use crate::timetable_run::way_between;
use crate::traffic::{Lane, LaneKind, Network, TrafficLightController};
use glam::{DVec2, DVec3};

/// How far it looks ahead (m).
const LOOK: f32 = 130.0;
/// The distance between two looked-at places of the way (m).
const STEP: f32 = 2.0;
/// Further than this from its way it is lost (m).
const LOST: f64 = 8.0;
/// The braking it plans with: for bends, limits and stops, and for lights and traffic (m/s²).
const EASY: f32 = 0.9;
const FIRM: f32 = 1.5;
/// Sideways acceleration in bends (m/s²): people stand in the bus.
const BEND: f32 = 1.1;
/// Never faster than this (km/h), and the limit of a lane without one.
const TOP: f32 = 80.0;
const NO_LIMIT: f32 = 50.0;
/// Seconds the doors stay open at least.
const DWELL: f32 = 8.0;
/// Seconds between two presses of the door keys.
const DOOR_AGAIN: f32 = 6.0;
/// Seconds from the door release to the door key: the bus's scripts put the stop brake on.
const RELEASED: f32 = 1.0;
/// Seconds the doors take to shut, before their release goes.
const SHUTTING: f32 = 3.0;
/// Seconds it waits for somebody who does not get done getting on or off.
const PATIENCE: f32 = 120.0;
/// Seconds it waits for doors that do not open, or do not shut.
const NO_DOORS: f32 = 45.0;
/// Seconds it stands beside the lane of its stop, waiting for a gap, before it calls there
/// from where it is.
const NO_GAP: f32 = 40.0;
/// So far past the place of its stop it goes on to get over onto the lane there (m): from a
/// lane further out nobody gets on.
const PAST: f32 = 12.0;
/// Seconds it stands short of that lane, with nobody in the way, before it calls there.
const NO_ROOM: f32 = 8.0;
/// From this far before a lane change it keeps behind who is on the other lane (m).
const BEFORE: f32 = 60.0;
/// This far beyond the ends of a lane it looks for others on it (m).
const ON_FROM_IT: f64 = 40.0;
/// Faster than this backwards it hands the bus back (m/s): pulling away uphill rolls back a
/// little.
const BACKWARDS: f32 = 1.0;
/// How far round it goes to be on its way again after a lane change it missed (m).
const ROUND: f32 = 250.0;
/// Seconds it stands where the lanes it knows of end before it hands the bus back.
const NO_MORE_ROAD: f32 = 20.0;
/// So far to either side the way is averaged for the wheel, in wheelbases: it rounds the corners
/// of short pieces and takes the rear in by as much as the nose swings out.
const EASED: f32 = 0.7;
/// How quickly the hands follow what the way asks for (1/s), and the fastest they turn the
/// wheel (shares of its lock a second).
const HANDS: f32 = 5.0;
const HANDS_SPEED: f32 = 0.6;

/// The bus as it is now.
#[derive(Debug, Clone, Copy)]
pub struct Bus {
    pub position: DVec3,
    pub heading: f64,
    /// m/s, forward.
    pub speed: f32,
    /// How far it reaches ahead of its origin and behind it, and half its width (m).
    pub front: f32,
    pub rear: f32,
    pub half_width: f32,
    /// Where it turns about, ahead of the origin (m; the rear axle: negative), how far ahead
    /// of that its front axle is, and its tightest curvature (1/m).
    pub pivot: f32,
    pub wheelbase: f32,
    pub lock: f32,
    /// Where the wheel is, -1 to 1.
    pub steering: f32,
    pub doors_open: bool,
    /// The doors that the door key works are open (or opening): the automatic ones behind
    /// open and shut by themselves.
    pub key_doors_open: bool,
    /// The door release with its stop brake is on; none: the doors need none.
    pub released: Option<bool>,
    /// The ramp or the lift is out, or on its way out or in.
    pub ramp_out: bool,
}

/// The stop the duty is due at.
#[derive(Debug, Clone, Copy)]
pub struct Due {
    /// Which trip and which of its stops: another one, another call.
    pub call: (usize, usize),
    pub position: DVec3,
    /// The side of the road the platform is on (`Network::first_stop_on_route`).
    pub side: u8,
    pub last: bool,
    /// Seconds until the departure (negative: late).
    pub leaves_in: f64,
    /// Somebody is still getting on or off.
    pub busy: bool,
}

impl Bus {
    /// The vehicle as it is, its size from the box the traffic is given of it.
    pub fn of(
        v: &crate::VehicleInstance,
        outline: PlayerBox,
        doors_open: bool,
        (key_doors_open, released): (bool, Option<bool>),
        ramp_out: bool,
    ) -> Bus {
        let (centre, heading, half_len, half_width, _) = outline;
        let h = heading.to_radians();
        let ahead = (centre - v.position).dot(DVec3::new(h.sin(), h.cos(), 0.0)) as f32;
        let def = &v.ty.def;
        let axle = def.axles.iter().map(|a| a.long).fold(f32::MIN, f32::max);
        let pivot = (v.rigid.as_ref()).map_or(def.rot_pnt_long, |rb| rb.pivot_long);
        Bus {
            position: v.position,
            heading: v.heading,
            speed: v.physics.velocity_kmh() / 3.6,
            front: half_len + ahead,
            rear: half_len - ahead,
            half_width,
            pivot,
            wheelbase: (axle - pivot).clamp(1.0, 15.0),
            lock: def.inv_min_turn_radius,
            steering: v.physics.controls.steering,
            doors_open,
            key_doors_open,
            released,
            ramp_out,
        }
    }
}

impl Due {
    /// The duty is on trip `trip` as soon as the doors open at the last stop of the one
    /// before: that one ends here all the same, once everybody is off.
    pub fn ending(self, trip: usize, busy: bool) -> Option<Due> {
        (self.last && self.call.0 != trip).then_some(Due { busy, ..self })
    }
}

/// Somebody is on the way into the player's bus or out of it, or has fallen over in it.
pub fn at_the_doors(people: &PeopleSim) -> bool {
    people.people.iter().any(|h| match &h.state {
        State::Pax(x) => match x.task {
            // (not `ToBus`: they see it, but it is full or stands where nobody gets on)
            Task::WalkingToBus => x.bus == Some(BusId::Player),
            Task::InBusToExit => x.inside == Some(BusId::Player),
            _ if x.fall.is_some() => true,
            _ => false,
        },
        _ => false,
    })
}

/// What it does with the bus in this step.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Drive {
    pub throttle: f32,
    pub brake: f32,
    /// -1 (left) to 1 (right).
    pub steering: f32,
    /// 0 none, 1 left, 2 right.
    pub indicator: u8,
    /// The key of all doors is pressed.
    pub door_key: bool,
    /// The door release is pressed.
    pub release_key: bool,
}

/// Why it hands the bus back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// The bus is not on its way, or the way is not there.
    Lost,
    /// The trip's last stop.
    Arrived,
    /// The doors do not open or do not shut.
    Doors,
    /// The bus rolls backwards: in reverse gear the throttle would only make it faster.
    Backwards,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Driving,
    /// At the stop: seconds with the doors open.
    Open(f32),
    /// Leaving it: seconds since the doors were shut.
    Shut(f32),
}

/// A place of the way ahead.
#[derive(Debug, Clone, Copy)]
struct Place {
    /// From the bus's origin (m).
    d: f32,
    at: DVec3,
    heading: f32,
    limit: f32,
}

/// A change onto the lane beside, which the trip's way takes.
#[derive(Debug, Clone, Copy)]
struct Change {
    /// The new lane's index in `Way::lanes`.
    k: usize,
    /// Where it begins, from the bus's origin, and how long it takes (m).
    from: f32,
    len: f32,
    /// 1 left, 2 right.
    side: u8,
}

/// A change under way: the place in the route of the lane it leaves, where on that and on the
/// new one it began and how long it takes (m).
#[derive(Debug, Clone, Copy)]
struct Under {
    k: usize,
    at: f32,
    to: f32,
    len: f32,
}

/// The lanes ahead, as far as they join.
#[derive(Debug, Clone, Default)]
struct Way {
    /// The place in the route of the first of `lanes`.
    base: usize,
    /// The lane it came along onto that one.
    before: Option<usize>,
    under: Option<Under>,
    /// Each with the distance from the bus's origin to its start (negative for the one the
    /// bus is on, and for one it changes onto).
    lanes: Vec<(usize, f32)>,
    changes: Vec<Change>,
    /// A change that waits for a gap: how far on it can wait (m), and its side.
    waits: Option<(f32, u8)>,
    /// The vehicle it goes in behind: the gap to it (m) and its speed.
    behind: Option<(f32, f32)>,
}

#[derive(Debug, Clone)]
pub struct Autopilot {
    route: Vec<usize>,
    /// Where on it the bus is: the index and the distance along that lane.
    at: Option<(usize, f32)>,
    phase: Phase,
    /// The call it has made.
    served: Option<(usize, usize)>,
    door_wait: f32,
    /// Seconds the doors have not done what they were told.
    no_doors: f32,
    /// Seconds it has stood at the end of the lanes.
    ended: f32,
    /// Seconds it has stood waiting for a gap.
    waited: f32,
    /// Seconds it has stood short of its new lane with nobody in the way.
    short: f32,
    change: Option<Under>,
    /// How fast the wheel is being turned; none before the first step.
    turning: Option<f32>,
    last: Drive,
}

impl Autopilot {
    pub fn new(route: Vec<usize>) -> Autopilot {
        Autopilot {
            route,
            at: None,
            phase: Phase::Driving,
            served: None,
            door_wait: 0.0,
            no_doors: 0.0,
            ended: 0.0,
            waited: 0.0,
            short: 0.0,
            change: None,
            turning: None,
            last: Drive::default(),
        }
    }

    /// The trip's lanes anew: more tiles have brought theirs, or the next trip began.
    pub fn set_route(&mut self, route: Vec<usize>) {
        if route != self.route {
            self.route = route;
            self.at = None;
            self.change = None;
        }
    }

    /// It is at a stop, with the doors to see to.
    pub fn at_a_stop(&self) -> bool {
        self.phase != Phase::Driving
    }

    pub fn step(
        &mut self,
        t: &TrafficSim,
        bus: &Bus,
        due: Option<&Due>,
        dt: f32,
    ) -> Result<Drive, Over> {
        if bus.speed < -BACKWARDS {
            return Err(Over::Backwards);
        }
        // A duty can start on a stand outside the scheduled track. Join the track
        // before the first call, even if a later lane passes closer to the stand.
        if self.at.is_none()
            && let Some(first) = due.filter(|d| d.call.1 == 0)
            && let Some((stop, _, _)) =
                t.net
                    .first_stop_on_route(&self.route, first.position, 25.0, (0, 0.0), first.side)
            && let Some((lead, join)) = crate::traffic::way::way_back(
                &t.net,
                bus.position,
                bus.heading,
                &self.route[..=stop],
                40_000.0,
            )
        {
            self.route.splice(..join, lead);
        }
        self.at = Some(self.locate(&t.net, bus).ok_or(Over::Lost)?);
        self.mend(&t.net);
        self.door_wait -= dt;
        if self.turning.is_none() {
            self.last.steering = bus.steering;
        }
        let way = self.way(t, bus);
        self.change = way.under;
        let places = places(&t.net, &way, &t.laws);
        if places.is_empty() {
            return Err(Over::Lost);
        }
        let mut drive = Drive {
            steering: self.last.steering,
            indicator: self.indicator(&t.net, &way),
            ..Default::default()
        };
        if self.phase != Phase::Driving {
            if self.at_the_stop(bus, due, dt, &mut drive)? {
                drive.brake = 0.6;
                self.turning = Some(0.0);
                self.last = drive;
                return Ok(drive);
            }
            self.phase = Phase::Driving;
        }
        let along = |d: f32| self.eased(&t.net, &way, &places, bus.wheelbase, d);
        drive.steering = self.turn_wheel(steer(&along, bus), dt);
        let v = bus.speed.max(0.0);
        // (its front is over before it is: until it is on the new lane it is not at a stop there.
        // A change away from the platform comes after the stop)
        let kerb = |side: u8| due.is_none_or(|s| s.side == 2 || side == platform(&t.net, s));
        let mut sides = (way.changes.iter())
            .filter(|c| c.from < 1.0 && self.at.is_some_and(|a| a.0 < way.base + c.k))
            .map(|c| c.side);
        let over = way.waits.is_some_and(|w| kerb(w.1)) || sides.any(kerb);
        if way.waits.is_none() && !over && way.behind.is_none() {
            self.waited = 0.0;
        } else if v < 0.1 {
            self.waited += dt;
        }
        let held = way.waits.is_some() || way.behind.is_some();
        let stands_short = over && !held && v < 0.1;
        self.short = if stands_short { self.short + dt } else { 0.0 };
        let patient = self.waited < NO_GAP && self.short < NO_ROOM;
        let stop = due
            .filter(|s| self.served != Some(s.call))
            .and_then(|s| self.stop_ahead(&t.net, s, &way, bus));
        if stop.is_some_and(|gap| gap < 2.5) && v < 0.1 && !(over && patient) {
            self.phase = Phase::Open(0.0);
            self.no_doors = 0.0;
        }
        let mut target = free_speed(&places, bus);
        if let Some(gap) = stop {
            let past = if over && !held { PAST } else { 0.0 };
            target = target.min(slow_to(0.0, gap + past - 0.5, EASY));
        }
        if let Some(gap) = red_light(t, &way.lanes, bus) {
            target = target.min(slow_to(0.0, gap - 1.0, FIRM));
        }
        if let Some((gap, speed)) = in_the_way(t, &places, bus) {
            // (and a second behind one that drives)
            target = target.min(slow_to(speed, gap - 3.0 - speed, FIRM));
        }
        if let Some((gap, speed)) = way.behind.filter(|_| patient) {
            target = target.min(slow_to(speed, gap - 3.0, FIRM));
        }
        if let Some((gap, _)) = way.waits {
            target = target.min(slow_to(0.0, gap, EASY));
        }
        // the end of the lanes it knows of: more come with the tiles, or none do
        let end = places.last().map_or(0.0, |p| p.d);
        if end < LOOK - STEP {
            let gap = end - bus.front - 2.0;
            target = target.min(slow_to(0.0, gap, EASY));
            let stands = gap < 3.0 && v < 0.1 && way.waits.is_none();
            self.ended = if stands { self.ended + dt } else { 0.0 };
            if self.ended > NO_MORE_ROAD {
                return Err(Over::Lost);
            }
        }
        (drive.throttle, drive.brake) = pedals(target, v, &self.last, dt);
        self.last = drive;
        Ok(drive)
    }

    /// Where on its way the bus is: near where it was, or at first anywhere on it.
    fn locate(&self, net: &Network, bus: &Bus) -> Option<(usize, f32)> {
        let from = self.at.map_or(0, |a| a.0);
        let look = if self.at.is_some() { 8 } else { usize::MAX };
        let mut best: Option<(usize, f32, f64)> = None;
        for (k, &l) in self.route.iter().enumerate().skip(from).take(look) {
            let Some(lane) = net.lanes.get(l).filter(|l| l.kind == LaneKind::Street) else {
                continue;
            };
            let Some((s, d)) = lane.nearest_point(bus.position) else {
                continue;
            };
            let turn = (lane.at(s).1 as f64 - bus.heading + 540.0).rem_euclid(360.0) - 180.0;
            // (the first of two as near: a loop comes by the same place again)
            if d < LOST && turn.abs() < 100.0 && best.is_none_or(|b| d < b.2 - 0.5) {
                best = Some((k, s, d));
            }
        }
        best.map(|(k, s, _)| (k, s))
    }

    fn way(&self, t: &TrafficSim, bus: &Bus) -> Way {
        let net = &t.net;
        let mut out = Way::default();
        let Some((mut k, mut s)) = self.at else {
            return out;
        };
        let mut under = self.change.filter(|c| c.k == k || c.k + 1 == k);
        if let Some(c) = under.filter(|c| c.k < k) {
            // (nearer the new lane already, but not over yet: how far is read on that one, as
            // the old one may have ended or parted from it)
            if s < c.to + c.len {
                (k, s) = (c.k, c.at + s - c.to);
            } else {
                under = None;
            }
        }
        out.base = k;
        out.before = self.joins(net, k);
        out.lanes.push((self.route[k], -s));
        // (where on the last of them it is, or comes in)
        let mut on = s;
        for &l in &self.route[k + 1..] {
            let (last, d) = out.lanes[out.lanes.len() - 1];
            let len = net.lanes[last].length();
            if net.parallel(last, l) {
                let begun = under.take().filter(|_| out.lanes.len() == 1);
                let place = begun.map(|c| c.at);
                let Some(at) = place.or_else(|| change_place(net, last, l, on)) else {
                    break;
                };
                let (from, side) = (d + at, side_of(net, last, l, at));
                if from > LOOK {
                    break;
                }
                let to = net.beside_s(last, l, at);
                let taken = if from < BEFORE {
                    beside(t, bus, last, l, to - from)
                } else {
                    Beside::Free
                };
                if let Beside::Behind(gap, speed) = taken {
                    out.behind = Some((gap, speed));
                }
                // (from where the wheel would already turn for the new lane)
                if from < sight(bus) + STEP && taken != Beside::Free {
                    let gap = from + net.route_change_wait_distance(last, l, at);
                    out.waits = Some((gap, side));
                    break;
                }
                let len = begun.map_or_else(
                    || {
                        (bus.speed * 3.5)
                            .clamp(18.0, 35.0)
                            .min((len - at) * 0.7)
                            .max(6.0)
                    },
                    |c| c.len,
                );
                if out.lanes.len() == 1 && from < 0.5 {
                    out.under = Some(Under { k, at, to, len });
                }
                out.changes.push(Change {
                    k: out.lanes.len(),
                    from,
                    len,
                    side,
                });
                out.lanes.push((l, from - to));
                on = to;
                continue;
            }
            let start = d + len;
            if start > LOOK || (net.lanes[l].start() - net.lanes[last].end()).length() > 5.0 {
                break;
            }
            out.lanes.push((l, start));
            on = 0.0;
        }
        out
    }

    /// Past the place where it could still change onto the next lane of its way: it goes on
    /// along its own to where the two meet again.
    fn mend(&mut self, net: &Network) {
        let Some((k, s)) = self.at else {
            return;
        };
        let (a, Some(&b)) = (self.route[k], self.route.get(k + 1)) else {
            return;
        };
        // (a change under way is finished, wherever the lanes part)
        let under = self.change.is_some_and(|c| c.k == k);
        if under || !net.parallel(a, b) || change_place(net, a, b, s).is_some() {
            return;
        }
        let round = (k + 2..self.route.len().min(k + 12)).find_map(|j| {
            let to = self.route[j];
            let next = &net.lanes[a].next;
            if next.contains(&to) {
                return Some((j, Vec::new()));
            }
            if let Some(&n) = next.iter().find(|&&n| net.parallel(n, to)) {
                return Some((j, vec![n]));
            }
            way_between(net, a, to, ROUND).map(|way| (j, way))
        });
        if let Some((j, way)) = round {
            drop(self.route.splice(k + 1..j, way));
        }
    }

    fn indicator(&self, net: &Network, way: &Way) -> u8 {
        if let Some((_, side)) = way.waits {
            return side;
        }
        if let Some(c) = way.changes.iter().find(|c| c.from < 35.0) {
            return c.side;
        }
        way.lanes
            .iter()
            .take_while(|w| w.1 < 35.0)
            .find_map(|w| u8::try_from(net.lanes[w.0].turn).ok().filter(|t| *t > 0))
            .unwrap_or(0)
    }

    /// The lane before the `k`th of the route, if that goes on into it.
    fn joins(&self, net: &Network, k: usize) -> Option<usize> {
        let last = self.route[k.checked_sub(1)?];
        let on =
            !net.parallel(last, self.route[k]) && net.lanes[last].next.contains(&self.route[k]);
        on.then_some(last)
    }

    /// The point of the way `d` metres from the bus's origin, straight on past its ends.
    fn point(&self, net: &Network, way: &Way, places: &[Place], d: f32) -> DVec3 {
        let on = |(p, h): (DVec3, f32), d: f32| {
            let h = (h as f64).to_radians();
            p + DVec3::new(h.sin(), h.cos(), 0.0) * d as f64
        };
        if d >= way.lanes[0].1 {
            let last = &places[places.len() - 1];
            return match place(net, way, d.min(last.d), &mut 0) {
                Some((p, h, _)) => on((p, h), (d - last.d).max(0.0)),
                None => last.at,
            };
        }
        let (mut k, mut s) = (way.base, d - way.lanes[0].1);
        while s < 0.0 && k > 0 {
            let Some(last) = self.joins(net, k) else {
                break;
            };
            k -= 1;
            s += net.lanes[last].length();
        }
        let after = (k < way.base).then(|| self.route[k + 1]);
        let at = joined(net, self.joins(net, k), self.route[k], after, s.max(0.0));
        on(at, s.min(0.0))
    }

    /// The way as a driver takes it, for the rear axle of a bus with this `wheelbase`.
    fn eased(&self, net: &Network, way: &Way, places: &[Place], wheelbase: f32, d: f32) -> DVec3 {
        let p = |d: f32| self.point(net, way, places, d);
        let by = EASED * wheelbase;
        (p(d - by) + p(d) * 2.0 + p(d + by)) * 0.25
    }

    fn turn_wheel(&mut self, want: f32, dt: f32) -> f32 {
        let (at, dt) = (self.last.steering, dt.min(0.1));
        let speed = self.turning.unwrap_or(0.0);
        let speed = speed + (HANDS * HANDS * (want - at) - 2.0 * HANDS * speed) * dt;
        let speed = speed.clamp(-HANDS_SPEED, HANDS_SPEED);
        self.turning = Some(speed);
        (at + speed * dt).clamp(-1.0, 1.0)
    }

    /// How far the front is from where it stops for `due` (m), if that is within sight.
    fn stop_ahead(&self, net: &Network, due: &Due, way: &Way, bus: &Bus) -> Option<f32> {
        let (k, s) = self.at?;
        // (the place of the front may be past it by a little: it is still that stop)
        let from = (k, (s - 8.0).max(0.0));
        let ahead = &self.route[..(way.base + way.lanes.len()).min(self.route.len())];
        let (ri, ss, _) = net.first_stop_on_route(ahead, due.position, 25.0, from, due.side)?;
        let (_, start) = way.lanes.get(ri.checked_sub(way.base)?)?;
        Some(start + ss - bus.front).filter(|gap| *gap > -PAST - 2.0)
    }

    /// Whether it still stands at the stop.
    fn at_the_stop(
        &mut self,
        bus: &Bus,
        due: Option<&Due>,
        dt: f32,
        drive: &mut Drive,
    ) -> Result<bool, Over> {
        let ready = self.door_wait <= 0.0;
        self.no_doors += dt;
        match self.phase {
            Phase::Driving => return Ok(false),
            Phase::Open(secs) => {
                if !bus.key_doors_open && secs == 0.0 {
                    if self.no_doors > NO_DOORS {
                        return Err(Over::Doors);
                    }
                    if ready && bus.released == Some(false) {
                        self.door_wait = RELEASED;
                        drive.release_key = true;
                    } else if ready {
                        self.door_wait = DOOR_AGAIN;
                        drive.door_key = true;
                    }
                    return Ok(true);
                }
                let secs = secs + dt;
                self.phase = Phase::Open(secs);
                if let Some(due) = due {
                    self.served = Some(due.call);
                    let busy = due.busy && secs < PATIENCE;
                    if due.last && secs > DWELL && !busy && !bus.ramp_out {
                        return Err(Over::Arrived);
                    }
                }
                let wait = due.is_some_and(|d| (d.busy && secs < PATIENCE) || d.leaves_in > 0.0);
                // (the ramp is the driver's: whoever is on it is not left there, nor is it driven on)
                if secs > DWELL && !wait && !bus.ramp_out {
                    self.phase = Phase::Shut(0.0);
                    self.no_doors = 0.0;
                    self.door_wait = 0.0;
                }
            }
            Phase::Shut(_) if bus.ramp_out => {
                self.phase = Phase::Shut(0.0);
                self.no_doors = 0.0;
            }
            Phase::Shut(secs) => {
                let released = bus.released == Some(true);
                if bus.key_doors_open || released || bus.doors_open {
                    if self.no_doors > NO_DOORS {
                        return Err(Over::Doors);
                    }
                    // (the key first: on some buses it does nothing without the release)
                    if ready && bus.key_doors_open {
                        self.door_wait = SHUTTING;
                        drive.door_key = true;
                    } else if ready && released {
                        self.door_wait = DOOR_AGAIN;
                        drive.release_key = true;
                    }
                    self.phase = Phase::Shut(0.0);
                } else if secs > 2.0 {
                    return Ok(false);
                } else {
                    self.phase = Phase::Shut(secs + dt);
                }
            }
        }
        Ok(true)
    }
}

/// Where on lane `a`, from `s` on, a change onto `b` beside it can begin.
fn change_place(net: &Network, a: usize, b: usize, s: f32) -> Option<f32> {
    let end = net.lanes[a].length();
    let mut at = s;
    while at < end {
        if net.route_change_locally_possible(a, b, at) {
            return Some(at);
        }
        at += STEP;
    }
    None
}

/// The side of the road the platform of `due` is on (1 left, 2 right).
fn platform(net: &Network, due: &Due) -> u8 {
    if net.left_hand != (due.side == 1) {
        1
    } else {
        2
    }
}

/// The side of lane `a` that `b` is on at `s` (1 left, 2 right).
fn side_of(net: &Network, a: usize, b: usize, s: f32) -> u8 {
    let (p, h) = net.lanes[a].at(s);
    let q = net.lanes[b].at(net.beside_s(a, b, s)).0;
    let h = (h as f64).to_radians();
    let right = (q - p).truncate().dot(DVec2::new(h.cos(), -h.sin()));
    if right > 0.0 { 2 } else { 1 }
}

/// What is on the lane beside where the bus would be.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Beside {
    Free,
    Taken,
    /// Somebody just ahead, to go in behind: the gap to them (m) and their speed.
    Behind(f32, f32),
}

/// Where along `lane` a vehicle is, and how far to its side. Before its start and after its
/// end as well (then the distance along is negative, or more than its length): the same lane
/// goes on there as another piece, and whoever stands on that is in the way just as much.
fn along_lane(lane: &Lane, f: &Footprint) -> Option<(f32, f64)> {
    let (at, d) = lane.nearest_point(f.center.extend(f.z))?;
    let inside = at > 0.01 && at < lane.length() - 0.01;
    if inside {
        return Some((at, d));
    }
    let (end, heading) = lane.at(at);
    let h = (heading as f64).to_radians();
    let fwd = DVec2::new(h.sin(), h.cos());
    let rel = f.center - end.truncate();
    let along = rel.dot(fwd);
    let level = (f.z - end.z).abs() < 2.0;
    // (those that go the same way, as far as the lane may be taken for straight)
    if !level || along.abs() > ON_FROM_IT || f.fwd.dot(fwd) < 0.7 {
        return Some((at, d));
    }
    Some((at + along as f32, rel.perp_dot(fwd).abs()))
}

/// Room for the bus on lane `to`, beside `from`, where it would be `s` along it: nobody next
/// to it, nobody ahead it would run into, and nobody behind who comes up faster. Once well
/// over the line it goes on.
fn beside(t: &TrafficSim, bus: &Bus, from: usize, to: usize, s: f32) -> Beside {
    let lanes = &t.net.lanes;
    let off = lanes[from].nearest_point(bus.position).map_or(0.0, |n| n.1);
    if off > 1.0 {
        return Beside::Free;
    }
    let v = bus.speed.max(0.0);
    let mut out = Beside::Free;
    for f in bodies(t, bus) {
        let Some((at, d)) = along_lane(&lanes[to], &f).filter(|n| n.1 < 4.0) else {
            continue;
        };
        let half = f.half_len as f32;
        let ahead = at - half - (s + bus.front);
        let behind = (s - bus.rear) - (at + half);
        let faster = (f.speed - v).max(0.0);
        let closing = (v - f.speed.max(0.0)).max(0.0);
        // (beyond the lane's own half and that of the vehicle: on another lane)
        // (ahead: room to brake as it does behind others, and half a second)
        let clear = d > 1.0 + f.half_w
            || ahead > 2.0 + closing * 0.5 + closing * closing / (2.0 * FIRM)
            || behind > 3.0 + faster * 4.0;
        if clear {
            continue;
        }
        if ahead < -bus.front {
            return Beside::Taken;
        }
        let nearer = !matches!(out, Beside::Behind(gap, _) if gap < ahead);
        if nearer {
            out = Beside::Behind(ahead, f.speed.max(0.0));
        }
    }
    out
}

/// The place `d` metres on, none past the last lane it knows of. `k` is the lane to look from.
fn place(net: &Network, way: &Way, d: f32, k: &mut usize) -> Option<(DVec3, f32, usize)> {
    let change = |k: usize| way.changes.iter().find(|c| c.k == k);
    while let Some(w) = way.lanes.get(*k + 1) {
        if change(*k + 1).map_or(w.1, |c| c.from) > d {
            break;
        }
        *k += 1;
    }
    let &(l, start) = way.lanes.get(*k)?;
    let lane = &net.lanes[l];
    if d - start > lane.length() + STEP {
        return None;
    }
    let beside = |k: usize| change(k).is_none().then(|| way.lanes.get(k)).flatten();
    let before = if *k == 0 {
        way.before
    } else {
        beside(*k).map(|_| way.lanes[*k - 1].0)
    };
    let after = beside(*k + 1).map(|w| w.0);
    let (mut at, heading) = joined(net, before, l, after, (d - start).min(lane.length()));
    if let Some(c) = change(*k).filter(|c| d < c.from + c.len) {
        // over from the lane before it, bit by bit
        let (l, start) = way.lanes[*k - 1];
        let was = &net.lanes[l];
        let w = ((d - c.from) / c.len).clamp(0.0, 1.0) as f64;
        let from = was.at((d - start).clamp(0.0, was.length())).0;
        at = from.lerp(at, w * w * (3.0 - 2.0 * w));
    }
    Some((at, heading, l))
}

/// The share of the gap between two lanes' ends that the way is off its lane, `x` metres from
/// their joint on a lane `len` long: over the joint it moves from one to the other in one
/// S-curve, the longer the wider the gap.
fn joint_share(gap: f32, len: f32, x: f32) -> f32 {
    let blend = (gap * 14.0).clamp(6.0, 16.0).min(len.max(6.0));
    let t = (0.5 + 0.5 * x / blend).min(1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// The place `s` along lane `l`, its joints with the lanes before and after it smoothed.
fn joined(
    net: &Network,
    before: Option<usize>,
    l: usize,
    after: Option<usize>,
    s: f32,
) -> (DVec3, f32) {
    let lane = &net.lanes[l];
    let (mut p, h) = lane.at(s);
    let len = lane.length();
    let mut ease = |a: usize, b: usize, x: f32, sign: f64| {
        let g = net.lanes[b].start() - net.lanes[a].end();
        if g.length() < 3.0 {
            p += g * sign * joint_share(g.length() as f32, len, x.max(0.0)) as f64;
        }
    };
    if let Some(a) = before {
        ease(a, l, s, -1.0);
    }
    if let Some(b) = after {
        ease(l, b, len - s, 1.0);
    }
    (p, h)
}

/// The way ahead, place by place.
fn places(net: &Network, way: &Way, laws: &TrafficLaws) -> Vec<Place> {
    let mut out = Vec::with_capacity((LOOK / STEP) as usize + 1);
    let mut k = 0;
    let mut d = 0.0f32;
    while d <= LOOK {
        let Some((at, heading, l)) = place(net, way, d, &mut k) else {
            break;
        };
        let lane = &net.lanes[l];
        let limit = if lane.adjusted_speed_limit_kmh(laws) > 0.0 {
            lane.nominal_speed_limit_kmh(laws).min(TOP)
        } else {
            NO_LIMIT
        };
        out.push(Place {
            d,
            at,
            heading,
            limit: limit / 3.6,
        });
        d += STEP;
    }
    out
}

/// The speed from which braking by `a` leads to `v` in `gap` metres (m/s).
pub fn slow_to(v: f32, gap: f32, a: f32) -> f32 {
    if gap <= 0.0 {
        return if v > 0.0 { v * 0.7 } else { 0.0 };
    }
    (v * v + 2.0 * a * gap).sqrt()
}

/// How fast the limits and the bends let it go.
fn free_speed(places: &[Place], bus: &Bus) -> f32 {
    const SPAN: usize = 4;
    let mut v = places[0].limit;
    for (k, p) in places.iter().enumerate() {
        let gap = (p.d - bus.front).max(0.0);
        v = v.min(slow_to(p.limit, gap, EASY));
        if let Some(q) = places.get(k + SPAN) {
            let turn = (q.heading - p.heading + 540.0).rem_euclid(360.0) - 180.0;
            let bend = turn.abs().to_radians() / (SPAN as f32 * STEP);
            if bend > 1e-3 {
                v = v.min(slow_to((BEND / bend).sqrt().max(2.0), gap, EASY));
            }
        }
    }
    v
}

/// How far ahead of its origin the wheel looks (m): further the faster, it stays calm.
fn sight(bus: &Bus) -> f32 {
    (bus.speed.max(0.0) * 0.9 + 4.0).clamp(7.0, 22.0) + bus.pivot + bus.wheelbase * 0.5
}

/// Where the way wants the wheel: the bus's rear axle follows it (`ai_motion::steer`).
fn steer(way: &dyn Fn(f32) -> DVec3, bus: &Bus) -> f32 {
    let h = bus.heading.to_radians();
    let rear = bus.position.truncate() + DVec2::new(h.sin(), h.cos()) * bus.pivot as f64;
    let speed = bus.speed.max(0.0);
    let look = sight(bus) - bus.pivot;
    let lag = 2.0 / HANDS;
    let curvature = pursue(rear, bus.heading, bus.pivot, (speed, lag), look, way);
    let angle = |k: f32| (k * bus.wheelbase).atan();
    (angle(curvature) / angle(bus.lock.max(0.02))).clamp(-1.0, 1.0)
}

/// The pedals towards `target`, no faster on or off than a foot.
fn pedals(target: f32, v: f32, last: &Drive, dt: f32) -> (f32, f32) {
    let err = target - v;
    let (throttle, brake) = if target < 0.2 {
        (
            0.0,
            if v < 0.5 {
                0.4
            } else {
                (0.2 + v * 0.1).min(1.0)
            },
        )
    } else if err < -0.3 {
        (0.0, (-err * 0.25).min(1.0))
    } else {
        ((err * 0.3).clamp(0.0, 0.9), 0.0)
    };
    let toward = |from: f32, to: f32, rate: f32| {
        if to > from {
            to.min(from + rate * dt)
        } else {
            to.max(from - 3.0 * dt)
        }
    };
    (
        toward(last.throttle, throttle, 0.6),
        toward(last.brake, brake, 2.0),
    )
}

/// The gap to the line of the nearest light that holds it.
fn red_light(t: &TrafficSim, way: &[(usize, f32)], bus: &Bus) -> Option<f32> {
    (1..way.len()).find_map(|k| {
        let gap = way[k].1 - bus.front;
        let (c, li) = lights::entry_light(&t.net, way, k)?;
        let state = t.lights.get(c)?.state(li);
        let holds = lights::light_holds(TrafficLightController::aspect(state), gap);
        // (too near to stop for: over the line before it is red)
        let late = bus.speed * bus.speed > 2.0 * 3.5 * gap.max(0.1);
        (holds && !late).then_some(gap)
    })
}

/// The vehicles near the bus.
fn bodies(t: &TrafficSim, bus: &Bus) -> Vec<Footprint> {
    let origin = bus.position.truncate();
    let near = |c: DVec2| (c - origin).length() < LOOK as f64;
    // (as they were given to the traffic: a client's does not step them; and not the bus's own
    // rear sections, whose ids come last)
    let others = t.others.iter().filter(|o| o.0 < 0xFFFF_0000);
    let others = others.map(|&(_, (c, h, hl, hw, speed))| {
        let half = (hl as f64, hw as f64);
        let b = Obb::vehicle(c.truncate(), h, half.0, half.0, half.1);
        Footprint {
            z: c.z,
            ..Footprint::from_obb(usize::MAX, &b, speed)
        }
    });
    t.footprints()
        .into_iter()
        .chain(others)
        .filter(|f| near(f.center))
        .collect()
}

/// A stand can join the road by a bend, without an explicit lane change.
/// Let the car passing alongside clear before the steering starts to swing
/// the nose into its lane. Once the nose is there, both drivers have to stop.
fn passing_at_merge(t: &TrafficSim, bus: &Bus, places: &[Place], bodies: &[Footprint]) -> bool {
    // As in letting_out, only hold a bus that is still pulling away.
    if bus.speed > 3.0 {
        return false;
    }
    let h = bus.heading.to_radians();
    let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
    let look = sight(bus) + bus.front + STEP;
    bodies.iter().any(|f| {
        let rel = f.center - bus.position.truncate();
        let side = rel.dot(right);
        let along = rel.dot(fwd);
        let width = bus.half_width as f64 + f.half_w;
        // Give a car coming up behind the same four seconds as in beside.
        let closing = (f.speed - bus.speed).max(0.0);
        if f.speed < 0.5
            || f.fwd.dot(fwd) < 0.9
            || side.abs() < width
            || side.abs() > look as f64
            || along - f.half_len > bus.front as f64
            || along + f.half_len < -(bus.rear + 4.0 * closing) as f64
        {
            return false;
        }
        let Some(car) = t.cars.get(f.car) else {
            return false;
        };
        let way = car.state.way(&t.net);
        places.iter().take_while(|p| p.d <= look).any(|p| {
            let into = (p.at - bus.position).truncate().dot(right) * side.signum();
            if into <= 0.0 || p.d < bus.front {
                return false;
            }
            let distance = (p.at - car.vehicle.position).truncate().dot(f.fwd);
            let there = way.point(distance.max(0.0) as f32);
            (p.at.z - there.z).abs() < 4.0
                && p.at.truncate().distance(there.truncate()) < width + 0.35
        })
    })
}

/// The gap to whoever is on its way, or will be when it gets there, and how fast they go
/// along it.
fn in_the_way(t: &TrafficSim, places: &[Place], bus: &Bus) -> Option<(f32, f32)> {
    let v = bus.speed.max(2.0);
    let bodies = bodies(t, bus);
    if passing_at_merge(t, bus, places, &bodies) {
        return Some((0.0, 0.0));
    }
    for p in places.iter().filter(|p| p.d >= bus.front) {
        let h = (p.heading as f64).to_radians();
        let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
        // a slice of the bus, where its front will be
        let slice = |margin: f64| Footprint {
            car: usize::MAX,
            center: p.at.truncate(),
            fwd,
            right,
            half_len: STEP as f64 * 0.5,
            half_w: bus.half_width as f64 + margin,
            speed: 0.0,
            z: p.at.z,
        };
        let gap = p.d - bus.front;
        let secs = gap / v;
        for f in bodies.iter().filter(|f| (f.z - p.at.z).abs() < 4.0) {
            let along = (f.fwd.dot(fwd) as f32) * f.speed;
            if slice(0.3).overlaps(f, 0.0) {
                return Some((gap, along.max(0.0)));
            }
            // one that crosses its way and will be there with it
            let crossing = f.speed.abs() > 0.5 && f.fwd.dot(fwd).abs() < 0.9;
            if crossing && secs < 5.0 {
                let mut then = *f;
                then.center += f.fwd * (f.speed * secs) as f64;
                then.half_len += (f.speed.abs() * 0.7) as f64;
                if slice(0.5).overlaps(&then, 0.0) {
                    return Some((gap, 0.0));
                }
            }
        }
        for (at, vel, waiting) in &t.people {
            if (at.z - p.at.z).abs() > 2.5 {
                continue;
            }
            let rel = at.truncate() + *vel * secs.min(3.0) as f64 - p.at.truncate();
            // (those waiting at the kerb for a bus are not walking into it)
            let margin = if *waiting { -0.2 } else { 0.6 };
            if rel.dot(fwd).abs() < STEP as f64 * 0.5 + 0.3
                && rel.dot(right).abs() < bus.half_width as f64 + margin
            {
                return Some((gap, 0.0));
            }
        }
    }
    None
}
