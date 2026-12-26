//! The count of the `(T.F.name)` triggers a vehicle fired, for the automatic announcements to
//! see that a key's press played a recording.

/// A trigger fired again with the same file within this time (s) repeats itself. Below the
/// second after which the automatic announcements press a key again: a recording played by
/// each of those presses is no repeat.
const REPEAT_GAP: f64 = 0.9;

#[derive(Default)]
pub struct FileTriggers {
    /// How many fired since the vehicle was made.
    pub fired: u64,
    /// The same without those that repeat themselves: some scripts fire the indicator's sound
    /// in every frame it is on, or a gearbox's in every frame in neutral (#4959).
    pub fresh: u64,
    /// The stop announcements among the fresh ones, by their trigger's or their folder's name:
    /// what tells the game that a bus announces by itself (`timetable_run::spoken`).
    pub announcements: u64,
    /// The triggers of the last [`REPEAT_GAP`], their files and when they fired last.
    recent: Vec<(String, String, f64)>,
}

impl FileTriggers {
    /// `name` fired with `file` at `now` (s of play).
    pub(super) fn count(&mut self, name: &str, file: &str, now: f64) {
        self.fired += 1;
        // (the clock goes back where a situation is loaded)
        self.recent
            .retain(|(_, _, at)| (now - at).abs() < REPEAT_GAP);
        let known = self
            .recent
            .iter_mut()
            .find(|(n, f, _)| n.eq_ignore_ascii_case(name) && f == file);
        if let Some((_, _, at)) = known {
            *at = now;
        } else {
            self.fresh += 1;
            self.announcements += is_announcement(name, file) as u64;
            self.recent.push((name.to_string(), file.to_string(), now));
        }
    }
}

fn is_announcement(name: &str, file: &str) -> bool {
    let (name, file) = (name.to_lowercase(), file.to_lowercase());
    !file.trim().is_empty()
        && (name.contains("ansage") || file.contains("announcement") || file.contains("\\stops\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stop_announcements_are_known_among_the_sounds() {
        let mut t = FileTriggers::default();
        t.count("ev_IBIS_Ansagen", " ", 0.0);
        t.count("Left_trigger", "0.wav", 0.0);
        assert_eq!(t.announcements, 0);
        t.count("ev_IBIS_Ansagen", "gong.wav", 1.0);
        t.count("ev_sae", "..\\..\\Announcements\\Spandau\\Markt.wav", 1.0);
        t.count("futar", "stops\\11.wav", 1.0);
        t.count("futar", "sound\\stops\\a\\11.wav", 1.0);
        assert_eq!(t.announcements, 3);
    }

    #[test]
    fn a_trigger_repeating_its_file_is_fresh_once() {
        let mut t = FileTriggers::default();
        for frame in 0..120 {
            t.count("Left_trigger", "0.wav", frame as f64 / 60.0);
        }
        assert_eq!((t.fired, t.fresh), (120, 1));
        // (a recording among them, and the same one a second later)
        t.count("ev_IBIS_Ansagen", "next.wav", 2.0);
        t.count("left_trigger", "0.wav", 2.0);
        assert_eq!(t.fresh, 2);
        t.count("ev_IBIS_Ansagen", "next.wav", 3.0);
        assert_eq!(t.fresh, 3);
    }
}
