//! Overtaking a bus on the move (`overtake`, #1575): when it is done, when it is not, and
//! that nobody touches anybody.

use crate::ai_traffic::laws::TrafficLaws;

use super::lateral_tests::{Fixture, add_car, car, car_mut, net_of, set_route, street, traffic};
use super::*;

const DT: f32 = super::fixed_step::SIM_DT;
/// Half the bus's length and width (m).
const BUS: (f32, f32) = (6.0, 1.25);

const LAWS: TrafficLaws = TrafficLaws {
    let_bus_out: false,
    turn_on_red: false,
    all_way_stop: false,
    default_speed_limit_kmh: 50.0,
    speeding_tolerance_kmh: 0.0,
    speeding_tolerance_percentage: 0.0,
    uncapped: true,
};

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
fn a_cyclist_is_gone_past_whatever_the_setting_says() {
    let f = Fixture::new();
    let mut t = traffic(&f, road());
    let rider = add_car(&mut t, &f, 0, 60.0, 0xb1, Some(5.0));
    let st = &mut car_mut(&mut t, rider).state;
    (st.is_bicycle, st.cyclist, st.max_speed_kmh) = (true, true, 18.0);
    let me = add_car(&mut t, &f, 0, 25.0, 0xa1, Some(8.0));
    let st = &mut car_mut(&mut t, me).state;
    (st.accel, st.decel, st.lat_accel, st.desire) = (1.8, 2.4, 2.5, 1.0);
    for _ in 0..(40.0 / DT) as usize {
        t.tick(DT, None);
    }
    let at = |id| car(&t, id).expect("on the road").vehicle.position;
    assert!(at(me).y > at(rider).y + 20.0, "it stays behind the cyclist");
    assert!(at(rider).x > 0.5, "the cyclist is not at the kerb");
    assert!(car(&t, me).unwrap().state.lateral.abs() < 0.05);
}

#[test]
fn a_timetable_bus_goes_past_a_cyclist_unless_its_stop_is_near() {
    let gets_past = |stop_at: f32| {
        let f = Fixture::new();
        let mut t = traffic(&f, road());
        let rider = add_car(&mut t, &f, 0, 60.0, 0xb1, Some(5.0));
        let st = &mut car_mut(&mut t, rider).state;
        (st.is_bicycle, st.cyclist, st.max_speed_kmh) = (true, true, 18.0);
        let me = add_car(&mut t, &f, 0, 25.0, 0xa1, Some(8.0));
        set_route(&mut t, me, vec![0], 25.0);
        let stop = bus_service::Stop {
            ri: 0,
            s: stop_at,
            bay: 0.0,
            depart: t.day_time + 600.0,
            id: 1,
            side: 0.0,
        };
        car_mut(&mut t, me).bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
        for _ in 0..(40.0 / DT) as usize {
            t.tick(DT, None);
        }
        let at = |id| car(&t, id).expect("on the road").vehicle.position.y;
        at(me) > at(rider) + 10.0
    };
    assert!(gets_past(1400.0), "it stays behind the cyclist");
    assert!(!gets_past(110.0), "it goes past just before its stop");
}

#[test]
fn an_articulated_bus_goes_back_in_only_with_its_rear_past_the_cyclist() {
    let mut f = Fixture::new();
    std::fs::write(f.dir.join("model.cfg"), "").unwrap();
    let couplings = "[coupling_front]\n0\n4\n0.3\n\n[coupling_back]\n0\n-5\n0.3\n";
    let bus = format!(
        "[model]\nmodel.cfg\n[mass]\n7\n[boundingbox]\n2.5\n10\n3\n0\n0\n1.5\n\n{couplings}"
    );
    std::fs::write(f.dir.join("bus.bus"), bus).unwrap();
    let small = f.ty.clone();
    f.ty = Arc::new(VehicleType::load_ai(&f.dir, &f.dir.join("bus.bus")).unwrap());
    let mut t = traffic(&f, road());
    let me = add_car(&mut t, &f, 0, 25.0, 0xa1, Some(8.0));
    let long = f.ty.clone();
    f.ty = small;
    let rider = add_car(&mut t, &f, 0, 70.0, 0xb1, Some(5.0));
    let st = &mut car_mut(&mut t, rider).state;
    (st.is_bicycle, st.cyclist, st.max_speed_kmh) = (true, true, 18.0);
    let bus = car_mut(&mut t, me);
    bus.vehicle.attach_trailer(long);
    bus.bus = Some(Box::new(bus_service::BusService::new(Vec::new())));
    let (mut out, mut back) = (false, None);
    for _ in 0..(60.0 / DT) as usize {
        t.tick(DT, None);
        let (c, r) = (car(&t, me).unwrap(), car(&t, rider).unwrap());
        let target = c.state.lateral_ramp.1.abs();
        out |= target > 1.0;
        if out && target < 1e-3 && back.is_none() {
            assert!(c.tail > c.state.rear + 5.0, "it has no rear section");
            let ahead = (c.vehicle.position.y - r.vehicle.position.y) as f32;
            back = Some(ahead - c.tail - r.state.front);
        }
    }
    assert!(back.is_some_and(|room| room > 1.0), "{back:?}");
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

/// A post on the line between the two lanes of a road along y, every 12 m: a car fits between.
fn bollards(b: &Obb) -> bool {
    (0..130).any(|k| {
        b.overlaps(&Obb {
            half: DVec2::splat(0.1),
            z1: 1.0,
            ..Obb::point(DVec3::new(-1.75, k as f64 * 12.0, 0.0), 0.0)
        })
    })
}

#[test]
fn no_pass_between_the_bollards_on_the_centre_line() {
    use super::lateral_tests::{parked_scene, two_way};
    let f = Fixture::new();
    let (mut t, me) = parked_scene(&f, two_way(3.5, None));
    t.scenery_probe = Some(Arc::new(bollards));
    for _ in 0..(30.0 / DT) as usize {
        t.tick(DT, None);
        assert!(
            car(&t, me).unwrap().passing.is_none(),
            "it pulled out between the bollards"
        );
    }
}

#[test]
fn bollards_between_the_lanes_forbid_it() {
    let f = Fixture::new();
    let mut t = traffic(&f, road());
    t.overtaking.on = true;
    t.scenery_probe = Some(Arc::new(bollards));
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

fn nobody_meets(t: &TrafficSim, first: f32) {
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
        behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |t| nobody_meets(t, first));
    }
}

/// Nor with drivers whose file asks for more than any other and who are reckless besides: they
/// never come faster than who overtakes counts on.
#[test]
fn the_rowdiest_oncoming_cars_are_never_met() {
    let mut f = Fixture::new();
    let def = &mut Arc::get_mut(&mut f.ty).unwrap().def;
    (def.mass, def.rowdy_factor) = (1.2, Some((5.0, 5.0)));
    let mut passed = 0;
    for first in [150.0f32, 250.0, 350.0, 450.0, 550.0, 650.0, 750.0] {
        let mut t = traffic(&f, road());
        t.overtaking.on = true;
        t.recklessness = 1.0;
        let most = planning::oncoming_speed(&t.net, 1, &LAWS);
        let coming: Vec<u64> = (0..3)
            .map(|k| {
                let s = 1500.0 - (first + k as f32 * 160.0);
                add_car(&mut t, &f, 1, s, 0xb0 + k as u64, Some(most))
            })
            .collect();
        let run = behind_the_bus(
            &mut t,
            &f,
            90.0,
            |_| 5.5,
            |t| {
                nobody_meets(t, first);
                for c in t.cars.iter().filter(|c| coming.contains(&c.id)) {
                    assert!(c.state.speed <= most + 0.05, "{:.1} m/s", c.state.speed);
                }
            },
        );
        passed += run.past as usize;
    }
    assert!(passed > 0, "it never overtook at all");
    let mut t = traffic(&f, road());
    t.recklessness = 1.0;
    for seed in 1..60u64 {
        let seed = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let id = add_car(&mut t, &f, 1, 100.0, seed, None);
        assert!(car(&t, id).unwrap().state.desire <= FASTEST_HABIT);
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

/// An articulated bus is one bus, this player's as well as another player's. One that
/// indicates towards the oncoming half is about to move over, and is not overtaken.
#[test]
fn an_articulated_bus_is_overtaken_unless_it_indicates_out() {
    let f = Fixture::new();
    let remote = 7u32;
    // (whose it is, its indicator, whether a car goes past)
    for (own, blinker, wanted) in [(true, 0, true), (false, 0, true), (false, 1, false)] {
        let mut t = traffic(&f, road());
        t.overtaking.on = true;
        t.other_blinkers.insert(remote, blinker);
        let me = add_car(&mut t, &f, 0, 25.0, 0xa1, Some(5.5));
        let st = &mut car_mut(&mut t, me).state;
        (st.accel, st.decel, st.lat_accel, st.desire) = (1.8, 2.4, 2.5, 1.0);
        let (mut y, mut out, mut past) = (70.0f64, false, false);
        for _ in 0..(60.0 / DT) as usize {
            y += (5.5 * DT) as f64;
            let part = |y: f64, half: f32| (DVec3::new(0.0, y, 0.0), 0.0, half, BUS.1, 5.5);
            let (front, rear) = (part(y, 4.5), part(y - 10.0, 5.0));
            t.others = if own {
                vec![(0xFFFF_0001, rear)]
            } else {
                vec![(remote, front), (0xFFF0_0000 + remote * 16 + 1, rear)]
            };
            t.tick(DT, own.then_some(front));
            let c = car(&t, me).expect("the car is on the road");
            let d = (c.vehicle.position - front.0).truncate();
            let clear = d.x.abs() > (BUS.1 + c.half_width) as f64
                || d.y > (4.5 + c.state.rear) as f64
                || d.y < -(15.0 + c.state.front) as f64;
            assert!(clear, "own {own}: it touches the bus, {d:?} from its front");
            out |= c.passing.is_some();
            past |= d.y > (4.5 + c.state.rear) as f64;
            if past && c.passing.is_none() {
                break;
            }
        }
        assert_eq!((out, past), (wanted, wanted), "own {own}, {blinker}");
    }
}

/// A car taken off the road while it was out does not keep the others behind the bus.
#[test]
fn an_overtaking_cut_short_does_not_block_the_next() {
    let f = Fixture::new();
    let mut t = traffic(&f, road());
    t.overtaking.on = true;
    let gone = overtake::Overtake {
        whom: overtake::Whom::Player,
        held: 6.0,
        planned: 0.0,
        dropping: false,
    };
    t.overtaking.now.insert(0xdead, gone);
    let run = behind_the_bus(&mut t, &f, 60.0, |_| 5.5, |_| {});
    assert!(run.out && run.past, "it stays behind the bus");
    assert!(t.overtaking.now.is_empty());
}

/// A bus that speeds up to a little less than the car does keeps it beside it for long: the
/// car does not stay out into what it did not look at when it started, a solid line further
/// on or somebody coming.
#[test]
fn a_bus_nearly_as_fast_does_not_keep_the_car_out() {
    let f = Fixture::new();
    let (mut out, mut dropped, mut wrong) = (0, 0, Vec::new());
    for at in [4.0f32, 7.0, 10.0] {
        for then in [11.5f32, 12.8] {
            let speed = move |s: f32| (5.5 + (s - at).max(0.0) * 2.0).min(then);
            for solid in [250.0f64, 300.0, 350.0, 400.0] {
                let mut net = net_of(
                    vec![
                        street(0.0, 0.0, 0.0, solid),
                        street(0.0, solid, 0.0, 1500.0 - solid),
                        street(-3.5, 1500.0, 180.0, 1500.0 - solid),
                        street(-3.5, solid, 180.0, solid),
                    ],
                    &[],
                );
                net.lanes[1].no_overtaking = true;
                let mut t = traffic(&f, net);
                t.overtaking.on = true;
                let (mut late, mut drops) = (None, false);
                let run = drive(&mut t, &f, 45.0, speed, |t| {
                    drops |= t.overtaking.now.values().any(|o| o.dropping);
                    let c = &t.cars[0];
                    let over = c.vehicle.position.y - solid;
                    if over > 25.0 && c.state.lateral.abs() > 1.5 {
                        late.get_or_insert(over);
                    }
                });
                out += run.out as u32;
                dropped += drops as u32;
                if run.touched.is_some() || late.is_some() {
                    let touched = run.touched;
                    wrong.push(format!(
                        "{at} s, {then} m/s, line at {solid}: {touched:?}, out {late:?} m on"
                    ));
                }
            }
            for first in [250.0f32, 350.0, 450.0, 550.0] {
                let mut t = traffic(&f, road());
                t.overtaking.on = true;
                add_car(&mut t, &f, 1, 1500.0 - first, 0xb0, Some(13.0));
                let mut met = None;
                let run = drive(&mut t, &f, 45.0, speed, |t| {
                    let feet = t.footprints();
                    if feet.len() == 2 && feet[0].overlaps(&feet[1], 0.0) {
                        met.get_or_insert(t.time);
                    }
                });
                if run.touched.is_some() || met.is_some() {
                    let touched = run.touched;
                    wrong.push(format!(
                        "{at} s, {then} m/s, a car at {first}: {touched:?}, met {met:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(out > 0 && dropped > 0, "{out} out, {dropped} dropped back");
}

/// Does a car begin to overtake a bus at 20 km/h, seeing `sight` m?
fn overtakes_seeing(sight: f32) -> bool {
    let f = Fixture::new();
    let mut t = traffic(&f, road());
    t.overtaking.on = true;
    let me = add_car(&mut t, &f, 0, 35.0, 0xa1, Some(5.5));
    let st = &mut car_mut(&mut t, me).state;
    (st.accel, st.decel, st.lat_accel, st.desire) = (1.8, 2.4, 2.5, 1.0);
    st.sight = sight;
    (0..(60.0 / DT) as usize).any(|k| {
        let bus = DVec3::new(0.0, 60.0 + (5.5 * DT) as f64 * k as f64, 0.0);
        t.tick(DT, Some((bus, 0.0, BUS.0, BUS.1, 5.5)));
        car(&t, me).is_some_and(|c| c.passing.is_some())
    })
}

/// The fog leaves the car hardly faster than the bus: counted on the street's limit it pulled
/// out, and was on the oncoming side for far longer than it had reckoned.
#[test]
fn a_bus_is_not_overtaken_in_thick_fog() {
    assert!(overtakes_seeing(f32::INFINITY), "clear");
    assert!(!overtakes_seeing(15.0), "fog");
}

#[test]
fn oncoming_speed_is_corrent_for_capped_and_uncapped() {
    let uncapped_laws = TrafficLaws::default();
    let capped_laws = TrafficLaws::of_country("ru").unwrap();
    let f = Fixture::new();
    let t = traffic(&f, road());

    assert_eq!(
        planning::oncoming_speed(&t.net, 1, &uncapped_laws),
        80.0 / 3.6
    );
    assert_eq!(
        planning::oncoming_speed(&t.net, 1, &capped_laws),
        96.0 / 3.6
    );
}
