//! Nobody is on a carriageway against the lights: neither put out there, nor started across
//! from the middle of a path, too late in the green or where only the cars have a light.

use super::stuck_tests::Bare;
use super::walk::{CARS_HAVE_GREEN, GREEN_TOO_SHORT, RED};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{Lane, LaneBuilder};
use std::path::Path;

fn line(kind: LaneKind, points: [(f64, f64); 2]) -> Lane {
    let points = points.map(|(x, y)| DVec3::new(x, y, 0.0)).to_vec();
    LaneBuilder::polyline(points, kind, 2.5)
}

/// A path 30 m along y (lane 0) over a street along x at y = 15 (lane 1).
fn over_a_street() -> Vec<Lane> {
    vec![
        line(LaneKind::Sidewalk, [(0.0, 0.0), (0.0, 30.0)]),
        line(LaneKind::Street, [(-10.0, 15.0), (40.0, 15.0)]),
    ]
}

fn lit(lanes: Vec<Lane>, light: Vec<(i32, f32)>, time: f64) -> TrafficSim {
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let mut light = TrafficLightController::new(vec![light], 100.0);
    light.time = time;
    TrafficSim::assemble(
        Path::new("/nonexistent"),
        net,
        random,
        vec![light],
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    )
}

/// May somebody start at `a` on the path, having waited `held` seconds?
fn starts(t: &TrafficSim, a: f32, held: f32) -> Result<(), &'static str> {
    let sim = PeopleSim::new(Path::new("/nonexistent"), 0);
    let mut ped = PedNet::build(&t.net);
    let leg = Leg {
        lane: 0,
        a,
        b: 30.0,
    };
    sim.may_cross(Some(&mut ped), &t.net, &leg, Some(t), &[], 1.2, held)
}

fn own_light(phases: Vec<(i32, f32)>, time: f64) -> TrafficSim {
    let mut lanes = over_a_street();
    lanes[0].traffic_light = Some((0, 0));
    lit(lanes, phases, time)
}

#[test]
fn a_bus_stopped_short_of_the_crossing_leaves_room_to_walk() {
    let mut net = Network {
        lanes: over_a_street(),
        ..Default::default()
    };
    net.link(1.5);
    let mut ped = PedNet::build(&net);
    let mut sim = PeopleSim::new(Path::new("/nonexistent"), 0);
    let leg = Leg {
        lane: 0,
        a: 0.0,
        b: 30.0,
    };
    let mut crossing = |x: f64, speed: f64| {
        let center = DVec2::new(x, 15.0);
        let vel = DVec2::X * speed;
        sim.scratch.blocks = vec![Block {
            center,
            half: DVec2::new(1.3, 6.0),
            heading: std::f64::consts::FRAC_PI_2,
            vel,
        }];
        sim.scratch.file_blocks();
        sim.may_cross(
            Some(&mut ped),
            &net,
            &leg,
            None,
            &[(center, vel, 6.0)],
            1.2,
            0.0,
        )
    };
    assert!(crossing(-7.2, 0.0).is_ok());
    assert!(crossing(-7.2, 2.0).is_err());
    assert!(crossing(-6.1, 0.0).is_err());
    assert!(crossing(-4.0, 0.0).is_err());
}

#[test]
fn a_red_light_holds_who_starts_midway_too() {
    let t = own_light(vec![(6, 50.0), (0, 50.0)], 60.0);
    assert_eq!(starts(&t, 0.0, 0.0), Err(RED));
    assert_eq!(starts(&t, 8.0, 0.0), Err(RED));
    assert_eq!(starts(&t, 8.0, 500.0), Err(RED));
    // on the road already, or past it
    assert_eq!(starts(&t, 14.0, 0.0), Ok(()));
    assert_eq!(starts(&t, 20.0, 0.0), Ok(()));
}

#[test]
fn nobody_starts_late_in_a_green_however_long_they_waited() {
    let long = |time| own_light(vec![(6, 50.0), (0, 50.0)], time);
    assert_eq!(starts(&long(10.0), 0.0, 0.0), Ok(()));
    assert_eq!(starts(&long(48.0), 0.0, 0.0), Err(GREEN_TOO_SHORT));
    assert_eq!(starts(&long(48.0), 0.0, 500.0), Err(GREEN_TOO_SHORT));
}

#[test]
fn the_last_instant_of_a_green_is_too_late() {
    let t = own_light(vec![(6, 50.0), (0, 50.0)], 50.0 - 1e-9);
    assert_eq!(starts(&t, 0.0, 0.0), Err(GREEN_TOO_SHORT));
}

#[test]
fn a_green_shorter_than_the_walk_is_taken_as_it_comes() {
    // the cars get theirs 40 s after the 8 s of green
    let at = |time| {
        let mut lanes = over_a_street();
        lanes[0].traffic_light = Some((0, 0));
        lanes[1].traffic_light = Some((0, 1));
        let mut t = lit(lanes, Vec::new(), time);
        t.lights[0] = TrafficLightController::new(
            vec![
                vec![(0, 10.0), (6, 8.0), (0, 82.0)],
                vec![(0, 58.0), (6, 42.0)],
            ],
            100.0,
        );
        t.lights[0].time = time;
        t
    };
    assert_eq!(starts(&at(11.0), 0.0, 0.0), Ok(()));
    assert_eq!(starts(&at(16.0), 0.0, 0.0), Err(GREEN_TOO_SHORT));
}

#[test]
fn without_a_light_of_their_own_people_wait_for_the_cars_to_get_red() {
    let street = |time, turn, phases| {
        let mut lanes = over_a_street();
        lanes[1].traffic_light = Some((0, 0));
        lanes[1].turn = turn;
        lit(lanes, phases, time)
    };
    let phases = || vec![(6, 50.0), (0, 50.0)];
    assert_eq!(
        starts(&street(10.0, 0, phases()), 0.0, 0.0),
        Err(CARS_HAVE_GREEN)
    );
    assert_eq!(starts(&street(52.0, 0, phases()), 0.0, 0.0), Ok(()));
    // about to get it again
    assert_eq!(
        starts(&street(95.0, 0, phases()), 0.0, 0.0),
        Err(CARS_HAVE_GREEN)
    );
    // turning traffic gives way, and lights that are off hold nobody
    assert_eq!(starts(&street(10.0, 1, phases()), 0.0, 0.0), Ok(()));
    assert_eq!(
        starts(&street(10.0, 0, vec![(12, 100.0)]), 0.0, 0.0),
        Ok(())
    );
}

#[test]
fn strollers_are_never_put_out_with_a_crossing_before_them() {
    let mut net = Network {
        lanes: over_a_street(),
        ..Default::default()
    };
    net.link(1.5);
    let mut sim = super::stroller_tests::driver(&net, "crossing");
    sim.eye = None;
    sim.center = DVec3::new(-60.0, 15.0, 0.0);
    let mut out = 0;
    for _ in 0..200 {
        sim.people.clear();
        // (each time as when the drive begins: later nobody is put out in view)
        sim.strolling = false;
        sim.populate_on_foot(&Bare::default(), &net, 1.0);
        for p in &sim.people {
            let State::Strolling(walk) = &p.state else {
                continue;
            };
            let leg = walk.legs[0];
            assert!((leg.a < 15.0) == (leg.b < 15.0), "{leg:?}");
            out += 1;
        }
    }
    assert!(out > 100, "{out}");
}
