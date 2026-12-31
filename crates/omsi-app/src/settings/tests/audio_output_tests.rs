use super::Settings;

#[test]
fn selected_audio_output_round_trips_and_old_settings_follow_the_system_default() {
    let settings = Settings {
        audio_output: "wasapi:{device-id}".into(),
        ..Default::default()
    };
    assert_eq!(Settings::from_text(&settings.to_text()), settings);
    assert!(Settings::from_text("version=10\n").audio_output.is_empty());
}
