//! Riders of the player's bus as characters (the setting "Smart passengers"): who they are, how
//! they feel, what they remember, and the moments at which one of them might say something. The
//! words come from outside (`PeopleSim::speak`); they are shown and remembered, and move the
//! speaker's mood a little. They never change what a passenger does, pays or is worth.

use super::at_the_driver::Visit;
use super::talk_facts::{Ride, Trip, Whereabouts, Worry};
use super::*;
use std::collections::VecDeque;

pub const LONGEST: usize = 140;
const LONGEST_ANNOUNCEMENT: usize = 200;
/// A moment that nobody took up for this long (s) has passed.
const FRESH: f64 = 15.0;
const WAITING: usize = 4;
/// Somebody who spoke leaves it to others for this long (s).
const SILENT: f64 = 45.0;
/// The same kind of moment does not come up again for this long (s).
const AGAIN: f64 = 60.0;
/// Who waits outside hears the driver of a standing bus from this close (m, from its middle).
pub(super) const WITHIN_EARSHOT: f64 = 14.0;
/// Somebody who spoke with the driver goes on with it for this long (s).
const CONVERSATION: f64 = 90.0;
/// The driver may take this long (s) to answer what was said to them.
const TO_ANSWER: f64 = 30.0;
/// Two who talk to each other stand or sit this close (m).
const BESIDE: f64 = 2.5;
/// Somebody goes to the driver once in this many pauses between two conversations.
const QUESTIONS: f64 = 4.0;
/// Who has spoken with the driver leaves the next visit to others for this long (s).
const SOMEBODY_ELSE: f64 = 600.0;
const HELD_UP: f64 = 90.0;
/// A bus this far ahead of its time (s) waits for it, and is not stuck.
const WAITS_FOR_ITS_TIME: f64 = -60.0;
/// The doors may stay shut at a stop for this long (s) before somebody asks for them.
const DOORS_SHUT: f64 = 6.0;
/// A hard braking is on everybody's mind for this long (s), a missed stop for that long.
const SHAKEN: f64 = 40.0;
const MISSED: f64 = 240.0;
/// Two talk about the same worry again after this long (s).
const STILL_WORRIED: f64 = 240.0;
/// Nobody begins a conversation this soon after the last words of another (s).
const AFTER_A_TALK: f64 = 15.0;
/// A bus that is somewhere else a second later (m) was put there.
const PUT_THERE: f64 = 100.0;
/// So much further from its next stop (m) than it has been, the bus seems to be on a wrong way.
const ASTRAY: f64 = 600.0;
/// A delay (min) people worry about.
const VERY_LATE: u32 = 10;
/// How much of a mood is left after a minute.
const MOOD_LEFT: f64 = 0.85;
const MOST_MOOD: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trouble {
    Dark,
    Hot,
    Cold,
    Damp,
    Late,
    Driving,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Moment {
    /// The driver has said this to everybody.
    Announcement(String),
    Jolt,
    Trouble(Trouble),
    /// The bus went past this stop although somebody had asked for it.
    MissedStop(String),
    /// The bus stands at a stop with its doors shut, and somebody wants to get off or on.
    DoorsShut,
    /// Somebody aboard is loud, and the driver is told.
    LoudPassenger,
    /// The bus runs this many minutes late.
    Late(u32),
    /// The bus has stood in traffic for this many minutes.
    HeldUp(u32),
    /// Somebody would like to know something, or have a word with the driver.
    Question,
    /// Two share what worries them.
    Worry(Worry),
    Smalltalk,
}

impl Moment {
    fn weight(&self) -> u8 {
        match self {
            Moment::Announcement(_) => 8,
            Moment::MissedStop(_) => 7,
            Moment::DoorsShut => 6,
            Moment::LoudPassenger => 5,
            Moment::Jolt => 4,
            Moment::Trouble(_) => 3,
            Moment::Late(_) | Moment::HeldUp(_) | Moment::Question => 2,
            Moment::Worry(_) => 1,
            Moment::Smalltalk => 0,
        }
    }

    fn is_like(&self, other: &Moment) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Worth the way to the front, where the bus is not waited for with a hand on the door.
    fn is_said_in_person(&self) -> bool {
        matches!(
            self,
            Moment::Trouble(_)
                | Moment::LoudPassenger
                | Moment::Late(_)
                | Moment::HeldUp(_)
                | Moment::Question
        )
    }

    /// Two riders with each other, not one to the driver.
    pub fn is_private(&self) -> bool {
        matches!(self, Moment::Smalltalk | Moment::Worry(_))
    }
}

/// What somebody is like, from 0 to 1 each, the same for as long as they live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Character {
    pub patience: f32,
    pub warmth: f32,
    pub talkative: f32,
    pub nerve: f32,
}

impl Character {
    /// Drawn from the person's number, so that no random number of the game is used up.
    pub fn of(id: u32) -> Character {
        let mut x = (id as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut draw = || {
            x ^= x >> 30;
            x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x ^= x >> 27;
            (x >> 40) as f32 / (1u64 << 24) as f32
        };
        Character {
            patience: draw(),
            warmth: draw(),
            talkative: draw(),
            nerve: draw(),
        }
    }
}

#[derive(Clone, Debug)]
struct Inner {
    /// From -1 (angry) to 1 (happy).
    mood: f32,
    memory: VecDeque<Said>,
    spoke: f64,
    /// When they last said something to the driver.
    with_driver: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Driver,
    Myself,
    Neighbour,
}

/// Something somebody heard or said, and who said it.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub by: By,
    pub text: String,
}

/// One rider as the one who writes their words gets to know them.
#[derive(Clone, Debug, PartialEq)]
pub struct Speaker {
    pub id: u32,
    pub character: Character,
    pub mood: f32,
    pub age: f32,
    pub female: bool,
    pub place: Whereabouts,
    pub trip: Trip,
    /// What they have asked the driver, who has not answered yet.
    pub asked: Option<String>,
    pub memory: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub moment: Moment,
    /// One, or two who talk to each other.
    pub speakers: Vec<Speaker>,
    pub riders: usize,
    pub ride: Ride,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub who: u32,
    pub text: String,
    pub to_driver: bool,
    pub age: f32,
    pub female: bool,
}

impl Line {
    /// How long it takes to read.
    pub fn seconds(&self) -> f32 {
        2.5 + self.text.chars().count() as f32 * 0.05
    }
}

#[derive(Clone, Debug)]
pub struct Talk {
    pub on: bool,
    /// So many lines does everybody remember.
    pub memory: usize,
    /// Seconds between two conversations nobody gave cause for.
    pub pause: f64,
    /// Whether riders talk to each other, and not only to the driver.
    pub chatter: bool,
    inner: HashMap<u32, Inner>,
    moments: Vec<(f64, Moment)>,
    had: Vec<(f64, Moment)>,
    next_smalltalk: f64,
    next_question: Option<f64>,
    pub(super) visit: Option<Visit>,
    /// Who could go to the driver now.
    free_to_go: Vec<u32>,
    told_late: u32,
    stood_since: Option<f64>,
    stopped_at: Option<f64>,
    shut_since: Option<f64>,
    jolt: Option<f64>,
    missed: Option<(f64, String)>,
    fall: Option<f64>,
    /// The next stop, how near the bus has been to it and how far it is (m).
    nearest: Option<(i64, f64, f64)>,
    worried: Vec<(f64, Worry)>,
    /// When two talked to each other last.
    talked: f64,
    cooled: f64,
    lines: VecDeque<Line>,
    bus: DVec3,
    pub(super) ride: Ride,
}

impl Default for Talk {
    fn default() -> Self {
        Talk {
            on: false,
            memory: 4,
            pause: 30.0,
            chatter: true,
            inner: HashMap::new(),
            moments: Vec::new(),
            had: Vec::new(),
            next_smalltalk: 0.0,
            next_question: None,
            visit: None,
            free_to_go: Vec::new(),
            told_late: 0,
            stood_since: None,
            stopped_at: None,
            shut_since: None,
            jolt: None,
            missed: None,
            fall: None,
            nearest: None,
            worried: Vec::new(),
            talked: f64::NEG_INFINITY,
            cooled: 0.0,
            lines: VecDeque::new(),
            bus: DVec3::ZERO,
            ride: Ride::default(),
        }
    }
}

fn one_line(text: &str, most: usize) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .collect();
    let line = words
        .into_iter()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    line.chars().take(most).collect()
}

impl Talk {
    fn happens(&mut self, moment: Moment, time: f64) {
        let recent = |list: &[(f64, Moment)], within: f64| {
            (list.iter()).any(|(t, m)| m.is_like(&moment) && (0.0..within).contains(&(time - t)))
        };
        let again = match moment {
            Moment::Announcement(_) => false,
            Moment::Smalltalk => recent(&self.moments, FRESH),
            _ => recent(&self.moments, FRESH) || recent(&self.had, AGAIN),
        };
        if !self.on || again {
            return;
        }
        if self.moments.len() >= WAITING {
            let least = (0..self.moments.len()).min_by_key(|&k| self.moments[k].1.weight());
            match least {
                Some(k) if self.moments[k].1.weight() <= moment.weight() => self.moments.remove(k),
                _ => return,
            };
        }
        self.moments.push((time, moment));
    }

    pub(super) fn jolted(&mut self, time: f64) {
        if !self.on {
            return;
        }
        self.jolt = Some(time);
        for (id, inner) in &mut self.inner {
            let shaken = 0.12 * (1.2 - Character::of(*id).nerve);
            inner.mood = (inner.mood - shaken).max(-1.0);
        }
        self.happens(Moment::Jolt, time);
    }

    /// The bus is past `stop`, which somebody at a door had asked for.
    pub fn went_past(&mut self, stop: &str, time: f64) {
        if self.on {
            self.missed = Some((time, stop.to_string()));
            self.happens(Moment::MissedStop(stop.to_string()), time);
        }
    }

    pub(super) fn let_off(&mut self) {
        self.missed = None;
        self.moments
            .retain(|(_, m)| !matches!(m, Moment::MissedStop(_)));
    }

    /// Somebody has said one of OMSI's own complaints, the voice `name`.
    pub(super) fn complained(&mut self, who: u32, name: &str, time: f64) {
        let about = [
            ("TooDark", Trouble::Dark),
            ("TooHot", Trouble::Hot),
            ("TooCold", Trouble::Cold),
            ("TooWet", Trouble::Damp),
            ("TooLate", Trouble::Late),
            ("TooBad", Trouble::Driving),
        ];
        let Some((_, trouble)) = about.iter().find(|(n, _)| name.starts_with(n)) else {
            return;
        };
        if let Some(inner) = self.inner.get_mut(&who) {
            inner.mood = (inner.mood - 0.2).max(-1.0);
        }
        self.happens(Moment::Trouble(*trouble), time);
    }

    /// The next line to show.
    pub fn take_line(&mut self) -> Option<Line> {
        self.lines.pop_front()
    }

    pub fn mood(&self, id: u32) -> Option<f32> {
        self.inner.get(&id).map(|i| i.mood)
    }

    fn forget_all(&mut self) {
        let Talk {
            on,
            memory,
            pause,
            chatter,
            ..
        } = *self;
        // (who stands at the front is sent back to their place)
        let visit = self.visit.take().map(|mut v| {
            v.goes_back();
            v
        });
        *self = Talk {
            on,
            memory,
            pause,
            chatter,
            visit,
            ..Talk::default()
        };
    }
}

impl PeopleSim {
    /// Once a frame: who is aboard, how their moods settle, and what there is to talk about.
    pub fn talk_tick(&mut self, bus: Option<&BusNow>) {
        if !self.talk.on {
            return;
        }
        let Some(bus) = bus.filter(|_| !self.mirror) else {
            self.talk.forget_all();
            return;
        };
        let time = self.time;
        if !(0.0..1.0).contains(&(time - self.talk.cooled)) {
            self.talk.cooled = time;
            self.talk.ride = self.ride(bus);
            self.look_back(time);
            self.talk.ride.worries = self.worries(bus, time);
            self.talk.bus = if self.talk.ride.moving {
                DVec3::INFINITY
            } else {
                bus.pos
            };
            self.meet_riders();
            self.notice(bus, time);
            self.step_visit(bus);
            let wanted = self.talk.moments.iter().any(|m| m.1.is_said_in_person());
            self.talk.free_to_go = match wanted {
                true => self.may_go_to_driver(bus),
                false => Vec::new(),
            };
        }
    }

    /// What the ride owes to the moments before this one.
    fn look_back(&mut self, time: f64) {
        let talk = &mut self.talk;
        let within = |since: f64, most: f64| (0.0..most).contains(&(time - since));
        talk.jolt = talk.jolt.filter(|t| within(*t, SHAKEN));
        talk.missed = talk.missed.take().filter(|(t, _)| within(*t, MISSED));
        talk.ride.jolted = talk.jolt.is_some();
        talk.stopped_at = (!talk.ride.moving).then(|| talk.stopped_at.unwrap_or(time).min(time));
        talk.ride.went_past = talk.missed.as_ref().map(|(_, stop)| stop.clone());
        talk.ride.stands = talk.stopped_at.map_or(0, |t| (time - t) as u32);
    }

    /// What is wrong now, the gravest first.
    fn worries(&mut self, bus: &BusNow, time: f64) -> Vec<Worry> {
        let down = |p: &Person| matches!(&p.state, State::Pax(x) if x.fall.is_some() && x.inside == Some(bus.id));
        if self.people.iter().any(down) {
            self.talk.fall = Some(time);
        }
        let on_its_way = (self.player_next_stop.as_ref())
            .filter(|_| {
                self.duty
                    .as_ref()
                    .is_some_and(|(_, next, done)| *next > 0 && !done)
            })
            .map(|stop| (stop.id, stop.pos.distance(bus.pos)));
        self.talk.nearest = on_its_way.map(|(id, now)| match self.talk.nearest {
            Some((stop, near, last)) if stop == id && (now - last).abs() < PUT_THERE => {
                (id, near.min(now), now)
            }
            _ => (id, now, now),
        });
        let talk = &self.talk;
        let (ride, since) = (&talk.ride, |t: Option<f64>| {
            t.is_some_and(|t| time - t < SHAKEN)
        });
        let stuck = talk.stood_since.is_some_and(|t| time - t > HELD_UP);
        let felt = ride.inside.unwrap_or(20.0);
        let all = [
            (Worry::Fall, since(talk.fall)),
            (Worry::WentPast, ride.went_past.is_some()),
            (
                Worry::Astray,
                talk.nearest
                    .is_some_and(|(_, near, now)| now - near > ASTRAY),
            ),
            (Worry::Stuck, stuck),
            (Worry::Driving, ride.jolted),
            (Worry::Late, ride.late >= VERY_LATE),
            (Worry::Cold, felt < 10.0),
            (Worry::Hot, felt > 30.0),
            (Worry::Loud, ride.loud),
        ];
        all.into_iter()
            .filter_map(|(w, is)| is.then_some(w))
            .collect()
    }

    /// Somebody wants to get off at this stop, or on, and no door is open.
    fn wants_the_doors(&self) -> bool {
        let ride = &self.talk.ride;
        let at_a_door = |p: &Person| {
            let place = self.whereabouts(p, self.talk.bus);
            matches!(place, Some(Whereabouts::Leaving | Whereabouts::Entering))
        };
        ride.at.is_some() && !ride.open && self.people.iter().any(at_a_door)
    }

    fn meet_riders(&mut self) {
        let riders: Vec<u32> = (self.people.iter())
            .filter(|p| self.whereabouts(p, self.talk.bus).is_some())
            .map(|p| p.id)
            .collect();
        let left = MOOD_LEFT.powf(1.0 / 60.0) as f32;
        self.talk.inner.retain(|id, _| riders.contains(id));
        for id in riders {
            let inner = self.talk.inner.entry(id).or_insert_with(|| Inner {
                mood: Character::of(id).warmth * 0.4,
                memory: VecDeque::new(),
                spoke: f64::NEG_INFINITY,
                with_driver: f64::NEG_INFINITY,
            });
            inner.mood *= left;
        }
    }

    fn notice(&mut self, bus: &BusNow, time: f64) {
        self.talk
            .moments
            .retain(|(t, _)| (0.0..FRESH).contains(&(time - t)));
        self.talk
            .had
            .retain(|(t, _)| (0.0..AGAIN).contains(&(time - t)));
        if self.talk.inner.is_empty() {
            return;
        }
        let late = self.talk.ride.late;
        if late < 2 {
            self.talk.told_late = 0;
        } else if late >= self.talk.told_late + 3 {
            self.talk.told_late = late;
            self.talk.happens(Moment::Late(late), time);
        }
        let in_traffic =
            bus.speed.abs() < 0.5 && self.served_stop.is_none() && self.delay > WAITS_FOR_ITS_TIME;
        let since = *self.talk.stood_since.get_or_insert(time);
        if !in_traffic || time < since {
            self.talk.stood_since = None;
        } else if time - since > HELD_UP {
            self.talk
                .happens(Moment::HeldUp(((time - since) / 60.0).ceil() as u32), time);
        }
        if !self.wants_the_doors() {
            self.talk.shut_since = None;
        } else if time - *self.talk.shut_since.get_or_insert(time) >= DOORS_SHUT {
            self.talk.happens(Moment::DoorsShut, time);
        }
        if self.loud.open() {
            self.talk.happens(Moment::LoudPassenger, time);
        }
        let pause = QUESTIONS * self.talk.pause;
        let due = *self.talk.next_question.get_or_insert(time + pause / 2.0);
        if time >= due {
            self.talk.next_question = Some(time + pause);
            self.talk.happens(Moment::Question, time);
        }
        if !self.talk.chatter || time - self.talk.talked < AFTER_A_TALK {
            return;
        }
        let talk = &mut self.talk;
        talk.worried
            .retain(|(t, _)| (0.0..STILL_WORRIED).contains(&(time - t)));
        let new = |w: &&Worry| talk.worried.iter().all(|(_, had)| had != *w);
        if let Some(worry) = talk.ride.worries.iter().find(new).copied() {
            talk.happens(Moment::Worry(worry), time);
        }
        if time >= self.talk.next_smalltalk {
            self.talk.next_smalltalk = time + self.talk.pause;
            self.talk.happens(Moment::Smalltalk, time);
        }
    }

    /// Whether somebody stands at the driver, or has just said something to them.
    pub fn driver_is_spoken_to(&self) -> bool {
        let said = |i: &Inner| self.time - i.with_driver < TO_ANSWER;
        let there = self.talk.visit.as_ref().is_some_and(Visit::is_there);
        self.talk.on && (there || self.talk.inner.values().any(said))
    }

    /// The driver says `text` to everybody aboard; false when nobody can hear it.
    pub fn driver_says(&mut self, text: &str) -> bool {
        let text = one_line(text, LONGEST_ANNOUNCEMENT);
        if !self.talk.on || text.is_empty() || self.talk.inner.is_empty() {
            return false;
        }
        for inner in self.talk.inner.values_mut() {
            remember(inner, self.talk.memory, By::Driver, &text);
        }
        if let Some(visit) = self.talk.visit.as_mut() {
            visit.driver_spoke(self.time);
        }
        self.talk.happens(Moment::Announcement(text), self.time);
        true
    }

    /// Whether the driver has said something that nobody took up yet, or somebody stands there
    /// to say something.
    pub fn driver_waits(&self) -> bool {
        let to_all = |(_, m): &(f64, Moment)| matches!(m, Moment::Announcement(_));
        let ready = self.talk.visit.as_ref().is_some_and(Visit::is_ready);
        self.talk.on && (ready || self.talk.moments.iter().any(to_all))
    }

    /// The most important moment that somebody may comment on now, with those who do.
    pub fn take_scene(&mut self) -> Option<Scene> {
        if !self.talk.on {
            return None;
        }
        let (moments, visited) = (&self.talk.moments, self.talk.visit.is_some());
        let most = (0..moments.len())
            .filter(|&k| !(visited && moments[k].1.is_said_in_person()))
            .max_by_key(|&k| moments[k].1.weight());
        let spoken_to =
            most.is_some_and(|k| matches!(self.talk.moments[k].1, Moment::Announcement(_)));
        let ready = self
            .talk
            .visit
            .as_mut()
            .filter(|v| v.is_ready() && !spoken_to);
        let moment = match ready {
            Some(visit) => {
                visit.told(self.time);
                visit.moment.clone()
            }
            None => self.talk.moments.remove(most?).1,
        };
        let speakers = self.choose_speakers(&moment)?;
        if let Moment::Worry(worry) = moment {
            self.talk.worried.push((self.time, worry));
        }
        if moment.is_private() {
            self.talk.moments.retain(|(_, m)| !m.is_private());
            self.talk.talked = self.time;
        }
        self.talk.had.push((self.time, moment.clone()));
        let who = speakers[0].id;
        if moment.is_said_in_person() && self.talk.free_to_go.contains(&who) {
            self.talk.visit = Some(Visit::new(who, moment, self.time));
            self.talk.free_to_go.clear();
            return None;
        }
        Some(Scene {
            moment,
            speakers,
            riders: self.people.iter().filter(|p| self.aboard(p)).count(),
            ride: self.talk.ride.clone(),
        })
    }

    fn aboard(&self, p: &Person) -> bool {
        let place = self.whereabouts(p, self.talk.bus);
        place.is_some_and(|w| !w.outside())
    }

    fn choose_speakers(&self, moment: &Moment) -> Option<Vec<Speaker>> {
        let missed = self.talk.missed.as_ref().map(|(_, stop)| &**stop);
        let eager = |p: &Person| -> Option<(f32, Speaker)> {
            let place = self.whereabouts(p, self.talk.bus)?;
            let inner = self.talk.inner.get(&p.id)?;
            let c = Character::of(p.id);
            let outside = place.outside();
            let trip = self.trip(p, &self.talk.ride, missed);
            let visit = self.talk.visit.as_ref().filter(|v| v.who == p.id);
            let asked = visit.and_then(|v| v.asked.clone());
            let to_all = matches!(moment, Moment::Announcement(_));
            if visit.is_some_and(|v| !to_all && v.moment != *moment) {
                return None;
            }
            let goes = self.talk.free_to_go.contains(&p.id);
            let again = self.time - inner.with_driver < SOMEBODY_ELSE;
            let in_person = match goes {
                true if again => 1.0,
                true => 3.0,
                false => 0.0,
            };
            let heat = match moment {
                _ if visit.is_some_and(Visit::is_there) => 20.0,
                Moment::Announcement(_) if self.time - inner.with_driver < CONVERSATION => 9.0,
                Moment::Announcement(_) if outside => c.warmth - 1.0,
                Moment::Announcement(_) | Moment::Smalltalk => c.warmth,
                Moment::Worry(_) => 1.0 - c.nerve,
                Moment::MissedStop(_) if trip.missed => 1.0 - c.patience,
                Moment::MissedStop(_) => return None,
                Moment::DoorsShut => match place {
                    Whereabouts::Leaving | Whereabouts::Entering => 1.0 - c.patience,
                    _ => return None,
                },
                _ if outside => return None,
                Moment::Question if goes => c.warmth + in_person,
                Moment::Question => return None,
                Moment::Jolt => 1.0 - c.nerve,
                Moment::Late(_) | Moment::HeldUp(_) | Moment::Trouble(_) => {
                    1.0 - c.patience + in_person
                }
                Moment::LoudPassenger => c.nerve + in_person,
            };
            let at_once = visit.is_some() || moment.weight() >= Moment::DoorsShut.weight();
            let ready = at_once || self.time - inner.spoke > SILENT;
            ready.then(|| (c.talkative + heat, speaker(p, inner, (place, trip), asked)))
        };
        let mut ready: Vec<(f32, DVec3, Speaker)> = (self.people.iter())
            .filter_map(|p| eager(p).map(|(e, s)| (e, p.position, s)))
            .collect();
        ready.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.id.cmp(&b.2.id)));
        if !moment.is_private() {
            return Some(vec![ready.into_iter().next()?.2]);
        }
        let outside = |s: &Speaker| s.place.outside();
        ready.iter().enumerate().find_map(|(k, (_, at, a))| {
            let beside = |b: &&(f32, DVec3, Speaker)| {
                b.1.distance(*at) < BESIDE && outside(&b.2) == outside(a)
            };
            let b = ready[k + 1..].iter().find(beside)?;
            Some(vec![a.clone(), b.2.clone()])
        })
    }

    /// Rider `id` says `text`, if they are still there to say it. `mood` is how it changes
    /// theirs, a little at most.
    pub fn speak(&mut self, id: u32, text: &str, mood: f32, heard_by: Option<u32>) -> bool {
        let text = one_line(text, LONGEST);
        let who = self.people.iter().find(|p| p.id == id);
        let Some(who) = who.filter(|p| self.whereabouts(p, self.talk.bus).is_some()) else {
            return false;
        };
        let (age, female) = (who.age, who.ty.manner().female);
        if !self.talk.on || text.is_empty() {
            return false;
        }
        let (time, memory) = (self.time, self.talk.memory);
        let Some(inner) = self.talk.inner.get_mut(&id) else {
            return false;
        };
        let change = if mood.is_finite() { mood } else { 0.0 };
        inner.mood = (inner.mood + change.clamp(-MOST_MOOD, MOST_MOOD)).clamp(-1.0, 1.0);
        inner.spoke = time;
        if heard_by.is_none() {
            inner.with_driver = time;
        }
        remember(inner, memory, By::Myself, &text);
        let visit = self.talk.visit.as_mut().filter(|v| v.who == id);
        if let (Some(visit), None) = (visit, heard_by) {
            visit.spoke(&text, time);
        }
        if heard_by.is_some() {
            self.talk.talked = time;
            self.talk.next_smalltalk = self.talk.next_smalltalk.max(time + self.talk.pause);
        }
        if let Some(other) = heard_by.and_then(|o| self.talk.inner.get_mut(&o)) {
            remember(other, memory, By::Neighbour, &text);
        }
        self.talk.lines.push_back(Line {
            who: id,
            text,
            to_driver: heard_by.is_none(),
            age,
            female,
        });
        self.talk.lines.truncate(6);
        true
    }
}

fn speaker(
    p: &Person,
    inner: &Inner,
    (place, trip): (Whereabouts, Trip),
    asked: Option<String>,
) -> Speaker {
    Speaker {
        id: p.id,
        character: Character::of(p.id),
        mood: inner.mood,
        age: p.age,
        female: p.ty.manner().female,
        place,
        trip,
        asked,
        memory: inner.memory.iter().cloned().collect(),
    }
}

fn remember(inner: &mut Inner, most: usize, by: By, text: &str) {
    let text = text.to_string();
    inner.memory.push_back(Said { by, text });
    while inner.memory.len() > most {
        inner.memory.pop_front();
    }
}
