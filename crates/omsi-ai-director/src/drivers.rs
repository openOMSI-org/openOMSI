use glam::DVec3;
use omsi_ai::config::{Config, Level};
use omsi_ai::engine::{Engine, Lane, Ticket};
use omsi_ai::provider::Request;
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::ai_traffic::advice::{Maneuver, Sight, Verdict, Who};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fmt::Write;
use std::mem::take;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Cars farther than this from the player's bus (m) drive as they always do.
const REACH: f64 = 150.0;
/// An answer older than this (s) is about another situation.
const STALE: f64 = 8.0;
const REMEMBERED: usize = 256;
const REMEMBERED_FOR: f64 = 180.0;

const SYSTEM: &str = "You are the mind of one driver in a city traffic simulation. \
You get what the driver sees as plain measurements. Choose the one maneuver a calm, \
law-abiding and attentive driver would choose next. \
keep_on: nothing needs to change. speed_up: the way is clear and you are too slow. \
slow_down: be careful, something develops ahead. brake: something ahead is slow or stops. \
wait: you stand or roll and let others go first. give_way: let a bus leave its stop or let \
somebody merge. change_left, change_right: move to that lane, only if it is open and useful. \
The simulation checks your choice and keeps the distance, the lights and the right of way itself. \
Answer only with the JSON object that was asked for.";

const MANEUVERS: [(&str, Maneuver); 8] = [
    ("keep_on", Maneuver::KeepOn),
    ("speed_up", Maneuver::SpeedUp),
    ("slow_down", Maneuver::SlowDown),
    ("brake", Maneuver::Brake),
    ("wait", Maneuver::Wait),
    ("give_way", Maneuver::GiveWay),
    ("change_left", Maneuver::ChangeLeft),
    ("change_right", Maneuver::ChangeRight),
];

fn schema() -> Arc<Value> {
    static SCHEMA: OnceLock<Arc<Value>> = OnceLock::new();
    let make = || {
        Arc::new(json!({
            "type": "object",
            "properties": {
                "maneuver": {"type": "string", "enum": MANEUVERS.map(|(name, _)| name)},
            },
            "required": ["maneuver"],
            "additionalProperties": false,
        }))
    };
    SCHEMA.get_or_init(make).clone()
}

fn read(answer: &Value) -> Option<Maneuver> {
    let name = answer["maneuver"].as_str()?;
    MANEUVERS.iter().find(|(n, _)| *n == name).map(|m| m.1)
}

struct Asked {
    cars: Vec<u64>,
    situation: String,
    at: f64,
    ticket: Ticket,
}

#[derive(Default)]
pub struct Drivers {
    asked: Vec<Asked>,
    last: HashMap<u64, f64>,
    known: HashMap<String, (Maneuver, f64)>,
}

impl Drivers {
    pub fn step(
        &mut self,
        engine: &Engine,
        config: &Config,
        traffic: &mut TrafficSim,
        player: Option<DVec3>,
        time: f64,
    ) {
        self.take_answers(traffic, time);
        let Some(player) = player.filter(|_| !traffic.mirror) else {
            return;
        };
        let every = config.vehicles.interval_s as f64;
        self.last.retain(|_, t| time - *t < every);
        let most = config.vehicles.cars as usize;
        let (wet, night) = (traffic.wet, traffic.night);
        for sight in traffic.sights(player, REACH, most) {
            if self.last.contains_key(&sight.id)
                || self.asked.iter().any(|a| a.cars.contains(&sight.id))
            {
                continue;
            }
            let situation = describe(&sight, config.vehicles.detail, wet, night);
            if let Some((known, _)) =
                (self.known.get(&situation)).filter(|(_, t)| time - t < REMEMBERED_FOR)
            {
                let known = *known;
                self.last.insert(sight.id, time);
                tell(traffic, sight.id, known);
                continue;
            }
            if let Some(same) = self.asked.iter_mut().find(|a| a.situation == situation) {
                same.cars.push(sight.id);
                self.last.insert(sight.id, time);
                continue;
            }
            let request = Request {
                system: SYSTEM.into(),
                before: Vec::new(),
                user: situation.clone(),
                schema_name: "decision",
                schema: schema(),
                max_tokens: config.generation.max_tokens,
                temperature: config.generation.temperature.min(0.4),
                timeout: Duration::from_secs(config.generation.timeout_s as u64),
            };
            let priority = (sight.interest * 20.0).clamp(0.0, 250.0) as u8;
            let useful = Duration::from_secs_f64(STALE / 2.0);
            let Ok(ticket) = engine.ask(Lane::Vehicles, priority, useful, request) else {
                break;
            };
            self.last.insert(sight.id, time);
            self.asked.push(Asked {
                cars: vec![sight.id],
                situation,
                at: time,
                ticket,
            });
        }
    }

    fn take_answers(&mut self, traffic: &mut TrafficSim, time: f64) {
        let mut answers = Vec::new();
        self.asked.retain_mut(|a| match a.ticket.poll() {
            Some(answer) => {
                let (cars, situation) = (&mut a.cars, &mut a.situation);
                answers.push((take(cars), take(situation), a.at, answer));
                false
            }
            None => time - a.at < 60.0,
        });
        for (cars, situation, at, answer) in answers {
            let Some(what) = answer.ok().as_ref().and_then(read) else {
                continue;
            };
            if self.known.len() >= REMEMBERED {
                self.known.retain(|_, (_, t)| time - *t < REMEMBERED_FOR);
            }
            if self.known.len() < REMEMBERED {
                self.known.insert(situation, (what, time));
            }
            if time - at < STALE {
                for car in cars {
                    tell(traffic, car, what);
                }
            }
        }
    }
}

fn tell(traffic: &mut TrafficSim, car: u64, what: Maneuver) {
    let verdict = traffic.advise(car, what);
    if verdict != Verdict::Taken {
        log::debug!("AI: car {car}: {what:?} -> {verdict:?}");
    }
}

fn kmh(speed: f32) -> i32 {
    (speed * 3.6 / 5.0).round() as i32 * 5
}

/// Metres, finer where it matters. Alike situations read alike, so that one answer serves them.
fn metres(d: f32) -> i32 {
    let step = if d < 20.0 { 4.0 } else { 10.0 };
    ((d.max(0.0) / step).round() * step) as i32
}

fn describe(s: &Sight, detail: Level, wet: bool, night: bool) -> String {
    let mut out = format!(
        "You drive a {} at {} km/h, the limit is {} km/h.",
        if s.bus { "bus" } else { "car" },
        kmh(s.speed),
        kmh(s.limit)
    );
    match s.ahead {
        Some(a) => {
            let who = match a.who {
                Who::Car => "car",
                Who::Bus => "bus",
                Who::PlayersBus => "city bus",
            };
            let braking = if a.braking {
                ", its brake lights are on"
            } else {
                ""
            };
            let (gap, speed) = (metres(a.gap), kmh(a.speed));
            let _ = write!(
                out,
                "\nAhead: a {who}, {gap} m away, at {speed} km/h{braking}."
            );
        }
        None => out.push_str("\nAhead: the lane is clear."),
    }
    if let Some(d) = s.leaving_bus {
        let _ = write!(
            out,
            "\nA bus signals to leave its stop {} m ahead.",
            metres(d)
        );
    }
    if s.yields {
        out.push_str("\nYou give way at a junction.");
    }
    if detail == Level::Low {
        return out;
    }
    if let Some(d) = s.red_light {
        let _ = write!(out, "\nA red light is {} m ahead.", metres(d));
    }
    if let Some(d) = s.merging {
        let _ = write!(
            out,
            "\nSomebody {} m ahead wants to move into your lane.",
            metres(d)
        );
    }
    let lane = |open: bool| if open { "open" } else { "none" };
    let _ = write!(
        out,
        "\nLane on the left: {}, on the right: {}.",
        lane(s.left),
        lane(s.right)
    );
    let temper = match s.temper {
        t if t < 0.95 => "You are an unhurried driver.",
        t if t < 1.1 => "You are an ordinary driver.",
        _ => "You are in a hurry.",
    };
    let _ = write!(out, "\n{temper}");
    if detail == Level::High {
        if s.stood >= 10.0 {
            let _ = write!(
                out,
                "\nYou have stood for {} s.",
                (s.stood / 10.0) as i32 * 10
            );
        }
        let road = if wet { "wet" } else { "dry" };
        let light = if night { "night" } else { "day" };
        let _ = write!(out, "\nThe road is {road}, it is {light}.");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_sim::ai_traffic::advice::Ahead;

    fn sight() -> Sight {
        Sight {
            id: 1,
            bus: false,
            speed: 11.0,
            limit: 13.9,
            ahead: Some(Ahead {
                who: Who::PlayersBus,
                gap: 17.3,
                speed: 2.0,
                braking: true,
            }),
            red_light: Some(40.0),
            yields: false,
            stood: 0.0,
            leaving_bus: Some(21.0),
            merging: None,
            left: true,
            right: false,
            temper: 1.0,
            interest: 1.0,
        }
    }

    #[test]
    fn alike_situations_read_alike_and_more_detail_reads_longer() {
        let a = describe(&sight(), Level::Normal, false, false);
        let near = Sight {
            id: 2,
            speed: 11.3,
            ..sight()
        };
        assert_eq!(a, describe(&near, Level::Normal, false, false));
        assert!(a.contains("a city bus, 16 m away, at 5 km/h, its brake lights are on"));
        let short = describe(&sight(), Level::Low, true, true);
        let long = describe(&sight(), Level::High, true, true);
        assert!(short.len() < a.len() && a.len() < long.len());
        assert!(long.contains("wet") && !a.contains("wet"));
    }

    #[test]
    fn only_known_maneuvers_are_read() {
        assert_eq!(read(&json!({"maneuver": "brake"})), Some(Maneuver::Brake));
        assert_eq!(read(&json!({"maneuver": "fly"})), None);
        assert_eq!(read(&json!(["brake"])), None);
        let names = schema()["properties"]["maneuver"]["enum"].clone();
        assert_eq!(names.as_array().unwrap().len(), 8);
    }
}
