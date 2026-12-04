// Built-in steering profiles. These are gameplay tuning choices, not vehicle-specific
// factory specifications. Profile 5 is a read-only indication of custom slider values.
pub(super) fn tag_preset_value(rb: &omsi_sim::rigid::RigidBody) -> f32 {
    let Some(tag) = rb.tag_axle_steering else {
        return 0.0;
    };
    let matches = |strength: f32, start: f32, end: f32| {
        (tag.multiplier - strength).abs() < 0.001
            && (tag.fade_start_kmh - start).abs() < 0.001
            && (tag.fade_end_kmh - end).abs() < 0.001
    };
    if matches(0.5, 10.0, 30.0) {
        1.0
    } else if matches(1.0, 15.0, 40.0) {
        2.0
    } else if matches(1.5, 15.0, 40.0) {
        3.0
    } else if matches(2.0, 15.0, 40.0) {
        4.0
    } else {
        5.0
    }
}

pub(in super::super) fn tag_preset_name(value: f32) -> &'static str {
    match value.round() as i32 {
        0 => "Original (off)",
        1 => "Gentle · 0.5×",
        2 => "Standard · 1.0×",
        3 => "Agile · 1.5×",
        4 => "Tight turns · 2.0×",
        _ => "Custom",
    }
}
