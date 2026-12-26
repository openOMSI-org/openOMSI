use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What `openomsi --probe` found; what it could not tell is left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Computer {
    pub gpu: Option<String>,
    pub gpu_kind: Option<String>,
    pub vram_mb: Option<u64>,
    pub ram_mb: Option<u64>,
    pub cores: Option<usize>,
    /// Millions of lit pixels a millisecond.
    pub gpu_speed: Option<f64>,
    pub cpu_speed: Option<f64>,
    pub ray_tracing: bool,
    pub screen: Option<Screen>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub refresh: Option<f64>,
}

/// A step of quality and what a frame of it costs, measured in Berlin-Spandau by day with
/// traffic and passengers: millions of the probe's pixels, for the frame itself and for each
/// million pixels of the screen, and rounds of the probe's processor work.
pub(super) struct Rung {
    pub preset: &'static str,
    pub patch: fn() -> Value,
    pub gpu: f64,
    pub gpu_per_mpix: f64,
    pub cpu: f64,
    pub vram_mb: u64,
    pub ray_tracing: bool,
}

pub(super) const RUNGS: [Rung; 9] = [
    Rung {
        preset: "Low",
        patch: || json!({ "render_scale": "0.5" }),
        gpu: 0.23,
        gpu_per_mpix: 0.72,
        cpu: 42_000.0,
        vram_mb: 0,
        ray_tracing: false,
    },
    Rung {
        preset: "Low",
        patch: || json!({}),
        gpu: 0.23,
        gpu_per_mpix: 1.36,
        cpu: 42_000.0,
        vram_mb: 0,
        ray_tracing: false,
    },
    Rung {
        preset: "Low",
        patch: || {
            json!({
                "anisotropy": 8, "msaa": 2, "render_scale": "auto", "detailed_trees": true, "windy_trees": true,
                "view_distance": "auto", "max_obj_dist": "auto", "min_obj_size": 0.013, "mirror_size": 256,
                "rain_quality": "medium",
            })
        },
        gpu: 0.44,
        gpu_per_mpix: 2.59,
        cpu: 43_000.0,
        vram_mb: 0,
        ray_tracing: false,
    },
    Rung {
        preset: "Medium",
        patch: || {
            json!({
                "msaa": 1, "shadow_size": 1024, "ssao": false, "detail_textures": false,
                "mirror_refresh": "eco", "rain_quality": "medium", "puddles": "low",
            })
        },
        gpu: 1.12,
        gpu_per_mpix: 3.3,
        cpu: 53_000.0,
        vram_mb: 0,
        ray_tracing: false,
    },
    Rung {
        preset: "Medium",
        patch: || json!({}),
        gpu: 1.45,
        gpu_per_mpix: 3.63,
        cpu: 71_000.0,
        vram_mb: 1500,
        ray_tracing: false,
    },
    Rung {
        preset: "High",
        patch: || json!({}),
        gpu: 1.85,
        gpu_per_mpix: 5.4,
        cpu: 80_000.0,
        vram_mb: 3000,
        ray_tracing: false,
    },
    Rung {
        preset: "Extra",
        patch: || json!({}),
        gpu: 1.9,
        gpu_per_mpix: 6.9,
        cpu: 91_000.0,
        vram_mb: 4000,
        ray_tracing: false,
    },
    Rung {
        preset: "Max",
        patch: || json!({}),
        gpu: 2.5,
        gpu_per_mpix: 9.0,
        cpu: 107_000.0,
        vram_mb: 7000,
        ray_tracing: false,
    },
    Rung {
        preset: "Ultra",
        patch: || json!({}),
        gpu: 18.0,
        gpu_per_mpix: 10.0,
        cpu: 110_000.0,
        vram_mb: 8000,
        ray_tracing: true,
    },
];

/// The upscalers whose cost was measured, at their *Quality*: two thirds of the picture each way
/// are drawn, and the upscaler's own work comes for each million pixels of the screen.
pub(super) const UPSCALERS: [&str; 2] = ["fsr3", "metalfx"];
const UPSCALED_SHARE: f64 = 4.0 / 9.0;
/// Integrated Radeon with FSR 3; then RX 7900 XT with FSR 3 and Apple M3 with MetalFX.
const UPSCALING_INTEGRATED: f64 = 1.5;
const UPSCALING: f64 = 2.7;
/// With an upscaler the game starts on DirectX 12, where a Radeon card draws slower than on the
/// Vulkan it has without one.
const RADEON_ON_DX12: f64 = 0.8;

impl Rung {
    /// `upscaling`: the upscaler's work for a million pixels, where one is on.
    pub(super) fn gpu_work(&self, mpix: f64, upscaling: Option<f64>) -> f64 {
        let per_mpix = upscaling.map_or(self.gpu_per_mpix, |work| {
            self.gpu_per_mpix * UPSCALED_SHARE + work
        });
        self.gpu + per_mpix * mpix
    }

    /// What rain, night and a denser place take: half as much again in Enhanced's rain.
    pub(super) fn headroom(&self) -> f64 {
        match self.preset {
            "Low" | "Medium" => 1.3,
            _ => 1.6,
        }
    }
}

/// What a heavy map asks of the processor beside Spandau.
pub(super) const HEAVY_MAP: f64 = 3.0;
const REFERENCE_CPU: f64 = 55_000.0;

impl Computer {
    pub(super) fn refresh(&self) -> Option<f64> {
        self.screen.and_then(|s| s.refresh)
    }

    fn integrated(&self) -> bool {
        self.gpu_kind.as_deref() != Some("discrete")
    }

    /// The probe's figure, or a cautious one for the kind of chip when it could not measure.
    fn gpu_speed(&self) -> f64 {
        self.gpu_speed.filter(|s| *s > 0.0).unwrap_or_else(|| {
            match (self.gpu_kind.as_deref(), self.vram_mb) {
                (Some("software"), _) => 0.01,
                (Some("discrete"), Some(mb)) => mb as f64 / 4_000.0,
                (Some("discrete"), None) => 1.0,
                _ => 0.25,
            }
        })
    }

    /// The pixels the game draws on that screen: its automatic render scale stops at 2.8
    /// millions on an Apple computer and a phone, 8.4 elsewhere.
    fn mpix(&self, phone: bool) -> f64 {
        let most = if phone || cfg!(target_vendor = "apple") {
            2.8
        } else {
            8.4
        };
        let screen = self
            .screen
            .map_or(2.1, |s| f64::from(s.width) * f64::from(s.height) / 1e6);
        screen.clamp(0.5, most)
    }

    fn named(&self, name: &str) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.contains(name))
    }

    pub(super) fn upscaling(&self) -> f64 {
        if self.integrated() && !self.named("Apple") {
            UPSCALING_INTEGRATED
        } else {
            UPSCALING
        }
    }

    /// Tile-based chips draw the probe's plain layers faster than they draw a street.
    pub(super) fn street_share(&self, phone: bool, upscaled: bool) -> f64 {
        if phone || self.named("Apple") {
            0.65
        } else if upscaled && self.named("Radeon") && !self.integrated() {
            RADEON_ON_DX12
        } else {
            1.0
        }
    }

    pub(super) fn fps(&self, rung: &Rung, phone: bool, upscaled: bool) -> f64 {
        let speed = self.gpu_speed() * self.street_share(phone, upscaled);
        let upscaling = upscaled.then(|| self.upscaling());
        let gpu = rung.gpu_work(self.mpix(phone), upscaling) / speed;
        1e3 / gpu.max(self.cpu_ms(rung))
    }

    fn cpu_ms(&self, rung: &Rung) -> f64 {
        HEAVY_MAP * rung.cpu
            / self
                .cpu_speed
                .filter(|s| *s > 0.0)
                .unwrap_or(REFERENCE_CPU / 2.0)
    }

    /// The most traffic (%) and people for a processor too slow for that step at the
    /// frame rate aimed at.
    pub(super) fn crowd(&self, rung: &Rung, target: u32) -> Vec<(&'static str, f64)> {
        let short = self.cpu_ms(rung) * f64::from(target) / 1e3;
        if short <= 1.0 {
            return Vec::new();
        }
        let less = if short > 1.5 { 50.0 } else { 75.0 };
        vec![("ai_unsched_factor", less), ("ai_max_humans", 2.0 * less)]
    }

    /// Its memory holds what that step loads.
    pub(super) fn fits(&self, rung: &Rung) -> bool {
        let shared = self.integrated();
        let memory = if shared {
            self.ram_mb.map(|mb| mb / 3)
        } else {
            self.vram_mb
        };
        memory.is_none_or(|mb| mb >= rung.vram_mb) && (self.ray_tracing || !rung.ray_tracing)
    }
}
