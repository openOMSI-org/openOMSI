//! AI driver recklessness (#3722) is off by default, capped at 100 %, and survives saves
//! from the launcher and from the game.
use super::super::Settings;

#[test]
fn ai_recklessness_is_opt_in_and_survives_launcher_and_game_saves() {
    assert_eq!(Settings::default().ai_recklessness, 0.0);
    assert_eq!(
        Settings::from_text("ai_recklessness=125\n").ai_recklessness,
        100.0
    );

    let mut launcher = omsi_launcher_lib::settings_from_text(None);
    launcher["ai_recklessness"] = serde_json::json!(35.0);
    let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert_eq!(Settings::from_text(&saved).ai_recklessness, 35.0);

    let game = Settings {
        ai_recklessness: 65.0,
        ..Default::default()
    };
    assert!(game.to_text().contains("ai_recklessness=65"));
}
