//! Every setting chosen for the player: from what the computer has and was measured to do
//! (`openomsi --probe`), and from what the player wants of the game.

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::path::Path;

use crate::{data_dir, get_settings, graphics_presets, optimise, save_settings};

mod drives;
mod model;
mod style;

pub use model::Computer;
use model::{RUNGS, Rung, UPSCALERS};

const PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));
const BACKUP: &str = "settings-before-auto-setup.json";
const COMPUTER: &str = "auto-setup-computer.json";
const DUTY: &str = "launcher-duty.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Beautiful,
    #[default]
    Balanced,
    Smooth,
}

pub const LOOKS: [(&str, &str); 3] = [
    ("beautiful", "Beautiful"),
    ("balanced", "Balanced"),
    ("smooth", "Smooth"),
];

/// What the player answered. `drive` and `style` left out: those settings stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wishes {
    pub look: Look,
    pub drive: Option<style::Drive>,
    pub style: Option<style::Style>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub key: String,
    pub from: Value,
    pub to: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    /// The quality preset it comes from.
    pub preset: &'static str,
    /// The frame rate expected on this screen, None where nothing was measured.
    pub fps: Option<u32>,
    pub target: u32,
    pub changes: Vec<Change>,
}

impl Look {
    fn target(self, refresh: Option<f64>, phone: bool) -> u32 {
        let screen = refresh.filter(|r| *r >= 30.0).unwrap_or(60.0).round() as u32;
        match self {
            Look::Beautiful => 45.min(screen),
            Look::Balanced => 60.min(screen),
            Look::Smooth if phone => 60.min(screen),
            Look::Smooth => screen.min(100),
        }
    }

    /// The frame rate under which the game lightens the picture by itself during a drive.
    fn floor(self) -> u32 {
        match self {
            Look::Beautiful => 30,
            Look::Balanced => 45,
            Look::Smooth => 60,
        }
    }
}

pub fn plan(computer: &Computer, wishes: &Wishes, current: &Value) -> Plan {
    plan_on(computer, wishes, current, PHONE)
}

fn plan_on(computer: &Computer, wishes: &Wishes, current: &Value, phone: bool) -> Plan {
    let target = wishes.look.target(computer.refresh(), phone);
    let step = |upscaled: bool| {
        RUNGS.iter().rposition(|r| {
            (!r.ray_tracing || wishes.look == Look::Beautiful)
                && computer.fits(r)
                && computer.fps(r, phone, upscaled) >= f64::from(target) * r.headroom()
        })
    };
    let plain = step(false).unwrap_or(0);
    let upscaler = upscaler_to_set(current);
    // (from High up, one more step is not worth a softer picture, ray tracing aside)
    let worth = |i: usize| {
        i > plain && (matches!(RUNGS[plain].preset, "Low" | "Medium") || RUNGS[i].ray_tracing)
    };
    let better = upscaler.and_then(|_| step(true)).filter(|i| worth(*i));
    let rung = &RUNGS[better.unwrap_or(plain)];
    let mut to = settings_of(rung);
    if let Some(name) = upscaler {
        let chosen = if better.is_some() { name } else { "default" };
        to.insert("upscaler".into(), json!(chosen));
        if better.is_some() {
            to.insert("upscale_quality".into(), json!("quality"));
        }
    }
    to.insert("min_fps".into(), json!(wishes.look.floor()));
    to.insert("auto_lighten".into(), json!(true));
    if phone {
        to.insert("max_fps".into(), json!(60));
        to.insert("mirror_refresh".into(), json!("eco"));
        to.remove("max_obj_dist");
        to.remove("view_distance");
    } else {
        to.insert("vsync".into(), json!(true));
        to.insert("max_fps".into(), json!(0));
        if computer.cores.is_some_and(|n| n >= 4) {
            to.insert("sim_thread".into(), json!(true));
        }
    }
    for (key, most) in computer.crowd(rung, target) {
        if style::number(current, key).is_none_or(|now| now > most) {
            to.insert(key.into(), json!(most));
        }
    }
    if let Some(drive) = wishes.drive {
        to.extend(drive.settings());
    }
    if let Some(s) = wishes.style {
        to.extend(s.settings());
    }
    let changes = to
        .into_iter()
        .filter_map(|(key, to)| {
            let from = current.get(&key).cloned().unwrap_or(Value::Null);
            (!same(&from, &to)).then_some(Change { key, from, to })
        })
        .collect();
    let measured = computer.gpu_speed.is_some();
    let most = computer.refresh().unwrap_or(60.0);
    Plan {
        preset: rung.preset,
        fps: measured.then(|| {
            computer
                .fps(rung, phone, better.is_some())
                .min(most)
                .round() as u32
        }),
        target,
        changes,
    }
}

/// The upscaler the setup may turn on or off: one this computer has, unless the player chose
/// another or plays where none runs (VR, three screens).
fn upscaler_to_set(current: &Value) -> Option<&'static str> {
    let on = |key: &str| current[key].as_bool().unwrap_or(false);
    let now = current["upscaler"].as_str().unwrap_or("default");
    let have = current["temporal_upscalers"].as_array()?;
    UPSCALERS
        .into_iter()
        .find(|u| have.iter().any(|h| h == u))
        .filter(|u| (now == "default" || now == *u) && !on("vr") && !on("triple_screen"))
}

fn settings_of(rung: &Rung) -> Map<String, Value> {
    let mut to = graphics_presets()
        .into_iter()
        .find(|(name, _)| *name == rung.preset)
        .and_then(|(_, v)| v.as_object().cloned())
        .unwrap_or_default();
    to.extend((rung.patch)().as_object().cloned().unwrap_or_default());
    to
}

/// 4 and "4", 0.75 and "0.75" say the same.
fn same(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    };
    a == b
        || number(a)
            .zip(number(b))
            .is_some_and(|(x, y)| (x - y).abs() < 1e-6)
}

fn read(dir: &Path, name: &str) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(name)).ok()?).ok()
}

fn write(dir: &Path, name: &str, v: &Value) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    omsi_cfg::write_whole(&dir.join(name), serde_json::to_string_pretty(v)?.as_bytes())?;
    Ok(())
}

/// Set up twice, a setting keeps the player's own value from before the first time, unless it
/// was changed by hand since.
fn apply_in(dir: &Path, wishes: &Wishes, plan: &Plan, settings: &mut Value) -> Result<()> {
    let mut own = optimise::without_its_changes(dir, settings);
    if let Some(last) = read(dir, BACKUP) {
        for (key, was) in last["before"].as_object().into_iter().flatten() {
            if same(&own[key], &last["set"][key]) {
                own[key] = was.clone();
            }
        }
    }
    for c in &plan.changes {
        settings[&c.key] = c.to.clone();
    }
    let mut before = own.as_object().cloned().unwrap_or_default();
    before.retain(|key, was| settings[key.as_str()] != *was);
    let set: Map<_, _> = before
        .keys()
        .map(|key| (key.clone(), settings[key].clone()))
        .collect();
    let kept = json!({
        "wishes": wishes,
        "preset": plan.preset,
        "target": plan.target,
        "before": before,
        "set": set,
    });
    write(dir, BACKUP, &kept)
}

/// Save the plan's settings (what they replace first) and have the next drive check them
/// against the real frame rate.
pub fn apply(wishes: &Wishes) -> Result<Value> {
    game_closed()?;
    let computer = computer().unwrap_or_default();
    let mut settings = get_settings()?;
    let plan = plan(&computer, wishes, &settings);
    apply_in(&data_dir(), wishes, &plan, &mut settings)?;
    save_settings(&settings)?;
    // (its older backup would come back over this setup)
    optimise::forget();
    optimise::arm(plan.target)?;
    get_settings()
}

fn game_closed() -> Result<()> {
    if optimise::running() {
        return Err(anyhow!(crate::i18n::tr(
            "Close the game first: it is optimising the settings."
        )));
    }
    Ok(())
}

fn undo_in(dir: &Path, settings: &mut Value) -> bool {
    let Some(before) = read(dir, BACKUP).and_then(|b| b.get("before")?.as_object().cloned()) else {
        return false;
    };
    for (key, was) in before {
        if !was.is_null() {
            settings[key] = was;
        }
    }
    true
}

/// The settings from before the setup, what the drives after it adjusted included.
pub fn undo() -> Result<Value> {
    game_closed()?;
    let mut settings = get_settings()?;
    optimise::restore_into(&mut settings);
    if !undo_in(&data_dir(), &mut settings) {
        return Err(anyhow!(crate::i18n::tr(
            "No settings were saved before an optimisation."
        )));
    }
    save_settings(&settings)?;
    optimise::forget();
    let _ = std::fs::remove_file(data_dir().join(BACKUP));
    get_settings()
}

/// What was measured, corrected with the player's own drives.
pub fn computer() -> Option<Computer> {
    let mut found = serde_json::from_value(read(&data_dir(), COMPUTER)?).ok()?;
    drives::learn(&mut found, &optimise::history(), PHONE);
    Some(found)
}

pub fn save_computer(found: &Value) -> Result<()> {
    write(&data_dir(), COMPUTER, found)
}

fn new_player() -> bool {
    !data_dir().join("sessions").exists() && !crate::cache_dir().join("load-times.json").exists()
}

/// The duty remembered between launches. A new player's first bus stands ready to drive.
pub fn remembered_duty() -> Value {
    duty_in(&data_dir(), new_player())
}

fn duty_in(dir: &Path, new_player: bool) -> Value {
    if new_player && !dir.join(DUTY).exists() {
        return json!({ "autostart": true });
    }
    read(dir, DUTY).unwrap_or(json!({}))
}

pub fn status() -> Value {
    let done = read(&data_dir(), BACKUP);
    let part = |k: &str| done.as_ref().and_then(|d| d.get(k)).cloned();
    json!({
        "computer": read(&data_dir(), COMPUTER),
        "done": done.is_some(),
        "new_player": new_player(),
        "wishes": part("wishes"),
        "preset": part("preset"),
        "target": part("target"),
    })
}

#[cfg(test)]
mod tests;
