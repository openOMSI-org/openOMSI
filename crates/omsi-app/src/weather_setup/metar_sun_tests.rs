use super::*;

#[test]
fn station_selection_matches_all_supported_metar_weather_forms() {
    let root = std::path::Path::new("OMSI");
    for weather in [
        "metar:sbsv",
        "METAR:SBSV",
        "metar-report:SBSV CAVOK",
        "METAR-REPORT:sbsv CAVOK",
        "Metar-Report:SBSV CAVOK",
    ] {
        assert_eq!(selected_station("", Some(weather), root, "map"), "SBSV");
        assert_eq!(
            selected_station(" sbgl ", Some(weather), root, "map"),
            "SBGL"
        );
    }
}

#[test]
fn unchanged_selection_reuses_owned_state_and_disabling_clears_it() {
    let root = std::path::Path::new("OMSI");
    let selection = Selection {
        station: "SBSV".into(),
        weather: None,
        root: root.into(),
        map: "map".into(),
    };
    assert!(selection.matches("SBSV", None, root, "map"));
    assert!(!selection.matches("SBGL", None, root, "map"));
    assert!(!selection.matches("SBSV", Some("metar:SBGL"), root, "map"));
    assert!(!selection.matches("SBSV", None, root, "other-map"));
    assert!(!selection.matches("SBSV", None, std::path::Path::new("other-root"), "map"));
    let mut sun = MetarSun {
        selection: Some(selection),
        station: Some("SBSV".into()),
        coordinates: Some((-12.91, -38.33)),
        ..Default::default()
    };
    let station_pointer = sun.station.as_ref().unwrap().as_ptr();
    let selection_pointer = sun.selection.as_ref().unwrap().station.as_ptr();
    for _ in 0..1000 {
        sun.update(true, "SBSV", None, root, "map");
        assert_eq!(sun.station.as_ref().unwrap().as_ptr(), station_pointer);
        assert_eq!(
            sun.selection.as_ref().unwrap().station.as_ptr(),
            selection_pointer
        );
        assert_eq!(sun.coordinates(), Some((-12.91, -38.33)));
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    sun.pending = Some(receiver);
    sun.update(false, "SBSV", None, root, "map");
    assert!(sender.send(Some((1.0, 2.0))).is_err());
    assert!(sun.pending.is_none() && sun.retry_at.is_none());
    assert!(sun.selection.is_none() && sun.station.is_none());
    assert_eq!(sun.coordinates(), None);
}

#[test]
fn station_coordinates_are_signed_and_match_the_selected_icao() {
    let body = r#"[{"icaoId":"EDDB","lat":52.37,"lon":13.52},{"icaoId":"SBSV","lat":-12.91,"lon":-38.33}]"#;
    assert_eq!(coordinates_from_json(body, "SBSV"), Some((-12.91, -38.33)));
    assert_eq!(coordinates_from_json(body, "SBGL"), None);
}

#[test]
fn malformed_or_missing_coordinates_are_not_used() {
    for body in [
        "[]",
        r#"[{"icaoId":"SBSV","lat":91,"lon":-38.33}]"#,
        r#"[{"icaoId":"SBSV","lon":-38.33}]"#,
        "invalid",
    ] {
        assert_eq!(coordinates_from_json(body, "SBSV"), None);
    }
    assert_eq!(
        coordinates_from_json(r#"[{"icaoId":"TEST","lat":0,"lon":0}]"#, "TEST"),
        Some((0.0, 0.0))
    );
}
