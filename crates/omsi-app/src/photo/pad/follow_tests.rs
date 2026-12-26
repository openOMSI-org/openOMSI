#[test]
fn a_phones_pad_moves_the_camera_and_takes_the_photo() {
    let mut pad = omsi_input::pad_now::PadNow::default();
    pad.axes = [1.0, 0.0, 0.0, 1.0, 0.0, 1.0];
    pad.presses = vec![(gilrs::Button::South, true), (gilrs::Button::East, false)];
    let mut state = super::PadState::default();
    assert!(matches!(state.follow(&pad)[..], [super::Request::Take]));
    assert_eq!(state.moving, glam::Vec3::new(1.0, 0.0, 1.0));
    assert_eq!(state.look, [0.0, -1.6]);
}
