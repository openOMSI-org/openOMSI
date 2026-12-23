//! A bus with a manual ramp at each side (the Millennium: one at its left,
//! BRT, doors and one at its right, street, doors) serves a wheelchair user
//! by the ramp at the door they use: at a BRT platform the left ramp and
//! its door, at a street stop the right ones. Each ramp is read by its own
//! variable, and the door point is the passenger's for the crossing, both
//! ways (where that doorway is declared an exit too they get off by it,
//! else by the entry itself - see `access`). A side without a ramp takes
//! nobody in a wheelchair: whoever made the mod made it so. A bus with one
//! system keeps it, as before (`AccessSignals::ramp_doors` empty).
//!
//! The stock MAN carries two systems: the lift at the front door, which the
//! driver works, and the automatic ramp at the middle door. A wheelchair
//! user boards by the lift and gets off by the ramp, asking it out with
//! `ramplift_wunsch` - unless the driver offers the lift instead (out and
//! up at the floor, its door open), which they then take. A mod with a lift
//! only, or a ramp only, is crossed by it both ways.

use super::access::AccessPhase;
use super::access_signals::RampDoor;
use super::entry_doors::door_point_open;
use super::*;

impl PeopleSim {
    /// The ramp door wheelchair user `i` takes on `bn`, picked while they wait
    /// to cross (never mid-crossing or riding): the one at the side the stop
    /// is on where it has one, else one standing open, else the nearest - and
    /// getting off, one standing open, else the door they boarded by. Kept in
    /// `access_door_point` for the crossing.
    pub(super) fn pick_ramp_door(&mut self, i: usize, bn: &BusNow) {
        let doors = &bn.cabin.access_signals.ramp_doors;
        if !self.wheelchair(i) {
            return;
        }
        if doors.len() < 2 {
            self.pick_man_system(i, bn);
            return;
        }
        let p = self.pax(i).unwrap();
        let waiting = matches!(
            p.access_phase,
            AccessPhase::Idle
                | AccessPhase::WaitingRampBoard
                | AccessPhase::Riding
                | AccessPhase::WaitingRampAlight
        );
        // (a declared bay path names its own door)
        if !waiting || p.seat.is_some_and(|k| bn.cabin.bay_path(k).is_some()) {
            return;
        }
        let inside = p.inside == Some(bn.id);
        let here = if inside {
            p.pos.as_vec3()
        } else {
            bn.to_local(p.pos)
        };
        let point_of = |d: &RampDoor| bn.cabin.graph.points.get(d.point).copied();
        let dist = |d: &&RampDoor| point_of(d).map_or(f32::MAX, |q| q.distance(here));
        let side_of = |d: &RampDoor| {
            bn.cabin
                .entries
                .iter()
                .chain(bn.cabin.exits.iter())
                .find(|e| e.point == Some(d.point))
                .map(|e| e.side)
        };
        let stop_side = (!inside)
            .then(|| p.stop.and_then(|s| self.preferred_entry_side(s, bn, p.pos)))
            .flatten();
        let open = || {
            doors
                .iter()
                .filter(|d| door_point_open(bn, d.point))
                .min_by(|a, b| dist(a).total_cmp(&dist(b)))
        };
        let pick = if inside {
            open().or_else(|| {
                p.access_door_point
                    .is_none()
                    .then(|| doors.iter().min_by(|a, b| dist(a).total_cmp(&dist(b))))
                    .flatten()
            })
        } else {
            stop_side
                .and_then(|w| doors.iter().find(|d| side_of(d) == Some(w)))
                .or_else(open)
                .or_else(|| doors.iter().min_by(|a, b| dist(a).total_cmp(&dist(b))))
        };
        if let Some(d) = pick.copied() {
            self.pax_mut(i).unwrap().access_door_point = Some(d.point);
        }
    }

    /// The stock MAN: the lift at the front door, the automatic ramp at the
    /// middle one, each crossed at its own door. Boarding takes the system the
    /// driver puts out - the lift down at the ground (or flush), else the ramp
    /// out with its doorway open - and waits at the lift while neither is;
    /// getting off takes the lift where the driver offers it (out and up at
    /// the floor, its door open), else the middle ramp, asked out with
    /// `ramplift_wunsch`. Picked while they wait (or ride), never mid-crossing.
    fn pick_man_system(&mut self, i: usize, bn: &BusNow) {
        use super::access_signals::LiftAt;
        let Some(ramp) = bn.cabin.access_signals.middle_ramp else {
            return;
        };
        let p = self.pax(i).unwrap();
        let inside = p.inside == Some(bn.id);
        let boarding = !inside
            && matches!(
                p.access_phase,
                AccessPhase::Idle | AccessPhase::WaitingRampBoard
            );
        let alighting = inside
            && matches!(
                p.access_phase,
                AccessPhase::Riding | AccessPhase::WaitingRampAlight
            );
        if !(boarding || alighting) || p.seat.is_some_and(|k| bn.cabin.bay_path(k).is_some()) {
            return;
        }
        let lift = bn.cabin.accessible_door_point(p.seat);
        let lift_open = lift.is_some_and(|point| door_point_open(bn, point));
        let ramp_out = bn
            .ramp_doors_ready
            .get(bn.cabin.access_signals.ramp_doors.len())
            .copied()
            .unwrap_or(false)
            && door_point_open(bn, ramp.point);
        let point = if boarding {
            let lift_down = matches!(bn.lift_at, Some(LiftAt::Down | LiftAt::Flush)) && lift_open;
            if !lift_down && ramp_out {
                Some(ramp.point)
            } else {
                lift
            }
        } else {
            let lift_up = matches!(bn.lift_at, Some(LiftAt::Up | LiftAt::Flush)) && lift_open;
            if lift_up { lift } else { Some(ramp.point) }
        };
        self.pax_mut(i).unwrap().access_door_point = point;
    }

    /// The system passenger `i` crosses `bn` by (`crossing_system`).
    pub(super) fn crossing_system_of(&self, i: usize, bn: &BusNow) -> RampMode {
        crossing_system(self.pax(i).unwrap(), bn)
    }

    /// The triggers asking out the system passenger `i` crosses by: the stock
    /// MAN's middle ramp by `ramplift_wunsch`, else the one the mod names
    /// (none for a lift whose mod named none: the stock default would ask the
    /// other system out), and any `*_pcd_request` button the bus has.
    pub(super) fn ramp_triggers(&self, i: usize, bn: &BusNow) -> Vec<String> {
        let mut triggers: Vec<String> = Vec::new();
        if self.crossing_system_of(i, bn) == RampMode::Ramp
            && bn.cabin.access_signals.middle_ramp.is_some()
        {
            triggers.push("ramplift_wunsch".to_string());
        } else if !bn.cabin.ramp_trigger.is_empty() {
            triggers.push(bn.cabin.ramp_trigger.clone());
        }
        for t in &bn.cabin.access_signals.pcd_triggers {
            if !triggers.contains(t) {
                triggers.push(t.clone());
            }
        }
        triggers
    }

    /// Whether the ramp of passenger `i`'s door is ready: on a bus with a ramp
    /// at each side the ramp at that door alone (the other side's standing out
    /// is no way in here), else the bus's ramp.
    pub(super) fn ramp_ready_for(&self, i: usize, bn: &BusNow) -> bool {
        let doors = &bn.cabin.access_signals.ramp_doors;
        if doors.is_empty() && bn.cabin.access_signals.middle_ramp.is_none() {
            return bn.ramp_ready;
        }
        let doors = doors.iter().chain(&bn.cabin.access_signals.middle_ramp);
        self.access_door_point_of(i, bn)
            .and_then(|point| doors.clone().position(|d| d.point == point))
            .and_then(|k| bn.ramp_doors_ready.get(k).copied())
            .unwrap_or(bn.ramp_ready)
    }
}

/// The system passenger `p` crosses `bn` by: the ramp where their door is the
/// stock MAN's middle ramp door, else the bus's own.
pub(super) fn crossing_system(p: &Pax, bn: &BusNow) -> RampMode {
    match bn.cabin.access_signals.middle_ramp {
        Some(r) if p.access_door_point == Some(r.point) => RampMode::Ramp,
        _ => bn.cabin.ramp_mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::pax_stops::brt_tests::setup;

    /// The setup bus (entries at points 0, 1 and 2; exits at 0 and 1) as a
    /// ramp bus with a ramp at entry 0 (right, `cp_rampa_r`) and one at entry
    /// 1 (left, `cp_rampa_l`). Passenger 0 is a wheelchair user.
    fn two_ramp_bus(name: &str) -> (PeopleSim, BusNow) {
        let (mut h, mut bus) = setup(name, None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = true;
        cabin.ramp_mode = RampMode::Ramp;
        let point = |k: usize| cabin.entries[k].point.unwrap();
        cabin.access_signals.ramp_doors = vec![
            RampDoor {
                point: point(0),
                ready_var: Some("cp_rampa_r_pos"),
            },
            RampDoor {
                point: point(1),
                ready_var: Some("cp_rampa_l_pos"),
            },
        ];
        bus.ramp_ready = false;
        bus.ramp_doors_ready = vec![false, false];
        bus.exit_open = vec![false, false];
        h.people[0].carry = Carry::Wheelchair;
        (h, bus)
    }

    #[test]
    fn each_ramp_serves_its_own_door() {
        let (mut h, mut bus) = two_ramp_bus("ramp-doors-open");
        let (right, left) = (bus.cabin.entries[0].point, bus.cabin.entries[1].point);
        // a BRT platform (the stop's side is the left): the left ramp and
        // door, even with the right door standing open
        bus.entry_open = vec![true, false, false];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, left);
        // the right ramp out is no way in at the left door
        bus.ramp_doors_ready = vec![true, false];
        assert!(!h.ramp_ready_for(0, &bus));
        bus.ramp_doors_ready = vec![false, true];
        assert!(h.ramp_ready_for(0, &bus));
        // a street stop (the kerb, the right): the right ramp and door
        h.stops.get_mut(&42).unwrap().side = 0;
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, right);
        assert!(
            !h.ramp_ready_for(0, &bus),
            "the left ramp is out, not this one"
        );
        // a stop with no side known: the ramp door standing open
        h.pax_mut(0).unwrap().stop = None;
        bus.entry_open = vec![false, true, false];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, left);
    }

    #[test]
    fn the_cabin_puts_each_ramp_at_the_door_nearest_it() {
        use super::super::access_signals::{AccessSignals, SystemPlace};
        let (_, mut bus) = setup("ramp-doors-cabin", None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.ramp_mode = RampMode::Ramp;
        let ramp = |var: &'static str, x: f32| SystemPlace {
            at: Some(Vec3::new(x, 4.2, 0.4)),
            ready_var: Some(var),
            ..Default::default()
        };
        let signals = AccessSignals {
            manual_ramps: vec![ramp("cp_rampa_l_pos", -1.2), ramp("cp_rampa_r_pos", 1.2)],
            ..Default::default()
        };
        cabin.apply_access_signals(signals, Some(true), true, "ramp-doors-cabin");
        let (right, left) = (
            cabin.entries[0].point.unwrap(),
            cabin.entries[1].point.unwrap(),
        );
        assert_eq!(
            cabin.access_signals.ramp_doors,
            [
                RampDoor {
                    point: left,
                    ready_var: Some("cp_rampa_l_pos")
                },
                RampDoor {
                    point: right,
                    ready_var: Some("cp_rampa_r_pos")
                }
            ]
        );
        // one ramp: the one system, as before
        let signals = AccessSignals {
            manual_ramps: vec![ramp("cp_rampa_l_pos", -1.2)],
            ..Default::default()
        };
        cabin.apply_access_signals(signals, Some(true), true, "ramp-doors-cabin");
        assert!(cabin.access_signals.ramp_doors.is_empty());
    }

    #[test]
    fn getting_off_takes_the_ramp_at_the_door_that_opens() {
        let (mut h, mut bus) = two_ramp_bus("ramp-doors-alight");
        let (right, left) = (bus.cabin.entries[0].point, bus.cabin.entries[1].point);
        {
            let p = h.pax_mut(0).unwrap();
            p.inside = Some(bus.id);
            p.access_door_point = left;
            p.access_phase = AccessPhase::WaitingRampAlight;
        }
        // nothing open yet: the door they boarded by
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, left);
        // boarded at the BRT, off at a street stop: the right door and ramp
        bus.entry_open = vec![true, false, false];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, right);
        // crossing: the door is kept whatever else opens
        h.pax_mut(0).unwrap().access_phase = AccessPhase::CrossingAlight;
        bus.entry_open = vec![false, true, false];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, right);
    }

    #[test]
    fn one_system_keeps_its_door_and_its_ready() {
        let (mut h, mut bus) = two_ramp_bus("ramp-doors-one");
        Arc::get_mut(&mut bus.cabin)
            .unwrap()
            .access_signals
            .ramp_doors
            .clear();
        bus.ramp_doors_ready.clear();
        bus.entry_open = vec![true, false, false];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, None);
        bus.ramp_ready = true;
        assert!(h.ramp_ready_for(0, &bus));
    }

    /// The setup bus as the stock MAN: the lift at entry 0 (point 0), the
    /// automatic ramp at exit 1 (point 1), put there by the cabin. Passenger
    /// 0, a wheelchair user, rides inside, boarded by the lift.
    fn man_bus(name: &str) -> (PeopleSim, BusNow, usize, usize) {
        use super::super::access_signals::{AccessSignals, SystemPlace};
        let (mut h, mut bus) = setup(name, None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = true;
        cabin.ramp_mode = RampMode::Lift;
        cabin.access_entry = Some(0);
        let signals = AccessSignals {
            stock_ramp_too: true,
            ramp_place: SystemPlace {
                at: Some(Vec3::new(-1.2, 4.2, 0.4)),
                ..Default::default()
            },
            ..Default::default()
        };
        cabin.apply_access_signals(signals, Some(true), true, name);
        let lift = cabin.entries[0].point.unwrap();
        let ramp = cabin.exits[1].point.unwrap();
        assert_eq!(
            cabin.access_signals.middle_ramp,
            Some(RampDoor {
                point: ramp,
                ready_var: None
            }),
            "the middle ramp at its own door"
        );
        bus.exit_open = vec![false, false];
        bus.ramp_doors_ready = vec![false];
        h.people[0].carry = Carry::Wheelchair;
        let p = h.pax_mut(0).unwrap();
        p.inside = Some(bus.id);
        p.access_door_point = Some(lift);
        p.access_phase = AccessPhase::Riding;
        (h, bus, lift, ramp)
    }

    #[test]
    fn the_man_is_boarded_by_the_lift_and_left_by_the_middle_ramp() {
        use super::super::access_signals::LiftAt;
        let (mut h, mut bus, lift, ramp) = man_bus("man-alight");
        // riding in by the lift: the lift's system
        assert_eq!(h.crossing_system_of(0, &bus), RampMode::Lift);
        // getting off: the middle ramp, asked out with the stock request
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(ramp));
        assert_eq!(h.crossing_system_of(0, &bus), RampMode::Ramp);
        assert_eq!(h.ramp_triggers(0, &bus), ["ramplift_wunsch".to_string()]);
        // ready by the ramp alone, at its own door: the lift down at the front
        // is no way off here
        bus.lift_at = Some(LiftAt::Down);
        bus.exit_open = vec![false, true];
        assert!(!h.access_alight_ready(0, &bus));
        bus.ramp_doors_ready = vec![true];
        assert!(h.access_alight_ready(0, &bus));
        // the driver offers the lift instead (out and up, its door open): taken
        h.pax_mut(0).unwrap().access_phase = AccessPhase::WaitingRampAlight;
        bus.lift_at = Some(LiftAt::Up);
        bus.entry_open = vec![true, false, false];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(lift));
        assert_eq!(h.crossing_system_of(0, &bus), RampMode::Lift);
        assert!(h.access_alight_ready(0, &bus), "the lift up at the floor");
        // mid-crossing the system is kept
        h.pax_mut(0).unwrap().access_phase = AccessPhase::CrossingAlight;
        bus.lift_at = Some(LiftAt::Moving);
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(lift));
    }

    #[test]
    fn the_man_is_boarded_by_whichever_system_the_driver_puts_out() {
        use super::super::access_signals::LiftAt;
        let (mut h, mut bus, lift, ramp) = man_bus("man-board");
        {
            let p = h.pax_mut(0).unwrap();
            p.inside = None;
            p.access_phase = AccessPhase::WaitingRampBoard;
        }
        bus.entry_open = vec![true, false, false];
        // the lift out but up, nothing else: they wait at the lift's door
        bus.lift_at = Some(LiftAt::Up);
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(lift));
        assert!(
            !h.access_board_ready(0, &bus),
            "no boarding up a raised lift"
        );
        // the driver forces the middle doors open and the ramp comes out:
        // over to the middle door, by the ramp - never the front, the lift up
        bus.exit_open = vec![false, true];
        bus.ramp_doors_ready = vec![true];
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(ramp));
        assert_eq!(h.crossing_system_of(0, &bus), RampMode::Ramp);
        assert!(h.access_board_ready(0, &bus));
        // the lift lowered to the ground: the front door, by the lift
        bus.lift_at = Some(LiftAt::Down);
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(lift));
        assert_eq!(h.crossing_system_of(0, &bus), RampMode::Lift);
        assert!(h.access_board_ready(0, &bus));
        // lowered onto a step it cannot reach: the ramp still out takes them
        bus.lift_at = Some(LiftAt::Stepped);
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(ramp));
    }

    #[test]
    fn a_lift_only_bus_is_left_by_its_lift() {
        let (mut h, mut bus, lift, _) = man_bus("man-lift-only");
        Arc::get_mut(&mut bus.cabin)
            .unwrap()
            .access_signals
            .middle_ramp = None;
        h.pick_ramp_door(0, &bus);
        assert_eq!(h.pax(0).unwrap().access_door_point, Some(lift));
        assert_eq!(h.crossing_system_of(0, &bus), RampMode::Lift);
        assert!(
            h.ramp_triggers(0, &bus).is_empty(),
            "no stock default on a lift"
        );
    }
}
