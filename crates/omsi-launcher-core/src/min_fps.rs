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
}
