//! The window size read from the settings, and the fullscreen scene cap.

#[test]
fn the_window_size_is_read_from_the_settings() {
    assert_eq!(
        super::resolution_of("msaa=4\nresolution=1280x800\n"),
        Some((1280, 800))
    );
    assert_eq!(super::resolution_of("resolution=auto\n"), None);
    assert_eq!(
        super::resolution_of("window_size=1920*1080\n"),
        Some((1920, 1080))
    );
    assert_eq!(
        super::resolution_of("resolution=3440x1440\n"),
        Some((3440, 1440))
    );
    assert_eq!(
        super::resolution_of("resolution=5120x1440\n"),
        Some((5120, 1440))
    );
    assert_eq!(super::resolution_of("vsync=1\n"), None);
}

#[test]
fn the_custom_fullscreen_resolution_is_a_mac_only_scene_cap() {
    let window = Some((1280, 800));
    let mut s = super::Settings::from_text(
        "fullscreen=1\nresolution=1280x800\nfullscreen_resolution=1920x1080\n",
    );
    assert_eq!(s.fullscreen_resolution, Some((1920, 1080)));
    let expected = if cfg!(target_os = "macos") {
        Some((1920, 1080))
    } else {
        window
    };
    assert_eq!(s.fullscreen_scene_cap(false, true, window), expected);
    assert_eq!(s.fullscreen_scene_cap(false, false, None), None);
    assert_eq!(s.fullscreen_scene_cap(false, false, window), None);
    s.fullscreen = false;
    assert_eq!(s.fullscreen_scene_cap(false, true, window), None);
    s.fullscreen = true;
    assert_eq!(s.fullscreen_scene_cap(true, true, window), None);
}
