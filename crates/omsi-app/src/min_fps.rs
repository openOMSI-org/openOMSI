use omsi_launcher_lib::min_fps::{Move, Readings, ladder};
use omsi_launcher_lib::optimise::{Machine, Step};

const WINDOW_S: f32 = 5.0;

#[derive(Default)]
pub(crate) struct MinFps {
    secs: f32,
    frames: u32,
    readings: Readings,
    /// The steps taken down, applied over the saved settings for the drive.
    pub(crate) lowered: Vec<Step>,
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
        if aim == 0
            || tuning
            || self.vr_active()
            || !driving
            || self.gfx.window_hidden
            || self.in_background()
        {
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
        let steps = ladder(&crate::game_lists::settings_file(), &machine);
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
    use crate::settings::Settings;

    #[test]
    fn a_computer_keeps_30_fps_until_the_player_says_otherwise() {
        let computer = !cfg!(any(target_os = "android", target_os = "ios"));
        let floor = if computer { 30 } else { 0 };
        assert_eq!(Settings::default().min_fps, floor);
        assert_eq!(Settings::phone().min_fps, 0);
        for (old, now) in [
            ("", floor),
            ("version=7\nmin_fps=0\n", floor),
            ("version=7\nmin_fps=45\n", 45),
            ("version=8\nmin_fps=0\n", 0),
        ] {
            assert_eq!(Settings::from_text(old).min_fps, now, "{old:?}");
            let launcher = omsi_launcher_lib::settings_from_text(Some(old));
            let saved = omsi_launcher_lib::settings_to_text(&launcher, Some(old));
            assert_eq!(Settings::from_text(&saved).min_fps, now, "{saved}");
        }
    }

    #[test]
    fn the_update_changes_no_other_choice() {
        let old = "version=7\ngraphics=enhanced\nmsaa=4\nrender_scale=1\nshadow_size=4096\nmirror_size=512\nwheel_range=540\nff_road_vib=0.4\nmin_fps=0\n";
        let before = Settings::from_text(&old.replace("version=7", "version=8"));
        let after = Settings::from_text(old);
        assert_eq!(
            after,
            Settings {
                min_fps: Settings::default().min_fps,
                ..before
            }
        );
    }

    #[test]
    fn the_minimum_frame_rate_is_read_within_its_bounds() {
        let read = |x: &str| Settings::from_text(&format!("version=8\nmin_fps={x}\n")).min_fps;
        assert_eq!((read("45"), read("9999"), read("-5")), (45, 240, 0));
        let on = Settings {
            min_fps: 60,
            ..Default::default()
        };
        assert_eq!(Settings::from_text(&on.to_text()), on);
    }
}
