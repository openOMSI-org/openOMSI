//! Reckless drivers (#4901): their gentle weave within the lane.

#[test]
fn reckless_weave_keeps_its_target_until_the_lateral_ramp_finishes() {
    let target = 0.25;
    let next = -0.18;
    // (unfinished: more than 0.01 m from the ramp's target)
    for lateral in [0.0, 0.08, 0.16, 0.23] {
        assert_eq!(
            super::lateral::stable_weave_target(lateral, target, next),
            target
        );
    }
    // (finished: at the target, or within 0.01 m of it)
    for lateral in [target, 0.245] {
        assert_eq!(
            super::lateral::stable_weave_target(lateral, target, next),
            next
        );
    }
}

/// Greptile on #4901: a reckless car may move over at once for the player's bus pulling out
/// of its bay, but the bus's stop point was dropped only with `OMSI_AI_YIELD_OUT_CHANGE`, so
/// without it the car braked for the bus in the middle of the move.
#[test]
fn a_reckless_car_moving_over_for_the_players_bus_is_not_held_back_by_it() {
    use super::lateral_tests::{Fixture, add_car, car, car_mut, net_of, street, traffic};
    use super::*;
    const DT: f32 = fixed_step::SIM_DT;
    let f = Fixture::new();
    let lanes = vec![street(-3.5, 0.0, 0.0, 600.0), street(0.0, 0.0, 0.0, 600.0)];
    let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
    t.yield_out_lane_change = false;
    t.recklessness = 1.0;
    let id = add_car(&mut t, &f, 1, 60.0, 0x606, Some(5.0));
    car_mut(&mut t, id).state.change_cooldown = 0.0;
    let bus: PlayerBox = (DVec3::new(1.2, 95.0, 0.0), 0.0, 6.0, 1.25, 0.0);
    t.player_blinker = 1;
    t.tick(DT, Some(bus));
    let change = car(&t, id).and_then(|c| c.state.change);
    assert!(
        change.is_some_and(|c| c.bypass),
        "it moves over for the bus"
    );
    t.tick(DT, Some(bus));
    let c = car(&t, id).expect("still on the road");
    assert!(c.state.change.is_some(), "the move goes on");
    assert!(!c.held, "the bus no longer holds it back during the move");
}
