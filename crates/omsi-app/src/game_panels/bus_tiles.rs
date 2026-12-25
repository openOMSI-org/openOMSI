//! The quick menu's page of the bus's own switches: what a gamepad has no button left for.

use crate::App;
use omsi_sim::kneeling::{is_kneeling, kneel_trigger};
use omsi_sim::startup;

const WIPERS: &str = "kw_wipermode_up";
const BATTERY: &str = "cp_batterietrennschalter_toggle";
const HEADLIGHTS: &str = "kw_scheinwerfer_toggle";
const HIGH_BEAM: &str = "kw_fernlicht_toggle";

/// Whether the bus has the switch of `action`, as one trigger or as steps up and down.
fn has_switch(v: &omsi_sim::VehicleInstance, action: &str) -> bool {
    v.has_trigger(action)
        || action.strip_suffix("_toggle").is_some_and(|base| {
            v.has_trigger(&format!("{base}_up")) && v.has_trigger(&format!("{base}_down"))
        })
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
    for (id, works, is_on) in [
        (
            "bus_wipers",
            has_switch(v, WIPERS),
            on(&["wiper_sw", "wiperrunning"]),
        ),
        ("bus_hazard", true, on(&["lights_sw_warnblinker"])),
        (
            "bus_stopbrake",
            v.door_release_trigger().is_some(),
            omsi_sim::input::is_stop_brake_interlocked(v),
        ),
        (
            "bus_kneel",
            kneel_trigger(v).is_some(),
            is_kneeling(v) == Some(true) || on(&["cp_kneeling_sw"]),
        ),
        ("bus_battery", has_switch(v, BATTERY), startup::power_on(v)),
        ("bus_engine", true, startup::engine_running(v)),
        (
            "bus_lights",
            has_switch(v, HEADLIGHTS),
            on(&["lights_fern", "lights_abbl", "lights_main"]),
        ),
        (
            "bus_highbeam",
            has_switch(v, HIGH_BEAM),
            on(&["lights_fern"]),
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
    let action = match id {
        "bus_wipers" => {
            if let Some(p) = app.player.as_mut() {
                p.next_wiper_step();
            }
            return true;
        }
        "bus_stopbrake" => "doors_release".to_string(),
        "bus_kneel" => {
            if let Some(p) = app.player.as_mut() {
                let trigger = kneel_trigger(&p.vehicle);
                p.release_kneel();
                if let Some(t) = trigger {
                    p.press_kneel(t);
                }
            }
            return true;
        }
        "bus_ticket" => "ticket_give".to_string(),
        "bus_battery" => BATTERY.to_string(),
        "bus_lights" => HEADLIGHTS.to_string(),
        "bus_highbeam" => HIGH_BEAM.to_string(),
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
