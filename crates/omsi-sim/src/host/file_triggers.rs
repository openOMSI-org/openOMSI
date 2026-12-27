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
    /// The file of the last of them.
    pub last_announcement: String,
    /// One of them was a stop of the depot file: the bus names the stops by itself, on every
    /// trip (told by `timetable_run::spoken`).
    pub names_stops: bool,
    /// The triggers of the last [`REPEAT_GAP`], their files and when they fired last.
    recent: Vec<(String, String, f64)>,
}

impl FileTriggers {
    /// `name` fired with `file` at `now` (s of play).
    pub(crate) fn count(&mut self, name: &str, file: &str, now: f64) {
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
            if is_announcement(name, file) {
                self.announcements += 1;
                self.last_announcement = file.to_string();
            }
            self.recent.push((name.to_string(), file.to_string(), now));
        }
    }
}

/// Not among them: line and terminus for those waiting outside and the like (`92_Stadtgrenze_#ext`;
/// only `_#terminus` is a stop's), and the nameless `.wav` of a script without a stop yet.
fn is_announcement(name: &str, file: &str) -> bool {
    let (name, file) = (name.to_lowercase(), file.trim().to_lowercase());
    let recording = file.rsplit(['\\', '/']).next().unwrap_or_default();
    let recording = recording.strip_suffix(".wav").unwrap_or(recording);
    let of_a_stop = match recording.rsplit_once("_#") {
        Some((_, kind)) => kind == "terminus",
        None => !recording.is_empty(),
    };
    of_a_stop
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
        // (what an Agora plays before the first stop)
        let depot = "..\\..\\Announcements\\Spandau_old\\";
        t.count("ev_IBIS_Ansagen", &format!("{depot}.wav"), 0.0);
        let outside = format!("{depot}92_STADTGRENZE_#ext.wav");
        t.count("ev_IBIS_Ansagen", &outside, 0.0);
        assert_eq!(t.announcements, 0);
        t.count("ev_x", &format!("{depot}Hafen_#terminus.wav"), 0.5);
        assert_eq!(t.announcements, 1);
        t.count("ev_IBIS_Ansagen", "gong.wav", 1.0);
        t.count("ev_sae", "..\\..\\Announcements\\Spandau\\Markt.wav", 1.0);
        t.count("futar", "stops\\11.wav", 1.0);
        t.count("futar", "sound\\stops\\a\\11.wav", 1.0);
        assert_eq!(t.announcements, 4);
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
