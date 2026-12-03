//! Texture sidecar flags that decide how much rain a surface holds.

use crate::TextureCfg;

fn cfg(text: &str) -> TextureCfg {
    TextureCfg::parse(&omsi_cfg::CfgFile::from_str("asphalt.bmp.cfg", text))
}

#[test]
fn wet_cfg_marks_only_surfaces_a_film_can_stand_on() {
    // No [surface]: Omsi.exe's default is asphalt.
    assert_eq!(cfg("[wet]\n").wetness_kind(), 0.5);
    assert_eq!(cfg("[wet]\n[surface]\n0\n").wetness_kind(), 0.5);
    assert_eq!(cfg("[wet]\n[surface]\n4\n").wetness_kind(), 0.0);
    assert_eq!(cfg("[wet]\n[surface]\n6\n").wetness_kind(), 0.0);
    // The existing flags keep their meanings, including [moisture]'s porous exception.
    assert_eq!(cfg("[moisture]\n[surface]\n4\n").wetness_kind(), 0.0);
    assert_eq!(cfg("[puddles]\n[surface]\n4\n").wetness_kind(), 1.0);
}
