//! An opt-in add-on to the stock steering force, enabled by the last value
//! `supric` of `[openOMSI.FFTuning]` in gamectrler.cfg (0 = off, 1 = full, 0..2):
//! steering-column stiffness and damper growing with speed, plus a smooth centre
//! workzone that pushes small forces past a gear wheel's dead zone. Everything is
//! scaled by the stock `rolling` factor, so a parked bus keeps the stock feel.
//! Vibrations stay on the stock effects path. At `supric == 0` the stock force is
//! bit-for-bit unchanged.

use super::ffb::FfInput;

/// The add-on force, -1..1. `rolling` is the stock rolling factor (0 parked, 1 at
/// ~5 km/h and up).
pub fn supric_force(f: &FfInput, x: f32, x0: f32, dt: f32, rolling: f32) -> f32 {
    let v = f.kmh.abs();
    let sf = (v / 55.0).min(1.0); // builds through the urban range, full at 55 km/h
    let dx = ((x - x0) / dt.max(1e-3)).clamp(-4.0, 4.0); // wheel speed, bounded

    let stiffness = 0.42 * sf * rolling;
    let spring = -stiffness * x / (0.45 + 1.25 * x.abs());
    let damper = -(0.12 + 0.28 * sf) * dx * rolling;

    let mut force = spring + damper;

    // Smooth centre workzone (continuous Gaussian, no step): overcomes a gear
    // wheel's dead zone, only while rolling.
    let bell = (-((x / 0.045).powi(2))).exp();
    force *= 1.0 + 0.85 * bell * rolling;

    force.clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kmh: f32) -> FfInput {
        FfInput {
            on: true,
            kmh,
            dt: 0.016,
            ..Default::default()
        }
    }

    #[test]
    fn a_parked_bus_gets_no_force_at_all() {
        let f = input(0.0);
        for x in [0.0, 0.03, 0.3, -0.5, 1.0] {
            assert_eq!(supric_force(&f, x, x, f.dt, 0.0), 0.0, "x={x}");
        }
    }

    #[test]
    fn the_force_is_continuous_across_the_centre() {
        let f = input(30.0);
        let a = supric_force(&f, 0.044, 0.044, f.dt, 1.0);
        let b = supric_force(&f, 0.046, 0.046, f.dt, 1.0);
        assert!((a - b).abs() < 0.01, "{a} vs {b}");
    }

    #[test]
    fn the_output_stays_bounded() {
        let f = input(120.0);
        for x in [-1.0, -0.3, 0.0, 0.3, 1.0] {
            let v = supric_force(&f, x, -x, 0.004, 1.0);
            assert!(v.abs() <= 1.0, "{v}");
        }
    }
}
