use crate::Decent;
use crate::script::{self, Part, Topic};
use omsi_ai::config::{Config, Passengers};
use omsi_ai::engine::{Engine, Lane, Ticket};
use omsi_ai::provider::Request;
use omsi_ai::text::{quoted, spoken};
use omsi_sim::people::PeopleSim;
use omsi_sim::people::talk::{LONGEST, Moment, Scene};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Words that come later than this (s) no longer fit what happened.
const STALE: f64 = 20.0;
/// In a conversation the next one speaks after this long (s) at the soonest, and after so much
/// more for each letter of the words before.
const REPLY: f64 = 2.5;
const LETTER: f64 = 0.06;
/// The last lines aboard, which nobody says again by themself.
const SAID: usize = 8;
const MOOD_STEP: f32 = 0.15;
/// Small models stay with the facts only when they are not encouraged to be inventive.
const WARMEST: f32 = 0.5;
/// The same for a line that only has to be said.
const WARMEST_LINE: f32 = 0.3;
/// So many of their last exchanges with the driver does a passenger have in mind.
const EXCHANGES: usize = 2;
/// Exchanges kept of everybody aboard.
const KEPT: usize = 24;

const TO_DRIVER: u8 = 9;
const BY_THEMSELF: u8 = 5;
const SMALLTALK: u8 = 1;

fn speech() -> Arc<Value> {
    static SCHEMA: OnceLock<Arc<Value>> = OnceLock::new();
    let make = || {
        Arc::new(json!({
            "type": "object",
            "properties": {
                "speech": {"type": "string", "maxLength": 200},
                "mood": {"type": "string", "enum": ["worse", "same", "better"]},
            },
            "required": ["speech", "mood"],
            "additionalProperties": false,
        }))
    };
    SCHEMA.get_or_init(make).clone()
}

fn about() -> Arc<Value> {
    static SCHEMA: OnceLock<Arc<Value>> = OnceLock::new();
    let make = || {
        let ids: Vec<&str> = Topic::ALL.iter().map(|t| t.1).collect();
        Arc::new(json!({
            "type": "object",
            "properties": {"about": {"type": "string", "enum": ids}},
            "required": ["about"],
            "additionalProperties": false,
        }))
    };
    SCHEMA.get_or_init(make).clone()
}

/// What is being asked about a scene.
enum Step {
    /// What the driver's words are about.
    Sort(String),
    /// What they answer to these words.
    Answer(String),
    /// What two say to each other in turns, and when the first of the lines is due.
    Chat(VecDeque<String>, f64),
    /// Something a passenger says to the driver by themself.
    Remark,
}

struct Asked {
    scene: Scene,
    step: Step,
    since: f64,
    ticket: Ticket,
}

struct Reply {
    due: f64,
    who: u32,
    to: u32,
    text: String,
}

/// What a passenger answered to the driver's words.
struct Exchange {
    who: u32,
    words: String,
    answer: String,
}

/// What the riders need to ask a question.
struct Desk<'a> {
    engine: &'a Engine,
    config: &'a Config,
    language: &'a str,
    time: f64,
}

impl Desk<'_> {
    fn ask(&self, scene: Scene, step: Step, since: f64) -> Option<Asked> {
        let level = self.config.passengers.personality;
        let iso = self.language;
        let (part, schema_name, schema) = match &step {
            Step::Sort(words) => {
                let (system, heard) = (script::sorting(), script::to_sort(words));
                (
                    Part {
                        system,
                        heard,
                        free: false,
                    },
                    "topic",
                    about(),
                )
            }
            Step::Remark => {
                let line = script::remark(&scene);
                let part = script::first_word(&scene, &line, level, iso);
                (part, "speech", speech())
            }
            Step::Chat(lines, _) => {
                let part = script::first_word(&scene, lines.front()?, level, iso);
                (part, "speech", speech())
            }
            Step::Answer(_) => return None,
        };
        self.send(
            (scene, step),
            since,
            part,
            Vec::new(),
            (schema_name, schema),
        )
    }

    fn answer(
        &self,
        scene: Scene,
        (topic, words): (Topic, &str),
        since: f64,
        before: Vec<(String, String)>,
    ) -> Option<Asked> {
        let level = self.config.passengers.personality;
        let part = script::answer_to_driver(&scene, topic, words, level, self.language);
        let step = Step::Answer(words.to_string());
        self.send((scene, step), since, part, before, ("speech", speech()))
    }

    fn thanks(&self, scene: Scene, question: &str, words: &str) -> Option<Asked> {
        let level = self.config.passengers.personality;
        let part = script::thanks(&scene, question, words, level, self.language);
        let step = (scene, Step::Answer(words.to_string()));
        self.send(step, self.time, part, Vec::new(), ("speech", speech()))
    }

    fn send(
        &self,
        (scene, step): (Scene, Step),
        since: f64,
        part: Part,
        before: Vec<(String, String)>,
        (schema_name, schema): (&'static str, Arc<Value>),
    ) -> Option<Asked> {
        let chosen = &self.config.generation;
        let sorts = matches!(step, Step::Sort(_));
        let priority = match step {
            Step::Sort(_) | Step::Answer(_) => TO_DRIVER,
            Step::Remark => BY_THEMSELF,
            Step::Chat(..) => SMALLTALK,
        };
        let request = Request {
            system: part.system,
            before,
            user: part.heard,
            schema_name,
            schema,
            max_tokens: chosen.max_tokens,
            temperature: if sorts {
                0.0
            } else {
                let most = if part.free { WARMEST } else { WARMEST_LINE };
                chosen.temperature.min(most)
            },
            timeout: Duration::from_secs(chosen.timeout_s as u64),
        };
        let useful = Duration::from_secs_f64(STALE / 2.0);
        let asked = (self.engine).ask(Lane::Passengers, priority, useful, request);
        asked.ok().map(|ticket| Asked {
            scene,
            step,
            since,
            ticket,
        })
    }
}

#[derive(Default)]
pub struct Riders {
    asked: Vec<Asked>,
    replies: Vec<Reply>,
    said: VecDeque<String>,
    exchanges: VecDeque<Exchange>,
    next: f64,
    /// Which subject two neighbours have next.
    turn: Option<usize>,
}

impl Riders {
    pub fn set_up(&self, people: &mut PeopleSim, (on, aloud): (bool, bool), chosen: &Passengers) {
        people.talk.on = on;
        people.talk.chatter = aloud;
        people.talk.memory = chosen.memory as usize;
        people.talk.pause = chosen.interval_s as f64;
    }

    pub fn step(
        &mut self,
        engine: &Engine,
        config: &Config,
        people: &mut PeopleSim,
        language: &str,
        (time, decent): (f64, Decent),
    ) {
        let desk = Desk {
            engine,
            config,
            language,
            time,
        };
        self.take_answers(&desk, people, decent);
        let chosen = &config.passengers;
        let busy = time < self.next || self.asked.len() >= chosen.max_requests as usize;
        let to_driver = |a: &Asked| matches!(a.step, Step::Sort(_) | Step::Answer(_));
        let answering = self.asked.iter().any(to_driver);
        if answering || (busy && !people.driver_waits()) {
            return;
        }
        let Some(scene) = people.take_scene() else {
            return;
        };
        if let (Moment::Announcement(words), Some(question)) =
            (&scene.moment, &scene.speakers[0].asked)
        {
            let (words, question) = (words.clone(), question.clone());
            self.end_chat();
            self.asked.extend(desk.thanks(scene, &question, &words));
            return;
        }
        let step = match &scene.moment {
            Moment::Announcement(words) => {
                self.end_chat();
                Step::Sort(words.clone())
            }
            Moment::Smalltalk | Moment::Worry(_) => {
                let first = scene.speakers[0].id as usize;
                let turn = self.turn.get_or_insert(first);
                *turn += 1;
                Step::Chat(script::small_talk(&scene, *turn).into(), time)
            }
            _ => Step::Remark,
        };
        if let Some(asked) = desk.ask(scene, step, time) {
            self.next = time + (chosen.interval_s as f64 / 5.0).clamp(2.0, 30.0);
            self.asked.push(asked);
        }
    }

    fn take_answers(&mut self, desk: &Desk, people: &mut PeopleSim, decent: Decent) {
        let time = desk.time;
        let (mut answered, mut waiting) = (Vec::new(), Vec::new());
        for a in std::mem::take(&mut self.asked) {
            match a.ticket.poll() {
                Some(answer) => answered.push((a, answer)),
                None if time - a.since < 180.0 => waiting.push(a),
                None => {}
            }
        }
        self.asked = waiting;
        for (a, answer) in answered {
            let Some(answer) = answer.ok().filter(|_| time - a.since < STALE) else {
                continue;
            };
            let next = self.take(desk, people, decent, a, &answer);
            self.asked.extend(next);
        }
        let due: Vec<Reply> = (self.replies.extract_if(.., |r| time >= r.due)).collect();
        for r in due {
            if !people.speak(r.who, &r.text, 0.05, Some(r.to)) {
                self.end_chat();
            }
        }
    }

    /// Nobody goes on talking to somebody who has left, or while the driver speaks.
    fn end_chat(&mut self) {
        self.replies.clear();
        self.asked.retain(|a| !matches!(a.step, Step::Chat(..)));
    }

    fn take(
        &mut self,
        desk: &Desk,
        people: &mut PeopleSim,
        decent: Decent,
        asked: Asked,
        answer: &Value,
    ) -> Option<Asked> {
        let Asked {
            scene, step, since, ..
        } = asked;
        if let Step::Sort(words) = &step {
            let topic = Topic::named(answer["about"].as_str().unwrap_or_default());
            log::debug!("AI: the driver's words are about {topic:?}");
            let most = match topic.is_free() {
                true => EXCHANGES.min(desk.config.passengers.memory as usize),
                false => 0,
            };
            let before = self.exchanges_of(scene.speakers[0].id, most);
            return desk.answer(scene, (topic, words), since, before);
        }
        let asked_for = matches!(step, Step::Answer(_));
        let line = self.fit(&answer["speech"], decent, asked_for)?;
        let who = scene.speakers[0].id;
        let mood = match answer["mood"].as_str() {
            Some("worse") => -MOOD_STEP,
            Some("better") => MOOD_STEP,
            _ => 0.0,
        };
        match step {
            Step::Chat(mut lines, due) => {
                lines.pop_front();
                let due = due.max(desk.time);
                let next = due + REPLY + LETTER * line.chars().count() as f64;
                let (to, mut scene) = (scene.speakers.get(1)?.id, scene);
                let text = line;
                self.replies.push(Reply { due, who, to, text });
                scene.speakers.swap(0, 1);
                desk.ask(scene, Step::Chat(lines, next), desk.time)
            }
            Step::Answer(words) => {
                if people.speak(who, &line, mood, None) {
                    self.exchanges.push_back(Exchange {
                        who,
                        words,
                        answer: line,
                    });
                    let old = self.exchanges.len().saturating_sub(KEPT);
                    self.exchanges.drain(..old);
                }
                None
            }
            _ => {
                people.speak(who, &line, mood, None);
                None
            }
        }
    }

    /// What this passenger and the driver said to each other last, as turns of a conversation.
    fn exchanges_of(&self, who: u32, most: usize) -> Vec<(String, String)> {
        let theirs = self.exchanges.iter().rev().filter(|e| e.who == who);
        let mut turns: Vec<_> = (theirs.take(most))
            .map(|e| {
                let mine = json!({"speech": quoted(&e.answer, LONGEST), "mood": "same"});
                (quoted(&e.words, 200), mine.to_string())
            })
            .collect();
        turns.reverse();
        turns
    }

    /// The line as it may be shown, or nothing: no insult and, unless the driver asked for it,
    /// nothing that was just said.
    fn fit(&mut self, line: &Value, decent: Decent, asked_for: bool) -> Option<String> {
        let line = spoken(line.as_str()?, LONGEST)?;
        if decent(&line) != line {
            return None;
        }
        let bare = |t: &str| -> String {
            let letters = t.chars().filter(|c| c.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        if !asked_for && self.said.iter().any(|s| bare(s) == bare(&line)) {
            return None;
        }
        self.said.push_back(line.clone());
        if self.said.len() > SAID {
            self.said.pop_front();
        }
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_shown_once_and_only_when_it_is_fit() {
        let mut r = Riders::default();
        let decent: Decent = |t| t.replace("rude", "****");
        let fit = |r: &mut Riders, t: &str| r.fit(&json!(t), decent, false);
        assert_eq!(
            fit(&mut r, " *Good morning!* ").as_deref(),
            Some("Good morning!")
        );
        assert_eq!(fit(&mut r, "good morning"), None);
        assert!(r.fit(&json!("Good morning."), decent, true).is_some());
        assert_eq!(fit(&mut r, "You are rude."), None);
        assert_eq!(fit(&mut r, "Visit www.example.org now"), None);
        assert_eq!(fit(&mut r, "…"), None);
        assert_eq!(r.fit(&json!(5), decent, false), None);
        let long = fit(&mut r, &"Very long words. ".repeat(20)).unwrap();
        assert!(long.chars().count() <= LONGEST && long.ends_with('.'));
    }

    #[test]
    fn a_passenger_has_the_last_exchanges_with_the_driver_in_mind() {
        let mut r = Riders::default();
        for (who, words, answer) in [
            (1, "One", "First \"answer\""),
            (2, "One", "Somebody else"),
            (1, "Two", "Second"),
            (1, "Three", "Third"),
        ] {
            r.exchanges.push_back(Exchange {
                who,
                words: words.into(),
                answer: answer.into(),
            });
        }
        let turns = r.exchanges_of(1, 3);
        let words: Vec<&str> = turns.iter().map(|t| &*t.0).collect();
        assert_eq!(words, ["One", "Two", "Three"]);
        let mine: Value = serde_json::from_str(&turns[0].1).unwrap();
        assert_eq!(mine["speech"], "First answer");
        assert_eq!(r.exchanges_of(1, 2).len(), 2);
        assert!(r.exchanges_of(1, 0).is_empty() && r.exchanges_of(3, 2).is_empty());
    }
}
