//! Riders of the player's bus as characters (the setting "Smart passengers"): who they are, how
//! they feel, what they remember, and the moments at which one of them might say something. The
//! words come from outside (`PeopleSim::speak`); they are shown and remembered, and move the
//! speaker's mood a little. They never change what a passenger does, pays or is worth.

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
/// Two who talk to each other stand or sit this close (m).
const BESIDE: f64 = 2.5;
const HELD_UP: f64 = 90.0;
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
    /// Somebody aboard is loud, and the driver is told.
    LoudPassenger,
    /// The bus runs this many minutes late.
    Late(u32),
    /// The bus has stood in traffic for this many minutes.
    HeldUp(u32),
    Smalltalk,
}

impl Moment {
    fn weight(&self) -> u8 {
        match self {
            Moment::Announcement(_) => 5,
            Moment::LoudPassenger => 4,
            Moment::Jolt => 3,
            Moment::Trouble(_) => 2,
            Moment::Late(_) | Moment::HeldUp(_) => 1,
            Moment::Smalltalk => 0,
        }
    }

    fn is_like(&self, other: &Moment) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Two riders with each other, not one to the driver.
    pub fn is_private(&self) -> bool {
        *self == Moment::Smalltalk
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
    memory: VecDeque<String>,
    spoke: f64,
}

/// One rider as the one who writes their words gets to know them.
#[derive(Clone, Debug, PartialEq)]
pub struct Speaker {
    pub id: u32,
    pub character: Character,
    pub mood: f32,
    pub age: f32,
    pub seated: bool,
    pub memory: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub moment: Moment,
    /// One, or two who talk to each other.
    pub speakers: Vec<Speaker>,
    pub riders: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub who: u32,
    pub text: String,
    pub to_driver: bool,
}

#[derive(Clone, Debug)]
pub struct Talk {
    pub on: bool,
    /// So many lines does everybody remember.
    pub memory: usize,
    /// Seconds between two conversations nobody gave cause for.
    pub pause: f64,
    inner: HashMap<u32, Inner>,
    moments: Vec<(f64, Moment)>,
    had: Vec<(f64, Moment)>,
    next_smalltalk: f64,
    told_late: u32,
    stood_since: Option<f64>,
    cooled: f64,
    lines: VecDeque<Line>,
}

impl Default for Talk {
    fn default() -> Self {
        Talk {
            on: false,
            memory: 4,
            pause: 30.0,
            inner: HashMap::new(),
            moments: Vec::new(),
            had: Vec::new(),
            next_smalltalk: 0.0,
            told_late: 0,
            stood_since: None,
            cooled: 0.0,
            lines: VecDeque::new(),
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
        for (id, inner) in &mut self.inner {
            let shaken = 0.12 * (1.2 - Character::of(*id).nerve);
            inner.mood = (inner.mood - shaken).max(-1.0);
        }
        self.happens(Moment::Jolt, time);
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
            on, memory, pause, ..
        } = *self;
        *self = Talk {
            on,
            memory,
            pause,
            ..Talk::default()
        };
    }
}

impl PeopleSim {
    fn talks(&self, p: &Person) -> bool {
        let aboard = p.inside(BusId::Player) && !p.remote && p.puppet.is_none() && p.age >= 6.0;
        aboard
            && matches!(&p.state, State::Pax(x) if !x.is_inspector
                && x.fall.is_none()
                && matches!(x.task, Task::SittingInBus | Task::InBusToPlace | Task::InBusToExit))
    }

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
            self.meet_riders();
            self.notice(bus, time);
        }
    }

    fn meet_riders(&mut self) {
        let riders: Vec<u32> = (self.people.iter())
            .filter(|p| self.talks(p))
            .map(|p| p.id)
            .collect();
        let left = MOOD_LEFT.powf(1.0 / 60.0) as f32;
        self.talk.inner.retain(|id, _| riders.contains(id));
        for id in riders {
            let inner = self.talk.inner.entry(id).or_insert_with(|| Inner {
                mood: (Character::of(id).warmth - 0.5) * 0.4,
                memory: VecDeque::new(),
                spoke: f64::NEG_INFINITY,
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
        let late = (self.delay / 60.0).clamp(0.0, 600.0) as u32;
        if late < 2 {
            self.talk.told_late = 0;
        } else if late >= self.talk.told_late + 3 {
            self.talk.told_late = late;
            self.talk.happens(Moment::Late(late), time);
        }
        let in_traffic = bus.speed.abs() < 0.5 && self.served_stop.is_none();
        let since = *self.talk.stood_since.get_or_insert(time);
        if !in_traffic || time < since {
            self.talk.stood_since = None;
        } else if time - since > HELD_UP {
            self.talk
                .happens(Moment::HeldUp(((time - since) / 60.0).ceil() as u32), time);
        }
        if self.loud.open() {
            self.talk.happens(Moment::LoudPassenger, time);
        }
        if time >= self.talk.next_smalltalk && bus.speed.abs() > 1.0 {
            self.talk.next_smalltalk = time + self.talk.pause;
            self.talk.happens(Moment::Smalltalk, time);
        }
    }

    /// The driver says `text` to everybody aboard; false when nobody can hear it.
    pub fn driver_says(&mut self, text: &str) -> bool {
        let text = one_line(text, LONGEST_ANNOUNCEMENT);
        if !self.talk.on || text.is_empty() || self.talk.inner.is_empty() {
            return false;
        }
        for inner in self.talk.inner.values_mut() {
            remember(inner, self.talk.memory, format!("driver: {text}"));
        }
        self.talk.happens(Moment::Announcement(text), self.time);
        true
    }

    /// The most important moment that somebody may comment on now, with those who do.
    pub fn take_scene(&mut self) -> Option<Scene> {
        if !self.talk.on {
            return None;
        }
        let k = (0..self.talk.moments.len()).max_by_key(|&k| self.talk.moments[k].1.weight())?;
        let (_, moment) = self.talk.moments.remove(k);
        let speakers = self.choose_speakers(&moment)?;
        self.talk.had.push((self.time, moment.clone()));
        Some(Scene {
            moment,
            speakers,
            riders: self.talk.inner.len(),
        })
    }

    fn choose_speakers(&self, moment: &Moment) -> Option<Vec<Speaker>> {
        let eager = |p: &Person| -> Option<f32> {
            let inner = self.talk.inner.get(&p.id)?;
            let c = Character::of(p.id);
            let heat = match moment {
                Moment::Jolt => 1.0 - c.nerve,
                Moment::Late(_) | Moment::HeldUp(_) | Moment::Trouble(_) => 1.0 - c.patience,
                Moment::LoudPassenger => c.nerve,
                Moment::Announcement(_) | Moment::Smalltalk => c.warmth,
            };
            (self.talks(p) && self.time - inner.spoke > SILENT).then_some(c.talkative + heat)
        };
        let mut ready: Vec<(f32, &Person)> = (self.people.iter())
            .filter_map(|p| eager(p).map(|e| (e, p)))
            .collect();
        ready.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        if !moment.is_private() {
            return Some(vec![self.speaker(ready.first()?.1)]);
        }
        ready.iter().enumerate().find_map(|(k, (_, a))| {
            let beside = |b: &&(f32, &Person)| b.1.position.distance(a.position) < BESIDE;
            let b = ready[k + 1..].iter().find(beside)?.1;
            Some(vec![self.speaker(a), self.speaker(b)])
        })
    }

    fn speaker(&self, p: &Person) -> Speaker {
        let inner = self.talk.inner.get(&p.id);
        Speaker {
            id: p.id,
            character: Character::of(p.id),
            mood: inner.map_or(0.0, |i| i.mood),
            age: p.age,
            seated: matches!(&p.state, State::Pax(x) if x.task == Task::SittingInBus),
            memory: inner.map_or_else(Vec::new, |i| i.memory.iter().cloned().collect()),
        }
    }

    /// Rider `id` says `text`, if they are still there to say it. `mood` is how it changes
    /// theirs, a little at most.
    pub fn speak(&mut self, id: u32, text: &str, mood: f32, heard_by: Option<u32>) -> bool {
        let text = one_line(text, LONGEST);
        let here = self.people.iter().any(|p| p.id == id && self.talks(p));
        if !self.talk.on || text.is_empty() || !here {
            return false;
        }
        let (time, memory) = (self.time, self.talk.memory);
        let Some(inner) = self.talk.inner.get_mut(&id) else {
            return false;
        };
        let change = if mood.is_finite() { mood } else { 0.0 };
        inner.mood = (inner.mood + change.clamp(-MOST_MOOD, MOST_MOOD)).clamp(-1.0, 1.0);
        inner.spoke = time;
        remember(inner, memory, format!("me: {text}"));
        if let Some(other) = heard_by.and_then(|o| self.talk.inner.get_mut(&o)) {
            remember(other, memory, format!("neighbour: {text}"));
        }
        self.talk.lines.push_back(Line {
            who: id,
            text,
            to_driver: heard_by.is_none(),
        });
        self.talk.lines.truncate(6);
        true
    }
}

fn remember(inner: &mut Inner, most: usize, line: String) {
    inner.memory.push_back(line);
    while inner.memory.len() > most {
        inner.memory.pop_front();
    }
}
