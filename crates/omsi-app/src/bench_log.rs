//! The benchmark recording (the `bench_log` setting): while one plays, every ten seconds a
//! line of JSON is added to `benchmarks/bench-<start>.jsonl` in the settings folder - the
//! frame times of those seconds (rate, percentiles, slow frames), where the frame's time
//! went (the stages, which the frame times whether profiling or not), the processor time of
//! the whole game and of the frame's own thread, and where one was (map, bus, position, the
//! AI and the people about). The first line is the machine and the settings.
//!
//! A line is written (and the file closed) as soon as its seconds are over, so a crash or a
//! closed window loses ten seconds at most. Nothing is kept or measured while it is off.

use crate::profile_keys::{ProfKey, ProfileTimes};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

/// The seconds a line covers.
pub(crate) const WINDOW_SECS: f64 = 10.0;

/// The stage times under this (ms a frame) are left out of a line.
const STAGE_FLOOR_MS: f64 = 0.01;

/// What the frame is and where: the context of a line.
#[derive(Debug, Clone, Default)]
pub(crate) struct Where {
    pub map: String,
    pub bus: String,
    pub view: String,
    pub position: Option<[f64; 3]>,
    pub ai: usize,
    pub people: usize,
    pub tiles: usize,
}

/// The seconds a line is gathered over.
struct Window {
    at: Instant,
    frames: Vec<f32>,
    paused: u32,
    profile: ProfileTimes,
    cpu: Option<f64>,
    thread: Option<f64>,
}

impl Window {
    fn new(profile: &ProfileTimes) -> Window {
        Window {
            at: Instant::now(),
            frames: Vec::with_capacity(2048),
            paused: 0,
            profile: profile.clone(),
            cpu: crate::startup::process_cpu_seconds(),
            thread: crate::startup::thread_cpu_seconds(),
        }
    }
}

#[derive(Default)]
pub(crate) struct BenchLog {
    file: Option<PathBuf>,
    started: Option<Instant>,
    window: Option<Window>,
    /// Writing failed once: not tried again this session (one warning in the log).
    failed: bool,
}

impl BenchLog {
    /// Recording on: a frame of `dt` seconds was shown. `profile` is the frame's running
    /// stage times; `head` and `place` are asked for only when a line is due.
    pub(crate) fn frame(
        &mut self,
        dt: f32,
        paused: bool,
        profile: &ProfileTimes,
        head: impl FnOnce() -> Value,
        place: impl FnOnce() -> Where,
    ) {
        if self.failed {
            return;
        }
        if self.file.is_none() {
            let Some(dir) = omsi_cfg::folders::user_dir().map(|d| d.join("benchmarks")) else {
                self.fail("no settings folder");
                return;
            };
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let file = dir.join(format!("bench-{stamp}.jsonl"));
            let mut first = head();
            first["kind"] = json!("start");
            first["unix_time"] = json!(stamp);
            if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| append(&file, &first)) {
                self.fail(&format!("{}: {e}", file.display()));
                return;
            }
            log::info!("benchmark: recording into {}", file.display());
            self.file = Some(file);
            self.started = Some(Instant::now());
        }
        let w = self.window.get_or_insert_with(|| Window::new(profile));
        w.frames.push(dt);
        w.paused += paused as u32;
        if w.at.elapsed().as_secs_f64() >= WINDOW_SECS {
            self.write_window(profile, place());
        }
    }

    /// The seconds gathered so far written as a line (recording turned off, the game
    /// closed); under a second is dropped.
    pub(crate) fn finish(&mut self, profile: &ProfileTimes, place: impl FnOnce() -> Where) {
        if self
            .window
            .as_ref()
            .is_some_and(|w| w.at.elapsed().as_secs_f64() >= 1.0)
        {
            self.write_window(profile, place());
        }
        self.window = None;
    }

    fn write_window(&mut self, profile: &ProfileTimes, place: Where) {
        let Some(w) = self.window.take() else { return };
        let secs = w.at.elapsed().as_secs_f64();
        let cpu = crate::startup::process_cpu_seconds()
            .zip(w.cpu)
            .map(|(b, a)| b - a);
        let thread = crate::startup::thread_cpu_seconds()
            .zip(w.thread)
            .map(|(b, a)| b - a);
        let mut line = line(&w.frames, w.paused, secs, &w.profile, profile, cpu, thread);
        line["kind"] = json!("window");
        line["t"] = json!(self.started.map_or(0.0, |s| s.elapsed().as_secs_f64()));
        line["where"] = json!({
            "map": place.map, "bus": place.bus, "view": place.view,
            "position": place.position, "ai": place.ai, "people": place.people,
            "tiles": place.tiles,
        });
        if let Some(file) = self.file.clone() {
            if let Err(e) = append(&file, &line) {
                self.fail(&format!("{}: {e}", file.display()));
            }
        }
        self.window = Some(Window::new(profile));
    }

    fn fail(&mut self, why: &str) {
        log::warn!("benchmark: recording stopped, the file could not be written ({why})");
        self.failed = true;
    }
}

fn append(file: &std::path::Path, v: &Value) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    let mut text = serde_json::to_string(v).map_err(std::io::Error::other)?;
    text.push('\n');
    f.write_all(text.as_bytes())
}

/// A line's measurements: `frames` (seconds each, `paused` of them paused) over `secs` of
/// wall time, the stages from `before` to `after`, and the processor seconds of the whole
/// game (`cpu`) and of the frame's thread (`thread`) in that time.
pub(crate) fn line(
    frames: &[f32],
    paused: u32,
    secs: f64,
    before: &ProfileTimes,
    after: &ProfileTimes,
    cpu: Option<f64>,
    thread: Option<f64>,
) -> Value {
    let n = frames.len().max(1) as f64;
    let mut stages: Vec<(&'static str, f64)> = ProfKey::ALL
        .iter()
        .map(|&k| (k.name(), (after.get(k) - before.get(k)) / n * 1000.0))
        .filter(|(_, ms)| *ms >= STAGE_FLOOR_MS)
        .collect();
    stages.sort_by(|a, b| b.1.total_cmp(&a.1));
    // (a list, the slowest first: a JSON object's order is not kept)
    let stage_list: Vec<Value> = stages
        .into_iter()
        .map(|(k, ms)| json!([k, (ms * 1000.0).round() / 1000.0]))
        .collect();
    let mut v = crate::perf_report::frame_summary(frames);
    v["paused_frames"] = json!(paused);
    v["wall_seconds"] = json!(secs);
    v["stage_ms_per_frame"] = Value::Array(stage_list);
    if let Some(c) = cpu {
        v["cpu_ms_per_frame"] = json!(c / n * 1000.0);
        v["cores_busy"] = json!(c / secs.max(1e-3));
    }
    if let Some(t) = thread {
        v["main_thread_cpu_ms_per_frame"] = json!(t / n * 1000.0);
        v["main_thread_busy"] = json!(t / secs.max(1e-3));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_where_the_frames_went() {
        let before = ProfileTimes::of(&[("traffic", 1.0), ("render", 2.0), ("hud", 0.5)]);
        // 100 frames: traffic took 0.5 s more (5 ms a frame), the drawing 0.2 s (2 ms), the
        // HUD nothing worth listing
        let after = ProfileTimes::of(&[("traffic", 1.5), ("render", 2.2), ("hud", 0.500_000_1)]);
        let frames = vec![0.010f32; 100];
        let v = line(&frames, 3, 1.0, &before, &after, Some(2.0), Some(0.8));
        // the slowest stage first; the HUD's nothing left out
        assert_eq!(
            v["stage_ms_per_frame"],
            json!([["traffic", 5.0], ["render", 2.0]])
        );
        assert_eq!(v["frames"], json!(100));
        assert_eq!(v["paused_frames"], json!(3));
        assert!((v["cpu_ms_per_frame"].as_f64().unwrap() - 20.0).abs() < 1e-9);
        assert!((v["cores_busy"].as_f64().unwrap() - 2.0).abs() < 1e-9);
        assert!((v["main_thread_busy"].as_f64().unwrap() - 0.8).abs() < 1e-9);
    }

    #[test]
    fn no_frames_is_no_division_by_zero() {
        let p = ProfileTimes::default();
        let v = line(&[], 0, 0.0, &p, &p, Some(0.0), None);
        assert_eq!(v["frames"], json!(0));
        assert!(v["cpu_ms_per_frame"].as_f64().unwrap().is_finite());
        assert!(v.get("main_thread_cpu_ms_per_frame").is_none());
    }
}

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
        }
    }
}
