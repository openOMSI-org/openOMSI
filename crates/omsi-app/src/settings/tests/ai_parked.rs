/// The AI driving through a parked car standing in its lane, as Omsi.exe's does, is off at
/// first and kept through the launcher's file.
#[test]
fn the_ai_driving_through_parked_cars_is_off_at_first_and_kept() {
    assert!(!super::super::Settings::default().ai_drive_through_parked);
    assert!(super::super::Settings::from_text("ai_drive_through_parked=1\n").ai_drive_through_parked);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["ai_drive_through_parked"], false);
    launcher["ai_drive_through_parked"] = serde_json::json!(true);
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(super::super::Settings::from_text(&text).ai_drive_through_parked);
}
