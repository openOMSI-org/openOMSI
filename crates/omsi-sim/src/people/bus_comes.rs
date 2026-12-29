//! The bus or the tram comes: when those at the stop set off for it, and where to.

use super::pax_task::STANDS;
use super::*;

/// The speed (m/s) from which on people go to a tram or a train: nobody stirs before it rolls
/// this slowly, then each goes straight to the door nearest them (Omsi.exe 0x62baf9, for the
/// vehicles of `[type]` 2).
pub(super) const ON_RAILS_SLOW: f64 = 3.0;

/// The speed (m/s) from which on Omsi.exe sends people to the doors of a bus at the stop.
const COMES: f64 = 3.0;

/// How long (s) a bus that has come to a stop is taken to be about to open its doors.
const OPENS_SOON: f64 = 20.0;

/// The bus of a LAN player and the stop it comes to: from when on the people waiting there are
/// its own, for its own game to walk to the doors. As late as at the open doors they stood
/// like statues until the bus had stopped, opened and heard back from the host.
#[derive(Debug, Clone, Copy, Default)]
pub struct Arrival {
    /// It has come rolling in and not opened a door yet.
    comes: bool,
    /// How long it has stood since (s).
    stood: f64,
}

impl Arrival {
    /// Whether the bus takes people on now: standing with a door open, or, where the host takes
    /// back who does not get in (`from` above 0), rolling in from `from` m/s (at least `COMES`)
    /// down until it has stood shut for `OPENS_SOON`. A host that keeps nobody would lose the
    /// people of a stop a bus only creeps past. Not one parked with its doors shut, nor one
    /// that has closed them and pulls out. `slack` widens
    /// the limits: a server knows the bus as it was a moment ago.
    pub fn step(&mut self, speed: f64, open: bool, dt: f64, from: f64, slack: f64) -> bool {
        let speed = speed.abs();
        if !(speed < COMES * slack) {
            (self.comes, self.stood) = (speed.is_finite(), 0.0);
            return speed < from * slack;
        }
        let stands = speed <= STANDS;
        if stands {
            self.stood += dt;
            self.comes &= !open && self.stood < OPENS_SOON * slack;
        }
        self.comes && from > 0.0 || stands && open
    }
}

/// How far ahead (m) the people of a stop are asked for: within the 60 m a bus counts at a stop
/// for the host too, which knows where it was a moment ago.
const ASKS_WITHIN: f64 = 55.0;

impl PeopleSim {
    /// The stops whose people `bn` may ask the host for now (`Arrival`): those it stands or
    /// creeps in the box of; under way the one it comes to next, and none it has passed.
    pub(super) fn stops_taken_on(&self, bn: &BusNow) -> Vec<i64> {
        let creeps = bn.speed.abs() < COMES;
        let here = self.stops.iter().filter_map(|(id, s)| {
            let in_box = s.buses.iter().find(|b| b.0 == bn.id)?.1;
            let to = (s.pos - bn.pos).truncate();
            let ahead = to.dot(bn.fwd());
            let comes = ahead > 0.0 && to.length() < ASKS_WITHIN;
            (if creeps { in_box } else { comes }).then_some((*id, ahead))
        });
        if creeps {
            return here.map(|(id, _)| id).collect();
        }
        let next = bn.next_stop.as_ref().map(|n| n.id);
        here.filter(|(id, _)| next.is_none_or(|n| n == *id))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|(id, _)| id)
            .into_iter()
            .collect()
    }

    /// `Task::ToBus` set up: the bus comes. As in Omsi.exe everybody walks to the stop's gather
    /// point, a metre from its pole, to show that they want to get on. With
    /// [`Self::board_when_stopped`], and in a wheelchair, they stay where they wait instead.
    pub(super) fn set_task_bus_comes(&mut self, i: usize) {
        let Some(p) = self.pax(i) else { return };
        let stop = p.stop.and_then(|s| self.stops.get(&s));
        let gather = stop.map(|s| s.gather);
        let waits_here = (self.board_when_stopped || self.wheelchair(i))
            && p.late.is_none()
            && stop.is_some_and(|s| {
                (p.pos - s.pos).truncate().length() < (s.length as f64).max(10.0) + 10.0
            });
        if !waits_here {
            if let (Some(s), Some(k)) = (p.stop, p.spot) {
                self.free_spot(s, k);
            }
        }
        let p = self.pax_mut(i).unwrap();
        let sat = p.pax_state == 2.0;
        p.target_bus = false;
        p.pax_state = 1.0;
        p.st = 1;
        if waits_here {
            // (their place stays theirs: they may have to wait on. 0.7 m short of the target)
            p.short = true;
            p.target = p.pos;
            if sat {
                p.target += DVec3::new(p.yaw.sin(), p.yaw.cos(), 0.0) * 1.4;
            } else {
                p.st = 2;
            }
        } else {
            p.spot = None;
            if let Some(g) = gather {
                p.target = g;
            }
        }
    }
}
