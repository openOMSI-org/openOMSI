use super::super::Settings;

#[test]
fn driver_character_setting_round_trip() {
    assert_eq!(Settings::default().driver_character, "");
    let s = Settings::from_text("driver_character=Male_Adult_03\n");
    assert_eq!(s.driver_character, "Male_Adult_03");
    assert!(s.to_text().contains("driver_character=Male_Adult_03\n"));
    // (a child, or a name no character has: the map's driver)
    for other in ["Male_Child_01", "../x", ""] {
        let s = Settings::from_text(&format!("driver_character={other}\n"));
        assert_eq!(s.driver_character, "");
    }
}
