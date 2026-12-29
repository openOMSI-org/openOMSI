use super::Settings;
use crate::settings::headset_viewport;

#[test]
fn triple_hud_defaults_to_the_centre_panel_and_can_span() {
    let mut s = Settings::from_text("triple_screen=1\n");
    assert_eq!(s.hud_viewport((5760, 1080)), [1920.0, 0.0, 1920.0, 1080.0]);
    assert_eq!(s.hud_viewport((5761, 1080)), [1921.0, 0.0, 1921.0, 1080.0]);
    // (two screens, #2046: the main one is on the right of the left one)
    for (layout, x) in [("left", 1920.0), ("right", 0.0)] {
        let s = Settings::from_text(&format!("triple_screen=1\ntriple_layout={layout}\n"));
        assert_eq!(s.hud_viewport((3840, 1080)), [x, 0.0, 1920.0, 1080.0]);
        assert_eq!(s.shell_area((3840, 1080)), [x, 0.0, 1920.0, 1080.0]);
        assert_eq!(Settings::from_text(&s.to_text()), s);
    }
    s.triple_hud_center = false;
    assert_eq!(s.hud_viewport((5761, 1080)), [0.0, 0.0, 5761.0, 1080.0]);
    let s = Settings::from_text("triple_screen=0\n");
    assert_eq!(s.hud_viewport((1920, 1080)), [0.0, 0.0, 1920.0, 1080.0]);
    // (one wide screen keeps its menu across the window)
    let s = Settings::from_text("hud_safe_area=1\n");
    assert_eq!(s.shell_area((3440, 1440)), [0.0, 0.0, 3440.0, 1440.0]);
}

#[test]
fn a_headset_keeps_the_panels_off_a_wide_window_s_sides() {
    assert_eq!(headset_viewport((1920, 1080)), [285.0, 0.0, 1350.0, 1080.0]);
    assert_eq!(headset_viewport((800, 1000)), [0.0, 0.0, 800.0, 1000.0]);
}
