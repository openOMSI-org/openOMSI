/// The pull of a vehicle at constant power: at most `p / v` (W/kg over m/s) once that is below the
/// starting effort `a`, never below 0.08 m/s² so that it does not stall on a long climb.
pub(super) fn power_limited(a: f32, power: Option<f32>, v: f32) -> f32 {
    match power {
        Some(p) => a.min((p / v.max(1.0)).max(0.08)),
        None => a,
    }
}
