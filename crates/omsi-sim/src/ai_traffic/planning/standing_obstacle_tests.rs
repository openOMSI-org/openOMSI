use super::long_stopped_car_can_be_passed;

#[test]
fn a_long_stopped_queue_member_is_not_a_passing_obstacle() {
    assert!(!long_stopped_car_can_be_passed(
        30.0, false, false, false, "lead"
    ));
    assert!(!long_stopped_car_can_be_passed(
        30.0,
        false,
        false,
        false,
        "keep_back"
    ));
}

#[test]
fn a_long_stopped_junction_waiter_is_not_a_passing_obstacle() {
    assert!(!long_stopped_car_can_be_passed(
        30.0, false, false, true, ""
    ));
    assert!(!long_stopped_car_can_be_passed(
        30.0, false, true, false, ""
    ));
    assert!(!long_stopped_car_can_be_passed(
        30.0, true, false, false, ""
    ));
}

#[test]
fn an_unheld_stopped_vehicle_can_still_be_passed() {
    assert!(long_stopped_car_can_be_passed(
        30.0, false, false, false, "parked"
    ));
    assert!(!long_stopped_car_can_be_passed(
        20.0, false, false, false, "parked"
    ));
}
