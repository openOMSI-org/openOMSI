use omsi_launcher_lib::optimise::{Apply, Limit, Machine, Step, lighter_steps};

const WINDOW_S: f32 = 5.0;
const SLOW: f32 = 0.95;
const ROOM: f32 = 1.3;
const CAPPED: f32 = 0.97;
const RAISE_READINGS: u32 = 3;
const RAISE_READINGS_MOST: u32 = 24;

#[derive(Debug, PartialEq)]
enum Move {
    Lower,
    Raise,
    Hold,
}

/// What a reading asks for. A step down or up takes one reading to settle (its rebuilds
/// and uploads spoil the next one), a step up waits for room three readings in a row, and
/// one that the next reading takes back doubles that wait (up to two minutes).
struct Readings {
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
    fn next(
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

#[derive(Default)]
pub(crate) struct MinFps {
    secs: f32,
    frames: u32,
    readings: Readings,
    /// The steps taken down, applied over the saved settings for the drive.
    pub(crate) lowered: Vec<Step>,
}

fn ladder(machine: &Machine) -> Vec<Step> {
    let file = crate::game_lists::settings_file();
    lighter_steps(&file, Limit::Gpu, machine)
        .into_iter()
        .filter(|s| s.apply == Apply::Now && s.key != "shadows")
        .collect()
}

fn label(key: &str) -> &str {
    match key {
        "mirror_refresh" => "mirrors drawn less often",
        "light_shadows" => "fewer lights cast shadows",
        "cloud_shadows" => "cloud shadows off",
        "volumetric_fog" => "volumetric fog off",
        "light_glow" => "light glow off",
        "street_light" => "street light off",
        "ssao" => "ambient occlusion off",
        "cloud_quality" => "cloud quality low",
        "rain_quality" => "rain quality medium",
        "render_scale" => "smaller render scale",
        other => other,
    }
}

impl crate::App {
    pub(crate) fn min_fps_frame(&mut self, dt: f32) {
        let aim = self.settings.min_fps;
        let driving = !self.paused
            && self.player.is_some()
            && self.world.is_some()
            && self.menus.menu.is_none()
            && self.menus.game_menu.is_none()
            && self.menus.list_kind.is_none();
        let tuning = self.perf.optimiser.running();
        if aim == 0 || tuning || self.vr_active() || !driving {
            let m = &mut self.perf.min_fps;
            (m.secs, m.frames) = (0.0, 0);
            if (aim == 0 || tuning) && !m.lowered.is_empty() {
                *m = Default::default();
                crate::game_lists::apply_lowered(self);
                self.picture_to_settings(false);
            }
            return;
        }
        let m = &mut self.perf.min_fps;
        m.secs += dt;
        m.frames += 1;
        if m.secs < WINDOW_S {
            return;
        }
        let fps = m.frames as f32 / m.secs;
        (m.secs, m.frames) = (0.0, 0);
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let machine = match omsi_render::ceiling() {
            Some(c) => Machine {
                cores,
                msaa_counts: [1, 2, 4, 8]
                    .into_iter()
                    .filter(|&n| c.msaa_for(n) == n)
                    .fold(0, |m, n| m | n),
                ssao: c.ssao,
            },
            None => Machine {
                cores,
                ..Default::default()
            },
        };
        let steps = ladder(&machine);
        let limit = (1..1000)
            .contains(&self.settings.max_fps)
            .then_some(self.settings.max_fps as f32);
        let refresh = (self.settings.vsync || self.settings.max_fps == 0)
            .then(|| {
                self.window
                    .as_ref()
                    .and_then(|w| w.current_monitor())
                    .and_then(|mon| mon.refresh_rate_millihertz())
                    .map(|mhz| mhz as f32 / 1000.0)
            })
            .flatten();
        let cap = match (limit, refresh) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let m = &mut self.perf.min_fps;
        let level = m.lowered.len().min(steps.len());
        let go = m.readings.next(fps, aim as f32, cap, level, steps.len());
        let level = match go {
            Move::Lower => level + 1,
            Move::Raise => level - 1,
            Move::Hold => level,
        };
        log::info!(
            "minimum frame rate {aim}: {fps:.0} fps, {level} of {} steps taken",
            steps.len()
        );
        if go == Move::Hold {
            return;
        }
        m.lowered = steps[..level].to_vec();
        if go == Move::Lower {
            let step = &steps[level - 1];
            log::info!(
                "minimum frame rate: lowered {} = {} ({fps:.0} fps)",
                step.key,
                step.to
            );
            self.service_msg = Some((
                format!("Under {aim} fps: {} for this drive", label(step.key)),
                4.0,
            ));
        } else {
            log::info!(
                "minimum frame rate: {} back as saved ({fps:.0} fps)",
                steps[level].key
            );
        }
        crate::game_lists::apply_lowered(self);
        self.picture_to_settings(false);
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
