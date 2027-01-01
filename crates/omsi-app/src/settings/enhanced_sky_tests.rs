use super::Settings;

/// Vanilla+ only (#1343): the Enhanced sky in the session's renderer.
#[test]
fn enhanced_sky_belongs_to_vanilla_plus() {
    let sky = Settings::from_text("graphics=vanilla_plus\nenhanced_sky=1\n");
    assert!(sky.enhanced_sky && Settings::from_text(&sky.to_text()).enhanced_sky);
    let args = <crate::Args as clap::Parser>::parse_from(["openomsi"]);
    let session = |s: &Settings| {
        let session = crate::startup::SessionSettings::for_session(s, &args);
        let o = session.render_options(s);
        (o.enhanced_sky, o.no_enhanced, session.enhanced)
    };
    assert_eq!(session(&sky), (true, false, false));
    let classic = Settings::from_text("graphics=vanilla\nenhanced_sky=1\n");
    assert_eq!(session(&classic), (false, true, false));
}

#[test]
fn fireworks_setting_round_trips_and_follows_the_graphics_style() {
    assert_eq!(Settings::default().fireworks, "auto");
    for mode in ["auto", "all", "fewer", "off"] {
        let s = Settings::from_text(&format!("fireworks={mode}\n"));
        assert_eq!(s.fireworks, mode);
        assert_eq!(Settings::from_text(&s.to_text()).fireworks, mode);
        let mut launcher = omsi_launcher_lib::settings_from_text(None);
        launcher["fireworks"] = serde_json::json!(mode);
        let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
        assert_eq!(Settings::from_text(&saved).fireworks, mode);
    }
    assert_eq!(Settings::from_text("fireworks=lots\n").fireworks, "auto");
    use omsi_scene::Fireworks;
    let of = |text: &str| Settings::from_text(text).fireworks();
    assert_eq!(of("graphics=vanilla\n"), Fireworks::Fewer);
    assert_eq!(of("graphics=vanilla_plus\n"), Fireworks::Fewer);
    if !crate::platform::MOBILE {
        assert_eq!(of("graphics=enhanced\n"), Fireworks::All);
    }
    assert_eq!(of("graphics=enhanced\nfireworks=off\n"), Fireworks::Off);
    assert_eq!(of("graphics=vanilla\nfireworks=all\n"), Fireworks::All);
}
