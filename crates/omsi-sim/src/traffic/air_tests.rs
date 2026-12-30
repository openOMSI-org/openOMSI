use crate::{ai_traffic::laws::TrafficLaws, traffic::*};

const LAWS: TrafficLaws = TrafficLaws {
    let_bus_out: false,
    turn_on_red: false,
    all_way_stop: false,
    default_speed_limit_kmh: 50.0,
    speeding_tolerance_kmh: 0.0,
    speeding_tolerance_percentage: 0.0,
    uncapped: true,
};

#[test]
fn air_lane_has_correct_target() {
    let start = DVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mid = DVec3 {
        x: 0.0,
        y: 10000.0,
        z: 0.0,
    };
    let end = DVec3 {
        x: 0.0,
        y: 20000.0,
        z: 0.0,
    };
    let lane1 = LaneBuilder::polyline(vec![start, mid], LaneKind::Air, 80.0);
    let lane2 = LaneBuilder::polyline(vec![mid, end], LaneKind::Air, 80.0);
    let net = Network {
        lanes: vec![lane1, lane2],
        ..Default::default()
    };

    let mut plane = AiState::new(0, 0.0, 7, &LAWS);
    plane.max_speed_kmh = 1500.0;
    plane.accel = 6.0;
    plane.plan_next(&net);

    assert!((plane.desired_accel(&net, None, None) - 6.0).abs() < 1e-3);
    assert!((plane.lane_speed(&net.lanes[0]) * 3.6 - 1000.0).abs() < 1e-3);
}
