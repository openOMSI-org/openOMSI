pub(super) fn returning(car: &super::AiCar, gap: f32, mine: f32, width: f32) -> bool {
    let st = &car.state;
    returning_into_path(
        car.bus.as_ref().is_some_and(|bus| bus.pulling_out),
        st.odometer - st.lateral_ramp.2,
        gap,
        st.lateral_target,
        mine,
        width,
    )
}

// A bus already rolling out can still be clear of the follower's path
// at first, yet be in it by the time the follower reaches the rear bumper.
// Do not give a standing bus priority, or ask a car already beside it
// to brake for the back of the bus.
fn returning_into_path(
    pulling_out: bool,
    progress: f32,
    rear_gap: f32,
    target: f32,
    mine: f32,
    width: f32,
) -> bool {
    pulling_out && progress > 0.0 && rear_gap > 0.0 && (target - mine).abs() <= width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_committed_to_the_lane_is_a_lead_before_the_bodies_overlap() {
        // The following car still sees 2.93 m of lateral separation for
        // 2.39 m of combined clearance, but the bus is returning to zero.
        let lead = |out, moved, gap, mine| returning_into_path(out, moved, gap, 0.0, mine, 2.39);
        assert!(lead(true, 2.09, 4.1, 0.0));
        assert!(!lead(false, 2.09, 4.1, 0.0));
        assert!(!lead(true, 0.0, 29.28, 0.0));
        assert!(!lead(true, 2.09, -1.0, 0.0));
        assert!(!lead(true, 2.09, 4.1, -3.0));
    }
}
