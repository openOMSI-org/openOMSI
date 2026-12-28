//! Where an announcement of the game itself (#4793) is heard: the vehicle's own announcement
//! sound, or a loudspeaker of the game's in the middle of the vehicle without one.

use super::*;

/// The `(T.F.)` trigger the game announces with (`ScriptHost::announce` in omsi-sim).
const GAME: &str = "openomsi_announcement";
/// What the stock buses' announcement sound listens to.
const STOCK: &str = "ev_IBIS_Ansagen";

impl SoundSet {
    /// The trigger to play `trigger`'s file on.
    pub(super) fn announcer<'a>(&mut self, trigger: &'a str) -> &'a str {
        if trigger != GAME {
            return trigger;
        }
        let heard = |s: &RuntimeSound, by: &str| {
            let mut triggers = s.def.triggers.iter();
            triggers.any(|t| t.trim().eq_ignore_ascii_case(by))
        };
        if self.sounds.iter().any(|s| heard(s, STOCK)) {
            return STOCK;
        }
        if !self.sounds.iter().any(|s| heard(s, GAME)) {
            let speaker = SoundEntry {
                file: "1".into(),
                volume: 1.0,
                pos: Some([0.0, 0.0, 2.0]),
                range: 5.0,
                triggers: vec![GAME.into()],
                ..Default::default()
            };
            self.sounds.push(RuntimeSound::new(speaker, None));
            // (the table of variables is made anew, with the new sound in it)
            self.vars = None;
        }
        GAME
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(triggers: &[&str]) -> SoundSet {
        let cfg = SoundCfg {
            sounds: vec![SoundEntry {
                file: "1".into(),
                triggers: triggers.iter().map(|t| t.to_string()).collect(),
                ..Default::default()
            }],
            ..Default::default()
        };
        SoundSet::new(&AudioEngine::silent(), &cfg, Path::new("."))
    }

    #[test]
    fn the_bus_s_own_loudspeaker_is_used_where_there_is_one() {
        let mut own = set(&["ev_ibis_ansagen"]);
        assert_eq!(own.announcer(GAME), STOCK);
        assert_eq!(own.sounds.len(), 1);
        let mut none = set(&["horn"]);
        assert_eq!(none.announcer("ev_other"), "ev_other");
        assert_eq!(none.sounds.len(), 1, "only for the game's announcements");
        assert_eq!(none.announcer(GAME), GAME);
        assert_eq!(none.announcer(GAME), GAME);
        assert_eq!(none.sounds.len(), 2, "added once");
        assert!(none.sounds[1].announce, "on the announcement slider");
    }
}
