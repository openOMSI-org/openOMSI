//! The quick menu's page of the bus's own switches: what a gamepad has no button left for.

use crate::App;
use omsi_sim::startup;

/// The trigger that kneels the bus, whatever its scripts call it.
fn kneel<'a>(triggers: impl IntoIterator<Item = &'a String>) -> Option<&'a String> {
    triggers
        .into_iter()
        .filter(|t| {
            let t = t.to_ascii_lowercase();
            t.contains("kneel") && !t.contains("auto") && !t.ends_with("_off")
        })
        .min_by_key(|t| (!t.to_ascii_lowercase().ends_with("toggle"), t.len(), *t))
}

/// Which tiles do nothing now, and which are lit.
pub(super) fn state(app: &App, off: &mut Vec<&'static str>, lit: &mut Vec<&'static str>) {
    let Some(p) = app
        .player
        .as_ref()
        .filter(|_| app.session.on_foot.is_none())
    else {
        let tiles = super::quick_menu::TILES.iter().map(|t| t.0);
        off.extend(tiles.filter(|id| id.starts_with("bus_")));
        return;
    };
    let v = &p.vehicle;
    let on = |names: &[&str]| names.iter().any(|n| v.var(n).is_some_and(|x| x > 0.5));
    let kneels = kneel(v.ty.program.triggers.keys()).is_some();
    for (id, works, is_on) in [
        ("bus_wipers", true, on(&["wiper_sw", "wiperrunning"])),
        ("bus_hazard", true, on(&["lights_sw_warnblinker"])),
        (
            "bus_stopbrake",
            v.door_release_trigger().is_some(),
            omsi_sim::input::is_stop_brake_interlocked(v),
        ),
        (
            "bus_kneel",
            kneels,
            on(&[
                "cp_kneeling_sw",
                "bremse_kneeling",
                "vdv_kneel",
                "ecas_kneel",
            ]),
        ),
        ("bus_battery", true, startup::power_on(v)),
        ("bus_engine", true, startup::engine_running(v)),
        (
            "bus_lights",
            true,
            on(&["lights_fern", "lights_abbl", "lights_main"]),
        ),
        ("bus_saloon", true, p.saloon_lamps_lit() > 0),
    ] {
        if !works {
            off.push(id);
        }
        if is_on {
            lit.push(id);
        }
    }
}

/// The tile `id` pressed; false when it is not one of the bus's.
pub(super) fn press(app: &mut App, id: &str) -> bool {
    let kneeling = |app: &App| {
        let p = app.player.as_ref()?;
        kneel(p.vehicle.ty.program.triggers.keys()).cloned()
    };
    let action = match id {
        "bus_wipers" => "kw_wipermode_up".to_string(),
        "bus_stopbrake" => "doors_release".to_string(),
        "bus_kneel" => kneeling(app).unwrap_or_default(),
        "bus_ticket" => "ticket_give".to_string(),
        "bus_battery" => "cp_batterietrennschalter_toggle".to_string(),
        "bus_lights" => "kw_scheinwerfer_toggle".to_string(),
        "bus_highbeam" => "kw_fernlicht_toggle".to_string(),
        "bus_hazard" => {
            app.blinker(3);
            return true;
        }
        "bus_engine" => {
            app.toggle_service();
            return true;
        }
        "bus_saloon" => {
            if let Some(p) = app.player.as_mut() {
                app.service_msg = Some((p.toggle_saloon_lights(), 3.0));
            }
            return true;
        }
        _ => return false,
    };
    if let Some(p) = app.player.as_mut() {
        let was = omsi_sim::input::is_stop_brake_interlocked(&p.vehicle);
        p.action(&action, true);
        p.action(&action, false);
        omsi_sim::input::maybe_release_held_brake(&p.vehicle, &mut p.axes, was);
    }
    true
}

#[cfg(test)]
#[path = "bus_tiles_tests.rs"]
mod tests;
