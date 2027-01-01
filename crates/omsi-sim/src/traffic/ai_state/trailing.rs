use super::smooth01;

/// Where a rear axle has got to (0..1) whose front axle, `arm` ahead of it (in lengths of the
/// curve), moves over along `smooth01`: it is dragged after it, y + arm · y' = smooth01(t).
pub(super) fn trailing(t: f32, arm: f32) -> f32 {
    let t = t.max(0.0);
    if t > 1.0 + 6.0 * arm {
        return 1.0;
    }
    let on = |t: f32| {
        let (a, b, c) = (6.0 * t * (1.0 - t), 6.0 - 12.0 * t, -12.0);
        smooth01(t) - arm * a + arm * arm * b
            - arm.powi(3) * c
            - (6.0 * arm * arm + 12.0 * arm.powi(3)) * (-t / arm).exp()
    };
    if t <= 1.0 {
        on(t)
    } else {
        1.0 - (1.0 - on(1.0)) * ((1.0 - t) / arm).exp()
    }
}

#[cfg(test)]
mod bay_tests {
    use super::super::*;

    /// The nose of a bus moving over into a bay goes to the bay's line and not past it, and the
    /// rear comes in after it.
    #[test]
    fn a_bus_pulls_into_a_bay_without_swinging_its_nose_past_it() {
        let nose = |trail: (f32, f32, f32), x: f32| {
            let mut st = AiState::new(0, 0.0, 7, &TrafficLaws::default());
            st.lateral_ramp = (0.0, 3.0, 10.0, 24.0);
            st.lateral_trail = trail;
            let y = |x: f32| st.lateral_at(x);
            (y(x) + 6.0 * (y(x + 0.05) - y(x - 0.05)) / 0.1, y(x))
        };
        let most = |trail| (0..60).map(|x| nose(trail, x as f32).0).fold(0.0, f32::max);
        assert!(most((0.0, 0.0, 0.0)) > 3.2);
        // (another ramp from the same place, as a trial of making way, is not the bay's)
        assert_eq!(most((2.0, 10.0, 6.0)), most((0.0, 0.0, 0.0)));
        assert!(
            most((3.0, 10.0, 6.0)) < 3.03,
            "{:.2}",
            most((3.0, 10.0, 6.0))
        );
        assert!((nose((3.0, 10.0, 6.0), 60.0).1 - 3.0).abs() < 0.03);
    }
}
