use super::Settings;

impl Settings {
    /// `light_mode`: `auto` (once the governor found the device slow), `on` or `off`.
    /// Phones only: a computer given a phone's settings file has no row to turn it off.
    pub fn light(&self) -> bool {
        crate::platform::MOBILE && light_decision(&self.light_mode, self.light_auto_found)
    }

    /// Auto and not yet found slow: the governor may still look.
    pub fn light_auto_open(&self) -> bool {
        self.light_mode == "auto" && !self.light_auto_found
    }
}

/// Sets the one line in settings.cfg: a full save from the launcher's defaults put a computer's settings on the phone.
pub fn save_found() {
    let path = omsi_launcher_lib::data_dir().join("settings.cfg");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return log::warn!("light mode not saved, {} unreadable: {e}", path.display()),
    };
    if let Err(e) = omsi_cfg::write_whole(&path, with_light_found(&text).as_bytes()) {
        log::warn!("light mode not saved to {}: {e}", path.display());
    }
}

/// The settings file with `light_auto_found=1`, every other line as it was.
pub fn with_light_found(text: &str) -> String {
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("light_auto_found="))
        .collect();
    lines.push("light_auto_found=1");
    lines.join("\n") + "\n"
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

    #[test]
    fn only_auto_looks_and_the_found_line_is_set_once() {
        let open = |t: &str| Settings::from_text(t).light_auto_open();
        assert!(open("light_mode=auto\n"));
        assert!(!open("light_mode=off\n"));
        assert!(!open("light_mode=on\n"));
        assert!(!open("light_mode=auto\nlight_auto_found=1\n"));
        let text = with_light_found("vsync=1\nlight_auto_found=0\nmsaa=2\n");
        assert_eq!(text, "vsync=1\nmsaa=2\nlight_auto_found=1\n");
        assert_eq!(with_light_found(&text), text);
        assert!(Settings::from_text(&text).light_auto_found);
    }
}
