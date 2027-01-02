use super::Settings;

#[test]
fn cheap_ssao_is_opt_in_and_round_trips_through_settings() {
    let default = Settings::from_text("");
    assert!(!default.ssao_cheap);
    let settings = Settings::from_text("graphics=vanilla_plus\nssao=1\nssao_cheap=1\n");
    assert!(settings.ssao_cheap);
    assert!(Settings::from_text(&settings.to_text()).ssao_cheap);
    let mut ui = omsi_launcher_lib::settings_from_text(None);
    assert_eq!(ui["ssao_cheap"], false);
    ui["ssao_cheap"] = serde_json::json!(true);
    let saved = omsi_launcher_lib::settings_to_text(&ui, None);
    assert!(Settings::from_text(&saved).render_options().ssao_cheap);
    assert_eq!(
        omsi_launcher_lib::settings_from_text(Some(&saved))["ssao_cheap"],
        true
    );
    assert!(omsi_launcher_lib::GRAPHICS_PROFILE_KEYS.contains(&"ssao_cheap"));
}

/// Force minimum loading is off unless turned on, and survives the launcher round trip.
#[test]
fn force_minimum_loading_is_off_until_turned_on() {
    assert!(!Settings::from_text("msaa=2\n").force_minimum_loading);
    let on = Settings {
        force_minimum_loading: true,
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&on.to_text()), on);
    let launcher = omsi_launcher_lib::settings_from_text(Some("force_minimum_loading=1\n"));
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    assert!(Settings::from_text(&text).force_minimum_loading);
}

#[test]
fn the_tiles_loaded_before_the_start_are_off_until_chosen() {
    assert_eq!(Settings::from_text("msaa=2\n").start_tiles, 0);
    assert_eq!(Settings::from_text("start_tiles=9999\n").start_tiles, 225);
    let launcher = omsi_launcher_lib::settings_from_text(Some("start_tiles=81\n"));
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    let game = Settings::from_text(&text);
    assert_eq!(game.start_tiles, 81);
    assert_eq!(Settings::from_text(&game.to_text()), game);
}

/// Every object is shown unless a lower complexity is chosen; no more than OMSI's four levels.
#[test]
fn object_complexity_shows_everything_until_lowered() {
    assert_eq!(Settings::from_text("msaa=2\n").object_complexity, 3);
    assert_eq!(
        Settings::from_text("object_complexity=9\n").object_complexity,
        3
    );
    let launcher = omsi_launcher_lib::settings_from_text(Some("object_complexity=1\n"));
    let text = omsi_launcher_lib::settings_to_text(&launcher, None);
    let game = Settings::from_text(&text);
    assert_eq!(game.object_complexity, 1);
    assert_eq!(Settings::from_text(&game.to_text()), game);
    assert!(omsi_launcher_lib::GRAPHICS_PROFILE_KEYS.contains(&"object_complexity"));
}
