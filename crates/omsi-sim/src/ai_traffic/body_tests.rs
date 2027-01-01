//! Whole scenes for the body's side of the traffic, run headless: the planner keeping to
//! its body (`body_link`) and the bodies keeping out of the scenery (`scenery`).

use super::*;
use crate::ai_traffic::setup::RandomTypes;
use crate::traffic::{BODY_MAX_LEAD, BODY_SLACK, LaneBuilder};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A vehicle type with no model and no scripts, in a folder of its own.
pub(super) struct Fixture {
    dir: std::path::PathBuf,
    pub ty: Arc<VehicleType>,
}

impl Fixture {
    pub fn new() -> Fixture {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "omsi-traffic-body-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("car.bus"), "[model]\nmodel.cfg\n[mass]\n7\n").unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        let ty = Arc::new(VehicleType::load_ai(&dir, &dir.join("car.bus")).unwrap());
        Fixture { dir, ty }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn traffic(f: &Fixture, mut net: Network) -> TrafficSim {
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
    TrafficSim::assemble(
        &f.dir,
        net,
        random,
        Vec::new(),
        HashMap::new(),
        (Vec::new(), Vec::new()),
        Vec::new(),
        (1.0, 0),
        0,
    )
}

pub(super) fn add_car(
    t: &mut TrafficSim,
    f: &Fixture,
    lane: usize,
    s: f32,
    seed: u64,
    speed: Option<f32>,
) -> u64 {
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    t.place_car(
        vehicle,
        LaneKind::Street,
        lane,
        s,
        f.ty.clone(),
        seed,
        None,
        None,
        speed,
        None,
    )
}

pub(super) fn car(t: &TrafficSim, id: u64) -> &AiCar {
    t.cars
        .iter()
        .find(|c| c.id == id)
        .expect("the car is there")
}

#[test]
fn traffic_pedals_drive_script_engine_load_and_braking() {
    let mut f = Fixture::new();
    let scripted = crate::timetable_run::tests::script_test_vehicle(
        "{frame}\n(L.L.Throttle) (S.L.engine_throttle_injection)\n(L.L.Brake) (S.L.brake_seen)\n{end}\n",
        "Throttle\nBrake\nengine_throttle_injection\nbrake_seen\n",
        "",
    );
    Arc::get_mut(&mut f.ty).unwrap().program = scripted.ty.program.clone();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let id = add_car(&mut t, &f, 0, 10.0, 42, Some(0.0));
    for _ in 0..250 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(
        c.state.speed > 0.5,
        "speed {} cmd {} held {} why {:?}",
        c.state.speed,
        c.state.cmd,
        c.state.held,
        c.why
    );
    assert!(c.vehicle.var("engine_throttle_injection").unwrap() > 0.0);
    assert_eq!(c.vehicle.var("brake_seen"), Some(0.0));

    t.net.lanes[0].speed_limit_kmh = Some(3.0);
    for _ in 0..10 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(c.state.cmd < 0.0);
    assert_eq!(c.vehicle.var("engine_throttle_injection"), Some(0.0));
    assert!(c.vehicle.var("brake_seen").unwrap() > 0.0);
    assert!((0.0..=1.0).contains(&c.vehicle.physics.controls.brake));
}

#[test]
fn bicycle_script_keeps_pedalling_at_cruise_but_not_when_braking() {
    let mut f = Fixture::new();
    let scripted = crate::timetable_run::tests::script_test_vehicle(
        "{frame}\n(L.L.Throttle) (S.L.pedalling)\n(L.L.Brake) (S.L.brake_seen)\n{end}\n",
        "Throttle\nBrake\npedalling\nbrake_seen\n",
        "",
    );
    let ty = Arc::get_mut(&mut f.ty).unwrap();
    ty.def.path = "Vehicles/TH_Fahrrad/TH_Fahrrad.ovh".into();
    ty.def.mass = 0.3;
    ty.program = scripted.ty.program.clone();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let id = add_car(&mut t, &f, 0, 10.0, 42, Some(0.0));
    for _ in 0..40 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(c.state.speed > 0.0);
    assert!(c.vehicle.var("pedalling").unwrap() > 0.0);
    assert_eq!(c.vehicle.var("brake_seen"), Some(0.0));

    for _ in 0..960 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!((c.state.speed * 3.6 - 15.0).abs() < 0.1);
    assert!(c.state.cmd.abs() < 0.01);
    assert_eq!(c.vehicle.var("pedalling"), Some(0.85));

    t.net.lanes[0].speed_limit_kmh = Some(3.0);
    for _ in 0..10 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(c.state.cmd < 0.0);
    assert!(c.vehicle.physics.controls.brake > 0.0);
    assert_eq!(c.vehicle.var("pedalling"), Some(0.0));
    assert!(c.vehicle.var("brake_seen").unwrap() > 0.0);

    for _ in 0..650 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!((0.05..1.7).contains(&c.state.speed));
    assert!(c.state.cmd.abs() < 0.01);
    assert_eq!(c.vehicle.var("pedalling"), Some(0.85));
    assert_eq!(c.vehicle.var("brake_seen"), Some(0.0));

    let stopped_bus = (
        DVec3::new(0.0, f64::from(c.state.s + 14.0), 0.0),
        0.0,
        6.0,
        1.25,
        0.0,
    );
    for _ in 0..1000 {
        t.advance(0.02, Some(stopped_bus));
    }
    let c = car(&t, id);
    assert!(c.state.speed < 0.05 && c.state.held);
    assert_eq!(c.vehicle.var("pedalling"), Some(0.0));
    assert_eq!(c.vehicle.var("brake_seen"), Some(1.0));
}

#[test]
fn bicycle_following_slower_vehicle_pedals_at_steady_speed_and_non_bicycle_does_not() {
    let mut f = Fixture::new();
    let scripted = crate::timetable_run::tests::script_test_vehicle(
        "{frame}\n(L.L.Throttle) (S.L.pedalling)\n(L.L.Brake) (S.L.brake_seen)\n{end}\n",
        "Throttle\nBrake\npedalling\nbrake_seen\n",
        "",
    );
    let ty = Arc::get_mut(&mut f.ty).unwrap();
    ty.def.path = "Vehicles/TH_Fahrrad/TH_Fahrrad.ovh".into();
    ty.def.mass = 0.3;
    ty.program = scripted.ty.program.clone();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 2000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    // Lead cyclist capped at 12 km/h, follower capable of 20 km/h catching up and cruising behind.
    let lead_id = add_car(&mut t, &f, 0, 50.0, 42, Some(12.0));
    let follow_id = add_car(&mut t, &f, 0, 10.0, 47, Some(20.0));
    t.cars
        .iter_mut()
        .find(|c| c.id == lead_id)
        .unwrap()
        .state
        .max_speed_kmh = 12.0;
    t.cars
        .iter_mut()
        .find(|c| c.id == follow_id)
        .unwrap()
        .state
        .max_speed_kmh = 20.0;

    let mut braked_while_closing = false;
    let mut steady_ticks = 0usize;
    let mut steady_pedalling = 0usize;
    for tick in 0..2000 {
        t.advance(0.02, None);
        let c = car(&t, follow_id);
        let thr = c.vehicle.var("pedalling").unwrap();
        let brk = c.vehicle.var("brake_seen").unwrap();
        assert!(
            !(thr > 0.0 && brk > 0.0),
            "tick {tick}: simultaneous throttle ({thr}) and brake ({brk}) at cmd={}",
            c.state.cmd
        );
        if tick < 1000 && c.state.cmd < -0.02 {
            assert_eq!(thr, 0.0);
            braked_while_closing = true;
        }
        if tick >= 1400 {
            steady_ticks += 1;
            if thr == 0.85 && brk == 0.0 {
                steady_pedalling += 1;
            }
        }
    }
    let follow = car(&t, follow_id);
    assert!(braked_while_closing);
    assert!((follow.state.speed * 3.6 - 12.0).abs() < 0.2);
    assert_eq!(steady_pedalling, steady_ticks);

    // Mild deceleration toward a stopped obstacle coasts and never pairs throttle with brake.
    let lane_m = LaneBuilder::arc(DVec3::ZERO, 0.0, 400.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut tm = traffic(
        &f,
        Network {
            lanes: vec![lane_m],
            ..Default::default()
        },
    );
    let mid = add_car(&mut tm, &f, 0, 10.0, 42, Some(15.0));
    let obstacle = (DVec3::new(0.0, 110.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    let mut coasted_on_mild_approach = false;
    let mut cruised_before_approach = false;
    for tick in 0..1400 {
        tm.advance(0.02, Some(obstacle));
        let c = car(&tm, mid);
        let thr = c.vehicle.var("pedalling").unwrap();
        let brk = c.vehicle.var("brake_seen").unwrap();
        assert!(
            !(thr > 0.0 && brk > 0.0),
            "approach tick {tick}: simultaneous throttle ({thr}) and brake ({brk}) at cmd={}",
            c.state.cmd
        );
        if (300..=600).contains(&tick) && (c.state.speed * 3.6 - 15.0).abs() < 0.1 {
            assert_eq!(thr, 0.85);
            assert_eq!(brk, 0.0);
            cruised_before_approach = true;
        }
        if c.state.cmd < -0.02 && c.state.cmd > -0.3 && c.state.speed > 1.0 {
            assert_eq!(thr, 0.0);
            assert!(brk > 0.0);
            coasted_on_mild_approach = true;
        }
    }
    assert!(cruised_before_approach);
    assert!(coasted_on_mild_approach);

    // Non-bicycle cruising on a free straight keeps the original near-zero throttle.
    let mut car_fix = Fixture::new();
    let car_ty = Arc::get_mut(&mut car_fix.ty).unwrap();
    car_ty.def.path = "Vehicles/Sedan/sedan.ovh".into();
    car_ty.def.mass = 1.2;
    car_ty.program = scripted.ty.program.clone();
    let lane2 = LaneBuilder::arc(DVec3::ZERO, 0.0, 2000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t2 = traffic(
        &car_fix,
        Network {
            lanes: vec![lane2],
            ..Default::default()
        },
    );
    let car_id = add_car(&mut t2, &car_fix, 0, 10.0, 42, Some(50.0));
    for _ in 0..800 {
        t2.advance(0.02, None);
    }
    let sedan = car(&t2, car_id);
    assert!(!sedan.state.is_bicycle);
    assert!(sedan.state.speed > 10.0);
    assert!(
        sedan.vehicle.var("pedalling").unwrap() < 0.05,
        "non-bicycle cruise throttle should remain near zero, got {:?}",
        sedan.vehicle.var("pedalling")
    );
}

/// 120 m north, a right turn of radius `r` over 90°, 200 m east.
pub(super) fn turn(r: f64) -> Network {
    let a = LaneBuilder::arc(DVec3::ZERO, 0.0, 120.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let bend = LaneBuilder::arc(
        a.end(),
        0.0,
        r * std::f64::consts::FRAC_PI_2,
        r,
        0.0,
        LaneKind::Street,
        3.0,
    );
    let c = LaneBuilder::arc(bend.end(), 90.0, 200.0, 0.0, 0.0, LaneKind::Street, 3.0);
    Network {
        lanes: vec![a, bend, c],
        ..Default::default()
    }
}

/// Driving round a tight corner the body is where the plan is: found on its way all the
/// time, never more than half a metre behind it, and the plan never waits for it.
#[test]
fn a_body_keeps_to_its_plan_round_a_corner() {
    let f = Fixture::new();
    for r in [8.0, 15.0] {
        let mut t = traffic(&f, turn(r));
        let id = add_car(&mut t, &f, 0, 60.0, 0x42, Some(12.0));
        let (mut worst, mut off, mut steps) = (f32::MIN, 0, 0);
        for _ in 0..1000 {
            t.advance(0.02, None);
            let c = car(&t, id);
            let b = c.state.body;
            assert!(
                b.known,
                "radius {r}: the body is lost at lane {} s {:.1}",
                c.state.lane, c.state.s
            );
            worst = worst.max(b.lead);
            off += (!b.on_way) as u32;
            steps += 1;
        }
        let c = car(&t, id);
        assert!(
            c.state.lane == 2 && c.state.s > 30.0,
            "radius {r}: only at lane {} s {:.1}",
            c.state.lane,
            c.state.s
        );
        assert!(
            worst < BODY_SLACK,
            "radius {r}: the plan ran {worst:.2} m ahead of its body"
        );
        assert_eq!(off, 0, "radius {r}: off its way {off} of {steps} steps");
    }
}

/// A body that cannot follow (held where it is, here by hand every step) is not run ahead
/// of: within a step or two the plan stands two metres ahead of it and waits, whether the
/// body stands on its way or three metres beside it.
#[test]
fn a_body_off_its_route_is_not_run_ahead_of() {
    let f = Fixture::new();
    for beside in [0.0, 3.0] {
        let mut t = traffic(&f, turn(15.0));
        let id = add_car(&mut t, &f, 0, 40.0, 0x77, Some(10.0));
        // drive for a moment, then the body stops where it is
        for _ in 0..50 {
            t.advance(0.02, None);
        }
        let i = t.cars.iter().position(|c| c.id == id).unwrap();
        let mut held = t.cars[i].body.clone();
        if beside > 0.0 {
            let st = t.cars[i].state.clone();
            let net = &t.net;
            held.place(
                &|d| st.way_point(net, d) + DVec3::new(beside, 0.0, 0.0),
                None,
                None,
                0.0,
            );
        }
        let s0 = t.cars[i].state.s;
        let mut worst = f32::MIN;
        for _ in 0..250 {
            t.cars[i].body = held.clone();
            // (the body stands: its own speed is nothing)
            t.cars[i].body.moved = 0.0;
            t.cars[i].state.body = body_link::link(&t.cars[i].state, &t.net, &t.cars[i].body);
            t.advance(0.02, None);
            let lead = body_link::project(&t.cars[i].state, &t.net, &held, 1.5)
                .map(|p| -p.along)
                .unwrap_or(f32::MAX);
            worst = worst.max(lead);
        }
        let st = &t.cars[i].state;
        assert!(
            worst <= BODY_MAX_LEAD + 0.25,
            "{beside} m beside: the plan ran {worst:.2} m ahead of its body"
        );
        assert!(
            st.speed < 0.5,
            "{beside} m beside: the plan still goes {:.1} m/s",
            st.speed
        );
        assert!(
            st.s - s0 < BODY_MAX_LEAD + 0.5,
            "{beside} m beside: the plan ran {:.1} m on",
            st.s - s0
        );
    }
}

/// A box of the scenery from the road up to 3 m, `half` its half extents, turned `heading`
/// degrees.
fn block(center: DVec2, half: DVec2, heading: f64) -> crate::collision::Obb {
    crate::collision::Obb {
        center,
        half,
        heading: heading.to_radians(),
        z0: -0.5,
        z1: 3.0,
        ..crate::collision::Obb::point(DVec3::ZERO, 0.0)
    }
}

pub(super) fn with_scenery(t: &mut TrafficSim, boxes: &[crate::collision::Obb]) {
    let mut world = crate::collision::CollisionWorld::default();
    for b in boxes {
        world.add(*b);
    }
    t.occluders = Some(Arc::new(world));
}

/// How deep car `id`'s body is in `o` (m, 0 clear).
fn depth_in(t: &TrafficSim, id: u64, o: &crate::collision::Obb) -> f64 {
    let c = car(t, id);
    let me = crate::collision::Obb::vehicle(
        c.vehicle.position.truncate(),
        c.vehicle.heading,
        c.state.front as f64,
        c.state.rear as f64,
        c.half_width as f64,
    );
    let mut o = *o;
    (o.z0, o.z1) = (f64::MIN, f64::MAX);
    me.contact(&o).map(|c| c.depth).unwrap_or(0.0)
}

/// A wall across the road (a map's object laid over it): the car sees it coming along its
/// way, brakes as for a line and stands short of it - it does not touch it, and it brakes
/// within the ordinary envelope. Only once it has stood there for `PATIENCE` seconds does
/// it give the wall up and drive through it as Omsi.exe's AI would.
#[test]
fn a_car_brakes_before_a_wall_rather_than_into_it() {
    let f = Fixture::new();
    let mut t = traffic(&f, turn(15.0));
    let wall = block(DVec2::new(0.0, 100.0), DVec2::new(3.0, 0.3), 0.0);
    with_scenery(&mut t, &[wall]);
    let id = add_car(&mut t, &f, 0, 30.0, 0x31, Some(12.0));
    let (mut worst, mut hardest, mut emergencies, mut stood) = (0.0f64, 0.0f32, 0, 0.0f32);
    for _ in 0..(25.0 / 0.02) as usize {
        t.advance(0.02, None);
        let c = car(&t, id);
        worst = worst.max(depth_in(&t, id, &wall));
        hardest = hardest.min(c.state.acc);
        emergencies += c.state.emergency_began as u32;
        if c.state.speed < 0.05 {
            stood += 0.02;
        }
        if stood > scenery::PATIENCE - 1.5 {
            break;
        }
    }
    let c = car(&t, id);
    assert_eq!(worst, 0.0, "the body got {worst:.2} m into the wall");
    assert!(stood > 4.0, "it stood {stood:.1} s only");
    let gap = 100.0 - 0.3 - (c.vehicle.position.y + c.state.front as f64);
    assert!(
        gap > 0.0 && gap < 2.5,
        "it stopped {gap:.2} m short of the wall"
    );
    assert_eq!(c.why.0, "scenery");
    assert_eq!(emergencies, 0, "it had to stop in an emergency");
    assert!(
        hardest > -c.state.ordinary_brake,
        "it braked at {hardest:.1} m/s²"
    );
    // given up after its patience: the way runs through it
    for _ in 0..(10.0 / 0.02) as usize {
        t.advance(0.02, None);
    }
    assert!(car(&t, id).vehicle.position.y > 100.0, "it never drove on");
    assert_eq!(t.scenery_through.len(), 1);
}

/// A car that found its way free does not look again until most of that is driven: whatever
/// its speed and wherever the wall stands, it still sees it early enough to brake as usual,
/// also a wall that comes with a new tile on a way it had found free.
#[test]
fn a_car_that_found_its_way_free_still_sees_the_next_wall_in_time() {
    let f = Fixture::new();
    let far = block(DVec2::new(0.0, 5000.0), DVec2::new(1.0, 1.0), 0.0);
    for (k, speed) in [3.0f32, 8.0, 14.0, 20.0].into_iter().enumerate() {
        for step in 0..8 {
            let (at, late) = (110.0 + 3.0 * f64::from(step), step % 2 == 0);
            let line = super::scenario_tests::street(DVec3::ZERO, 0.0, 600.0);
            let mut net = Network {
                lanes: vec![line],
                ..Default::default()
            };
            net.link(1.5);
            let mut t = traffic(&f, net);
            let wall = block(DVec2::new(0.0, at), DVec2::new(3.0, 0.3), 0.0);
            // (as many boxes before as after: another tile took the place of one)
            with_scenery(&mut t, &[far, if late { far } else { wall }]);
            let id = add_car(&mut t, &f, 0, 10.0, 0x31 + k as u64, Some(speed));
            let (mut worst, mut emergencies, mut stood) = (0.0f64, 0, 0.0f32);
            for n in 0..(40.0 / 0.02) as usize {
                if late && n == 25 {
                    with_scenery(&mut t, &[far, wall]);
                }
                t.advance(0.02, None);
                worst = worst.max(depth_in(&t, id, &wall));
                let c = car(&t, id);
                emergencies += c.state.emergency_began as u32;
                stood += if c.state.speed < 0.05 { 0.02 } else { 0.0 };
                if stood > 2.0 {
                    break;
                }
            }
            let case = format!("{speed} m/s, the wall at {at} m (late: {late})");
            assert_eq!(worst, 0.0, "{case}: {worst:.2} m into it");
            assert!(stood > 2.0, "{case}: it did not stop");
            assert_eq!(emergencies, 0, "{case}: an emergency");
        }
    }
}

/// A fence a map laid piece by piece across the way (13 pieces 2 m apart, #4035): the car
/// stands `PATIENCE` seconds for the first and gives the whole run up with it, rather than
/// standing as long again for every piece.
#[test]
fn a_car_gives_up_a_run_of_scenery_at_once() {
    let f = Fixture::new();
    let mut t = traffic(&f, turn(15.0));
    let fence: Vec<_> = (0..13)
        .map(|k| {
            block(
                DVec2::new(0.0, 100.0 + 2.0 * k as f64),
                DVec2::new(3.0, 0.3),
                0.0,
            )
        })
        .collect();
    with_scenery(&mut t, &fence);
    let id = add_car(&mut t, &f, 0, 30.0, 0x31, Some(12.0));
    let mut stood = 0.0f32;
    for _ in 0..(40.0 / 0.02) as usize {
        t.advance(0.02, None);
        if car(&t, id).state.speed < 0.05 {
            stood += 0.02;
        }
        if car(&t, id).vehicle.position.y > 130.0 {
            break;
        }
    }
    assert!(
        car(&t, id).vehicle.position.y > 130.0,
        "it is still at y = {:.1}, the fence ends at 124",
        car(&t, id).vehicle.position.y
    );
    assert_eq!(t.scenery_through.len(), fence.len());
    assert!(
        stood < scenery::PATIENCE + 3.0,
        "it stood {stood:.1} s: one wait for the whole fence is {:.0} s",
        scenery::PATIENCE
    );
}

/// A post standing 30 cm into the lane at its edge: the car is nudged round it within the
/// lane and drives past without touching it or stopping, and back to the middle of the lane
/// afterwards.
#[test]
fn a_car_is_nudged_round_a_post_at_its_side() {
    let f = Fixture::new();
    let mut t = traffic(&f, turn(15.0));
    let post = block(DVec2::new(0.9 - 0.3 + 0.1, 80.0), DVec2::new(0.1, 0.1), 0.0);
    with_scenery(&mut t, &[post]);
    let id = add_car(&mut t, &f, 0, 20.0, 0x51, Some(10.0));
    let (mut worst, mut slowest, mut widest) = (0.0f64, f32::MAX, 0.0f32);
    for _ in 0..(9.0 / 0.02) as usize {
        t.advance(0.02, None);
        let c = car(&t, id);
        worst = worst.max(depth_in(&t, id, &post));
        slowest = slowest.min(c.state.speed);
        widest = widest.min(c.state.nudge_at(c.state.odometer));
    }
    let c = car(&t, id);
    assert!(
        c.vehicle.position.y > 95.0,
        "it got only to {:.1}",
        c.vehicle.position.y
    );
    assert_eq!(worst, 0.0, "the body got {worst:.2} m into the post");
    assert!(slowest > 5.0, "it slowed to {slowest:.1} m/s");
    assert!((-0.61..-0.3).contains(&widest), "nudged {widest:.2} m");
    // and back in the middle once past
    for _ in 0..(4.0 / 0.02) as usize {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(
        c.state.nudge_at(c.state.odometer).abs() < 0.01,
        "still nudged {:.2} m",
        c.state.nudge_at(c.state.odometer)
    );
}

/// A wall that turns up right in front of a moving car, too close for any look ahead (put
/// there between two steps): the steps that would take the body into it are taken back, the
/// body stands at it, and the plan does not run on without it.
#[test]
fn a_step_into_the_scenery_is_taken_back() {
    let f = Fixture::new();
    let mut t = traffic(&f, turn(15.0));
    let id = add_car(&mut t, &f, 0, 30.0, 0x61, Some(8.0));
    // (past its first second and a half, when a car just put on the road still slows
    // down at once for what it finds ahead)
    for _ in 0..100 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    let front = c.vehicle.position.y + c.state.front as f64;
    let wall = block(
        DVec2::new(0.0, front + 0.6 + 0.3),
        DVec2::new(3.0, 0.3),
        0.0,
    );
    with_scenery(&mut t, &[wall]);
    let (mut worst, mut rejected, mut lead) = (0.0f64, 0, f32::MIN);
    for _ in 0..(3.0 / 0.02) as usize {
        t.advance(0.02, None);
        let c = car(&t, id);
        worst = worst.max(depth_in(&t, id, &wall));
        rejected += c.guard.rejected as u32;
        lead = lead.max(c.state.body.lead);
    }
    assert!(worst < 0.05, "the body got {worst:.2} m into the wall");
    assert!(rejected > 0, "no step was taken back");
    assert!(
        lead <= BODY_MAX_LEAD + 0.25,
        "the plan ran {lead:.2} m ahead of its body"
    );
    assert!(car(&t, id).state.speed < 0.5);
}

/// The looks along the way and the steps taken back run on the traffic's own steps: a
/// scene with scenery in it drives the same at any frame rate.
#[test]
fn the_scenery_watch_drives_the_same_at_any_frame_rate() {
    let f = Fixture::new();
    let run_at = |fps: f32| {
        let mut t = traffic(&f, turn(10.0));
        with_scenery(
            &mut t,
            &[
                block(DVec2::new(0.0, 100.0), DVec2::new(3.0, 0.3), 0.0),
                block(DVec2::new(0.75, 70.0), DVec2::new(0.1, 0.1), 0.0),
            ],
        );
        add_car(&mut t, &f, 0, 20.0, 0x31, Some(10.0));
        add_car(&mut t, &f, 0, 5.0, 0x32, Some(10.0));
        for _ in 0..(12.0 * fps).round() as usize {
            t.advance(1.0 / fps, None);
        }
        let mut v: Vec<_> = t
            .cars
            .iter()
            .map(|c| {
                (
                    c.id,
                    c.state.lane,
                    c.state.s,
                    c.state.speed,
                    c.state.nudge_at(c.state.odometer),
                )
            })
            .collect();
        v.sort_by_key(|x| x.0);
        v
    };
    let slow = run_at(30.0);
    assert_eq!(slow, run_at(60.0));
    assert_eq!(slow, run_at(144.0));
}

#[test]
fn a_stop_request_fires_the_trigger_on_the_timetable_bus_only() {
    let mut f = Fixture::new();
    let scripted = crate::timetable_run::tests::script_test_vehicle(
        "{trigger:int_haltewunsch}\n1 (S.L.stop_seen)\n{end}\n",
        "stop_seen\n",
        "",
    );
    Arc::get_mut(&mut f.ty).unwrap().program = scripted.ty.program.clone();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let bus = add_car(&mut t, &f, 0, 10.0, 42, Some(0.0));
    let other = add_car(&mut t, &f, 0, 50.0, 43, Some(0.0));
    t.request_stop(bus);
    assert_eq!(
        car(&t, bus).vehicle.var("stop_seen"),
        Some(1.0),
        "the bus's script hears its stop request"
    );
    assert_ne!(
        car(&t, other).vehicle.var("stop_seen"),
        Some(1.0),
        "another car's script does not"
    );
}

/// The bus pulls up with its flank past the middle of its stop's box, where the stop's pole
/// stands: its own stop is no wall to it. Another stop's pole still is.
#[test]
fn a_bus_does_not_stop_for_the_pole_of_its_own_stop() {
    let f = Fixture::new();
    let mut t = traffic(&f, turn(15.0));
    let pole = |y: f64, id: i64| crate::collision::Obb {
        id,
        ..block(DVec2::new(0.5, y), DVec2::new(0.25, 0.05), 0.0)
    };
    with_scenery(&mut t, &[pole(60.0, 77), pole(70.0, 78)]);
    let id = add_car(&mut t, &f, 0, 30.0, 0x77, Some(8.0));
    let i = t.cars.iter().position(|c| c.id == id).unwrap();
    let seen = |t: &TrafficSim| -> Vec<i64> {
        let world = t.occluders.clone().unwrap();
        let mut ids: Vec<i64> = t
            .scenery_near_way(i, &world, super::scenery::scenery_reach(&t.cars[i].state))
            .iter()
            .map(|o| o.id)
            .collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(seen(&t), [77, 78]);
    let stop = bus_service::Stop::from_tuple((0, 60.0, 0.0, 0.0, 77, 0.0));
    t.cars[i].bus = Some(Box::new(bus_service::BusService::new(vec![stop])));
    assert_eq!(seen(&t), [78]);
}

/// OMSI 2's accident (manual 2.11).
#[test]
fn a_car_the_player_hits_stands_with_its_hazards_on_until_the_police_come() {
    let f = Fixture::new();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let id = add_car(&mut t, &f, 0, 50.0, 42, Some(8.0));
    for _ in 0..25 {
        t.advance(0.02, None);
    }
    assert!(!t.accident_open());
    let (x0, h0) = (car(&t, id).vehicle.position.x, car(&t, id).vehicle.heading);
    let point = car(&t, id).vehicle.position + DVec3::new(-1.0, 1.5, 0.5);
    t.player_impacts(vec![crate::vehicle::DynamicImpact {
        obstacle_id: -2 - id as i64,
        point,
        push: DVec3::new(1.0, 0.0, 0.0),
        speed: 8.0,
        energy: 60_000.0,
        mass: 12_000.0,
    }]);
    assert!(t.accident_open());
    assert_eq!(t.take_accidents(), 1);
    for _ in 0..250 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(c.body.is_loose());
    assert_eq!(c.state.speed, 0.0);
    assert_eq!(c.state.blinker, 3, "hazard lights");
    assert_eq!(c.vehicle.physics.controls.brake, 1.0);
    assert!(
        c.vehicle.position.x - x0 > 2.0,
        "knocked off its lane: {:.2} m",
        c.vehicle.position.x - x0
    );
    let turned = (c.vehicle.heading - h0).rem_euclid(360.0);
    assert!(
        turned > 5.0 && turned < 355.0,
        "turned by the blow: {turned:.1} deg"
    );
    let s = c.state.s;
    // a second blow on a car already loose is no new accident
    t.player_impacts(vec![crate::vehicle::DynamicImpact {
        obstacle_id: -2 - id as i64,
        point,
        push: DVec3::new(1.0, 0.0, 0.0),
        speed: 2.0,
        energy: 5_000.0,
        mass: 12_000.0,
    }]);
    assert_eq!(t.take_accidents(), 0);
    for _ in 0..50 {
        t.advance(0.02, None);
    }
    assert_eq!(car(&t, id).state.s, s, "nobody drives it on");

    assert_eq!(t.clear_accidents(), 1);
    assert!(!t.accident_open());
    for _ in 0..150 {
        t.advance(0.02, None);
    }
    let c = car(&t, id);
    assert!(
        (c.vehicle.position.x - x0).abs() < 0.5,
        "back on its lane: {:.2}",
        c.vehicle.position.x - x0
    );
    assert!(c.state.s > s + 1.0, "driving on");
    assert_eq!(t.take_fled(), 0);
}

/// A contact of the bus with the car as the bus hands it on (vehicle/drive.rs): a crash -
/// closing at 0.4 m/s or more, a kilojoule or more, not touching the frame before - with its
/// energy, any lighter one as a push with none.
#[allow(clippy::too_many_arguments)]
fn contact(
    key: i64,
    t: &TrafficSim,
    id: u64,
    d: DVec2,
    closing: f64,
    bus_mass: f64,
    car_mass: f64,
    touching: bool,
) -> crate::vehicle::DynamicImpact {
    let energy = 0.5 * bus_mass * car_mass / (bus_mass + car_mass) * closing * closing;
    let crash = closing >= crate::rigid::CRASH_SPEED as f64 && energy >= 1000.0 && !touching;
    crate::vehicle::DynamicImpact {
        obstacle_id: key,
        point: car(t, id).vehicle.position,
        push: d.extend(0.0),
        speed: closing as f32,
        energy: if crash { energy as f32 } else { 0.0 },
        mass: bus_mass as f32,
    }
}

/// A car the bus has knocked off its way is pushed on by a bus leaning on it at walking pace:
/// every touch moves it off at the speed the two close at. Handed only the crashes - a
/// kilojoule or more, which at walking pace the touches never are - the car stood as a wall
/// once it had slid to a stop, and the bus froze against it or was thrown back.
#[test]
fn a_knocked_car_is_pushed_on_by_a_bus_leaning_on_it() {
    let f = Fixture::new();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let id = add_car(&mut t, &f, 0, 50.0, 42, Some(0.0));
    for _ in 0..25 {
        t.advance(0.02, None);
    }
    let start = car(&t, id).vehicle.position;
    let h = car(&t, id).vehicle.body_heading().to_radians();
    let d = DVec2::new(h.sin(), h.cos());
    let (bus_mass, car_mass) = (12_000.0f64, car(&t, id).vehicle.physics.mass_kg as f64);
    let key = -2 - id as i64;
    let along = |t: &TrafficSim| (car(t, id).vehicle.position - start).truncate().dot(d);
    // the blow that knocks it loose: 3 m/s
    t.player_impacts(vec![contact(
        key, &t, id, d, 3.0, bus_mass, car_mass, false,
    )]);
    assert!(car(&t, id).body.is_loose(), "knocked off its way");
    for _ in 0..150 {
        t.advance(0.02, None);
    }
    // then the bus creeps after it at 1 m/s (3.6 km/h), its front at the car's back
    let (bus_v, dt) = (1.0f64, 0.02f32);
    let mut bus_at = along(&t);
    let from = bus_at;
    let mut touching = false;
    for _ in 0..500 {
        let at = along(&t);
        let seen = t
            .boxes(car(&t, id).vehicle.position, 50.0)
            .iter()
            .find(|b| b.id == key)
            .map_or(0.0, |b| b.velocity.dot(d));
        let closing = bus_v - seen;
        if bus_at >= at - 1e-3 && closing > 0.0 {
            t.player_impacts(vec![contact(
                key, &t, id, d, closing, bus_mass, car_mass, touching,
            )]);
            touching = true;
        } else {
            touching = false;
        }
        t.advance(dt, None);
        bus_at = (bus_at + bus_v * dt as f64).min(along(&t));
    }
    // 10 s at 1 m/s: the bus went on most of 10 m, pushing the car ahead of it
    let pushed = along(&t) - from;
    assert!(
        pushed > 7.0,
        "the bus pushed the car {pushed:.2} m in 10 s at 1 m/s"
    );
    assert!(t.accident_open(), "the knock is the one accident");
}

/// A bus rolling into a standing car pushes it along: every contact is taken at the speed the
/// two close at, as the bus's rigid body takes it, so the pair never ends up with more motion
/// than it had. The car's box must report the speed it slides at after the first blow: seen
/// as standing, each later touch was a fresh blow at the bus's full speed, added to a car
/// already sliding off, and it flew ahead and back like a tennis ball.
#[test]
fn a_car_pushed_by_the_bus_never_gains_more_than_the_bus_gave() {
    let f = Fixture::new();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 1000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let id = add_car(&mut t, &f, 0, 50.0, 42, Some(0.0));
    for _ in 0..25 {
        t.advance(0.02, None);
    }
    let start = car(&t, id).vehicle.position;
    let h = car(&t, id).vehicle.body_heading().to_radians();
    let d = DVec2::new(h.sin(), h.cos());
    let (bus_mass, car_mass) = (12_000.0f64, car(&t, id).vehicle.physics.mass_kg as f64);
    let key = -2 - id as i64;
    let along = |t: &TrafficSim| (car(t, id).vehicle.position - start).truncate().dot(d);
    // the bus is a body coasting at 4 m/s with its front against the car's back
    let (mut bus_v, mut bus_at, dt) = (4.0f64, 0.0f64, 0.02f32);
    let (mut energy, mut fastest) = (0.5 * bus_mass * bus_v * bus_v, 0.0f64);
    let mut touching = false;
    for _ in 0..400 {
        let at = along(&t);
        let seen = t
            .boxes(car(&t, id).vehicle.position, 50.0)
            .iter()
            .find(|b| b.id == key)
            .map_or(0.0, |b| b.velocity.dot(d));
        let closing = bus_v - seen;
        if bus_at >= at - 1e-3 && closing > 0.0 {
            // the rigid body's blow on the bus (body.rs: `-(1 + e) vn / k_n`)
            let e = if closing > 1.0 {
                crate::rigid::RESTITUTION as f64
            } else {
                0.0
            };
            bus_v -= (1.0 + e) * closing / (1.0 / bus_mass + 1.0 / car_mass) / bus_mass;
            t.player_impacts(vec![contact(
                key, &t, id, d, closing, bus_mass, car_mass, touching,
            )]);
            touching = true;
        } else {
            touching = false;
        }
        t.advance(dt, None);
        let now = along(&t);
        bus_at = (bus_at + bus_v * dt as f64).min(now);
        let car_v = (now - at) / dt as f64;
        fastest = fastest.max(car_v);
        // a blow only ever takes motion away from the pair (and friction more)
        let after = 0.5 * bus_mass * bus_v * bus_v + 0.5 * car_mass * car_v * car_v;
        assert!(
            after <= energy * 1.01 + 1.0,
            "the push made motion: {after:.0} J from {energy:.0} J (bus {bus_v:.2} m/s, car {car_v:.2} m/s, closing seen {closing:.2})"
        );
        energy = after;
    }
    assert!(along(&t) > 1.0, "the car was pushed: {:.2} m", along(&t));
    // one blow gives the car at most (1 + e) m_bus / (m_bus + m_car) of the bus's speed
    let one_blow = 1.2 * bus_mass / (bus_mass + car_mass) * 4.0;
    assert!(
        fastest <= one_blow * 1.05,
        "the car slid at {fastest:.2} m/s, one blow gives {one_blow:.2}"
    );
}

/// A timetable route that steps from path 0 of a straight piece to path 1 of the next one,
/// 3.75 m to the side and not linked (line 30 after Novostroyki on Chistogorsk, #3709): the
/// route goes on along the next piece's path 0 and changes lane onto path 1 there. Stepped
/// across at the joint, the body swerved before it and stood across the road for good.
#[test]
fn a_step_to_the_parallel_path_of_the_next_piece_is_a_lane_change() {
    let f = Fixture::new();
    let lane = |x: f64, y0: f64, y1: f64| {
        LaneBuilder::polyline(
            vec![DVec3::new(x, y0, 0.0), DVec3::new(x, y1, 0.0)],
            LaneKind::Street,
            3.5,
        )
    };
    let net = Network {
        lanes: vec![
            lane(0.0, 0.0, 70.9),
            lane(0.0, 70.9, 150.0),
            lane(3.75, 0.0, 70.9),
            lane(3.75, 70.9, 150.0),
            lane(3.75, 150.0, 400.0),
        ],
        ..Default::default()
    };
    let mut t = traffic(&f, net);
    let (route, _) = crate::timetable_run::bridge_gaps(&t.net, &[0, 3, 4]);
    assert_eq!(
        route,
        vec![0, 1, 3, 4],
        "on along path 0, then over to path 1"
    );
    let id = add_car(&mut t, &f, 0, 10.0, 0x31, Some(10.0));
    let i = t.cars.iter().position(|c| c.id == id).unwrap();
    t.cars[i].state.route = route;
    t.cars[i].state.route_index = 0;
    t.cars[i].state.planned_next = None;
    t.cars[i].state.plan_next(&t.net);
    let (mut worst, mut slowest) = (0.0f64, f32::MAX);
    for _ in 0..(20.0 / 0.02) as usize {
        t.advance(0.02, None);
        let c = car(&t, id);
        worst = worst.max(c.body.heading.abs().min((360.0 - c.body.heading).abs()));
        slowest = slowest.min(c.state.speed);
    }
    let c = car(&t, id);
    assert_eq!(
        c.state.lane, 4,
        "it drove on: lane {} s {:.1}",
        c.state.lane, c.state.s
    );
    assert!(
        (c.body.position.x - 3.75).abs() < 0.2,
        "over in path 1: x = {:.2}",
        c.body.position.x
    );
    assert!(worst < 12.0, "the body turned {worst:.1}° off the road");
    assert!(slowest > 5.0, "it slowed to {slowest:.1} m/s");
}

/// A bus put out at its stop while the ground there is not known stands in its lane, and
/// its stop is served there: standing, it could not move across to the bay, and gave its
/// first stop up after 8 s (#4911).
#[test]
fn a_bus_put_out_at_its_stop_on_unknown_ground_serves_it_from_its_lane() {
    let f = Fixture::new();
    let lane = LaneBuilder::polyline(
        vec![glam::DVec3::ZERO, glam::DVec3::new(0.0, 100.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    let mut t = traffic(
        &f,
        Network {
            lanes: vec![lane],
            ..Default::default()
        },
    );
    let setup = BusSetup {
        route: vec![0],
        stops: vec![super::bus_service::Stop::from_tuple((
            0, 50.0, 3.05, 0.0, 7, 0.0,
        ))],
        number: None,
        hof: None,
        timetable: super::bus_service::AiTimetable {
            line: String::new(),
            terminus: String::new(),
            stops: Vec::new(),
        },
    };
    let vehicle = VehicleInstance::new(
        f.ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        LaneKind::Street,
        0,
        50.0,
        f.ty.clone(),
        1,
        None,
        None,
        None,
        Some(setup),
    );
    let c = car(&t, id);
    let bay = c.bus.as_ref().unwrap().stops.front().unwrap().bay;
    assert!(
        bay < 3.0,
        "put out in its lane, not on the pavement: {bay:.2}"
    );
    assert!(
        (c.state.lateral - bay).abs() < 1e-5 && (c.state.lateral_target - bay).abs() < 1e-5,
        "it stands where it serves the stop: at {:.2}, the stop at {bay:.2}",
        c.state.lateral
    );
}
