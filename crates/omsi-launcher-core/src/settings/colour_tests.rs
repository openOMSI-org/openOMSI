use super::{settings_from_text, settings_to_text};
use serde_json::json;

#[test]
fn colour_controls_survive_launcher_roundtrip() {
    let page = settings_from_text(Some(
        "version=7\ncolour_grade=0.4\ncolour_saturation=1.2\ncolour_contrast=0.8\ntone_mapping=2.6\n",
    ));
    for (key, expected) in [
        ("colour_grade", 0.4),
        ("colour_saturation", 1.2),
        ("colour_contrast", 0.8),
        ("tone_mapping", 3.0),
    ] {
        assert_eq!(page[key].as_f64(), Some(expected), "{key}");
        let saved = settings_to_text(&page, None);
        let reread = settings_from_text(Some(&saved));
        assert_eq!(reread[key].as_f64(), Some(expected), "{key}");
    }
}

#[test]
fn colour_controls_keep_defaults_and_clamp_in_both_directions() {
    let defaults = settings_from_text(Some("version=7"));
    let invalid = settings_from_text(Some(
        "version=7\ncolour_grade=NaN\ncolour_saturation=inf\ncolour_contrast=bad\ntone_mapping=NaN\n",
    ));
    for (key, expected) in [
        ("colour_grade", 1.0),
        ("colour_saturation", 1.0),
        ("colour_contrast", 1.0),
        ("tone_mapping", 0.0),
    ] {
        assert_eq!(defaults[key].as_f64(), Some(expected), "{key}");
        assert_eq!(invalid[key].as_f64(), Some(expected), "{key}");
    }
    let page = json!({
        "colour_grade": -1.0,
        "colour_saturation": 9.0,
        "colour_contrast": -1.0,
        "tone_mapping": 9.0,
    });
    let saved = settings_to_text(&page, None);
    let reread = settings_from_text(Some(&saved));
    for (key, expected) in [
        ("colour_grade", 0.0),
        ("colour_saturation", 2.0),
        ("colour_contrast", 0.5),
        ("tone_mapping", 3.0),
    ] {
        assert_eq!(reread[key].as_f64(), Some(expected), "{key}");
    }
}
