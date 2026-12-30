use super::Settings;

impl Settings {
    /// The launcher wrote its default `sim_thread=0` for everybody before version 7, and
    /// `min_fps=0` before version 8, `audio_acoustics=0` and `audio_headphones=0` before
    /// version 9, and `discord_status=0` before version 10.
    pub(super) fn launcher_defaults_from_old_file(&mut self, version: u32) {
        self.sim_thread |= version < 7 && Self::default().sim_thread;
        if version < 8 && self.min_fps == 0 {
            self.min_fps = Self::default().min_fps;
        }
        self.audio_acoustics |= version < 9 && Self::default().audio_acoustics;
        if version < 9 && self.audio_headphones == "off" {
            self.audio_headphones = Self::default().audio_headphones;
        }
        self.discord_status |= version < 10;
    }

    /// Sounds placed around the head: as the player says, else on headphones.
    pub fn headphones(&self, on_headset: bool) -> bool {
        match self.audio_headphones.as_str() {
            "on" => true,
            "off" => false,
            _ => on_headset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn headphones_are_found_unless_the_player_said() {
        let auto = Settings::default().audio_headphones;
        for (old, now) in [
            ("", auto.as_str()),
            ("version=8\naudio_headphones=0\n", &auto),
            ("version=8\naudio_headphones=1\n", "on"),
            ("version=9\naudio_headphones=off\n", "off"),
        ] {
            assert_eq!(Settings::from_text(old).audio_headphones, now, "{old:?}");
            let launcher = omsi_launcher_lib::settings_from_text(Some(old));
            let saved = omsi_launcher_lib::settings_to_text(&launcher, Some(old));
            assert_eq!(Settings::from_text(&saved).audio_headphones, now, "{saved}");
        }
        let heard = |choice: &str| {
            let s = Settings {
                audio_headphones: choice.into(),
                ..Default::default()
            };
            [false, true].map(|headset| s.headphones(headset))
        };
        assert_eq!(heard("auto"), [false, true]);
        assert_eq!(heard("on"), [true; 2]);
        assert_eq!(heard("off"), [false; 2]);
    }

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

    #[test]
    fn the_discord_status_comes_on_once_and_stays_off_when_turned_off() {
        for (old, now) in [
            ("", true),
            ("version=9\ndiscord_status=0\n", true),
            ("version=10\ndiscord_status=0\n", false),
        ] {
            assert_eq!(Settings::from_text(old).discord_status, now, "{old:?}");
            let launcher = omsi_launcher_lib::settings_from_text(Some(old));
            let saved = omsi_launcher_lib::settings_to_text(&launcher, Some(old));
            assert_eq!(Settings::from_text(&saved).discord_status, now, "{saved}");
        }
    }
}
