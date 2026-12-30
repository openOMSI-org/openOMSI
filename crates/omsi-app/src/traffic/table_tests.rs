//! The host's cars as a guest sees them.

use super::*;
use omsi_net::traffic_table::loopback::Loopback;
use omsi_sim::ai_traffic::setup::RandomTypes;
use omsi_sim::tick::SimTicks;
use omsi_sim::traffic::{LaneBuilder, LaneKind, Network};
use omsi_sim::{SimClock, VehicleHost, VehicleInstance};

/// A host whose cars drive on straight roads of their own, at `speed`.
fn hosted(cars: usize, speed: f32) -> Traffic {
    let ty = omsi_lan::mods::placeholder::green(&std::env::temp_dir(), [4.3, 1.8, 1.5]);
    let ty = ty.expect("a box");
    // (a guest is only told of cars whose file lies in the content folder)
    let root = ty.def.path.parent().unwrap().to_path_buf();
    let lane = |i: usize| {
        let at = DVec3::new(i as f64 * 4.0, 0.0, 0.0);
        let mut lane = LaneBuilder::arc(at, 0.0, 4000.0, 0.0, 0.0, LaneKind::Street, 3.0);
        lane.speed_limit_kmh = speed * 3.6;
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
#[ignore]
fn zz_cost() {
    let as_main = std::env::var("ZZ_MAIN").is_ok();
    for guests in [1usize, 3, 8] {
        let mut t = hosted(300, 14.0);
        let mut net: Vec<Loopback> = Vec::new();
        let (mut all, mut writes) = (Vec::new(), 0);
        let dt = 1.0 / 60.0f32;
        for f in 0..1800usize {
            t.tick(dt, None);
            if net.len() < guests && f % 37 == 0 {
                let mut l = Loopback::perfect();
                if !as_main {
                    l.sync.share_beat(net.iter().map(|n| &n.sync));
                }
                net.push(l);
            }
            let y = t.sim.cars[0].vehicle.position.y;
            let now = f as f64 / 60.0;
            let t0 = std::time::Instant::now();
            if as_main || net.iter().any(|n| n.sync.due(dt)) {
                t.write_table();
                writes += 1;
            }
            let sent: Vec<_> = net
                .iter_mut()
                .map(|n| {
                    n.sync
                        .publish(&t.table, [600.0, y, 0.0], dt, (now * 1000.0) as u32, now)
                })
                .collect();
            let us = t0.elapsed().as_secs_f64() * 1e6;
            for (n, sent) in net.iter_mut().zip(sent) {
                for d in sent {
                    n.client.on_packet(&d, now);
                }
                if let Some(a) = n.client.take_ack() {
                    n.sync.on_ack(&a);
                }
            }
            if f >= 600 {
                all.push(us);
            }
        }
        let sum: f64 = all.iter().sum();
        all.sort_by(f64::total_cmp);
        println!(
            "cost, {guests} guests, main {as_main}: {:.0} us a second, a frame p99 {:.0} max {:.0} us, {} writes in 30 s, {} cars told",
            sum / 20.0,
            all[all.len() * 99 / 100],
            all[all.len() - 1],
            writes,
            net[0].client.len()
        );
    }
}
