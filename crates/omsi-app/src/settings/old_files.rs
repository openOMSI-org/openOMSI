use super::Settings;

impl Settings {
    /// The launcher wrote its default `sim_thread=0` for everybody before version 7, and
    /// `min_fps=0` before version 8 and `audio_acoustics=0` before version 9.
    pub(super) fn launcher_defaults_from_old_file(&mut self, version: u32) {
        self.sim_thread |= version < 7 && Self::default().sim_thread;
        if version < 8 && self.min_fps == 0 {
            self.min_fps = Self::default().min_fps;
        }
        self.audio_acoustics |= version < 9 && Self::default().audio_acoustics;
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn buildings_and_echoes_come_on_once_and_stay_off_when_turned_off() {
        let on = !cfg!(any(target_os = "android", target_os = "ios"));
        for (old, now) in [
            ("", on),
            ("version=8\naudio_acoustics=0\n", on),
            ("version=9\naudio_acoustics=0\n", false),
        ] {
            assert_eq!(Settings::from_text(old).audio_acoustics, now, "{old:?}");
            let launcher = omsi_launcher_lib::settings_from_text(Some(old));
            let saved = omsi_launcher_lib::settings_to_text(&launcher, Some(old));
            assert_eq!(Settings::from_text(&saved).audio_acoustics, now, "{saved}");
        }
    }
}
