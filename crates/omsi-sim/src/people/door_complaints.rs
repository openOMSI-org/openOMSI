//! The passengers complain about the doors of the player's bus (#3462): it stands at the stop
//! and the doors stay shut, a door shuts on somebody getting off, or the bus drives past the
//! stop somebody asked for. As at the ticket desk, with `Pardon_1`, `Pardon_2` and `Pardon_3`,
//! and as often as the ticket pack's `whinge_prop` has them grumble.

use super::*;

/// Seconds the bus stands with its doors shut before the first word: 3 for the grumpiest
/// pack (`whinge_prop` 1), up to 15 for the most patient.
pub const SHUT_FIRST: (f32, f32) = (3.0, 15.0);
/// Seconds between one complaint and the next, louder one.
pub const SHUT_AGAIN: (f32, f32) = (4.0, 8.0);
/// Seconds after the first word that they give up complaining for this stop.
pub const SHUT_COMPLAIN_FOR: f32 = 30.0;
/// The bus counts as standing below this speed (m/s).
pub const SHUT_STANDING: f64 = 0.5;

/// The state of the complaints about the doors of the player's bus at one stop.
#[derive(Debug, Clone, Default)]
pub struct ShutDoors {
    /// Seconds the bus has stood with its doors shut and somebody wanting them open.
    pub stood: f32,
    /// When (in `stood`) the next complaint is due.
    pub due: Option<f32>,
    /// How many have been said, and since when (`stood`) they have been saying it.
    pub said: u8,
    pub first: Option<f32>,
    /// The exits that were open last frame.
    pub exits_were: Vec<bool>,
}

/// The stops the player's bus is driving past, and the riders' words about the one it left out.
#[derive(Debug, Clone, Default)]
pub struct MissedStop {
    /// The stops in reach last frame, and whether an exit stood open there.
    pub near: Vec<i64>,
    pub let_off: bool,
    /// The destination left out, how much was said about it and when the next word is due.
    pub dest: Option<String>,
    pub said: u8,
    pub due: f64,
}

impl PeopleSim {
    /// Once a frame: the bus has driven past a stop without letting anybody off, and somebody
    /// stands at an exit who wanted to get off there (part 3): three words at most.
    pub fn missed_stop_complaints(&mut self, bn: Option<&BusNow>, near: &[i64]) {
        let whinge = self.tickets.as_ref().map_or(0.0, |t| t.whinge_prop);
        let Some(bn) = bn.filter(|_| whinge > 0.0 || self.talk.on) else {
            self.missed_stop = MissedStop::default();
            return;
        };
        if self.missed_stop.near.is_empty() && near.is_empty() && self.missed_stop.dest.is_none() {
            return;
        }
        let mut ms = std::mem::take(&mut self.missed_stop);
        if !near.is_empty() && bn.speed.abs() < 1.0 && bn.exit_open.iter().any(|o| *o) {
            ms.let_off = true;
            ms.dest = None;
            self.talk.let_off();
        }
        if !ms.let_off {
            for id in ms.near.iter().filter(|id| !near.contains(id)) {
                let named = |id: &i64, d: &str| self.stops.get(id).is_some_and(|s| s.is_named(d));
                let left_out = self.people.iter().find_map(|x| {
                    at_exit_for(x).filter(|d| named(id, d) && !near.iter().any(|n| named(n, d)))
                });
                if let Some(d) = left_out.map(str::to_string) {
                    self.talk.went_past(&d, self.time);
                    ms.dest = Some(d).filter(|_| whinge > 0.0);
                    ms.said = 0;
                    ms.due = self.time;
                }
            }
        }
        if near.is_empty() {
            ms.let_off = false;
        }
        ms.near.clear();
        ms.near.extend_from_slice(near);
        if ms.dest.is_some() && self.time >= ms.due {
            let speaker = (self.people.iter()).position(|x| at_exit_for(x) == ms.dest.as_deref());
            match speaker {
                Some(i) if ms.said < 3 => {
                    ms.said += 1;
                    ms.due = self.time + f64::from(again(self.rand_f() as f32));
                    self.say_ex(i, &format!("Pardon_{}", ms.said), false);
                }
                _ => ms.dest = None,
            }
        }
        self.missed_stop = ms;
    }

    /// Once a frame, after the buses are registered at the stops.
    pub fn door_complaints(&mut self, dt: f32, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>) {
        let Some(bn) = bus_ix.get(&BusId::Player).map(|k| &buses[*k]) else {
            self.shut_doors = ShutDoors::default();
            return;
        };
        let exits_were = std::mem::replace(&mut self.shut_doors.exits_were, bn.exit_open.clone());
        let whinge = self
            .tickets
            .as_ref()
            .map_or(0.0, |t| t.whinge_prop.clamp(0.0, 1.0));
        if whinge <= 0.0 {
            return;
        }
        // a door shut on somebody at it, about to get off: at once, and louder (part 2)
        if let Some(i) = self.cut_off(bn, &exits_were) {
            let n = if self.rand_f() < 0.5 { 2 } else { 3 };
            let r = self.rand_f() as f32;
            self.say_ex(i, &format!("Pardon_{n}"), false);
            let sd = &mut self.shut_doors;
            sd.said = n;
            sd.first.get_or_insert(sd.stood);
            sd.due = Some(sd.stood + again(r));
            return;
        }
        let open = bn.entry_open.iter().chain(&bn.exit_open).any(|o| *o);
        let speaker = (!open && bn.speed.abs() < SHUT_STANDING)
            .then(|| self.wanting_the_doors(bn, buses, bus_ix))
            .flatten();
        let Some(i) = speaker else {
            let exits_were = std::mem::take(&mut self.shut_doors.exits_were);
            self.shut_doors = ShutDoors {
                exits_were,
                ..Default::default()
            };
            return;
        };
        // the doors stay shut (part 1): after a while, then again and louder, for half a
        // minute at most
        let r = self.rand_f() as f32;
        let sd = &mut self.shut_doors;
        sd.stood += dt;
        let due = *sd.due.get_or_insert_with(|| first_after(whinge, r));
        if sd.stood < due
            || sd.said >= 3
            || sd.first.is_some_and(|f| sd.stood - f > SHUT_COMPLAIN_FOR)
        {
            return;
        }
        sd.said += 1;
        sd.first.get_or_insert(sd.stood);
        let line = format!("Pardon_{}", sd.said);
        sd.due = Some(sd.stood + again(r));
        self.say_ex(i, &line, false);
    }

    /// Somebody at an exit of the player's bus, about to step out, whose door has just shut.
    fn cut_off(&self, bn: &BusNow, exits_were: &[bool]) -> Option<usize> {
        (0..self.people.len()).find(|&i| {
            self.pax(i).is_some_and(|p| {
                p.inside == Some(bn.id)
                    && p.task == Task::InBusToExit
                    && p.st == 7
                    && p.door.is_some_and(|d| {
                        exits_were.get(d).copied().unwrap_or(false)
                            && !bn.exit_open.get(d).copied().unwrap_or(false)
                    })
            })
        })
    }

    /// Who wants the doors of the player's bus open where it stands: somebody at the stop
    /// waiting for it, or a rider at an exit wanting to get off. Away from a stop (a red light,
    /// a queue) nobody does.
    fn wanting_the_doors(
        &self,
        bn: &BusNow,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> Option<usize> {
        let stop = self
            .stops
            .keys()
            .copied()
            .find(|s| self.in_stop_box(*s, bn.id))?;
        (0..self.people.len()).find(|&i| {
            self.pax(i).is_some_and(|p| match p.inside {
                Some(b) => b == bn.id && p.task == Task::InBusToExit && p.st == 7,
                None => {
                    p.stop == Some(stop)
                        && self.listed_at(stop, bn.id)
                        && matches!(
                            p.task,
                            Task::WaitingForBus | Task::ToBus | Task::WalkingToBus
                        )
                        && match p.bus {
                            Some(b) => b == bn.id,
                            // the bus only stands there: somebody waiting for another line wants nothing of it (#4816)
                            None => self
                                .bus_for(i, stop, buses, bus_ix)
                                .is_some_and(|(b, _)| b == bn.id),
                        }
                }
            })
        })
    }
}

/// Where `x` wants to get off, standing at an exit of the player's bus.
fn at_exit_for(x: &Person) -> Option<&str> {
    let State::Pax(p) = &x.state else { return None };
    (p.inside == Some(BusId::Player) && p.task == Task::InBusToExit && p.st == 7)
        .then_some(p.dest.as_deref())
        .flatten()
}

/// When the first complaint comes: the grumpier the pack, the sooner, and never at once.
fn first_after(whinge: f32, r: f32) -> f32 {
    let (lo, hi) = SHUT_FIRST;
    lo + (hi - lo) * (1.0 - whinge) * (0.5 + 0.5 * r)
}

fn again(r: f32) -> f32 {
    SHUT_AGAIN.0 + (SHUT_AGAIN.1 - SHUT_AGAIN.0) * r
}
