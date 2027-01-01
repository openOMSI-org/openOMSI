//! The career: a trainee's first day, the lines they learn, the company they may found and the
//! network they may run. It lives in `career.json` and is moved only by the trips the game
//! marked and the choices made in the launcher.
//!
//! No sentence is written here: people and incidents are named by keys (`Note`) the launcher
//! puts into words, so that they follow its language.

mod board;
mod currency;
mod day;
mod events;
mod firm;
mod fleet;
mod members;
mod news;
mod owner;
mod people;
mod profile;
mod rates;
mod results;
mod roster;
mod shift;
mod standing;
mod store;
#[cfg(test)]
mod tests;

pub use board::{Duty, DutyState, is_free};
pub use currency::currencies;
pub use day::{after, number, text, weekday};
pub use events::{Answer, Incident, PackAnswer, PackEvent};
pub use firm::*;
pub use fleet::BusRecord;
pub use members::*;
pub use news::{Event, Message};
pub use people::{Cast, Pack, Regular};
pub use rates::*;
pub use results::{Results, Target};
pub use roster::{Day, LineFact, Shift, ShiftKind, Tour, TourTrip, WeekInput, cuts};
pub use shift::{Active, Driven, Entry, Goal, Marks, Report, Rule, Trip};
pub use standing::Weekly;
pub use store::{load_from, set_damaged_aside, update_in};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: u32 = 1;
const INBOX: usize = 80;
const REPORTS: usize = 120;
const NETWORK: usize = 8;

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

/// Someone who drives, by an id that stays when the name changes: every trip and every ledger
/// entry says whose it is, so that a company can later have more than one player.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// Something said to the player: who says it, which sentence, and what fills its holes.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Note {
    pub who: String,
    pub kind: String,
    pub vars: BTreeMap<String, String>,
    /// The sentence itself, for a map's own events.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Note {
    pub fn new(who: &str, kind: &str) -> Note {
        Note {
            who: who.into(),
            kind: kind.into(),
            ..Default::default()
        }
    }

    pub fn with(mut self, key: &str, value: impl ToString) -> Note {
        self.vars.insert(key.into(), value.to_string());
        self
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Mail {
    pub id: u64,
    pub date: String,
    pub note: Note,
    pub read: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Stats {
    pub shifts: u32,
    /// Shifts whose mark was first class.
    pub great_shifts: u32,
    pub trips: u32,
    pub good_trips: u32,
    pub great_trips: u32,
    pub metres: f64,
    pub earned: i64,
    pub refused: u32,
    pub incidents: u32,
    pub best_money: i64,
    /// The most money, buses and drivers the companies ever had.
    pub most_buses: u32,
    pub most_staff: u32,
    pub contracts_kept: u32,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Campaign {
    pub schema: u32,
    pub id: String,
    pub seed: u64,
    pub created: u64,
    pub difficulty: Difficulty,
    pub player: Person,
    /// The home map (`maps/X/global.cfg`).
    pub map: String,
    pub started_on: String,
    /// Today, in the career's calendar.
    pub date: String,
    /// How long a shift the player asks for, in minutes.
    pub minutes: u32,
    pub chapter: u8,
    pub money: i64,
    /// The dispatcher's trust, 0 to 100.
    pub trust: i32,
    /// Reputation by [`line_key`], 0 to 100.
    pub reputation: BTreeMap<String, i32>,
    pub own_line: String,
    pub favourite_bus: String,
    pub week: Vec<Day>,
    pub lines: Vec<LineFact>,
    pub swaps: u32,
    /// The last day whose incident was answered.
    pub answered: String,
    pub active: Option<Active>,
    pub inbox: Vec<Mail>,
    pub reports: Vec<Report>,
    pub ledger: Vec<Entry>,
    pub cast: Cast,
    pub pack: Pack,
    pub regulars: BTreeMap<String, Vec<Regular>>,
    pub flags: BTreeSet<String>,
    pub stats: Stats,
    pub firm: Option<Firm>,
    /// The ending reached; the career goes on after it.
    pub ending: String,
    pub mail_seq: u64,
    /// The career as it was this morning, to take a day back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub morning: Option<Box<Campaign>>,
}

pub struct NewCareer {
    pub id: String,
    pub seed: u64,
    pub now: u64,
    pub player: Person,
    pub map: String,
    pub date: String,
    pub difficulty: Difficulty,
    pub minutes: u32,
    /// Start as the owner of a first bus's worth of savings.
    pub owner: bool,
    pub pack: Pack,
}

pub fn line_key(map: &str, line: &str) -> String {
    format!("{}|{}", map_key(map), line.trim().to_lowercase())
}

pub fn map_key(map: &str) -> String {
    map.trim().replace('\\', "/").to_lowercase()
}

impl Campaign {
    pub fn start(n: NewCareer) -> Result<Campaign> {
        if n.map.trim().is_empty() {
            bail!("Choose a map for the career");
        }
        if number(&n.date).is_none() {
            bail!("The career needs a date");
        }
        let cast = Cast::draw(n.seed, &n.pack);
        let mut c = Campaign {
            schema: SCHEMA,
            id: n.id,
            seed: n.seed,
            created: n.now,
            difficulty: n.difficulty,
            player: n.player,
            map: n.map,
            started_on: n.date.clone(),
            date: n.date,
            minutes: n.minutes.clamp(15, 240),
            chapter: 1,
            trust: 50,
            cast,
            pack: n.pack,
            ..Default::default()
        };
        if n.owner {
            c.chapter = 3;
            c.money = OWNER_SAVINGS;
            c.trust = 60;
            c.flags.insert("licence".into());
            c.say(Note::new("tutor", "tutor.owner"));
        } else {
            c.say(Note::new("tutor", "tutor.welcome"));
            c.say(Note::new("dispatcher", "dispatcher.welcome"));
        }
        Ok(c)
    }

    pub fn say(&mut self, note: Note) {
        self.mail_seq += 1;
        self.inbox.insert(
            0,
            Mail {
                id: self.mail_seq,
                date: self.date.clone(),
                note,
                read: false,
            },
        );
        self.inbox.truncate(INBOX);
    }

    pub(crate) fn dice(&self, question: &str) -> Dice {
        Dice::new(self.seed, &self.date, question)
    }

    pub fn reputation_of(&self, map: &str, line: &str) -> i32 {
        self.reputation
            .get(&line_key(map, line))
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn add_reputation(&mut self, map: &str, line: &str, by: i32) -> i32 {
        let r = self.reputation.entry(line_key(map, line)).or_insert(0);
        let before = *r;
        *r = (*r + by).clamp(0, 100);
        *r - before
    }

    pub(crate) fn add_trust(&mut self, by: i32) {
        self.trust = (self.trust + by).clamp(0, 100);
    }

    /// Money in or out, written into the ledger under whoever made it.
    pub(crate) fn book(&mut self, kind: &str, by: &str, amount: i64, about: &str) -> Entry {
        let e = Entry {
            date: self.date.clone(),
            kind: kind.into(),
            amount,
            about: about.into(),
            by: by.into(),
            company: self
                .firm
                .as_ref()
                .map(|f| f.company.clone())
                .unwrap_or_default(),
        };
        if let Some(f) = self.firm.as_mut() {
            f.count(&e);
        }
        self.enter(e.clone());
        e
    }

    fn enter(&mut self, e: Entry) {
        self.money += e.amount;
        self.stats.earned += e.amount.max(0);
        self.stats.best_money = self.stats.best_money.max(self.money);
        self.ledger.insert(0, e);
        self.ledger.truncate(400);
    }

    pub fn read_mail(&mut self) {
        for m in &mut self.inbox {
            m.read = true;
        }
    }

    /// The lines of the home map a career can be made on.
    pub fn home_lines(&self) -> Vec<&LineFact> {
        let home = map_key(&self.map);
        self.lines
            .iter()
            .filter(|l| map_key(&l.map) == home)
            .collect()
    }

    fn well_known_lines(&self, at_least: i32) -> usize {
        self.reputation.values().filter(|r| **r >= at_least).count()
    }

    fn lines_to_know(&self) -> usize {
        self.home_lines().len().clamp(1, 3)
    }

    /// What the chapter asks for: each goal with how far it is and how much it takes.
    pub fn progress(&self) -> Vec<Step> {
        let step = |id: &str, have: i64, need: i64| Step {
            id: id.into(),
            have: have.clamp(0, need),
            need,
        };
        let firm = self.firm.as_ref();
        match self.chapter {
            1 => vec![step("good_trips", self.stats.good_trips.into(), 5)],
            2 => vec![step(
                "known_lines",
                self.well_known_lines(40) as i64,
                self.lines_to_know() as i64,
            )],
            3 if self.flags.contains("licence") => vec![step("found", 0, 1)],
            3 => vec![
                step("shifts", self.stats.shifts.into(), 20),
                step("great_shifts", self.stats.great_shifts.into(), 5),
            ],
            4 => vec![
                step("bus", firm.map_or(0, |f| f.buses.len()) as i64, 1),
                step("contract", firm.map_or(0, |f| f.contracts.len()) as i64, 1),
                step("kept", firm.map_or(0, |f| f.kept).into(), 1),
            ],
            5 => vec![
                step(
                    "contracts",
                    firm.map_or(0, |f| f.contracts.len()) as i64,
                    self.lines_to_know() as i64,
                ),
                step("buses", firm.map_or(0, |f| f.buses.len()) as i64, 8),
                step("profit", firm.is_some_and(|f| f.month_net() > 0).into(), 1),
            ],
            _ => {
                let (have, need) = self.network();
                vec![step("network", have, need)]
            }
        }
    }

    /// How many lines of the home map the company runs, of how many; a big map asks for
    /// [`NETWORK`] of them.
    fn network(&self) -> (i64, i64) {
        let home = self.home_lines();
        let run = self.firm.as_ref().map_or(0, |f| {
            home.iter()
                .filter(|l| f.contract_on(&l.map, &l.line).is_some())
                .count()
        });
        (run.min(NETWORK) as i64, home.len().clamp(1, NETWORK) as i64)
    }

    /// Move on to the next chapter when this one's goals are met; the chapter reached.
    pub(crate) fn advance(&mut self) -> Option<u8> {
        if !self.progress().iter().all(|s| s.have >= s.need) {
            return None;
        }
        match self.chapter {
            1 | 2 | 4 | 5 => {
                self.chapter += 1;
                let kind = format!("chapter.{}", self.chapter);
                self.say(Note::new("tutor", &kind));
                if self.chapter == 5 {
                    self.say(Note::new("tutor", "tutor.retires"));
                }
                Some(self.chapter)
            }
            3 if self.flags.insert("licence".into()) => {
                self.say(Note::new("tutor", "tutor.licence"));
                None
            }
            _ => None,
        }
    }

    /// The endings open to the player now.
    pub fn endings(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.chapter >= 6 {
            let (have, need) = self.network();
            if have >= need {
                out.push("network");
            }
            let heir = |d: &Driver| d.trainee && d.skill >= 80.0;
            if self.firm.as_ref().is_some_and(|f| f.staff.iter().any(heir)) {
                out.push("heir");
            }
        }
        if self.chapter >= 3
            && self.firm.is_none()
            && self.stats.shifts >= 60
            && self.well_known_lines(90) >= self.lines_to_know()
        {
            out.push("beloved");
        }
        out
    }

    pub fn finish(&mut self, ending: &str) -> Result<()> {
        if !self.endings().contains(&ending) {
            bail!("This ending is not open yet");
        }
        self.ending = ending.into();
        self.say(Note::new("tutor", &format!("ending.{ending}")));
        if ending == "heir" {
            self.firm = None;
            self.chapter = 3;
            self.active = None;
        }
        self.morning = None;
        Ok(())
    }

    /// Take the last day back; the career that asks the most does not allow it.
    pub fn take_back(&mut self) -> Result<()> {
        if self.difficulty == Difficulty::Hard {
            bail!("This career does not take a day back");
        }
        match self.morning.take() {
            Some(m) => *self = *m,
            None => bail!("There is no day to take back"),
        }
        Ok(())
    }

    /// Go and work on another map: what was learnt stays with its lines.
    pub fn move_to(&mut self, map: &str, pack: Pack) -> Result<()> {
        if self.active.is_some() {
            bail!("End the shift you are driving first");
        }
        if map.trim().is_empty() {
            bail!("Choose a map for the career");
        }
        self.map = map.into();
        self.pack = pack;
        self.own_line.clear();
        self.week.clear();
        self.morning = None;
        Ok(())
    }

    /// Everything the launcher shows that is worked out rather than kept.
    pub fn view(&self) -> View<'_> {
        View {
            career: self,
            progress: self.progress(),
            endings: self.endings(),
            can_found: self.can_found(),
            can_take_back: self.difficulty != Difficulty::Hard
                && self.morning.is_some()
                && self.active.is_none(),
            needs_week: self.needs_week(),
            good: self.difficulty.good(),
            great: self.difficulty.great(),
            prices: Prices::of(self.firm.as_ref()),
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Step {
    pub id: String,
    pub have: i64,
    pub need: i64,
}

#[derive(Serialize, Debug)]
pub struct View<'a> {
    pub career: &'a Campaign,
    pub progress: Vec<Step>,
    pub endings: Vec<&'static str>,
    pub can_found: bool,
    pub can_take_back: bool,
    pub needs_week: bool,
    pub good: f64,
    pub great: f64,
    pub prices: Prices,
}

use day::Dice;
