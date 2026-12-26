//! The benchmark recording's glue (the `bench_log` setting; the recorder is `omsi_bench`):
//! what the game hands it each frame and the context of its lines.

use omsi_bench::Where;
use serde_json::{Value, json};

impl crate::App {
    /// The frame's part of the benchmark recording (`frame_timing`), while it is on and a
    /// map is open.
    pub(crate) fn bench_frame(&mut self, dt: f32) {
        if !self.settings.bench_log || self.world.is_none() {
            return;
        }
        let mut bench = std::mem::take(&mut self.perf.bench);
        bench.frame(
            dt,
            self.paused,
            &self.perf.profile,
            || self.bench_head(),
            || self.bench_where(),
        );
        self.perf.bench = bench;
    }

    /// The game is closing: the profile's summary logged and the benchmark's last seconds
    /// written out.
    pub(crate) fn finish_reports(&mut self) {
        self.log_profile_summary();
        self.bench_finish();
    }

    /// The seconds gathered so far written out (recording turned off, the game closed).
    pub(crate) fn bench_finish(&mut self) {
        let mut bench = std::mem::take(&mut self.perf.bench);
        bench.finish(&self.perf.profile, || self.bench_where());
        self.perf.bench = bench;
    }

    /// The first line: the machine, the build and the settings that weigh on the frame.
    fn bench_head(&self) -> Value {
        let s = &self.settings;
        let (window, scene, msaa, adapter) =
            match (self.renderer.as_ref(), self.gfx.surface.as_ref()) {
                (Some(r), Some(sf)) => (
                    [sf.config.width, sf.config.height],
                    {
                        let (w, h) = r.scene_size(sf.config.width, sf.config.height);
                        [w, h]
                    },
                    r.options.msaa,
                    r.adapter_name.clone(),
                ),
                (r, _) => (
                    [0, 0],
                    [0, 0],
                    0,
                    r.map(|r| r.adapter_name.clone()).unwrap_or_default(),
                ),
            };
        json!({
            "version": crate::startup::VERSION, "build": crate::startup::BUILD,
            "os": std::env::consts::OS, "architecture": std::env::consts::ARCH,
            "cores": std::thread::available_parallelism().map_or(0, |n| n.get()),
            "worker_threads": rayon::current_num_threads(),
            "adapter": adapter,
            "window": window, "scene": scene, "msaa": msaa,
            "settings": {
                "graphics": s.graphics, "render_scale": s.render_scale, "shadows": s.shadows,
                "shadow_size": s.shadow_size, "ssao": s.ssao, "ssao_cheap": s.ssao_cheap,
                "mirrors": s.mirror_refresh, "mirror_size": s.mirror_size,
                "reflections": s.reflections, "max_fps": s.max_fps, "vsync": s.vsync,
                "sim_thread": s.sim_thread, "pax_density": s.pax_density,
                "ai_max_humans": s.ai_max_humans, "max_obj_dist": s.max_obj_dist,
                "min_obj_size": s.min_obj_size, "upscaler": s.upscaler,
                "upscale_quality": s.upscale_quality, "frame_generation": s.frame_generation,
                "min_fps": s.min_fps, "auto_lighten": s.auto_lighten,
            },
            "lan": self.net.lan.is_some(),
        })
    }

    fn bench_where(&self) -> Where {
        let bus = self.player.as_ref().map_or_else(String::new, |p| {
            let d = &p.vehicle.ty.def;
            format!("{} ({})", d.type_name, d.path.display())
        });
        Where {
            fsr: self.renderer.as_ref().and_then(|r| r.last_fsr_frame()),
            map: self.args.map.clone(),
            bus,
            view: self.view.clone(),
            position: self.camera.as_ref().map(|c| {
                let p = c.position;
                [
                    (p.x * 10.0).round() / 10.0,
                    (p.y * 10.0).round() / 10.0,
                    (p.z * 10.0).round() / 10.0,
                ]
            }),
            ai: self.session.traffic.as_ref().map_or(0, |t| {
                let (cars, buses, _, _) = t.sim.counts();
                cars + buses
            }),
            people: self.session.humans.as_ref().map_or(0, |h| h.people.len()),
            tiles: self.world.as_ref().map_or(0, |w| w.loaded_tiles().len()),
            lan: self.bench_lan(),
        }
    }

    /// The LAN session's players and the other buses, by their distance from the camera.
    fn bench_lan(&self) -> Option<omsi_bench::LanCounts> {
        let lan = self.net.lan.as_ref()?;
        let eye = self.camera.as_ref().map(|c| c.position);
        let mut c = omsi_bench::LanCounts {
            peers: lan.peer_count(),
            ..Default::default()
        };
        for (id, rv) in &self.net.remotes.remotes {
            c.remotes += 1;
            if omsi_net::is_parked(*id) {
                c.parked += 1;
            }
            let d = eye.map_or(f64::INFINITY, |e| e.distance(rv.vehicle().position));
            match d {
                d if d < 120.0 => c.near += 1,
                d if d < 500.0 => c.mid += 1,
                _ => c.far += 1,
            }
        }
        Some(c)
    }
}
