use super::{COURTESY_WAIT, is_long_waiter, long_waiter_may_be_let_in, ring_queue_blocks};

#[test]
fn a_car_waiting_inside_a_junction_can_be_recognized_as_a_long_waiter() {
    assert!(is_long_waiter(false, COURTESY_WAIT + 1.0, false, false));
}

#[test]
fn a_queued_follower_is_not_treated_as_a_long_waiter() {
    assert!(!is_long_waiter(true, COURTESY_WAIT + 30.0, false, false));
}

#[test]
fn a_car_that_has_not_waited_long_is_not_a_long_waiter() {
    assert!(!is_long_waiter(false, COURTESY_WAIT, false, false));
}

#[test]
fn courtesy_is_kept_while_the_car_holds_its_committed_claim() {
    assert!(is_long_waiter(true, 0.0, true, true));
    assert!(!is_long_waiter(true, 0.0, true, false));
}

#[test]
fn a_waiting_car_at_a_ring_entry_does_not_take_priority_from_ring_traffic() {
    assert!(!long_waiter_may_be_let_in(true, true, false));
}

#[test]
fn a_car_already_inside_may_take_a_safe_gap_in_a_ring_queue() {
    assert!(long_waiter_may_be_let_in(true, true, true));
}

#[test]
fn long_waiter_rule_still_applies_on_non_ring_junctions() {
    assert!(long_waiter_may_be_let_in(true, false, false));
    assert!(!long_waiter_may_be_let_in(false, false, true));
}

#[test]
fn stopped_ring_queue_keeps_priority_at_the_entry() {
    assert!(ring_queue_blocks(true, false, 0.0, 5.0, false, true));
}

#[test]
fn stopped_ring_queue_does_not_trap_a_long_waiter_already_inside() {
    assert!(!ring_queue_blocks(true, false, 0.0, 5.0, true, true));
}

#[test]
fn moving_ring_traffic_is_still_judged_by_the_gap_rules() {
    assert!(!ring_queue_blocks(true, false, 2.0, 5.0, true, true));
}

#[test]
fn consecutive_waiters_cannot_keep_the_priority_road_stopped_forever() {
    use super::courtesy::offers_gap;
    assert!(offers_gap(0.0, false, false));
    assert!(!offers_gap(COURTESY_WAIT, false, false));
    assert!(!offers_gap(0.0, true, false));
    assert!(offers_gap(COURTESY_WAIT, true, true));
}

#[test]
fn only_a_stream_without_a_light_makes_room_early_for_a_lane_that_has_one() {
    use crate::traffic::{LaneBuilder, LaneKey, LaneKind, Network};
    use glam::DVec3;
    for (lights, room) in [([1, 0], true), ([1, 1], false), ([0, 0], false)] {
        let line = |k: u16, x0: f64, x1: f64| {
            let way = vec![DVec3::new(x0, 0., 0.), DVec3::new(x1, 20., 0.)];
            let mut l = LaneBuilder::polyline(way, LaneKind::Street, 3.);
            l.source = 2;
            l.key = Some(LaneKey {
                tile: (0, 0),
                id: 7,
                path: k,
            });
            l.traffic_light = (lights[k as usize] == 1).then_some((0, k as usize));
            l
        };
        let mut net = Network {
            lanes: vec![line(0, 0., 3.2), line(1, 3.2, 0.)],
            ..Default::default()
        };
        net.link(1.5);
        let c = net.crossings[0][0];
        assert!(c.weaves);
        assert_eq!(super::courtesy::weaves_at_light(&net, &c, 0, 1), room);
        assert!(!super::courtesy::weaves_at_light(&net, &c, 1, 0));
    }
}
