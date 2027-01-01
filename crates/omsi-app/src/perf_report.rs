//! OMSI_PROFILE's exit summary (`--exit-after`) measured from the end of the warm-up (15 s
//! of play after the map has loaded, where the CPU mark is taken): frame-time percentiles
//! and the frames over 16.7/33.3/50/100/250 ms in the log, and with OMSI_PROFILE_JSON=<file>
//! the same summary with the stages and the GPU passes as a file, for
//! `scripts/compare-performance.py` to compare two runs of the same scene. Nothing of it
//! runs without OMSI_PROFILE: the frame times are kept only while profiling.

use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) use omsi_bench::{MAX_FRAMES, frame_summary};

/// The frames whose stage times are kept, for [`stages_by_frame_time`] (about 15 MB).
pub(crate) const STAGE_FRAMES: usize = 1 << 16;

/// The profile when the warm-up ended, for what the stages took after it.
pub(crate) struct ProfileMark {
    app: crate::profile_keys::ProfileTimes,
    render: BTreeMap<&'static str, f64>,
    /// Per GPU pass: the milliseconds measured in all and the frames measured.
    gpu: BTreeMap<String, (f64, u32)>,
    device: Value,
}

impl ProfileMark {
    pub(crate) fn take(app: &crate::profile_keys::ProfileTimes, r: &omsi_render::Renderer) -> Self {
        ProfileMark {
            app: app.clone(),
            render: r.stats.borrow().clone(),
            gpu: r
                .gpu_pass_times()
                .into_iter()
                .map(|(k, ms, n)| (k, (ms * n as f64, n)))
                .collect(),
            device: crate::platform::device_state(),
        }
    }
}

/// Nearest rank: the smallest time that `p` of the frames do not exceed.
/// What each stage took per frame (ms) in the slowest 5 % of the frames and in the faster
/// half: the stage that grows in the slow ones is what makes the frame uneven.
pub(crate) fn stages_by_frame_time(frame_times: &[f32], stages: &[f32]) -> Value {
    let keys = crate::profile_keys::ProfKey::ALL;
    let n = (stages.len() / keys.len()).min(frame_times.len());
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| frame_times[a].total_cmp(&frame_times[b]));
    let average = |picked: &[usize]| {
        let mut sum = vec![0.0f64; keys.len()];
        let mut ran = vec![0usize; keys.len()];
        let mut seconds = 0.0f64;
        for &i in picked {
            seconds += frame_times[i] as f64;
            for ((s, r), v) in sum
                .iter_mut()
                .zip(ran.iter_mut())
                .zip(&stages[i * keys.len()..(i + 1) * keys.len()])
            {
                *s += *v as f64;
                *r += usize::from(*v > 50e-6);
            }
        }
        let c = picked.len().max(1) as f64;
        let stage: BTreeMap<&str, f64> = keys
            .iter()
            .zip(&sum)
            .filter(|(_, s)| **s > 0.0)
            .map(|(k, s)| (k.name(), s / c * 1000.0))
            .collect();
        let share: BTreeMap<&str, f64> = keys
            .iter()
            .zip(&ran)
            .filter(|(_, r)| **r > 0)
            .map(|(k, r)| (k.name(), *r as f64 / c * 100.0))
            .collect();
        json!({ "frames": picked.len(), "frame_ms": seconds / c * 1000.0, "stage_ms": stage, "frames_over_50_us_pct": share })
    };
    let slowest = (n as f64 * 0.05).ceil() as usize;
    json!({ "frames_counted": n, "stage_limit_reached": frame_times.len() > n, "slowest_5pct": average(&order[n - slowest..]), "fastest_half": average(&order[..n / 2]) })
}

/// The log line of [`frame_summary`].
pub(crate) fn log_line(s: &Value) -> String {
    let f = |k: &str| s[k].as_f64().unwrap_or(0.0);
    let e = |k: &str| s["evenness"][k].as_f64().unwrap_or(0.0);
    format!(
        "profile: since 15 s {} frames, {:.1} fps, frame time p50 {:.1} / p95 {:.1} / p99 {:.1} / p99.9 {:.1} / worst {:.1} ms, frames over 16.7 / 33.3 / 50 / 100 / 250 ms: {} / {} / {} / {} / {}",
        f("frames"),
        f("average_fps"),
        f("p50_ms"),
        f("p95_ms"),
        f("p99_ms"),
        f("p99_9_ms"),
        f("worst_frame_ms"),
        f("frames_over_16_7_ms"),
        f("frames_over_33_3_ms"),
        f("frames_over_50_ms"),
        f("frames_over_100_ms"),
        f("frames_over_250_ms")
    ) + &format!(
        "; evenness: frame-to-frame change {:.2} ms, spread {:.2} ms, frames over twice the median {}, seconds counted {} to {} fps",
        e("jitter_ms"),
        e("stdev_ms"),
        e("frames_over_2x_median"),
        e("slowest_second_fps"),
        e("fastest_second_fps")
    )
}

const MB: f64 = 1e6;

#[derive(Clone, Copy)]
struct MemorySample {
    second: u64,
    ram: Option<u64>,
    video: u64,
}

/// OMSI_PROFILE: how long the start took, and the memory once a second of play.
#[derive(Default)]
pub(crate) struct RunTrack {
    play: Option<std::time::Instant>,
    load: Value,
    memory: Vec<MemorySample>,
    /// What each reading of the memory cost its frame (ms).
    cost: Vec<f64>,
}

impl RunTrack {
    pub(crate) fn frame(
        &mut self,
        started: std::time::Instant,
        r: &omsi_render::Renderer,
        scene: &omsi_render::Scene,
    ) {
        let play = *self.play.get_or_insert_with(|| {
            let cache = omsi_texture::disk_cache::DiskCache::stats();
            self.load = json!({
                "start_to_play_s": started.elapsed().as_secs_f64(),
                "texture_cache_hits": cache.hits, "texture_cache_misses": cache.misses,
            });
            std::time::Instant::now()
        });
        let second = play.elapsed().as_secs();
        if self.memory.last().is_none_or(|s| s.second < second) {
            let t = std::time::Instant::now();
            self.memory.push(MemorySample {
                second,
                ram: crate::memory::process_memory(),
                video: r.gpu_memory(scene).total(),
            });
            self.cost.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
}

/// The highest, the warm-up's last and the run's last memory, and its course every ten seconds.
fn memory_summary(samples: &[MemorySample]) -> Value {
    let of = |bytes: fn(&MemorySample) -> Option<u64>| {
        let mb = |s: Option<&MemorySample>| s.and_then(bytes).map(|b| b as f64 / MB);
        json!({
            "peak": samples.iter().filter_map(bytes).max().map(|b| b as f64 / MB),
            "after_warmup": mb(samples.iter().find(|s| s.second >= 15)),
            "end": mb(samples.last()),
        })
    };
    let mut course = Vec::new();
    let mut next = 0;
    for s in samples {
        if s.second >= next {
            course.push(json!([
                s.second,
                s.ram.map(|b| b as f64 / MB),
                s.video as f64 / MB
            ]));
            next = s.second / 10 * 10 + 10;
        }
    }
    json!({ "ram_mb": of(|s| s.ram), "video_mb": of(|s| Some(s.video)), "second_ram_video_mb": course })
}

/// The tiles that came after the first area: how long each was missing, and what
/// their upload cost the frames.
fn tile_summary(st: &omsi_scene::tiles::Streamer) -> Value {
    let mut seconds: Vec<f64> = st.tile_seconds.iter().map(|&s| s as f64).collect();
    seconds.sort_by(f64::total_cmp);
    json!({
        "count": seconds.len(),
        "p50_s": omsi_bench::percentile(&seconds, 0.5), "p95_s": omsi_bench::percentile(&seconds, 0.95),
        "worst_s": seconds.last(),
        "worst_upload_ms": st.worst_upload_ms, "worst_frame_ms": st.worst_frame_ms,
        "frames_over_16_ms": st.slow_frames,
    })
}

/// What each stage took per frame after the warm-up (ms; inclusive: a stage's sub-stages,
/// `a.b`, are part of `a`), and each GPU pass per measured frame.
fn stages_since(
    perf: &crate::app::PerfState,
    r: &omsi_render::Renderer,
    frames: usize,
) -> (BTreeMap<String, f64>, BTreeMap<String, f64>) {
    let n = frames.max(1) as f64;
    let mark = perf.profile_mark.as_ref();
    let mut stages = BTreeMap::new();
    for (k, v) in &perf.profile {
        let before = mark.map_or(0.0, |m| m.app.get(k));
        stages.insert(k.to_string(), (v - before).max(0.0) / n * 1000.0);
    }
    for (k, v) in r.stats.borrow().iter() {
        let before = mark.and_then(|m| m.render.get(k)).copied().unwrap_or(0.0);
        // (a renderer built again after a fallback counts from 0)
        let d = if *v >= before { v - before } else { *v };
        stages.insert(format!("render.{k}"), d / n * 1000.0);
    }
    let mut gpu = BTreeMap::new();
    for (pass, ms, count) in r.gpu_pass_times() {
        let (ms0, n0) = mark
            .and_then(|m| m.gpu.get(&pass))
            .copied()
            .unwrap_or((0.0, 0));
        if let Some(k) = count.checked_sub(n0).filter(|k| *k > 0) {
            gpu.insert(pass, ((ms * count as f64 - ms0) / k as f64).max(0.0));
        }
    }
    (stages, gpu)
}

/// The summary as OMSI_PROFILE_JSON writes it: the run (to tell whether two runs can be
/// compared) and what was measured after the warm-up.
pub(crate) struct Run<'a> {
    pub perf: &'a crate::app::PerfState,
    pub settings: &'a crate::settings::Settings,
    pub args: &'a crate::cli::Args,
    pub lan: bool,
    pub streamer: Option<&'a omsi_scene::tiles::Streamer>,
}

pub(crate) fn report(
    run: Run,
    r: &omsi_render::Renderer,
    window: (u32, u32),
    scene: (u32, u32),
    summary: Value,
) -> Value {
    let frames = summary["frames"].as_u64().unwrap_or(0) as usize;
    let (stages, gpu) = stages_since(run.perf, r, frames);
    let (s, perf, args) = (run.settings, run.perf, run.args);
    let mut summary = summary;
    summary["stage_average_ms"] = json!(stages);
    summary["gpu_pass_ms"] = json!(gpu);
    summary["load"] = perf.track.load.clone();
    summary["memory"] = memory_summary(&perf.track.memory);
    let mut cost = perf.track.cost.clone();
    cost.sort_by(f64::total_cmp);
    summary["memory"]["reading_ms"] =
        json!({ "p50": omsi_bench::percentile(&cost, 0.5), "worst": cost.last() });
    summary["tiles"] = json!(run.streamer.map(tile_summary));
    summary["stages_by_frame_time"] = stages_by_frame_time(&perf.frame_times, &perf.frame_stages);
    if let (Some((c0, t0, f0)), Some(c1)) = (perf.cpu_mark, crate::startup::process_cpu_seconds()) {
        let frames = perf.total_frames.saturating_sub(f0).max(1) as f64;
        summary["cpu_ms_per_frame"] = json!((c1 - c0) / frames * 1000.0);
        summary["cores_busy"] = json!((c1 - c0) / t0.elapsed().as_secs_f64().max(1e-3));
        if let (Some(m0), Some(m1)) = (perf.thread_cpu_mark, crate::startup::thread_cpu_seconds()) {
            summary["main_thread_cpu_ms_per_frame"] = json!((m1 - m0) / frames * 1000.0);
        }
        if let (Some(i0), Some(i1)) = (
            perf.instructions_mark,
            crate::startup::process_instructions(),
        ) {
            summary["million_instructions_per_frame"] =
                json!(i1.saturating_sub(i0) as f64 / frames / 1e6);
        }
    }
    json!({
        "schema_version": 1,
        "version": crate::startup::VERSION, "build": crate::startup::BUILD,
        "os": std::env::consts::OS, "architecture": std::env::consts::ARCH,
        "adapter": r.adapter_name,
        "device": {
            "at_warmup_end": perf.profile_mark.as_ref().map(|m| m.device.clone()),
            "at_end": crate::platform::device_state(),
        },
        "warmup_seconds": 15,
        "run": {
            "map": args.map, "bus": args.bus, "seconds": args.exit_after,
            "window": [window.0, window.1], "scene": [scene.0, scene.1],
            "msaa": r.options.msaa, "ssao": r.options.ssao, "shadow_size": r.options.shadow_size,
            "graphics": s.graphics, "render_scale": s.render_scale, "shadows": s.shadows,
            "mirrors": s.mirror_refresh, "reflections": s.reflections, "max_fps": s.max_fps, "vsync": s.vsync,
            "lan": run.lan,
        },
        "summary": summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_summary_has_the_peak_the_growth_and_the_course() {
        let samples: Vec<MemorySample> = (0..=30)
            .map(|second| MemorySample {
                second,
                ram: Some(if second == 20 {
                    900_000_000
                } else {
                    500_000_000 + second * 1_000_000
                }),
                video: 200_000_000,
            })
            .collect();
        let s = memory_summary(&samples);
        assert_eq!(
            s["ram_mb"],
            json!({ "peak": 900.0, "after_warmup": 515.0, "end": 530.0 })
        );
        assert_eq!(s["video_mb"]["peak"], 200.0);
        assert_eq!(
            s["second_ram_video_mb"],
            json!([
                [0, 500.0, 200.0],
                [10, 510.0, 200.0],
                [20, 900.0, 200.0],
                [30, 530.0, 200.0]
            ])
        );
        assert!(memory_summary(&[])["ram_mb"]["peak"].is_null());
    }

    #[test]
    fn the_stage_that_grows_in_the_slow_frames_stands_out() {
        use crate::profile_keys::ProfKey;
        let (render, traffic) = (
            ProfKey::of("render") as usize,
            ProfKey::of("traffic") as usize,
        );
        let mut times = Vec::new();
        let mut stages = Vec::new();
        for i in 0..100 {
            let slow = i % 20 == 7;
            let mut row = vec![0.0f32; ProfKey::ALL.len()];
            row[render] = 0.008;
            if slow {
                row[traffic] = 0.020;
            }
            times.push(if slow { 0.030 } else { 0.010 });
            stages.extend(row);
        }
        let s = stages_by_frame_time(&times, &stages);
        let ms = |part: &str, k: &str| s[part]["stage_ms"][k].as_f64().unwrap_or(0.0);
        assert_eq!(s["slowest_5pct"]["frames"], 5);
        assert!((ms("slowest_5pct", "traffic") - 20.0).abs() < 1e-3);
        assert!(
            (ms("slowest_5pct", "render") - 8.0).abs() < 1e-3
                && (ms("fastest_half", "render") - 8.0).abs() < 1e-3
        );
        assert_eq!(ms("fastest_half", "traffic"), 0.0);
        assert_eq!(s["slowest_5pct"]["frames_over_50_us_pct"]["traffic"], 100.0);
        assert_eq!(s["fastest_half"]["frames_over_50_us_pct"]["render"], 100.0);
        assert!(s["fastest_half"]["frames_over_50_us_pct"]["traffic"].is_null());
        assert_eq!(stages_by_frame_time(&[], &[])["slowest_5pct"]["frames"], 0);
    }
}

/// The graphics memory after a stage of the loading, by kind, and the allocator's
/// allocations by name where the backend reports them: where the card's memory goes
/// before the first frame (the driver's budget was spent by the end of the timetable's
/// preloading on an 8 GB card, with the render targets, the shadow maps and the upscaler
/// still to come).
pub(crate) fn log_load_memory(
    stage: &str,
    renderer: &omsi_render::Renderer,
    scene: &omsi_render::Scene,
) {
    let m = renderer.gpu_memory(scene);
    let mb = |b: u64| b as f64 / 1e6;
    log::info!(
        "load memory after {stage}: textures {:.0} MB, meshes {:.0} MB, other {:.0} MB ({}), driver's budget {}",
        mb(m.textures),
        mb(m.meshes),
        mb(m.other),
        if m.measured {
            "the driver's count"
        } else {
            "targets worked out"
        },
        m.budget
            .map_or("not told".to_string(), |b| format!("{:.0} MB", mb(b)))
    );
    if let Some(a) = renderer.allocator_summary() {
        log::info!("load memory after {stage}, allocations: {a}");
    }
    let c = omsi_texture::disk_cache::DiskCache::stats();
    log::info!(
        "texture disk cache after {stage}: {} hits, {} misses, {} stored ({:.0} MB), {} not stored (full), {} of earlier starts removed ({:.0} MB)",
        c.hits,
        c.misses,
        c.stored,
        mb(c.stored_bytes),
        c.refused,
        c.evicted,
        mb(c.evicted_bytes)
    );
}
