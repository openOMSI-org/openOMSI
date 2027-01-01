use super::*;
use crate::ai_traffic::bus_service::AiTimetable;
use crate::ai_traffic::laws::TrafficLaws;
use crate::ai_traffic::model::BusSetup;
use crate::ai_traffic::service_tests::{Fixture, road};
use crate::human::HumanType;
use crate::people::{BusId, PassengerWeight, PeopleSim, Person, Place, State};
use crate::{SimClock, VehicleHost, VehicleInstance};
use glam::{DVec2, DVec3, Mat4, Vec3};
use std::path::Path;
use std::sync::Arc;

const LAWS: TrafficLaws = TrafficLaws {
    let_bus_out: false,
    turn_on_red: false,
    all_way_stop: false,
    default_speed_limit_kmh: 50.0,
    speeding_tolerance_kmh: 0.0,
    speeding_tolerance_percentage: 0.0,
    uncapped: true,
};

fn straight_net(dz: f64, kind: LaneKind) -> Network {
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 500.0, 0.0, dz, kind, 3.5);
    Network {
        lanes: vec![lane],
        ..Default::default()
    }
}

fn city_bus(pax_kg: f32) -> AiState {
    let mut st = AiState::new(0, 0.0, 1, &LAWS);
    st.max_speed_kmh = 60.0;
    st.accel = 1.0;
    st.decel = 2.1;
    st.front = 6.0;
    st.rear = 6.0;
    st.length = 12.0;
    st.desire = 1.0;
    st.load_physics = LoadPhysics {
        base_mass_kg: 12_000.0,
        passenger_mass_kg: pax_kg,
        power_w: LoadPhysics::wheel_power_for(12_000.0, true, true, false),
    };
    st
}

fn run_for(mut st: AiState, net: &Network, secs: f32) -> AiState {
    let dt = 0.02;
    let steps = (secs / dt).round() as usize;
    for _ in 0..steps {
        let _ = st.drive(net, dt, None, None);
    }
    st
}

fn emergency_stop_distance(mut st: AiState, net: &Network, start_speed: f32) -> f32 {
    st.speed = start_speed;
    let start_s = st.s;
    let dt = 0.02;
    for _ in 0..500 {
        let _ = st.drive(net, dt, None, Some(st.front + 0.1));
        if st.speed <= 0.01 {
            break;
        }
    }
    st.s - start_s
}

#[test]
fn lane_grade_at_matches_flat_uphill_downhill_and_clamps() {
    let flat = LaneBuilder::arc(DVec3::ZERO, 0.0, 100.0, 0.0, 0.0, LaneKind::Street, 3.0);
    assert_eq!(flat.grade_at(50.0), 0.0);

    let up = LaneBuilder::arc(DVec3::ZERO, 0.0, 100.0, 0.0, 10.0, LaneKind::Street, 3.0);
    let expected = 10.0f32 / (100.0f32.hypot(10.0));
    assert!((up.grade_at(50.0) - expected).abs() < 1e-4);

    let down = LaneBuilder::arc(DVec3::ZERO, 0.0, 100.0, 0.0, -10.0, LaneKind::Street, 3.0);
    assert!((down.grade_at(50.0) + expected).abs() < 1e-4);

    let short = LaneBuilder::curve(
        vec![DVec3::ZERO],
        vec![0.0],
        vec![0.0],
        LaneKind::Street,
        3.0,
    );
    assert_eq!(short.grade_at(0.0), 0.0);

    let zero_seg = LaneBuilder::curve(
        vec![DVec3::ZERO, DVec3::ZERO],
        vec![0.0, 0.0],
        vec![0.0, 0.0],
        LaneKind::Street,
        3.0,
    );
    assert_eq!(zero_seg.grade_at(0.0), 0.0);
}

#[test]
fn load_physics_mass_ratio_and_invalid_inputs() {
    let unset = LoadPhysics::default();
    assert_eq!(unset.mass_ratio(), 1.0);
    assert_eq!(unset.total_mass_kg(), None);

    let empty = LoadPhysics {
        base_mass_kg: 12_000.0,
        passenger_mass_kg: 0.0,
        power_w: Some(126_000.0),
    };
    assert_eq!(empty.mass_ratio(), 1.0);

    let loaded = LoadPhysics {
        passenger_mass_kg: 4_000.0,
        ..empty
    };
    assert!((loaded.mass_ratio() - 0.75).abs() < 1e-5);
    assert_eq!(loaded.total_mass_kg(), Some(16_000.0));

    let bad = LoadPhysics {
        passenger_mass_kg: f32::NAN,
        ..empty
    };
    assert_eq!(bad.mass_ratio(), 1.0);

    let neg = LoadPhysics {
        passenger_mass_kg: -500.0,
        ..empty
    };
    assert_eq!(neg.mass_ratio(), 1.0);

    let extreme = LoadPhysics {
        passenger_mass_kg: 100_000.0,
        ..empty
    };
    assert_eq!(extreme.mass_ratio(), 0.25);

    assert_eq!(
        LoadPhysics::wheel_power_for(300.0, false, false, true),
        None
    );
    assert_eq!(
        LoadPhysics::wheel_power_for(50.0, false, false, false),
        None
    );
}

#[test]
fn climb_accel_cap_tracks_equilibrium_and_never_stalls_at_crawl() {
    let empty = city_bus(0.0).load_physics;
    let loaded = city_bus(4_000.0).load_physics;
    assert_eq!(empty.climb_accel_cap(0.0, 10.0), None);
    assert_eq!(empty.climb_accel_cap(-0.08, 10.0), None);

    let sin_g = 0.1;
    let eq_empty =
        (empty.power_w.unwrap() / empty.total_mass_kg().unwrap()) / (slope_load::GRAVITY * sin_g);
    let eq_loaded =
        (loaded.power_w.unwrap() / loaded.total_mass_kg().unwrap()) / (slope_load::GRAVITY * sin_g);
    assert!(empty.climb_accel_cap(sin_g, eq_empty).unwrap().abs() < 1e-4);
    assert!(loaded.climb_accel_cap(sin_g, eq_loaded).unwrap().abs() < 1e-4);
    assert!(eq_loaded < eq_empty);

    assert!(empty.climb_accel_cap(sin_g, eq_empty + 3.0).unwrap() < 0.0);
    assert!(
        loaded.climb_accel_cap(sin_g, eq_empty + 3.0).unwrap()
            < empty.climb_accel_cap(sin_g, eq_empty + 3.0).unwrap()
    );
    assert!(loaded.climb_accel_cap(1.0, 0.0).unwrap() > 0.05);
}

#[test]
fn downhill_brake_reduces_comfortable_deceleration_with_safety_floor() {
    let lp = city_bus(4_000.0).load_physics;
    assert_eq!(lp.downhill_brake(2.1, 0.0), 2.1);
    assert_eq!(lp.downhill_brake(2.1, 0.1), 2.1);
    let mild = lp.downhill_brake(2.1, -0.08);
    assert!(mild < 2.1 && mild > 1.05);
    assert_eq!(lp.downhill_brake(2.1, -0.5), 1.05);
}

#[test]
fn bus_is_slower_uphill_and_with_passenger_load() {
    let flat = straight_net(0.0, LaneKind::Street);
    let uphill = straight_net(50.0, LaneKind::Street);

    let flat_empty = run_for(city_bus(0.0), &flat, 25.0);
    let flat_loaded = run_for(city_bus(4_000.0), &flat, 10.0);
    let flat_empty_10s = run_for(city_bus(0.0), &flat, 10.0);
    assert!(
        flat_loaded.speed < flat_empty_10s.speed - 0.8,
        "loaded {:.2} should accelerate slower on flat than empty {:.2}",
        flat_loaded.speed,
        flat_empty_10s.speed
    );

    let hill_empty = run_for(city_bus(0.0), &uphill, 25.0);
    let hill_loaded = run_for(city_bus(4_000.0), &uphill, 25.0);
    assert!(
        hill_empty.speed < flat_empty.speed - 2.0,
        "empty uphill {:.2} should be slower than flat {:.2}",
        hill_empty.speed,
        flat_empty.speed
    );
    assert!(
        hill_loaded.speed < hill_empty.speed - 1.5,
        "loaded uphill {:.2} should be slower than empty uphill {:.2}",
        hill_loaded.speed,
        hill_empty.speed
    );
}

#[test]
fn bus_entering_hill_at_speed_decelerates_smoothly_without_slamming_brakes() {
    let uphill = straight_net(50.0, LaneKind::Street);
    let mut bus = city_bus(4_000.0);
    bus.speed = 13.89;
    let acc = bus.command(&uphill, 0.02, None, None);
    assert!(
        acc < 0.0 && acc > -1.0,
        "expected gentle gravity decel, got {acc}"
    );
    assert!(!bus.emergency);
}

#[test]
fn loaded_bus_has_longer_braking_distance_and_downhill_brakes_earlier() {
    let flat = straight_net(0.0, LaneKind::Street);
    let downhill = straight_net(-40.0, LaneKind::Street);
    let empty_dist = emergency_stop_distance(city_bus(0.0), &flat, 13.89);
    let loaded_dist = emergency_stop_distance(city_bus(4_000.0), &flat, 13.89);
    assert!(
        loaded_dist > empty_dist * 1.2,
        "loaded stop {loaded_dist:.2} should exceed empty {empty_dist:.2}"
    );

    let mut flat_bus = city_bus(4_000.0);
    let mut down_bus = city_bus(4_000.0);
    flat_bus.speed = 13.89;
    down_bus.speed = 13.89;
    let flat_acc = flat_bus.desired_accel(&flat, None, Some(160.0));
    let down_acc = down_bus.desired_accel(&downhill, None, Some(160.0));
    assert!(
        down_acc < flat_acc - 0.1,
        "downhill {down_acc:.3} should brake earlier than flat {flat_acc:.3}"
    );
}

#[test]
fn air_and_rail_ignore_street_slope_and_mass_scaling() {
    let air_up = straight_net(100.0, LaneKind::Air);
    let air_flat = straight_net(0.0, LaneKind::Air);
    let mut plane = city_bus(4_000.0);
    plane.speed = 10.0;
    assert_eq!(
        plane.desired_accel(&air_up, None, None),
        plane.desired_accel(&air_flat, None, None)
    );

    let rail_up = straight_net(50.0, LaneKind::Rail);
    let rail_flat = straight_net(0.0, LaneKind::Rail);
    let mut tram = city_bus(4_000.0);
    tram.speed = 10.0;
    assert_eq!(
        tram.desired_accel(&rail_up, None, None),
        tram.desired_accel(&rail_flat, None, None)
    );
}

#[test]
fn people_ask_traffic_syncs_and_clears_ai_bus_passenger_mass() {
    let f = Fixture::new();
    let mut traffic = road(&f);
    let setup = BusSetup {
        route: vec![0],
        stops: Vec::new(),
        number: None,
        hof: None,
        timetable: AiTimetable {
            line: String::new(),
            terminus: String::new(),
            stops: Vec::new(),
        },
    };
    let vehicle = VehicleInstance::new(f.ty.clone(), VehicleHost::new(SimClock::default()));
    let bus_id = traffic.place_car(
        vehicle,
        LaneKind::Street,
        0,
        100.0,
        f.ty.clone(),
        7,
        None,
        Some(7),
        Some(0.0),
        Some(setup),
    );
    let base_mass = traffic.cars[0].state.load_physics.base_mass_kg;
    assert!(base_mass >= 7_000.0);
    assert!(traffic.cars[0].state.load_physics.power_w.is_some());

    let dir = std::env::temp_dir().join(format!("omsi-pax-mass-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n[mass]\n0.08\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let hty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    let _ = std::fs::remove_dir_all(&dir);

    let mut people = PeopleSim::new(Path::new("/nonexistent"), 200);
    people.people = (0..10)
        .map(|id| Person {
            id,
            ty: hty.clone(),
            variant: 0,
            base_variant: 0,
            position: DVec3::ZERO,
            heading: 0.0,
            lheading: 0.0,
            place: Place::Bus(BusId::Ai(bus_id), Vec3::ZERO),
            vel: DVec2::ZERO,
            pace: 1.1,
            activity: crate::human::Activity::Stand,
            anim: crate::human_omsi::OmsiAnim::default(),
            state: State::Idle,
            t_state: 0.0,
            interior: 0.0,
            tilt: Mat4::IDENTITY,
            age: 35.0,
            stuck: 0.0,
            ghost: 0.0,
            stuck_total: 0.0,
            car_wait: 0.0,
            detour: 0.0,
            detour_side: 0.0,
            why: "",
            puppet: None,
            remote: false,
            carry: Default::default(),
        })
        .collect();

    traffic.passenger_weight = PassengerWeight::Files {
        kg: 75.0,
        spread: 0.0,
    };
    people.ask_traffic(&mut traffic);
    assert!((traffic.cars[0].state.load_physics.passenger_mass_kg - 800.0).abs() < 1e-2);
    assert!((traffic.cars[0].vehicle.physics.mass_kg - (base_mass + 800.0)).abs() < 1e-2);

    traffic.passenger_weight = PassengerWeight::Off;
    people.ask_traffic(&mut traffic);
    assert_eq!(traffic.cars[0].state.load_physics.passenger_mass_kg, 0.0);
    assert!((traffic.cars[0].vehicle.physics.mass_kg - base_mass).abs() < 1e-2);
}
