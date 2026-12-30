//! The people of a career, and what a map's author can add to them (`openomsi-career.json`
//! beside the map's `global.cfg`).

use super::day::Dice;
use super::{Campaign, Note, PackEvent, line_key};
use serde::{Deserialize, Serialize};

const NAMES: &[&str] = &[
    "Alex",
    "Andrea",
    "Camille",
    "Charlie",
    "Dana",
    "Dominique",
    "Eli",
    "Jo",
    "Kim",
    "Luca",
    "Maxime",
    "Mika",
    "Nico",
    "Noa",
    "Robin",
    "Sam",
    "Sasha",
    "Toni",
    "Vanja",
    "Yuri",
];
const SURNAMES: &[&str] = &[
    "Andersen",
    "Berger",
    "Bianchi",
    "Costa",
    "Dubois",
    "Fischer",
    "Garcia",
    "Horvat",
    "Ivanov",
    "Jansen",
    "Keller",
    "Kowalska",
    "Lambert",
    "Lindqvist",
    "Marek",
    "Moreau",
    "Nagy",
    "Novak",
    "Okafor",
    "Petrov",
    "Rossi",
    "Santos",
    "Schmidt",
    "Silva",
    "Tanaka",
    "Weber",
    "Yilmaz",
    "Zeman",
];

pub fn full_name(d: &mut Dice) -> String {
    let first = NAMES[d.below(NAMES.len())];
    format!("{first} {}", SURNAMES[d.below(SURNAMES.len())])
}

/// Who the player meets: names only, their words are the launcher's.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Cast {
    pub tutor: String,
    pub dispatcher: String,
    pub trainee: String,
    pub rival: String,
}

impl Cast {
    pub fn draw(seed: u64, pack: &Pack) -> Cast {
        let mut d = Dice::new(seed, "", "cast");
        let mut taken: Vec<String> = Vec::new();
        let mut one = |own: &str| {
            if !own.trim().is_empty() {
                return short(own);
            }
            loop {
                let n = full_name(&mut d);
                if !taken.contains(&n) {
                    taken.push(n.clone());
                    return n;
                }
            }
        };
        Cast {
            tutor: one(&pack.people.tutor),
            dispatcher: one(&pack.people.dispatcher),
            trainee: one(&pack.people.trainee),
            rival: one(&pack.people.rival),
        }
    }
}

/// What a map brings to the careers made on it.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Pack {
    pub people: Cast,
    pub regulars: Vec<String>,
    pub events: Vec<PackEvent>,
}

fn short(s: &str) -> String {
    cut(s, 60)
}

fn cut(s: &str, max: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

impl Pack {
    /// A file made by anyone: what is too long or too generous is brought back into bounds.
    pub fn parse(text: &str) -> anyhow::Result<Pack> {
        let mut p: Pack = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        p.regulars.truncate(60);
        for r in &mut p.regulars {
            *r = short(r);
        }
        p.regulars.retain(|r| !r.is_empty());
        p.events.truncate(60);
        for e in &mut p.events {
            e.text = cut(&e.text, 400);
            e.who = short(&e.who);
            e.answers.truncate(3);
            for a in &mut e.answers {
                a.text = cut(&a.text, 120);
                a.reply = cut(&a.reply, 400);
                a.money = a.money.clamp(-300, 300);
                a.reputation = a.reputation.clamp(-10, 10);
                a.trust = a.trust.clamp(-10, 10);
            }
            e.answers.retain(|a| !a.text.is_empty());
        }
        p.events
            .retain(|e| !e.text.is_empty() && !e.answers.is_empty());
        Ok(p)
    }
}

/// A passenger the player comes to know on a line.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Regular {
    pub name: String,
    pub stop: String,
    /// Which of the launcher's stories they have, each told by one person of the career; from
    /// [`REGULAR_KINDS`] on they only greet.
    pub kind: u8,
    pub friend: u32,
}

pub const REGULAR_KINDS: usize = 6;
const STORIES: [u32; 4] = [1, 3, 6, 10];

impl Campaign {
    /// A good trip on a line: one of its regulars was aboard, and may have something to say.
    pub(crate) fn meet_regular(&mut self, map: &str, line: &str, stops: &[String], n: usize) {
        let key = line_key(map, line);
        let mut d = self.dice(&format!("regular {key} {n}"));
        if !self.regulars.contains_key(&key) {
            let mut born = Dice::new(self.seed, "", &key);
            let count = born.between(4, 6) as usize;
            let told = self.regulars.values().flatten();
            let told = told.filter(|r| usize::from(r.kind) < REGULAR_KINDS).count();
            let people = (0..count)
                .map(|k| Regular {
                    name: born
                        .pick(&self.pack.regulars)
                        .filter(|_| k % 2 == 0)
                        .cloned()
                        .unwrap_or_else(|| full_name(&mut born)),
                    stop: born.pick(stops).cloned().unwrap_or_default(),
                    kind: if k < 2 {
                        (told + k).min(REGULAR_KINDS)
                    } else {
                        REGULAR_KINDS
                    } as u8,
                    friend: 0,
                })
                .collect();
            self.regulars.insert(key.clone(), people);
        }
        let Some(people) = self.regulars.get_mut(&key).filter(|p| !p.is_empty()) else {
            return;
        };
        let k = d.below(people.len());
        let r = &mut people[k];
        r.friend += 1;
        if usize::from(r.kind) >= REGULAR_KINDS {
            return;
        }
        let Some(tale) = STORIES.iter().position(|s| *s == r.friend) else {
            return;
        };
        let note = Note::new("regular", &format!("regular.{}.{tale}", r.kind))
            .with("name", &r.name)
            .with("stop", &r.stop)
            .with("line", line);
        self.say(note);
    }
}
