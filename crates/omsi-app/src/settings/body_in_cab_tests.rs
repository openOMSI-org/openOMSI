//! The driver's body in the cab view (#3893) is off by default, and the line the game's
//! option writes (as for `hands_in_cab`) survives a save from the launcher.
use super::Settings;

#[test]
fn body_in_cab_survives_a_save_from_the_launcher() {
    let key = "body_in_cab";
    assert!(!Settings::default().body_in_cab);
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [false, true, false] {
            // (the game's menu sets the one key in options.cfg)
            let native = format!("{}{key}={}\n", Settings::default().to_text(), on as u8);
            assert_eq!(Settings::from_text(&native).body_in_cab, on);
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            assert_eq!(Settings::from_text(&text).body_in_cab, on);
            let lines = text
                .lines()
                .filter(|l| l.starts_with(&format!("{key}=")))
                .count();
            assert_eq!(lines, 1);
        }
    }
}
