//! The autopilot on a road of its own: a simple bus that does what the pedals and the wheel
//! say.

use super::autopilot::{Autopilot, Bus, Drive, Due, Over, slow_to};
use super::lateral_tests::{Fixture, add_car, net_of, traffic};
use super::*;
use crate::traffic::{Lane, LaneBuilder};

const DT: f32 = 0.05;

fn road(x: f64, y: f64, heading: f64, length: f64, radius: f64) -> Lane {
    LaneBuilder::arc(
        DVec3::new(x, y, 0.0),
        heading,
        length,
        radius,
        0.0,
        LaneKind::Street,
        3.5,
    )
}

/// 300 m north, a right-hand bend of 25 m radius, 300 m east.
fn way_round_a_bend() -> Network {
    let bend = 25.0 * std::f64::consts::FRAC_PI_2;
    net_of(
        vec![
            road(0.0, 0.0, 0.0, 300.0, 0.0),
            road(0.0, 300.0, 0.0, bend, 25.0),
            road(25.0, 325.0, 90.0, 300.0, 0.0),
        ],
        &[],
    )
}

fn bus_at(y: f64) -> Bus {
    Bus {
        position: DVec3::new(0.0, y, 0.0),
        heading: 0.0,
        speed: 0.0,
        front: 6.0,
        rear: 6.0,
        half_width: 1.25,
        pivot: -3.0,
        wheelbase: 6.0,
        lock: 0.12,
        steering: 0.0,
        doors_open: false,
        key_doors_open: false,
        released: None,
        ramp_out: false,
    }
}

/// The bus's own part: speed, heading and doors.
fn drive(b: &mut Bus, d: &Drive) {
    b.steering = d.steering;
    let a = d.throttle * 1.3 - d.brake * 6.0 - 0.05;
    b.speed = (b.speed + a * DT).max(0.0);
    let h = b.heading.to_radians();
    let fwd = DVec3::new(h.sin(), h.cos(), 0.0);
    let pivot = b.position + fwd * b.pivot as f64 + fwd * (b.speed * DT) as f64;
    let angle = d.steering * (b.lock * b.wheelbase).atan();
    let turn = (angle.tan() / b.wheelbase * b.speed * DT) as f64;
    b.heading += turn.to_degrees();
    let h = b.heading.to_radians();
    b.position = pivot - DVec3::new(h.sin(), h.cos(), 0.0) * b.pivot as f64;
    if d.door_key {
        assert!(b.speed < 0.3, "the doors open at {} m/s", b.speed);
        // (with a release that is off the key does nothing)
        if b.released != Some(false) {
            b.doors_open = !b.doors_open;
            b.key_doors_open = b.doors_open;
        }
    }
    if d.release_key {
        b.released = b.released.map(|on| !on);
    }
}

fn due_at(position: DVec3, last: bool) -> Due {
    Due {
        call: (0, 1),
        position,
        side: 0,
        last,
        leaves_in: -1.0,
        busy: false,
    }
}

#[test]
fn it_keeps_to_its_lane_round_a_bend() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(20.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let mut fastest = 0.0f32;
    let mut over = None;
    for _ in 0..(150.0 / DT) as usize {
        let d = match a.step(&t, &b, None, DT) {
            Ok(d) => d,
            Err(o) => {
                over = Some(o);
                break;
            }
        };
        drive(&mut b, &d);
        fastest = fastest.max(b.speed);
        let off = (0..3)
            .filter_map(|l| t.net.lanes[l].nearest_point(b.position))
            .map(|n| n.1)
            .fold(f64::MAX, f64::min);
        assert!(off < 1.5, "{off:.1} m off its lane at {:?}", b.position);
    }
    assert!(fastest > 8.0, "never faster than {fastest} m/s");
    assert!(b.position.x > 60.0, "it only got to {:?}", b.position);
    // the lanes end: it stops there, and hands the bus back when no more come
    assert_eq!(over, Some(Over::Lost));
    assert!(b.speed < 0.3 && b.position.x < 325.0, "{b:?}");
}

#[test]
fn it_drives_from_a_stand_outside_the_track_to_the_first_call() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(265.0);
    let mut a = Autopilot::new(vec![2]);
    let mut due = due_at(DVec3::new(70.0, 322.5, 0.0), false);
    due.call = (0, 0);
    for _ in 0..(90.0 / DT) as usize {
        let d = a
            .step(&t, &b, Some(&due), DT)
            .expect("the stand joins the track");
        drive(&mut b, &d);
        if b.doors_open {
            assert!((b.position.x + b.front as f64 - due.position.x).abs() < 4.0);
            return;
        }
    }
    panic!("missed the first call");
}

#[test]
fn it_calls_at_a_stop_and_goes_on() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(20.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let mut due = due_at(DVec3::new(2.5, 200.0, 0.0), false);
    let (mut opened, mut left) = (None, None);
    for k in 0..(120.0 / DT) as usize {
        let secs = k as f32 * DT;
        // somebody takes their time
        due.busy = opened.is_some_and(|o| secs - o < 15.0);
        let d = a.step(&t, &b, Some(&due), DT).expect("it is on its way");
        drive(&mut b, &d);
        if b.doors_open && opened.is_none() {
            opened = Some(secs);
            let front = b.position.y + b.front as f64;
            assert!((front - 200.0).abs() < 4.0, "it stops at {front:.1} m");
        }
        if b.doors_open {
            assert!(b.speed < 0.1, "it rolls with the doors open");
        }
        if opened.is_some() && !b.doors_open && left.is_none() {
            left = Some(secs);
        }
    }
    let (opened, left) = (opened.expect("no doors"), left.expect("it never shut them"));
    assert!(left - opened > 14.0, "it left somebody standing");
    assert!(
        b.position.y > 230.0 || b.position.x > 10.0,
        "it is still there"
    );
}

#[test]
fn it_works_the_door_release_and_gives_up_on_doors_that_do_not_open() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let due = due_at(DVec3::new(2.5, 200.0, 0.0), false);
    let mut b = bus_at(170.0);
    b.released = Some(false);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let mut opened = false;
    for _ in 0..(90.0 / DT) as usize {
        let d = a.step(&t, &b, Some(&due), DT).expect("it is on its way");
        drive(&mut b, &d);
        opened |= b.doors_open;
        if b.doors_open || b.released == Some(true) {
            assert!(b.speed < 0.1, "it rolls with the doors released");
        }
    }
    assert!(opened, "the doors never opened");
    assert_eq!((b.doors_open, b.released), (false, Some(false)));
    assert!(b.position.y > 230.0 || b.position.x > 10.0, "{b:?}");

    // the doors do not do what the key says
    let mut b = bus_at(170.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let mut over = None;
    for _ in 0..(120.0 / DT) as usize {
        match a.step(&t, &b, Some(&due), DT) {
            Ok(d) => drive(
                &mut b,
                &Drive {
                    door_key: false,
                    ..d
                },
            ),
            Err(o) => {
                over = Some(o);
                break;
            }
        }
    }
    assert_eq!(over, Some(Over::Doors));
}

#[test]
fn it_hands_the_bus_back_at_the_last_stop_and_off_its_way() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(120.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let due = due_at(DVec3::new(2.5, 200.0, 0.0), true);
    let mut over = None;
    for _ in 0..(60.0 / DT) as usize {
        match a.step(&t, &b, Some(&due), DT) {
            Ok(d) => drive(&mut b, &d),
            Err(o) => {
                over = Some(o);
                break;
            }
        }
    }
    assert_eq!(over, Some(Over::Arrived));
    assert!(b.speed < 0.1 && b.doors_open);

    b.position.x = 40.0;
    let mut a = Autopilot::new(vec![0, 1, 2]);
    assert_eq!(a.step(&t, &b, None, DT), Err(Over::Lost));
    let mut a = Autopilot::new(Vec::new());
    assert_eq!(a.step(&t, &bus_at(20.0), None, DT), Err(Over::Lost));
}

#[test]
fn it_stops_behind_a_standing_car_and_for_somebody_on_the_road() {
    let f = Fixture::new();
    for person in [false, true] {
        let mut t = traffic(&f, way_round_a_bend());
        if person {
            t.people
                .push((DVec3::new(0.3, 200.0, 0.0), DVec2::ZERO, false));
        } else {
            add_car(&mut t, &f, 0, 200.0, 0xa1, Some(0.0));
        }
        let mut b = bus_at(20.0);
        let mut a = Autopilot::new(vec![0, 1, 2]);
        for _ in 0..(60.0 / DT) as usize {
            let d = a.step(&t, &b, None, DT).expect("it is on its way");
            drive(&mut b, &d);
        }
        let front = b.position.y + b.front as f64;
        assert!(b.speed < 0.2, "person {person}: still at {} m/s", b.speed);
        assert!(
            (175.0..198.5).contains(&front),
            "person {person}: it stands at {front:.1} m"
        );
    }
}

#[test]
fn it_changes_lanes_where_its_way_does_and_not_into_a_car() {
    let f = Fixture::new();
    for beside in [false, true] {
        let lanes = vec![
            road(0.0, 0.0, 0.0, 300.0, 0.0),
            road(3.5, 0.0, 0.0, 300.0, 0.0),
            road(3.5, 300.0, 0.0, 300.0, 0.0),
        ];
        let mut t = traffic(&f, net_of(lanes, &[]));
        if beside {
            add_car(&mut t, &f, 1, 20.0, 0xa1, Some(0.0));
        }
        let mut b = bus_at(20.0);
        let mut a = Autopilot::new(vec![0, 1, 2]);
        let (mut told, mut aside) = (0, 0.0f64);
        for _ in 0..(50.0 / DT) as usize {
            let d = a.step(&t, &b, None, DT).expect("it is on its way");
            told = told.max(d.indicator);
            let was = b.position.x;
            drive(&mut b, &d);
            aside = aside.max((b.position.x - was).abs() / DT as f64);
            if beside && b.position.y < 28.0 {
                assert!(b.position.x < 0.6, "into the car: {:?}", b.position);
            }
        }
        assert!(
            (b.position.x - 3.5).abs() < 0.5,
            "{beside}: {:?}",
            b.position
        );
        assert!(b.position.y > 320.0, "{beside}: {:?}", b.position);
        assert_eq!(told, 2, "it shows where it goes");
        assert!(aside < 2.5, "{aside:.1} m/s to the side");
    }
}

#[test]
fn it_goes_in_behind_the_one_at_the_stop_and_calls_there_after_it() {
    // (the lane of the stop beside it all along, or beginning just before the stop)
    for start in [0.0, 100.0, 110.0] {
        goes_in_behind(start);
    }
}

fn goes_in_behind(start: f64) {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(3.5, start, 0.0, 200.0 - start, 0.0),
        road(3.5, 200.0, 0.0, 300.0, 0.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    add_car(&mut t, &f, 1, 130.0 - start as f32, 0xa1, Some(0.0));
    let mut b = bus_at(60.0);
    b.speed = 8.0;
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let due = due_at(DVec3::new(6.0, 150.0, 0.0), false);
    let mut opened = false;
    for k in 0..(120.0 / DT) as usize {
        if k as f32 * DT > 30.0 {
            t.cars.clear();
        } else {
            let front = b.position.y + b.front as f64;
            assert!(front < 128.0, "{start}: beside it, at {:?}", b.position);
        }
        let d = a.step(&t, &b, Some(&due), DT);
        let d = d.unwrap_or_else(|o| panic!("{start}: {o:?} at {:?}", b.position));
        drive(&mut b, &d);
        // (well on its way again: its road ends further on)
        if b.position.y > 260.0 {
            break;
        }
        if b.doors_open && !opened {
            opened = true;
            let front = b.position.y + b.front as f64;
            assert!((front - 150.0).abs() < 4.0, "it stops at {front:.1} m");
            assert!(b.position.x > 2.0, "on the other lane: {:?}", b.position);
        }
    }
    assert!(opened && !b.doors_open, "{start}");
    let got = b.position;
    assert!(got.y > 250.0, "{start}: it only got to {got:?}");
}

/// Beside one that stands at the stop: it creeps past along its own lane and does not turn
/// towards it before there is room.
#[test]
fn it_does_not_turn_towards_who_stands_beside_it() {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(3.5, 100.0, 0.0, 100.0, 0.0),
        road(3.5, 200.0, 0.0, 300.0, 0.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    add_car(&mut t, &f, 1, 1.0, 0xa1, Some(0.0));
    let mut b = bus_at(95.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    for _ in 0..(150.0 / DT) as usize {
        let d = a.step(&t, &b, None, DT);
        let d = d.unwrap_or_else(|o| panic!("{o:?} at {:?}", b.position));
        drive(&mut b, &d);
        let past = b.position.y - b.rear as f64 > 103.0;
        assert!(
            past || (b.heading.abs() < 1.0 && b.position.x < 0.3),
            "{:.1} degrees towards it at {:?}",
            b.heading,
            b.position
        );
        if b.position.y > 260.0 {
            break;
        }
    }
    let got = b.position;
    assert!(got.y > 250.0, "it only got to {got:?}");
}

/// Nearly at the stop, but not yet over on its lane, with nobody in the way: it goes on a
/// little past, onto that lane, and does not stand there waiting for a gap.
#[test]
fn it_gets_onto_the_lane_of_its_stop_before_it_opens_the_doors() {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(3.5, 0.0, 0.0, 200.0, 0.0),
        road(3.5, 200.0, 0.0, 300.0, 0.0),
    ];
    let t = traffic(&f, net_of(lanes, &[]));
    let due = due_at(DVec3::new(6.0, 102.0, 0.0), false);
    let mut b = bus_at(88.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let mut opened = None;
    for k in 0..(60.0 / DT) as usize {
        let d = a.step(&t, &b, Some(&due), DT).expect("it is on its way");
        drive(&mut b, &d);
        if b.doors_open && opened.is_none() {
            opened = Some(k as f32 * DT);
            let at = b.position;
            assert!(at.x > 1.7 && at.y < 109.0, "it opens the doors at {at:?}");
        }
    }
    let opened = opened.expect("the doors never opened");
    assert!(opened < 15.0, "the doors opened after {opened:.0} s");
    assert!(b.position.y > 150.0, "it is still at {:?}", b.position);
}

/// Behind the stop its way goes over to the lane further out: that one is not waited for.
#[test]
fn it_calls_at_a_stop_before_a_lane_change_away_from_it() {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(-3.5, 0.0, 0.0, 200.0, 0.0),
        road(-3.5, 200.0, 0.0, 300.0, 0.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    add_car(&mut t, &f, 1, 95.0, 0xa1, Some(0.0));
    let due = due_at(DVec3::new(2.5, 102.0, 0.0), false);
    let mut b = bus_at(95.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let opened = (0..(20.0 / DT) as usize).find(|_| {
        let d = a.step(&t, &b, Some(&due), DT).expect("it is on its way");
        drive(&mut b, &d);
        b.doors_open
    });
    let secs = opened.expect("the doors never opened") as f32 * DT;
    assert!(secs < 10.0, "the doors opened after {secs:.0} s");
    assert!(
        b.position.x.abs() < 0.5,
        "it opens them at {:?}",
        b.position
    );
}

#[test]
fn it_goes_on_after_a_lane_change_it_missed() {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(3.5, 0.0, 0.0, 100.0, 0.0),
        road(0.0, 200.0, 0.0, 300.0, 0.0),
    ];
    let t = traffic(&f, net_of(lanes, &[]));
    let mut b = bus_at(99.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    for _ in 0..(60.0 / DT) as usize {
        let d = a.step(&t, &b, None, DT).expect("it is on its way");
        drive(&mut b, &d);
    }
    assert!(b.position.y > 300.0, "it only got to {:?}", b.position);
}

#[test]
fn braking_distances() {
    assert_eq!(slow_to(0.0, 0.0, 1.0), 0.0);
    assert!((slow_to(0.0, 50.0, 1.0) - 10.0).abs() < 1e-4);
    assert!((slow_to(6.0, 32.0, 1.0) - 10.0).abs() < 1e-4);
}

/// In reverse gear its throttle would only make the bus faster; uphill it may roll back a
/// little as it pulls away.
#[test]
fn it_hands_back_a_bus_that_rolls_backwards() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(100.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    b.speed = -0.4;
    assert!(a.step(&t, &b, None, DT).is_ok());
    b.speed = -1.5;
    assert_eq!(a.step(&t, &b, None, DT), Err(Over::Backwards));
}

/// Online, on a computer that only shows the host's traffic, the other players' buses are in
/// its way as well; the bus's own rear section is not.
#[test]
fn it_stops_behind_another_players_bus_on_a_client() {
    let f = Fixture::new();
    let mut t = traffic(&f, way_round_a_bend());
    t.mirror = true;
    let mut b = bus_at(20.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    for _ in 0..(60.0 / DT) as usize {
        let part = |y: f64| (DVec3::new(0.0, y, 0.0), 0.0, 6.0, 1.25, 0.0);
        t.others = vec![(7, part(206.0)), (0xFFFF_0001, part(b.position.y - 11.0))];
        t.tick(DT, None);
        let d = a.step(&t, &b, None, DT).expect("it is on its way");
        drive(&mut b, &d);
        assert!(b.position.y + (b.front as f64) < 200.0, "it drives into it");
    }
    assert!(b.position.y > 170.0, "it only got to {:?}", b.position);
}

/// The lane it changes onto begins as a new piece just in front of a standing vehicle, which
/// is on the piece before: it does not pull in across its bonnet.
#[test]
fn it_sees_who_stands_just_before_the_lane_it_changes_onto() {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(3.5, 0.0, 0.0, 120.0, 0.0),
        road(3.5, 120.0, 0.0, 80.0, 0.0),
        road(3.5, 200.0, 0.0, 300.0, 0.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    add_car(&mut t, &f, 1, 113.0, 0xa1, Some(0.0));
    let mut b = bus_at(40.0);
    b.speed = 8.0;
    let mut a = Autopilot::new(vec![0, 2, 3]);
    for _ in 0..(120.0 / DT) as usize {
        let d = a.step(&t, &b, None, DT);
        let d = d.unwrap_or_else(|o| panic!("{o:?} at {:?}", b.position));
        drive(&mut b, &d);
        let rear = b.position.y - b.rear as f64;
        assert!(
            rear > 115.0 || b.position.x < 0.8,
            "across its bonnet: {:?}",
            b.position
        );
        if b.position.y > 260.0 {
            break;
        }
    }
    let got = b.position;
    assert!(
        got.y > 250.0 && (got.x - 3.5).abs() < 0.5,
        "it got to {got:?}"
    );
}

/// The duty goes on to the next trip as the doors open at the last stop: the bus is handed
/// back there all the same, and only once everybody is off.
#[test]
fn it_hands_the_bus_back_at_the_last_stop_with_another_trip_after_it() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(100.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let last = due_at(DVec3::new(3.0, 180.0, 0.0), true);
    let mut opened = 0.0;
    for _ in 0..(90.0 / DT) as usize {
        // (somebody takes 15 s to get off)
        let trip = if b.doors_open { 1 } else { 0 };
        let due = last.ending(trip, opened < 15.0).unwrap_or(last);
        match a.step(&t, &b, Some(&due), DT) {
            Ok(d) => drive(&mut b, &d),
            Err(o) => {
                assert_eq!(o, Over::Arrived);
                assert!(b.doors_open && opened >= 15.0, "after {opened:.1} s");
                return;
            }
        }
        if b.doors_open {
            opened += DT;
        }
    }
    panic!("it is still at {:?}", b.position);
}

/// The ramp comes out at a stop: it waits, however long, until the ramp is back in, even once
/// it has shut the doors, and goes on then.
#[test]
fn it_does_not_leave_with_the_ramp_out() {
    let f = Fixture::new();
    let t = traffic(&f, way_round_a_bend());
    let mut b = bus_at(20.0);
    let mut a = Autopilot::new(vec![0, 1, 2]);
    let due = due_at(DVec3::new(2.5, 200.0, 0.0), false);
    let (mut out_at, mut stood) = (None, DVec3::ZERO);
    for k in 0..(260.0 / DT) as usize {
        let secs = k as f32 * DT;
        if b.doors_open && out_at.is_none() {
            (out_at, stood) = (Some(secs), b.position);
        }
        b.ramp_out = out_at.is_some_and(|o| secs - o < 150.0);
        let d = a.step(&t, &b, Some(&due), DT).expect("it is on its way");
        drive(&mut b, &d);
        if b.ramp_out {
            assert!(d.throttle == 0.0 && !d.door_key, "{secs} s: it leaves");
            assert!((b.position - stood).length() < 0.2);
        }
    }
    assert!(out_at.is_some(), "no doors");
    assert!((b.position - stood).length() > 20.0, "it is still there");
}

/// The exit from a stand bends into the through lane. The two paths meet at
/// their ends, so this is not an explicit change onto a parallel lane.
#[test]
fn the_bus_leaves_a_stand_without_trapping_a_passing_car() {
    let fixture = Fixture::new();
    for side in [-1.0, 1.0] {
        for start in [20., 25., 30., 35., 40., 45., 50., 55., 60.] {
            let x = 2.55 * side;
            let exit = (0..=20)
                .map(|k| {
                    let t = k as f64 / 20.0;
                    DVec3::new(x * t * t * (3.0 - 2.0 * t), 58.0 + 20.0 * t, 0.0)
                })
                .collect();
            let lanes = vec![
                road(0.0, 35.0, 0.0, 23.0, 0.0),
                LaneBuilder::polyline(exit, LaneKind::Street, 3.1),
                road(x, 0.0, 0.0, 78.0, 0.0),
                road(x, 78.0, 0.0, 400.0, 0.0),
            ];
            let mut t = traffic(&fixture, net_of(lanes, &[]));
            add_car(&mut t, &fixture, 2, start, 0xa1, Some(9.0));
            t.cars[0].state.front = 2.3;
            t.cars[0].state.rear = 2.3;
            t.cars[0].half_width = 0.92;
            t.cars[0].fresh = 0.0;
            let mut bus = bus_at(50.0);
            let mut pilot = Autopilot::new(vec![0, 1, 3]);
            let stop = due_at(DVec3::new(x, 128.0, 0.0), false);
            for _ in 0..(45.0 / DT) as usize {
                let player = (
                    bus.position,
                    bus.heading,
                    bus.front,
                    bus.half_width,
                    bus.speed,
                );
                t.tick(DT, Some(player));
                let drive_cmd = pilot.step(&t, &bus, Some(&stop), DT).unwrap();
                drive(&mut bus, &drive_cmd);
                let body = Obb::vehicle(
                    bus.position.truncate(),
                    bus.heading,
                    bus.front as f64,
                    bus.rear as f64,
                    bus.half_width as f64,
                );
                assert!(
                    !t.footprints().iter().any(|f| f.obb().overlaps_plan(&body)),
                    "hit the car starting at {start} on side {side} at t={}",
                    t.time
                );
                if bus.doors_open {
                    break;
                }
            }
            assert!(
                bus.doors_open,
                "car from {start} on side {side}, bus at {:?}, car at {:?}",
                bus.position,
                t.cars.first().map(|c| c.vehicle.position)
            );
        }
    }
}

#[test]
fn a_car_passing_on_a_separate_lane_does_not_hold_the_bus() {
    let f = Fixture::new();
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        road(3.5, 0.0, 0.0, 200.0, 0.0),
    ];
    let mut t = traffic(&f, net_of(lanes, &[]));
    add_car(&mut t, &f, 1, 28.0, 0xa1, Some(10.0));
    let mut pilot = Autopilot::new(vec![0]);
    let d = pilot.step(&t, &bus_at(30.0), None, DT).unwrap();
    assert!(d.throttle > 0.0 && d.brake == 0.0);
}

/// The wheel is turned as by hands: no jumps, no sawing to and fro, and neither axle strays far
/// from the lane through a junction laid in short straight pieces that meet at an angle.
#[test]
fn it_turns_the_wheel_smoothly_through_a_junction_of_short_pieces() {
    let f = Fixture::new();
    let mut lanes = vec![road(0.0, 0.0, 0.0, 100.0, 0.0)];
    let mut at = lanes[0].end();
    for heading in [15.0, 45.0, 75.0, 90.0] {
        let length = if heading == 90.0 { 120.0 } else { 7.0 };
        lanes.push(road(at.x, at.y, heading, length, 0.0));
        at = lanes[lanes.len() - 1].end();
    }
    let t = traffic(&f, net_of(lanes, &[]));
    let mut b = bus_at(40.0);
    let mut a = Autopilot::new(vec![0, 1, 2, 3, 4]);
    let (mut last, mut speed, mut worst) = (0.0f32, 0.0f32, [0.0f64; 2]);
    let (mut most, mut turned) = (0.0f32, 0.0f32);
    while b.position.x < 80.0 {
        let d = a.step(&t, &b, None, DT).expect("it is on its way");
        let now = (d.steering - last) / DT;
        assert!(
            now.abs() < 0.7,
            "the wheel turns at {now:.2} locks a second"
        );
        assert!(
            (now - speed).abs() / DT < 8.0,
            "a jerk of the wheel from {speed:.2} to {now:.2} at {:?}",
            b.position
        );
        most = most.max(d.steering.abs());
        turned += (d.steering - last).abs();
        (last, speed) = (d.steering, now);
        drive(&mut b, &d);
        let h = b.heading.to_radians();
        let ahead = DVec3::new(h.sin(), h.cos(), 0.0);
        for (worst, long) in worst.iter_mut().zip([b.pivot + b.wheelbase, b.pivot]) {
            let axle = b.position + ahead * long as f64;
            let off = (t.net.lanes.iter())
                .filter_map(|l| l.nearest_point(axle))
                .map(|n| n.1)
                .fold(f64::MAX, f64::min);
            *worst = worst.max(off);
        }
    }
    // (the front swings out: with the rear axle on the lane it was 1.4 m, too much in a real street)
    assert!(
        worst[0] < 1.3 && worst[1] < 0.7,
        "front and rear axle {worst:.2?} m off their lane"
    );
    // (into the bend and out of it again)
    let sawing = turned / (2.0 * most);
    assert!(
        sawing < 1.3,
        "the wheel turned {sawing:.2} times as far as it had to"
    );
}

/// A change of lanes begun shortly before the two part is finished: the bus does not turn back
/// to its old lane half over.
#[test]
fn it_finishes_a_change_of_lanes_where_the_lanes_part() {
    let f = Fixture::new();
    let line = |ends: &[(f64, f64)]| {
        // (a point every 2 m or so: a lane is a curve through its points)
        let at = |e: (f64, f64)| DVec3::new(e.0, e.1, 0.0);
        let mut points = vec![at(ends[0])];
        for e in ends.windows(2) {
            let n = ((at(e[1]) - at(e[0])).length() / 2.0).ceil() as usize;
            points.extend((1..=n).map(|k| at(e[0]).lerp(at(e[1]), k as f64 / n as f64)));
        }
        LaneBuilder::polyline(points, LaneKind::Street, 3.0)
    };
    let lanes = vec![
        line(&[(0.0, 0.0), (0.0, 150.0)]),
        line(&[(3.5, 0.0), (3.5, 68.0), (13.5, 98.0), (13.5, 190.0)]),
        line(&[(13.5, 190.0), (13.5, 300.0)]),
        line(&[(0.0, 150.0), (13.5, 190.0)]),
    ];
    let t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let mut b = bus_at(60.0);
    b.speed = 8.0;
    let mut a = Autopilot::new(vec![0, 1, 2]);
    while b.position.y < 140.0 {
        let d = a.step(&t, &b, None, DT).expect("it is on its way");
        drive(&mut b, &d);
    }
    assert!((b.position.x - 13.5).abs() < 0.8, "{:?}", b.position);
}

/// The new lane turns off into a bend before the change is over: the bus goes round with it.
#[test]
fn it_follows_a_new_lane_that_turns_off_during_the_change() {
    let f = Fixture::new();
    let bend = 12.0 * std::f64::consts::FRAC_PI_2;
    let pieces = [
        road(3.5, 0.0, 0.0, 75.0, 0.0),
        road(3.5, 75.0, 0.0, bend, 12.0),
        road(15.5, 87.0, 90.0, 150.0, 0.0),
    ];
    // (the bend is a part of the new lane, as in a junction)
    let points = |l: &Lane| -> Vec<DVec3> {
        (0..=20)
            .map(|k| l.at(l.length() * k as f32 / 20.0).0)
            .collect()
    };
    let mut way: Vec<DVec3> = pieces.iter().flat_map(points).collect();
    way.dedup_by(|p, q| (*p - *q).length() < 0.1);
    let lanes = vec![
        road(0.0, 0.0, 0.0, 200.0, 0.0),
        LaneBuilder::polyline(way, LaneKind::Street, 3.5),
    ];
    let t = traffic(&f, net_of(lanes, &[(0, 1)]));
    let mut b = bus_at(60.0);
    b.speed = 8.0;
    let mut a = Autopilot::new(vec![0, 1]);
    let mut worst = 0.0f64;
    for _ in 0..(60.0 / DT) as usize {
        let d = a.step(&t, &b, None, DT).expect("it is on its way");
        drive(&mut b, &d);
        worst = worst.max(t.net.lanes[1].nearest_point(b.position).unwrap().1);
        if b.position.x > 80.0 {
            break;
        }
    }
    assert!(b.position.x > 80.0, "it never got round: {:?}", b.position);
    assert!(worst < 3.8, "{worst:.1} m off its new lane");
}
