//! Signalled crossroads of several lanes run headless: the movements that have green
//! get through, whatever the cross traffic waiting at its red does.

use super::scenario_tests::{Fixture, add_car, street};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{LaneBuilder, LaneKey, TrafficLightController};

const HALF: f64 = 14.0;
const LANES: [f64; 2] = [1.75, 5.25];

/// How the crossing object is built.
#[derive(Clone, Copy, Default)]
struct Build {
    /// Each lane's light sits on a short stop-line path (2 m) of the object, the movements
    /// through the box after it are paths of their own without a light.
    stub: bool,
    /// The north-south road has a higher `[rule] priority`.
    main_priority: bool,
}

fn fwd(h: f64) -> DVec3 {
    let r = h.to_radians();
    DVec3::new(r.sin(), r.cos(), 0.0)
}

fn right(h: f64) -> DVec3 {
    let r = h.to_radians();
    DVec3::new(r.cos(), -r.sin(), 0.0)
}

/// A crossroads of two roads with two lanes each way, one crossing object (id 7): from
/// the inner lane straight on and left, from the outer lane straight on and right. Light
/// 0 of program 0 holds the north-south approaches, light 1 the east-west ones. Returns
/// the network and, per approach (north-, east-, south-, westbound), its two lanes in.
fn crossroads(b: Build) -> (Network, Vec<[usize; 2]>) {
    let mut lanes: Vec<crate::traffic::Lane> = Vec::new();
    let mut path_no = 0u16;
    let mut ins = Vec::new();
    let mut obj = |mut l: crate::traffic::Lane,
                   light: Option<usize>,
                   prio: bool,
                   lanes: &mut Vec<crate::traffic::Lane>| {
        l.source = 2;
        l.key = Some(LaneKey {
            tile: (0, 0),
            id: 7,
            path: path_no,
        });
        path_no += 1;
        l.traffic_light = light.map(|li| (0, li));
        if prio {
            l.priority = crate::traffic::DEFAULT_PRIORITY + 1.0;
        }
        lanes.push(l);
    };
    for d in 0..4 {
        let h = d as f64 * 90.0;
        let light = d % 2;
        let prio = b.main_priority && light == 0;
        let mut pair = [0usize; 2];
        for (k, &off) in LANES.iter().enumerate() {
            let line = -HALF * fwd(h) + off * right(h);
            pair[k] = lanes.len();
            lanes.push(street(line - 150.0 * fwd(h), h, 150.0));
            // out of the box
            lanes.push(street(HALF * fwd(h) + off * right(h), h, 150.0));
            let start = if b.stub {
                obj(street(line, h, 2.0), Some(light), prio, &mut lanes);
                line + 2.0 * fwd(h)
            } else {
                line
            };
            let lit = (!b.stub).then_some(light);
            let pre = if b.stub { 2.0 } else { 0.0 };
            obj(street(start, h, 2.0 * HALF - pre), lit, prio, &mut lanes);
            if k == 0 {
                let r = HALF + off;
                let mut l = LaneBuilder::arc(
                    start,
                    h,
                    (r - pre) * std::f64::consts::FRAC_PI_2,
                    -(r - pre),
                    0.0,
                    LaneKind::Street,
                    3.0,
                );
                l.turn = 1;
                obj(l, lit, prio, &mut lanes);
            } else {
                let r = HALF - off;
                let mut l = LaneBuilder::arc(
                    start,
                    h,
                    (r - pre).max(1.0) * std::f64::consts::FRAC_PI_2,
                    (r - pre).max(1.0),
                    0.0,
                    LaneKind::Street,
                    3.0,
                );
                l.turn = 2;
                obj(l, lit, prio, &mut lanes);
            }
        }
        ins.push(pair);
    }
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    (net, ins)
}

fn traffic(f: &Fixture, mut net: Network) -> TrafficSim {
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let ctl = TrafficLightController::new(vec![vec![(6, 1000.0)], vec![(0, 1000.0)]], 0.0);
    TrafficSim::assemble(
        &f.dir,
        net,
        random,
        vec![ctl],
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    )
}

/// Cars on every lane in, `n` per lane 10 m apart up to the line; north-south green. After
/// `secs`: how many of the cars from the green approaches and from the red ones have left
/// the lanes they came in on.
fn run(b: Build, n: usize, secs: f32) -> (usize, usize, usize) {
    let f = Fixture::new();
    let (net, ins) = crossroads(b);
    let mut t = traffic(&f, net);
    let mut seed = 0x400;
    let mut cars = Vec::new();
    for (d, pair) in ins.iter().enumerate() {
        for &lane in pair {
            for k in 0..n {
                seed += 0x13;
                let id = add_car(&mut t, &f, lane, 140.0 - 10.0 * k as f32, seed, Some(0.0));
                cars.push((id, lane, d % 2 == 0));
            }
        }
    }
    for _ in 0..(secs / super::fixed_step::SIM_DT) as usize {
        t.tick(super::fixed_step::SIM_DT, None);
    }
    let left = |green: bool| {
        cars.iter()
            .filter(|(id, lane, g)| {
                *g == green
                    && t.cars
                        .iter()
                        .find(|c| c.id == *id)
                        .is_none_or(|c| c.state.lane != *lane)
            })
            .count()
    };
    (left(true), left(false), cars.len() / 2)
}

/// The crossroads with a light cycle (north-south green for `green` s, then all red 3 s,
/// east-west green, all red) and a car put on every lane in whenever its start is free.
/// Returns how many cars came through from each approach (north-, east-, south-, westbound).
fn cycle(b: Build, green: f32, secs: f32) -> [usize; 4] {
    let f = Fixture::new();
    let (net, ins) = crossroads(b);
    let mut t = traffic(&f, net);
    let period = 2.0 * (green + 3.0);
    t.lights[0] = TrafficLightController::new(
        vec![
            vec![(6, green), (0, period - green)],
            vec![(0, green + 3.0), (6, green), (0, 3.0)],
        ],
        period,
    );
    let mut seed = 0x400;
    let mut through = [0usize; 4];
    let mut came: Vec<(u64, usize, usize)> = Vec::new();
    for _ in 0..(secs / super::fixed_step::SIM_DT) as usize {
        for (d, pair) in ins.iter().enumerate() {
            for &lane in pair {
                if !t
                    .cars
                    .iter()
                    .any(|c| c.state.lane == lane && c.state.s < 15.0)
                {
                    seed += 0x13;
                    let id = add_car(&mut t, &f, lane, 2.0, seed, Some(8.0));
                    came.push((id, lane, d));
                }
            }
        }
        t.tick(super::fixed_step::SIM_DT, None);
        came.retain(|&(id, lane, d)| {
            let gone = t
                .cars
                .iter()
                .find(|c| c.id == id)
                .is_none_or(|c| c.state.lane != lane);
            if gone {
                through[d] += 1;
            }
            !gone
        });
    }
    through
}

#[test]
fn green_movements_of_a_multi_lane_crossroads_get_through() {
    for b in [
        Build::default(),
        Build {
            stub: true,
            ..Default::default()
        },
        Build {
            main_priority: true,
            ..Default::default()
        },
        Build {
            stub: true,
            main_priority: true,
        },
    ] {
        let (green, red, each) = run(b, 3, 40.0);
        assert_eq!(red, 0, "a car went from a red approach");
        assert_eq!(green, each, "cars from the green approaches stood");
    }
}

#[test]
fn every_approach_of_a_signalled_crossroads_flows() {
    for b in [
        Build::default(),
        Build {
            stub: true,
            ..Default::default()
        },
        Build {
            main_priority: true,
            ..Default::default()
        },
        Build {
            stub: true,
            main_priority: true,
        },
    ] {
        let through = cycle(b, 20.0, 300.0);
        for (d, n) in through.iter().enumerate() {
            // (two lanes, 20 s of green a 46 s cycle: a starved approach gets a handful)
            assert!(*n >= 20, "approach {d}: only {n} cars through in 300 s");
        }
    }
}

/// Spandau's `Einm_CharlCh_Polizei`: the main road stays green at 34 s until the side road
/// asks (`[traffic_light_stop] 1 34.0 1`), then the cycle runs on.
#[test]
fn a_held_program_runs_on_when_the_side_road_asks() {
    let mut c = TrafficLightController::from_program(
        vec![
            (vec![(3, 2.0), (6, 51.0), (9, 3.0), (0, 0.0)], None),
            (
                vec![(0, 63.0), (3, 2.0), (6, 11.0), (9, 3.0), (0, 0.0)],
                None,
            ),
        ],
        Some(82.0),
        &[[1.0, 34.0, 1.0]],
        &[],
    );
    c.start(18.04);
    for _ in 0..1000 {
        c.request.fill(false);
        c.advance(0.02);
    }
    assert!((c.time - (34.0 - 1e-5)).abs() < 1e-5, "held at {}", c.time);
    for _ in 0..1000 {
        c.request.fill(false);
        c.request[1] = true;
        c.advance(0.02);
    }
    assert!(c.time > 50.0, "still at {}", c.time);
}

/// A stop on a light number the crossing does not have (light 2 of two) is a stop on light
/// 0, as Omsi.exe builds the program (0x687ffc): it runs on when light 0 is asked rather
/// than wait for good.
#[test]
fn a_stop_on_a_light_past_the_last_is_a_stop_on_light_zero() {
    let mut c = TrafficLightController::from_program(
        vec![
            (vec![(6, 20.0), (9, 3.0), (0, 0.0)], None),
            (vec![(0, 25.0), (6, 10.0), (0, 0.0)], None),
        ],
        Some(40.0),
        &[[2.0, 10.0, 1.0]],
        &[[-1.0, 30.0, 0.0, 35.0]],
    );
    assert_eq!(c.stops[0].light, 0);
    assert_eq!(c.stops[1].light, 0);
    c.start(5.0);
    for _ in 0..500 {
        c.request.fill(false);
        c.advance(0.02);
    }
    assert!(c.held, "nobody asked light 0: held at {}", c.time);
    for _ in 0..100 {
        c.request.fill(false);
        c.request[0] = true;
        c.advance(0.02);
    }
    assert!(c.time > 11.0, "light 0 asked: still at {}", c.time);
}

/// A car on the eastbound outer lane (red), sent into the right turn, `s` m along its lane at
/// `v` m/s; the map's laws those of `country`. Returns the traffic, the car and its turn.
fn on_red(country: &str, s: f32, v: f32) -> (Fixture, TrafficSim, u64, usize) {
    on_red_at(Build::default(), country, s, v)
}

/// `on_red` at the crossroads `b`.
fn on_red_at(b: Build, country: &str, s: f32, v: f32) -> (Fixture, TrafficSim, u64, usize) {
    let f = Fixture::new();
    let (mut net, ins) = crossroads(b);
    // (the stub crossroads' turns end short of the road they turn into: each led on to the
    // lane that starts nearest its end)
    for k in 0..net.lanes.len() {
        if net.lanes[k].turn != 0 && net.lanes[k].next.is_empty() {
            let end = net.lanes[k].end();
            let near = (0..net.lanes.len())
                .filter(|&n| n != k && net.lanes[n].turn == 0)
                .min_by(|&a, &c| {
                    let d = |n: usize| net.lanes[n].start().distance(end);
                    d(a).total_cmp(&d(c))
                });
            net.lanes[k].next.extend(near);
            // (and it merges there with the way straight on into that lane, as the turns of
            // the plain crossroads do: their geometry meets)
            let Some(e) = near else { continue };
            let len = net.lanes[k].length();
            for o in 0..net.lanes.len() {
                if o != k && net.lanes[o].turn == 0 && net.lanes[o].next.contains(&e) {
                    let o_len = net.lanes[o].length();
                    let meet = |other, at, other_at| crate::traffic::Crossing {
                        other,
                        at,
                        other_at,
                        merge: true,
                        joins: true,
                        weaves: false,
                        before: 3.0,
                        after: 0.0,
                        other_before: 3.0,
                        other_after: 0.0,
                    };
                    net.crossings[k].push(meet(o, len, o_len));
                    net.crossings[o].push(meet(k, o_len, len));
                }
            }
        }
    }
    let mut t = traffic(&f, net);
    t.laws = laws::TrafficLaws::of_country(country).unwrap();
    let lane = ins[1][1];
    // (behind a stop line the junction's paths share, when it has one)
    let line = t.net.lanes[lane]
        .next
        .iter()
        .copied()
        .find(|&n| t.net.lanes[n].turn == 0 && t.net.lanes[n].length() < 3.0);
    let from = line.unwrap_or(lane);
    let turn = t.net.lanes[from]
        .next
        .iter()
        .copied()
        .find(|&n| t.net.lanes[n].turn == 2)
        .unwrap();
    let id = add_car(&mut t, &f, lane, s, 0x51, Some(v));
    let i = t.cars.iter().position(|c| c.id == id).unwrap();
    // (the stub crossroads' turns lead nowhere: the car's route ends with its turn)
    let exit = t.net.lanes[turn].next.first().copied();
    t.cars[i].state.route = [lane]
        .into_iter()
        .chain(line)
        .chain([turn])
        .chain(exit)
        .collect();
    t.cars[i].state.route_index = 0;
    t.cars[i].state.planned_next = None;
    t.cars[i].state.plan_next(&t.net);
    (f, t, id, turn)
}

/// Where the map's country lets a car turn right on red (`[openomsi_traffic] us`) it comes
/// to a halt at the line first and then turns; by OMSI's rules it waits for green.
#[test]
fn a_car_turns_right_on_red_only_where_the_law_allows_it_and_after_a_halt() {
    for (country, turns) in [("us", true), ("omsi", false), ("br", false), ("de", false)] {
        let (_f, mut t, id, turn) = on_red(country, 100.0, 8.0);
        let mut halted = false;
        let mut turned_at = None;
        for k in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
            t.tick(super::fixed_step::SIM_DT, None);
            // (gone at the end of its route)
            let Some(c) = t.cars.iter().find(|c| c.id == id) else {
                break;
            };
            if c.state.lane == turn && turned_at.is_none() {
                turned_at = Some(k as f32 * super::fixed_step::SIM_DT);
            }
            if turned_at.is_none() && c.state.speed < 0.3 {
                halted = true;
            }
        }
        assert_eq!(
            turned_at.is_some(),
            turns,
            "{country}: turned at {turned_at:?}"
        );
        assert!(halted, "{country}: it came to a halt before the turn");
    }
}

/// Greptile on #4943: where the light stands on a short stop line the junction's paths share
/// (its own turn: none) and the right turn is the path after it, a car still turns on red
/// after its halt: the movement it takes is judged, not the path the light is on.
#[test]
fn a_car_turns_right_on_red_behind_a_shared_stop_line() {
    let b = Build {
        stub: true,
        ..Default::default()
    };
    for (country, turns) in [("us", true), ("de", false)] {
        let (_f, mut t, id, turn) = on_red_at(b, country, 100.0, 8.0);
        let mut turned = false;
        for _ in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
            t.tick(super::fixed_step::SIM_DT, None);
            let Some(c) = t.cars.iter().find(|c| c.id == id) else {
                break;
            };
            turned |= c.state.lane == turn;
        }
        assert_eq!(turned, turns, "{country}");
    }
}

/// Thibaut on #4943: the stop-line path the junction's paths share can carry a crosswalk of
/// its own: somebody on it keeps the car from turning on red, gone it turns.
#[test]
fn a_car_turning_on_red_waits_for_somebody_on_the_stop_line_crosswalk() {
    let b = Build {
        stub: true,
        ..Default::default()
    };
    let (_f, mut t, id, turn) = on_red_at(b, "us", 100.0, 8.0);
    let i = t.cars.iter().position(|c| c.id == id).unwrap();
    let line = t.cars[i].state.route[1];
    assert!(t.net.lanes[line].length() < 3.0, "a shared stop line");
    let walk = t.net.lanes.len();
    t.net.walks[line].push((walk, 1.0, 5.0));
    let mut turned = false;
    for k in 0..(40.0 / super::fixed_step::SIM_DT) as usize {
        let secs = k as f32 * super::fixed_step::SIM_DT;
        t.walkers = if secs < 25.0 {
            vec![(walk, 5.0)]
        } else {
            Vec::new()
        };
        t.tick(super::fixed_step::SIM_DT, None);
        let Some(c) = t.cars.iter().find(|c| c.id == id) else {
            break;
        };
        if secs > 15.0 && secs < 25.0 {
            // (the red still holds it: no permission to turn while the walk is in use, not
            // only the walker's right of way afterwards)
            assert!(c.light_hold, "the red let it go at {secs:.1} s");
        }
        if c.state.lane == turn {
            assert!(
                secs >= 25.0,
                "it turned at {secs:.1} s with somebody on the crosswalk"
            );
            turned = true;
        }
    }
    assert!(turned, "it turned once the crosswalk was clear");
}

/// Turning on red, a car waits for the traffic that has green to go by: one coming on the
/// road it turns into (southbound, straight on) close enough to arrive within the gap. The
/// red keeps holding it meanwhile: not only the right of way of the junction behind it.
#[test]
fn a_car_turning_on_red_waits_for_the_traffic_that_has_green() {
    waits_for_the_traffic_that_has_green(Build::default());
}

/// Greptile on #4943: behind a stop line the junction's paths share (a path that crosses
/// nothing itself), the gap is looked for on the turn after it: the car still waits.
#[test]
fn a_car_turning_on_red_behind_a_shared_stop_line_waits_for_the_traffic_that_has_green() {
    waits_for_the_traffic_that_has_green(Build {
        stub: true,
        ..Default::default()
    });
}

fn waits_for_the_traffic_that_has_green(b: Build) {
    let (f, mut t, id, turn) = on_red_at(b, "us", 145.0, 0.0);
    let (_, ins) = crossroads(b);
    let south = ins[2][1];
    let straight = |l: usize| {
        t.net.lanes[l]
            .next
            .iter()
            .copied()
            .find(|&n| t.net.lanes[n].turn == 0)
            .unwrap()
    };
    // (past the stop line, when it has one)
    let line = straight(south);
    let through = if b.stub { straight(line) } else { line };
    let out = t.net.lanes[through].next[0];
    let other = add_car(&mut t, &f, south, 110.0, 0x77, Some(10.0));
    // (straight on: through the stop line, when it has one)
    let o = t.cars.iter_mut().find(|c| c.id == other).unwrap();
    o.state.route = [south]
        .into_iter()
        .chain(b.stub.then_some(line))
        .chain([through, out])
        .collect();
    o.state.route_index = 0;
    o.state.planned_next = None;
    o.state.plan_next(&t.net);
    let mut passed = None;
    let mut turned = None;
    for k in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
        t.tick(super::fixed_step::SIM_DT, None);
        let at = k as f32 * super::fixed_step::SIM_DT;
        let c = t.cars.iter().find(|c| c.id == id).unwrap();
        if c.state.lane == turn && turned.is_none() {
            turned = Some(at);
        }
        let o = t.cars.iter().find(|c| c.id == other);
        if passed.is_none() && o.is_none_or(|o| o.state.lane == out) {
            passed = Some(at);
        }
        // (the light holds it, not only the right of way at the junction)
        assert!(
            passed.is_some() || c.light_hold,
            "let go of its red at {at:.1} s with the other car still coming"
        );
    }
    let (turned, passed) = (
        turned.expect("it turned"),
        passed.expect("the other came by"),
    );
    assert!(
        turned > passed,
        "it turned at {turned:.1} s, the car with green was through at {passed:.1} s"
    );
}

/// Greptile on #4943: turning on red, a car waits for the player's bus that has green as it
/// waits for a car (`on_red_clear`, `ON_RED_GAP`). The right of way checked after the light
/// follows the lanes' priority and who came first, not the red: the light has to keep
/// holding the car while the bus is coming, and it turns only once the bus is through.
#[test]
fn a_car_turning_on_red_waits_for_the_players_bus_that_has_green() {
    let (_f, mut t, id, turn) = on_red("us", 145.0, 0.0);
    let (_, ins) = crossroads(Build::default());
    let south = ins[2][1];
    let through = t.net.lanes[south]
        .next
        .iter()
        .copied()
        .find(|&n| t.net.lanes[n].turn == 0)
        .unwrap();
    let out = t.net.lanes[through].next[0];
    // the player's bus southbound, straight on, at 10 m/s from 110 m along its lane
    let path = [south, through, out];
    let (half_len, v) = (6.0_f32, 10.0_f32);
    let bus_at = |t: &TrafficSim, d: f32| -> PlayerBox {
        let mut d = d;
        for &l in &path {
            let len = t.net.lanes[l].length();
            if d <= len || l == out {
                let (p, h) = t.net.lanes[l].at(d.min(len));
                return (p, h as f64, half_len, 1.25, v);
            }
            d -= len;
        }
        unreachable!()
    };
    // (by once its middle is on the exit: the two lanes meet at the end of the turn, and
    // the car may follow it from there, as it follows a car)
    let clear = t.net.lanes[south].length() + t.net.lanes[through].length();
    let (mut d, mut turned, mut passed) = (110.0_f32, None, None);
    for k in 0..(30.0 / super::fixed_step::SIM_DT) as usize {
        let at = k as f32 * super::fixed_step::SIM_DT;
        let player = bus_at(&t, d);
        t.tick(super::fixed_step::SIM_DT, Some(player));
        d += v * super::fixed_step::SIM_DT;
        if passed.is_none() && d > clear {
            passed = Some(at);
        }
        let c = t.cars.iter().find(|c| c.id == id).unwrap();
        if c.state.lane == turn && turned.is_none() {
            turned = Some(at);
        }
        assert!(
            passed.is_some() || c.light_hold,
            "let go of its red at {at:.1} s with the player's bus {:.1} m from the crossing",
            clear - d
        );
    }
    let (turned, passed) = (turned.expect("it turned"), passed.expect("the bus came by"));
    assert!(
        turned > passed,
        "it turned at {turned:.1} s, the player's bus was through at {passed:.1} s"
    );
}

/// A queue of `n` cars before a light that is red for 20 s, then green, behind the player's bus
/// that drives off `player` s after the green: when each of the cars crosses the line (s
/// after the green), and how far it rolled back at the most (m).
fn queue_at_a_light(n: u64, round: u64, player: Option<f32>) -> Vec<(f32, f32)> {
    let mut f = Fixture::new();
    let small = f.dir.join("small.bus");
    let text = "[model]\nmodel.cfg\n[mass]\n1.2\n[boundingbox]\n1.7\n4.4\n1.5\n0\n0\n0.75\n";
    std::fs::write(&small, text).unwrap();
    f.ty = Arc::new(VehicleType::load_ai(&f.dir, &small).unwrap());
    let mut lit = street(DVec3::new(0.0, 150.0, 0.0), 0.0, 25.0);
    lit.source = 2;
    lit.key = Some(LaneKey {
        tile: (0, 0),
        id: 7,
        path: 0,
    });
    lit.traffic_light = Some((0, 0));
    let mut net = Network {
        lanes: vec![
            street(DVec3::ZERO, 0.0, 150.0),
            lit,
            street(DVec3::new(0.0, 175.0, 0.0), 0.0, 400.0),
        ],
        ..Default::default()
    };
    net.link(1.5);
    let mut t = traffic(&f, net);
    t.lights[0] = TrafficLightController::new(vec![vec![(0, 20.0), (6, 980.0)]], 1000.0);
    let ids: Vec<u64> = (0..n)
        .map(|k| {
            let seed = 0x9E37_79B9u64.wrapping_mul(round * 100 + k + 1);
            let at = if player.is_some() { 125.0 } else { 145.0 } - 9.0 * k as f32;
            let id = add_car(&mut t, &f, 0, at, seed, Some(0.0));
            let st = &mut t.cars.last_mut().unwrap().state;
            super::model::personality(st, seed, false, Some((-0.5, 0.5)));
            id
        })
        .collect();
    let mut out = vec![(f32::INFINITY, 0.0f32); ids.len()];
    let mut furthest = vec![f32::MIN; ids.len()];
    for k in 0..(70.0 / super::fixed_step::SIM_DT) as usize {
        let now = k as f32 * super::fixed_step::SIM_DT - 20.0;
        let bus = (DVec3::new(0.0, 143.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        t.tick(
            super::fixed_step::SIM_DT,
            player.is_some_and(|off| now < off).then_some(bus),
        );
        for (c, (o, far)) in ids.iter().zip(out.iter_mut().zip(&mut furthest)) {
            let Some(c) = t.car_by_id(*c) else { continue };
            *far = far.max(c.state.odometer);
            o.1 = o.1.max(*far - c.state.odometer);
            if c.state.lane != 0 {
                o.0 = o.0.min(now);
            }
        }
    }
    out
}

/// The last car of a queue backed up four metres as soon as the light turned green, having
/// stood behind a standing car for long enough (#4075).
#[test]
fn nobody_in_a_queue_backs_up_when_the_light_turns_green() {
    for (n, player) in [
        (2, None),
        (3, None),
        (10, None),
        (1, Some(3.0)),
        (2, Some(3.0)),
        (1, Some(15.0)),
        (2, Some(15.0)),
    ] {
        for (k, (_, back)) in queue_at_a_light(n, n, player).iter().enumerate() {
            assert!(
                *back < 0.05,
                "car {k} of {n} rolled back {back:.1} m (behind the player: {player:?})"
            );
        }
    }
}

/// Two lanes change places in a junction and only one has a light: while it is red the cars of
/// the other go on, and at its green both streams go in without touching.
#[test]
fn a_stream_without_a_light_weaves_with_one_that_has_one() {
    for (len, lit) in [(20.0, 0), (20.0, 1), (14.0, 0), (14.0, 1)] {
        let line = |x0: f64, y0: f64, x1: f64, y1: f64| {
            let (a, b) = (DVec3::new(x0, y0, 0.0), DVec3::new(x1, y1, 0.0));
            LaneBuilder::polyline(vec![a, b], LaneKind::Street, 3.0)
        };
        let (w, e) = (3.2, 150.0 + len);
        let mut lanes = vec![
            line(0.0, 0.0, 0.0, 150.0),
            line(w, 0.0, w, 150.0),
            line(0.0, 150.0, w, e),
            line(w, 150.0, 0.0, e),
            line(w, e, w, e + 300.0),
            line(0.0, e, 0.0, e + 300.0),
        ];
        for (k, l) in lanes[2..4].iter_mut().enumerate() {
            l.source = 2;
            l.key = Some(LaneKey {
                tile: (0, 0),
                id: 7,
                path: k as u16,
            });
        }
        lanes[2 + lit].traffic_light = Some((0, 0));
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        assert!(net.crossings[2][0].weaves);
        let f = Fixture::new();
        let mut t = traffic(&f, net);
        t.lights[0] = TrafficLightController::new(vec![vec![(0, 25.0), (6, 20.0)]], 45.0);
        let (mut seed, mut at_red, mut at_green, mut waiting) = (0x400, 0, 0, Vec::new());
        for k in 0..(180.0 / super::fixed_step::SIM_DT) as usize {
            for lane in [0, 1] {
                let free = |c: &AiCar| c.state.lane != lane || c.state.s > 25.0;
                if t.cars.iter().all(free) {
                    seed += 0x13;
                    waiting.push((add_car(&mut t, &f, lane, 2.0, seed, Some(10.0)), lane));
                }
            }
            t.tick(super::fixed_step::SIM_DT, None);
            let hit = super::lateral_tests::any_overlap(&t, 0.0);
            assert!(hit.is_none(), "{len} m, light on {lit}: {hit:?}");
            let red = (k as f32 * super::fixed_step::SIM_DT) % 45.0 < 25.0;
            waiting.retain(|&(id, lane)| {
                let waits = (t.cars.iter()).any(|c| c.id == id && c.state.lane == lane);
                at_red += (!waits && red && lane != lit) as usize;
                at_green += (!waits && lane == lit) as usize;
                waits
            });
        }
        assert!(at_red > 20, "{len} m, light on {lit}: {at_red} went at red");
        assert!(
            at_green > 10,
            "{len} m, light on {lit}: {at_green} went at green"
        );
    }
}
