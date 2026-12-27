//! The head tracking options.

use super::*;

pub(super) fn set_head_tracking_option(
    app: &mut App,
    verb: &str,
    v: f32,
) -> Option<(&'static str, String)> {
    let s = &mut app.settings;
    let (key, to) = if verb == "head_tracking_smoothing" {
        ("head_tracking_smoothing", &mut s.head_tracking_smoothing)
    } else {
        ("head_tracking_dead_zone", &mut s.head_tracking_dead_zone)
    };
    *to = omsi_launcher_lib::head_tracking_value(key, Some(v as f64)) as f32;
    Some((key, to.to_string()))
}

pub(super) fn toggle_head_tracking_invert(
    app: &mut App,
    id: &str,
    on: bool,
    bit: String,
) -> Option<(&'static str, String)> {
    let (key, field) = match id {
        "head_tracking_invert_yaw" => (
            "head_tracking_invert_yaw",
            &mut app.settings.head_tracking_invert_yaw,
        ),
        "head_tracking_invert_pitch" => (
            "head_tracking_invert_pitch",
            &mut app.settings.head_tracking_invert_pitch,
        ),
        "head_tracking_invert_roll" => (
            "head_tracking_invert_roll",
            &mut app.settings.head_tracking_invert_roll,
        ),
        "head_tracking_invert_x" => (
            "head_tracking_invert_x",
            &mut app.settings.head_tracking_invert_x,
        ),
        "head_tracking_invert_y" => (
            "head_tracking_invert_y",
            &mut app.settings.head_tracking_invert_y,
        ),
        "head_tracking_invert_z" => (
            "head_tracking_invert_z",
            &mut app.settings.head_tracking_invert_z,
        ),
        _ => return None,
    };
    *field = on;
    Some((key, bit))
}
