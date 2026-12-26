use omsi_launcher_lib::min_fps::{Move, Readings, ladder};
use omsi_launcher_lib::optimise::{Apply, GPU_SHARE, Machine, Step};
use omsi_render::TemporalQuality;

const WINDOW_S: f32 = 5.0;
/// A longer frame is a wait for the disk or another program, not a frame rate.
const HITCH_S: f32 = 1.0;

#[derive(Default)]
pub(crate) struct MinFps {
    secs: f32,
    frames: u32,
    waited: f32,
    told: bool,
    readings: Readings,
    /// The steps taken down, applied over the saved settings for the drive.
    pub(crate) lowered: Vec<Step>,
}

/// Build from the saved preset on every reading. Readings tracks already tried steps
/// and restores them in reverse order. Native AA and Ultra performance stay opt-in.
fn fsr_steps(saved: &serde_json::Value, gpu_bound: bool, active: bool) -> Vec<Step> {
    use TemporalQuality::{Balanced, Performance, Quality};
    if !gpu_bound || !active || !matches!(saved["upscaler"].as_str(), Some("fsr3" | "fsr4")) {
        return Vec::new();
    }
    let quality = TemporalQuality::parse(saved["upscale_quality"].as_str().unwrap_or_default());
    let lower: &[TemporalQuality] = match quality {
        Quality => &[Balanced, Performance],
        Balanced => &[Performance],
        _ => &[],
    };
    lower
        .iter()
        .map(|q| Step {
            key: "upscale_quality",
            to: q.as_str().into(),
            apply: Apply::Now,
        })
        .collect()
}

impl crate::App {
    pub(crate) fn min_fps_frame(&mut self, dt: f32, waited: f32) {
        // (`auto_lighten` off promises the graphics as set, however low the frame rate)
        let aim = if self.settings.auto_lighten {
            self.settings.min_fps
        } else {
            0
        };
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
            (m.secs, m.frames, m.waited) = (0.0, 0, 0.0);
            if (aim == 0 || tuning) && !m.lowered.is_empty() {
                *m = Default::default();
                crate::game_lists::apply_lowered(self);
                self.picture_to_settings(false);
            }
            return;
        }
        if dt > HITCH_S {
            return;
        }
        let m = &mut self.perf.min_fps;
        m.secs += dt;
        m.frames += 1;
        m.waited += waited;
        if m.secs < WINDOW_S {
            return;
        }
        let fps = m.frames as f32 / m.secs;
        let share = m.waited / m.secs;
        (m.secs, m.frames, m.waited) = (0.0, 0, 0.0);
        // (a phone's wait for its card hides in the driver's calls, see `render_scale_step`)
        let card_is_the_limit = crate::platform::MOBILE || share >= GPU_SHARE;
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
        let saved = crate::game_lists::settings_file();
        let adjustable = !omsi_cfg::flags::OMSI_FIXED_SCALE.is_set()
            && !self.settings.triple.enabled
            && self.renderer.as_ref().is_some_and(|r| r.can_adjust_fsr());
        let mut steps = fsr_steps(&saved, card_is_the_limit, adjustable);
        steps.extend(ladder(&saved, &machine, card_is_the_limit));
        let limit = (1..1000)
            .contains(&self.settings.max_fps)
            .then_some(self.settings.max_fps as f32);
        // (macOS holds a window to the screen with V-sync off too)
        let refresh =
            (self.settings.vsync || self.settings.max_fps == 0 || cfg!(target_os = "macos"))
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
        let at = self.situation_now();
        let m = &mut self.perf.min_fps;
        m.readings.set_situation(at);
        let go = m
            .readings
            .next(fps, aim as f32, cap, &mut m.lowered, &steps);
        let taken: Vec<String> = m
            .lowered
            .iter()
            .map(|s| format!("{}={}", s.key, s.to))
            .collect();
        log::info!(
            "minimum frame rate {aim}: {fps:.0} fps, {:.0} % of the time waiting for the graphics card, {go:?}, lowered: [{}]",
            share * 100.0,
            taken.join(", ")
        );
        if m.readings.helped() && !std::mem::replace(&mut m.told, true) {
            self.service_msg = Some((
                format!(
                    "Under {aim} fps: lighter graphics for this drive, your settings stay saved"
                ),
                5.0,
            ));
        }
        if go == Move::Hold {
            return;
        }
        crate::game_lists::apply_lowered(self);
        self.picture_to_settings(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn only_gpu_bound_fsr_gets_smaller_and_stops_at_performance() {
        for word in ["fsr3", "fsr4"] {
            let mut file = serde_json::json!({"upscaler": word, "upscale_quality": "quality"});
            assert!(fsr_steps(&file, false, true).is_empty());
            assert!(fsr_steps(&file, true, false).is_empty());
            let steps = fsr_steps(&file, true, true);
            assert_eq!(steps.len(), 2);
            assert_eq!(steps[0].to, "balanced");
            assert_eq!(steps[1].to, "performance");
            file["upscale_quality"] = "balanced".into();
            assert_eq!(fsr_steps(&file, true, true), steps[1..]);
            for fixed in ["native", "performance", "ultra_performance"] {
                file["upscale_quality"] = fixed.into();
                assert!(fsr_steps(&file, true, true).is_empty());
            }
        }
        for word in ["default", "dlss", "metalfx", "fsr1"] {
            let file = serde_json::json!({"upscaler": word, "upscale_quality": "quality"});
            assert!(fsr_steps(&file, true, true).is_empty());
        }
    }

    #[test]
    fn fsr_recovers_quality_and_discards_an_unhelpful_trial() {
        let saved = serde_json::json!({"upscaler": "fsr4", "upscale_quality": "quality"});
        let steps = fsr_steps(&saved, true, true);
        for helps in [false, true] {
            let mut readings = Readings::default();
            let mut lowered = Vec::new();
            for _ in 0..24 {
                let fps = if helps && !lowered.is_empty() {
                    62.0
                } else {
                    48.0
                };
                readings.next(fps, 60.0, None, &mut lowered, &steps);
            }
            assert_eq!(readings.helped(), helps);
            if helps {
                assert_eq!(lowered, steps[..1]);
            } else {
                assert!(lowered.is_empty());
            }
            for _ in 0..8 {
                readings.next(90.0, 60.0, None, &mut lowered, &steps);
            }
            assert!(lowered.is_empty());
            assert_eq!(saved["upscale_quality"], "quality");
        }
    }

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
