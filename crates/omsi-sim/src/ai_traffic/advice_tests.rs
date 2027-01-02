//! Advice from outside (`advice`): what a driver does with it, and what nobody can talk them into.

use super::advice::{Maneuver, Verdict, Who};
use super::lateral_tests::{Fixture, add_car, any_overlap, car, car_mut, net_of, street, traffic};
use super::*;
use glam::DVec3;

const DT: f32 = super::fixed_step::SIM_DT;

fn run(t: &mut TrafficSim, secs: f32) {
    for _ in 0..(secs / DT) as usize {
        t.tick(DT, None);
    }
}

/// One car at 12 m/s on a long road with `lanes` lanes side by side, the first on the left.
fn driving(f: &Fixture, lanes: usize) -> (TrafficSim, u64) {
    let all = (0..lanes)
        .map(|k| street(k as f64 * 3.5, 0.0, 0.0, 3000.0))
        .collect();
    let beside: Vec<_> = (1..lanes).map(|k| (k - 1, k)).collect();
    let mut t = traffic(f, net_of(all, &beside));
    let id = add_car(&mut t, f, lanes - 1, 100.0, 7, Some(12.0));
    run(&mut t, 4.0);
    (t, id)
}

fn speed(t: &TrafficSim, id: u64) -> f32 {
    car(t, id).unwrap().state.speed
}

#[test]
fn a_driver_slows_down_gently_and_goes_on_when_the_advice_runs_out() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 1);
    let before = speed(&t, id);
    assert_eq!(t.advise(id, Maneuver::SlowDown), Verdict::Taken);
    let mut hardest = 0.0f32;
    for _ in 0..(5.0 / DT) as usize {
        t.tick(DT, None);
        hardest = hardest.min(car(&t, id).unwrap().state.acc);
    }
    let slow = speed(&t, id);
    assert!(slow < before * 0.8 && slow > 3.0, "{before} -> {slow}");
    let st = &car(&t, id).unwrap().state;
    assert!(hardest >= -st.ordinary_brake, "{hardest}");
    run(&mut t, 25.0);
    assert!(speed(&t, id) > before * 0.9);
    assert_eq!(t.advice.of(id, t.time), None);
}

#[test]
fn nobody_brakes_or_stands_on_a_free_road() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 1);
    let milder = Verdict::Softened(Maneuver::SlowDown);
    assert_eq!(t.advise(id, Maneuver::Brake), milder);
    assert_eq!(t.advise(id, Maneuver::Wait), milder);
    for _ in 0..40 {
        t.advise(id, Maneuver::Wait);
        run(&mut t, 1.0);
        assert!(speed(&t, id) > 2.0, "{}", speed(&t, id));
    }
}

#[test]
fn slowing_down_again_and_again_brings_nobody_to_a_crawl() {
    let f = Fixture::new();
    for (limit, least) in [(50.0, 0.55), (100.0, 0.75)] {
        let (mut t, id) = driving(&f, 2);
        for lane in &mut t.net.lanes {
            lane.speed_limit_kmh = Some(limit);
        }
        run(&mut t, 40.0);
        let free = speed(&t, id) * 3.6;
        for _ in 0..13 {
            assert_eq!(t.advise(id, Maneuver::SlowDown), Verdict::Taken);
            run(&mut t, 4.0);
            let now = speed(&t, id) * 3.6;
            assert!(
                now > free * least && now < free * 0.9,
                "{limit}: {free} -> {now}"
            );
        }
    }
}

#[test]
fn a_driver_told_to_wait_is_not_told_so_again_soon_whatever_is_said_between() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 1);
    let mut waits = Vec::new();
    for _ in 0..12 {
        let c = car_mut(&mut t, id);
        c.state.speed = 0.0;
        c.yielding = true;
        if t.advise(id, Maneuver::Wait) == Verdict::Taken {
            waits.push(t.time);
        }
        t.time += 4.0;
    }
    assert_eq!(waits.len(), 2, "{waits:?}");
    assert!(waits[1] - waits[0] >= 20.0);
}

#[test]
fn a_brisk_driver_keeps_the_limit_and_the_gap() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 1);
    let limit = t.sights(DVec3::ZERO, 1.0, 1);
    assert!(limit.is_empty());
    let free = car(&t, id).unwrap();
    let most = free.state.lane_speed(&t.net.lanes[free.state.lane]) + 0.3;
    assert_eq!(t.advise(id, Maneuver::SpeedUp), Verdict::Taken);
    for _ in 0..500 {
        t.tick(DT, None);
        assert!(speed(&t, id) <= most);
    }
    let s = car(&t, id).unwrap().state.s;
    let slow = add_car(&mut t, &f, 0, s + 25.0, 9, Some(5.0));
    car_mut(&mut t, slow).state.max_speed_kmh = 18.0;
    let refused = t.advise(id, Maneuver::SpeedUp);
    assert!(matches!(refused, Verdict::Refused(_)), "{refused:?}");
    run(&mut t, 20.0);
    assert_eq!(any_overlap(&t, 0.0), None);
}

#[test]
fn a_lane_change_is_made_only_into_an_open_and_free_lane() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 2);
    let refused = t.advise(id, Maneuver::ChangeRight);
    assert!(matches!(refused, Verdict::Refused(_)));
    let s = car(&t, id).unwrap().state.s;
    let v = speed(&t, id);
    let blocker = add_car(&mut t, &f, 0, s + 2.0, 9, Some(v));
    car_mut(&mut t, blocker).state.desire = car(&t, id).unwrap().state.desire;
    assert_eq!(t.advise(id, Maneuver::ChangeLeft), Verdict::Taken);
    run(&mut t, 6.0);
    assert_eq!(
        car(&t, id).unwrap().state.lane,
        1,
        "the lane beside is taken"
    );
    assert_eq!(any_overlap(&t, 0.0), None);

    let (mut t, id) = driving(&f, 2);
    assert_eq!(t.advise(id, Maneuver::ChangeLeft), Verdict::Taken);
    run(&mut t, 10.0);
    assert_eq!(car(&t, id).unwrap().state.lane, 0);
}

#[test]
fn what_a_driver_sees_ahead_is_measured() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 1);
    let place = car(&t, id).unwrap().vehicle.position;
    assert!(t.sights(place, 200.0, 8).is_empty());
    let s = car(&t, id).unwrap().state.s;
    let other = add_car(&mut t, &f, 0, s + 20.0, 9, Some(1.0));
    car_mut(&mut t, other).state.max_speed_kmh = 4.0;
    run(&mut t, 0.2);
    let seen = t.sights(place, 200.0, 8);
    assert_eq!(seen[0].id, id);
    let ahead = seen[0].ahead.unwrap();
    assert!(ahead.who == Who::Car && ahead.gap > 5.0 && ahead.gap < 20.0);
    assert_eq!(t.sights(place, 200.0, 0).len(), 0);
    assert!(t.sights(place + DVec3::X * 900.0, 200.0, 8).is_empty());
}

#[test]
fn the_cars_of_a_host_and_cars_that_are_gone_take_no_advice() {
    let f = Fixture::new();
    let (mut t, id) = driving(&f, 1);
    assert!(matches!(
        t.advise(id + 99, Maneuver::SlowDown),
        Verdict::Refused(_)
    ));
    t.mirror = true;
    assert!(matches!(
        t.advise(id, Maneuver::SlowDown),
        Verdict::Refused(_)
    ));
    assert_eq!(t.advice.refused, 2);
}

#[test]
fn any_advice_at_any_time_makes_no_accident() {
    use Maneuver::*;
    let f = Fixture::new();
    let all = [
        KeepOn,
        SpeedUp,
        SlowDown,
        Brake,
        Wait,
        GiveWay,
        ChangeLeft,
        ChangeRight,
    ];
    for seed in 1..=4u64 {
        let lanes = (0..2)
            .map(|k| street(k as f64 * 3.5, 0.0, 0.0, 3000.0))
            .collect();
        let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
        let ids: Vec<u64> = (0..10)
            .map(|k| {
                let s = 100.0 + (k / 2) as f32 * 30.0 + (k % 2) as f32 * 13.0;
                add_car(&mut t, &f, k % 2, s, seed * 100 + k as u64, Some(10.0))
            })
            .collect();
        let mut dice = seed;
        for _ in 0..240 {
            dice = dice
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let (who, what) = ((dice >> 33) as usize, (dice >> 45) as usize);
            t.advise(ids[who % ids.len()], all[what % all.len()]);
            run(&mut t, 0.25);
            assert_eq!(any_overlap(&t, 0.05), None, "seed {seed}");
        }
        assert!(t.advice.taken > 20);
    }
}
