use super::scenario_tests::{Fixture, add_car, traffic};
use super::speed_cameras::{
    CameraKind, CameraSpec, CameraTrigger, DEFAULT_FLASH_COLOR, FLASH_DURATION_S, rear_window_pos,
};
use super::*;
use crate::traffic::{LaneBuilder, LaneKind, Network, TrafficLightController};
use glam::DVec3;

fn straight_road(f: &Fixture, limit_kmh: f32, with_light: bool) -> TrafficSim {
    let mut lane = LaneBuilder::polyline(
        vec![DVec3::ZERO, DVec3::new(0.0, 200.0, 0.0)],
        LaneKind::Street,
        3.5,
    );
    lane.speed_limit_kmh = Some(limit_kmh);
    let mut lights = Vec::new();
    let mut light_prev = Vec::new();
    if with_light {
        lane.traffic_light = Some((0, 0));
        lights.push(TrafficLightController::new(vec![vec![(0, 100.0)]], 0.0));
        light_prev.push(vec![-100]);
    }
    let mut t = traffic(
        f,
        Network {
            lanes: vec![lane],
            prev: vec![vec![]],
            ..Default::default()
        },
    );
    t.lights = lights;
    t.light_prev = light_prev;
    t
}

#[test]
fn disabled_cameras_do_not_flash_or_record_events() {
    let f = Fixture::new();
    let mut t = straight_road(&f, 50.0, false);
    t.sort_parked(vec![(DVec3::new(2.0, 80.0, 0.0), 0.0)], 0..0);
    t.speed_cameras.enabled = false;
    t.speed_cameras.mobile_chance = 1.0;
    t.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 25.0)),
    );
    assert!(t.speed_cameras.flashes.is_empty());
    assert!(t.speed_cameras.take_events().is_empty());
}

#[test]
fn mobile_camera_flashes_behind_rear_window_only_above_tolerance() {
    let f = Fixture::new();
    let mut t = straight_road(&f, 50.0, false);
    let car_pos = DVec3::new(2.2, 80.0, 0.0);
    t.sort_parked(vec![(car_pos, 0.0)], 0..0);
    t.speed_cameras.enabled = true;
    t.speed_cameras.mobile_chance = 1.0;
    t.speed_cameras.tolerance_kmh = Some(5.0);

    t.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 55.0 / 3.6)),
    );
    assert!(t.speed_cameras.flashes.is_empty());
    assert!(t.speed_cameras.take_events().is_empty());

    t.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 57.0 / 3.6)),
    );
    let events = t.speed_cameras.take_events();
    assert_eq!(events.len(), 1);
    assert!(events[0].is_player);
    assert!(events[0].count_fine);
    assert_eq!(events[0].kind, "mobile");
    assert_eq!(t.speed_cameras.flashes.len(), 1);
    let expected = rear_window_pos(car_pos, 0.0);
    assert!((t.speed_cameras.flashes[0].pos - expected).length() < 1e-6);

    t.tick(
        0.05,
        Some((DVec3::new(0.0, 82.0, 0.0), 0.0, 5.0, 1.25, 65.0 / 3.6)),
    );
    assert!(t.speed_cameras.take_events().is_empty());

    t.tick(FLASH_DURATION_S + 0.05, None);
    assert!(t.speed_cameras.flashes.is_empty());
}

#[test]
fn ai_vehicle_triggers_mobile_camera_without_player_fine() {
    let f = Fixture::new();
    let mut t = straight_road(&f, 50.0, false);
    t.sort_parked(vec![(DVec3::new(2.2, 80.0, 0.0), 0.0)], 0..0);
    t.speed_cameras.enabled = true;
    t.speed_cameras.mobile_chance = 1.0;
    t.speed_cameras.tolerance_kmh = Some(5.0);
    let speed = 70.0 / 3.6;
    let id = add_car(&mut t, &f, 0, 80.0, 42, Some(speed));
    let car = t.cars.iter_mut().find(|c| c.id == id).unwrap();
    car.state.speed = speed;
    t.step_speed_cameras(0.05);
    let events = t.speed_cameras.take_events();
    assert_eq!(events.len(), 1);
    assert!(!events[0].is_player);
    assert!(!events[0].count_fine);
    assert_eq!(events[0].vehicle_id, id);
}

#[test]
fn fixed_and_red_light_and_custom_cameras_work() {
    let f = Fixture::new();
    let mut t = straight_road(&f, 50.0, true);
    let fixed = t
        .add_speed_camera(
            7,
            CameraSpec {
                kind: CameraKind::Fixed,
                label: "School zone".into(),
                pos: DVec3::new(0.0, 40.0, 0.0),
                heading_deg: Some(0.0),
                radius: 15.0,
                speed_limit_kmh: Some(30.0),
                tolerance_kmh: Some(3.0),
                bidirectional: false,
                flash_color: DEFAULT_FLASH_COLOR,
                flash_pos: DVec3::new(2.0, 40.0, 2.5),
            },
        )
        .unwrap();
    let red = t
        .add_speed_camera(
            7,
            CameraSpec {
                kind: CameraKind::RedLight,
                label: "Main crossing".into(),
                pos: DVec3::new(0.0, 100.0, 0.0),
                heading_deg: None,
                radius: 20.0,
                speed_limit_kmh: None,
                tolerance_kmh: None,
                bidirectional: true,
                flash_color: DEFAULT_FLASH_COLOR,
                flash_pos: DVec3::new(2.0, 100.0, 3.0),
            },
        )
        .unwrap();
    assert_ne!(fixed, red);

    t.tick(
        0.05,
        Some((DVec3::new(0.0, 40.0, 0.0), 0.0, 5.0, 1.25, 36.0 / 3.6)),
    );
    let e1 = t.speed_cameras.take_events();
    assert_eq!(e1.len(), 1);
    assert_eq!(e1[0].camera_id, fixed);
    assert_eq!(e1[0].kind, "fixed");
    assert_eq!(e1[0].label, "School zone");

    t.tick(
        0.05,
        Some((DVec3::new(0.0, 100.0, 0.0), 0.0, 5.0, 1.25, 20.0 / 3.6)),
    );
    let e2 = t.speed_cameras.take_events();
    assert_eq!(e2.len(), 1);
    assert_eq!(e2[0].camera_id, red);
    assert_eq!(e2[0].kind, "red_light");

    assert!(
        t.speed_cameras
            .trigger(CameraTrigger {
                camera_id: None,
                kind: "average_speed".into(),
                label: "Tunnel".into(),
                pos: DVec3::new(0.0, 150.0, 2.0),
                color: [1.0, 0.3, 0.0],
                speed_kmh: 92.0,
                limit_kmh: 80.0,
                is_player: true,
                vehicle_id: 0,
                count_fine: true,
            })
            .unwrap()
    );
    let e3 = t.speed_cameras.take_events();
    assert_eq!(e3.len(), 1);
    assert_eq!(e3[0].kind, "average_speed");
    assert!(e3[0].count_fine);

    assert_eq!(t.speed_cameras.clear_owner(7), 2);
    assert!(t.speed_cameras.list().is_empty());
}

#[test]
fn mobile_camera_uses_default_or_regional_tolerance_when_unset() {
    let f = Fixture::new();

    let mut t = straight_road(&f, 50.0, false);
    t.sort_parked(vec![(DVec3::new(2.2, 80.0, 0.0), 0.0)], 0..0);
    t.speed_cameras.enabled = true;
    t.speed_cameras.mobile_chance = 1.0;
    t.speed_cameras.tolerance_kmh = None;
    t.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 55.0 / 3.6)),
    );
    assert!(t.speed_cameras.take_events().is_empty());
    t.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 55.5 / 3.6)),
    );
    assert_eq!(t.speed_cameras.take_events().len(), 1);

    let mut de = straight_road(&f, 50.0, false);
    de.laws = laws::TrafficLaws::of_country("de").unwrap();
    de.sort_parked(vec![(DVec3::new(2.2, 80.0, 0.0), 0.0)], 0..0);
    de.speed_cameras.enabled = true;
    de.speed_cameras.mobile_chance = 1.0;
    de.speed_cameras.tolerance_kmh = None;
    de.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 53.0 / 3.6)),
    );
    assert!(de.speed_cameras.take_events().is_empty());
    de.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 53.5 / 3.6)),
    );
    assert_eq!(de.speed_cameras.take_events().len(), 1);

    let mut gb = straight_road(&f, 50.0, false);
    gb.laws = laws::TrafficLaws::of_country("gb").unwrap();
    gb.sort_parked(vec![(DVec3::new(2.2, 80.0, 0.0), 0.0)], 0..0);
    gb.speed_cameras.enabled = true;
    gb.speed_cameras.mobile_chance = 1.0;
    gb.speed_cameras.tolerance_kmh = None;
    let gb_limit = gb.net.lanes[0].adjusted_speed_limit_kmh(&gb.laws);
    gb.tick(
        0.05,
        Some((
            DVec3::new(0.0, 80.0, 0.0),
            0.0,
            5.0,
            1.25,
            (gb_limit - 0.2) / 3.6,
        )),
    );
    assert!(gb.speed_cameras.take_events().is_empty());
    gb.tick(
        0.05,
        Some((
            DVec3::new(0.0, 80.0, 0.0),
            0.0,
            5.0,
            1.25,
            (gb_limit + 0.5) / 3.6,
        )),
    );
    assert_eq!(gb.speed_cameras.take_events().len(), 1);
}

#[test]
fn explicit_and_per_camera_tolerance_override_regional_default() {
    let f = Fixture::new();

    let mut de = straight_road(&f, 50.0, false);
    de.laws = laws::TrafficLaws::of_country("de").unwrap();
    de.sort_parked(vec![(DVec3::new(2.2, 80.0, 0.0), 0.0)], 0..0);
    de.speed_cameras.enabled = true;
    de.speed_cameras.mobile_chance = 1.0;
    de.speed_cameras.tolerance_kmh = Some(10.0);
    de.tick(
        0.05,
        Some((DVec3::new(0.0, 80.0, 0.0), 0.0, 5.0, 1.25, 59.0 / 3.6)),
    );
    assert!(de.speed_cameras.take_events().is_empty());

    let cam = de
        .add_speed_camera(
            1,
            CameraSpec {
                kind: CameraKind::Fixed,
                label: "Tight".into(),
                pos: DVec3::new(0.0, 40.0, 0.0),
                heading_deg: Some(0.0),
                radius: 15.0,
                speed_limit_kmh: Some(50.0),
                tolerance_kmh: Some(2.0),
                bidirectional: true,
                flash_color: DEFAULT_FLASH_COLOR,
                flash_pos: DVec3::new(2.0, 40.0, 2.5),
            },
        )
        .unwrap();
    de.tick(
        0.05,
        Some((DVec3::new(0.0, 40.0, 0.0), 0.0, 5.0, 1.25, 52.5 / 3.6)),
    );
    let events = de.speed_cameras.take_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].camera_id, cam);
}
