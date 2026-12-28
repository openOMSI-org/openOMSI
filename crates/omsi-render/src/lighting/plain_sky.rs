//! The exposure of a plainly shaded picture under the Enhanced sky (`Lighting::plain`).
//!
//! The Enhanced picture is metered after it is drawn, and a sky much brighter than the street
//! darkens it. The plain picture has no such pass. With the sun at the horizon the light model
//! still shows the street as by day, and the sky over it came out white (#1343).

use super::enhanced::METER_DARKEN;
use crate::Renderer;
use crate::atmosphere::{SKY_LUT_H, SKY_LUT_W, SkyState, lut_elevation};
use glam::Vec3;

/// How far over mid grey (EV) the sky may stand on average. A clear sky at noon is at about
/// 0.3, a rain sky at 0.8, the one after sunset was at 2.1.
const SKY_OVER_GREY: f32 = 0.9;

/// The mean brightness (log2 of the luminance) of the sky from 3° to 45° over the horizon, what
/// a street's view has of it, all the way round.
fn sky_level(st: &SkyState) -> f32 {
    let elevation = |row: f32| lut_elevation(row / SKY_LUT_H as f32);
    let (mut sum, mut weight) = (0.0, 0.0);
    for (row, cells) in st.lut.chunks_exact(SKY_LUT_W as usize).enumerate() {
        let el = elevation(row as f32 + 0.5);
        if !(3.0..45.0).contains(&el.to_degrees()) {
            continue;
        }
        let w = el.cos() * (elevation(row as f32 + 1.0) - elevation(row as f32));
        for c in cells {
            let light = Vec3::new(c[0], c[1], c[2]).dot(Vec3::new(0.2126, 0.7152, 0.0722));
            sum += (light * st.lut_scale).max(1e-9).log2() * w;
            weight += w;
        }
    }
    sum / weight
}

/// What the plain picture's exposure is corrected by (EV, 0 or below) for this sky at the
/// pre-exposure `log_exposure` (its natural log), at most as far as the metering may darken.
pub(crate) fn plain_metering(st: &SkyState, log_exposure: f32) -> f32 {
    let shown = sky_level(st) + log_exposure / std::f32::consts::LN_2;
    let over = shown - 0.18f32.log2() - SKY_OVER_GREY;
    -over.clamp(0.0, METER_DARKEN)
}

impl Renderer {
    /// Whether the Enhanced sky was made (`passes::leave_out_enhanced`); the rest of the
    /// Enhanced picture may still be missing (`passes::only_the_sky`).
    pub(crate) fn enhanced_sky_made(&self) -> bool {
        self.sky.sky_mirror_pipeline.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::SkyInput;

    fn metering(sun_elevation: f32) -> f32 {
        let el = sun_elevation.to_radians();
        let st = SkyState::compute(&SkyInput {
            sun_dir: Vec3::new(el.cos(), 0.0, el.sin()),
            ..Default::default()
        });
        plain_metering(&st, st.exposure.ln())
    }

    #[test]
    fn only_a_sky_far_brighter_than_the_street_darkens_the_plain_picture() {
        let (noon, sunset, night) = (metering(60.0), metering(-0.5), metering(-20.0));
        assert!(noon > -0.1, "noon {noon}");
        assert!((-METER_DARKEN..-0.4).contains(&sunset), "sunset {sunset}");
        assert_eq!(night, 0.0);
    }

    #[test]
    fn the_correction_follows_the_exposure_and_ends_where_the_metering_does() {
        let st = SkyState::compute(&SkyInput {
            sun_dir: Vec3::new(0.5, 0.0, 0.866),
            ..Default::default()
        });
        let at = |ev: f32| plain_metering(&st, ev * std::f32::consts::LN_2);
        assert_eq!(at(-20.0), 0.0);
        assert_eq!(at(20.0), -METER_DARKEN);
        // (halfway between the two ends one stop of light is one stop of correction)
        let level = 0.18f32.log2() + SKY_OVER_GREY - sky_level(&st);
        assert!((at(level + 1.0) + 1.0).abs() < 1e-3, "{}", at(level + 1.0));
    }
}
