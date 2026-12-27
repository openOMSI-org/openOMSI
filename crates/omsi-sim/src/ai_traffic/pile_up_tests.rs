//! AI cars that run into each other.

use super::body_tests::{Fixture, add_car, car, traffic};
use super::*;
use crate::traffic::LaneBuilder;
use crate::vehicle::DynamicImpact;

/// Two streets that cross at (0, 100) with no word of it in the network: nobody gives way.
fn blind_crossing(f: &Fixture) -> TrafficSim {
    let north = LaneBuilder::arc(DVec3::ZERO, 0.0, 400.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let west = DVec3::new(-100.0, 100.0, 0.0);
    let east = LaneBuilder::arc(west, 90.0, 400.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let net = Network {
        lanes: vec![north, east],
        ..Default::default()
    };
    traffic(f, net)
}

fn deepest(t: &TrafficSim, a: u64, b: u64) -> f64 {
    let [a, b] = [a, b].map(|id| super::pile_up::bodies(car(t, id))[0]);
    -a.separation(&b)
}

#[test]
fn a_car_thrown_into_another_does_not_pass_through_it() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let a = add_car(&mut t, &f, 0, 40.0, 1, Some(0.0));
    let b = add_car(&mut t, &f, 0, 47.0, 2, Some(0.0));
    t.advance(0.02, None);
    let at = car(&t, a).vehicle.position;
    t.player_impacts(vec![DynamicImpact {
        obstacle_id: -2 - a as i64,
        point: at - DVec3::new(0.0, 2.0, -0.5),
        push: DVec3::Y,
        speed: 18.0,
        energy: 90_000.0,
        mass: 12_000.0,
    }]);
    assert_eq!(t.take_accidents(), 1);
    let start = car(&t, b).vehicle.position.y;
    let (mut worst, mut top) = (f64::MIN, 0.0f64);
    for _ in 0..250 {
        t.advance(0.02, None);
        worst = worst.max(deepest(&t, a, b));
        top = top.max(car(&t, b).vehicle.position.z);
    }
    assert!(car(&t, b).body.is_loose(), "the second is hit in its turn");
    assert!(worst < 0.6, "{worst:.2} m into each other");
    assert!(deepest(&t, a, b) < 0.06, "and apart in the end");
    assert!(car(&t, b).vehicle.position.y > start + 1.0);
    assert!(top > 0.02, "it hopped");
    assert_eq!(t.take_accidents(), 0, "one accident, not two");
    assert_eq!(t.clear_accidents(), 2, "the police see to both");
    assert!(!car(&t, a).body.is_loose() && !car(&t, b).body.is_loose());
}

#[test]
fn cars_that_crash_by_themselves_are_nobodys_accident_and_drive_on() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let a = add_car(&mut t, &f, 0, 60.0, 1, Some(10.0));
    let b = add_car(&mut t, &f, 1, 60.0, 2, Some(10.0));
    let mut crashed = None;
    let mut cleared = None;
    for k in 0..4000 {
        t.advance(0.02, None);
        let any = car(&t, a).body.is_loose() || car(&t, b).body.is_loose();
        if any && crashed.is_none() {
            crashed = Some(k);
            assert!(t.is_abandoned(0), "nobody's: it may go unseen");
        }
        if crashed.is_some() && !any {
            cleared = Some(k);
            break;
        }
    }
    let crashed = crashed.expect("they met on the crossing");
    assert!(crashed < 600);
    let stood = 0.02 * (cleared.expect("cleared by itself") - crashed) as f32;
    assert!(stood < 25.0, "{stood} s");
    assert_eq!((t.take_accidents(), t.take_fled()), (0, 0));
    assert!(!t.accident_open());
    let from = [a, b].map(|id| car(&t, id).state.odometer);
    for _ in 0..750 {
        t.advance(0.02, None);
    }
    for (id, from) in [a, b].into_iter().zip(from) {
        assert!(car(&t, id).gone, "it leaves the map once out of sight");
        assert!(car(&t, id).state.odometer > from + 30.0, "and drives on");
    }
}

#[test]
fn a_pile_up_that_goes_on_is_cleared_all_the_same() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let a = add_car(&mut t, &f, 0, 60.0, 1, Some(0.0));
    let b = add_car(&mut t, &f, 0, 64.0, 2, Some(0.0));
    let mut held = 0.0;
    for k in 0..3000 {
        if k % 250 == 0 {
            for c in &mut t.cars {
                c.body.set_loose(true);
            }
            t.book_crash(0, 1);
        }
        t.advance(0.02, None);
        if !car(&t, a).body.is_loose() && !car(&t, b).body.is_loose() {
            break;
        }
        held += 0.02;
    }
    assert!(held < 41.0, "{held} s");
}

#[test]
fn a_wreck_the_player_left_behind_is_abandoned() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let a = add_car(&mut t, &f, 0, 60.0, 1, Some(0.0));
    t.player_impacts(vec![DynamicImpact {
        obstacle_id: -2 - a as i64,
        point: car(&t, a).vehicle.position,
        push: DVec3::Y,
        speed: 8.0,
        energy: 40_000.0,
        mass: 12_000.0,
    }]);
    assert_eq!(t.take_accidents(), 1);
    let at = car(&t, a).vehicle.position;
    let mut player = |y: f64| {
        t.player = Some((at - DVec3::Y * y, 0.0, 6.0, 1.25, 0.0));
        t.is_abandoned(0)
    };
    assert!(!player(100.0), "the player is still there");
    assert!(player(400.0));
    t.leave_scene(0);
    assert_eq!(t.take_fled(), 1);
}

#[test]
fn a_slow_bump_leaves_no_wreck() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let a = add_car(&mut t, &f, 0, 100.0, 1, Some(0.0));
    let b = add_car(&mut t, &f, 1, 97.0, 2, Some(3.0));
    t.cars_hit_cars(0.02);
    assert!(!car(&t, a).body.is_loose() && !car(&t, b).body.is_loose());
    assert_eq!(car(&t, b).state.speed, 0.0);
    assert!(car(&t, a).body.impact_velocity().x > 0.5, "pushed along");
    assert!(car(&t, b).body.impact_velocity().x < -0.5, "thrown back");
    for _ in 0..1500 {
        t.advance(0.02, None);
        assert!(!car(&t, a).body.is_loose(), "and no crash after it");
    }
}

#[test]
fn a_wreck_the_player_hits_is_the_players_accident() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let a = add_car(&mut t, &f, 0, 60.0, 1, Some(10.0));
    let b = add_car(&mut t, &f, 1, 60.0, 2, Some(10.0));
    for _ in 0..600 {
        t.advance(0.02, None);
        if car(&t, a).body.is_loose() {
            break;
        }
    }
    assert!(car(&t, b).body.is_loose());
    t.player_impacts(vec![DynamicImpact {
        obstacle_id: -2 - a as i64,
        point: car(&t, a).vehicle.position,
        push: DVec3::Y,
        speed: 5.0,
        energy: 20_000.0,
        mass: 12_000.0,
    }]);
    assert_eq!(t.take_accidents(), 1);
    assert!(t.accident_open());
    assert_eq!(t.clear_accidents(), 1);
}

#[test]
fn cars_closing_up_in_a_queue_do_not_crash() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let ids = [20.0, 34.0, 48.0].map(|s| add_car(&mut t, &f, 0, s, s as u64, Some(8.0)));
    for _ in 0..1000 {
        t.advance(0.02, None);
        assert!(ids.iter().all(|id| {
            t.cars
                .iter()
                .find(|c| c.id == *id)
                .is_none_or(|c| !c.body.is_loose())
        }));
    }
}

#[test]
fn a_timetable_bus_is_not_lost_in_a_crash() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let bus = add_car(&mut t, &f, 0, 60.0, 1, Some(0.0));
    add_car(&mut t, &f, 0, 64.0, 2, Some(0.0));
    t.cars[0].bus = Some(Box::new(bus_service::BusService::new(Vec::new())));
    for c in &mut t.cars {
        c.body.set_loose(true);
    }
    t.book_crash(0, 1);
    assert!(!t.is_abandoned(0) && t.is_abandoned(1), "it stays");
    for _ in 0..50 * 25 {
        t.cars_hit_cars(0.02);
    }
    assert!(!t.cars[0].body.is_loose() && !t.cars[0].gone, "goes on");
    assert!(t.cars[1].gone);
    // its ground is unloaded
    t.leave_scene(0);
    assert_eq!(t.removed_scheduled, [bus], "sent again");
    t.leave_scene(0);
    assert_eq!(t.removed_scheduled, [bus], "a car has no trip");
}

#[test]
fn a_vehicle_that_is_not_knocked_loose_is_in_no_accident() {
    let f = Fixture::new();
    let mut t = blind_crossing(&f);
    let wreck = add_car(&mut t, &f, 0, 60.0, 1, Some(0.0));
    let tram = add_car(&mut t, &f, 0, 64.0, 2, Some(0.0));
    let car = add_car(&mut t, &f, 0, 68.0, 3, Some(0.0));
    t.cars[0].body.set_loose(true);
    t.accident.by_car.insert(wreck, (accident::LOCAL, 1));
    t.book_crash(0, 1);
    assert!(!t.accident.by_car.contains_key(&tram));
    t.cars[2].body.set_loose(true);
    t.book_crash(1, 2);
    assert!(!t.accident.by_car.contains_key(&car), "nobody's accident");
    for _ in 0..50 * 45 {
        t.cars_hit_cars(0.02);
    }
    assert!(t.cars[2].gone && !t.cars[1].gone && !t.cars[0].gone);
}
