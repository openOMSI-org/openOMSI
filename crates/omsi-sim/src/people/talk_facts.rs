//! What a smart passenger can truthfully know at this moment: where they are, where the bus
//! goes, the weather and the time. Whoever writes their words gets these facts and no others.

use super::talk::WITHIN_EARSHOT;
use super::*;

const STANDING: f64 = 0.5;
/// The middle of a bus at its stop is this close (m) to the stop's own.
const AT_THE_STOP: f64 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whereabouts {
    Seated,
    Standing,
    /// Aboard for a moment only, on the way to a place.
    Boarding,
    /// At the front, to speak with the driver.
    AtDriver,
    /// On the way to the door, or at it, to get off.
    Leaving,
    /// Outside at the stop, not in a bus.
    Waiting,
    /// Outside at the bus, about to get on.
    Entering,
}

impl Whereabouts {
    pub fn outside(self) -> bool {
        matches!(self, Whereabouts::Waiting | Whereabouts::Entering)
    }
}

/// The ride as everybody aboard or at the stop sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ride {
    pub terminus: Option<String>,
    /// The stop the bus stands at.
    pub at: Option<String>,
    /// The stops still to come, the next one first.
    pub coming: Vec<String>,
    /// The stops behind the bus, the last one first.
    pub past: Vec<String>,
    pub moving: bool,
    pub kmh: u32,
    /// Seconds the bus has stood.
    pub stands: u32,
    /// A door is open.
    pub open: bool,
    /// Somebody aboard has asked for the next stop.
    pub wanted: bool,
    /// The bus has braked or turned much too hard a moment ago.
    pub jolted: bool,
    /// Somebody aboard is loud.
    pub loud: bool,
    /// It takes no passengers: a trip to the depot, or no destination shown.
    pub no_service: bool,
    pub free_seats: Option<usize>,
    /// Minutes since midnight.
    pub clock: u32,
    /// Whole minutes behind the timetable.
    pub late: u32,
    /// °C.
    pub outside: f32,
    pub inside: Option<f32>,
    /// It rains or snows.
    pub wet: bool,
    pub dark: bool,
    /// The stop that was driven past a moment ago although somebody had asked for it.
    pub went_past: Option<String>,
    /// What is wrong, the gravest first.
    pub worries: Vec<Worry>,
}

/// What is wrong, as everybody aboard can notice it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worry {
    /// A passenger was thrown to the floor.
    Fall,
    /// The bus went past a stop somebody had asked for.
    WentPast,
    /// The bus gets further and further away from its next stop.
    Astray,
    /// The bus stands in traffic.
    Stuck,
    Driving,
    Late,
    Cold,
    Hot,
    Loud,
}

/// What one passenger's own ride is like.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trip {
    /// The stop they want to go to.
    pub to: Option<String>,
    /// Stops until then, 1 when it is the next one; None when this bus is not known to go there.
    pub stops_left: Option<usize>,
    /// The bus stands at their stop.
    pub there: bool,
    /// The driver has gone past their stop although they had asked for it.
    pub missed: bool,
    /// Kilometres since they got on.
    pub ridden: Option<f64>,
    pub carry: Carry,
}

/// A stop's name as people say it; the timetable has a bare number for one it does not know.
fn said(name: &str) -> Option<String> {
    let name = name.trim();
    (name.chars().any(char::is_alphabetic)).then(|| name.to_string())
}

impl PeopleSim {
    fn stop_said(&self, id: i64) -> Option<String> {
        let named = self.stop_names.as_ref().and_then(|n| n.get(&id));
        named
            .and_then(|n| said(n))
            .or_else(|| said(&self.stops.get(&id)?.name))
    }

    /// The stop the player's bus stands at; `next` is the one it is coming to.
    pub(super) fn stop_served(&self, bus: &BusNow, next: Option<i64>) -> Option<i64> {
        let id = next.filter(|_| bus.speed.abs() < STANDING)?;
        let close = |s: &PaxStop| s.pos.distance(bus.pos) < AT_THE_STOP;
        let here = doors_open(bus) || self.in_stop_box(id, bus.id);
        (here || self.stops.get(&id).is_some_and(close)).then_some(id)
    }

    pub(super) fn ride(&self, bus: &BusNow) -> Ride {
        let (mut coming, mut past, mut terminus) = (Vec::new(), Vec::new(), None);
        let mut no_service = bus.terminus.is_none();
        if let Some((trip, next, done)) = &self.duty {
            let left = if *done { trip.stops.len() } else { *next };
            let (gone, ahead) = trip.stops.split_at(left.min(trip.stops.len()));
            let calls = |s: &&(i64, String, bool)| s.2;
            coming = (ahead.iter().filter(calls))
                .filter_map(|(_, name, _)| said(name))
                .collect();
            past = (gone.iter().rev().filter(calls))
                .filter_map(|(_, name, _)| said(name))
                .collect();
            terminus = said(&trip.terminus);
            no_service = !trip.public;
        } else if let Some(next) = &self.player_next_stop {
            coming.extend(said(&next.name));
        }
        let moving = bus.speed.abs() >= STANDING;
        let at = self.served_stop.filter(|_| !moving);
        let at = at.and_then(|id| self.stop_said(id));
        if coming.first().is_some_and(|c| Some(c) == at.as_ref()) {
            coming.remove(0);
        }
        let leaving = |p: &Person| self.whereabouts(p, bus.pos) == Some(Whereabouts::Leaving);
        Ride {
            terminus: terminus.or_else(|| said(bus.terminus.as_deref()?)),
            at,
            coming,
            past,
            moving,
            kmh: (bus.speed.abs() * 3.6).min(200.0) as u32,
            stands: 0,
            open: doors_open(bus),
            wanted: self.people.iter().any(leaving),
            jolted: false,
            loud: self.loud.open(),
            no_service,
            free_seats: self.free_seats(bus),
            clock: (self.time_of_day.rem_euclid(86_400.0) / 60.0) as u32,
            late: (self.delay / 60.0).clamp(0.0, 600.0) as u32,
            outside: bus.air.outside,
            inside: bus.air.temp,
            wet: self.wet,
            dark: bus.air.brightness < 0.2,
            went_past: None,
            worries: Vec::new(),
        }
    }

    fn free_seats(&self, bus: &BusNow) -> Option<usize> {
        let taken = self.seats.get(&bus.id)?;
        let seats = bus.cabin.seats.iter().enumerate().filter(|(_, s)| s.seated);
        let free = |k: usize| !taken.get(k).copied().unwrap_or(false);
        let works = |k: usize| !bus.places_off.get(k).copied().unwrap_or(false);
        Some(seats.filter(|(k, _)| free(*k) && works(*k)).count())
    }

    /// Where somebody is who can hear the driver; None for everybody else.
    pub(super) fn whereabouts(&self, p: &Person, bus: DVec3) -> Option<Whereabouts> {
        let State::Pax(x) = &p.state else {
            return None;
        };
        if p.remote || p.puppet.is_some() || p.age < 6.0 || x.is_inspector || x.fall.is_some() {
            return None;
        }
        let aboard = p.inside(BusId::Player);
        match x.task {
            Task::SittingInBus if aboard && self.on_their_feet(x) => Some(Whereabouts::Standing),
            Task::SittingInBus if aboard => Some(Whereabouts::Seated),
            Task::InBusToPlace if aboard => {
                let visit = self.talk.visit.as_ref().filter(|v| v.who == p.id);
                Some(match visit.map(|v| v.is_there()) {
                    Some(true) => Whereabouts::AtDriver,
                    Some(false) => Whereabouts::Standing,
                    None => Whereabouts::Boarding,
                })
            }
            Task::InBusToExit if aboard => Some(Whereabouts::Leaving),
            Task::WaitingForBus | Task::ToBus | Task::WalkingToBus
                if p.place == Place::Ground && p.position.distance(bus) < WITHIN_EARSHOT =>
            {
                let enters = x.task == Task::WalkingToBus && x.bus == Some(BusId::Player);
                Some(match enters {
                    true => Whereabouts::Entering,
                    false => Whereabouts::Waiting,
                })
            }
            _ => None,
        }
    }

    fn on_their_feet(&self, x: &Pax) -> bool {
        let seats = self.player_cabin.as_ref().map(|c| &c.seats);
        let place = seats.and_then(|s| s.get(x.seat?));
        place.is_some_and(|s| !s.seated)
    }

    pub(super) fn trip(&self, p: &Person, ride: &Ride, missed: Option<&str>) -> Trip {
        let State::Pax(x) = &p.state else {
            return Trip::default();
        };
        let Some(dest) = x.dest.as_deref().map(str::trim) else {
            return Trip {
                carry: p.carry,
                ..Trip::default()
            };
        };
        let to = said(dest).or_else(|| self.stop_said(dest.parse().ok()?));
        let same = |name: &String| Some(name) == to.as_ref();
        let last = || (to == ride.terminus && to.is_some()).then_some(ride.coming.len());
        let left = ride.coming.iter().position(same).map(|k| k + 1);
        let km = self.odometer.get(&BusId::Player);
        Trip {
            stops_left: left.or_else(|| last().filter(|n| *n > 0)),
            there: ride.at.as_ref().is_some_and(same),
            missed: missed.is_some_and(|m| m.trim() == dest),
            ridden: x.boarded_km.zip(km).map(|(from, now)| now - from),
            carry: p.carry,
            to,
        }
    }
}

pub(super) fn doors_open(bus: &BusNow) -> bool {
    bus.entry_open.iter().chain(&bus.exit_open).any(|o| *o)
}
