//! Overtaking a bus on the move (`overtake`, #1575): when it is done, when it is not, and
//! that nobody touches anybody.

use super::lateral_tests::{Fixture, add_car, car, car_mut, net_of, street, traffic};
use super::*;

const DT: f32 = super::fixed_step::SIM_DT;
/// Half the bus's length and width (m).
const BUS: (f32, f32) = (6.0, 1.25);

/// A straight road, a kilometre and a half, with a lane each way.
fn road() -> Network {
    net_of(
        vec![
            street(0.0, 0.0, 0.0, 1500.0),
            street(-3.5, 1500.0, 180.0, 1500.0),
        ],
        &[],
    )
}

/// The same road where they drive on the left: the other half is on the right.
fn left_hand_road() -> Network {
    let mut net = net_of(
        vec![
            street(0.0, 0.0, 0.0, 1500.0),
            street(3.5, 1500.0, 180.0, 1500.0),
        ],
        &[],
    );
    net.left_hand = true;
    net
}

struct Run {
    /// It was out on the other half, and it got past.
    out: bool,
    past: bool,
    /// How far it went to the right and to the left of its lane's middle (m).
    right: f32,
    left: f32,
    /// The car's place across its lane at the end.
    lateral: f32,
    /// When and where it first touched the bus.
    touched: Option<String>,
}

/// `drive`, and the car never touches the bus.
fn behind_the_bus(
    t: &mut TrafficSim,
    f: &Fixture,
    secs: f32,
    speed: impl Fn(f32) -> f32,
    step: impl FnMut(&TrafficSim),
) -> Run {
    let run = drive(t, f, secs, speed, step);
    assert!(
        run.touched.is_none(),
        "it touches the bus {:?}",
        run.touched
    );
    run
}

/// The player's bus from 60 m on, `speed(t)` fast, and a car 25 m behind it, for `secs`.
/// The bus brakes for the car only once that is right back in the lane ahead of it: while
/// the car moves over, the bus does nothing to make room. `step` sees the traffic after
/// every tick.
fn drive(
    t: &mut TrafficSim,
    f: &Fixture,
    secs: f32,
    speed: impl Fn(f32) -> f32,
    mut step: impl FnMut(&TrafficSim),
) -> Run {
    let me = add_car(t, f, 0, 35.0, 0xa1, Some(speed(0.0)));
    // (the fixture weighs seven tonnes and is driven as a lorry: an ordinary car's driver)
    let st = &mut car_mut(t, me).state;
    (st.accel, st.decel, st.lat_accel, st.desire) = (1.8, 2.4, 2.5, 1.0);
    let mut y = 60.0f64;
    let mut run = Run {
        out: false,
        past: false,
        right: 0.0,
        left: 0.0,
        lateral: 0.0,
        touched: None,
    };
    let mut v = speed(0.0);
    // the speed of a car close ahead in the bus's lane
    let mut ahead: Option<f32> = None;
    for k in 0..(secs / DT) as usize {
        let wanted = speed(k as f32 * DT).min(ahead.unwrap_or(f32::MAX));
        v = wanted.clamp(v - 3.0 * DT, v + 3.0 * DT);
        y += (v * DT) as f64;
        let bus = DVec3::new(0.0, y, 0.0);
        t.tick(DT, Some((bus, 0.0, BUS.0, BUS.1, v)));
        let c = car(t, me).expect("the car is on the road");
        let d = (c.vehicle.position - bus).truncate();
        let clear = d.x.abs() > (BUS.1 + c.half_width) as f64
            || d.y > (BUS.0 + c.state.rear) as f64
            || d.y < -(BUS.0 + c.state.front) as f64;
        if !clear && run.touched.is_none() {
            run.touched = Some(format!("at t={:.1}: {d:?} from its middle", t.time));
        }
        let gap = d.y as f32 - BUS.0 - c.state.rear;
        ahead = (d.x.abs() < 0.1 && (0.0..15.0).contains(&gap)).then_some(c.state.speed);
        run.out |= c.passing.is_some();
        run.past |= d.y > (BUS.0 + c.state.rear) as f64;
        run.right = run.right.max(d.x as f32);
        run.left = run.left.max(-d.x as f32);
        run.lateral = c.state.lateral;
        step(t);
    }
    run
}

#[test]
fn a_car_overtakes_a_slow_bus_only_when_asked_to() {
    let f = Fixture::new();
    let mut t = traffic(&f, road());
    assert!(!t.overtaking.on, "off by default");
    let run = behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |_| {});
    assert!(!run.out && !run.past);

    let mut t = traffic(&f, road());
    t.overtaking.on = true;
    let run = behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |_| {});
    assert!(run.out && run.past, "it stays behind a bus at 20 km/h");
    assert!(run.lateral.abs() < 0.05, "it is not back in its lane");
    assert!(t.overtaking.now.is_empty());
}

#[test]
fn a_bus_as_fast_as_the_cars_is_not_overtaken() {
    let f = Fixture::new();
    let mut t = traffic(&f, road());
    t.overtaking.on = true;
    assert!(!behind_the_bus(&mut t, &f, 60.0, |_| 12.0, |_| {}).out);
}

#[test]
fn a_solid_line_or_a_parked_car_forbids_it() {
    let f = Fixture::new();
    let mut net = road();
    net.lanes[0].no_overtaking = true;
    let mut t = traffic(&f, net);
    t.overtaking.on = true;
    assert!(!behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |_| {}).out);

    // cars parked on the other half all along
    let mut t = traffic(&f, road());
    t.overtaking.on = true;
    let row = (0..150).map(|k| (k as f32 * 10.0, 0.0)).collect();
    t.parked.insert(1, row);
    assert!(!behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |_| {}).out);
}

/// The bus speeds up while the car is beside it: the car gets past or drops back behind it,
/// and never cuts into it.
#[test]
fn a_bus_that_speeds_up_or_stops_is_not_cut_into() {
    let f = Fixture::new();
    let mut wrong = Vec::new();
    for at in [4.0, 6.0, 8.0, 10.0, 12.0] {
        for then in [0.0f32, 9.0, 16.0] {
            let mut t = traffic(&f, road());
            t.overtaking.on = true;
            let speed = move |s: f32| {
                let change = (s - at).max(0.0) * 2.0;
                if then > 5.5 {
                    (5.5 + change).min(then)
                } else {
                    (5.5 - change).max(then)
                }
            };
            let run = drive(&mut t, &f, 60.0, speed, |_| {});
            if let Some(touched) = run.touched {
                wrong.push(format!("{at} s, {then} m/s: it touches the bus {touched}"));
            } else if run.lateral.abs() >= 0.05 {
                wrong.push(format!(
                    "{at} s, {then} m/s: left {:.2} m over",
                    run.lateral
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Cars coming the other way: whenever they come, nobody meets anybody.
#[test]
fn oncoming_cars_are_never_met() {
    let f = Fixture::new();
    for first in [150.0f32, 250.0, 350.0, 450.0] {
        let mut t = traffic(&f, road());
        t.overtaking.on = true;
        for k in 0..3 {
            let s = 1500.0 - (first + k as f32 * 160.0);
            add_car(&mut t, &f, 1, s, 0xb0 + k as u64, Some(13.0));
        }
        behind_the_bus(
            &mut t,
            &f,
            60.0,
            |_| 5.5,
            |t| {
                let feet = t.footprints();
                for (k, a) in feet.iter().enumerate() {
                    for b in &feet[k + 1..] {
                        assert!(
                            !a.overlaps(b, 0.0),
                            "{first} m: two cars meet at t={:.1}",
                            t.time
                        );
                    }
                }
            },
        );
    }
}

#[test]
fn the_time_past_a_bus() {
    // 40 m on a bus at 5 m/s with a steady 15 m/s: four seconds, 60 m
    let (t, x) = overtake::time_past(40.0, 15.0, 5.0, 1.0, 15.0, 0.0).unwrap();
    assert!(
        (t - 4.0).abs() < 0.15 && (x - 60.0).abs() < 2.0,
        "{t} s, {x} m"
    );
    // hardly faster than the bus: never
    assert!(overtake::time_past(40.0, 6.0, 5.0, 1.0, 6.0, 0.0).is_none());
}

/// Where they drive on the left the car goes out to the right, and only there; with the
/// bus speeding up or stopping beside it, and with cars coming, it is as careful.
#[test]
fn it_is_mirrored_on_a_left_hand_map() {
    let f = Fixture::new();
    for left_hand in [false, true] {
        let net = if left_hand { left_hand_road() } else { road() };
        let mut t = traffic(&f, net);
        t.overtaking.on = true;
        let run = behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |_| {});
        assert!(
            run.out && run.past,
            "left hand {left_hand}: it stays behind"
        );
        assert!(run.lateral.abs() < 0.05, "it is not back in its lane");
        let (out, kerb) = if left_hand {
            (run.right, run.left)
        } else {
            (run.left, run.right)
        };
        assert!(
            out > 2.5 && kerb < 0.5,
            "left hand {left_hand}: {:.2} m to the right, {:.2} m to the left",
            run.right,
            run.left
        );
    }

    let mut wrong = Vec::new();
    for at in [4.0, 6.0, 8.0, 10.0, 12.0] {
        for then in [0.0f32, 9.0, 16.0] {
            let mut t = traffic(&f, left_hand_road());
            t.overtaking.on = true;
            let speed = move |s: f32| {
                let change = (s - at).max(0.0) * 2.0;
                if then > 5.5 {
                    (5.5 + change).min(then)
                } else {
                    (5.5 - change).max(then)
                }
            };
            let run = drive(&mut t, &f, 60.0, speed, |_| {});
            if run.touched.is_some() || run.lateral.abs() >= 0.05 {
                wrong.push(format!(
                    "{at} s, {then} m/s: {:?}, {:.2} m over",
                    run.touched, run.lateral
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    for first in [150.0f32, 250.0, 350.0, 450.0] {
        let mut t = traffic(&f, left_hand_road());
        t.overtaking.on = true;
        for k in 0..3 {
            let s = 1500.0 - (first + k as f32 * 160.0);
            add_car(&mut t, &f, 1, s, 0xb0 + k as u64, Some(13.0));
        }
        let mut met = None;
        behind_the_bus(
            &mut t,
            &f,
            60.0,
            |_| 5.5,
            |t| {
                let feet = t.footprints();
                for (k, a) in feet.iter().enumerate() {
                    if feet[k + 1..].iter().any(|b| a.overlaps(b, 0.0)) {
                        met.get_or_insert(t.time);
                    }
                }
            },
        );
        assert!(met.is_none(), "{first} m: two cars meet at t={met:?}");
    }
}
