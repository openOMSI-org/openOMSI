//! #3441: a car at a red light that made room for a honking bus waits there for the light,
//! past its stop line and past `HOLD_MAX`, and makes no room into the junction's crossing
//! traffic where the paths cross right after the line.

use super::scenario_tests::{Fixture, street};
use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::horn_events::HornPress;
use crate::traffic::{LaneKey, TrafficLightController};

/// Four straight roads meeting at a junction object whose paths are `2 * half` m long
/// (as `scenario_tests::crossroads`): lanes 0..4 in, 4..8 the paths, 8..12 out; light 0
/// on the north-south paths, light 1 on the east-west ones.
fn junction(half: f64) -> Network {
    let o = 1.75;
    let dirs = [
        (DVec3::new(o, -half, 0.0), 0.0),
        (DVec3::new(-half, -o, 0.0), 90.0),
        (DVec3::new(-o, half, 0.0), 180.0),
        (DVec3::new(half, o, 0.0), 270.0),
    ];
    let back = |p: DVec3, h: f64, d: f64| {
        let r = h.to_radians();
        p - DVec3::new(r.sin() * d, r.cos() * d, 0.0)
    };
    let mut lanes = Vec::new();
    for &(p, h) in &dirs {
        lanes.push(street(back(p, h, 150.0), h, 150.0));
    }
    for (k, &(p, h)) in dirs.iter().enumerate() {
        let mut l = street(p, h, 2.0 * half);
        l.source = 2;
        l.key = Some(LaneKey {
            tile: (0, 0),
            id: 1,
            path: k as u16,
        });
        lanes.push(l);
    }
    for k in 0..4 {
        let end = lanes[4 + k].end();
        lanes.push(street(end, dirs[k].1, 150.0));
    }
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.link(1.5);
    for (l, light) in [(4, 0), (6, 0), (5, 1), (7, 1)] {
        net.lanes[l].traffic_light = Some((light, 0));
    }
    net
}

fn sim(f: &Fixture, mut net: Network) -> TrafficSim {
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let ctls = (0..2)
        .map(|_| TrafficLightController::new(vec![vec![(6, 1000.0)]], 0.0))
        .collect();
    TrafficSim::assemble(
        &f.dir,
        net,
        random,
        ctls,
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    )
}

/// Light `c` shows `state` from now on (6 green, 0 red).
fn show(t: &mut TrafficSim, c: usize, state: i32) {
    t.lights[c].lights[0] = vec![(state, 1000.0)];
}

fn ticks(t: &mut TrafficSim, secs: f32) {
    // (as `fixed_step` steps it: the horns pressed since the last step, then the step)
    for _ in 0..(secs / super::fixed_step::SIM_DT).round() as usize {
        t.hear_horns();
        t.tick(super::fixed_step::SIM_DT, None);
    }
}

fn get(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars
        .iter()
        .find(|c| c.id == id)
        .expect("the car is still there")
}

/// A car coming up from the south (lane 0) to the red light at the junction, standing at it.
fn waiting_at_red(t: &mut TrafficSim, f: &Fixture) -> u64 {
    show(t, 0, 0);
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        125.0,
        f.ty.clone(),
        0x9e37 + 1,
        None,
        Some(1),
        Some(0.0),
        None,
    );
    t.cars.iter_mut().find(|c| c.id == 1).unwrap().fresh = 0.0;
    ticks(t, 20.0);
    let c = get(t, 1);
    assert_eq!(c.state.lane, 0, "it waits on its road");
    assert!(c.state.speed < 0.1, "standing at the red");
    assert!(
        150.0 - (c.state.s + c.state.front) < 3.0,
        "at the stop line"
    );
    1
}

/// The player's bus right behind car `id`, honking once.
fn honk(t: &mut TrafficSim, id: u64) {
    let press = HornPress {
        key: 7,
        position: get(t, id).vehicle.position - DVec3::new(0.0, 14.0, 0.0),
        heading: 0.0,
        bounding_box: [2.5, 12.0, 3.0, 0.0, 0.0, 1.5],
    };
    t.horns.note_count(0, press);
    t.horns.note_count(1, press);
}

#[test]
fn past_its_line_it_waits_for_the_red_and_beyond_hold_max() {
    let f = Fixture::new();
    let mut t = sim(&f, junction(12.0));
    let id = waiting_at_red(&mut t, &f);
    honk(&mut t, id);
    ticks(&mut t, 8.0);
    let c = get(&t, id);
    assert!(
        c.horn_room.is_some_and(|w| w.moved.is_some()),
        "it made room: {:?}",
        c.horn_room
    );
    assert!(
        c.state.lateral.abs() > 0.3,
        "over towards the kerb ({:.2})",
        c.state.lateral
    );
    let y = c.vehicle.position.y;
    // longer than `HOLD_MAX` on red: it stays where it made room
    for _ in 0..120 {
        ticks(&mut t, 1.0);
        let c = get(&t, id);
        assert!(
            c.vehicle.position.y - y < 0.5,
            "it rolled on on the red ({:.2} m)",
            c.vehicle.position.y - y
        );
    }
    show(&mut t, 0, 6);
    ticks(&mut t, 12.0);
    assert!(
        get(&t, id).vehicle.position.y - y > 10.0,
        "on green it drives on"
    );
}

#[test]
fn where_the_paths_cross_right_after_the_line_it_makes_no_room() {
    let f = Fixture::new();
    // (paths 5 m long: the east-west ones cross its way 0.75 m after its stop line)
    let mut t = sim(&f, junction(2.5));
    let id = waiting_at_red(&mut t, &f);
    let before = get(&t, id).state.s;
    honk(&mut t, id);
    // (it hears the honk and means to answer: the move itself is what it turns down)
    let mut heard = false;
    for _ in 0..80 {
        ticks(&mut t, 0.1);
        let c = get(&t, id);
        assert!(
            c.horn_room.is_none_or(|w| w.moved.is_none()),
            "it made room: {:?}",
            c.horn_room
        );
        heard |= c.horn_room.is_some();
    }
    assert!(heard, "it never heard the honk");
    let c = get(&t, id);
    assert!(
        c.horn_room.is_none(),
        "it is still about to make room: {:?}",
        c.horn_room
    );
    assert!(
        c.state.lateral.abs() < 0.05,
        "it moved over ({:.2})",
        c.state.lateral
    );
    assert_eq!(c.state.lane, 0, "it rolled into the junction");
    assert!(c.state.s - before < 0.3, "it rolled forward");
}

#[test]
fn a_car_standing_away_from_any_junction_keeps_its_place() {
    let f = Fixture::new();
    // (a plain joint of the road 150 m on, no light and nobody to give way to)
    let mut net = Network {
        lanes: vec![
            street(DVec3::ZERO, 0.0, 150.0),
            street(DVec3::new(0.0, 150.0, 0.0), 0.0, 150.0),
        ],
        ..Default::default()
    };
    net.link(1.5);
    let mut t = sim(&f, net);
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        140.0,
        f.ty.clone(),
        0x9e37 + 1,
        None,
        Some(1),
        Some(0.0),
        None,
    );
    // standing there, as behind something stopped
    for _ in 0..(6.0 / super::fixed_step::SIM_DT) as usize {
        let c = t.cars.iter_mut().find(|c| c.id == 1).unwrap();
        c.fresh = 0.0;
        c.state.speed = 0.0;
        c.stopped = 5.0;
        c.state.s = 140.0;
        if t.time > 1.0 && t.horn_heard == 0 {
            honk(&mut t, 1);
        }
        t.hear_horns();
        t.tick(super::fixed_step::SIM_DT, None);
        assert_eq!(get(&t, 1).horn_room, None, "it answered the horn");
    }
    assert!(t.horn_heard > 0, "the horn was heard");
}

/// What moves beside a short manoeuvre is looked for at the right place and time all along
/// it, however close together the places looked at.
#[test]
fn a_short_move_sees_a_moving_vehicle_at_its_end() {
    let f = Fixture::new();
    let mut t = sim(&f, junction(12.0));
    let id = waiting_at_red(&mut t, &f);
    // (the crossing car itself, elsewhere: only its footprint below is looked at)
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        2,
        20.0,
        f.ty.clone(),
        0x9e37 + 2,
        None,
        Some(2),
        Some(0.0),
        None,
    );
    let at = |id: u64| t.cars.iter().position(|c| c.id == id).unwrap();
    let (i, crossing) = (at(id), at(2));
    let car = &t.cars[i];
    let (pos, front) = (car.vehicle.position, car.state.front as f64);
    // a car crossing 2 m ahead of its bumper, coming from the left at 2 m/s: its nose is over
    // the way's end only once the move gets there
    let (half_len, half_w) = (2.0, 0.4);
    let reach = car.half_width as f64;
    let feet = super::foot_grid::Feet::new(vec![Footprint {
        car: crossing,
        center: DVec2::new(pos.x - reach - half_len - 1.0, pos.y + front + 2.4),
        fwd: DVec2::X,
        right: DVec2::NEG_Y,
        half_len,
        half_w,
        speed: 2.0,
        z: pos.z,
    }]);
    let way = |d: f32| pos + DVec3::new(0.0, d as f64, 0.0);
    let blocked = |len: f32| t.ghost_blocked(i, &way, (len, len / 6.0), &feet, &[], &[]);
    assert!(blocked(2.5).is_some(), "it drives into the crossing car");
    assert!(blocked(1.0).is_none(), "well short of it all is clear");
}
