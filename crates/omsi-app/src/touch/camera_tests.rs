use super::{Touch, arrow_step};

#[test]
fn held_arrows_turn_and_release_returns_without_changing_dragged_yaw() {
    let mut offset = 0.0;
    for _ in 0..10 {
        let (delta, next) = arrow_step(offset, 1.0, 0.1, true);
        assert_eq!(delta, 0.0);
        offset = next;
    }
    assert_eq!(offset, 90.0);
    for _ in 0..5 {
        offset = arrow_step(offset, 0.0, 0.1, true).1;
    }
    assert_eq!(offset, 0.0);
    assert_eq!(arrow_step(0.0, -1.0, 0.1, true), (0.0, -10.0));
}

#[test]
fn persistent_turn_stays_and_opposite_arrows_cancel() {
    assert_eq!(arrow_step(0.0, 1.0, 0.1, false), (10.0, 0.0));
    assert_eq!(arrow_step(0.0, 0.0, 0.1, false), (0.0, 0.0));
    assert_eq!(arrow_step(0.0, -1.0, 0.1, false), (-10.0, 0.0));
}

#[test]
fn disabled_touch_clears_the_temporary_arrow_angle() {
    let mut touch = Touch::new();
    touch.camera_offset = 40.0;
    touch.enabled = false;
    assert_eq!(touch.camera_step(0.1, true, true, true), (0.0, 0.0));
    assert_eq!(touch.camera_offset, 0.0);
}
