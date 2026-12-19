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
