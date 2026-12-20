//! How fast a driver may go for what they can see.

/// Visibility (m) from which it holds no driver back: none drives so fast that they could not
/// stop within it, a lorry in the snow included.
const CLEAR_SIGHT: f32 = 1000.0;

/// The highest speed (m/s) from which a driver who reacts in `reaction` s and brakes at
/// `decel` m/s² stops within `sight` m: v·t + v²/2b = d. In 50 m of fog a car's
/// driver (0.8 s, 2.5 m/s²) gets 50 km/h, the limit the German road code sets there.
/// Seeing nothing (0 or less) is 0; from `CLEAR_SIGHT` on, or not a number, no bound.
pub(super) fn stopping_speed(sight: f32, reaction: f32, decel: f32) -> f32 {
    if sight.is_nan() || sight >= CLEAR_SIGHT {
        return f32::INFINITY;
    }
    decel * ((reaction * reaction + 2.0 * sight.max(0.0) / decel).sqrt() - reaction)
}
