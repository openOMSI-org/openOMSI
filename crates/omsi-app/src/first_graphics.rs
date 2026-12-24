use std::path::Path;

const IMPORTED_FROM_OMSI: [&str; 6] = [
    "min_obj_size",
    "object_complexity",
    "max_obj_dist",
    "anisotropy",
    "mirror_size",
    "mirror_refresh",
];

pub(crate) fn choose(app: &mut crate::App) -> Option<&'static str> {
    let path = crate::settings::Settings::path()?;
    if cfg!(any(target_os = "android", target_os = "ios"))
        || !first_start(path.parent()?)
        || omsi_cfg::flags::OMSI_GRAPHICS.is_set()
    {
        return None;
    }
    let adapters = pollster::block_on(
        app.gfx
            .instance
            .as_ref()?
            .enumerate_adapters(wgpu::Backends::all()),
    );
    let best = adapters
        .iter()
        .min_by_key(|a| rank(a.get_info().device_type))?;
    let info = best.get_info();
    let preset = pick(
        info.device_type,
        omsi_render::card_vram_mb(best),
        &info.name,
    );
    let (_, values) = omsi_launcher_lib::graphics_presets()
        .into_iter()
        .find(|(n, _)| *n == preset)?;
    let mut v = omsi_launcher_lib::get_settings().ok()?;
    merge(&mut v, &values);
    omsi_launcher_lib::save_settings(&v).ok()?;
    take(app, crate::settings::Settings::load());
    log::info!(
        "first start: graphics preset {preset} for {} ({:?})",
        info.name,
        info.device_type
    );
    Some(preset)
}

fn first_start(dir: &Path) -> bool {
    ["settings.cfg", "sessions", "cache/load-times.json"]
        .iter()
        .all(|f| !dir.join(f).exists())
}

fn merge(v: &mut serde_json::Value, preset: &serde_json::Value) {
    let imported = v
        .get("imported_from_omsi")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    if let (Some(dst), Some(src)) = (v.as_object_mut(), preset.as_object()) {
        for (k, x) in src {
            if !(imported && IMPORTED_FROM_OMSI.contains(&k.as_str())) {
                dst.insert(k.clone(), x.clone());
            }
        }
    }
}

fn take(app: &mut crate::App, settings: crate::settings::Settings) {
    app.settings = settings;
    app.args.session_settings =
        crate::startup::SessionSettings::for_session(&app.settings, &app.args);
    app.session.sky.look = app.args.session_settings;
    app.session.spray.graphics = app.args.session_settings.graphics();
}

fn rank(t: wgpu::DeviceType) -> u8 {
    match t {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 3,
    }
}

fn pick(kind: wgpu::DeviceType, vram_mb: Option<u64>, name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    match kind {
        wgpu::DeviceType::Cpu | wgpu::DeviceType::VirtualGpu => "Low",
        _ if name.contains("apple") => "High",
        _ if name.contains("intel") && (name.contains("hd graphics") || name.contains("uhd")) => {
            "Low"
        }
        wgpu::DeviceType::IntegratedGpu => "Medium",
        _ => match vram_mb {
            Some(m) if m >= 10_000 => "Extra",
            Some(m) if m >= 6_000 => "High",
            Some(m) if m < 3_000 => "Low",
            _ => "Medium",
        },
    }
}

#[cfg(test)]
#[path = "first_graphics_tests.rs"]
mod tests;
