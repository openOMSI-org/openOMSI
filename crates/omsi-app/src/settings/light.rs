use super::Settings;

impl Settings {
    /// `light_mode`: `auto` (once the governor found the device slow), `on` or `off`.
    pub fn light(&self) -> bool {
        light_decision(&self.light_mode, self.light_auto_found)
    }
}

fn light_decision(mode: &str, found_slow: bool) -> bool {
    mode == "on" || (mode == "auto" && found_slow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_mode_is_on_or_auto_once_found_slow() {
        assert!(light_decision("on", false));
        assert!(!light_decision("off", true));
        assert!(!light_decision("auto", false));
        assert!(light_decision("auto", true));
        let s = Settings::from_text("light_mode=on\nlight_auto_found=1\n");
        assert_eq!((s.light_mode.as_str(), s.light_auto_found), ("on", true));
        let back = Settings::from_text(&s.to_text());
        assert_eq!(
            (back.light_mode.as_str(), back.light_auto_found),
            ("on", true)
        );
    }
}
