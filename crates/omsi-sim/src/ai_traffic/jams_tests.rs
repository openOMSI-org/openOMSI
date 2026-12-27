//! Jams that do not clear by themselves.

use super::deadlock::Hold;
use super::jams::HEAD_GIVES_UP;
use super::scenario_tests::{Fixture, add_car, crossroads, street, traffic};
use super::*;

/// A queue of three on one street, the first held by `why`; all have stood `stood` s.
fn queue(f: &Fixture, why: &'static str, stood: f32) -> TrafficSim {
    let net = Network {
        lanes: vec![street(DVec3::ZERO, 0.0, 300.0)],
        ..Default::default()
    };
    let mut t = traffic(f, net);
    let ids = [100.0, 92.0, 84.0].map(|s| add_car(&mut t, f, 0, s, s as u64, Some(0.0)));
    for (k, c) in t.cars.iter_mut().enumerate() {
        c.stopped = stood;
        c.why = (if k == 0 { why } else { "lead" }, 1.0);
        c.lead_car = k.checked_sub(1).map(|k| ids[k]);
    }
    t
}

fn heads(t: &TrafficSim) -> Vec<bool> {
    t.cars.iter().map(|c| c.jam_head && c.gone).collect()
}

fn wait(t: &mut TrafficSim, secs: f32) {
    for _ in 0..(secs / 0.5) as usize {
        t.resolve_waits();
        t.break_jams(0.5);
    }
}

fn eye(pos: DVec3, forward: DVec3) -> viewer::Viewer {
    viewer::Viewer {
        pos,
        forward,
        tan_x: 1.2,
        tan_y: 0.6,
        range: 1000.0,
        min_size: 0.0,
        max_dist: 0.0,
        fov: 1.0,
    }
}

#[test]
fn only_the_car_that_holds_the_queue_gives_up() {
    let f = Fixture::new();
    let mut t = queue(&f, "scenery", 10.0);
    wait(&mut t, HEAD_GIVES_UP - 1.0);
    assert_eq!(heads(&t), [false; 3], "not before its time");
    wait(&mut t, 2.0);
    assert_eq!(heads(&t), [true, false, false]);
}

#[test]
fn a_car_that_waits_its_turn_or_holds_up_nobody_stays() {
    let f = Fixture::new();
    for why in ["yield", "merge", "light", "player", "lead"] {
        let mut t = queue(&f, why, 150.0);
        wait(&mut t, 90.0);
        assert_eq!(heads(&t), [false; 3], "{why}");
    }
    let mut t = queue(&f, "scenery", 150.0);
    t.cars.truncate(1);
    wait(&mut t, 90.0);
    assert_eq!(heads(&t), [false], "alone on the road");
}

#[test]
fn a_queue_that_moves_off_at_a_green_light_stays() {
    let f = Fixture::new();
    let mut t = queue(&f, "light", 10.0);
    t.cars[0].light_hold = true;
    wait(&mut t, 80.0);
    // green: one after the other has nothing to wait for and has not moved yet
    t.cars[0].light_hold = false;
    for k in 0..3 {
        t.cars[k].stopped = 90.0;
        t.cars[k].why = ("", 0.0);
        wait(&mut t, 2.0);
        assert_eq!(heads(&t), [false; 3], "car {k}");
        t.cars[k].stopped = 0.0;
    }
}

#[test]
fn one_car_leaves_a_circle_that_lasts() {
    let f = Fixture::new();
    for hold in [Hold::Body, Hold::Courtesy, Hold::Rule] {
        let mut t = traffic(&f, crossroads(150.0));
        let ids = [0, 1, 2, 3].map(|k| add_car(&mut t, &f, k, 140.0, k as u64, Some(0.0)));
        t.index_of = t.cars.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
        for k in 0..4 {
            t.cars[k].holds = vec![(ids[(k + 1) % 4], hold)];
            t.cars[k].stopped = 90.0 + k as f32;
            t.cars[k].why = ("yield", 1.0);
        }
        // a red light holds one of them: it clears on green
        t.cars[0].light_hold = true;
        t.cars[0].why = ("light", 1.0);
        wait(&mut t, 90.0);
        assert_eq!(heads(&t), [false; 4], "{hold:?}, red");
        t.cars[0].light_hold = false;
        t.cars[0].why = ("yield", 1.0);
        wait(&mut t, HEAD_GIVES_UP - 1.0);
        assert_eq!(heads(&t), [false; 4], "{hold:?}");
        wait(&mut t, 10.0);
        assert_eq!(
            heads(&t),
            [false, false, false, true],
            "{hold:?}: one alone"
        );
    }
}

#[test]
fn another_car_leaves_the_circle_when_a_player_comes_up_to_the_first() {
    let f = Fixture::new();
    let mut t = traffic(&f, crossroads(150.0));
    let ids = [0, 1, 2, 3].map(|k| add_car(&mut t, &f, k, 20.0, k as u64, Some(0.0)));
    t.index_of = t.cars.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    for k in 0..4 {
        t.cars[k].holds = vec![(ids[(k + 1) % 4], Hold::Rule)];
        t.cars[k].stopped = 90.0 + k as f32;
        t.cars[k].why = ("yield", 1.0);
    }
    wait(&mut t, HEAD_GIVES_UP + 1.0);
    assert_eq!(heads(&t), [false, false, false, true]);
    t.viewer = Some(eye(t.cars[3].vehicle.position, DVec3::Y));
    wait(&mut t, 2.0);
    assert_eq!(heads(&t), [false, false, true, false], "in its place");
    t.viewer = None;
    wait(&mut t, 2.0);
    assert_eq!(heads(&t), [false, false, true, false], "still one alone");
}

#[test]
fn a_bus_that_gave_up_leaves_early_only_with_somebody_behind_it() {
    let f = Fixture::new();
    for (cars, leaves) in [(3, true), (1, false)] {
        let mut t = queue(&f, "yield", 95.0);
        t.cars.truncate(cars);
        t.cars[0].bus = Some(Box::new(bus_service::BusService::new(Vec::new())));
        wait(&mut t, 2.0);
        assert!(!t.cars[0].jam_head, "it has not given up");
        t.cars[0].gone = true;
        wait(&mut t, 2.0);
        assert_eq!(t.cars[0].jam_head, leaves, "{cars} vehicles");
    }
}

#[test]
fn it_vanishes_behind_the_players_back_first() {
    let f = Fixture::new();
    let mut t = queue(&f, "scenery", HEAD_GIVES_UP + 1.0);
    wait(&mut t, HEAD_GIVES_UP + 1.0);
    let at = t.cars[0].vehicle.position;
    let look = |t: &mut TrafficSim, from: f64, towards: DVec3| {
        t.viewer = Some(eye(at - DVec3::Y * from, towards));
        t.jam_head_goes(0, 3.0)
    };
    assert!(!look(&mut t, 100.0, DVec3::Y), "in the picture");
    assert!(look(&mut t, 100.0, -DVec3::Y), "behind the player");
    assert!(!look(&mut t, 30.0, -DVec3::Y), "but not right beside");
    t.cars[0].stopped = 125.0;
    assert!(look(&mut t, 100.0, DVec3::Y), "after two minutes in view");
    assert!(!look(&mut t, 30.0, DVec3::Y));
    t.viewer = None;
    assert!(!t.jam_head_goes(1, 3.0), "the queue stays");
}
