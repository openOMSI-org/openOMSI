//! Who goes in first at the doors of a bus: whoever is nearest to the door.
//!
//! The people walking up look only at who stands within an arm's length in front of them
//! (`pax_blockers`), so two of them could each wait for the other; and the ramp's or lift's
//! door was kept for a wheelchair user from the moment they set off, while everybody
//! already at the door stood still for them - in their way. With one door nobody ever got in.
//! Here the door is kept for a wheelchair user only once they stand before it with the ramp
//! or lift out, against those farther from it than they are; who is nearer goes in first.

use super::access::{ACCESS_STILL, AccessPhase};
use super::access_signals::LiftAt;
use super::*;

/// How near to the door a crossing keeps the pavement clear (m), and how far along the bus
/// whoever stands there steps aside.
const CLEAR_OUT: f32 = 3.0;
const CLEAR_ALONG: f32 = 1.3;
const ASIDE: f32 = 2.2;
/// This far past the doorway a wheelchair user is in the saloon, and the door is free (m).
const THROUGH: f64 = 2.2;
/// A wheelchair user this near to the door (m) stands before it: they wait 2.1 m out, up to
/// 0.7 m short of it.
const WAITS_WITHIN: f32 = 3.0;
/// Whoever is this near to the door on their way out is let out first (m).
const LEAVING: f64 = 3.0;
/// The room kept to a waiting wheelchair when walking round it (m).
const ROUND: f64 = 0.95;

/// What passenger `i` does about a wheelchair user at the door they are headed for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Turn {
    /// Theirs: in they go.
    Go,
    /// Another's: they stand where they are.
    Wait,
    /// Another's, and they are in the way: to this spot (bus frame).
    Aside(Vec3),
}

impl PeopleSim {
    /// The wheelchair users, in the order of the people: a handful in the passengers' frame,
    /// where whoever boards asks after them.
    pub(super) fn wheelchair_users(&self) -> impl Iterator<Item = (usize, &Person)> {
        let filed = self.scratch.chairs(self.people.len());
        let all = 0..filed.map_or(self.people.len(), |_| 0);
        all.chain(filed.unwrap_or(&[]).iter().map(|k| *k as usize))
            .map(|k| (k, &self.people[k]))
            .filter(|(_, h)| h.carry == Carry::Wheelchair)
    }

    /// The path point of the ramp or lift door of `bn` that is kept for a wheelchair user
    /// now, and who: one crossing it, else the nearest one whose turn it is.
    pub(super) fn door_kept(&self, bn: &BusNow) -> Option<(usize, usize)> {
        let mut waits: Option<(f32, usize, usize)> = None;
        for (k, h) in self.wheelchair_users() {
            let State::Pax(x) = &h.state else { continue };
            if x.bus != Some(bn.id) && x.inside != Some(bn.id) {
                continue;
            }
            let boarding = x.access_phase == AccessPhase::CrossingBoard;
            let crossing = boarding || x.access_phase == AccessPhase::CrossingAlight;
            if !crossing && !(x.access_phase == AccessPhase::WaitingRampBoard && x.access_turn) {
                continue;
            }
            let Some(point) = self.access_door_point_of(k, bn) else {
                continue;
            };
            let door = bn.cabin.graph.points.get(point);
            if crossing {
                let through =
                    boarding && door.is_some_and(|d| x.pos.distance(d.as_dvec3()) > THROUGH);
                if !through {
                    return Some((point, k));
                }
            } else {
                let far = door.map_or(f32::MAX, |d| flat(bn.to_local(x.pos), *d));
                if waits.is_none_or(|(f, ..)| far < f) {
                    waits = Some((far, point, k));
                }
            }
        }
        waits.map(|(_, point, k)| (point, k))
    }

    /// Wheelchair user `i` stands before the door of `bn`: it is their turn once the ramp
    /// or lift is out for them, and stays it until they are in or give up.
    pub(super) fn wheelchair_turn(&mut self, i: usize, bn: &BusNow) {
        let p = self.pax(i).unwrap();
        if p.access_turn || p.access_phase != AccessPhase::WaitingRampBoard {
            return;
        }
        let there = self
            .access_door_point_of(i, bn)
            .and_then(|point| bn.cabin.graph.points.get(point))
            .is_some_and(|door| flat(bn.to_local(p.pos), *door) < WAITS_WITHIN);
        let out = match self.crossing_system_of(i, bn) {
            RampMode::Lift => match bn.lift_at {
                Some(at) => matches!(at, LiftAt::Down | LiftAt::Flush),
                None => bn.ramp_ready,
            },
            RampMode::Ramp | RampMode::StepFree => self.ramp_ready_for(i, bn),
        };
        if there && out && bn.speed.abs() < ACCESS_STILL && self.access_door_open(i, bn) {
            // (their wait was for the ramp or lift, and it is here: the time starts over, or
            // they gave up on their way onto it and stood there in the next one's way)
            let now = self.time;
            let p = self.pax_mut(i).unwrap();
            p.access_turn = true;
            p.access_since = p.access_since.map(|_| now);
        }
    }

    /// Whose turn it is at the door passenger `i` walks up to.
    pub(super) fn turn_at_door(&self, i: usize, bn: &BusNow) -> Turn {
        let Some((point, who)) = self.door_kept(bn) else {
            return Turn::Go;
        };
        let p = self.pax(i).unwrap();
        if who == i || self.wheelchair(i) || self.heads_for(i, bn) != Some(point) {
            return Turn::Go;
        }
        let Some(door) = bn.cabin.graph.points.get(point).copied() else {
            return Turn::Go;
        };
        let at = bn.to_local(p.pos);
        let w = self.pax(who).unwrap();
        if w.inside.is_none() {
            // (still outside: the nearer ones are through before them)
            return match self.comes_after(who, i, bn) {
                true => Turn::Go,
                false => Turn::Wait,
            };
        }
        let side = if door.x < 0.0 { -1.0 } else { 1.0 };
        let (out, along) = ((at.x - door.x) * side, at.y - door.y);
        if out < CLEAR_OUT && along.abs() < CLEAR_ALONG {
            // (to the side of the door they are on already)
            let to = if along < 0.0 { -ASIDE } else { ASIDE };
            Turn::Aside(Vec3::new(at.x, door.y + to, at.z))
        } else if flat(at, door) < CLEAR_OUT + 1.5 {
            Turn::Wait
        } else {
            // (still on their way up)
            Turn::Go
        }
    }

    /// The path point of the door passenger `i` walks up to.
    fn heads_for(&self, i: usize, bn: &BusNow) -> Option<usize> {
        if self.wheelchair(i) {
            return self.access_door_point_of(i, bn);
        }
        let door = self.pax(i)?.door?;
        bn.cabin.entries.get(door)?.point
    }

    /// Whether passenger `o` walks up to the same door of `bn` as passenger `me` and is
    /// farther from it: they come after, and `me` does not wait for them.
    pub(super) fn comes_after(&self, o: usize, me: usize, bn: &BusNow) -> bool {
        let up = |k: usize| {
            self.pax(k)
                .filter(|x| x.task == Task::WalkingToBus && x.inside.is_none())
                .filter(|x| x.bus == Some(bn.id))
                .map(|x| bn.to_local(x.pos))
        };
        let (Some(a), Some(b)) = (up(o), up(me)) else {
            return false;
        };
        let Some(point) = self.heads_for(me, bn) else {
            return false;
        };
        let Some(door) = bn.cabin.graph.points.get(point) else {
            return false;
        };
        self.heads_for(o, bn) == Some(point) && (flat(a, *door), o) > (flat(b, *door), me)
    }

    /// Whether rider `i`, on their way out of `bn`, is nearer to the door a wheelchair user
    /// leaves by than they are: out before them, not standing in their way.
    pub(super) fn leaves_before(&self, i: usize, bn: &BusNow) -> bool {
        let Some((point, who)) = self.door_kept(bn) else {
            return false;
        };
        let Some(door) = bn.cabin.graph.points.get(point).map(|d| d.as_dvec3()) else {
            return false;
        };
        let far = |k: usize| self.pax(k).map_or(f64::MAX, |x| x.pos.distance(door));
        self.pax(who)
            .is_some_and(|w| w.access_phase == AccessPhase::CrossingAlight)
            && far(i) < far(who)
    }

    /// Whether somebody on their way out of `bn` is about to leave by the door at `point`:
    /// they are let out before a wheelchair user goes in.
    pub(super) fn leaving_by(&self, point: usize, bn: &BusNow) -> bool {
        let Some(door) = bn.cabin.graph.points.get(point) else {
            return false;
        };
        self.people.iter().any(|h| match &h.state {
            State::Pax(x) => {
                x.inside == Some(bn.id)
                    && x.task == Task::InBusToExit
                    && h.carry != Carry::Wheelchair
                    && x.pt_target == Some(point)
                    && x.pos.distance(door.as_dvec3()) < LEAVING
            }
            _ => false,
        })
    }

    /// The way of passenger `i` to `target` (bus frame) round a wheelchair user who waits
    /// before the door for a ramp that is not out yet: beside them, not into them.
    pub(super) fn round_the_wheelchair(&self, i: usize, bn: &BusNow, target: DVec3) -> DVec3 {
        let p = self.pax(i).unwrap();
        let from = bn.to_local(p.pos).as_dvec3().truncate();
        let way = target.truncate() - from;
        let len = way.length();
        if len < 0.8 {
            return target;
        }
        let dir = way / len;
        let across = DVec2::new(-dir.y, dir.x);
        for (k, h) in self.wheelchair_users() {
            let State::Pax(x) = &h.state else { continue };
            if k == i
                || x.bus != Some(bn.id)
                || x.access_phase != AccessPhase::WaitingRampBoard
                || x.st != 2
            {
                continue;
            }
            let to = bn.to_local(x.pos).as_dvec3().truncate() - from;
            let (ahead, beside) = (to.dot(dir), to.dot(across));
            if ahead > 0.0 && ahead < len.min(2.5) && beside.abs() < ROUND {
                let past = if beside > 0.0 { -ROUND } else { ROUND };
                let at = from + to + across * past;
                return DVec3::new(at.x, at.y, target.z);
            }
        }
        target
    }
}

/// The distance over the ground.
fn flat(a: Vec3, b: Vec3) -> f32 {
    a.truncate().distance(b.truncate())
}
