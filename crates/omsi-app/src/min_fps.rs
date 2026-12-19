use omsi_launcher_lib::min_fps::{Move, Readings};
use omsi_launcher_lib::optimise::{Apply, Limit, Machine, Step, lighter_steps};

const WINDOW_S: f32 = 5.0;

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
    #[test]
    fn the_minimum_frame_rate_is_off_until_chosen_and_reaches_the_game_from_the_launcher() {
        assert_eq!(crate::settings::Settings::default().min_fps, 0);
        assert_eq!(crate::settings::Settings::from_text("").min_fps, 0);
        assert_eq!(
            crate::settings::Settings::from_text("min_fps=45\n").min_fps,
            45
        );
        assert_eq!(
            crate::settings::Settings::from_text("min_fps=9999\n").min_fps,
            240
        );
        assert_eq!(
            crate::settings::Settings::from_text("min_fps=-5\n").min_fps,
            0
        );
        let on = crate::settings::Settings {
            min_fps: 60,
            ..Default::default()
        };
        assert_eq!(crate::settings::Settings::from_text(&on.to_text()), on);
        let launcher = omsi_launcher_lib::settings_from_text(Some("min_fps=50\n"));
        let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
        assert_eq!(
            crate::settings::Settings::from_text(&saved).min_fps,
            50,
            "{saved}"
        );
    }
}
