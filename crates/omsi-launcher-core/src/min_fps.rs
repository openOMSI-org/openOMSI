use crate::optimise::{Apply, Limit, Machine, Situation, Step, WORTH, lighter_steps};

const SLOW: f32 = 0.95;
const ROOM: f32 = 1.3;
const CAPPED: f32 = 0.97;
const RAISE_READINGS: u32 = 3;
const RAISE_READINGS_MOST: u32 = 120;
/// Two readings further apart than this are a scene still loading, or a street that changes.
const STEADY: f32 = 0.85;
const UNSTEADY_MOST: u32 = 6;

/// Steps lowered together before they must have brought `WORTH`: one alone can be too small
/// to tell from the traffic.
const TRIED_TOGETHER: usize = 3;
/// Readings a drive starts with that say nothing: the scene is still loading.
const START_READINGS: u32 = 2;

#[derive(Debug, PartialEq)]
pub enum Move {
    Lower,
    Raise,
    /// The steps under trial brought nothing: they go back, and the next reading checks it.
    PutBack,
    Hold,
}

struct Trial {
    from: usize,
    before: f32,
    put_back: Option<(Vec<Step>, f32)>,
    /// Taken again after a check: the last word.
    again: bool,
}

/// What the readings of a drive ask for. A change takes one reading to settle (its uploads
/// spoil it); a slow frame rate and a trial are judged on the mean of two. Steps are kept only
/// when they made the game faster (a street that gets busier meanwhile is told apart by putting
/// them back and taking them again), and those that did not are left alone until the weather or
/// the light changes. A step up waits for room three readings in a row, counting what the step
/// had brought, and one that is taken back doubles that wait (up to ten minutes).
pub struct Readings {
    settle: u32,
    first: Option<f32>,
    trial: Option<Trial>,
    useless: Vec<Step>,
    /// How many times faster the steps kept made the game, in this weather and light.
    gains: Vec<(Step, f32)>,
    unsteady: u32,
    raised: Option<Step>,
    at: Situation,
    helped: bool,
    room: u32,
    needed: u32,
}

impl Default for Readings {
    fn default() -> Self {
        Self {
            settle: START_READINGS,
            first: None,
            trial: None,
            useless: Vec::new(),
            gains: Vec::new(),
            unsteady: 0,
            raised: None,
            at: Situation::default(),
            helped: false,
            room: 0,
            needed: RAISE_READINGS,
        }
    }
}

impl Readings {
    /// Whether a step has made this drive faster.
    pub fn helped(&self) -> bool {
        self.helped
    }

    pub fn set_situation(&mut self, at: Situation) {
        if (at.weather, at.night) != (self.at.weather, self.at.night) {
            self.useless.clear();
            self.gains.clear();
            self.room = 0;
            self.needed = RAISE_READINGS;
        }
        self.at = at;
    }

    /// `cap`: the frame rate the screen or the frame limit holds the game to, if any.
    /// `ladder`: the steps that can help now, in order; `lowered`: those taken.
    pub fn next(
        &mut self,
        fps: f32,
        aim: f32,
        cap: Option<f32>,
        lowered: &mut Vec<Step>,
        ladder: &[Step],
    ) -> Move {
        if self.settle > 0 {
            self.settle -= 1;
            return Move::Hold;
        }
        let aim = cap.map_or(aim, |c| aim.min(c * 0.98));
        let slow = aim * SLOW;
        if let Some(step) = self.raised.take() {
            if fps < slow {
                self.needed = (self.needed * 2).min(RAISE_READINGS_MOST);
                lowered.push(step);
                self.settle = 1;
                return Move::Lower;
            }
            self.needed = RAISE_READINGS;
        }
        let fps = match self.first.take() {
            Some(first)
                if self.trial.is_none()
                    && first.min(fps) < first.max(fps) * STEADY
                    && self.unsteady < UNSTEADY_MOST =>
            {
                self.unsteady += 1;
                self.first = Some(fps).filter(|f| *f < slow);
                return Move::Hold;
            }
            Some(first) => (first + fps) / 2.0,
            None if self.trial.is_some() || fps < slow => {
                self.first = Some(fps);
                self.room = 0;
                return Move::Hold;
            }
            None => fps,
        };
        self.unsteady = 0;
        if let Some(trial) = self.trial.take() {
            match trial.put_back {
                Some((steps, with)) if with >= (trial.before + fps) / 2.0 * WORTH => {
                    self.trial = Some(Trial {
                        from: lowered.len(),
                        before: fps,
                        put_back: None,
                        again: true,
                    });
                    lowered.extend(steps);
                    self.settle = 1;
                    return Move::Lower;
                }
                Some((steps, _)) => self.useless.extend(steps),
                None if fps >= trial.before * WORTH => {
                    self.helped = true;
                    for step in &lowered[trial.from..] {
                        self.gains.retain(|(s, _)| s != step);
                        self.gains.push((step.clone(), fps / trial.before));
                    }
                }
                None if trial.again => {
                    self.useless.extend(lowered.split_off(trial.from));
                    self.settle = 1;
                    return Move::PutBack;
                }
                None => {
                    let more = lowered.len() < trial.from + TRIED_TOGETHER;
                    let next = self
                        .step_left(lowered, ladder)
                        .filter(|_| more && fps < slow);
                    self.settle = 1;
                    let (put_back, go) = match next {
                        Some(step) => {
                            lowered.push(step);
                            (None, Move::Lower)
                        }
                        None => (Some((lowered.split_off(trial.from), fps)), Move::PutBack),
                    };
                    self.trial = Some(Trial { put_back, ..trial });
                    return go;
                }
            }
        }
        if fps < slow {
            let Some(step) = self.step_left(lowered, ladder) else {
                return Move::Hold;
            };
            self.trial = Some(Trial {
                from: lowered.len(),
                before: fps,
                put_back: None,
                again: false,
            });
            lowered.push(step);
            self.settle = 1;
            return Move::Lower;
        }
        let room = cap.map_or(aim * ROOM, |c| (aim * ROOM).min(c * CAPPED));
        let Some(last) = lowered.last().filter(|_| fps >= room) else {
            self.room = 0;
            return Move::Hold;
        };
        let gain = self.gains.iter().find(|(s, _)| s == last);
        let needed = if fps / gain.map_or(1.0, |g| g.1) >= aim {
            self.needed
        } else if cap.is_some_and(|c| fps >= c * CAPPED) {
            // (the cap hides how much room there is)
            self.needed.max(RAISE_READINGS_MOST / 5)
        } else {
            self.room = 0;
            return Move::Hold;
        };
        self.room += 1;
        if self.room < needed {
            return Move::Hold;
        }
        self.room = 0;
        self.needed = needed;
        self.settle = 1;
        self.raised = lowered.pop();
        Move::Raise
    }

    /// The next step not taken yet, nor one that goes further on a setting that brought nothing.
    fn step_left(&self, lowered: &[Step], ladder: &[Step]) -> Option<Step> {
        (0..ladder.len())
            .find(|&i| {
                !lowered.contains(&ladder[i])
                    && !ladder[..=i]
                        .iter()
                        .any(|s| s.key == ladder[i].key && self.useless.contains(s))
            })
            .map(|i| ladder[i].clone())
    }
}

/// The steps the drive may take down, in order: the optimiser's graphics ones that apply at
/// once. The render scale is left to the automatic governor when it is on automatic. A game
/// held back by the processor only gets the mirrors, whose pictures cost it time too.
pub fn ladder(file: &serde_json::Value, machine: &Machine, card_is_the_limit: bool) -> Vec<Step> {
    let auto = crate::optimise::saved_scale(file) <= 0.0;
    lighter_steps(file, Limit::Gpu, machine)
        .into_iter()
        .filter(|s| {
            s.apply == Apply::Now && s.key != "shadows" && !(auto && s.key == "render_scale")
        })
        .filter(|s| card_is_the_limit || s.key == "mirror_refresh")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optimise::history::Weather;

    fn started() -> Readings {
        Readings {
            settle: 0,
            ..Default::default()
        }
    }

    fn steps() -> Vec<Step> {
        let mut file = crate::settings_from_text(Some("graphics=enhanced\nrender_scale=1\n"));
        file["volumetric_fog"] = serde_json::json!(true);
        ladder(&file, &Machine::default(), true)
    }

    /// A drive of `n` readings at the frame rate `fps` gives for the steps taken.
    fn drive(
        r: &mut Readings,
        lowered: &mut Vec<Step>,
        ladder: &[Step],
        n: usize,
        fps: impl Fn(usize, &[Step]) -> f32,
    ) -> Vec<Move> {
        (0..n)
            .map(|i| r.next(fps(i, lowered), 30.0, None, lowered, ladder))
            .filter(|m| *m != Move::Hold)
            .collect()
    }

    #[test]
    fn a_step_that_helps_is_kept_and_the_next_one_follows() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        let moves = drive(&mut r, &mut lowered, &all, 40, |_, l| {
            20.0 + 4.0 * l.len() as f32
        });
        assert_eq!(moves, [Move::Lower, Move::Lower, Move::Lower]);
        assert_eq!(lowered, all[..3]);
        assert!(r.helped());
    }

    #[test]
    fn small_gains_count_together() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        drive(&mut r, &mut lowered, &all, 200, |_, l| {
            15.0 * 1.03f32.powi(l.len() as i32)
        });
        assert!(lowered.len() >= 3, "{lowered:?}");
        assert!(r.helped());
    }

    #[test]
    fn a_picture_that_costs_nothing_ends_as_saved_and_stays_so() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        drive(&mut r, &mut lowered, &all, 200, |_, _| 20.0);
        assert!(lowered.is_empty(), "{lowered:?}");
        assert!(!r.helped());
        let later = drive(&mut r, &mut lowered, &all, 500, |_, _| 20.0);
        assert_eq!(later, [], "no going back and forth");
    }

    #[test]
    fn steps_that_brought_nothing_are_tried_again_once_night_falls() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        drive(&mut r, &mut lowered, &all, 200, |_, _| 20.0);
        r.set_situation(Situation {
            cab: true,
            ..Default::default()
        });
        assert_eq!(drive(&mut r, &mut lowered, &all, 10, |_, _| 20.0), []);
        r.set_situation(Situation {
            night: true,
            ..Default::default()
        });
        assert_ne!(drive(&mut r, &mut lowered, &all, 10, |_, _| 20.0), []);
    }

    #[test]
    fn a_busier_street_does_not_hide_what_the_steps_brought() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        let all = &all[..3];
        let moves = drive(&mut r, &mut lowered, all, 60, |i, l| {
            let street = if i < 3 { 24.0 } else { 16.0 };
            street * 1.12f32.powi(l.len() as i32)
        });
        assert_eq!(lowered, all, "{moves:?}");
        assert_eq!(moves.iter().filter(|m| **m == Move::PutBack).count(), 1);
    }

    #[test]
    fn a_street_that_gets_busier_during_the_check_does_not_make_a_step_useful() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        let moves = drive(&mut r, &mut lowered, &all[..3], 60, |i, _| {
            if i < 12 { 24.0 } else { 18.0 }
        });
        assert_eq!(moves.iter().filter(|m| **m == Move::PutBack).count(), 2);
        assert!(lowered.is_empty() && !r.helped(), "{lowered:?}");
    }

    #[test]
    fn the_loading_at_the_start_is_no_gain() {
        let (mut r, mut lowered, all) = (Readings::default(), Vec::new(), steps());
        drive(&mut r, &mut lowered, &all, 60, |i, _| {
            [15.0, 18.0, 20.0][i.min(2)]
        });
        assert!(lowered.is_empty() && !r.helped(), "{lowered:?}");
    }

    #[test]
    fn a_step_the_game_cannot_do_without_is_not_taken_back() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        let moves = drive(&mut r, &mut lowered, &all, 200, |_, l| {
            if l.is_empty() { 21.0 } else { 48.0 }
        });
        assert_eq!(moves, [Move::Lower]);
        let moves = drive(&mut r, &mut lowered, &all, 10, |_, l| {
            if l.is_empty() { 40.0 } else { 90.0 }
        });
        assert_eq!(moves, [Move::Raise], "an easier street gives it back");
    }

    #[test]
    fn what_a_step_brought_on_a_rainy_night_is_forgotten_on_a_dry_morning() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        r.set_situation(Situation {
            weather: Weather::Rain,
            night: true,
            ..Default::default()
        });
        let rainy_night = |_: usize, l: &[Step]| if l.is_empty() { 21.0 } else { 48.0 };
        let moves = drive(&mut r, &mut lowered, &all, 200, rainy_night);
        assert_eq!(moves, [Move::Lower]);
        r.set_situation(Situation::default());
        let moves = drive(&mut r, &mut lowered, &all, 200, |_, _| 60.0);
        assert_eq!(moves, [Move::Raise]);
        assert!(lowered.is_empty(), "{lowered:?}");
    }

    #[test]
    fn a_slow_loading_is_no_gain() {
        let (mut r, mut lowered, all) = (Readings::default(), Vec::new(), steps());
        let loading = [21.0, 15.0, 18.0, 37.0, 45.0];
        let fps = |i: usize| loading.get(i).copied().unwrap_or(46.0);
        let moves: Vec<_> = (0..80)
            .map(|i| r.next(fps(i), 60.0, None, &mut lowered, &all))
            .collect();
        assert!(lowered.is_empty() && !r.helped(), "{moves:?}");
    }

    #[test]
    fn a_frame_rate_that_never_settles_is_still_helped() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        let moves = drive(&mut r, &mut lowered, &all, 10, |i, _| {
            if i % 2 == 0 { 12.0 } else { 20.0 }
        });
        assert_eq!(moves, [Move::Lower]);
    }

    #[test]
    fn one_slow_reading_lowers_nothing() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        let moves = drive(&mut r, &mut lowered, &all, 40, |i, _| {
            if i % 4 == 0 { 20.0 } else { 45.0 }
        });
        assert_eq!(moves, []);
    }

    #[test]
    fn nothing_is_lowered_when_the_aim_is_met_or_no_step_is_left() {
        let (mut r, mut lowered, all) = (started(), Vec::new(), steps());
        assert_eq!(drive(&mut r, &mut lowered, &all, 40, |_, _| 29.5), []);
        assert_eq!(drive(&mut r, &mut lowered, &[], 40, |_, _| 10.0), []);
    }

    #[test]
    fn a_step_is_raised_only_after_room_three_readings_running() {
        let (mut r, all) = (started(), steps());
        let mut lowered = all[..2].to_vec();
        let mut next = |fps| r.next(fps, 60.0, None, &mut lowered, &all);
        assert_eq!(next(85.0), Move::Hold);
        assert_eq!(next(85.0), Move::Hold);
        assert_eq!(next(70.0), Move::Hold, "no room: the count starts again");
        for _ in 0..2 {
            assert_eq!(next(85.0), Move::Hold);
        }
        assert_eq!(next(85.0), Move::Raise);
        assert_eq!(lowered, all[..1]);
    }

    #[test]
    fn a_raise_that_is_taken_back_waits_twice_as_long() {
        let (mut r, all) = (started(), steps());
        let mut lowered = all[..1].to_vec();
        let moves: Vec<_> = (0..60)
            .map(|_| {
                let fps = if lowered.is_empty() { 50.0 } else { 85.0 };
                r.next(fps, 60.0, None, &mut lowered, &all)
            })
            .collect();
        let raised: Vec<_> = (0..60).filter(|&i| moves[i] == Move::Raise).collect();
        assert!(raised.len() >= 3, "{raised:?}");
        assert!(raised[2] - raised[1] > raised[1] - raised[0], "{raised:?}");
    }

    #[test]
    fn a_screen_that_holds_the_rate_down_is_room_enough() {
        let (mut r, all) = (started(), steps());
        let mut lowered = all[..2].to_vec();
        let mut next = |fps, cap| r.next(fps, 60.0, Some(cap), &mut lowered, &all);
        for _ in 0..2 {
            assert_eq!(next(60.0, 60.0), Move::Hold);
        }
        assert_eq!(next(60.0, 60.0), Move::Raise);
        let (mut r, mut lowered) = (started(), Vec::new());
        for _ in 0..10 {
            assert_eq!(
                r.next(28.0, 60.0, Some(30.0), &mut lowered, &all),
                Move::Hold,
                "an aim above the cap is not asked for"
            );
        }
    }

    #[test]
    fn a_game_the_processor_holds_back_keeps_its_picture() {
        let file = crate::settings_from_text(Some(
            "graphics=enhanced\nrender_scale=1.5\nmirror_refresh=full\nlight_shadows=all\n",
        ));
        let keys: Vec<_> = ladder(&file, &Machine::default(), false)
            .iter()
            .map(|s| s.key)
            .collect();
        assert_eq!(keys, ["mirror_refresh"]);
    }

    #[test]
    fn the_automatic_render_scale_is_not_a_step_but_a_fixed_one_is() {
        let m = Machine::default();
        let mut file = crate::settings_from_text(Some("graphics=enhanced\n"));
        file["render_scale"] = serde_json::json!("auto");
        assert!(
            ladder(&file, &m, true)
                .iter()
                .all(|s| s.key != "render_scale")
        );
        file["render_scale"] = serde_json::json!(1.0);
        assert!(
            ladder(&file, &m, true)
                .iter()
                .any(|s| s.key == "render_scale")
        );
        let loaded = crate::settings_from_text(Some("graphics=enhanced\nrender_scale=1\n"));
        assert!(
            ladder(&loaded, &m, true)
                .iter()
                .any(|s| s.key == "render_scale")
        );
    }

    #[test]
    fn a_picture_drawn_larger_than_the_window_is_the_first_to_go() {
        let m = Machine::default();
        for text in ["1.5", "2", "200%"] {
            let mut file = crate::settings_from_text(Some("graphics=enhanced\n"));
            file["render_scale"] = serde_json::json!(text);
            let first = &ladder(&file, &m, true)[0];
            assert_eq!(
                (first.key, &first.to),
                ("render_scale", &serde_json::json!("1"))
            );
        }
    }

    #[test]
    fn a_saved_percentage_never_gets_a_step_that_raises_the_resolution() {
        let m = Machine::default();
        for text in ["50", "50%", "75", "0.5"] {
            let mut file = crate::settings_from_text(Some("graphics=enhanced\n"));
            file["render_scale"] = serde_json::json!(text);
            let now = crate::optimise::saved_scale(&file);
            assert!(now <= 1.0, "{text}");
            for s in ladder(&file, &m, true)
                .iter()
                .filter(|s| s.key == "render_scale")
            {
                let to: f64 = s.to.as_str().unwrap().parse().unwrap();
                assert!(to <= now, "{text}: step {to} above {now}");
            }
        }
        let loaded = crate::settings_from_text(Some("graphics=enhanced\nrender_scale=50\n"));
        assert!(
            ladder(&loaded, &m, true)
                .iter()
                .all(|s| s.key != "render_scale")
        );
    }
}
