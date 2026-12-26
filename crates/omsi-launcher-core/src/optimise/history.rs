use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

use super::{GPU_SHARE, Limit, file, read};

pub const HISTORY: &str = "optimise-history.json";
const KEEP: usize = 10;
const BIN_MS: f32 = 0.5;
const BINS: usize = 400;
const SLICE_S: f32 = 5.0;
const FLUSH_S: f32 = 60.0;
const SLOW_S: f32 = 30.0;
const SUGGEST_S: f32 = 120.0;
const SUGGEST_BELOW: f32 = 0.8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Snow,
    Fog,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Situation {
    pub weather: Weather,
    pub night: bool,
    pub cab: bool,
}

impl Situation {
    /// Fog only where it hides more than a road's length ahead: thin haze costs nothing.
    pub fn of(precip_kind: i32, visibility_m: f32, night: bool, cab: bool) -> Situation {
        let weather = match precip_kind {
            1 => Weather::Rain,
            k if k >= 2 => Weather::Snow,
            _ if visibility_m > 0.0 && visibility_m < 1000.0 => Weather::Fog,
            _ => Weather::Clear,
        };
        Situation {
            weather,
            night,
            cab,
        }
    }

    pub fn to_json(self) -> Value {
        json!({ "weather": self.weather, "night": self.night, "cab": self.cab })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slice {
    #[serde(flatten)]
    pub situation: Situation,
    pub seconds: f32,
    pub fps: f32,
    pub low_fps: f32,
    pub gpu_bound: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Incidents {
    /// The MSAA level asked for that the card could not draw.
    pub msaa_fallback: Option<u32>,
    pub pipelines: bool,
    pub device_lost: bool,
    pub gpu_errors: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub id: u64,
    pub end: u64,
    /// False until the game closes normally: a record left false is a crash.
    pub clean: bool,
    pub mode: String,
    pub settings: Value,
    pub width: u32,
    pub height: u32,
    pub render_scale: f32,
    pub refresh: Option<u32>,
    pub target: u32,
    pub seconds: f32,
    pub fps: f32,
    pub low_fps: f32,
    pub gpu_bound: f32,
    pub situations: Vec<Slice>,
    pub incidents: Incidents,
}

#[derive(Clone)]
struct Acc {
    bins: Vec<u32>,
    seconds: f64,
    frames: u64,
    gpu_seconds: f64,
}

impl Default for Acc {
    fn default() -> Self {
        Acc {
            bins: vec![0; BINS + 1],
            seconds: 0.0,
            frames: 0,
            gpu_seconds: 0.0,
        }
    }
}

impl Acc {
    fn add(&mut self, dt: f32, wait: f32) {
        let bin = ((dt * 1000.0 / BIN_MS) as usize).min(BINS);
        self.bins[bin] += 1;
        self.seconds += dt as f64;
        self.frames += 1;
        if wait >= GPU_SHARE * dt {
            self.gpu_seconds += dt as f64;
        }
    }

    fn fps(&self) -> f32 {
        (self.frames as f64 / self.seconds.max(1e-6)) as f32
    }

    /// The frame rate of the slowest 1 % of the frames.
    fn low_fps(&self) -> f32 {
        let mut left = self.frames.div_ceil(100).max(1);
        for (i, &n) in self.bins.iter().enumerate().rev() {
            if n as u64 >= left {
                return 1000.0 / ((i as f32 + 0.5) * BIN_MS);
            }
            left -= n as u64;
        }
        0.0
    }

    fn gpu_bound(&self) -> f32 {
        (self.gpu_seconds / self.seconds.max(1e-6)) as f32
    }
}

/// A driving session's frame times, by situation.
#[derive(Default)]
pub struct Recorder {
    all: Acc,
    by: BTreeMap<Situation, Acc>,
    unflushed: f32,
}

impl Recorder {
    /// True when the record is due to be written again (so a crash still leaves it).
    pub fn frame(&mut self, at: Situation, dt: f32, wait: f32) -> bool {
        if !(f32::MIN_POSITIVE..=0.5).contains(&dt) {
            return false;
        }
        self.all.add(dt, wait);
        self.by.entry(at).or_default().add(dt, wait);
        self.unflushed += dt;
        if self.unflushed >= FLUSH_S {
            self.unflushed = 0.0;
            return true;
        }
        false
    }

    pub fn seconds(&self) -> f32 {
        self.all.seconds as f32
    }

    pub fn fill(&self, s: &mut Session) {
        s.seconds = self.all.seconds as f32;
        s.fps = self.all.fps();
        s.low_fps = self.all.low_fps();
        s.gpu_bound = self.all.gpu_bound();
        s.situations = self
            .by
            .iter()
            .filter(|(_, a)| a.seconds as f32 >= SLICE_S)
            .map(|(&situation, a)| Slice {
                situation,
                seconds: a.seconds as f32,
                fps: a.fps(),
                low_fps: a.low_fps(),
                gpu_bound: a.gpu_bound(),
            })
            .collect();
    }
}

pub fn load_in(dir: &Path) -> Vec<Session> {
    read(dir, HISTORY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// Read, change and replace under a lock other games share, so no record is lost; the new
/// file is renamed over the old one, so a crash mid-write leaves the previous history.
pub fn save_in(dir: &Path, s: &Session) -> anyhow::Result<()> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file(dir, &format!("{HISTORY}.lock")))?;
    lock.lock()?;
    let mut all = load_in(dir);
    match all.iter_mut().find(|o| o.id == s.id) {
        Some(o) => *o = s.clone(),
        None => all.push(s.clone()),
    }
    let excess = all.len().saturating_sub(KEEP);
    all.drain(..excess);
    let tmp = file(dir, &format!("{HISTORY}.tmp"));
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, serde_json::to_string_pretty(&all)?.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, file(dir, HISTORY))?;
    Ok(())
}

/// What the past sessions tell the optimiser about this PC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Insight {
    /// Situations distinctly slower than the rest and under the target, slowest first.
    pub slow: Vec<(Situation, f32)>,
    pub limit: Option<Limit>,
    /// The lowest MSAA level that failed here.
    pub msaa_failed: Option<u32>,
    /// Lost device, GPU errors or a crash: nothing heavier is tried.
    pub unstable: bool,
    pub pixels: u64,
}

impl Insight {
    /// `current`: the session in progress, which is no crash.
    pub fn of(history: &[Session], target: u32, current: Option<u64>) -> Insight {
        let past: Vec<&Session> = history.iter().filter(|s| Some(s.id) != current).collect();
        let mut out = Insight {
            msaa_failed: history
                .iter()
                .filter_map(|s| s.incidents.msaa_fallback)
                .min(),
            unstable: history
                .iter()
                .any(|s| s.incidents.device_lost || s.incidents.gpu_errors >= 10)
                || past.iter().any(|s| !s.clean && s.seconds > 0.0),
            pixels: history
                .last()
                .map_or(0, |s| s.width as u64 * s.height as u64),
            ..Default::default()
        };
        let seconds: f32 = history.iter().map(|s| s.seconds).sum();
        if seconds >= 60.0 {
            let gpu: f32 = history.iter().map(|s| s.gpu_bound * s.seconds).sum();
            out.limit = Some(if gpu / seconds >= 0.5 {
                Limit::Gpu
            } else {
                Limit::Cpu
            });
        }
        let mut by: BTreeMap<Situation, (f32, f32)> = BTreeMap::new();
        for sl in history.iter().flat_map(|s| &s.situations) {
            let e = by.entry(sl.situation).or_default();
            e.0 += sl.seconds;
            e.1 += sl.fps * sl.seconds;
        }
        let frames: f32 = by.values().map(|e| e.1).sum();
        let mean = frames / by.values().map(|e| e.0).sum::<f32>().max(1e-6);
        out.slow = by
            .into_iter()
            .filter(|(_, (s, _))| *s >= SLOW_S)
            .map(|(at, (s, f))| (at, f / s))
            .filter(|&(_, fps)| fps < 0.9 * target as f32 && fps < 0.9 * mean)
            .collect();
        out.slow.sort_by(|a, b| a.1.total_cmp(&b.1));
        out
    }
}

/// The last two sessions both well under their target, since the last optimisation: the
/// launcher offers to optimise.
pub fn suggestion(history: &[Session], optimised_at: u64) -> Option<Value> {
    let long: Vec<&Session> = history
        .iter()
        .rev()
        .filter(|s| s.seconds >= SUGGEST_S && s.target > 0)
        .take(2)
        .collect();
    if long.len() < 2
        || long
            .iter()
            .any(|s| s.end <= optimised_at || s.fps >= SUGGEST_BELOW * s.target as f32)
    {
        return None;
    }
    let last = long[0];
    let worst = last
        .situations
        .iter()
        .filter(|s| s.seconds >= SLOW_S)
        .min_by(|a, b| a.fps.total_cmp(&b.fps));
    Some(json!({
        "fps": worst.map_or(last.fps, |w| w.fps).round(),
        "target": last.target,
        "situation": worst.map(|w| w.situation.to_json()),
        "session": last.id,
    }))
}
