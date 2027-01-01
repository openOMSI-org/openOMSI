use super::{Settings, bounded_float};

impl Settings {
    /// The setting `fireworks`: `auto` is all of them in Enhanced on a computer, fewer otherwise.
    pub fn fireworks(&self) -> omsi_scene::Fireworks {
        let auto = self.mode().starts_with("enhanced") && !crate::platform::MOBILE;
        omsi_scene::Fireworks::from_setting(match self.fireworks.as_str() {
            "auto" if auto => "all",
            "auto" => "fewer",
            chosen => chosen,
        })
    }

    /// The lit LEDs' glow and mipmaps, the nightmap glow, the world's and the night's
    /// brightness and the graphics interface (`from_text`): an unreadable number keeps the
    /// default.
    #[rustfmt::skip]
    pub(super) fn read_graphics(&mut self, k: &str, v: &str) {
        let v = v.trim();
        match k {
            "led_glow" => self.led_glow = v.parse::<i32>().map(|x| x.clamp(0, 15) as u8).unwrap_or(self.led_glow),
            "nightmap_glow" => self.nightmap_glow = bounded_float(v, 0.0, 4.0, self.nightmap_glow),
            "night_brightness" => self.night_brightness = bounded_float(v, 0.0, 3.0, self.night_brightness),
            "brightness" => self.brightness = bounded_float(v, 0.0, 2.0, self.brightness),
            "colour_grade" => self.colour_grade = bounded_float(v, 0.0, 1.0, self.colour_grade),
            "colour_saturation" => self.colour_saturation = bounded_float(v, 0.0, 2.0, self.colour_saturation),
            "colour_contrast" => self.colour_contrast = bounded_float(v, 0.5, 1.5, self.colour_contrast),
            "tone_mapping" => self.tone_mapping = v.parse::<f32>().ok().filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 3.0).round()).unwrap_or(self.tone_mapping),
            "driving_motion_blur" => self.driving_motion_blur = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"),
            "driving_motion_blur_intensity" => self.driving_motion_blur_intensity = bounded_float(v, 0.0, 1.0, self.driving_motion_blur_intensity),
            "led_mips" => self.led_mips = bounded_float(v, 0.0, 4.0, self.led_mips),
            "graphics_api" => self.graphics_api = v.to_ascii_lowercase(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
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
}
