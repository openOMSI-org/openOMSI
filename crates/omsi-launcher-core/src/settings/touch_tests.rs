use crate::{settings_from_text, settings_to_text};
use serde_json::json;

/// What the game's menus change here is written, over an older file as well (the writer knew none
/// of these keys and kept the old line).
#[test]
fn touch_settings_changed_in_the_game_are_saved() {
    let old = "version=6\ntouch_steer_calm=1\ntouch_camera_mode=both\n";
    let mut v = settings_from_text(Some(old));
    assert_eq!(v["touch_steer_calm"], true);
    assert_eq!(v["touch_classic_wheel"], false);
    v["touch_steer_calm"] = json!(false);
    v["touch_classic_wheel"] = json!(true);
    v["touch_camera_mode"] = json!("arrows");
    v["touch_layout"] = json!("horn:0.2500,0.7500,1.50;map:off");
    let text = settings_to_text(&v, Some(old));
    let read = settings_from_text(Some(&text));
    for k in [
        "touch_steer_calm",
        "touch_classic_wheel",
        "touch_camera_mode",
        "touch_layout",
    ] {
        assert_eq!(read[k], v[k], "{k}");
        assert_eq!(
            text.lines()
                .filter(|l| l.starts_with(&format!("{k}=")))
                .count(),
            1
        );
    }
}
