//! Advice for single drivers from outside the simulation (the setting "Smart traffic"). It only
//! ever makes a driver slower, more courteous, brisker within the limits or willing to change
//! lanes; the right of way, the gaps, the lights and the brakes stay with the traffic itself.

use super::model::PlayerBox;
use super::motorway::on_fast_road;
use super::*;
use glam::DVec3;

/// Nothing advised is kept longer than this (s), so that a silent adviser changes nothing.
const KEPT: f32 = 8.0;
const SLOWED: f32 = 6.0;
const BRAKED: f32 = 4.0;
const WAITED: f32 = 4.0;
/// A driver told to wait is not told so again for this long (s).
const NO_WAIT_AGAIN: f32 = 20.0;
/// Below this speed (m/s) somebody may be told to stand.
const ROLLING: f32 = 3.0;
/// However often it is told, nobody slows down below this share of what they would drive here.
const SLOWEST: f32 = 0.6;
const SLOWEST_ON_A_FAST_ROAD: f32 = 0.8;
const SIGHT: f64 = 70.0;
/// The gap in time (s) that a brisker driver must have before them.
const BRISK_HEADWAY: f32 = 2.5;
const BRISK_FOR: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maneuver {
    KeepOn,
    SpeedUp,
    SlowDown,
    Brake,
    Wait,
    GiveWay,
    ChangeLeft,
    ChangeRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Taken,
    /// A milder one was taken in its place.
    Softened(Maneuver),
    Refused(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Car,
    Bus,
    /// A bus that somebody drives: the player's or a LAN player's.
    PlayersBus,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ahead {
    pub who: Who,
    /// From bumper to bumper (m).
    pub gap: f32,
    pub speed: f32,
    pub braking: bool,
}

/// What one driver sees, in numbers: no name from a map or a mod is part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    pub id: u64,
    pub bus: bool,
    pub speed: f32,
    pub limit: f32,
    pub ahead: Option<Ahead>,
    /// The distance to the red light it stops for (m).
    pub red_light: Option<f32>,
    /// It gives way at a junction.
    pub yields: bool,
    pub stood: f32,
    /// A bus that pulls out of its stop, and somebody who wants into this lane (m ahead).
    pub leaving_bus: Option<f32>,
    pub merging: Option<f32>,
    pub left: bool,
    pub right: bool,
    /// How fast the driver likes to go (1 is the limit).
    pub temper: f32,
    /// How much there is to decide; 0 on an empty road.
    pub interest: f32,
}

#[derive(Clone, Copy, Debug)]
struct Given {
    what: Maneuver,
    cap: Option<f32>,
    until: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Advisor {
    given: HashMap<u64, Given>,
    /// Until when those who were told to wait are not told so again.
    waited: HashMap<u64, f32>,
    pub taken: u32,
    pub softened: u32,
    pub refused: u32,
}

impl Advisor {
    fn now(&self, id: u64, time: f32) -> Option<&Given> {
        if self.given.is_empty() {
            return None;
        }
        self.given.get(&id).filter(|g| time < g.until)
    }

    /// What car `id` has been told and still follows at `time`.
    pub fn of(&self, id: u64, time: f32) -> Option<Maneuver> {
        self.now(id, time).map(|g| g.what)
    }

    pub(super) fn gives_way(&self, id: u64, time: f32) -> bool {
        self.of(id, time) == Some(Maneuver::GiveWay)
    }

    /// The side (1 left, 2 right) it is to change to.
    pub(super) fn side(&self, id: u64, time: f32) -> Option<i32> {
        match self.of(id, time)? {
            Maneuver::ChangeLeft => Some(1),
            Maneuver::ChangeRight => Some(2),
            _ => None,
        }
    }

    pub fn clear(&mut self) {
        self.given.clear();
        self.waited.clear();
    }
}

/// How far `at` is ahead and to the right of `car`.
fn seen_from(car: &AiCar, at: DVec3) -> (f64, f64) {
    let h = car.vehicle.heading.to_radians();
    let to = (at - car.vehicle.position).truncate();
    (
        to.dot(DVec2::new(h.sin(), h.cos())),
        to.dot(DVec2::new(h.cos(), -h.sin())),
    )
}

impl TrafficSim {
    /// The cars within `reach` of `near` that have something to decide, most of it first.
    pub fn sights(&self, near: DVec3, reach: f64, most: usize) -> Vec<Sight> {
        let close = |c: &AiCar| c.vehicle.position.distance_squared(near) < reach * reach;
        let mut all: Vec<Sight> = (0..self.cars.len())
            .filter(|&i| close(&self.cars[i]) && self.cannot_follow(i).is_none())
            .map(|i| self.sight(i))
            .filter(|s| s.interest > 0.0)
            .collect();
        all.sort_by(|a, b| b.interest.total_cmp(&a.interest).then(a.id.cmp(&b.id)));
        all.truncate(most);
        all
    }

    fn sight(&self, i: usize) -> Sight {
        let car = &self.cars[i];
        let st = &car.state;
        let lane = &self.net.lanes[st.lane];
        let beside = |l: Option<usize>| l.is_some_and(|l| self.open_to(i, l));
        let mut sight = Sight {
            id: car.id,
            bus: car.is_bus(),
            speed: st.speed.max(0.0),
            limit: st.lane_speed(lane),
            ahead: self.nearest_ahead(i),
            red_light: car.light_at.filter(|_| car.light_hold),
            yields: car.yielding,
            stood: car.stopped,
            leaving_bus: self.leaving_bus(i),
            merging: self.merging_ahead(i),
            left: beside(lane.left),
            right: beside(lane.right),
            temper: st.desire,
            interest: 0.0,
        };
        sight.interest = interest(&sight);
        sight
    }

    fn nearest_ahead(&self, i: usize) -> Option<Ahead> {
        let car = &self.cars[i];
        let front = car.state.front as f64;
        let in_way = |at: DVec3, rear: f64| {
            let (along, side) = seen_from(car, at);
            let gap = along - rear - front;
            (side.abs() < 1.8 && along > 0.0 && gap < SIGHT).then_some(gap.max(0.0) as f32)
        };
        let cars = self.cars.iter().filter(|o| o.id != car.id).filter_map(|o| {
            let gap = in_way(o.vehicle.position, o.state.rear as f64)?;
            Some(Ahead {
                who: if o.is_bus() { Who::Bus } else { Who::Car },
                gap,
                speed: o.state.speed.max(0.0),
                braking: o.state.braking,
            })
        });
        let driven = (self.player.iter())
            .chain(&self.others_now)
            .filter_map(|p: &PlayerBox| {
                Some(Ahead {
                    who: Who::PlayersBus,
                    gap: in_way(p.0, p.2 as f64)?,
                    speed: p.4.max(0.0),
                    braking: false,
                })
            });
        cars.chain(driven).min_by(|a, b| a.gap.total_cmp(&b.gap))
    }

    fn leaving_bus(&self, i: usize) -> Option<f32> {
        let car = &self.cars[i];
        let near = |at: DVec3| {
            let (along, side) = seen_from(car, at);
            ((5.0..50.0).contains(&along) && side.abs() < 6.0).then_some(along as f32)
        };
        let ours = self.pulling_out.iter().filter_map(|p| near(p.0));
        let buses = (self.cars.iter())
            .filter(|o| o.id != car.id && o.is_bus() && o.at_stop() && o.state.signal != 0)
            .filter_map(|o| near(o.vehicle.position));
        ours.chain(buses).min_by(f32::total_cmp)
    }

    fn merging_ahead(&self, i: usize) -> Option<f32> {
        let car = &self.cars[i];
        let wants_in = |o: &&AiCar| {
            (o.sideways.waiting)
                .is_some_and(|(to, at)| to == car.state.lane && self.time - at < 0.5)
        };
        (self.cars.iter())
            .filter(|o| o.id != car.id)
            .filter(wants_in)
            .map(|o| seen_from(car, o.vehicle.position).0)
            .filter(|along| (2.0..40.0).contains(along))
            .map(|along| along as f32)
            .min_by(f32::total_cmp)
    }

    /// Why nobody may advise car `i` now.
    fn cannot_follow(&self, i: usize) -> Option<&'static str> {
        let car = &self.cars[i];
        let lane = &self.net.lanes[car.state.lane];
        if self.mirror {
            Some("the host drives this car")
        } else if car.is_rail() || lane.kind != LaneKind::Street {
            Some("not a road vehicle on a road")
        } else if car.given || car.gone || car.police.is_some() {
            Some("it has an order of its own")
        } else if car.make_way.is_some() || self.emergency.is_siren(car.id) {
            Some("an emergency vehicle is at work")
        } else if car.reserved.contains(&car.state.lane) {
            Some("it is crossing a junction")
        } else if car.recovery.active || car.passing.is_some() || car.state.change.is_some() {
            Some("it is in the middle of a maneuver")
        } else {
            None
        }
    }

    /// Tells the driver of car `id` to do `what`, as far as that is safe and makes sense now.
    pub fn advise(&mut self, id: u64, what: Maneuver) -> Verdict {
        let time = self.time;
        self.advice.given.retain(|_, g| time < g.until);
        self.advice.waited.retain(|_, until| time < *until);
        let verdict = self.judge(id, what);
        let a = &mut self.advice;
        let count = match verdict {
            Verdict::Taken => &mut a.taken,
            Verdict::Softened(_) => &mut a.softened,
            Verdict::Refused(_) => &mut a.refused,
        };
        *count = count.saturating_add(1);
        let what = match verdict {
            Verdict::Taken => what,
            Verdict::Softened(milder) => milder,
            Verdict::Refused(_) => return verdict,
        };
        self.follow(id, what);
        verdict
    }

    fn judge(&self, id: u64, what: Maneuver) -> Verdict {
        use Maneuver::*;
        let Some(i) = self.cars.iter().position(|c| c.id == id) else {
            return Verdict::Refused("the car is gone");
        };
        if let Some(why) = self.cannot_follow(i) {
            return Verdict::Refused(why);
        }
        let seen = self.sight(i);
        let closing = (seen.ahead).is_some_and(|a| a.gap < 40.0 && a.speed < seen.speed + 0.5);
        let someone = seen.leaving_bus.is_some() || seen.merging.is_some();
        let fast = on_fast_road(
            &self.net,
            self.cars[i].state.lane,
            self.laws.default_speed_limit_kmh,
        );
        match what {
            KeepOn | SlowDown => Verdict::Taken,
            SpeedUp => {
                let room = (seen.ahead).is_none_or(|a| a.gap > seen.speed * BRISK_HEADWAY + 5.0);
                if room && !someone && !seen.yields && seen.red_light.is_none() {
                    Verdict::Taken
                } else {
                    Verdict::Refused("the way is not clear")
                }
            }
            Brake if !fast && (closing || someone || seen.red_light.is_some()) => Verdict::Taken,
            Brake => Verdict::Softened(SlowDown),
            Wait => {
                let waited = self.advice.waited.contains_key(&id);
                if fast || seen.speed > ROLLING || waited || !(someone || seen.yields) {
                    Verdict::Softened(SlowDown)
                } else {
                    Verdict::Taken
                }
            }
            GiveWay if someone => Verdict::Taken,
            GiveWay => Verdict::Refused("there is nobody to let in"),
            ChangeLeft if !seen.left => Verdict::Refused("there is no open lane on the left"),
            ChangeRight if !seen.right => Verdict::Refused("there is no open lane on the right"),
            ChangeLeft | ChangeRight => Verdict::Taken,
        }
    }

    fn follow(&mut self, id: u64, what: Maneuver) {
        let Some(i) = self.cars.iter().position(|c| c.id == id) else {
            return;
        };
        let fast = on_fast_road(
            &self.net,
            self.cars[i].state.lane,
            self.laws.default_speed_limit_kmh,
        );
        let st = &mut self.cars[i].state;
        let v = st.speed.max(0.0);
        let share = if fast {
            SLOWEST_ON_A_FAST_ROAD
        } else {
            SLOWEST
        };
        let least = st.lane_speed(&self.net.lanes[st.lane]) * share;
        let (cap, kept) = match what {
            Maneuver::SlowDown => (Some((v * 0.7).max(least)), SLOWED),
            Maneuver::Brake => (Some((v * 0.35).max(ROLLING)), BRAKED),
            Maneuver::Wait => (Some(0.0), WAITED),
            _ => (None, KEPT),
        };
        if what == Maneuver::SpeedUp {
            st.brisk_until = st.brisk_until.max(st.odometer + BRISK_FOR);
        }
        let until = self.time + kept;
        if what == Maneuver::Wait {
            self.advice.waited.insert(id, until + NO_WAIT_AGAIN);
        }
        self.advice.given.insert(id, Given { what, cap, until });
    }

    /// The speed (m/s) that car `i` has been told to keep below.
    pub(super) fn advised_cap(&self, i: usize) -> Option<f32> {
        let cap = self.advice.now(self.cars[i].id, self.time)?.cap?;
        self.cannot_follow(i).is_none().then_some(cap)
    }
}

fn interest(s: &Sight) -> f32 {
    let mut sum = 0.0;
    if let Some(a) = s.ahead {
        let closing = (s.speed - a.speed).max(0.0);
        let near = (1.0 - a.gap / (s.speed * 3.0 + 10.0)).max(0.0);
        sum += near * (1.0 + closing * 0.3);
        if a.braking && near > 0.0 {
            sum += 0.5;
        }
        if a.who == Who::PlayersBus {
            sum += near;
        }
    }
    if s.leaving_bus.is_some() {
        sum += 3.0;
    }
    if s.merging.is_some() {
        sum += 2.0;
    }
    if s.yields {
        sum += 1.0 + (s.stood / 20.0).min(1.0);
    }
    if s.red_light.is_some() && s.speed < 0.5 && !s.yields {
        sum *= 0.2;
    }
    sum
}
