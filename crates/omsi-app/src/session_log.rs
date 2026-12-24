//! The driving session's summary for the optimiser's history (`optimise-history.json`).

use omsi_launcher_lib::optimise::{
    self,
    history::{Incidents, Recorder, Session, Situation},
};

#[derive(Default)]
pub(crate) struct SessionLog {
    id: u64,
    rec: Recorder,
    writing: Option<std::thread::JoinHandle<()>>,
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl crate::App {
    pub(crate) fn situation_now(&self) -> Situation {
        let (kind, visibility) = self.session.weather.as_ref().map_or((0, 0.0), |w| {
            (crate::weather_setup::precip_of(w).0, w.fog.0)
        });
        Situation::of(
            kind,
            visibility,
            self.session.lamps_on == Some(true),
            self.cam.in_cab,
        )
    }

    pub(crate) fn session_log_id(&self) -> Option<u64> {
        Some(self.perf.optimiser.log.id).filter(|&id| id > 0)
    }

    pub(crate) fn log_session_frame(&mut self, raw_dt: f32, wait: f32) {
        let at = self.situation_now();
        let log = &mut self.perf.optimiser.log;
        if log.id == 0 {
            log.id = unix_ms();
        }
        if log.rec.frame(at, raw_dt, wait) {
            self.write_session_log(false);
        }
    }

    fn incidents(&self) -> Incidents {
        let Some(r) = self.renderer.as_ref() else {
            return Incidents::default();
        };
        let asked = if self.settings.ray_tracing() {
            self.settings.msaa.min(4)
        } else {
            self.settings.msaa
        };
        Incidents {
            msaa_fallback: (r.options.temporal.is_none() && r.options.msaa < asked)
                .then_some(asked),
            pipelines: omsi_render::basic_pipelines(),
            device_lost: r.device_lost().is_some(),
            gpu_errors: omsi_render::gpu_error_count(),
        }
    }

    /// `clean`: the game closes normally; a record left unclean marks a crash.
    pub(crate) fn write_session_log(&mut self, clean: bool) {
        let log = &mut self.perf.optimiser.log;
        if log.id == 0 || log.rec.seconds() < 1.0 {
            return;
        }
        if !clean && log.writing.as_ref().is_some_and(|w| !w.is_finished()) {
            return;
        }
        // (joined first: an older record must not land on the closing one)
        if let Some(w) = log.writing.take() {
            let _ = w.join();
        }
        let id = log.id;
        let (width, height) = self
            .window
            .as_ref()
            .map_or((0, 0), |w| (w.inner_size().width, w.inner_size().height));
        let refresh = self.refresh_hz();
        let mut s = Session {
            id,
            end: unix_ms() / 1000,
            clean,
            mode: crate::game_lists::session_mode(self).to_string(),
            width,
            height,
            render_scale: self
                .renderer
                .as_ref()
                .map_or(1.0, |r| r.scene_scale(width, height)),
            refresh,
            incidents: self.incidents(),
            ..Default::default()
        };
        self.perf.optimiser.log.rec.fill(&mut s);
        // (here, not in `write`: two threads changing the settings file would lose a change)
        crate::game_lists::flush_settings(true);
        let mut write = move || {
            s.target = optimise::target_for(optimise::chosen_target(), refresh);
            s.settings = omsi_launcher_lib::get_settings()
                .map(|v| optimise::graphics_snapshot(&v))
                .unwrap_or_default();
            if let Err(e) = optimise::record(&s) {
                log::warn!("the session's summary was not written ({e:#})");
            }
        };
        if clean {
            return write();
        }
        // The write waits for the disk: on the frame's thread it was one long frame a minute.
        self.perf.optimiser.log.writing = std::thread::Builder::new()
            .name("session-log".into())
            .spawn(write)
            .ok();
    }
}
