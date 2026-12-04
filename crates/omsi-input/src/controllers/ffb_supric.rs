//! ffb_supric.rs \u2014 an alternative force-feedback model ("Supric", after the wheel ini it
//! comes from), added ON TOP of the stock steering force.
//!
//! Enabled by the last value `supric` of `[openOMSI.FFTuning]` in gamectrler.cfg
//! (0 = no change at all, the stock bit-for-bit force; 1.0 = full effect; 0..2).
//!
//! The model, all forces normalised to -1..1:
//!   column stiffness growing with speed (max at 88 km/h) -> a heavier wheel at speed
//!   tyre self-alignment from the lateral acceleration      -> a pull back in turns
//!   steering-column damper growing with speed              -> less oscillation
//!   a workzone that amplifies the force near the centre    -> overcomes the wheel's dead zone
//!   engine vibration by rpm and load                       -> the buzz of a bus engine
//!   wheel bump (kerb kick)                                 -> taken as the game computes it
//! Inputs: `FfInput` (kmh, lateral_accel, wheel_bump, wheel_bump_age, engine_rpm,
//! engine_load, dt) \u2014 nothing invented here.

use super::ffb::FfInput;

/// The Supric add-on force, -1..1. `t` = the FFB's internal clock (seconds), `x`/`x0` the
/// wheel angle -1..1 this frame and the frame before.
pub fn supric_force(f: &FfInput, x: f32, x0: f32, dt: f32, t: f32) -> f32 {
    let v = f.kmh.abs();
    let sf88 = (v / 88.0).min(1.0); // stiffness max at 88 km/h (steering_stift_speed)
    let dx = ((x - x0) / dt.max(1e-3)).clamp(-4.0, 4.0); // wheel speed, bounded

    // --- column stiffness (steering_stift_base + steering_stift_speed) ---
    let stift = 0.55 * (0.35 + 0.65 * sf88);
    let spring = -stift * x / (0.5 + 1.15 * x.abs());

    // --- tyre self-alignment (tyre_self_stabilization + speed coeff) ---
    // front axle side force ~ a_lat; the return torque ~ force * caster trail.
    let sat = -(f.lateral_accel / 9.81).clamp(-1.0, 1.0) * (0.25 + 0.75 * sf88) * 0.45;

    // --- damper, growing with speed (damper_force) ---
    let damp = -(0.10 + 0.25 * sf88) * dx;

    // --- steering_force: overall scale (ini 100 -> 1.0) ---
    let mut force = (spring + sat + damp) * 1.0;

    // --- workzone: amplify near the centre to get past the mechanical dead zone ---
    let wz = 0.06;
    if x.abs() < wz {
        force *= 2.0; // steering_workzone_multiplier
    }

    // --- engine vibration (vibration_force_engine / overload) ---
    let rpm = f.engine_rpm;
    if rpm > 1.0 {
        let freq = (rpm / 60.0).clamp(8.0, 45.0); // Hz
        let load = f.engine_load.clamp(0.0, 1.0).max(0.2);
        force += 0.03 * load * (std::f32::consts::TAU * freq * t).sin();
    }

    // --- wheel kick (kerb / pothole): wheel_bump already computed by the game ---
    force += f.wheel_bump.clamp(0.0, 1.0) * 0.4 * (std::f32::consts::TAU * f.wheel_bump_age * 9.0).cos();

    force.clamp(-1.0, 1.0)
}
