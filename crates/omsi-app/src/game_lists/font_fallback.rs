//! The local, per-vehicle choice for a missing display font.

use super::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn path() -> Option<PathBuf> {
    crate::lan::data_dir().map(|d| d.join("bus-fonts.json"))
}

fn key(bus: &Path) -> String {
    bus.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn read() -> BTreeMap<String, String> {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn saved_font(bus: &Path) -> Option<String> {
    read().remove(&key(bus))
}

fn remember(bus: &Path, font: Option<&str>) {
    let Some(path) = path() else { return };
    let mut entries = read();
    let key = key(bus);
    match font {
        Some(name) => {
            entries.insert(key, name.to_owned());
        }
        None => {
            entries.remove(&key);
        }
    }
    if let Ok(json) = serde_json::to_vec_pretty(&entries) {
        if let Err(e) = omsi_cfg::write_whole(&path, &json) {
            log::warn!("cannot save bus font replacement: {e}");
        }
    }
}

pub(super) fn choices(app: &App, current: &mut Option<usize>) -> Option<Vec<(String, String)>> {
    if app.net.lan.is_some() {
        return None;
    }
    let v = &app.player.as_ref()?.vehicle;
    let lib = v.host.font_lib.as_ref()?;
    let names = lib.lock().available_names();
    let selected = v.host.font_fallback.as_deref();
    let mut items = vec![(
        omsi_ui::tr("Original").into_owned(),
        "bus_font_fallback ".into(),
    )];
    *current = Some(0);
    for name in names {
        if selected.is_some_and(|s| s.eq_ignore_ascii_case(&name)) {
            *current = Some(items.len());
        }
        items.push((name.clone(), format!("bus_font_fallback {name}")));
    }
    Some(items)
}

pub(super) fn apply(app: &mut App, name: &str) {
    if app.net.lan.is_some() {
        return;
    }
    let Some(p) = app.player.as_mut() else { return };
    let name = name.trim();
    let fallback = (!name.is_empty()).then(|| name.to_owned());
    if p.vehicle.set_font_fallback(fallback.clone()) {
        remember(&p.vehicle.ty.def.path, fallback.as_deref());
        app.menus.list_dirty = true;
        app.service_msg = Some((
            "Font replacement applied. Reload this vehicle if its display stays blank.".into(),
            8.0,
        ));
    } else {
        log::warn!("bus font replacement not available: {name}");
    }
}

pub(super) fn refresh(app: &mut App) {
    if app.net.lan.is_some() {
        return;
    }
    if let Some(lib) = app
        .player
        .as_ref()
        .and_then(|p| p.vehicle.host.font_lib.as_ref())
    {
        lib.lock().refresh_index();
        app.menus.list_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_choice_is_keyed_by_vehicle_path() {
        assert_eq!(
            key(Path::new("Vehicles\\Bus\\MODEL.bus")),
            "vehicles/bus/model.bus"
        );
        assert_ne!(
            key(Path::new("Vehicles/A/main.bus")),
            key(Path::new("Vehicles/B/main.bus"))
        );
    }
}
