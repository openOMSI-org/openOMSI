#[test]
fn the_minimum_frame_rate_is_off_until_chosen_and_reaches_the_game_from_the_launcher() {
    assert_eq!(super::Settings::default().min_fps, 0);
    assert_eq!(super::Settings::from_text("").min_fps, 0);
    assert_eq!(super::Settings::from_text("min_fps=45\n").min_fps, 45);
    assert_eq!(super::Settings::from_text("min_fps=9999\n").min_fps, 240);
    assert_eq!(super::Settings::from_text("min_fps=-5\n").min_fps, 0);
    let on = super::Settings {
        min_fps: 60,
        ..Default::default()
    };
    assert_eq!(super::Settings::from_text(&on.to_text()), on);
    let launcher = omsi_launcher_lib::settings_from_text(Some("min_fps=50\n"));
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert_eq!(super::Settings::from_text(&saved).min_fps, 50, "{saved}");
}
