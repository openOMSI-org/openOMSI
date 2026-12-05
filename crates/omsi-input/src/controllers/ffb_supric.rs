//! v5 — opt-in add-on to the stock steering force, enabled by the last value
//! `supric` of `[openOMSI.FFTuning]` in gamectrler.cfg (0 = off, 1 = full, 0..2):
//! steering-column stiffness and damper growing with speed, full at V_FULL km/h,
//! plus an optional full-lock softening. Everything is scaled by the stock
//! `rolling` factor, so a parked bus keeps the stock feel. Vibrations stay on the
//! stock effects path. The damper gets the same return relief as the stock drag,
//! so a released wheel still centres. At `supric == 0` the stock force is
//! bit-for-bit unchanged.
//!
//! Review-driven changes vs v3 (PR #4603):
//! - centre "workzone" bell removed: the stock centre_return + min_force already
//!   cover a gear wheel's dead zone (the bell mostly added damping at the centre);
//! - damper now gets the stock return relief (1.0 - 0.8 * rolling while the wheel
//!   returns), so it does not brake the return to centre;
//! - soft knee moved to the Supric term only (see ffb.rs hook), keeping the
//!   setting purely additive on top of the stock forces.

use super::ffb::FfInput;

// ===================== TUNING (à éditer, rebuild, tester au volant) ============
const STIFFNESS: f32 = 0.42;   // raideur de colonne à pleine vitesse (sf=1)
const DAMPER_LOW: f32 = 0.12;  // amortisseur de base (× rolling)
const DAMPER_HIGH: f32 = 0.28; // amortisseur ajouté à V_FULL km/h
const V_FULL: f32 = 55.0;      // vitesse (km/h) où l'effet est plein
const LOCK_SOFT: f32 = 0.60;   // 0.0 = off ; adoucissement à fond de braquage
const LOCK_START: f32 = 0.55;  // |x| à partir duquel LOCK_SOFT agit (0..1)
// ==============================================================================

fn smoothstep(a: f32, b: f32, t: f32) -> f32 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// The add-on force, -1..1. `rolling` is the stock rolling factor (0 parked, 1 at
/// ~5 km/h and up).
pub fn supric_force(f: &FfInput, x: f32, x0: f32, dt: f32, rolling: f32) -> f32 {
    let v = f.kmh.abs();
    let sf = (v / V_FULL).min(1.0); // monte dans la plage urbaine, plein à V_FULL
    let dx = ((x - x0) / dt.max(1e-3)).clamp(-4.0, 4.0); // vitesse volant, bornée

    // Adoucissement à fond de braquage : continu, nul en dessous de LOCK_START.
    let lock = 1.0 - LOCK_SOFT * smoothstep(LOCK_START, 1.0, x.abs());

    let stiffness = STIFFNESS * sf * rolling;
    let spring = -stiffness * lock * x / (0.45 + 1.25 * x.abs());

    // Même soulagement au retour que le drag stock (ffb.rs) : ne pas freiner la
    // roue qui revient au centre, sinon elle rampe au lieu de se centrer.
    let returning = x * dx < 0.0;
    let return_relief = if returning { 1.0 - 0.8 * rolling } else { 1.0 };
    let damper = -(DAMPER_LOW + DAMPER_HIGH * sf) * dx * rolling * return_relief;

    (spring + damper).clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kmh: f32) -> FfInput {
        FfInput { on: true, kmh, dt: 0.016, ..Default::default() }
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
    fn the_force_is_continuous_at_lock_soft_start() {
        let f = input(50.0);
        for x in [0.54, 0.55, 0.56] {
            let a = supric_force(&f, x - 0.001, x - 0.001, f.dt, 1.0);
            let b = supric_force(&f, x + 0.001, x + 0.001, f.dt, 1.0);
            assert!((a - b).abs() < 0.02, "x={x}: {a} vs {b}");
        }
    }

    #[test]
    fn the_damper_is_relieved_on_return() {
        // 55 km/h, rolling = 1, x = 0.3 : roue lâchée qui revient (dx = -2) vs
        // braquage (dx = +2). Le ressort est identique ; l'amortisseur au retour
        // doit valoir ~20 % de celui en braquage (1 - 0.8 * rolling).
        let f = input(55.0);
        let dt = f.dt;
        let s = supric_force(&f, 0.3, 0.3, dt, 1.0); // dx = 0 -> ressort seul
        let ret = supric_force(&f, 0.3, 0.3 + 2.0 * dt, dt, 1.0); // dx = -2
        let out = supric_force(&f, 0.3, 0.3 - 2.0 * dt, dt, 1.0); // dx = +2
        let d_ret = (ret - s).abs();
        let d_out = (out - s).abs();
        assert!(d_out > 0.05, "damper too small to test: {d_out}");
        assert!(d_ret < 0.25 * d_out, "return not relieved: {d_ret} vs {d_out}");
    }

    #[test]
    fn lock_softening_reduces_full_lock_effort() {
        let f = input(50.0);
        let with_soft = supric_force(&f, 0.95, 0.95, f.dt, 1.0);
        let no_soft = -(STIFFNESS * 1.0 * 1.0) * 0.95 / (0.45 + 1.25 * 0.95);
        assert!(with_soft.abs() < no_soft.abs() + 1e-6, "{with_soft} vs {no_soft}");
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
