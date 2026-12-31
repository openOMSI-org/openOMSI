use super::model::{Computer, HEAVY_MAP, RUNGS, Rung, UPSCALERS};
use super::{same, settings_of};
use crate::optimise::history::{Session, Slice, Weather};
use serde_json::{Value, json};

const LONG_ENOUGH_S: f32 = 60.0;

/// Corrects the measured speeds with the player's own drives of the last days.
pub(super) fn learn(computer: &mut Computer, drives: &[Session], phone: bool) {
    let (mut gpu, mut cpu) = (Vec::new(), Vec::new());
    for d in drives {
        let Some(rung) = RUNGS.iter().find(|r| draws_alike(r, &d.settings)) else {
            continue;
        };
        let Some(day) = d.situations.iter().find(|s| dry_day(s)) else {
            continue;
        };
        let fps = f64::from(day.fps);
        if fps > 0.9 * most_fps(d) {
            continue;
        }
        if day.gpu_bound >= 0.7 {
            let upscaled = d.settings["upscaler"] != "default";
            let scale = if upscaled || fixed_scale(rung) {
                1.0
            } else {
                f64::from(d.render_scale)
            };
            let mpix = f64::from(d.width) * f64::from(d.height) * scale * scale / 1e6;
            let work = rung.gpu_work(mpix, upscaled.then(|| computer.upscaling()));
            gpu.push(work * fps / 1e3 / computer.street_share(phone));
        } else if day.gpu_bound <= 0.3 {
            cpu.push(HEAVY_MAP * rung.cpu * fps / 1e3);
        }
    }
    computer.gpu_speed = corrected(computer.gpu_speed, gpu);
    computer.cpu_speed = corrected(computer.cpu_speed, cpu);
    computer.ray_tracing &= !drives.iter().any(|d| d.incidents.device_lost);
}

/// The drives' median, unless it is so far off that they were driven on another computer.
fn corrected(measured: Option<f64>, mut drives: Vec<f64>) -> Option<f64> {
    drives.sort_by(f64::total_cmp);
    let real = drives.get(drives.len() / 2).copied();
    real.filter(|r| measured.is_none_or(|m| (0.33..=2.0).contains(&(r / m))))
        .or(measured)
}

fn dry_day(s: &Slice) -> bool {
    s.situation.weather == Weather::Clear && !s.situation.night && s.seconds >= LONG_ENOUGH_S
}

fn most_fps(d: &Session) -> f64 {
    let limit = d.settings["max_fps"].as_f64().filter(|n| *n > 0.0);
    let screen = d.refresh.map(f64::from);
    limit
        .into_iter()
        .chain(screen.filter(|_| same(&d.settings["vsync"], &json!(true))))
        .fold(f64::MAX, f64::min)
}

fn fixed_scale(rung: &Rung) -> bool {
    settings_of(rung)["render_scale"] != "auto"
}

/// The settings that make up nearly all of a picture's cost.
fn draws_alike(rung: &Rung, settings: &Value) -> bool {
    let of = settings_of(rung);
    let upscaled = UPSCALERS.iter().any(|u| settings["upscaler"] == *u)
        && settings["upscale_quality"] == "quality";
    (upscaled || settings["upscaler"] == "default")
        && settings["frame_generation"] == "off"
        && crate::optimise::taa_chosen(&of.clone().into()) == crate::optimise::taa_chosen(settings)
        && [
            "graphics",
            "msaa",
            "shadows",
            "light_shadows",
            "ray_tracing",
            "render_scale",
        ]
        .iter()
        .all(|k| of.get(*k).is_some_and(|v| same(v, &settings[*k])))
}
