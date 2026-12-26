use omsi_launcher_lib::auto_setup;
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
    let mut found = omsi_probe::measure(&crate::startup::graphics_instance());
    if let Some(m) = app.window.as_ref().and_then(|w| w.current_monitor()) {
        found["screen"] = omsi_probe::screen_of(&m);
    }
    auto_setup::save_computer(&found).ok()?;
    let computer = auto_setup::computer()?;
    let mut v = omsi_launcher_lib::get_settings().ok()?;
    // (an upscaler, still experimental, is for who asks for the setup)
    let mut plain = v.clone();
    plain["temporal_upscalers"] = serde_json::json!([]);
    let plan = auto_setup::plan(&computer, &auto_setup::Wishes::default(), &plain);
    merge(&mut v, &plan.changes);
    omsi_launcher_lib::save_settings(&v).ok()?;
    take(app, crate::settings::Settings::load());
    log::info!("first start: graphics preset {} for {found}", plan.preset);
    Some(plan.preset)
}

fn first_start(dir: &Path) -> bool {
    ["settings.cfg", "sessions", "cache/load-times.json"]
        .iter()
        .all(|f| !dir.join(f).exists())
}

fn merge(v: &mut serde_json::Value, changes: &[auto_setup::Change]) {
    let imported = v["imported_from_omsi"].as_bool().unwrap_or(false);
    for c in changes {
        if !(imported && IMPORTED_FROM_OMSI.contains(&c.key.as_str())) {
            v[c.key.as_str()] = c.to.clone();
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

#[cfg(test)]
#[path = "first_graphics_tests.rs"]
mod tests;
