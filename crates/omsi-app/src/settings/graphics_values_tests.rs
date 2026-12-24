use super::*;

#[test]
fn display_colour_settings_roundtrip_and_clamp() {
    fn values(s: &Settings) -> (f32, f32, f32, f32) {
        (
            s.colour_grade,
            s.colour_saturation,
            s.colour_contrast,
            s.tone_mapping,
        )
    }
    let defaults = Settings::from_text("");
    assert_eq!(values(&defaults), (1.0, 1.0, 1.0, 0.0));
    let s = Settings::from_text(
        "colour_grade=0\ncolour_saturation=9\ncolour_contrast=-1\ntone_mapping=2\n",
    );
    assert_eq!(values(&s), (0.0, 2.0, 0.5, 2.0));
    let ui = omsi_launcher_lib::settings_from_text(Some(&s.to_text()));
    let back = Settings::from_text(&omsi_launcher_lib::settings_to_text(&ui, None));
    assert_eq!(values(&back), values(&s));
    let invalid = Settings::from_text(
        "colour_grade=NaN\ncolour_saturation=inf\ncolour_contrast=bad\ntone_mapping=NaN\n",
    );
    assert_eq!(values(&invalid), values(&defaults));
}
