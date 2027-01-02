//! OMSI 2's accident (manual 2.11, "First Aid").
//!
//! In LAN play the host's traffic is the one simulated: a client's hits on its mirrored cars
//! and its call for the police go to the host, and the host tells each client of the
//! accidents it caused. The messages may be lost: each is sent again until it is answered
//! (`accident_to_host`, `accident_to_players`), the host carries out a hit or a call only
//! once, and the state it tells is the whole of it (totals, not changes), numbered so that
//! an old one never overwrites a newer.

use super::*;
use crate::vehicle::DynamicImpact;

/// The player of this game, as opposed to a LAN client's session id.
pub const LOCAL: u32 = 0;
/// m from every player: they have left the scene.
const LEFT_BEHIND: f64 = 300.0;
/// Seconds between two sendings of a message that has not been answered.
pub const RESEND: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AccidentMsg {
    /// Client → host: a hit on one of the host's cars (`obstacle_id` names it the way the
    /// receiving game knows it). `done`: every hit of the client's numbered up to it has
    /// been answered, so none of them comes again.
    Hit {
        seq: u32,
        done: u32,
        hit: DynamicImpact,
    },
    HitSeen {
        seq: u32,
    },
    /// Client → host: the police called to the client's accidents.
    Police {
        seq: u32,
    },
    PoliceSeen {
        seq: u32,
    },
    /// Host → client: an accident open, how many it caused and left behind in all.
    State {
        seq: u32,
        open: bool,
        new: u32,
        fled: u32,
    },
    StateSeen {
        seq: u32,
    },
}

impl AccidentMsg {
    /// The message as a LAN command. A hit names its car by `-2 - obstacle_id`, the id the
    /// host's traffic table gives it (a client's mirrored car has that id); None for a hit
    /// that names none.
    pub fn command(&self) -> Option<String> {
        Some(match *self {
            AccidentMsg::Hit { seq, done, hit } => {
                let car = u32::try_from(-2 - hit.obstacle_id).ok()?;
                let (p, d) = (hit.point, hit.push);
                format!(
                    "crash {seq} {done} {car} {:.3} {:.3} {:.3} {:.4} {:.4} {:.4} {:.3} {:.1} {:.1}",
                    p.x, p.y, p.z, d.x, d.y, d.z, hit.speed, hit.energy, hit.mass
                )
            }
            AccidentMsg::HitSeen { seq } => format!("crash-seen {seq}"),
            AccidentMsg::Police { seq } => format!("police {seq}"),
            AccidentMsg::PoliceSeen { seq } => format!("police-seen {seq}"),
            AccidentMsg::State {
                seq,
                open,
                new,
                fled,
            } => format!("accident {seq} {} {new} {fled}", u8::from(open)),
            AccidentMsg::StateSeen { seq } => format!("accident-seen {seq}"),
        })
    }

    /// A LAN command read back; the host's own messages are taken only from the host. A
    /// hit's `obstacle_id` is `-2 -` the car's traffic id.
    pub fn parse(text: &str, from_host: bool) -> Option<AccidentMsg> {
        let (verb, arg) = text.split_once(' ')?;
        let n: Vec<f64> = arg
            .split_whitespace()
            .map(|x| x.parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()?;
        let seq = |v: f64| (v >= 0.0 && v <= u32::MAX as f64).then_some(v as u32);
        let host = |m: AccidentMsg| from_host.then_some(m);
        match (verb, n.as_slice()) {
            ("crash", &[s, done, car, px, py, pz, dx, dy, dz, speed, energy, mass])
                if speed >= 0.0 && energy >= 0.0 && mass >= 0.0 =>
            {
                Some(AccidentMsg::Hit {
                    seq: seq(s)?,
                    done: seq(done)?,
                    hit: DynamicImpact {
                        obstacle_id: -2 - seq(car)? as i64,
                        point: DVec3::new(px, py, pz),
                        push: DVec3::new(dx, dy, dz),
                        speed: speed as f32,
                        energy: energy as f32,
                        mass: mass as f32,
                    },
                })
            }
            ("police", &[s]) => Some(AccidentMsg::Police { seq: seq(s)? }),
            ("accident-seen", &[s]) => Some(AccidentMsg::StateSeen { seq: seq(s)? }),
            ("crash-seen", &[s]) => host(AccidentMsg::HitSeen { seq: seq(s)? }),
            ("police-seen", &[s]) => host(AccidentMsg::PoliceSeen { seq: seq(s)? }),
            ("accident", &[s, open, new, fled]) => host(AccidentMsg::State {
                seq: seq(s)?,
                open: open > 0.5,
                new: seq(new)?,
                fled: seq(fled)?,
            }),
            _ => None,
        }
    }
}

/// Whether a bus's hazard lights flash, for "Call the police". A bus without a hazard
/// switch only shows its lamps, dark half of the time: read at one frame, hazards that are
/// on looked off in every dark phase.
#[derive(Debug, Default, Clone, Copy)]
pub struct HazardWatch {
    since_both: Option<f32>,
}

/// A long train, and what it and the car drive while the message is on its way.
const HIT_REACH: f64 = 300.0;

/// Longer than an indicator's dark phase (about half a second in the stock scripts).
pub const HAZARD_HOLD: f32 = 1.5;

impl HazardWatch {
    /// One frame of `dt` seconds: whether both indicator lamps are lit now.
    pub fn step(&mut self, dt: f32, both_lit: bool) {
        self.since_both = if both_lit {
            Some(0.0)
        } else {
            self.since_both
                .map(|t| t + dt.max(0.0))
                .filter(|t| *t <= HAZARD_HOLD)
        };
    }

    /// On: the script's hazard switch (`switch`) where it has one, else both lamps lit
    /// together within the last `HAZARD_HOLD` seconds.
    pub fn on(&self, switch: Option<f32>) -> bool {
        match switch {
            Some(s) => s > 0.5,
            None => self.since_both.is_some(),
        }
    }
}

/// A bus's hazard switch, as `HazardWatch::on` takes it. Its script tells OMSI of its hazards
/// by both `AI_Blinker_L` and `AI_Blinker_R`, whatever it calls its own switch and lamps.
pub fn hazard_switch(var: impl Fn(&str) -> Option<f32>) -> Option<f32> {
    let told = |n: &str| var(n).is_some_and(|v| v > 0.5);
    if told("AI_Blinker_L") && told("AI_Blinker_R") {
        return Some(1.0);
    }
    var("lights_sw_warnblinker")
}

/// OMSI 2 (manual 2.11): the police are called with the bus standing and its hazard lights on.
pub fn police_may_be_called(
    hazard_switch: Option<f32>,
    speed_kmh: f32,
    watch: &HazardWatch,
) -> bool {
    watch.on(hazard_switch) && speed_kmh.abs() < 1.0
}

#[derive(Debug)]
struct Outgoing<T> {
    msg: T,
    /// Seconds to the next sending.
    wait: f32,
}

impl<T> Outgoing<T> {
    fn new(msg: T) -> Self {
        Outgoing { msg, wait: 0.0 }
    }

    /// Whether to send it in this step of `dt` seconds.
    fn due(&mut self, dt: f32) -> bool {
        self.wait -= dt;
        if self.wait > 0.0 {
            return false;
        }
        self.wait = RESEND;
        true
    }
}

/// The host's side of one client.
#[derive(Debug, Default)]
struct Client {
    /// Accidents caused and left behind in all.
    new: u32,
    fled: u32,
    /// The state last numbered, its number and the one the client answered.
    state: Option<(bool, u32, u32)>,
    seq: u32,
    seen: u32,
    wait: f32,
    /// The hits carried out: all up to `done`, and those numbered after it. The client
    /// sends no hit again once it is answered, and tells which are (`AccidentMsg::Hit`), so
    /// the numbers kept are those of hits it may still send.
    done: u32,
    hits: std::collections::BTreeSet<u32>,
    police: u32,
}

/// The client's side.
#[derive(Debug, Default)]
struct Host {
    next: u32,
    hits: Vec<Outgoing<(u32, DynamicImpact)>>,
    police: Option<Outgoing<u32>>,
    /// The newest state the host told, and the totals of it already taken in.
    seq: u32,
    open: bool,
    new: u32,
    fled: u32,
    /// Accidents new and left behind not yet shown.
    shown_new: u32,
    shown_fled: u32,
}

#[derive(Debug, Default)]
pub struct Accidents {
    /// Which player knocked each loose car off its route, and the number of that player's
    /// last hit on it (0 for this game's player): a call for the police covers the hits
    /// numbered before it, whatever order they arrive in.
    pub(super) by_car: HashMap<u64, (u32, u32)>,
    pub(super) scenes: Vec<pile_up::Scene>,
    /// This game's player: accidents new and left behind not yet shown.
    new: u32,
    fled: u32,
    clients: HashMap<u32, Client>,
    /// Host: the players in the session at the last step. A session gives a player's id to
    /// another once the first has left, so one that is gone takes its numbers with it.
    online: Vec<u32>,
    host: Host,
}

impl Accidents {
    /// Whether a hit of `player`'s numbered `seq` may knock a car loose: one numbered before
    /// a call for the police the host has had is covered by it.
    pub(super) fn may_knock(&self, player: u32, seq: u32) -> bool {
        player == LOCAL || self.clients.get(&player).is_none_or(|c| seq > c.police)
    }

    /// A loose car hit again: the call that clears it has to come after this hit.
    pub(super) fn hit_again(&mut self, car: u64, player: u32, seq: u32) {
        if let Some((p, s)) = self.by_car.get_mut(&car) {
            if *p == player {
                *s = (*s).max(seq);
            }
        }
    }

    pub(super) fn knock(&mut self, car: u64, player: u32, seq: u32) {
        self.by_car.insert(car, (player, seq));
        self.leave_scenes(&[car]);
        if player == LOCAL {
            self.new += 1;
        } else {
            self.clients.entry(player).or_default().new += 1;
        }
    }

    pub(super) fn for_host(&mut self, hits: &[DynamicImpact]) {
        // (the crashes: a push with no energy is the bus leaning on a car, every frame)
        for hit in hits.iter().filter(|h| h.energy > 0.0) {
            self.host.next += 1;
            let seq = self.host.next;
            self.host.hits.push(Outgoing::new((seq, *hit)));
        }
    }
}

impl TrafficSim {
    pub fn accident_open(&self) -> bool {
        if self.mirror {
            return self.accident.host.open;
        }
        self.accident_open_by(LOCAL)
    }

    pub fn accident_open_by(&self, player: u32) -> bool {
        self.cars.iter().any(|c| {
            c.body.is_loose()
                && self
                    .accident
                    .by_car
                    .get(&c.id)
                    .is_some_and(|b| b.0 == player)
        })
    }

    /// The police are called: how many vehicles they see to (a client asks the host for it).
    pub fn clear_accidents(&mut self) -> usize {
        if self.mirror {
            let host = &mut self.accident.host;
            if !std::mem::take(&mut host.open) {
                return 0;
            }
            host.next += 1;
            host.police = Some(Outgoing::new(host.next));
            self.police_asked();
            return 1;
        }
        self.clear_accidents_before(LOCAL, u32::MAX)
    }

    /// The accidents of `player`'s hits numbered before `seq`.
    fn clear_accidents_before(&mut self, player: u32, seq: u32) -> usize {
        let cars = self.take_accidents_before(player, seq);
        let n = cars.len();
        self.call_police(cars, player == LOCAL);
        n
    }

    fn take_accidents_before(&mut self, player: u32, seq: u32) -> Vec<u64> {
        let by_car = &mut self.accident.by_car;
        let cars: Vec<u64> = (self.cars.iter())
            .filter(|c| c.body.is_loose())
            .map(|c| c.id)
            .filter(|id| by_car.get(id).is_some_and(|b| b.0 == player && b.1 < seq))
            .collect();
        for id in &cars {
            by_car.remove(id);
        }
        cars
    }

    pub fn take_fled(&mut self) -> u32 {
        if self.mirror {
            return std::mem::take(&mut self.accident.host.shown_fled);
        }
        std::mem::take(&mut self.accident.fled)
    }

    pub fn take_accidents(&mut self) -> u32 {
        if self.mirror {
            return std::mem::take(&mut self.accident.host.shown_new);
        }
        std::mem::take(&mut self.accident.new)
    }

    /// Car `i` lies on the road and nobody sees to it: a crash among the traffic, or one of a
    /// player who has driven off. It goes once out of sight.
    pub fn is_abandoned(&self, i: usize) -> bool {
        let c = &self.cars[i];
        let far = |p: DVec3| (p - c.vehicle.position).length() > LEFT_BEHIND;
        // (a timetable bus in a crash among the traffic waits for its end: it has a trip to go on)
        let left = match self.accident.by_car.contains_key(&c.id) {
            true => (self.player.iter().chain(&self.others_now)).all(|p| far(p.0)),
            false => !c.is_bus(),
        };
        c.body.is_loose() && !self.police.attends(c.id) && left
    }

    /// A loose car whose tile went, or left behind: whoever knocked it loose left the scene.
    pub fn leave_scene(&mut self, i: usize) -> AiCar {
        let id = self.cars[i].id;
        match self.accident.by_car.remove(&id).map(|b| b.0) {
            _ if self.police.attends(id) => {}
            None => {}
            Some(LOCAL) => self.accident.fled += 1,
            Some(player) => self.accident.clients.entry(player).or_default().fled += 1,
        }
        let car = self.take_off(i, control::Removal::Unloaded);
        if car.is_bus() {
            // (the timetable sends it again for the rest of its trip)
            self.removed_scheduled.push(id);
        }
        car
    }

    /// The LAN session began or ended: what was owed to the other side goes with it.
    pub fn accident_session_changed(&mut self) {
        self.accident.clients.clear();
        self.accident.online.clear();
        self.accident.host = Host::default();
        self.police.session_changed();
    }

    /// Host: client `player` left the session. Its accidents end with it (its cars go back
    /// onto their route), and whoever is given its id next starts afresh: none of its hits
    /// or calls is taken for one already carried out.
    fn accident_player_left(&mut self, player: u32) {
        let cars = self.take_accidents_before(player, u32::MAX);
        self.let_go(&cars);
        self.accident.by_car.retain(|_, b| b.0 != player);
        self.accident.clients.remove(&player);
    }

    /// Client: what to send the host in this step of `dt` seconds.
    pub fn accident_to_host(&mut self, dt: f32) -> Vec<AccidentMsg> {
        let host = &mut self.accident.host;
        // (hits are answered in any order: the oldest unanswered one bounds those that are)
        let done = host.hits.iter().map(|h| h.msg.0).min().map_or(0, |s| s - 1);
        let mut out: Vec<AccidentMsg> = host
            .hits
            .iter_mut()
            .filter_map(|h| {
                h.due(dt).then_some(AccidentMsg::Hit {
                    seq: h.msg.0,
                    done,
                    hit: h.msg.1,
                })
            })
            .collect();
        if let Some(p) = host.police.as_mut() {
            if p.due(dt) {
                out.push(AccidentMsg::Police { seq: p.msg });
            }
        }
        out
    }

    /// Client: a message of the host's, and the answer to send it.
    pub fn accident_from_host(&mut self, msg: AccidentMsg) -> Option<AccidentMsg> {
        let host = &mut self.accident.host;
        match msg {
            AccidentMsg::HitSeen { seq } => host.hits.retain(|h| h.msg.0 != seq),
            AccidentMsg::PoliceSeen { seq } => {
                if host.police.as_ref().is_some_and(|p| p.msg == seq) {
                    host.police = None;
                }
            }
            AccidentMsg::State {
                seq,
                open,
                new,
                fled,
            } => {
                if seq > host.seq {
                    host.seq = seq;
                    host.open = open;
                    host.shown_new += new.saturating_sub(host.new);
                    host.shown_fled += fled.saturating_sub(host.fled);
                    host.new = host.new.max(new);
                    host.fled = host.fled.max(fled);
                }
                return Some(AccidentMsg::StateSeen { seq });
            }
            _ => {}
        }
        None
    }

    /// Host: whether the car of `hit` is near enough to a player at `from` to have been hit.
    pub fn hit_within_reach(&self, hit: &DynamicImpact, from: DVec3) -> bool {
        u64::try_from(-2 - hit.obstacle_id)
            .ok()
            .and_then(|id| self.car_pose(id))
            .is_some_and(|(at, _)| (at - from).truncate().length() <= HIT_REACH)
    }

    /// Host: a message of client `player`'s, and the answer to send it. A hit names the car
    /// as this game knows it.
    pub fn accident_from_player(&mut self, player: u32, msg: AccidentMsg) -> Option<AccidentMsg> {
        match msg {
            AccidentMsg::Hit { seq, done, hit } => {
                let client = self.accident.clients.entry(player).or_default();
                if done > client.done {
                    client.done = done;
                    client.hits = client.hits.split_off(&done.saturating_add(1));
                }
                if seq > client.done && client.hits.insert(seq) {
                    self.player_impacts_by(vec![hit], player, seq);
                }
                Some(AccidentMsg::HitSeen { seq })
            }
            AccidentMsg::Police { seq } => {
                let client = self.accident.clients.entry(player).or_default();
                if seq > client.police {
                    client.police = seq;
                    self.clear_accidents_before(player, seq);
                }
                Some(AccidentMsg::PoliceSeen { seq })
            }
            AccidentMsg::StateSeen { seq } => {
                let client = self.accident.clients.entry(player).or_default();
                client.seen = client.seen.max(seq);
                None
            }
            _ => None,
        }
    }

    /// Host: what to send each of `players` in this step of `dt` seconds.
    /// A player that was among them at the last step and is not now has left.
    pub fn accident_to_players(&mut self, players: &[u32], dt: f32) -> Vec<(u32, AccidentMsg)> {
        let gone: Vec<u32> = (self.accident.online.iter())
            .filter(|p| !players.contains(p))
            .copied()
            .collect();
        for player in gone {
            self.accident_player_left(player);
        }
        self.accident.online = players.to_vec();
        let mut out = Vec::new();
        for &player in players {
            let open = self.accident_open_by(player);
            let client = self.accident.clients.entry(player).or_default();
            let state = (open, client.new, client.fled);
            if client.state.is_none_or(|s| s != state)
                && (client.state.is_some() || state != (false, 0, 0))
            {
                client.state = Some(state);
                client.seq += 1;
                client.wait = 0.0;
            }
            client.wait -= dt;
            if client.seen < client.seq && client.wait <= 0.0 {
                client.wait = RESEND;
                let (open, new, fled) = state;
                out.push((
                    player,
                    AccidentMsg::State {
                        seq: client.seq,
                        open,
                        new,
                        fled,
                    },
                ));
            }
        }
        out
    }

    pub(super) fn stand_loose(&mut self, i: usize) -> AiFrame {
        let night = self.night;
        let car = &mut self.cars[i];
        car.state.speed = 0.0;
        car.state.acc = 0.0;
        car.state.cmd = 0.0;
        car.state.braking = true;
        car.state.blinker = 3;
        car.why = ("accident", 0.0);
        car.vehicle.set_controls(crate::Controls {
            brake: 1.0,
            ..Default::default()
        });
        AiFrame {
            speed: 0.0,
            odometer: car.state.odometer,
            steer_deg: 0.0,
            blinker: 3,
            brake: true,
            lights: night,
            high_beam: false,
            at_station: 0,
            at_station_side: 0.0,
            priority_warning: false,
            engine_off: false,
        }
    }
}
