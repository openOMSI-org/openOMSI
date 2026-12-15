//! An AI trolleybus's way through the wire's switches. The poles follow the wires, and at a
//! frog they take the way the switch is set to; nothing else sets it for a vehicle with no
//! driver (the contact plate asks for straight, or for the indicator's side). So the switches
//! ahead are put to the branch the car's planned lanes follow, before its poles arrive.

use crate::traffic::{AiState, Network};
use glam::DVec3;
use omsi_trolley::WireNet;

/// Switches this far from the car (m) are looked at.
const NEAR: f64 = 70.0;
/// Metres between the points of the path laid ahead of the car, and how far ahead it goes.
const STEP: f32 = 3.0;
const AHEAD: f32 = 90.0;
/// A switch set for a car stays so this long (s), against a contact plate.
const HOLD: f32 = 3.0;

/// The points of the car's way ahead: the rest of its lane, then the lanes it has planned.
pub fn path_ahead(net: &Network, state: &AiState) -> Vec<DVec3> {
    let mut path = Vec::new();
    let mut from = state.s.max(0.0);
    let mut done = 0.0;
    let lanes = std::iter::once(state.lane)
        .chain(state.planned_next)
        .chain(state.ahead.iter().copied());
    for l in lanes {
        let Some(lane) = net.lanes.get(l) else {
            break;
        };
        let len = lane.length();
        let mut s = from;
        while s < len && done < AHEAD {
            path.push(lane.at(s).0);
            s += STEP;
            done += STEP;
        }
        from = 0.0;
        if done >= AHEAD {
            break;
        }
    }
    path
}

/// Hang the car's poles on the wires and set the switches ahead of it.
pub fn follow(car: &mut super::AiCar, wires: &std::sync::Arc<WireNet>, net: &Network) {
    car.vehicle.attach_wires(Some(wires.clone()));
    throw_switches(wires, net, &car.state, car.vehicle.position);
}

/// Put the wire's switches near the car to the way its lanes go. Returns how many moved.
pub fn throw_switches(wires: &WireNet, net: &Network, state: &AiState, position: DVec3) -> usize {
    let near: Vec<usize> = wires
        .switches
        .iter()
        .enumerate()
        .filter(|(_, sw)| {
            let frog = wires.nodes[sw.node as usize].pos;
            (frog - position).truncate().length() <= NEAR
        })
        .map(|(i, _)| i)
        .collect();
    if near.is_empty() {
        return 0;
    }
    let path = path_ahead(net, state);
    let mut moved = 0;
    for i in near {
        let was = wires.switch_branch(i);
        if wires.route_switch(i, &path, HOLD).is_some_and(|b| b != was) {
            moved += 1;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traffic::{AiState, LaneBuilder, LaneKind};

    /// One 100 m lane north from (0, 0), and a second north-east from its end: a Y wire over it.
    fn two_ways(second_heading: f64) -> (Network, AiState) {
        let mut net = Network::default();
        let mk = |start: DVec3, h: f64| {
            LaneBuilder::arc(start, h, 80.0, 0.0, 0.0, LaneKind::Street, 3.0)
        };
        net.lanes.push(mk(DVec3::new(0.0, 0.0, 0.0), 90.0));
        net.lanes
            .push(mk(DVec3::new(80.0, 0.0, 0.0), second_heading));
        net.lanes[0].next = vec![1];
        net.prev = vec![vec![], vec![0]];
        let mut st = AiState::new(0, 10.0, 1);
        st.planned_next = Some(1);
        (net, st)
    }

    fn y_wire(mode: &str) -> WireNet {
        // east along y = 0, the branch leaving to the north-east (to the left of the way)
        WireNet::parse(&format!(
            "[trolley_net]\nvoltage 600\n[trolley_section]\nid 1\nlive 1\n\
             [trolley_span]\nsection 1\np 0 0 5.5\np 40 0 5.5\np 80 0 5.5\n\
             [trolley_span]\nsection 1\np 80 0 5.5\np 120 0 5.5\np 160 0 5.5\n\
             [trolley_span]\nsection 1\np 80 0 5.5\np 100 20 5.5\np 120 40 5.5\n\
             [trolley_switch]\npos 80 0 5.5\nmode {mode}\ntrigger 8\nsense 10\n"
        ))
    }

    #[test]
    fn a_route_into_the_branch_throws_the_switch_to_it() {
        // (heading 45: north-east, the branch)
        let (net, st) = two_ways(45.0);
        let wires = y_wire("indicator");
        assert!(!wires.switch_branch(0));
        let moved = throw_switches(&wires, &net, &st, DVec3::new(10.0, 0.0, 0.0));
        assert_eq!(moved, 1);
        assert!(wires.switch_branch(0));
        // held against the contact plate's request for straight
        let plate = omsi_trolley::SwitchRequest::default();
        assert!(!wires.trigger_switch(0, &plate));
        assert!(wires.switch_branch(0));
    }

    #[test]
    fn a_route_straight_on_puts_the_switch_back_to_straight() {
        let (net, st) = two_ways(90.0);
        let wires = y_wire("indicator");
        wires.set_switch(0, true);
        throw_switches(&wires, &net, &st, DVec3::new(10.0, 0.0, 0.0));
        assert!(!wires.switch_branch(0));
    }

    #[test]
    fn a_fixed_switch_stays_as_the_map_set_it() {
        let (net, st) = two_ways(45.0);
        let wires = y_wire("fixed");
        assert_eq!(
            throw_switches(&wires, &net, &st, DVec3::new(10.0, 0.0, 0.0)),
            0
        );
        assert!(!wires.switch_branch(0));
    }

    #[test]
    fn a_car_not_near_the_switch_leaves_it_alone() {
        let (net, mut st) = two_ways(45.0);
        st.s = 0.0;
        let wires = y_wire("indicator");
        assert_eq!(
            throw_switches(&wires, &net, &st, DVec3::new(-200.0, 0.0, 0.0)),
            0
        );
    }
}
