//! What OMSI 2's own files say in the settings' keys: `options.cfg` and the option presets.

use super::words::mirror_refresh;
use crate::root;
use omsi_cfg::lang::language_code;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What the player's own OMSI 2 remembers in its `options.cfg`: the settings in the
/// launcher's keys, the map and the driver played last.
pub struct OmsiOptions {
    pub settings: Value,
    /// `maps/<name>/global.cfg`, as the launcher names maps.
    pub last_map: Option<String>,
    /// The personnel file's name without `.odr`.
    pub last_driver: Option<String>,
}

/// Read the original's `options.cfg` (never written: the game keeps its own settings).
pub fn omsi_options(root: &Path) -> Option<OmsiOptions> {
    let o = omsi_content::options::Options::load(&root.join("options.cfg")).ok()?;
    let mut v = json!({});
    let num = |k: &str| {
        o.str(k)
            .and_then(|x| x.trim().replace(',', ".").parse::<f64>().ok())
            .filter(|x| x.is_finite())
    };
    // (not on a phone: the PC's OMSI caps at 30, and a phone played at 30 frames)
    if let Some(x) = num("maxfps").filter(|_| !cfg!(any(target_os = "android", target_os = "ios")))
    {
        v["max_fps"] = json!(x.max(0.0) as i64);
    }
    if let Some(x) = num("performance_minobjsize") {
        v["min_obj_size"] = json!(x.clamp(0.0, 0.2));
    }
    // (two limits there, of the object files and of the map's records; one here: the one that
    // keeps more, so nothing the player saw goes missing)
    if let Some(x) = num("maxcomplexity") {
        let map = num("maxcomplexity_map").unwrap_or(0.0);
        v["object_complexity"] = json!(x.max(map).clamp(0.0, 3.0) as i64);
    }
    if let Some(x) = num("performance_maxobjdist") {
        v["max_obj_dist"] = json!((x.round() as i64).max(0).to_string());
    }
    if let Some(af) = o
        .values
        .get("texfilter")
        .and_then(|x| x.get(1))
        .and_then(|x| x.trim().parse::<i64>().ok())
    {
        v["anisotropy"] = json!(af.clamp(1, 16));
    }
    // (`texmemlimit`, OMSI's texture budget, is not taken: openOMSI's video memory bounds
    // everything on the card, and the stock 401 would leave it 401 MB)
    if let Some(x) = num("performance_refltexsize") {
        v["mirror_size"] = json!(1i64 << (x as i64).clamp(6, 11));
    }
    if let Some(x) = o.str("performance_realreflexions") {
        v["mirror_refresh"] = json!(mirror_refresh(x));
    }
    if let Some(x) = num("sound_vol_master") {
        v["volume"] = json!(x.clamp(0.0, 1.0));
    }
    if let Some(d) = o.str("sound_doppler") {
        v["doppler"] = json!(!d.trim().eq_ignore_ascii_case("off"));
    }
    // (Omsi.exe sets 100 before it reads the file, 0x82f4b4, and `StrToInt`s the line)
    v["sound_maxcount"] = json!(
        o.str("sound_maxcount")
            .and_then(|x| x.trim().parse::<i64>().ok())
            .unwrap_or(100)
    );
    if let Some(l) = o.str("language").filter(|l| !l.trim().is_empty()) {
        v["language"] = json!(language_code(l));
    }
    if let Some(x) = num("wear_lifespan") {
        v["maintenance"] = json!((x as i64).clamp(0, 4));
    }
    if let Some(x) = num("aiunschedfactor") {
        v["ai_unsched_factor"] = json!((x as i64).clamp(0, 300));
    }
    if let Some(x) = num("aimaxcountscheduled") {
        v["ai_max_scheduled"] = json!((x as i64).max(0));
    }
    // (the second line of [AIMaxCountRandom]: the people Omsi.exe makes)
    if let Some(x) = o
        .values
        .get("aimaxcountrandom")
        .and_then(|x| x.get(1))
        .and_then(|x| x.trim().parse::<i64>().ok())
    {
        v["ai_max_humans"] = json!(x.max(1));
    }
    if let Some(x) = num("aimaxcountparked") {
        v["ai_max_parked"] = json!((x as i64).max(0));
    }
    if let Some(x) = num("aipassfactor") {
        v["pax_density"] = json!((x / 100.0).clamp(0.0, 3.0));
    }
    // flags: present or not
    v["head_movement"] = json!(o.flag("driverview_moving"));
    v["driverview_smooth"] = json!(o.flag("driverview_smooth"));
    v["collision_vehicles"] = json!(!o.flag("no_collision_vehtoveh"));
    v["collision_objects"] = json!(!o.flag("no_collision"));
    v["driver"] = json!(o.flag("see_own_driver"));
    if o.flag("noautosave") {
        v["autosave"] = json!("off");
    }
    if let Some(x) = num("ticketselling") {
        v["boarding"] = json!(if x > 0.5 { "pay" } else { "auto" });
    }
    let file_stem = |p: &str| {
        Path::new(&p.replace('\\', "/"))
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
    };
    Some(OmsiOptions {
        settings: v,
        last_map: o
            .str("last_map")
            .map(|m| m.trim().replace('\\', "/"))
            .filter(|m| !m.is_empty()),
        last_driver: o
            .str("last_driver")
            .and_then(file_stem)
            .filter(|d| !d.is_empty()),
    })
}

/// OMSI's option presets (`option_presets/*.oop`): their names and what they say, in the
/// settings' own keys (maxFPS, performance_minObjSize/maxObjDist, texFilter, texmemlimit,
/// performance_reflTexSize).
pub fn option_presets() -> Vec<(String, Value)> {
    let Ok(r) = root() else { return Vec::new() };
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir(r.join("option_presets")) else {
        return out;
    };
    let mut files: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .map(|e| e.eq_ignore_ascii_case("oop"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    for f in files {
        let Ok(o) = omsi_content::options::Options::load(&f) else {
            continue;
        };
        let name = f
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut v = json!({});
        if !cfg!(any(target_os = "android", target_os = "ios")) {
            v["max_fps"] = json!(o.i32("maxfps", 0).max(0));
        }
        v["min_obj_size"] = json!(o.f32("performance_minobjsize", 0.013) as f64);
        v["max_obj_dist"] =
            json!((o.f32("performance_maxobjdist", 900.0).round() as i64).to_string());
        if let Some(af) = o
            .values
            .get("texfilter")
            .and_then(|x| x.get(1))
            .and_then(|x| x.parse::<i64>().ok())
        {
            v["anisotropy"] = json!(af.clamp(1, 16));
        }
        let refl = o.i32("performance_refltexsize", 8);
        v["mirror_size"] = json!(1i64 << refl.clamp(6, 11));
        if let Some(x) = o.str("performance_realreflexions") {
            v["mirror_refresh"] = json!(mirror_refresh(x));
        }
        out.push((name, v));
    }
    out
}
