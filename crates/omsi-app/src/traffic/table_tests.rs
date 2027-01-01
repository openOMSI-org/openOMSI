//! The host's cars as a guest sees them.

use super::*;
use omsi_net::traffic_table::loopback::Loopback;
use omsi_sim::ai_traffic::setup::RandomTypes;
use omsi_sim::tick::SimTicks;
use omsi_sim::traffic::{LaneBuilder, LaneKind, Network};
use omsi_sim::{SimClock, VehicleHost, VehicleInstance};

/// A host whose cars drive on straight roads of their own, at `speed`.
pub(in crate::traffic) fn hosted(cars: usize, speed: f32) -> Traffic {
    let ty = omsi_lan::mods::placeholder::green(&std::env::temp_dir(), [4.3, 1.8, 1.5]);
    let ty = ty.expect("a box");
    // (a guest is only told of cars whose file lies in the content folder)
    let root = ty.def.path.parent().unwrap().to_path_buf();
    let lane = |i: usize| {
        let at = DVec3::new(i as f64 * 4.0, 0.0, 0.0);
        let mut lane = LaneBuilder::arc(at, 0.0, 4000.0, 0.0, 0.0, LaneKind::Street, 3.0);
        lane.speed_limit_kmh = Some(speed * 3.6);
        lane
    };
    let mut net = Network {
        lanes: (0..cars).map(lane).collect(),
        ..Default::default()
    };
    net.link(1.5);
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let nothing = (Vec::new(), Vec::new());
    let sim = TrafficSim::assemble(
        &root,
        net,
        random,
        Vec::new(),
        Default::default(),
        nothing,
        Vec::new(),
        (1.0, 0),
        0,
    );
    let mut t = Traffic::with_sim(sim, &root);
    t.table_on = true;
    for i in 0..cars {
        let v = VehicleInstance::new(ty.clone(), VehicleHost::new(SimClock::default()));
        t.sim.place_car(
            v,
            LaneKind::Street,
            i,
            20.0,
            ty.clone(),
            7 + i as u64,
            None,
            None,
            Some(speed),
            None,
        );
    }
    t
}

/// A host's frames take uneven times, some more than the ticks a frame may run: a guest sees
/// its car drive as far as its speed says all the same.
#[test]
fn a_guest_sees_a_car_drive_evenly_whatever_the_hosts_frames() {
    let mut t = hosted(1, 30.0);
    let mut ticks = SimTicks::default();
    let mut net = Loopback::perfect();
    let mut last: Option<(f64, f64)> = None;
    let (mut worst, mut seen) = (0.0f64, 0);
    for ms in [8.0, 25.0, 60.0, 8.0, 90.0, 8.0, 17.0]
        .iter()
        .cycle()
        .take(1500)
    {
        let dt = ms / 1000.0f32;
        let n = ticks.step.advance(dt).n;
        for _ in 0..n {
            t.tick(ticks.step.dt(), None);
        }
        t.behind = ticks.behind_time();
        t.write_table();
        let y = t.sim.cars[0].vehicle.position.y;
        net.step(&t.table, [0.0, y, 0.0], dt);
        let at = net.now * 1000.0 - 200.0;
        let Some(id) = net.client.ids().next() else {
            continue;
        };
        let y = net.client.sample(id, at).unwrap().pos[1];
        if let Some((was, y0)) = last.filter(|_| net.now > 20.0) {
            let speed = f64::from(t.sim.cars[0].state.speed);
            assert!(speed > 20.0, "it drives: {speed}");
            seen += 1;
            worst = worst.max((y - y0 - speed * (at - was) / 1000.0).abs());
        }
        last = Some((at, y));
    }
    println!("{seen} steps, off by {worst:.3} m at most");
    assert!(seen > 500, "the guest saw the car {seen} times");
    assert!(worst < 0.06, "a step off by {worst} m");
}

#[test]
fn the_bicycle_is_loaded_with_the_cyclists_on_and_never_drawn_as_a_car() {
    let mut t = hosted(0, 10.0);
    let ty = omsi_lan::mods::placeholder::green(&std::env::temp_dir(), [0.6, 1.8, 1.5]);
    t.sim.cyclists.bicycle = ty;
    t.sim.cyclists.on = true;
    assert_eq!((t.random_sets().len(), t.standing_sets().len()), (0, 1));
    t.sim.cyclists.on = false;
    assert!(t.standing_sets().is_empty());
}
