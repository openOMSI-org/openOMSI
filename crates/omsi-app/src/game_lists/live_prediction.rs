//! Option handlers for the live timetable prediction Gameplay settings.

use crate::App;

pub(super) fn set_enabled(app: &mut App, on: bool, bit: String) -> Option<(&'static str, String)> {
    app.settings.live_timetable_prediction = on;
    if let Some(nav) = app.menus.navigator.as_mut() {
        nav.set_live_prediction(on);
    }
    Some(("live_timetable_prediction", bit))
}

pub(super) fn set_max_speed(app: &mut App, v: f32) -> Option<(&'static str, String)> {
    app.settings.live_prediction_max_speed_kmh = v.clamp(40.0, 160.0);
    if let Some(nav) = app.menus.navigator.as_mut() {
        nav.set_live_prediction_max_speed_kmh(app.settings.live_prediction_max_speed_kmh);
    }
    Some((
        "live_prediction_max_speed_kmh",
        app.settings.live_prediction_max_speed_kmh.to_string(),
    ))
}
