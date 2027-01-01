use super::*;
use crate::ai_motion::{AiBody, MotionKind};
use crate::traffic::{Crossing, LaneBuilder};
use glam::DVec3;

fn leave(offset: f32, conflict: Option<(bool, f32)>, radius: f64, blocked: bool) -> AiState {
    on_road(offset, conflict, radius, blocked, 0.0)
}

fn on_road(
    offset: f32,
    conflict: Option<(bool, f32)>,
    radius: f64,
    blocked: bool,
    other_x: f64,
) -> AiState {
    let mut net = service_network();
    net.lanes.push(LaneBuilder::arc(
        DVec3::Y * 100.0,
        0.0,
        40.0,
        radius,
        0.0,
        LaneKind::Street,
        3.5,
    ));
    net.lanes[0].next.push(1);
    net.lanes.push(LaneBuilder::arc(
        DVec3::new(other_x, 100.0, 0.0),
        0.0,
        40.0,
        0.0,
        0.0,
        LaneKind::Street,
        3.5,
    ));
    net.crossings = vec![vec![], vec![], vec![]];
    if let Some((merge, at)) = conflict {
        net.crossings[1].push(Crossing {
            other: 2,
            at,
            other_at: at,
            merge,
            joins: merge,
            weaves: false,
            before: 2.0,
            after: 1.0,
            other_before: 2.0,
            other_after: 1.0,
        });
    }
    let mut ctx = service_context(&net, 100.0, CLOSE_MIN);
    ctx.way = &[(0, -97.7), (1, 2.3)];
    ctx.berth.pull_out_blocked = blocked;
    let mut state = AiState::new(0, 97.7, 1, &LAWS);
    state.front = 5.0;
    state.lateral = offset;
    state.lateral_target = offset;
    state.lateral_ramp = (offset, offset, 0.0, 1.0);
    let mut bus = BusService::new(vec![
        Stop::from_tuple((0, 97.7, offset, 90.0, 1, 0.0)),
        Stop::from_tuple((1, 38.0, 0.0, 200.0, 2, 0.0)),
    ]);
    let mut vehicle = service_vehicle();
    if blocked {
        bus.set_phase(Phase::Closing);
        ctx.dt = DOORS_GIVE_UP + 1.0;
        bus.step(&mut state, &mut vehicle, &ctx, &mut Berths::default());
        assert_eq!(bus.phase, Phase::Closing);
        let waiting = state.clone();
        ctx.berth.pull_out_blocked = false;
        bus.step(&mut state, &mut vehicle, &ctx, &mut Berths::default());
        assert_eq!(bus.phase, Phase::Running);
        return waiting;
    } else {
        bus.depart(&mut state, &mut vehicle, &ctx);
    }
    state
}

#[test]
fn a_merge_down_the_road_leaves_room_to_rejoin() {
    let plain = leave(2.99, None, 0.0, false);
    assert!((plain.lateral_ramp.3 - 23.92).abs() < 0.01);
    let merged = leave(2.99, Some((true, 40.0)), 0.0, false);
    assert_eq!(merged.lateral_ramp, plain.lateral_ramp);
}

#[test]
fn a_crossing_inside_the_next_piece_limits_the_return_at_its_near_edge() {
    let st = leave(3.0, Some((false, 25.0)), 0.0, false);
    assert!((st.lateral_ramp.3 - 19.3).abs() < 0.01);
}

#[test]
fn a_close_merge_still_constrains_the_return() {
    let len = leave(3.0, Some((true, 23.0)), 0.0, false).lateral_ramp.3;
    assert!((12.0..24.0).contains(&len));
}

#[test]
fn a_turn_before_the_meeting_point_does_not_force_an_instant_side_step() {
    for radius in [-18.0, 18.0] {
        let len = leave(3.0, Some((true, 40.0)), radius, false).lateral_ramp.3;
        assert!((12.0..24.0).contains(&len));
    }
}

#[test]
fn the_other_side_of_the_road_has_the_same_return() {
    let st = leave(-3.0, Some((true, 40.0)), 0.0, false);
    assert!((st.lateral_ahead(12.0) + 1.5).abs() < 0.01);
}

#[test]
fn no_bay_needs_no_return() {
    assert_eq!(
        leave(0.0, Some((false, 4.0)), 0.0, false).lateral_target,
        0.0
    );
}

#[test]
fn a_blocked_bus_keeps_its_place_in_the_bay() {
    assert_eq!(
        leave(3.0, Some((true, 40.0)), 0.0, true).lateral_target,
        3.0
    );
}

#[test]
fn the_body_rejoins_without_swinging_across_the_next_lane() {
    let st = leave(2.99, Some((true, 40.0)), 0.0, false);
    let mut def = omsi_vehicle::Vehicle {
        rot_pnt_long: -3.0,
        inv_min_turn_radius: 0.11,
        ..Default::default()
    };
    for long in [3.0, -3.0] {
        def.axles.push(omsi_vehicle::Axle {
            long,
            ..Default::default()
        });
    }
    let mut body = AiBody::new(&def, MotionKind::Road);
    let point = |s: f32| DVec3::new(st.lateral_ahead(s) as f64, s as f64, 0.0);
    body.place(&point, None, None, 0.0);
    let mut s = 0.0;
    for i in 1..=500 {
        let speed = (i as f32 * 0.02).min(7.0);
        s += 0.02 * speed;
        body.step(0.02, speed, &|d| point(s + d), None, None);
        assert!(
            body.heading.min(360.0 - body.heading) < 15.0,
            "{}",
            body.heading
        );
        assert!(body.position.x > -0.3, "{}", body.position.x);
    }
    assert!(body.position.y > 35.0 && body.position.x.abs() < 0.3);
}

#[test]
fn a_near_pass_on_the_far_side_does_not_rush_the_bus_into_the_other_lane() {
    for sign in [-1.0, 1.0] {
        let run = |x| {
            on_road(sign * 3.0, Some((false, 16.0)), 0.0, false, x)
                .lateral_ramp
                .3
        };
        assert_eq!(run(-f64::from(sign)), 24.0);
        assert!(run(f64::from(sign)) < 24.0);
    }
}

#[test]
fn the_nearest_upcoming_conflict_counts_even_on_the_current_lane() {
    let mut net = service_network();
    net.lanes.push(LaneBuilder::arc(
        DVec3::Y * 100.0,
        0.0,
        0.01,
        0.0,
        0.0,
        LaneKind::Street,
        3.5,
    ));
    let join = |at| Crossing {
        other: 1,
        at,
        other_at: 0.0,
        merge: true,
        joins: true,
        weaves: false,
        before: 0.0,
        after: 0.0,
        other_before: 0.0,
        other_after: 0.0,
    };
    net.crossings = vec![vec![join(68.0), join(99.0), join(96.0)], vec![join(0.0)]];
    let mut st = AiState::new(0, 70.0, 1, &LAWS);
    st.front = 5.0;
    st.lateral = 3.0;
    let vehicle = service_vehicle();
    let mut ctx = service_context(&net, 100.0, CLOSE_MIN);
    ctx.way = &[(0, -70.0), (1, 30.0)];
    assert_eq!(BusService::return_length(&st, &vehicle, &ctx), 20.0);
    st.front = 6.0;
    assert_eq!(BusService::return_length(&st, &vehicle, &ctx), 19.0);
}

#[test]
fn a_join_at_the_origin_still_constrains_a_return() {
    let mut net = service_network();
    net.crossings = vec![vec![Crossing {
        other: 0,
        at: 0.0,
        other_at: 0.0,
        merge: true,
        joins: true,
        weaves: false,
        before: 0.0,
        after: 0.0,
        other_before: 0.0,
        other_after: 0.0,
    }]];
    let mut ctx = service_context(&net, 100.0, CLOSE_MIN);
    ctx.way = &[(0, 0.0)];
    let mut st = AiState::new(0, 0.0, 1, &LAWS);
    st.lateral = -3.0;
    let vehicle = service_vehicle();
    assert!((18.0..24.0).contains(&BusService::return_length(&st, &vehicle, &ctx)));
    st.lateral = 0.051;
    assert_eq!(BusService::return_length(&st, &vehicle, &ctx), 8.0);
}
