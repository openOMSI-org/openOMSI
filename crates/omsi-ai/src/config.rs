use crate::AiError;
use crate::provider::Kind;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "ai.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Local,
    External,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Low,
    #[default]
    Normal,
    High,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    pub model: String,
    /// 0 chooses by the processor.
    pub threads: u32,
    pub gpu: bool,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            model: String::new(),
            threads: 0,
            gpu: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct External {
    pub provider: Kind,
    /// Empty stands for the provider's own address.
    pub endpoint: String,
    pub model: String,
}

impl External {
    pub fn address(&self) -> &str {
        let own = self.endpoint.trim();
        if own.is_empty() {
            self.provider.default_endpoint()
        } else {
            own
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Generation {
    pub temperature: f32,
    pub max_tokens: u32,
    pub timeout_s: u32,
}

impl Default for Generation {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            max_tokens: 160,
            timeout_s: 20,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vehicles {
    pub enabled: bool,
    /// Empty stands for the model chosen for everything.
    pub model: String,
    pub interval_s: f32,
    pub detail: Level,
    pub cars: u32,
    pub max_requests: u32,
}

impl Default for Vehicles {
    fn default() -> Self {
        Self {
            enabled: true,
            model: String::new(),
            interval_s: 4.0,
            detail: Level::Normal,
            cars: 6,
            max_requests: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Passengers {
    pub enabled: bool,
    pub model: String,
    pub personality: Level,
    pub interval_s: f32,
    pub memory: u32,
    pub max_requests: u32,
}

impl Default for Passengers {
    fn default() -> Self {
        Self {
            enabled: true,
            model: String::new(),
            personality: Level::Normal,
            interval_s: 30.0,
            memory: 4,
            max_requests: 1,
        }
    }
}

/// Voices for the passengers, and ears for what the driver says into the microphone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    pub speak: bool,
    pub model: String,
    pub listen: bool,
    pub ears: String,
    pub gpu: bool,
    pub volume: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            speak: false,
            model: String::new(),
            listen: false,
            ears: String::new(),
            gpu: true,
            volume: 0.8,
        }
    }
}

/// What the player chose, kept in `ai.json`. Keys are never part of it (see [`crate::secret`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub source: Source,
    pub local: Local,
    pub external: External,
    pub generation: Generation,
    pub vehicles: Vehicles,
    pub passengers: Passengers,
    pub voice: Voice,
}

fn within(value: f32, low: f32, high: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        default
    }
}

fn short(text: &mut String, max: usize) {
    *text = text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect();
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        Some(omsi_cfg::folders::user_dir()?.join(FILE))
    }

    /// The player's choice; off when there is none or the file cannot be read.
    pub fn load() -> Config {
        Self::path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Config {
        let Ok(bytes) = std::fs::read(path) else {
            return Config::default();
        };
        match serde_json::from_slice::<Config>(&bytes) {
            Ok(config) => config.clamped(),
            Err(e) => {
                log::warn!("AI: {FILE} cannot be read, the AI stays off: {e}");
                Config::default()
            }
        }
    }

    pub fn save(&self) -> Result<(), AiError> {
        let path = Self::path().ok_or_else(|| AiError::Setup("no settings folder".into()))?;
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), AiError> {
        let failed = |e: &dyn std::fmt::Display| AiError::Setup(format!("{FILE}: {e}"));
        let bytes = serde_json::to_vec_pretty(&self.clone().clamped()).map_err(|e| failed(&e))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| failed(&e))?;
        }
        let fresh = path.with_extension("json.new");
        std::fs::write(&fresh, bytes).map_err(|e| failed(&e))?;
        std::fs::rename(&fresh, path).map_err(|e| failed(&e))
    }

    pub fn clamped(mut self) -> Config {
        for text in [
            &mut self.local.model,
            &mut self.external.model,
            &mut self.vehicles.model,
            &mut self.passengers.model,
            &mut self.voice.model,
            &mut self.voice.ears,
        ] {
            short(text, 200);
        }
        short(&mut self.external.endpoint, 400);
        self.local.threads = self.local.threads.min(64);
        let g = &mut self.generation;
        g.temperature = within(g.temperature, 0.0, 1.5, 0.7);
        g.max_tokens = g.max_tokens.clamp(48, 1024);
        g.timeout_s = g.timeout_s.clamp(3, 120);
        let v = &mut self.vehicles;
        v.interval_s = within(v.interval_s, 1.0, 60.0, 4.0);
        v.cars = v.cars.clamp(1, 24);
        v.max_requests = v.max_requests.clamp(1, 8);
        let p = &mut self.passengers;
        p.interval_s = within(p.interval_s, 5.0, 600.0, 30.0);
        p.memory = p.memory.min(12);
        p.max_requests = p.max_requests.clamp(1, 8);
        self.voice.volume = within(self.voice.volume, 0.0, 1.0, 0.8);
        self
    }

    pub fn drives(&self) -> bool {
        self.enabled && self.vehicles.enabled
    }

    pub fn talks(&self) -> bool {
        self.enabled && self.passengers.enabled
    }

    /// Whether what the passengers say is heard.
    pub fn speaks(&self) -> bool {
        self.talks() && self.voice.speak
    }

    /// Whether the driver may speak into the microphone.
    pub fn listens(&self) -> bool {
        self.talks() && self.voice.listen
    }

    /// The model named for everything, which a part of the game may replace by its own.
    pub fn model_for<'a>(&'a self, own: &'a str) -> &'a str {
        if !own.is_empty() {
            return own;
        }
        match self.source {
            Source::Local => &self.local.model,
            Source::External => &self.external.model,
        }
    }
}
