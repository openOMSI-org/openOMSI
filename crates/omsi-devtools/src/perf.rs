//! The performance tracker: every frame's time and where it went (the CPU stages the game
//! times anyway, the GPU's passes when their timers run), the draws, the memory and the
//! game's counters (tiles, cars, people, textures ...). It keeps the last frames for the
//! graphs and the percentiles, notes the stutters and can write every frame to a CSV file.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Frames kept for the graph and the percentiles.
pub const FRAMES: usize = 600;
/// Memory and CPU samples kept (four a second: a minute and a half).
pub const SLOW: usize = 360;
const SLOW_EVERY: f32 = 0.25;

/// The groups a frame's time is shown in, with their colours.
pub const PARTS: [(&str, [u8; 3]); 8] = [
    ("Simulation", [86, 156, 255]),
    ("Streaming", [255, 176, 64]),
    ("Lights and scenery", [178, 120, 255]),
    ("Interface", [64, 210, 200]),
    ("Drawing (CPU)", [92, 214, 110]),
    ("Waiting for GPU", [255, 92, 92]),
    ("Frame limit", [120, 120, 120]),
    ("Other", [200, 200, 200]),
];
pub const OTHER: usize = 7;

/// The group of a profile key (its top-level stages; `a.b` parts are inside their stage).
pub fn part_of(key: &str) -> Option<usize> {
    Some(match key {
        k if k.contains('.') => return None,
        "streaming" | "placement" => 1,
        "lights+rain" | "scripted" | "lighting" => 2,
        "hud" | "photo" | "shell" | "devtools" => 3,
        "render" | "mirrors" => 4,
        "acquire" | "present" | "gpu" => 5,
        "limiter" => 6,
        _ => 0,
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    /// Seconds.
    pub dt: f32,
    pub parts: [f32; 8],
    pub batches: u32,
    pub instances: u32,
}

/// A value followed over time: the last one, a smoothed one and the most in the last
/// second.
#[derive(Clone, Copy, Debug, Default)]
pub struct Track {
    pub last: f64,
    pub avg: f64,
    pub peak: f64,
    peak_next: f64,
}

impl Track {
    fn add(&mut self, v: f64, roll: bool) {
        self.last = v;
        self.avg = if self.avg == 0.0 {
            v
        } else {
            self.avg + (v - self.avg) * 0.05
        };
        self.peak_next = self.peak_next.max(v);
        if roll {
            self.peak = self.peak_next;
            self.peak_next = 0.0;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Stutter {
    pub at: f64,
    pub ms: f32,
    pub part: usize,
}

/// The percentiles of the frames kept.
#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub fps: f32,
    pub avg_ms: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub max: f32,
    /// The frame rate of the slowest 1 % of the frames.
    pub low1: f32,
}

/// What the game measured this frame.
pub struct Sample<'a> {
    /// The frame's time (s).
    pub dt: f32,
    /// The profile's keys and their seconds this frame.
    pub stages: &'a [(&'static str, f64)],
    /// Batches and instances drawn.
    pub draws: (usize, usize),
}

struct Recorder {
    path: PathBuf,
    file: std::io::BufWriter<std::fs::File>,
    frames: u64,
    counters: Vec<String>,
}

pub struct Perf {
    pub frames: VecDeque<Frame>,
    pub stages: BTreeMap<&'static str, Track>,
    pub gpu: BTreeMap<String, Track>,
    gpu_prev: BTreeMap<String, (f64, u32)>,
    stage_prev: BTreeMap<&'static str, f64>,
    /// The game's counters by name (tiles, AI cars, texture memory ...).
    pub counters: BTreeMap<String, Track>,
    /// Resident memory of the process (MB), and of the whole program at most.
    pub rss: VecDeque<f32>,
    pub rss_peak: f32,
    /// The process's CPU use in cores (1.0: one core busy), sampled with the memory.
    pub cpu: VecDeque<f32>,
    cpu_mark: Option<(f64, Instant)>,
    slow_t: f32,
    second_t: f32,
    pub stutters: VecDeque<Stutter>,
    started: Instant,
    pub paused: bool,
    rec: Option<Recorder>,
    pub total_frames: u64,
}

impl Default for Perf {
    fn default() -> Self {
        Perf {
            frames: VecDeque::with_capacity(FRAMES),
            stages: BTreeMap::new(),
            gpu: BTreeMap::new(),
            gpu_prev: BTreeMap::new(),
            stage_prev: BTreeMap::new(),
            counters: BTreeMap::new(),
            rss: VecDeque::with_capacity(SLOW),
            rss_peak: 0.0,
            cpu: VecDeque::with_capacity(SLOW),
            cpu_mark: None,
            slow_t: 0.0,
            second_t: 0.0,
            stutters: VecDeque::new(),
            started: Instant::now(),
            paused: false,
            rec: None,
            total_frames: 0,
        }
    }
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

impl Perf {
    pub fn reset(&mut self) {
        let rec = self.rec.take();
        *self = Perf::default();
        self.rec = rec;
    }

    /// A frame measured.
    pub fn frame(&mut self, s: &Sample) {
        if self.paused {
            return;
        }
        self.total_frames += 1;
        self.second_t += s.dt;
        let roll = self.second_t >= 1.0;
        if roll {
            self.second_t = 0.0;
        }
        let mut f = Frame {
            dt: s.dt,
            batches: s.draws.0 as u32,
            instances: s.draws.1 as u32,
            ..Default::default()
        };
        for (k, secs) in s.stages {
            self.stages.entry(k).or_default().add(*secs * 1000.0, roll);
            if let Some(p) = part_of(k) {
                f.parts[p] += *secs as f32;
            }
        }
        // (the stages not timed this frame fall back towards nothing)
        if roll {
            for t in self.stages.values_mut() {
                t.peak = t.peak.max(0.0);
            }
        }
        let timed: f32 = f.parts.iter().sum();
        f.parts[OTHER] = (s.dt - timed).max(0.0);
        // a stutter: over 50 ms and well over the usual frame
        let usual = self.summary_quick();
        if s.dt > 0.05 && self.frames.len() > 60 && s.dt * 1000.0 > usual * 2.5 {
            let part = (0..8)
                .max_by(|a, b| f.parts[*a].total_cmp(&f.parts[*b]))
                .unwrap_or(OTHER);
            if self.stutters.len() >= 32 {
                self.stutters.pop_front();
            }
            self.stutters.push_back(Stutter {
                at: self.started.elapsed().as_secs_f64(),
                ms: s.dt * 1000.0,
                part,
            });
        }
        if self.frames.len() >= FRAMES {
            self.frames.pop_front();
        }
        self.frames.push_back(f);
        self.slow_t += s.dt;
        if self.slow_t >= SLOW_EVERY {
            self.slow_t = 0.0;
            self.sample_process();
        }
        self.write_record(&f);
    }

    /// The game's profile as it adds up (seconds so far, by key): each key's seconds since
    /// the last call, for [`Sample::stages`] (nothing the first time).
    pub fn stage_deltas(
        &mut self,
        totals: impl IntoIterator<Item = (&'static str, f64)>,
    ) -> Vec<(&'static str, f64)> {
        let first = self.stage_prev.is_empty();
        let mut out = Vec::new();
        for (k, total) in totals {
            let prev = self.stage_prev.insert(k, total).unwrap_or(total);
            if !first {
                out.push((k, (total - prev).max(0.0)));
            }
        }
        out
    }

    /// The game's counters (once in a while is enough).
    pub fn counter(&mut self, name: &str, v: f64) {
        let t = self.counters.entry(name.to_string()).or_default();
        t.add(v, true);
    }

    /// The GPU passes' times as the renderer adds them up (pass, average ms, frames): the
    /// time of each since the last call.
    pub fn gpu_totals(&mut self, list: &[(String, f64, u32)]) {
        for (name, avg, n) in list {
            if name.ends_with("(interval)") {
                continue;
            }
            let total = avg * *n as f64;
            let (pt, pn) = self.gpu_prev.get(name).copied().unwrap_or((0.0, 0));
            if *n > pn {
                let ms = (total - pt) / (*n - pn) as f64;
                self.gpu.entry(name.clone()).or_default().add(ms, true);
            }
            self.gpu_prev.insert(name.clone(), (total, *n));
        }
    }

    fn sample_process(&mut self) {
        if let Some(mb) = resident_mb() {
            if self.rss.len() >= SLOW {
                self.rss.pop_front();
            }
            self.rss.push_back(mb);
            self.rss_peak = self.rss_peak.max(mb);
        }
        if let Some(secs) = process_cpu_seconds() {
            let now = Instant::now();
            if let Some((was, at)) = self.cpu_mark {
                let wall = (now - at).as_secs_f64();
                if wall > 0.0 {
                    if self.cpu.len() >= SLOW {
                        self.cpu.pop_front();
                    }
                    self.cpu.push_back(((secs - was) / wall) as f32);
                }
            }
            self.cpu_mark = Some((secs, now));
        }
    }

    /// The median frame of the last 120 (ms), cheaply.
    fn summary_quick(&self) -> f32 {
        let mut v: Vec<f32> = self
            .frames
            .iter()
            .rev()
            .take(120)
            .map(|f| f.dt * 1000.0)
            .collect();
        v.sort_by(f32::total_cmp);
        percentile(&v, 0.5)
    }

    /// The frames kept, summed up.
    pub fn summary(&self) -> Summary {
        let mut v: Vec<f32> = self.frames.iter().map(|f| f.dt * 1000.0).collect();
        if v.is_empty() {
            return Summary::default();
        }
        let avg = v.iter().sum::<f32>() / v.len() as f32;
        v.sort_by(f32::total_cmp);
        let worst = (v.len() / 100).max(1);
        let low = v[v.len() - worst..].iter().sum::<f32>() / worst as f32;
        Summary {
            fps: if avg > 0.0 { 1000.0 / avg } else { 0.0 },
            avg_ms: avg,
            p50: percentile(&v, 0.5),
            p95: percentile(&v, 0.95),
            p99: percentile(&v, 0.99),
            max: *v.last().unwrap_or(&0.0),
            low1: if low > 0.0 { 1000.0 / low } else { 0.0 },
        }
    }

    /// The average of each group over the last `n` frames (ms).
    pub fn parts_avg(&self, n: usize) -> [f32; 8] {
        let mut out = [0.0; 8];
        let k = self.frames.len().min(n).max(1);
        for f in self.frames.iter().rev().take(n) {
            for (o, p) in out.iter_mut().zip(f.parts) {
                *o += p * 1000.0 / k as f32;
            }
        }
        out
    }

    // --- recording ------------------------------------------------------------------

    pub fn recording(&self) -> Option<&Path> {
        self.rec.as_ref().map(|r| r.path.as_path())
    }

    /// Every frame from now on into `path` as CSV.
    pub fn record(&mut self, path: &Path) -> std::io::Result<()> {
        self.stop_recording();
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let counters: Vec<String> = self.counters.keys().cloned().collect();
        let mut head = String::from("t_s,frame_ms");
        for (n, _) in PARTS {
            head.push(',');
            head.push_str(&n.to_ascii_lowercase().replace([' ', '(', ')'], "_"));
        }
        head.push_str(",batches,instances,rss_mb,cpu_cores");
        for c in &counters {
            head.push(',');
            head.push_str(&c.replace(',', " "));
        }
        writeln!(file, "{head}")?;
        self.rec = Some(Recorder {
            path: path.to_path_buf(),
            file,
            frames: 0,
            counters,
        });
        Ok(())
    }

    /// The recording ends; its file and how many frames it has.
    pub fn stop_recording(&mut self) -> Option<(PathBuf, u64)> {
        let mut r = self.rec.take()?;
        let _ = r.file.flush();
        Some((r.path, r.frames))
    }

    fn write_record(&mut self, f: &Frame) {
        let Some(r) = self.rec.as_mut() else { return };
        let mut line = format!(
            "{:.4},{:.3}",
            self.started.elapsed().as_secs_f64(),
            f.dt * 1000.0
        );
        for p in f.parts {
            line.push_str(&format!(",{:.3}", p * 1000.0));
        }
        line.push_str(&format!(
            ",{},{},{:.1},{:.2}",
            f.batches,
            f.instances,
            self.rss.back().copied().unwrap_or(0.0),
            self.cpu.back().copied().unwrap_or(0.0)
        ));
        for c in &r.counters {
            let v = self.counters.get(c).map_or(0.0, |t| t.last);
            line.push_str(&format!(",{}", crate::vars::fmt_float(v)));
        }
        if writeln!(r.file, "{line}").is_err() {
            log::warn!("devtools: the performance recording could not be written");
            self.rec = None;
            return;
        }
        r.frames += 1;
        if r.frames % 120 == 0 {
            let _ = r.file.flush();
        }
    }

    /// The figures in a few lines, for `perf print` and bug reports.
    pub fn report(&self) -> String {
        let s = self.summary();
        let mut out = format!(
            "frames {}: {:.1} fps, avg {:.2} ms, p50 {:.2}, p95 {:.2}, p99 {:.2}, max {:.2}, 1% low {:.1} fps\n",
            self.frames.len(),
            s.fps,
            s.avg_ms,
            s.p50,
            s.p95,
            s.p99,
            s.max,
            s.low1
        );
        let parts = self.parts_avg(120);
        for (k, (n, _)) in PARTS.iter().enumerate() {
            out.push_str(&format!("  {n:<20} {:7.2} ms\n", parts[k]));
        }
        if !self.gpu.is_empty() {
            out.push_str("GPU passes:\n");
            for (n, t) in &self.gpu {
                out.push_str(&format!("  {n:<32} {:7.3} ms\n", t.avg));
            }
        }
        if let Some(m) = self.rss.back() {
            out.push_str(&format!(
                "memory {m:.0} MB (peak {:.0} MB)\n",
                self.rss_peak
            ));
        }
        for (n, t) in &self.counters {
            out.push_str(&format!("  {n:<24} {}\n", crate::vars::fmt_float(t.last)));
        }
        out
    }
}

/// The process's resident memory (MB).
pub fn resident_mb() -> Option<f32> {
    #[cfg(target_os = "macos")]
    {
        let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
        let n = unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDTASKINFO,
                0,
                &mut info as *mut _ as *mut libc::c_void,
                size,
            )
        };
        (n == size).then(|| info.pti_resident_size as f32 / 1_048_576.0)
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64;
        Some((pages * page / 1_048_576.0) as f32)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
    {
        None
    }
}

/// The CPU seconds the process has used (all its threads).
pub fn process_cpu_seconds() -> Option<f64> {
    #[cfg(unix)]
    {
        let mut u: libc::rusage = unsafe { std::mem::zeroed() };
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
            return None;
        }
        let secs = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 * 1e-6;
        Some(secs(u.ru_utime) + secs(u.ru_stime))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_split_into_parts_and_summed_up() {
        let mut p = Perf::default();
        for k in 0..100 {
            let dt = if k == 99 { 0.2 } else { 0.016 };
            p.frame(&Sample {
                dt,
                stages: &[
                    ("traffic", 0.004),
                    ("render", 0.006),
                    ("traffic.tick", 0.003),
                ],
                draws: (100, 400),
            });
        }
        let parts = p.parts_avg(10);
        assert!((parts[0] - 4.0).abs() < 0.01, "{parts:?}");
        assert!((parts[4] - 6.0).abs() < 0.01);
        let s = p.summary();
        assert!((s.p50 - 16.0).abs() < 0.01 && s.max > 199.0);
        assert_eq!(p.stutters.len(), 1);
        assert_eq!(p.stutters[0].part, OTHER);
    }

    #[test]
    fn the_profile_is_taken_as_it_adds_up() {
        let mut p = Perf::default();
        assert!(p.stage_deltas([("render", 1.0)]).is_empty());
        let d = p.stage_deltas([("render", 1.25)]);
        assert_eq!(d, vec![("render", 0.25)]);
    }

    #[test]
    fn gpu_passes_are_timed_between_calls() {
        let mut p = Perf::default();
        p.gpu_totals(&[("main".into(), 2.0, 10)]);
        p.gpu_totals(&[("main".into(), 2.5, 20)]);
        assert!((p.gpu["main"].last - 3.0).abs() < 1e-9);
    }
}
