//! The police car called to an accident, headless (`police`).

use super::police::STAY;
use super::scenario_tests::{Fixture, add_car, street, traffic};
use super::*;
use crate::vehicle::DynamicImpact;

const DT: f32 = 0.05;

/// Three streets end to end, a car knocked loose 200 m into the last.
fn accident(f: &Fixture) -> (TrafficSim, u64) {
    let lanes = (0..3)
        .map(|k| street(DVec3::new(0.0, 400.0 * k as f64, 0.0), 0.0, 400.0))
        .collect();
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    let mut t = traffic(f, net);
    t.police.available = true;
    let id = add_car(&mut t, f, 2, 200.0, 42, Some(8.0));
    run(&mut t, 0.5);
    let at = get(&t, id).vehicle.position;
    t.player_impacts(vec![DynamicImpact {
        obstacle_id: -2 - id as i64,
        point: at + DVec3::new(-1.0, 1.5, 0.5),
        push: DVec3::new(1.0, 0.0, 0.0),
        speed: 8.0,
        energy: 60_000.0,
        mass: 12_000.0,
    }]);
    run(&mut t, 3.0);
    assert!(get(&t, id).body.is_loose());
    (t, id)
}

fn run(t: &mut TrafficSim, secs: f32) {
    for _ in 0..(secs / DT) as usize {
        t.tick(DT, None);
    }
}

fn get(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars.iter().find(|c| c.id == id).expect("on the road")
}

fn send(t: &mut TrafficSim, f: &Fixture) -> u64 {
    let k = t.police.waiting()[0];
    let way = t.police_ways(k).next().expect("a way there");
    let police = add_car(t, f, way.route[0], way.s, 7, None);
    t.police_sent(k, police, way);
    police
}

#[test]
fn the_police_come_stop_short_of_the_scene_and_clear_it_when_done() {
    let f = Fixture::new();
    let (mut t, hit) = accident(&f);
    assert_eq!(t.clear_accidents(), 1);
    assert!(!t.accident_open(), "the call is made");
    assert!(t.police.coming());
    let police = send(&mut t, &f);
    assert!(emergency::active(get(&t, police)));
    assert!(t.police.on_call(police), "the population keeps it");
    assert!(t.police.on_duty().eq([(police, true)]), "siren on");

    let mut arrived = false;
    for _ in 0..(120.0 / DT) as usize {
        t.tick(DT, None);
        if t.police.take_arrived() {
            arrived = true;
            break;
        }
        assert!(get(&t, hit).body.is_loose(), "it waits for the police");
    }
    assert!(arrived);
    let c = get(&t, police);
    let gap = (c.vehicle.position - get(&t, hit).vehicle.position).length();
    assert!((8.0..40.0).contains(&gap), "{gap:.1} m from the scene");
    assert!(!emergency::active(c), "siren off");
    assert!(t.police.on_duty().eq([(police, false)]), "blue light on");

    run(&mut t, STAY - 5.0);
    let c = get(&t, police);
    assert!(c.state.speed < 0.1 && c.state.hazards);
    assert!(get(&t, hit).body.is_loose());

    let s = get(&t, police).vehicle.position.y;
    run(&mut t, 20.0);
    assert!(t.cars.iter().all(|c| !c.body.is_loose()), "cleared");
    assert!(!t.police.on_call(police) && t.police.on_duty().next().is_none());
    assert!(
        (t.cars.iter().find(|c| c.id == police))
            .is_none_or(|c| c.vehicle.position.y > s + 5.0 && !c.state.hazards),
        "it drives off"
    );
    assert_eq!(t.take_fled(), 0);
}

#[test]
fn it_stops_behind_the_players_bus() {
    let f = Fixture::new();
    let (mut t, _) = accident(&f);
    let bus = Some((DVec3::new(0.0, 985.0, 0.0), 0.0, 6.0, 1.25, 0.0));
    t.tick(DT, bus);
    t.clear_accidents();
    let police = send(&mut t, &f);
    for _ in 0..(90.0 / DT) as usize {
        t.tick(DT, bus);
        if t.police.take_arrived() {
            let y = get(&t, police).vehicle.position.y;
            assert!((940.0..975.0).contains(&y), "at {y:.1}");
            return;
        }
    }
    panic!("it never arrived");
}

#[test]
fn an_accident_no_police_car_can_reach_is_cleared_all_the_same() {
    let f = Fixture::new();
    let (mut t, hit) = accident(&f);
    t.clear_accidents();
    run(&mut t, 5.0);
    assert!(get(&t, hit).body.is_loose());
    run(&mut t, 5.0);
    assert!(t.cars.iter().all(|c| !c.body.is_loose()));
    assert!(t.police.take_arrived(), "the player is told");

    let (mut t, hit) = accident(&f);
    t.clear_accidents();
    let police = send(&mut t, &f);
    t.take_off_id(police, control::Removal::Unloaded);
    run(&mut t, 0.2);
    assert!(!get(&t, hit).body.is_loose(), "its car is gone");
}

#[test]
fn leaving_after_the_call_is_not_fleeing() {
    let f = Fixture::new();
    let (mut t, hit) = accident(&f);
    t.clear_accidents();
    let i = t.cars.iter().position(|c| c.id == hit).unwrap();
    t.leave_scene(i);
    assert_eq!(t.take_fled(), 0);
}

#[test]
fn they_come_over_streets_laid_as_invisible_lanes() {
    let f = Fixture::new();
    let (mut t, _) = accident(&f);
    for l in &mut t.net.lanes {
        l.invisible = true;
    }
    t.clear_accidents();
    assert!(t.police_ways(0).next().is_some());
}

#[test]
fn a_car_that_runs_into_a_wreck_waits_for_the_police_as_well() {
    let f = Fixture::new();
    let (mut t, hit) = accident(&f);
    assert_eq!(t.clear_accidents(), 1);
    let police = send(&mut t, &f);
    let other = add_car(&mut t, &f, 1, 100.0, 9, Some(0.0));
    let index = |t: &TrafficSim, id: u64| t.cars.iter().position(|c| c.id == id).unwrap();
    let (h, o, p) = (index(&t, hit), index(&t, other), index(&t, police));
    t.cars[o].body.set_loose(true);
    t.book_crash(h, o);
    assert!(t.police.attends(other));
    // the police car itself is hit on the way: it drives on, and is no part of the accident
    t.cars[p].body.set_loose(true);
    t.book_crash(p, o);
    assert!(!t.police.attends(police));
    for _ in 0..50 * 45 {
        t.cars_hit_cars(0.02);
    }
    assert!(!get(&t, police).body.is_loose());
    assert!(get(&t, hit).body.is_loose() && get(&t, other).body.is_loose());
    assert!(!get(&t, hit).gone, "kept until the police are done");
}

#[test]
fn a_guest_is_told_of_its_own_call_only_and_shown_the_nearest_police() {
    let f = Fixture::new();
    let net = Network {
        lanes: vec![street(DVec3::ZERO, 0.0, 400.0)],
        ..Default::default()
    };
    let mut t = traffic(&f, net);
    t.mirror = true;
    t.police.available = true;
    let cars: Vec<u64> = (0..5)
        .map(|k| add_car(&mut t, &f, 0, 20.0 + 60.0 * k as f32, 7, None))
        .collect();
    let (other, ours) = (cars[0], cars[1]);
    let var = |t: &TrafficSim, id, n: &str| get(t, id).vehicle.var(n).unwrap_or(0.0);
    for &id in &cars {
        let c = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        c.vehicle.set_engine_var("TrafficPriority", 0.0);
    }

    t.police_from_host(vec![(other, true)], DVec3::ZERO);
    assert!(!t.police.coming(), "somebody else's");
    assert!(t.police.drives_to_call(other));
    assert_eq!(var(&t, other, "TrafficPriority"), 1.0);

    t.police_asked();
    assert!(t.police.coming());
    t.police_from_host(vec![(other, true), (ours, true)], DVec3::ZERO);
    t.police_from_host(vec![(other, false), (ours, true)], DVec3::ZERO);
    assert!(t.police.coming());
    assert_eq!(var(&t, other, "TrafficPriority"), 0.0);
    t.police_from_host(vec![(ours, false)], DVec3::ZERO);
    assert!(!t.police.coming(), "it is there");

    t.police_asked();
    t.time += 20.0;
    t.police_from_host(vec![], DVec3::ZERO);
    assert!(!t.police.coming(), "the host sent none");

    let all = cars.iter().rev().map(|&id| (id, true)).collect();
    t.police_from_host(all, DVec3::ZERO);
    let shown: Vec<u64> = t.police.on_duty().map(|c| c.0).collect();
    assert_eq!(shown, cars[..3], "a few, the nearest");
}

#[test]
fn a_call_does_not_run_out_while_the_police_car_is_read() {
    let f = Fixture::new();
    let (mut t, hit) = accident(&f);
    assert_eq!(t.clear_accidents(), 1);
    t.police.reading = true;
    run(&mut t, 30.0);
    assert!(get(&t, hit).body.is_loose() && !t.police.waiting().is_empty());
    t.police.reading = false;
    run(&mut t, 7.0);
    let police = send(&mut t, &f);
    assert!(t.police.on_call(police));
}
