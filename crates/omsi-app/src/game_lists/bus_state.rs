//! The bus made ready by hand from the vehicle menu (#3452): the cabin's and the coolant's
//! temperature and the air pressure, set to a value the scripts carry on from. The bus's own
//! state, never a preference: nothing goes into the settings file.

use crate::App;

/// The value the slider `verb` shows: none where the bus has no such thing.
pub(super) fn now(app: &App, verb: &str) -> Option<f32> {
    let v = &app.player.as_ref()?.vehicle;
    match verb {
        "veh_cabin" => v.cabin_temperature(),
        "veh_coolant" => v.coolant_temperature(),
        "veh_air" => v.air_pressure_bar(),
        _ => None,
    }
}

/// Set the bus's value of the slider `verb` (not on a server, whose bus is the host's).
/// Nothing for the settings file (as `option_set` answers).
pub(super) fn set(app: &mut App, verb: &str, value: f32) -> Option<(&'static str, String)> {
    if crate::input_script::on_server(&app.args) {
        return None;
    }
    let p = app.player.as_mut()?;
    match verb {
        "veh_cabin" => p.vehicle.set_cabin_temperature(value),
        "veh_coolant" => {
            p.vehicle.set_coolant_temperature(value);
        }
        "veh_air" => {
            p.vehicle.set_air_pressure_bar(value);
        }
        _ => {}
    }
    None
}
