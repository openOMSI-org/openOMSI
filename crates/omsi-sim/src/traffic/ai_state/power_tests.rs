//! `power_limited`: the pull of a vehicle at constant power.
use super::power_limited;

#[test]
fn a_road_vehicle_is_not_limited() {
    assert_eq!(power_limited(1.4, None, 30.0), 1.4);
}

#[test]
fn the_pull_falls_with_speed_at_constant_power() {
    // 12 W/kg: 1.2 m/s² at 10 m/s, 0.6 at 20, the start effort at a crawl
    assert!((power_limited(1.5, Some(12.0), 10.0) - 1.2).abs() < 1e-5);
    assert!((power_limited(1.5, Some(12.0), 20.0) - 0.6).abs() < 1e-5);
    assert_eq!(power_limited(1.0, Some(12.0), 0.2), 1.0);
    assert_eq!(power_limited(1.0, Some(12.0), 500.0), 0.08);
}
