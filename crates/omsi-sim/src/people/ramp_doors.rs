//! A bus with a manual ramp at each side (the Millennium: one at its left,
//! BRT, doors and one at its right, street, doors) serves a wheelchair user
//! by the ramp at the door they use: at a BRT platform the left ramp and
//! its door, at a street stop the right ones. Each ramp is read by its own
//! variable, and the door point is the passenger's for the crossing, both
//! ways (where that doorway is declared an exit too they get off by it,
//! else by the entry itself - see `access`). A side without a ramp takes
//! nobody in a wheelchair: whoever made the mod made it so. A bus with one
//! system keeps it, as before (`AccessSignals::ramp_doors` empty).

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
        if doors.len() < 2 || !self.wheelchair(i) {
            return;
        }
        let p = self.pax(i).unwrap();
        let waiting = matches!(
            p.access_phase,
            AccessPhase::Idle | AccessPhase::WaitingRampBoard | AccessPhase::WaitingRampAlight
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

    /// Whether the ramp of passenger `i`'s door is ready: on a bus with a ramp
    /// at each side the ramp at that door alone (the other side's standing out
    /// is no way in here), else the bus's ramp.
    pub(super) fn ramp_ready_for(&self, i: usize, bn: &BusNow) -> bool {
        let doors = &bn.cabin.access_signals.ramp_doors;
        if doors.is_empty() {
            return bn.ramp_ready;
        }
        self.access_door_point_of(i, bn)
            .and_then(|point| doors.iter().position(|d| d.point == point))
            .and_then(|k| bn.ramp_doors_ready.get(k).copied())
            .unwrap_or(bn.ramp_ready)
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
}
