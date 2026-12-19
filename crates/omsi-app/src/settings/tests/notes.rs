use super::super::Settings;

#[test]
fn the_note_kinds_go_round_the_file() {
    let mut s = Settings::desktop();
    (
        s.notes_driving,
        s.notes_script,
        s.notes_trip,
        s.notes_tickets,
        s.notes_tickets_right,
        s.notes_camera,
    ) = (false, true, false, true, true, false);
    let back = Settings::from_text(&s.to_text());
    assert_eq!(
        (
            back.notes_driving,
            back.notes_script,
            back.notes_trip,
            back.notes_tickets,
            back.notes_tickets_right,
            back.notes_camera
        ),
        (false, true, false, true, true, false)
    );
}

/// The camera cards stay on for an old file without the key (nothing changes for a player
/// who does not touch the switch), and the launcher's file keeps the switch off once it is.
#[test]
fn the_camera_notes_are_on_unless_switched_off() {
    assert!(Settings::from_text("").notes_camera);
    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(launcher["notes_camera"], serde_json::json!(true));
    launcher["notes_camera"] = serde_json::json!(false);
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(!Settings::from_text(&text).notes_camera);
}
