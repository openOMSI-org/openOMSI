const SLOW: f32 = 0.95;
const ROOM: f32 = 1.3;
const CAPPED: f32 = 0.97;
const RAISE_READINGS: u32 = 3;
const RAISE_READINGS_MOST: u32 = 24;

#[derive(Debug, PartialEq)]
pub enum Move {
    Lower,
    Raise,
    Hold,
}

/// What a reading asks for. A step down or up takes one reading to settle (its rebuilds
/// and uploads spoil the next one), a step up waits for room three readings in a row, and
/// one that the next reading takes back doubles that wait (up to two minutes).
pub struct Readings {
    settle: bool,
    room: u32,
    needed: u32,
    went_up: bool,
}

impl Default for Readings {
    fn default() -> Self {
        Self {
            settle: false,
            room: 0,
            needed: RAISE_READINGS,
            went_up: false,
        }
    }
}

impl Readings {
    /// `cap`: the frame rate the screen or the frame limit holds the game to, if any.
    pub fn next(
        &mut self,
        fps: f32,
        aim: f32,
        cap: Option<f32>,
        lowered: usize,
        ladder: usize,
    ) -> Move {
        if std::mem::take(&mut self.settle) {
            return Move::Hold;
        }
        let aim = cap.map_or(aim, |c| aim.min(c * 0.98));
        if fps < aim * SLOW {
            self.room = 0;
            if std::mem::take(&mut self.went_up) {
                self.needed = (self.needed * 2).min(RAISE_READINGS_MOST);
            }
            self.settle = lowered < ladder;
            return if self.settle { Move::Lower } else { Move::Hold };
        }
        if std::mem::take(&mut self.went_up) {
            self.needed = RAISE_READINGS;
        }
        let room = cap.map_or(aim * ROOM, |c| (aim * ROOM).min(c * CAPPED));
        if lowered == 0 || fps < room {
            self.room = 0;
            return Move::Hold;
        }
        self.room += 1;
        if self.room < self.needed {
            return Move::Hold;
        }
        self.room = 0;
        self.went_up = true;
        self.settle = true;
        Move::Raise
    }
}

/// The steps the drive may take down, in order: the optimiser's graphics ones that apply at
/// once. The render scale is left to the automatic governor when it is on automatic.
pub fn ladder(
    file: &serde_json::Value,
    machine: &crate::optimise::Machine,
) -> Vec<crate::optimise::Step> {
    use crate::optimise::{Apply, Limit, lighter_steps};
    let auto = crate::optimise::saved_scale(file) <= 0.0;
    lighter_steps(file, Limit::Gpu, machine)
        .into_iter()
        .filter(|s| {
            s.apply == Apply::Now && s.key != "shadows" && !(auto && s.key == "render_scale")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_reading_lowers_one_step_and_the_next_settles() {
        let mut r = Readings::default();
        assert_eq!(r.next(40.0, 60.0, None, 0, 5), Move::Lower);
        assert_eq!(r.next(40.0, 60.0, None, 1, 5), Move::Hold);
        assert_eq!(r.next(40.0, 60.0, None, 1, 5), Move::Lower);
    }

    #[test]
    fn nothing_is_lowered_past_the_last_step_or_when_the_aim_is_met() {
        let mut r = Readings::default();
        assert_eq!(r.next(40.0, 60.0, None, 5, 5), Move::Hold);
        assert_eq!(r.next(58.0, 60.0, None, 0, 5), Move::Hold);
    }

    #[test]
    fn a_step_is_raised_only_after_room_three_readings_running() {
        let mut r = Readings::default();
        assert_eq!(r.next(85.0, 60.0, None, 2, 5), Move::Hold);
        assert_eq!(r.next(85.0, 60.0, None, 2, 5), Move::Hold);
        assert_eq!(
            r.next(70.0, 60.0, None, 2, 5),
            Move::Hold,
            "no room: the count starts again"
        );
        for _ in 0..2 {
            assert_eq!(r.next(85.0, 60.0, None, 2, 5), Move::Hold);
        }
        assert_eq!(r.next(85.0, 60.0, None, 2, 5), Move::Raise);
    }

    #[test]
    fn a_raise_the_next_reading_takes_back_waits_twice_as_long() {
        let mut r = Readings::default();
        for _ in 0..3 {
            r.next(85.0, 60.0, None, 2, 5);
        }
        assert_eq!(r.next(85.0, 60.0, None, 1, 5), Move::Hold);
        assert_eq!(r.next(50.0, 60.0, None, 1, 5), Move::Lower);
        r.next(85.0, 60.0, None, 2, 5);
        for _ in 0..5 {
            assert_eq!(r.next(85.0, 60.0, None, 1, 5), Move::Hold);
        }
        assert_eq!(r.next(85.0, 60.0, None, 1, 5), Move::Raise);
    }

    #[test]
    fn a_screen_that_holds_the_rate_down_is_room_enough() {
        let mut r = Readings::default();
        for _ in 0..2 {
            assert_eq!(r.next(60.0, 60.0, Some(60.0), 2, 5), Move::Hold);
        }
        assert_eq!(r.next(60.0, 60.0, Some(60.0), 2, 5), Move::Raise);
        let mut r = Readings::default();
        assert_eq!(
            r.next(28.0, 60.0, Some(30.0), 0, 5),
            Move::Hold,
            "an aim above the cap is not asked for"
        );
    }

    #[test]
    fn the_automatic_render_scale_is_not_a_step_but_a_fixed_one_is() {
        let m = crate::optimise::Machine::default();
        let mut file = crate::settings_from_text(Some("graphics=enhanced\n"));
        file["render_scale"] = serde_json::json!("auto");
        assert!(ladder(&file, &m).iter().all(|s| s.key != "render_scale"));
        file["render_scale"] = serde_json::json!(1.0);
        assert!(ladder(&file, &m).iter().any(|s| s.key == "render_scale"));
        let loaded = crate::settings_from_text(Some("graphics=enhanced\nrender_scale=1\n"));
        assert!(ladder(&loaded, &m).iter().any(|s| s.key == "render_scale"));
    }

    #[test]
    fn a_picture_drawn_larger_than_the_window_is_the_first_to_go() {
        let m = crate::optimise::Machine::default();
        for text in ["1.5", "2", "200%"] {
            let mut file = crate::settings_from_text(Some("graphics=enhanced\n"));
            file["render_scale"] = serde_json::json!(text);
            let first = &ladder(&file, &m)[0];
            assert_eq!(
                (first.key, &first.to),
                ("render_scale", &serde_json::json!("1"))
            );
        }
    }

    #[test]
    fn a_saved_percentage_never_gets_a_step_that_raises_the_resolution() {
        let m = crate::optimise::Machine::default();
        for text in ["50", "50%", "75", "0.5"] {
            let mut file = crate::settings_from_text(Some("graphics=enhanced\n"));
            file["render_scale"] = serde_json::json!(text);
            let now = crate::optimise::saved_scale(&file);
            assert!(now <= 1.0, "{text}");
            for s in ladder(&file, &m).iter().filter(|s| s.key == "render_scale") {
                let to: f64 = s.to.as_str().unwrap().parse().unwrap();
                assert!(to <= now, "{text}: step {to} above {now}");
            }
        }
        let loaded = crate::settings_from_text(Some("graphics=enhanced\nrender_scale=50\n"));
        assert!(ladder(&loaded, &m).iter().all(|s| s.key != "render_scale"));
    }
}
