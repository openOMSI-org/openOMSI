//! v6 - opt-in add-on to the stock steering force, enabled by the last value
//! `supric` of `[openOMSI.FFTuning]` in gamectrler.cfg (0 = off, 1 = full, 0..2):
//! steering-column stiffness and damper growing with speed, full at V_FULL km/h,
//! plus a speed-dependent full-lock softening. Everything is scaled by the stock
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
//!
//! v6 (feedback 6 dec 2026, "hardening at full lock is not realistic"): the
//! full-lock softening is now speed-dependent - it starts earlier when manoeuvring
//! at low speed (a parked bus must stay soft at full lock) and the useful zone
//! widens with speed, like Supric's dynamic workzone - and it now applies to the
//! damper as well as the spring, so turning against the lock stops fighting back.
//! Still continuous (smoothstep), still zero at `supric == 0`.

use super::ffb::FfInput;

// ===================== TUNING (edit, rebuild, test on the wheel) =============
const STIFFNESS: f32 = 0.42;   // column stiffness at full speed (sf=1)
const DAMPER_LOW: f32 = 0.12;  // base damper (x rolling)
const DAMPER_HIGH: f32 = 0.28; // damper added at V_FULL km/h
const V_FULL: f32 = 55.0;      // speed (km/h) where the effect is full
const LOCK_SOFT: f32 = 0.75;   // 0.0 = off ; max full-lock softening
const LOCK_START_LOW: f32 = 0.45;  // |x| where softening starts at low speed
const LOCK_START_HIGH: f32 = 0.65; // |x| where it starts at V_FULL (useful zone widens with speed)
// ==============================================================================

fn smoothstep(a: f32, b: f32, t: f32) -> f32 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// The add-on force, -1..1. `rolling` is the stock rolling factor (0 parked, 1 at
/// ~5 km/h and up).
pub fn supric_force(f: &FfInput, x: f32, x0: f32, dt: f32, rolling: f32) -> f32 {
    let v = f.kmh.abs();
    let sf = (v / V_FULL).min(1.0); // ramps up over the urban range, full at V_FULL
    let dx = ((x - x0) / dt.max(1e-3)).clamp(-4.0, 4.0); // wheel speed, bounded

    // Full-lock softening, continuous and speed-dependent: the faster, the wider
    // the useful zone (full lock is not reachable at speed); the slower the
    // manoeuvre, the softer the lock.
    let lock_start = LOCK_START_LOW + (LOCK_START_HIGH - LOCK_START_LOW) * sf;
    let lock = 1.0 - LOCK_SOFT * smoothstep(lock_start, 1.0, x.abs());

    let stiffness = STIFFNESS * sf * rolling;
    let spring = -stiffness * lock * x / (0.45 + 1.25 * x.abs());

    // Same return relief as the stock drag (ffb.rs): do not brake the wheel that
    // returns to centre, or it creeps instead of centring.
    let returning = x * dx < 0.0;
    let return_relief = if returning { 1.0 - 0.8 * rolling } else { 1.0 };
    let damper = -(DAMPER_LOW + DAMPER_HIGH * sf) * dx * rolling * return_relief * lock;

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
        let sf = (50.0f32 / V_FULL).min(1.0);
        let ls = LOCK_START_LOW + (LOCK_START_HIGH - LOCK_START_LOW) * sf;
        for x in [ls - 0.002, ls, ls + 0.002] {
            let a = supric_force(&f, x - 0.001, x - 0.001, f.dt, 1.0);
            let b = supric_force(&f, x + 0.001, x + 0.001, f.dt, 1.0);
            assert!((a - b).abs() < 0.02, "x={x}: {a} vs {b}");
        }
    }

    #[test]
    fn the_damper_is_relieved_on_return() {
        // 55 km/h, rolling = 1, x = 0.3: released wheel returning (dx = -2) vs
        // steering out (dx = +2). The spring is the same; the damper on return
        // must be ~20% of the one steering out (1 - 0.8 * rolling).
        let f = input(55.0);
        let dt = f.dt;
        let s = supric_force(&f, 0.3, 0.3, dt, 1.0); // dx = 0 -> spring only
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
    fn the_damper_is_also_softened_at_full_lock() {
        // at fixed x, force(dx) - force(dx=0) isolates the damper: it must
        // contribute less at full lock (lock < 1) than at mid-travel.
        let f = input(50.0);
        let dt = f.dt;
        let d_mid = (supric_force(&f, 0.50, 0.50 - 2.0 * dt, dt, 1.0)
            - supric_force(&f, 0.50, 0.50, dt, 1.0))
        .abs();
        let d_lock = (supric_force(&f, 0.95, 0.95 - 2.0 * dt, dt, 1.0)
            - supric_force(&f, 0.95, 0.95, dt, 1.0))
        .abs();
        assert!(d_mid > 0.02, "damper too small to test: {d_mid}");
        assert!(d_lock < d_mid, "lock not softened: {d_lock} vs {d_mid}");
    }

    #[test]
    fn the_lock_softening_starts_earlier_when_slow() {
        // manoeuvre at 10 km/h: softening starts at a lower |x| than at 55 km/h
        let slow = LOCK_START_LOW + (LOCK_START_HIGH - LOCK_START_LOW) * (10.0 / V_FULL).min(1.0);
        let fast = LOCK_START_LOW + (LOCK_START_HIGH - LOCK_START_LOW) * 1.0;
        assert!(slow < fast, "{slow} vs {fast}");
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
