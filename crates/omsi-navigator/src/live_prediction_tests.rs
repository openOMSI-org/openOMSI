use super::*;
use omsi_sim::traffic::{Lane, LaneBuilder, LaneKind, TrafficLightController};

const LAWS: TrafficLaws = TrafficLaws {
    let_bus_out: false,
    turn_on_red: false,
    all_way_stop: false,
    default_speed_limit_kmh: 50.0,
    speeding_tolerance_kmh: 0.0,
    speeding_tolerance_percentage: 0.0,
    uncapped: true,
};

fn straight_lane(x0: f64, x1: f64, speed_limit_kmh: f32) -> Lane {
    let mut l = LaneBuilder::polyline(
        vec![DVec3::new(x0, 0.0, 0.0), DVec3::new(x1, 0.0, 0.0)],
        LaneKind::Street,
        3.0,
    );
    l.speed_limit_kmh = Some(speed_limit_kmh);
    l
}

fn stop(id: i64, x: f64, bogus_authored_arrival: f64) -> NavStop {
    NavStop {
        object_id: id,
        position: DVec3::new(x, -2.0, 0.0),
        name: format!("Stop {id}"),
        arrival: bogus_authored_arrival,
        closed: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_sim(
    route_lanes: &[usize],
    progress: usize,
    s_on_lane: f32,
    net: &Network,
    lights: Option<&[omsi_sim::traffic::TrafficLightController]>,
    route_jam: &HashMap<usize, f32>,
    stops: &[NavStop],
    bus: DVec3,
    speed_kmh: f32,
    now: f64,
    state: &LivePredictionState,
) -> Vec<(i64, f64)> {
    let anchors = resolve_stop_anchors(net, route_lanes, progress, s_on_lane, stops);
    simulate_stops(
        route_lanes,
        progress,
        s_on_lane,
        net,
        lights,
        &state.route_lights,
        &anchors,
        route_jam,
        stops,
        bus,
        speed_kmh,
        now,
        state,
    )
}

#[test]
fn speed_limit_simulation_ignores_authored_times_and_adds_dwell() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
        ..Default::default()
    };
    let stops = vec![stop(10, 450.0, 99_999.0), stop(20, 900.0, 12_345.0)];
    let state = LivePredictionState::default();
    let preds = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    assert_eq!(preds.len(), 2);
    // 50 km/h * 0.90 = 12.5 m/s; 450m / 12.5 + 12.5/1.0 = 36 + 12.5 = 48.5s
    assert!((preds[0].1 - 1048.5).abs() < 0.5, "got {:?}", preds);
    // + 25s dwell + 450m / 12.5 + 12.5s = +73.5s => 1122.0s
    assert!((preds[1].1 - 1122.0).abs() < 0.5, "got {:?}", preds);
}

#[test]
fn driver_speed_cap_limits_highway_prediction() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 2000.0, 100.0)],
        ..Default::default()
    };
    let stops = vec![stop(1, 1400.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(120.0);
    // Simulate driving at 70 km/h on a 100 km/h highway for 30s
    for _ in 0..30 {
        state.observe(
            &net,
            &[0],
            0,
            100.0,
            None,
            &HashMap::new(),
            &stops,
            DVec3::new(100.0, 0.0, 0.0),
            70.0,
            1.0,
        );
    }
    assert!(
        state.observed_cap_mps.is_some_and(|c| c < 22.0),
        "expected cap near 70 km/h (19.4 m/s), got {:?}",
        state.observed_cap_mps
    );
    let preds = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        70.0,
        1000.0,
        &state,
    );
    // Uncapped 100 km/h * 0.9 = 25 m/s (~71s). Capped near ~19.4 m/s should be > 82s.
    assert!(preds[0].1 - 1000.0 > 82.0, "got {:?}", preds);
}

#[test]
fn traffic_light_wait_is_added_for_stopped_and_upcoming_red_lights() {
    let mut l0 = straight_lane(0.0, 25.0, 50.0);
    l0.traffic_light = Some((0, 0));
    let mut l1 = straight_lane(25.0, 525.0, 50.0);
    l1.traffic_light = Some((1, 0));
    let t_net = Network {
        lanes: vec![l0, l1],
        ..Default::default()
    };
    let mut lights = Vec::new();
    // Controller 0: currently at t=5s, red 0..30s => 25s wait right now
    let mut c0 = TrafficLightController::new(vec![vec![(0, 30.0), (6, 30.0)]], 60.0);
    c0.time = 5.0;
    lights.push(c0);
    // Controller 1: currently at t=10s, red 0..100s, green 100..120s
    let mut c1 = TrafficLightController::new(vec![vec![(0, 100.0), (6, 20.0)]], 120.0);
    c1.time = 10.0;
    lights.push(c1);

    let stops = vec![stop(1, 500.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(120.0);
    state.sync_route_lights(&t_net, &[0, 1], 1, Some(&t_net), 1, 1);
    // Stopped at controller 0 (within 35m)
    state.observe(
        &t_net,
        &[0, 1],
        0,
        0.0,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1.0,
    );
    assert!(state.at_red_light);
    assert_eq!(state.red_light_wait_s, Some(25.0));

    let preds = run_sim(
        &[0, 1],
        0,
        0.0,
        &t_net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    // 25s initial red wait + 25m/12.5s (2s) + controller 1 entry wait (at +27s, clock=37s, green at 100s => 63s wait)
    // + 475m/12.5s (38s) + 12.5s decel = 140.5s
    assert!((preds[0].1 - 1140.5).abs() < 1.0, "got {:?}", preds);
}

#[test]
fn congestion_slows_predicted_arrival() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 500.0, 50.0)],
        ..Default::default()
    };
    let stops = vec![stop(1, 450.0, 0.0)];
    let state = LivePredictionState::default();
    let free = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    let mut jam = HashMap::new();
    jam.insert(0, 0.8);
    let jammed = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &jam,
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    assert!(
        jammed[0].1 > free[0].1 + 50.0,
        "free={free:?} jammed={jammed:?}"
    );
}

#[test]
fn updates_on_5_second_cadence_and_instantly_on_path_change() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
        ..Default::default()
    };
    let stops = vec![stop(1, 500.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(120.0);
    state.set_enabled(true);

    // First call computes immediately at t=1000 (path_version = 1)
    state.update(
        &net,
        "trip_a",
        1,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        1.0,
        false,
    );
    let first = state.predictions().unwrap()[0].1;

    // 2s later with same path_version: should NOT recompute yet
    state.update(
        &net,
        "trip_a",
        1,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1002.0,
        2.0,
        false,
    );
    assert_eq!(state.predictions().unwrap()[0].1, first);

    // Another 3s later (5s total): SHOULD recompute
    state.update(
        &net,
        "trip_a",
        1,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1005.0,
        3.0,
        false,
    );
    let at_5s = state.predictions().unwrap()[0].1;
    assert!(at_5s > first + 4.0);

    // 1s later, navigation path changes (path_version = 2): MUST recompute immediately
    state.update(
        &net,
        "trip_a",
        2,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1006.0,
        1.0,
        false,
    );
    assert!(state.predictions().unwrap()[0].1 > at_5s + 0.5);
}

#[test]
fn bus_max_speed_limit_caps_highway_prediction() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 2000.0, 100.0)],
        ..Default::default()
    };
    let stops = vec![stop(1, 1800.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(65.0);
    let preds = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        65.0,
        1000.0,
        &state,
    );
    // 65 km/h = 18.055 m/s -> 1800 / 18.055 + 15.0 ~= 114.7s
    // (without cap: 90 km/h = 25 m/s -> 1800 / 25 + 15 = 87s)
    assert!(preds[0].1 - 1000.0 > 110.0, "got {:?}", preds);
}

#[test]
fn overspeeding_on_highway_speeds_up_prediction() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 2000.0, 100.0)],
        ..Default::default()
    };
    let stops = vec![stop(1, 1800.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(140.0);
    for _ in 0..30 {
        state.observe(
            &net,
            &[0],
            0,
            100.0,
            None,
            &HashMap::new(),
            &stops,
            DVec3::new(100.0, 0.0, 0.0),
            130.0,
            1.0,
        );
    }
    assert!(state.observed_ratio > 1.2, "ratio={}", state.observed_ratio);
    let preds = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        130.0,
        1000.0,
        &state,
    );
    // At ~130 km/h (36.1 m/s): 1800/36.1 + 15 ~= 64.8s (< 75s, faster than 100 km/h limit's 79.8s)
    assert!(preds[0].1 - 1000.0 < 70.0, "got {:?}", preds);
}

#[test]
fn overspeeding_on_30_road_scales_local_speed_and_respects_bus_max_speed() {
    let net = Network {
        lanes: vec![
            straight_lane(0.0, 600.0, 30.0),
            straight_lane(600.0, 2600.0, 100.0),
        ],
        ..Default::default()
    };
    let stops = vec![stop(1, 550.0, 0.0), stop(2, 2400.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(80.0);
    for _ in 0..30 {
        state.observe(
            &net,
            &[0, 1],
            0,
            50.0,
            None,
            &HashMap::new(),
            &stops,
            DVec3::new(50.0, 0.0, 0.0),
            50.0,
            1.0,
        );
    }
    assert!(state.observed_ratio > 1.5, "ratio={}", state.observed_ratio);
    let preds = run_sim(
        &[0, 1],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        50.0,
        1000.0,
        &state,
    );
    // Stop 1 (550m on 30 km/h road at ~50 km/h = 13.89 m/s): 550/13.89 + 13.9 ~= 53.5s (vs ~74s at 30 km/h)
    let leg1 = preds[0].1 - 1000.0;
    assert!(leg1 < 60.0, "leg1={leg1}");
    // Leg 2 (1850m mostly on 100 km/h highway, scaled to 166 km/h, MUST be capped at bus max 80 km/h = 22.22 m/s):
    // 50m/13.89 + 1800m/22.22 + 15s + 25s dwell ~= 124.6s (> 115s; uncapped 166 km/h would be ~80s)
    let leg2 = preds[1].1 - preds[0].1;
    assert!(leg2 > 115.0, "leg2={leg2}");
}

#[test]
fn green_entry_light_before_red_phase_adds_no_wait_and_crossed_light_is_skipped() {
    let mut l0 = straight_lane(0.0, 100.0, 50.0);
    l0.traffic_light = Some((0, 0));
    let mut l1 = straight_lane(100.0, 600.0, 50.0);
    l1.traffic_light = Some((1, 0));
    let net = Network {
        lanes: vec![l0, l1],
        ..Default::default()
    };
    // Controller 0: red right now (0..30s) - already behind bus at s=10.0 on lane 0
    let mut c0 = TrafficLightController::new(vec![vec![(0, 30.0), (6, 30.0)]], 60.0);
    c0.time = 5.0;
    // Controller 1: green until 20s, then red 20..50s. Bus reaches lane 1 entry after 90m/12.5 = 7.2s
    // (green!), even though lane 1 ends at +47.2s (red). Should NOT be charged a red wait!
    let mut c1 = TrafficLightController::new(vec![vec![(6, 20.0), (0, 30.0)]], 50.0);
    c1.time = 0.0;
    let lights = [c0, c1];
    let stops = vec![stop(1, 550.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.sync_route_lights(&net, &[0, 1], 1, Some(&net), 1, 1);

    let preds = run_sim(
        &[0, 1],
        0,
        10.0,
        &net,
        Some(&lights),
        &HashMap::new(),
        &stops,
        DVec3::new(10.0, 0.0, 0.0),
        0.0,
        1000.0,
        &state,
    );
    // 540m / 12.5 m/s + 12.5s decel = 43.2 + 12.5 = 55.7s (no red wait from c0 or c1)
    assert!((preds[0].1 - 1055.7).abs() < 0.5, "got {:?}", preds);
}

#[test]
fn slow_start_blends_only_first_150m_of_long_highway_lane() {
    let net_one = Network {
        lanes: vec![straight_lane(0.0, 2000.0, 80.0)],
        ..Default::default()
    };
    let net_split = Network {
        lanes: vec![
            straight_lane(0.0, 150.0, 80.0),
            straight_lane(150.0, 2000.0, 80.0),
        ],
        ..Default::default()
    };
    let stops = vec![stop(1, 1800.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(100.0);
    state.observed_ratio = 1.0;

    let preds_one = run_sim(
        &[0],
        0,
        0.0,
        &net_one,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        18.0, // 5 m/s slow start
        1000.0,
        &state,
    );
    let preds_split = run_sim(
        &[0, 1],
        0,
        0.0,
        &net_split,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        18.0,
        1000.0,
        &state,
    );
    let dt_one = preds_one[0].1 - 1000.0;
    let dt_split = preds_split[0].1 - 1000.0;
    // 1800m at 80 km/h (22.22 m/s) with 150m slow start should be ~108s, NOT 360s.
    assert!(dt_one > 90.0 && dt_one < 130.0, "dt_one={dt_one}");
    assert!(
        (dt_one - dt_split).abs() < 0.1,
        "one={dt_one} split={dt_split}"
    );
}

#[test]
fn unmatched_stop_does_not_double_count_distance_for_later_matched_stop() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
        ..Default::default()
    };
    // Stop 0 on route at x=200, Stop 1 off-route (>25m) at (500, 40), Stop 2 on route at x=800
    let stops = vec![
        stop(1, 200.0, 0.0),
        NavStop {
            object_id: 2,
            position: DVec3::new(500.0, 40.0, 0.0),
            name: "OffRoute".into(),
            arrival: 0.0,
            closed: None,
        },
        stop(3, 800.0, 0.0),
    ];
    let state = LivePredictionState::default();
    let preds = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    // If 200..500 were double-counted, leg from Stop 1 to Stop 2 would include 200..800 (600m = 48s + dwell/decel).
    // Without double counting, Stop 1 -> Stop 2 is ~300m*1.2 = 360m (~28.8s) + decel + dwell (~66s total).
    let stop2_dt = preds[2].1 - preds[1].1;
    assert!(stop2_dt < 75.0, "double-counted stop2_dt={stop2_dt}");
}

#[test]
fn closed_stop_skips_braking_and_dwell_allowance() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
        ..Default::default()
    };
    let mut closed_stop = stop(1, 450.0, 0.0);
    closed_stop.closed = Some("Diversion".into());
    let stops_with_closed = vec![closed_stop, stop(2, 900.0, 0.0)];
    let stops_direct = vec![stop(2, 900.0, 0.0)];
    let state = LivePredictionState::default();

    let with_closed = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops_with_closed,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    let direct = run_sim(
        &[0],
        0,
        0.0,
        &net,
        None,
        &HashMap::new(),
        &stops_direct,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    assert!(
        (with_closed[1].1 - direct[0].1).abs() < 0.01,
        "with_closed={:?} direct={:?}",
        with_closed,
        direct
    );
}

#[test]
fn destination_navigation_clears_duty_predictions_until_cancelled() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
        ..Default::default()
    };
    let mut nav = Navigator::new(false, 0.85, "bottom-left", &LAWS);
    nav.global = Some(std::sync::Arc::new(net));
    nav.set_live_prediction(true);
    nav.set_route("duty_1", vec![0], true, 1);

    let stops = vec![stop(10, 500.0, 0.0)];
    let frame = NavFrame {
        traffic: None,
        touch: false,
        players: Vec::new(),
        bus: DVec3::ZERO,
        heading: 90.0,
        speed_kmh: 0.0,
        outside_temp: 15.0,
        inside_temp: 20.0,
        line: Some("100".into()),
        terminus: Some("Terminus".into()),
        stops,
        delay: None,
        passengers: None,
        stop_requested: false,
        time: 1000.0,
        weekday: 0,
        date: 20260101,
        language: "en",
        screen: (1280.0, 720.0),
        ui_scale: 1.0,
        follow_window: false,
        dt: 0.1,
        paused: false,
        info_rect: None,
        touch_gap: None,
    };
    nav.frame_live_prediction_only(&frame);
    assert!(nav.predicted_stop_times().is_some());

    nav.set_destination(DVec2::new(800.0, 100.0), Some("Dest".into()));
    assert!(nav.predicted_stop_times().is_none());
    nav.frame_live_prediction_only(&frame);
    assert!(nav.predicted_stop_times().is_none());

    nav.cancel_destination();
    nav.frame_live_prediction_only(&frame);
    assert!(nav.predicted_stop_times().is_some());
}

#[test]
fn sync_route_lights_maps_separate_global_and_traffic_networks() {
    let mut g0 = straight_lane(0.0, 200.0, 50.0);
    g0.key = Some(omsi_sim::traffic::LaneKey {
        tile: (0, 0),
        id: 1,
        path: 0,
    });
    let mut g1 = straight_lane(200.0, 400.0, 50.0);
    g1.key = Some(omsi_sim::traffic::LaneKey {
        tile: (1, 0),
        id: 2,
        path: 0,
    });
    let mut global = Network {
        lanes: vec![g0, g1],
        ..Default::default()
    };
    global.build_grid();

    // Only lane 0's tile is loaded in traffic network, with a traffic light.
    let mut t0 = straight_lane(0.0, 200.0, 50.0);
    t0.key = global.lanes[0].key;
    t0.traffic_light = Some((2, 1));
    let mut traffic_net = Network {
        lanes: vec![t0],
        ..Default::default()
    };
    traffic_net.build_grid();

    let mut state = LivePredictionState::default();
    state.sync_route_lights(&global, &[0, 1], 1, Some(&traffic_net), 1, 1);
    assert_eq!(state.route_lights, vec![Some((2, 1)), None]);
}

#[test]
fn advancing_past_stop_slices_cached_anchors_without_rescan() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1500.0, 50.0)],
        ..Default::default()
    };
    let all_stops = vec![
        stop(10, 200.0, 0.0),
        stop(20, 700.0, 0.0),
        stop(30, 1200.0, 0.0),
    ];
    let mut state = LivePredictionState::default();
    state.set_enabled(true);

    state.update(
        &net,
        "trip_a",
        7,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &all_stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        1.0,
        false,
    );
    assert_eq!(state.cached_stop_ids, vec![10, 20, 30]);
    assert_eq!(state.cached_stop_anchors.len(), 3);
    let expected_tail = state.cached_stop_anchors[1..].to_vec();

    // Advance past stop 10 on the same path_version (7): anchors should slice in place.
    state.update(
        &net,
        "trip_a",
        7,
        &[0],
        0,
        250.0,
        None,
        0,
        0,
        &HashMap::new(),
        &all_stops[1..],
        DVec3::new(250.0, 0.0, 0.0),
        0.0,
        1001.0,
        1.0,
        false,
    );
    assert_eq!(state.cached_stop_ids, vec![20, 30]);
    assert_eq!(state.cached_stop_anchors.len(), 2);
    assert!(matches!(
        (&state.cached_stop_anchors[0], &expected_tail[0]),
        (StopAnchor::OnRoute(k1, s1), StopAnchor::OnRoute(k2, s2)) if k1 == k2 && (s1 - s2).abs() < 1e-4
    ));
}

#[test]
fn cancel_destination_after_duty_change_does_not_reuse_old_route_lights() {
    let mut l0 = straight_lane(0.0, 500.0, 50.0);
    l0.traffic_light = Some((0, 0));
    let l1 = straight_lane(0.0, 500.0, 50.0);
    let net = std::sync::Arc::new(Network {
        lanes: vec![l0, l1],
        ..Default::default()
    });
    // Red for 0..30s, green for 30..60s; at t=5s, waiting adds 25s.
    let mut c0 = TrafficLightController::new(vec![vec![(0, 30.0), (6, 30.0)]], 60.0);
    c0.time = 5.0;
    let lights = vec![c0];
    let stops = vec![stop(10, 450.0, 0.0)];

    let mut nav = Navigator::new(false, 0.85, "bottom-left", &LAWS);
    nav.global = Some(net.clone());
    nav.set_live_prediction(true);
    nav.set_route("duty_a", vec![0], true, 1);

    // First destination + cancel caches duty A's lights.
    nav.set_destination(DVec2::new(800.0, 100.0), Some("Dest 1".into()));
    nav.cancel_destination();
    nav.live_prediction.update(
        &net,
        &nav.route.key,
        nav.route.path_version,
        &nav.route.lanes,
        nav.route.progress,
        nav.route.s,
        Some((&net, lights.as_slice())),
        1,
        nav.global_version,
        &nav.route_jam,
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        0.1,
        false,
    );
    assert_eq!(nav.live_prediction.route_lights, vec![Some((0, 0))]);
    let duty_a_arrival = nav.predicted_stop_times().unwrap()[0].1;
    let path_v1 = nav.route.path_version;

    // Select another destination, change duty to a route with the same lane count, and cancel.
    nav.set_destination(DVec2::new(900.0, 200.0), Some("Dest 2".into()));
    nav.set_route("duty_b", vec![1], true, 1);
    nav.cancel_destination();

    assert!(nav.live_prediction.route_lights.is_empty());
    assert_eq!(
        nav.live_prediction.route_lights_key,
        (u64::MAX, u64::MAX, u64::MAX)
    );
    assert!(
        nav.route.path_version > path_v1,
        "restored duty path_version {} should exceed previous {}",
        nav.route.path_version,
        path_v1
    );

    // Recompute on the same unchanged traffic network: duty B must not reuse duty A's light.
    nav.live_prediction.update(
        &net,
        &nav.route.key,
        nav.route.path_version,
        &nav.route.lanes,
        nav.route.progress,
        nav.route.s,
        Some((&net, lights.as_slice())),
        1,
        nav.global_version,
        &nav.route_jam,
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        0.1,
        false,
    );
    assert_eq!(nav.live_prediction.route_lights, vec![None]);
    let duty_b_arrival = nav.predicted_stop_times().unwrap()[0].1;
    assert!(
        duty_b_arrival < duty_a_arrival - 20.0,
        "duty B ({duty_b_arrival}) should not include duty A's red-light wait ({duty_a_arrival})"
    );
}

#[test]
fn return_visit_to_same_junction_counts_second_red_light_wait() {
    // Lane 0: first arm of ctrl 0 (light 0), 0..25m
    // Lane 1: continuation of same crossing visit on ctrl 0 (light 0), 25..50m
    // Lane 2: uncontrolled loop leaving the junction, 50..200m
    // Lane 3: return visit through another arm of ctrl 0 (light 1), 200..400m
    let mut l0 = straight_lane(0.0, 25.0, 50.0);
    l0.traffic_light = Some((0, 0));
    let mut l1 = straight_lane(25.0, 50.0, 50.0);
    l1.traffic_light = Some((0, 0));
    let l2 = straight_lane(50.0, 200.0, 50.0);
    let mut l3 = straight_lane(200.0, 400.0, 50.0);
    l3.traffic_light = Some((0, 1));
    let net = Network {
        lanes: vec![l0, l1, l2, l3],
        ..Default::default()
    };

    // Light 0: red 0..30s, green 30..60s (at t=5s => 25s wait)
    // Light 1: green 0..30s, red 30..80s, green 80..120s
    // After 25s initial wait + 200m / 12.5 m/s (16s) = +41s => clock=46s (red, 34s wait!)
    let mut c0 = TrafficLightController::new(
        vec![
            vec![(0, 30.0), (6, 90.0)],
            vec![(6, 30.0), (0, 50.0), (6, 40.0)],
        ],
        120.0,
    );
    c0.time = 5.0;
    let lights = vec![c0];
    let stops = vec![stop(1, 350.0, 0.0)];

    // Case A: starting directly on lane 0 (stopped at light 0).
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(120.0);
    state.sync_route_lights(&net, &[0, 1, 2, 3], 1, Some(&net), 1, 1);
    state.observe(
        &net,
        &[0, 1, 2, 3],
        0,
        0.0,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1.0,
    );
    assert!(state.at_red_light);
    assert_eq!(state.red_light_wait_s, Some(25.0));

    let preds = run_sim(
        &[0, 1, 2, 3],
        0,
        0.0,
        &net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    // Expected: 25s (initial light 0) + 0s (lane 1 same visit) + 200m/12.5 (16s)
    //         + 34s (return visit light 1 at clock=46s) + 150m/12.5 (12s) + 12.5s decel = 99.5s
    assert!(
        (preds[0].1 - 1099.5).abs() < 1.0,
        "expected ~1099.5 with second crossing wait, got {:?}",
        preds
    );

    // Case B: starting stopped on an uncontrolled approach lane before lane 0.
    // Initial red wait must NOT be double-counted on lane 0, and return visit on lane 3 MUST count.
    let approach = straight_lane(-10.0, 0.0, 50.0);
    let mut l0b = straight_lane(0.0, 25.0, 50.0);
    l0b.traffic_light = Some((0, 0));
    let mut l1b = straight_lane(25.0, 50.0, 50.0);
    l1b.traffic_light = Some((0, 0));
    let l2b = straight_lane(50.0, 200.0, 50.0);
    let mut l3b = straight_lane(200.0, 400.0, 50.0);
    l3b.traffic_light = Some((0, 1));
    let net_b = Network {
        lanes: vec![approach, l0b, l1b, l2b, l3b],
        ..Default::default()
    };
    let mut state_b = LivePredictionState::default();
    state_b.set_max_speed_kmh(120.0);
    state_b.sync_route_lights(&net_b, &[0, 1, 2, 3, 4], 1, Some(&net_b), 1, 1);
    state_b.observe(
        &net_b,
        &[0, 1, 2, 3, 4],
        0,
        0.0,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::new(-10.0, 0.0, 0.0),
        0.0,
        1.0,
    );
    assert!(state_b.at_red_light);
    assert_eq!(state_b.red_light_wait_s, Some(25.0));

    let preds_b = run_sim(
        &[0, 1, 2, 3, 4],
        0,
        0.0,
        &net_b,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::new(-10.0, 0.0, 0.0),
        0.0,
        1000.0,
        &state_b,
    );
    // 25s (initial light 0) + 10m/12.5 (0.8s approach) + 0s (lane 1, pending_red_ctrl matches)
    // + 0s (lane 2, same visit) + 200m/12.5 (16s) + 33.2s (return visit light 1 at clock=46.8s)
    // + 150m/12.5 (12s) + 12.5s decel = 99.5s
    assert!(
        (preds_b[0].1 - 1099.5).abs() < 1.0,
        "expected ~1099.5 from approach lane, got {:?}",
        preds_b
    );
}

#[test]
fn pausing_does_not_accumulate_stopped_time_or_change_predictions() {
    let net = Network {
        lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
        ..Default::default()
    };
    let stops = vec![stop(1, 500.0, 0.0)];
    let mut state = LivePredictionState::default();
    state.set_enabled(true);

    // Baseline observation while unpaused (stopped away from the stop and with no red light).
    state.update(
        &net,
        "trip_pause",
        1,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        0.5,
        false,
    );
    let baseline_preds = state.predictions().unwrap().to_vec();
    let baseline_stopped = state.stopped_s;
    assert_eq!(baseline_stopped, 0.5);

    // Pause for 60 seconds of real elapsed frame dt.
    for _ in 0..60 {
        state.update(
            &net,
            "trip_pause",
            1,
            &[0],
            0,
            0.0,
            None,
            0,
            0,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1000.0,
            1.0,
            true,
        );
    }
    assert_eq!(state.stopped_s, baseline_stopped);
    assert_eq!(state.observe_dt, 0.0);
    assert_eq!(state.predictions().unwrap(), baseline_preds.as_slice());

    // Unpause with a small dt: paused time must not be flushed into stopped_s.
    state.update(
        &net,
        "trip_pause",
        1,
        &[0],
        0,
        0.0,
        None,
        0,
        0,
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.5,
        0.5,
        false,
    );
    assert!(
        (state.stopped_s - 1.0).abs() < 1e-6,
        "stopped_s={}",
        state.stopped_s
    );
}

#[test]
fn unlit_lane_inside_same_crossing_does_not_add_second_wait() {
    let crossing_lane = |x0, x1, path, tl| {
        let mut l = straight_lane(x0, x1, 50.0);
        l.source = 2;
        l.key = Some(omsi_sim::traffic::LaneKey {
            tile: (0, 0),
            id: 42,
            path,
        });
        l.traffic_light = tl;
        l
    };
    let mut street = straight_lane(100.0, 250.0, 50.0);
    street.source = 1;
    street.key = Some(omsi_sim::traffic::LaneKey {
        tile: (0, 0),
        id: 99,
        path: 0,
    });

    // Crossing 42: lit (0,0) -> unlit -> lit (0,0), then unlit street 99, then crossing 42 lit (0,1).
    let net = Network {
        lanes: vec![
            crossing_lane(0.0, 25.0, 0, Some((0, 0))),
            crossing_lane(25.0, 50.0, 1, None),
            crossing_lane(50.0, 100.0, 2, Some((0, 0))),
            street,
            crossing_lane(250.0, 450.0, 3, Some((0, 1))),
        ],
        ..Default::default()
    };
    // Light 0: red 0..30s, green 30..32s, red 32..60s, green 60..120s (at t=5s => 25s wait; at t=34s => red!).
    // Light 1: green 0..70s, red 70..110s, green 110..120s (at t=87.5s => 22.5s wait).
    let mut c0 = TrafficLightController::new(
        vec![
            vec![(0, 30.0), (6, 2.0), (0, 28.0), (6, 60.0)],
            vec![(6, 70.0), (0, 40.0), (6, 10.0)],
        ],
        120.0,
    );
    c0.time = 5.0;
    let lights = vec![c0];
    let stops = vec![stop(1, 90.0, 0.0), stop(2, 400.0, 0.0)];

    // Case 1: enter crossing at lane 0 -> unlit lane 1 -> lit lane 2 adds only ONE wait;
    // leaving onto street lane 3 and returning on lane 4 still adds light 1's wait.
    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(120.0);
    state.sync_route_lights(&net, &[0, 1, 2, 3, 4], 1, Some(&net), 1, 1);
    let preds = run_sim(
        &[0, 1, 2, 3, 4],
        0,
        0.0,
        &net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    // Stop 1: 25s (lane 0) + 0s (lane 2 same crossing) + 90m/12.5 (7.2s) + 12.5s decel = 44.7s.
    assert!(
        (preds[0].1 - 1044.7).abs() < 1.0,
        "expected ~1044.7 without duplicate crossing wait, got {:?}",
        preds
    );
    // Stop 2: 44.7 + 25s dwell + 160m/12.5 (12.8s) + 22.5s (light 1 at clock=87.5s) + 150m/12.5 (12s) + 12.5s = 129.5s.
    assert!(
        (preds[1].1 - 1129.5).abs() < 1.0,
        "expected ~1129.5 with return-visit crossing wait, got {:?}",
        preds
    );

    // Case 2: starting mid-crossing on unlit lane 1 after lit lane 0 skips lane 2's repeated light.
    let preds_mid = run_sim(
        &[0, 1, 2, 3, 4],
        1,
        5.0,
        &net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops[..1],
        DVec3::new(30.0, 0.0, 0.0),
        0.0,
        1000.0,
        &state,
    );
    // 60m/12.5 (4.8s) + 12.5s decel = 17.3s (no red wait on lane 2 at clock=6.6s).
    assert!(
        (preds_mid[0].1 - 1017.3).abs() < 1.0,
        "expected ~1017.3 starting mid-crossing on unlit lane, got {:?}",
        preds_mid
    );
}

#[test]
fn second_distinct_signal_in_same_crossing_adds_wait() {
    let crossing_lane = |x0, x1, path, tl| {
        let mut l = straight_lane(x0, x1, 50.0);
        l.source = 2;
        l.key = Some(omsi_sim::traffic::LaneKey {
            tile: (0, 0),
            id: 42,
            path,
        });
        l.traffic_light = tl;
        l
    };

    // Crossing 42: lit (0,0) -> unlit inner path (25m) -> distinct lit (0,1).
    let net = Network {
        lanes: vec![
            crossing_lane(0.0, 25.0, 0, Some((0, 0))),
            crossing_lane(25.0, 50.0, 1, None),
            crossing_lane(50.0, 100.0, 2, Some((0, 1))),
        ],
        ..Default::default()
    };
    // Light 0: red 0..30s, green 30..120s (at t=5s => 25s wait).
    // Light 1: red 0..60s, green 60..120s.
    let mut c0 = TrafficLightController::new(
        vec![vec![(0, 30.0), (6, 90.0)], vec![(0, 60.0), (6, 60.0)]],
        120.0,
    );
    c0.time = 5.0;
    let lights = vec![c0];
    let stops = vec![stop(1, 90.0, 0.0)];

    let mut state = LivePredictionState::default();
    state.set_max_speed_kmh(120.0);
    state.sync_route_lights(&net, &[0, 1, 2], 1, Some(&net), 1, 1);

    // Case 1: starting at lane 0 hits light 0 (25s) and distinct light 1 (26s at clock=34s).
    let preds = run_sim(
        &[0, 1, 2],
        0,
        0.0,
        &net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    // 25s (light 0) + 50m/12.5 (4s) + 26s (light 1 at clock=34s) + 40m/12.5 (3.2s) + 12.5s decel = 70.7s.
    assert!(
        (preds[0].1 - 1070.7).abs() < 1.0,
        "expected ~1070.7 with second distinct signal wait, got {:?}",
        preds
    );

    // Case 2: starting mid-crossing on unlit lane 1 after (0,0) must still charge (0,1).
    let preds_mid = run_sim(
        &[0, 1, 2],
        1,
        5.0,
        &net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::new(30.0, 0.0, 0.0),
        0.0,
        1000.0,
        &state,
    );
    // 20m/12.5 (1.6s) + 53.4s (light 1 at clock=6.6s) + 40m/12.5 (3.2s) + 12.5s decel = 70.7s.
    assert!(
        (preds_mid[0].1 - 1070.7).abs() < 1.0,
        "expected ~1070.7 starting mid-crossing on unlit lane, got {:?}",
        preds_mid
    );

    // Case 3: stopped at red light (0,0) suppresses only (0,0), still charging (0,1).
    state.observe(
        &net,
        &[0, 1, 2],
        0,
        0.0,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1.0,
    );
    assert!(state.at_red_light);
    assert_eq!(state.red_light_wait_s, Some(25.0));
    assert_eq!(state.red_light, Some((0, 0)));

    let preds_stopped = run_sim(
        &[0, 1, 2],
        0,
        0.0,
        &net,
        Some(lights.as_slice()),
        &HashMap::new(),
        &stops,
        DVec3::ZERO,
        0.0,
        1000.0,
        &state,
    );
    assert!(
        (preds_stopped[0].1 - 1070.7).abs() < 1.0,
        "expected ~1070.7 stopped at (0,0) with second distinct signal (0,1), got {:?}",
        preds_stopped
    );
}

#[test]
fn another_approach_or_a_stub_behind_the_stop_line_adds_no_wait() {
    let crossing_lane = |x0, x1, tl| {
        let mut l = straight_lane(x0, x1, 50.0);
        l.source = 2;
        l.key = Some(omsi_sim::traffic::LaneKey {
            tile: (0, 0),
            id: 42,
            path: 0,
        });
        l.traffic_light = tl;
        l
    };
    let kept = |first_len: f32, prev_of_second: Vec<usize>| {
        let x = first_len as f64;
        let net = Network {
            lanes: vec![
                crossing_lane(0.0, x, Some((0, 0))),
                crossing_lane(x, x + 30.0, Some((0, 1))),
                straight_lane(x, x + 30.0, 50.0),
            ],
            prev: vec![vec![], prev_of_second, vec![]],
            ..Default::default()
        };
        let mut state = LivePredictionState::default();
        state.sync_route_lights(&net, &[0, 1], 1, Some(&net), 1, 1);
        state.route_lights[1]
    };
    assert_eq!(kept(20.0, vec![0]), Some((0, 1)));
    assert_eq!(kept(20.0, vec![0, 2]), None);
    assert_eq!(kept(1.0, vec![0]), None);
}
