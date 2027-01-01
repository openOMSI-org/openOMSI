use super::super::Settings;

#[test]
fn driver_character_setting_round_trip() {
    assert_eq!(Settings::default().driver_character, "");
    let s = Settings::from_text("driver_character=Male_Adult_03\n");
    assert_eq!(s.driver_character, "Male_Adult_03");
    assert!(s.to_text().contains("driver_character=Male_Adult_03\n"));
    // (a child, or a name no character has: the map's driver)
    for other in [
        "Male_Child_01",
        "../x",
        "Humans/../x.hum",
        "C:/x.hum",
        "/x.hum",
        "x.txt",
        "",
    ] {
        let s = Settings::from_text(&format!("driver_character={other}\n"));
        assert_eq!(s.driver_character, "");
    }
    let s = Settings::from_text("driver_character=Humans\\axyz\\man01.hum\n");
    assert_eq!(s.driver_character, "Humans/axyz/man01.hum");
    assert!(
        s.to_text()
            .contains("driver_character=Humans/axyz/man01.hum\n")
    );
}

#[test]
fn character_models_setting_round_trip() {
    assert_eq!(Settings::default().character_models, "original");
    let s = Settings::from_text("character_models=mixed\n");
    assert_eq!(s.character_models, "mixed");
    assert!(s.to_text().contains("character_models=mixed"));
    assert_eq!(
        Settings::from_text("character_models=whatever\n").character_models,
        "original"
    );
}
