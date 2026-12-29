//! What a day brings besides the trips: about one shift in three has an incident, and nearly
//! always two ways to deal with it.

use super::day::month;
use super::{Campaign, Note, Rule, ShiftKind};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

const ONE_IN: i64 = 34;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Incident {
    pub note: Note,
    /// Keys of the answers; a map's own event has them in words.
    pub answers: Vec<Answer>,
    pub chosen: Option<usize>,
    /// What came of it.
    pub reply: Option<Note>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Answer {
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// An event a map's author wrote.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct PackEvent {
    pub who: String,
    pub text: String,
    /// Only on this line; on any when empty.
    pub line: String,
    pub answers: Vec<PackAnswer>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct PackAnswer {
    pub text: String,
    pub reply: String,
    pub money: i64,
    pub reputation: i32,
    pub trust: i32,
}

impl Incident {
    fn new(who: &str, id: &str, answers: &[&str]) -> Incident {
        Incident {
            note: Note::new(who, &format!("event.{id}")),
            answers: answers
                .iter()
                .map(|a| Answer {
                    id: format!("event.{id}.{a}"),
                    text: String::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    pub fn open(&self) -> bool {
        self.chosen.is_none()
    }
}

/// What an answer does.
#[derive(Default)]
struct Effect {
    money: i64,
    reputation: i32,
    trust: i32,
    rules: Vec<Rule>,
    /// A second outcome of the same answer, told in other words.
    turned: bool,
}

impl Campaign {
    /// This morning: does the day bring something?
    pub(crate) fn prepare_day(&mut self) {
        // (one a day: another shift or another map draws no second one)
        if self.answered == self.date {
            return;
        }
        let Some(shift) = self
            .today()
            .filter(|d| !d.done && d.incident.is_none())
            .and_then(|d| d.shift.clone())
        else {
            return;
        };
        let mut d = self.dice("incident");
        let line = shift.line.clone();
        let stop = d.pick(&shift.stops).cloned().unwrap_or(shift.from.clone());
        let winter = matches!(month(&self.date), 11 | 12 | 1 | 2);
        let mut incident = if self.chapter >= 6 && !self.flags.contains("dark_night") {
            Incident::new("dispatcher", "dark_night", &["drive", "delegate"])
        } else if (3..=5).contains(&self.chapter)
            && self.stats.shifts >= 14
            && !self.flags.contains("trainee")
        {
            let mut i = Incident::new("dispatcher", "trainee", &["accept", "refuse"]);
            i.note = i.note.with("name", &self.cast.trainee);
            i
        } else if !d.chance(ONE_IN) || self.stats.shifts == 0 {
            return;
        } else {
            let own: Vec<PackEvent> = self
                .pack
                .events
                .iter()
                .filter(|e| e.line.is_empty() || e.line.eq_ignore_ascii_case(&line))
                .cloned()
                .collect();
            if let Some(e) = d.pick(&own).filter(|_| d.clone().chance(50)) {
                Incident {
                    note: Note {
                        who: e.who.clone(),
                        text: e.text.clone(),
                        ..Default::default()
                    },
                    answers: e
                        .answers
                        .iter()
                        .map(|a| Answer {
                            id: String::new(),
                            text: a.text.clone(),
                        })
                        .collect(),
                    ..Default::default()
                }
            } else {
                let mut kinds = vec!["connection", "door", "accident", "inspector"];
                if shift.more > 0 {
                    kinds.push("colleague");
                }
                if matches!(shift.kind, ShiftKind::Late | ShiftKind::Night) {
                    kinds.push("match");
                }
                let first_snow = format!("snow {}", &self.date[..4]);
                if winter && !self.flags.contains(&first_snow) {
                    kinds.push("snow");
                }
                let kind = *d.pick(&kinds).unwrap_or(&"connection");
                if kind == "snow" {
                    self.flags.insert(first_snow);
                }
                match kind {
                    "connection" => Incident::new("dispatcher", kind, &["wait", "leave"]),
                    "door" => Incident::new("workshop", kind, &["take", "change"]),
                    "accident" => Incident::new("dispatcher", kind, &["calm", "hurry"]),
                    "colleague" => Incident::new("dispatcher", kind, &["accept", "refuse"]),
                    "match" => Incident::new("dispatcher", kind, &["alone", "help"]),
                    "snow" => Incident::new("dispatcher", kind, &["leave", "wait"]),
                    _ => Incident::new("dispatcher", kind, &["ready"]),
                }
            }
        };
        incident.note = incident.note.with("line", &line).with("stop", &stop);
        self.stats.incidents += 1;
        if let Some(day) = self.today_mut() {
            day.incident = Some(incident);
        }
    }

    /// Something found in the bus at the end of a shift.
    pub(crate) fn evening(&self) -> Option<Incident> {
        let a = self.active.as_ref()?;
        let already = self.today().is_some_and(|d| d.incident.is_some());
        let mut d = self.dice("evening");
        if already || self.stats.shifts == 0 || !d.chance(14) {
            return None;
        }
        let mut i = Incident::new("tutor", "lost", &["return", "leave"]);
        let stop = d.pick(&a.shift.stops).cloned().unwrap_or_default();
        i.note = i.note.with("line", &a.shift.line).with("stop", stop);
        Some(i)
    }

    /// Answer the incident that is waiting: this morning's, or this evening's.
    pub fn answer(&mut self, choice: usize) -> Result<Note> {
        let evening = self
            .active
            .as_ref()
            .and_then(|a| a.evening.as_ref())
            .is_some_and(Incident::open);
        let waiting = if evening {
            self.active.as_ref().and_then(|a| a.evening.clone())
        } else {
            self.today()
                .and_then(|d| d.incident.clone())
                .filter(Incident::open)
        };
        let Some(mut incident) = waiting else {
            bail!("There is nothing to answer");
        };
        let Some(answer) = incident.answers.get(choice).cloned() else {
            bail!("There is nothing to answer");
        };
        let (effect, mut reply) = if answer.id.is_empty() {
            let a = self
                .pack
                .events
                .iter()
                .find(|e| e.text == incident.note.text)
                .and_then(|e| e.answers.get(choice))
                .cloned()
                .unwrap_or_default();
            let reply = Note {
                who: incident.note.who.clone(),
                text: a.reply,
                ..Default::default()
            };
            let effect = Effect {
                money: a.money,
                reputation: a.reputation,
                trust: a.trust,
                ..Default::default()
            };
            (effect, reply)
        } else {
            let e = self.effect(&answer.id);
            let turned = if e.turned { ".turned" } else { "" };
            let reply = Note {
                kind: format!("{}{turned}.reply", answer.id),
                ..incident.note.clone()
            };
            (e, reply)
        };
        let shift = self
            .active
            .as_ref()
            .map(|a| a.shift.clone())
            .or_else(|| self.today().and_then(|d| d.shift.clone()))
            .unwrap_or_default();
        if effect.money != 0 {
            let by = self.player.id.clone();
            self.book("incident", &by, effect.money, &shift.line);
            reply = reply.with("money", effect.money);
        }
        if effect.reputation != 0 {
            let r = self.add_reputation(&shift.map, &shift.line, effect.reputation);
            reply = reply.with("reputation", r);
        }
        self.add_trust(effect.trust);
        incident.chosen = Some(choice);
        incident.reply = Some(reply.clone());
        if evening {
            if let Some(a) = self.active.as_mut() {
                a.evening = Some(incident);
            }
        } else {
            self.answered = self.date.clone();
            for once in ["trainee", "dark_night"] {
                if incident.note.kind == format!("event.{once}") {
                    self.flags.insert(once.into());
                }
            }
            let Some(day) = self.today_mut() else {
                return Ok(reply);
            };
            if effect.rules.contains(&Rule::Longer)
                && let Some(s) = day.shift.as_mut().filter(|s| s.more > 0)
            {
                s.trips += 1;
                s.more -= 1;
            }
            day.rules.extend(effect.rules);
            day.incident = Some(incident);
        }
        Ok(reply)
    }

    fn effect(&mut self, answer: &str) -> Effect {
        let mut d = self.dice(answer);
        let e = Effect::default();
        match answer {
            "event.connection.wait" => Effect {
                reputation: 2,
                trust: 2,
                rules: vec![Rule::LateIsFine],
                ..e
            },
            "event.connection.leave" => Effect {
                reputation: -1,
                rules: vec![Rule::PunctualTwice],
                ..e
            },
            "event.colleague.accept" => Effect {
                trust: 6,
                rules: vec![Rule::Longer],
                ..e
            },
            "event.colleague.refuse" => Effect { trust: -4, ..e },
            "event.door.take" => {
                let stuck = d.chance(45);
                Effect {
                    money: if stuck { 0 } else { 15 },
                    reputation: if stuck { -3 } else { 0 },
                    turned: stuck,
                    ..e
                }
            }
            "event.door.change" => Effect {
                money: -10,
                trust: 1,
                ..e
            },
            "event.accident.calm" => Effect {
                money: -10,
                reputation: 2,
                rules: vec![Rule::LateIsFine],
                ..e
            },
            "event.accident.hurry" => Effect {
                money: 20,
                rules: vec![Rule::SmoothTwice],
                ..e
            },
            "event.match.alone" => Effect {
                money: 40,
                rules: vec![Rule::SmoothTwice],
                ..e
            },
            "event.match.help" => Effect { trust: -2, ..e },
            "event.snow.leave" => Effect {
                reputation: 3,
                rules: vec![Rule::SafeTwice],
                ..e
            },
            "event.snow.wait" => Effect { money: -30, ..e },
            "event.inspector.ready" => Effect {
                rules: vec![Rule::Inspected],
                ..e
            },
            "event.lost.return" => Effect {
                money: -8,
                reputation: 3,
                trust: 1,
                ..e
            },
            "event.lost.leave" => {
                let told = d.chance(50);
                Effect {
                    reputation: if told { -4 } else { 0 },
                    turned: told,
                    ..e
                }
            }
            "event.trainee.accept" => {
                self.flags.insert("teaching".into());
                Effect { trust: 5, ..e }
            }
            "event.dark_night.drive" => Effect {
                money: 400,
                reputation: 5,
                rules: vec![Rule::SafeTwice, Rule::Inspected],
                ..e
            },
            "event.dark_night.delegate" => {
                if let Some(f) = self.firm.as_mut() {
                    for s in &mut f.staff {
                        s.morale = (s.morale - 12.0).max(0.0);
                    }
                }
                e
            }
            _ => e,
        }
    }
}
