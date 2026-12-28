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
