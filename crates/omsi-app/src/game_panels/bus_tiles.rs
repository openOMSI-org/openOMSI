//! The quick menu's page of the bus's own switches: what a gamepad has no button left for.

use crate::App;
use omsi_sim::startup;

const WIPERS: &str = "kw_wipermode_up";
const BATTERY: &str = "cp_batterietrennschalter_toggle";
const HEADLIGHTS: &str = "kw_scheinwerfer_toggle";
const HIGH_BEAM: &str = "kw_fernlicht_toggle";

/// What a kneeling bus has set, whatever its scripts call it.
const KNEELING: &[&str] = &[
    "bremse_kneeling",
    "vdv_kneel",
    "ecas_kneel",
    "kneel_allowed",
    "kneeling",
    "cp_kneeling_mode",
    "podium_dashbutton_kneeling_req",
    "buskneeling",
];

/// The trigger that kneels the bus or raises it again, whatever its scripts call it: of a
/// button for each way the one that fits `kneeling`, none when that is not known.
fn kneel<'a>(
    triggers: impl IntoIterator<Item = &'a String>,
    kneeling: Option<bool>,
) -> Option<&'a String> {
    let (mut down, mut up, mut both) = (Vec::new(), Vec::new(), Vec::new());
    for t in triggers {
        let Some((_, way)) = t.rsplit_once("kneel") else {
            continue;
        };
        if t.contains("auto") || t.ends_with("_off") || t.ends_with("_drag") {
            continue;
        }
        if way.contains("down") || way.contains("dn") || way.ends_with("toggleon") {
            down.push(t);
        } else if way.contains("up") || way.ends_with("toggleoff") {
            up.push(t);
        } else {
            both.push(t);
        }
    }
    let first = |names: Vec<&'a String>| {
        names
            .into_iter()
            .min_by_key(|t| (!t.ends_with("toggle"), t.len(), *t))
    };
    let (down, up, both) = (first(down), first(up), first(both));
    // the pair goes first: beside it, `cp_kneeling_toggle` often moves a switch no script reads
    match (down, up, kneeling) {
        (Some(_), Some(up), Some(true)) => Some(up),
        (Some(down), Some(_), Some(false)) => Some(down),
        (Some(down), None, _) => both.or(Some(down)),
        _ => both,
    }
}

fn kneeling(v: &omsi_sim::VehicleInstance) -> Option<bool> {
    let mut known = KNEELING.iter().filter_map(|n| v.var(n)).peekable();
    known.peek().is_some().then(|| known.any(|x| x > 0.5))
}

fn kneel_trigger(v: &omsi_sim::VehicleInstance) -> Option<String> {
    const SWITCH: &str = "cp_kneeling_switch";
    // the O530's pair is named the wrong way round, its switch goes both ways
    if v.has_trigger(SWITCH) && v.var("kneel_locked").is_none() {
        return Some(SWITCH.into());
    }
    kneel(v.ty.program.triggers.keys(), kneeling(v)).cloned()
}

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
            kneeling(v) == Some(true) || on(&["cp_kneeling_sw"]),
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
