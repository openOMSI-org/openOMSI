use super::super::Settings;

/// The AI driving through a parked car standing in its lane, as Omsi.exe's does, is off at
/// first and kept through the launcher's file.
#[test]
fn the_ai_driving_through_parked_cars_is_off_at_first_and_kept() {
    assert!(!Settings::default().ai_drive_through_parked);
    assert!(Settings::from_text("ai_drive_through_parked=1\n").ai_drive_through_parked);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["ai_drive_through_parked"], false);
    launcher["ai_drive_through_parked"] = serde_json::json!(true);
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(Settings::from_text(&text).ai_drive_through_parked);
}

/// Yazouv on #4943: the setting reaches the traffic however it is built (a session in a
/// window, `--offscreen`): it is set with the other `ai_*` settings, not by one caller.
#[test]
fn the_ai_driving_through_parked_cars_reaches_the_traffic() {
    let root = std::env::temp_dir().join(format!("openomsi-ai-parked-{}", std::process::id()));
    let map = root.join("maps/test/global.cfg");
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    std::fs::write(&map, "[name]\nParked regression\n").unwrap();
    let world = crate::scene::World::open(&root, &map, 20261219).unwrap();
    let mut t = crate::traffic::Traffic::new(&root, &world, 0).unwrap();
    for on in [true, false] {
        let text = format!("ai_drive_through_parked={}\n", on as u8);
        crate::traffic::apply_settings(&mut t, &Settings::from_text(&text));
        assert_eq!(t.drive_through_parked, on);
    }
    let _ = std::fs::remove_dir_all(&root);
}
