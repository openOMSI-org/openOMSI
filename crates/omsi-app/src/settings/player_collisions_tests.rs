use super::Settings;

#[test]
fn off_at_first_and_kept_by_the_game_and_the_launcher() {
    let key = "player_collisions";
    assert!(!Settings::desktop().player_collisions && !Settings::phone().player_collisions);
    for on in [true, false] {
        let settings = Settings {
            player_collisions: on,
            ..Default::default()
        };
        let native = settings.to_text();
        let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), false);
        assert_eq!(launcher[key], on);
        let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
        assert_eq!(Settings::from_text(&text).player_collisions, on);
    }
}
