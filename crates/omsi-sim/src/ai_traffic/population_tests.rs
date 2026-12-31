//! The population headless: cars going out of range and coming back, waking without
//! landing on anybody.

use super::admission::{Budgets, Class, Denial, Retry, Verdict, decide_batch};
use super::service_tests::{Fixture, add_car, road};
use super::*;

/// A car that goes out of range drives on as a dormant car and comes back as itself: its
/// id, type, seed and paint, where it has got to meanwhile.
#[test]
fn a_car_keeps_its_identity_across_streaming() {
    let f = Fixture::new();
    let mut t = road(&f);
    let id = add_car(&mut t, &f, 5, 100.0, 8.0);
    for _ in 0..100 {
        t.tick(fixed_step::SIM_DT, None);
    }
    let (seed, scheme, s0) = {
        let c = t.cars.iter().find(|c| c.id == id).unwrap();
        (c.seed, c.scheme, c.state.s)
    };
    let i = t.cars.iter().position(|c| c.id == id).unwrap();
    assert_eq!(t.put_to_sleep(i), id);
    assert!(t.cars.is_empty());
    assert_eq!(t.removals[Removal::Dormant as usize], 1);
    t.time += 10.0;
    t.advance_dormant();
    let reqs = t.wake_requests(&[DVec3::new(0.0, 300.0, 0.0)], 400.0);
    assert_eq!(reqs.len(), 1);
    assert!(
        reqs[0].s > s0 + 15.0,
        "it drove on while asleep: {} -> {}",
        s0,
        reqs[0].s
    );
    let mut b = Budgets::default();
    b.set(Class::Dormant, Some(5));
    assert_eq!(
        decide_batch(&reqs, &mut b, |r| if t.spawn_gap(r.pos) {
            Verdict::Admit
        } else {
            Verdict::Retry(Retry::NoGap)
        }),
        vec![Verdict::Admit]
    );
    let d = t.unregister_dormant(id).unwrap();
    let ty = d.ty.clone();
    let woken = t.wake(
        d,
        VehicleInstance::new(
            ty.clone(),
            crate::VehicleHost::new(crate::SimClock::default()),
        ),
    );
    let c = t.cars.iter().find(|c| c.id == woken).unwrap();
    assert_eq!((c.id, c.seed, c.scheme), (id, seed, scheme));
    assert!(Arc::ptr_eq(&c.vehicle.ty, &ty));
    assert!((c.state.s - reqs[0].s).abs() < 0.5);
}

/// Waking never puts a car onto another: not onto one on the road, not onto one woken in
/// the same pass; a car whose ground is not loaded stays asleep. They wake in the order
/// they went to sleep.
#[test]
fn waking_never_creates_an_overlap() {
    let f = Fixture::new();
    let mut t = road(&f);
    add_car(&mut t, &f, 1, 200.0, 0.0);
    let sleeper = |id: u64, s: f32| DormantCar {
        id,
        ty: f.ty.clone(),
        kind: LaneKind::Street,
        lane: 0,
        s,
        speed: 5.0,
        seed: id,
        scheme: None,
        walk: id | 1,
    };
    t.dormant = vec![
        sleeper(10, 205.0),
        sleeper(11, 400.0),
        sleeper(12, 404.0),
        sleeper(13, 700.0),
        sleeper(14, 900.0),
    ];
    let reqs = t.wake_requests(&[DVec3::new(0.0, 500.0, 0.0)], 1000.0);
    assert_eq!(
        reqs.iter().map(|r| r.dormant.unwrap()).collect::<Vec<_>>(),
        vec![10, 11, 12, 13, 14]
    );
    let mut b = Budgets::default();
    b.set(Class::Dormant, Some(10));
    let verdicts = decide_batch(&reqs, &mut b, |r| {
        if r.dormant == Some(13) {
            Verdict::Deny(Denial::NoGround)
        } else if t.spawn_gap(r.pos) {
            Verdict::Admit
        } else {
            Verdict::Retry(Retry::NoGap)
        }
    });
    assert_eq!(
        verdicts,
        vec![
            Verdict::Retry(Retry::NoGap),
            Verdict::Admit,
            Verdict::Retry(Retry::NoGap),
            Verdict::Deny(Denial::NoGround),
            Verdict::Admit
        ]
    );
    for (r, v) in reqs.iter().zip(&verdicts) {
        if *v == Verdict::Admit {
            let d = t.unregister_dormant(r.dormant.unwrap()).unwrap();
            let ty = d.ty.clone();
            t.wake(
                d,
                VehicleInstance::new(ty, crate::VehicleHost::new(crate::SimClock::default())),
            );
        }
    }
    assert_eq!(
        t.dormant.iter().map(|d| d.id).collect::<Vec<_>>(),
        vec![10, 12, 13]
    );
    for (k, a) in t.cars.iter().enumerate() {
        for b in &t.cars[k + 1..] {
            assert!(
                (a.vehicle.position - b.vehicle.position).length() >= admission::SPAWN_GAP,
                "{} and {}",
                a.id,
                b.id
            );
        }
    }
}

/// A LAN client decides nothing about who is on the road: the host does.
#[test]
fn a_lan_client_admits_nobody() {
    let f = Fixture::new();
    let mut t = road(&f);
    t.mirror = true;
    t.admission
        .submit(
            0.0,
            Class::Street,
            (0, 50.0),
            (DVec3::new(0.0, 50.0, 0.0), 0.0),
            None,
        )
        .unwrap();
    let mut b = Budgets::default();
    b.set(Class::Street, Some(10));
    let host = !t.is_mirror();
    assert!(
        t.admission
            .pass(0.0, host, &mut b, |_| Verdict::Admit)
            .is_empty()
    );
    assert_eq!(t.admission.denied[Denial::NotHost as usize], 1);
}

/// `[AIMaxCountScheduled]`: the timetable's vehicles have their own budget.
#[test]
fn the_timetable_has_a_budget_of_its_own() {
    let f = Fixture::new();
    let mut t = road(&f);
    assert_eq!(t.scheduled_room(), None);
    t.max_scheduled = 2;
    add_car(&mut t, &f, 1, 100.0, 0.0);
    assert_eq!(t.scheduled_room(), Some(2), "random cars do not count");
    t.cars[0].state.route = vec![0];
    assert_eq!(t.scheduled_room(), Some(1));
    t.no_timetable_buses = true;
    assert_eq!(t.scheduled_room(), Some(0));
}

/// A lane's spawn density weighs each group's rule there by how much traffic the map makes
/// of that group: a lane open only to a rare group stays nearly empty.
#[test]
fn a_lane_open_only_to_a_rare_group_spawns_little() {
    use super::scenario_tests::{Fixture, street};
    use super::setup::RandomTypes;
    let f = Fixture::new();
    let lane = |x: f64, rules: Vec<(u16, f32)>| {
        let mut l = street(DVec3::new(x, 0.0, 0.0), 0.0, 100.0);
        l.group_density = rules;
        l
    };
    // the delivery vans' rule of 2.5 only, cars at their default beside a tow truck rule of
    // 4, tow trucks only (4 at a fortieth of the cars' traffic, so 0.1), and cars at 0.8
    // with the vans at their 2.5 (at half the cars' traffic: 1.25); then one without rules
    let lanes = vec![
        lane(0.0, vec![(0, 0.0), (1, 2.5)]),
        lane(10.0, vec![(2, 4.0)]),
        lane(20.0, vec![(0, 0.0), (2, 4.0)]),
        lane(30.0, vec![(0, 0.8), (1, 2.5)]),
        lane(40.0, Vec::new()),
    ];
    let mut net = Network {
        lanes,
        ..Default::default()
    };
    net.build_grid();
    net.compute_reach();
    let group = |name: &str, factor: f32| omsi_map::ailists::UnschedGroup {
        name: name.into(),
        factor,
        densities: Vec::new(),
    };
    let random = RandomTypes {
        types: (0..3)
            .map(|g| (f.ty.clone(), 1.0, LaneKind::Street, g))
            .collect(),
        groups: vec![group("cars", 2.0), group("vans", 1.0), group("tow", 0.05)],
        group_curves: true,
        group_uvg: vec![Some(0), Some(1), Some(2)],
        uvg_defaults: vec![1, 0, 0],
    };
    let t = TrafficSim::assemble(
        &f.dir,
        net,
        random,
        Vec::new(),
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    );
    let d: Vec<f32> = t.net.lanes.iter().map(|l| l.density).collect();
    assert!((d[0] - 1.25).abs() < 1e-4, "{d:?}");
    assert!((d[1] - 1.0).abs() < 1e-4, "{d:?}");
    assert!((d[2] - 0.1).abs() < 1e-4, "{d:?}");
    assert!((d[3] - 1.25).abs() < 1e-4, "{d:?}");
    assert!((d[4] - 1.0).abs() < 1e-4, "{d:?}");
    // a very rare group keeps its lane a little above 0
    let mut l = lane(0.0, vec![(0, 0.0), (2, 4.0)]);
    l.density = 4.0;
    let mut t = t;
    t.groups[2].factor = 0.0004;
    assert_eq!(
        t.spawn_density(&l),
        Some(super::density::SPAWN_DENSITY_FLOOR)
    );
}

#[test]
fn jammed_dormant_cars_expire_after_the_lifetime() {
    let f = Fixture::new();
    let mut t = road(&f);
    t.net.lanes[0] = crate::traffic::LaneBuilder::arc(
        DVec3::ZERO,
        0.0,
        10000.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    t.net.build_grid();
    t.net.compute_reach();
    t.dormant.push(DormantCar {
        id: 44,
        ty: f.ty.clone(),
        kind: LaneKind::Street,
        lane: 0,
        s: 50.0,
        speed: 5.0,
        seed: 44,
        scheme: None,
        walk: 45,
    });
    t.dormant_age.insert(44, 0.0);
    t.dormant_stuck.insert(44, true);
    for _ in 0..29 {
        t.time += 10.0;
        t.advance_dormant();
    }
    assert_eq!(t.dormant_age[&44], 290.0);
    assert_eq!(t.dormant.len(), 1);
    t.time += 10.0;
    t.advance_dormant();
    assert!(t.dormant.is_empty());
}

#[test]
fn normally_moving_dormant_cars_keep_their_original_lifetime() {
    let f = Fixture::new();
    let mut t = road(&f);
    t.net.lanes[0] = crate::traffic::LaneBuilder::arc(
        DVec3::ZERO,
        0.0,
        10000.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.0,
    );
    t.net.build_grid();
    t.net.compute_reach();
    t.dormant.push(DormantCar {
        id: 45,
        ty: f.ty.clone(),
        kind: LaneKind::Street,
        lane: 0,
        s: 50.0,
        speed: 12.0,
        seed: 45,
        scheme: None,
        walk: 45,
    });
    t.dormant_age.insert(45, 0.0);
    t.dormant_stuck.insert(45, false);
    for _ in 0..31 {
        t.time += 10.0;
        t.advance_dormant();
    }
    assert_eq!(t.dormant.len(), 1);
}

#[test]
fn local_congestion_and_lane_capacity_change_admission() {
    let f = Fixture::new();
    let mut t = road(&f);
    assert!(t.lane_capacity_available(0));
    let jammed = add_car(&mut t, &f, 100, 100.0, 0.0);
    let car = t.cars.iter_mut().find(|car| car.id == jammed).unwrap();
    car.vehicle.ground = Some(Arc::new(|_x: f64, _y: f64| Some(0.0)));
    car.stopped = 31.0;
    assert_eq!(t.local_congestion(&[DVec3::new(0.0, 0.0, 0.0)], 400.0), 1.0);

    for id in 101..252 {
        add_car(&mut t, &f, id, 100.0 + (id as f32 - 101.0) * 8.0, 8.0);
    }
    assert!(!t.lane_capacity_available(0));
    assert_eq!(super::TrafficSim::congestion_target_scale(1.0), 0.25);
}

#[test]
fn lane_capacity_reservations_cover_a_whole_batch() {
    let f = Fixture::new();
    let mut t = road(&f);
    t.net.lanes[0] =
        crate::traffic::LaneBuilder::arc(DVec3::ZERO, 0.0, 100.0, 0.0, 0.0, LaneKind::Street, 3.0);
    t.net.build_grid();
    t.net.compute_reach();
    for id in 100..109 {
        add_car(&mut t, &f, id, 10.0 + (id - 100) as f32 * 8.0, 8.0);
    }
    // (100 m: ten cars; nine on it, so one more, and none with one reserved)
    assert_eq!(t.lane_capacity(0), Some(10));
    assert!(t.lane_capacity_available_with_reserved(0, 0));
    assert!(!t.lane_capacity_available_with_reserved(0, 1));

    t.dormant.push(DormantCar {
        id: 200,
        ty: f.ty.clone(),
        kind: LaneKind::Street,
        lane: 0,
        s: 50.0,
        speed: 8.0,
        seed: 200,
        scheme: None,
        walk: 201,
    });
    assert!(t.lane_capacity_available_for_transfer(0));
}

#[test]
fn congestion_target_scale_is_bounded_and_lane_capacity_is_measured() {
    use super::dormant::{JAM_CAR_SPACING_M, JAM_DENSITY_FRACTION};
    assert_eq!(super::TrafficSim::congestion_target_scale(0.0), 1.0);
    assert_eq!(super::TrafficSim::congestion_target_scale(1.0), 0.25);
    let jam_density = JAM_DENSITY_FRACTION / JAM_CAR_SPACING_M;
    assert!(
        (jam_density - 0.1).abs() < 1e-6,
        "the lane limit is three quarters of an approximate jam density"
    );
}

#[test]
fn the_ai_paints_are_drawn_from_every_scheme_of_the_type() {
    let mut seen = std::collections::HashSet::new();
    for h in 0..200u64 {
        let set = super::spread_schemes(11, h.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        assert_eq!(set.len(), super::AI_SCHEMES);
        assert!(set.iter().all(|&i| i < 11));
        assert_eq!(
            set.iter().collect::<std::collections::HashSet<_>>().len(),
            set.len()
        );
        seen.extend(set);
    }
    assert_eq!(seen.len(), 11);
    assert_eq!(super::spread_schemes(3, 7).len(), 3);
    assert!(super::spread_schemes(0, 7).is_empty());
    let salted =
        |salt: u64| super::spread_schemes(11, omsi_script::mix_seed(salt ^ 0xcbf2_9ce4_8422_2325));
    assert_eq!(salted(1), salted(1), "the same salt gives the same four");
    assert!(
        (2..20).any(|s| salted(s) != salted(1)),
        "another salt gives others"
    );
    assert_eq!(
        super::spread_schemes(11, 0x1_0000_0003),
        vec![7, 6, 5, 4],
        "the same on 32 and 64 bits: the hash is reduced as a u64"
    );
}

/// A dormant car that has got to a red light is not woken with its front at the line: the
/// light no longer held it there and it drove into the junction on red (#4266). It wakes
/// once the light lets it go; one further back wakes at once.
#[test]
fn a_dormant_car_is_not_woken_at_the_line_of_a_red_light() {
    let f = Fixture::new();
    let mut t = road(&f);
    // (lane 0 runs into a junction lane behind a light 200 m on)
    {
        let mut tail = t.net.lanes[0].clone();
        tail.points = tail
            .points
            .iter()
            .map(|p| *p + DVec3::new(0.0, 1500.0, 0.0))
            .collect();
        tail.traffic_light = Some((0, 0));
        t.net.lanes.push(tail);
    }
    let light_lane = t.net.lanes.len() - 1;
    t.net.link(1.5);
    t.net.build_grid();
    t.net.compute_reach();
    assert_eq!(t.net.lanes[0].next, vec![light_lane]);
    t.lights
        .push(TrafficLightController::new(vec![vec![(0, 1000.0)]], 1000.0));
    let sleeper = |id: u64, s: f32| DormantCar {
        id,
        ty: f.ty.clone(),
        kind: LaneKind::Street,
        lane: 0,
        s,
        speed: 8.0,
        seed: id,
        scheme: None,
        walk: id | 1,
    };
    t.dormant = vec![
        sleeper(20, 1498.0),
        sleeper(21, 1480.0),
        sleeper(22, 1300.0),
    ];
    let woken = |t: &TrafficSim| -> Vec<u64> {
        t.wake_requests(&[DVec3::new(0.0, 1400.0, 0.0)], 400.0)
            .iter()
            .filter_map(|r| r.dormant)
            .collect()
    };
    assert_eq!(woken(&t), vec![22], "woken at or just before the red light");
    t.lights[0].lights[0] = vec![(6, 1000.0)];
    assert_eq!(woken(&t), vec![20, 21, 22], "the light let them go");
}

/// Each player's street target follows the jam around that player only: a clear host next
/// to a jammed LAN player keeps its full target while the other's is cut, and the reverse.
#[test]
fn congestion_is_scoped_to_each_player() {
    let f = Fixture::new();
    let mut t = road(&f);
    let jammed = add_car(&mut t, &f, 100, 100.0, 0.0);
    let car = t.cars.iter_mut().find(|car| car.id == jammed).unwrap();
    car.vehicle.ground = Some(Arc::new(|_x: f64, _y: f64| Some(0.0)));
    car.stopped = 31.0;
    let at_jam = DVec3::new(0.0, 0.0, 0.0);
    let clear = DVec3::new(10_000.0, 10_000.0, 0.0);
    // host clear, remote player in the jam - then the other way round
    for (host, remote) in [(clear, at_jam), (at_jam, clear)] {
        let scales = [host, remote].map(|c| t.congestion_scale_at(c, 400.0));
        let expected = [host, remote].map(|c| if c == at_jam { 0.25 } else { 1.0 });
        assert_eq!(scales, expected);
    }
}

/// The cars out of range spread over the streets as those on the road do: into one the map
/// gives a tenth of the traffic goes about every twentieth car, not every other one.
#[test]
fn cars_out_of_range_turn_into_a_quiet_street_as_seldom_as_the_others() {
    let f = Fixture::new();
    let mut t = road(&f);
    let lane = |from: DVec3, to: DVec3, source: u32, density: f32| {
        let mut l = crate::traffic::LaneBuilder::polyline(vec![from, to], LaneKind::Street, 3.0);
        (l.source, l.density) = (source, density);
        l
    };
    let (node, far) = (DVec3::new(0.0, 100.0, 0.0), DVec3::new(0.0, 120.0, 0.0));
    let right = DVec3::new(8.0, 119.0, 0.0);
    t.net = Network {
        lanes: vec![
            lane(DVec3::ZERO, node, 1, 1.0),
            lane(node, far, 2, 1.0),
            lane(node, right, 2, 1.0),
            lane(far, far + DVec3::Y * 2000.0, 1, 1.0),
            lane(right, right + (right - node) * 100.0, 1, 0.1),
        ],
        ..Default::default()
    };
    t.net.link(1.5);
    t.net.compute_reach();
    assert_eq!(t.net.lanes[0].next, vec![1, 2]);
    t.dormant = (0..1000)
        .map(|k| DormantCar {
            id: k,
            ty: f.ty.clone(),
            kind: LaneKind::Street,
            lane: 0,
            s: 95.0,
            speed: 8.0,
            seed: k,
            scheme: None,
            walk: k.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        })
        .collect();
    t.time += 10.0;
    t.advance_dormant();
    let off = t
        .dormant
        .iter()
        .filter(|d| [2, 4].contains(&d.lane))
        .count();
    assert_eq!(t.dormant.len(), 1000);
    assert!((20..100).contains(&off), "{off} of 1000 turned off");
}
