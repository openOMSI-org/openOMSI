use super::*;

/// Four cars standing at a crossroads, each holding (`kind`) the next, waited `waits` s.
fn circle_of_four(f: &Fixture, kind: super::super::deadlock::Hold, waits: [f32; 4]) -> TrafficSim {
    let mut t = plain(f, crossroads(150.0));
    let ids: Vec<u64> = (0..4)
        .map(|k| car(&mut t, f, k, 140.0, 0xf1 + k as u64, 0.0))
        .collect();
    t.index_of = t.cars.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    for k in 0..4 {
        let c = t.cars.iter_mut().find(|c| c.id == ids[k]).unwrap();
        c.holds = vec![(ids[(k + 1) % 4], kind)];
        c.state.yield_time = waits[k];
        c.reserved = vec![4 + k];
    }
    t
}

#[test]
fn a_circle_of_cars_giving_way_lets_the_longest_waiter_go_after_eight_seconds() {
    use super::super::deadlock::Hold;
    let f = Fixture::new();
    let mut t = circle_of_four(&f, Hold::Rule, [6.0, 7.5, 5.0, 7.0]);
    t.resolve_waits();
    assert!(
        t.cars.iter().all(|c| c.yield_pass == f32::MIN),
        "let go before eight seconds"
    );
    let mut t = circle_of_four(&f, Hold::Rule, [9.0, 12.5, 8.5, 10.0]);
    t.resolve_waits();
    let going: Vec<usize> = (0..4).filter(|&k| t.cars[k].yield_pass > t.time).collect();
    assert_eq!(going, vec![1], "the longest waiter goes, alone");
    // a body in the circle: nobody is forced
    let mut t = circle_of_four(&f, Hold::Rule, [20.0; 4]);
    t.cars[2].holds[0].1 = Hold::Body;
    t.resolve_waits();
    assert!(t.cars.iter().all(|c| c.yield_pass == f32::MIN));
    // a red light in it: congestion as the law wants it
    let mut t = circle_of_four(&f, Hold::Rule, [20.0; 4]);
    t.cars[0].light_hold = true;
    t.cars[0].why = ("light", 1.0);
    t.resolve_waits();
    assert!(t.cars.iter().all(|c| c.yield_pass == f32::MIN));
    let mut t = circle_of_four(&f, Hold::Rule, [9.0, 12.5, 8.5, 10.0]);
    t.cars[0].light_hold = true;
    t.resolve_waits();
    let going: Vec<usize> = (0..4).filter(|&k| t.cars[k].yield_pass > t.time).collect();
    assert_eq!(going, vec![1]);
}

#[test]
fn stale_claims_are_let_go_but_the_longest_waiters() {
    use super::super::deadlock::Hold;
    let f = Fixture::new();
    let mut t = circle_of_four(&f, Hold::Claim, [3.0, 4.0, 9.0, 1.0]);
    t.resolve_waits();
    let claims: Vec<bool> = t.cars.iter().map(|c| !c.reserved.is_empty()).collect();
    assert_eq!(claims, vec![false, false, true, false]);
}

#[test]
fn a_yield_pass_does_not_go_through_a_body() {
    // the four-car crossroads with every car given a pass: the junction still admits one
    // movement at a time (the bodies and claims in the way hold)
    let f = Fixture::new();
    let mut t = plain(&f, crossroads(150.0));
    for k in 0..4 {
        car(&mut t, &f, k, 130.0, 0x181 + k as u64, 5.0);
    }
    for _ in 0..(30.0 / super::super::fixed_step::SIM_DT) as usize {
        for c in t.cars.iter_mut() {
            c.yield_pass = t.time + 100.0;
        }
        t.tick(super::super::fixed_step::SIM_DT, None);
        let middle: Vec<usize> = t
            .cars
            .iter()
            .filter(|c| {
                (4..8).contains(&c.state.lane)
                    && c.state.s + c.state.front > 9.0
                    && c.state.s - c.state.rear < 15.0
            })
            .map(|c| c.state.lane - 4)
            .collect();
        for a in &middle {
            for b in &middle {
                assert!(
                    a == b || (a + 2) % 4 == *b,
                    "paths {a} and {b} in the middle at once at {:.1} s",
                    t.time
                );
            }
        }
    }
}

/// Of two decided cars a second apart, the one that can no longer stop firmly goes first,
/// whatever their numbers; close in time and both able to stop (or neither), the first
/// there, a tie to the lower number. A car that rolled into its junction gives way to one
/// with the right of way coming too fast to stop for it, not to one far off, slow or
/// giving way itself.
#[test]
fn the_car_that_cannot_stop_goes_first() {
    // the main road's car at 13.7 m/s 12 m off (id 354) and one rolling out at 4 m/s 5 m
    // off (id 254): the main road's goes, from either side
    assert!(!goes_first((1.1, 5.3, 4.1, 254), (0.8, 11.8, 13.7, 354)));
    assert!(goes_first((0.8, 11.8, 13.7, 354), (1.1, 5.3, 4.1, 254)));
    // both able to stop: the tie to the lower number
    assert!(goes_first((1.0, 20.0, 3.0, 1), (1.1, 20.0, 3.0, 2)));
    assert!(!goes_first((1.1, 20.0, 3.0, 2), (1.0, 20.0, 3.0, 1)));
    let mut o = crate::traffic::AiState::new(0, 0.0, 1, &LAWS);
    o.speed = 14.0;
    o.decel = 2.4;
    assert!(too_close_to_pull_out(1.7, 2.6, &o, false, 50.0, 3.0, 4.0));
    assert!(
        !too_close_to_pull_out(1.7, 2.6, &o, true, 50.0, 3.0, 4.0),
        "it gives way itself"
    );
    assert!(
        !too_close_to_pull_out(1.7, 2.6, &o, false, 120.0, 8.0, 4.0),
        "far off"
    );
    assert!(
        !too_close_to_pull_out(5.0, 1.0, &o, false, 50.0, 3.0, 4.0),
        "this one cannot stop any more"
    );
    o.speed = 2.0;
    assert!(
        !too_close_to_pull_out(1.7, 2.6, &o, false, 3.0, 1.0, 4.0),
        "slow enough to stop"
    );
}

#[test]
fn a_driver_letting_in_a_car_that_waits_for_his_queue_takes_his_right_of_way_back() {
    use super::super::deadlock::Hold;
    // car 0 lets car 1 in, car 1 waits for room on its exit held by car 2, car 2 and
    // car 3 queue behind car 0: the one letting in goes, nobody else is pushed
    let f = Fixture::new();
    let mut t = circle_of_four(&f, Hold::Lead, [3.0; 4]);
    t.cars[0].holds[0].1 = Hold::Courtesy;
    t.cars[1].holds[0].1 = Hold::Exit;
    t.cars[2].holds = vec![(t.cars[3].id, Hold::Lead)];
    t.cars[3].holds = vec![(t.cars[0].id, Hold::Lead)];
    t.resolve_waits();
    let going: Vec<usize> = (0..4).filter(|&k| t.cars[k].yield_pass > t.time).collect();
    assert_eq!(going, vec![0]);
}

#[test]
fn a_circle_held_by_the_rules_and_the_cars_that_follow_is_sorted_out() {
    use super::super::deadlock::Hold;
    // car 0 gives way to car 1 by the rules, car 1 follows car 2, car 2 waits for car 3's
    // claim, car 3 follows car 0: no body in anybody's way, nobody ever moved on its own
    let f = Fixture::new();
    let tangled = |stood: f32| {
        let mut t = circle_of_four(&f, Hold::Lead, [9.0, 0.0, 6.0, 0.0]);
        t.cars[0].holds[0].1 = Hold::Rule;
        t.cars[2].holds[0].1 = Hold::Claim;
        for c in t.cars.iter_mut() {
            c.stopped = stood;
        }
        t
    };
    // not before they have all stood eight seconds
    let mut t = tangled(5.0);
    t.resolve_waits();
    assert!(t.cars.iter().all(|c| c.yield_pass == f32::MIN));
    let mut t = tangled(10.0);
    t.resolve_waits();
    let going: Vec<usize> = (0..4).filter(|&k| t.cars[k].yield_pass > t.time).collect();
    assert_eq!(
        going,
        vec![0],
        "the longest waiter held by the rules goes, alone"
    );
    let claims: Vec<bool> = t.cars.iter().map(|c| !c.reserved.is_empty()).collect();
    assert_eq!(
        claims,
        vec![true, false, false, false],
        "the others let their claims go"
    );
    // one of them waits for a body: nobody is forced
    let mut t = tangled(10.0);
    t.cars[1].holds[0].1 = Hold::Body;
    t.resolve_waits();
    assert!(t.cars.iter().all(|c| c.yield_pass == f32::MIN));
}

#[test]
fn a_driver_standing_at_his_line_can_still_stop() {
    // standing 60 cm short of the meeting place: he can (his early claim does not take
    // the right of way), rolling at 3 m/s as close he cannot
    assert!(stops_before(0.0, 0.6));
    assert!(!stops_before(0.0, 0.2));
    assert!(!stops_before(3.0, 0.6));
    assert!(stops_before(3.0, 10.0));
    // of two close in time, the one standing at its line does not go first for it
    assert!(goes_first((1.0, 8.0, 4.0, 9), (1.4, 0.6, 0.0, 1)));
}
