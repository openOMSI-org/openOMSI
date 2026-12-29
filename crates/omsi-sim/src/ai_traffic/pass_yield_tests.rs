//! The player's bus driving off, or indicating out, while a car goes round it.

use super::lateral_tests::{Fixture, add_car, car, net_of, street, traffic, two_way};
use super::*;
use crate::traffic::LaneBuilder;

const DT: f32 = fixed_step::SIM_DT;

fn boxes_touch(c: &AiCar, bus: &PlayerBox) -> bool {
    let me = Obb::vehicle(
        c.vehicle.position.truncate(),
        c.vehicle.heading,
        c.state.front as f64,
        c.state.rear as f64,
        c.half_width as f64,
    );
    let (at, heading, half_len, half_w, _) = *bus;
    let half_len = half_len as f64;
    me.overlaps_plan(&Obb::vehicle(
        at.truncate(),
        heading,
        half_len,
        half_len,
        half_w as f64,
    ))
}

/// One step with the bus as this game's player's, or as a LAN player's with no player here.
fn tick_with(t: &mut TrafficSim, bus: PlayerBox, remote: bool) {
    if remote {
        t.others = vec![(1, bus)];
    }
    t.tick(DT, (!remote).then_some(bus));
}

/// The player's bus drives off while a car is going round it: wherever the car is beside the
/// bus, it does not move back into it, and one still beside it lets it go and follows it.
#[test]
fn a_car_going_round_the_players_bus_lets_it_drive_off() {
    lets_the_bus_drive_off(false);
}

#[test]
fn a_car_going_round_a_lan_players_bus_lets_it_drive_off() {
    lets_the_bus_drive_off(true);
}

fn lets_the_bus_drive_off(remote: bool) {
    let f = Fixture::new();
    // where the car's front is when the bus drives off (m past the bus's rear)
    for level in [-3.0, 0.5, 4.0, 8.0, 11.0, 14.0] {
        // (`bay`: how far to the right of the lane's middle the bus stands)
        for (accel, bay) in [(0.6, 0.0), (1.2, 0.0), (0.6, 1.0), (1.2, 1.0)] {
            let mut t = traffic(&f, two_way(3.5, None));
            let me = add_car(&mut t, &f, 0, 40.0, 0xa0a, Some(6.0));
            let mut bus: PlayerBox = (DVec3::new(bay, 106.0, 0.0), 0.0, 6.0, 1.25, 0.0);
            let (mut off, mut back) = (false, false);
            for _ in 0..(70.0 / DT) as usize {
                tick_with(&mut t, bus, remote);
                let Some(c) = car(&t, me) else { break };
                assert!(
                    !boxes_touch(c, &bus),
                    "level {level}, accel {accel}, bay {bay}: it drove into the bus (car {:.1}, bus {:.1}, lateral {:.2})",
                    c.vehicle.position.y,
                    bus.0.y,
                    c.state.lateral
                );
                let front = c.vehicle.position.y as f32 + c.state.front;
                off |= c.passing.is_some() && front - 100.0 > level;
                if off {
                    bus.4 = (bus.4 + accel * DT).min(8.0);
                    bus.0.y += (bus.4 * DT) as f64;
                    bus.0.x = (bus.0.x - 0.1 * (bus.4 * DT) as f64).max(0.0);
                }
                if off && c.passing.is_none() && c.state.lateral.abs() < 0.1 {
                    back = true;
                    if level < 9.0 {
                        assert!(
                            c.vehicle.position.y < bus.0.y,
                            "level {level}, accel {accel}, bay {bay}: it cut in ahead of the bus"
                        );
                    }
                    break;
                }
            }
            assert!(off, "level {level}: it never went round the bus");
            assert!(
                back,
                "level {level}, accel {accel}, bay {bay}: it never got back in"
            );
        }
    }
}

/// The player's bus stops again after a few metres: the car that had let it go is not left
/// standing on the other half of the road.
#[test]
fn a_car_beside_the_players_bus_goes_on_when_the_bus_stops_again() {
    goes_on_when_the_bus_stops_again(false);
}

#[test]
fn a_car_beside_a_lan_players_bus_goes_on_when_the_bus_stops_again() {
    goes_on_when_the_bus_stops_again(true);
}

fn goes_on_when_the_bus_stops_again(remote: bool) {
    let f = Fixture::new();
    let mut t = traffic(&f, two_way(3.5, None));
    let me = add_car(&mut t, &f, 0, 40.0, 0xa0a, Some(6.0));
    let mut bus: PlayerBox = (DVec3::new(0.0, 106.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    let mut waited = false;
    for _ in 0..(90.0 / DT) as usize {
        tick_with(&mut t, bus, remote);
        let c = car(&t, me).expect("on the road");
        assert!(!boxes_touch(c, &bus), "it drove into the bus");
        waited |= c.passing.is_some_and(|p| p.waits);
        let level = c.passing.is_some() && c.vehicle.position.y as f32 + c.state.front > 104.0;
        let go = (level || bus.4 > 0.0) && bus.0.y < 109.0;
        bus.4 = if go { 1.0 } else { 0.0 };
        bus.0.y += (bus.4 * DT) as f64;
        if c.vehicle.position.y > bus.0.y + 15.0 && c.passing.is_none() {
            assert!(waited, "it did not wait for the bus");
            return;
        }
    }
    panic!("it never got past the bus that stopped again");
}

#[test]
fn a_car_does_not_begin_to_go_round_the_players_bus_indicating_out() {
    let f = Fixture::new();
    let bus: PlayerBox = (DVec3::new(0.0, 106.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    // on a road with a lane each way, and on one with two lanes its way
    for two_lanes in [false, true] {
        let net = || {
            if two_lanes {
                let lanes = vec![street(-3.5, 0.0, 0.0, 600.0), street(0.0, 0.0, 0.0, 600.0)];
                net_of(lanes, &[(0, 1)])
            } else {
                two_way(3.5, None)
            }
        };
        let lane = two_lanes as usize;
        let goes_round = |c: &AiCar| c.passing.is_some() || c.state.change.is_some();
        let mut t = traffic(&f, net());
        let me = add_car(&mut t, &f, lane, 88.0, 0xa0a, Some(0.0));
        let mut began = None;
        for k in 0..(60.0 / DT) as usize {
            t.tick(DT, Some(bus));
            if goes_round(car(&t, me).expect("on the road")) {
                began = Some(k);
                break;
            }
        }
        let began = began.expect("it never goes round the standing bus");

        let mut t = traffic(&f, net());
        let me = add_car(&mut t, &f, lane, 88.0, 0xa0a, Some(0.0));
        for k in 0..began + (15.0 / DT) as usize {
            t.player_blinker = (k + 60 >= began) as u8;
            t.tick(DT, Some(bus));
            assert!(
                !goes_round(car(&t, me).expect("on the road")),
                "two lanes {two_lanes}: it goes round the bus indicating out"
            );
        }
    }
}

#[test]
fn a_car_gives_up_going_round_when_the_players_bus_indicates_out() {
    let f = Fixture::new();
    let mut t = traffic(&f, two_way(3.5, None));
    let me = add_car(&mut t, &f, 0, 40.0, 0xa0a, Some(6.0));
    let bus: PlayerBox = (DVec3::new(0.0, 106.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    let mut since = 0.0;
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, Some(bus));
        let c = car(&t, me).expect("on the road");
        if c.passing.is_some() || since > 0.0 {
            since += DT;
            let front = c.vehicle.position.y as f32 + c.state.front;
            assert!(front < 100.0, "it drove on beside the bus indicating out");
            if since > 10.0 {
                assert!(c.passing.is_none() && c.state.speed < 0.1);
                return;
            }
            t.player_blinker = 1;
        }
    }
    panic!("it never went round the bus");
}

/// Coming out of a bend the bus's reach still points across the other half of the road: a car
/// coming there does not brake for a bus that keeps to its own lane, only for one leaving it
/// (#5528).
#[test]
fn an_oncoming_car_passes_a_bus_that_keeps_to_its_lane() {
    let f = Fixture::new();
    let bend = |x: f64, y: f64, heading: f64, radius: f64| {
        let start = DVec3::new(x, y, 0.0);
        LaneBuilder::arc(start, heading, 40.0, radius, 0.0, LaneKind::Street, 3.0)
    };
    // a left bend, then 90 m straight on to a junction
    let into = bend(0.0, 0.0, 0.0, -33.0);
    let (end, h) = (into.end(), into.end_heading() as f64);
    let out = street(end.x, end.y, h, 90.0);
    let (sin, cos) = h.to_radians().sin_cos();
    let at = |along: f64, right: f64| {
        end + DVec3::new(sin * along + cos * right, cos * along - sin * right, 0.0)
    };
    let from = at(180.0, -3.5);
    let mut net = net_of(
        vec![into, out, street(from.x, from.y, h + 180.0, 180.0)],
        &[],
    );
    net.lanes.iter_mut().for_each(|l| l.source = 1);
    let mut t = traffic(&f, net);
    let mut sees = |(along, right): (f64, f64), heading: f64, turn: f64, ahead: f64| {
        t.cars.clear();
        let s = (180.0 - along - ahead) as f32;
        let me = add_car(&mut t, &f, 2, s, 0xa0a, Some(12.0));
        t.player_turn = turn;
        let bus: PlayerBox = (at(along, right), h + heading, 6.0, 1.25, 14.0);
        t.player = Some(bus);
        let c = car(&t, me).expect("on the road");
        t.player_on_way(&c.state, c.half_width, &bus, 0.0).is_some()
    };
    let ahead = 30.0;
    assert!(
        !sees((5.0, 0.0), 0.0, -0.03, ahead),
        "it brakes for a bus in its own lane"
    );
    assert!(
        sees((5.0, 0.0), -20.0, -0.03, ahead),
        "it does not see the bus turning across"
    );
    assert!(
        sees((5.0, -1.4), 0.0, -0.03, ahead),
        "it does not see the bus over the middle"
    );
    assert!(
        !sees((45.0, 0.0), 0.0, -0.01, ahead),
        "it brakes for a small correction"
    );
    assert!(
        sees((45.0, 0.0), 0.0, -0.03, ahead),
        "it does not see the bus swerve"
    );
    assert!(
        sees((82.0, 0.0), 0.0, -0.01, ahead),
        "it does not see the bus turn off"
    );
}
