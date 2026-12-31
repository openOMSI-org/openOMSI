//! The passengers knock on the shut door of the player's bus (#4986): somebody who wants to
//! get on has stood at it for a few seconds, or the bus pulls away from under their nose. How
//! long they wait goes by the ticket pack's `whinge_prop`; a pack with 0 never knocks.

use super::*;

/// Seconds at the shut door before the first knock: the grumpier the pack, the sooner.
pub const KNOCK_WAIT: (f32, f32) = (2.0, 5.0);
/// Seconds from one knock to the next while the door stays shut.
pub const KNOCK_AGAIN: (f64, f64) = (4.0, 7.0);
/// So many knocks at a door that stays shut, then they only wait.
pub const KNOCKS_AT_A_DOOR: u8 = 3;
/// The bus counts as standing below this speed (m/s).
const STANDING: f64 = 0.1;
/// It is pulling away from this speed on, and too fast to knock on above 5 km/h (m/s).
pub const PULLING_AWAY: (f64, f64) = (0.3, 5.0 / 3.6);
/// How near its door somebody has to be to knock as it pulls away (m).
pub const KNOCK_REACH: f64 = 3.0;
/// No two knocks closer together than this (s).
const KNOCK_GAP: f64 = 1.5;

/// Where the knocking on the player's bus stands.
#[derive(Debug, Clone, Default)]
pub struct DoorKnocks {
    /// How long whoever is at the shut door now waits before the first knock.
    wait: Option<f32>,
    /// How often they have knocked there, and when (`PeopleSim::time`) the next is due.
    at_door: u8,
    due: f64,
    /// The bus has stood since it last pulled away.
    stood: bool,
    /// When anybody last knocked.
    last: Option<f64>,
    /// An entry's leaf is off its closed position (a swinging door only counts as open at
    /// the end of its travel).
    pub(super) ajar: bool,
    /// Its sign shows no destination.
    pub(super) no_sign: bool,
    /// It has driven or opened a door since the player took it: before that the driver is
    /// still getting it ready.
    pub(super) in_service: bool,
    /// The knocks since the app last collected them (see `PeopleSim::take_knocks`).
    heard: Vec<DVec3>,
}

impl PeopleSim {
    /// Where somebody knocked since the last call (the app plays the sound there).
    pub fn take_knocks(&mut self) -> Vec<DVec3> {
        std::mem::take(&mut self.door_knocks.heard)
    }

    /// Once a frame, after the buses are registered at the stops.
    pub fn knock_on_doors(&mut self, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>) {
        let whinge = (self.tickets.as_ref()).map_or(0.0, |t| t.whinge_prop.clamp(0.0, 1.0));
        let player = bus_ix.get(&BusId::Player).map(|k| &buses[*k]);
        // (silenced in the settings, they do not knock either)
        let Some(bn) = player.filter(|_| whinge > 0.0 && self.voices == 0) else {
            self.door_knocks = DoorKnocks::default();
            return;
        };
        let shut = !self.door_knocks.ajar && !bn.entry_open.iter().any(|o| *o);
        let speed = bn.speed.abs();
        if speed < STANDING {
            self.door_knocks.stood = true;
        } else if speed >= PULLING_AWAY.0 && std::mem::take(&mut self.door_knocks.stood) {
            // it pulls away: whoever is still at its door knocks at once
            if shut && !self.door_knocks.no_sign && speed <= PULLING_AWAY.1 {
                if let Some(i) = self.left_behind(bn) {
                    self.knock(i);
                }
            }
        }
        self.door_knocks.in_service |= !shut || speed >= PULLING_AWAY.0;
        let quiet = self.door_knocks.no_sign || !self.door_knocks.in_service;
        if !shut || quiet || speed >= STANDING {
            self.door_knocks.wait = None;
            self.door_knocks.at_door = 0;
            return;
        }
        // (somebody stepping aside for a moment does not start the count anew)
        let Some((i, since)) = self.at_shut_door(bn.id) else {
            self.door_knocks.wait = None;
            return;
        };
        let wait = match self.door_knocks.wait {
            Some(w) => w,
            None => {
                let w = first_knock(whinge, self.rand_f() as f32);
                self.door_knocks.wait = Some(w);
                self.door_knocks.due = self.door_knocks.due.max(since + f64::from(w));
                w
            }
        };
        if self.door_knocks.at_door < KNOCKS_AT_A_DOOR
            && self.time - since >= f64::from(wait)
            && self.time >= self.door_knocks.due
            && self.knock(i)
        {
            let (lo, hi) = KNOCK_AGAIN;
            self.door_knocks.due = self.time + lo + (hi - lo) * self.rand_f();
            self.door_knocks.at_door += 1;
        }
    }

    /// Person `i` knocks, unless somebody has only just done so.
    fn knock(&mut self, i: usize) -> bool {
        let k = &mut self.door_knocks;
        if k.last
            .is_some_and(|t| (0.0..KNOCK_GAP).contains(&(self.time - t)))
        {
            return false;
        }
        k.last = Some(self.time);
        // (a run without sound never collects them)
        if k.heard.len() < 16 {
            k.heard
                .push(self.people[i].position + DVec3::new(0.0, 0.0, 1.4));
        }
        if debug_pax() {
            log::info!(
                "t={:.1} pax {} knocks on the door",
                self.time,
                self.people[i].label()
            );
        }
        true
    }

    /// Those on their way into bus `id`, still outside it.
    fn getting_on(&self, id: BusId) -> impl Iterator<Item = (usize, &Pax)> {
        (0..self.people.len()).filter_map(move |i| {
            let x = &self.people[i];
            let p = self.pax(i)?;
            (!x.remote
                && x.puppet.is_none()
                && p.inside.is_none()
                && p.bus == Some(id)
                && p.task == Task::WalkingToBus)
                .then_some((i, p))
        })
    }

    /// Who has stood longest at a shut door of bus `id`, and since when.
    fn at_shut_door(&self, id: BusId) -> Option<(usize, f64)> {
        self.getting_on(id)
            .filter_map(|(i, p)| p.door_since.map(|s| (i, s)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Who is nearest to the door they wanted to take into `bn`, within reach of it.
    fn left_behind(&self, bn: &BusNow) -> Option<usize> {
        self.getting_on(bn.id)
            .filter_map(|(i, p)| {
                let door = bn.cabin.entries.get(p.door?)?;
                let d = (bn.world(door.inside) - p.pos).truncate().length();
                (d <= KNOCK_REACH).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

/// Seconds at the shut door before the first knock; `r`: 0..1.
fn first_knock(whinge: f32, r: f32) -> f32 {
    let (lo, hi) = KNOCK_WAIT;
    lo + (hi - lo) * (1.0 - whinge) * (0.5 + 0.5 * r)
}
