//! v3 - the real tyre modulates the stock steering force.
//!
//! What the best sims do (iRacing, AC, the steering-torque literature): the
//! force on the wheel IS the front axle. A rolling tyre at a slip angle pushes
//! at a point behind the steer axis (the pneumatic trail plus the caster's
//! mechanical trail), and that lever arm is what straightens the wheel. The
//! load sets how loud it is; the friction circle sets how it ends - as the
//! tyre closes on its grip limit the contact patch slides from the rear, the
//! pneumatic trail collapses, and the wheel LIGHTENS before the tyre is even
//! at its peak force. That lightening is the single most valuable thing a
//! force feedback wheel can say, and OMSI's rigid body knows it natively: the
//! deflection it integrates (`lat_defl`), the grip under the wheel (`mu`), the
//! load (`load`/`rest_load`), the wheel in the air, the locked wheel.
//!
//! v3 feeds exactly that onto the steering, as a strictly positive MULTIPLIER
//! of the stock return torque - never a replacement. The v9 chain swapped the
//! stock force for a modelled one and rewrote every sign: at the wheel it read
//! hard and runaway. v3 keeps the stock force whole (its signs are the ones
//! the wheel already proved) and modulates it with the real tyre: heavier
//! under load transfer, lighter as the axle nears its friction circle, light
//! with a wheel locked or in the air. A multiplier in 0.55..1.40 cannot flip a
//! sign or inject energy: the wheel cannot run away from it.
//!
//! `supric` in `[openOMSI.FFTuning]` blends the modulation (0 = the stock
//! force bit for bit, 1 = full). When the tyre state is not live ("Realistic
//! road physics" off, an AI copy, no rigid body) the gain is exactly 1: the
//! stock force, whatever the setting.

use super::ffb::{FfInput, FfTyre};

// ============================ the tyre, as the game sees it ====================
/// The game's own cornering stiffness (rigid::slip_across): 1/N/rad.
pub(super) const CORNERING: f32 = 14.0;
/// The relaxation length the game integrates the patch with, in radii.
const RELAXATION: f32 = 0.9;
/// How fast the gain follows its target (s). The game's deflection already
/// lags the road; the gain must not step on top of it.
const GAIN_TAU: f32 = 0.12;
/// How far the wheel lightens at full slide: the pneumatic trail collapsing.
const COLLAPSE: f32 = 0.40;
/// A locked wheel carries no side force at all: the steer feels loose.
const LOCK_FALL: f32 = 0.60;
/// A spinning or ABS-ing wheel has lost part of its side share to the
/// friction ellipse: partial lightening.
const SLIP_FALL: f32 = 0.80;
/// The load transfer's weight on the steering: the axle reads heavier when it
/// carries more than at rest (braking dive), lighter when it is unloaded.
const LOAD_GAIN: f32 = 0.35;
/// The multiplier's bounds. Never below a positive floor, never a runaway.
const G_MIN: f32 = 0.55;
const G_MAX: f32 = 1.40;

/// The stock force's multiplier for this axle state: 1 = the stock force
/// untouched. Strictly positive and bounded, so it can never flip the force's
/// sign or add energy of its own - the failure mode of the v9 chain cannot
/// happen here by construction.
fn raw_gain(t: &FfTyre) -> f32 {
    // the axle's load against its rest: heavier when loaded (a dive), lighter
    // when lifted (one wheel in the air carries nothing, so the ratio sags)
    let mut load_sum = 0.0;
    let mut rest_sum = 0.0;
    for k in 0..(t.present.min(2) as usize) {
        load_sum += t.load[k].max(0.0);
        rest_sum += t.rest_load[k].max(0.0);
    }
    let load_ratio = if rest_sum > 50.0 {
        (load_sum / rest_sum).clamp(0.7, 1.5)
    } else {
        1.0
    };
    let load_gain = 1.0 + LOAD_GAIN * (load_ratio - 1.0);

    // the grip: how close each on-ground tyre sits to its friction circle,
    // read from the game's own slip-angle identity (slip_across's, with the
    // game's own constants). As the circle closes, the trail collapses.
    let mut wheel_sum = 0.0; // each wheel's gain, weighed by its load
    let mut load_on_ground = 0.0;
    for k in 0..(t.present.min(2) as usize) {
        if !t.on_ground[k] {
            continue; // in the air: no voice, and no load either
        }
        let load = t.load[k];
        if load < 50.0 {
            continue; // barely touching
        }
        let mu = t.mu[k].max(0.05);
        let rated = t.rated[k].max(1.0);
        // the game's own cornering stiffness at this load (slip_across)
        let c_alpha = CORNERING * load * (rated / load.max(0.2 * rated)).powf(0.15).min(1.5);
        let sigma = RELAXATION * t.radius[k].max(0.2);
        let f_y = (c_alpha / sigma) * t.lat_defl[k]; // the tyre's side force, N
        let g = mu * load; // the grip the circle offers, N
        let sat = (f_y.abs() / g).min(1.0); // how close to the circle
        let mut wheel = 1.0 - COLLAPSE * sat * sat * sat; // the trail collapsing
        if t.locked[k] {
            wheel *= LOCK_FALL; // no side force left at all
        }
        if t.slipping[k] {
            wheel *= SLIP_FALL; // the ellipse has taken part of the share
        }
        wheel_sum += wheel * load;
        load_on_ground += load;
    }
    let grip_gain = if load_on_ground > 50.0 {
        wheel_sum / load_on_ground
    } else {
        1.0 // nothing on the road: no opinion, the stock force speaks
    };
    (load_gain * grip_gain).clamp(G_MIN, G_MAX)
}

/// The gain this frame, relaxed over `GAIN_TAU` so the modulation eases in and
/// out instead of stepping (a step of force is a jolt of its own). Exactly 1.0
/// whenever the game's own tyre state is not live: the stock force, bit for
/// bit, whatever `supric` says.
pub(super) fn tyre_gain(f: &FfInput, dt: f32) -> f32 {
    static GAIN: std::sync::Mutex<f32> = std::sync::Mutex::new(1.0);
    let mut g = GAIN.lock().unwrap_or_else(|e| e.into_inner());
    if !f.tyre.live || f.tyre.present == 0 {
        *g = 1.0; // the fallback: back to the stock force, without a step
        return 1.0;
    }
    let target = raw_gain(&f.tyre);
    let k = 1.0 - (-dt.max(1e-3) / GAIN_TAU).exp();
    *g += (target - *g) * k;
    *g
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 35.0;

    /// The steered axle as the calibration point holds it: both wheels on the
    /// road, loaded at rest, dry. `lat_defl` is the game's own patch deflection.
    fn axle(lat_defl: f32) -> FfTyre {
        FfTyre {
            live: true,
            present: 2,
            lat_defl: [lat_defl, lat_defl],
            load: [25_000.0, 25_000.0],
            rest_load: [25_000.0, 25_000.0],
            rated: [50_000.0, 50_000.0],
            radius: [0.5, 0.5],
            mu: [0.85, 0.85],
            on_ground: [true, true],
            ..Default::default()
        }
    }

    fn input(tyre: FfTyre) -> FfInput {
        FfInput { on: true, kmh: 40.0, tyre, dt: DT, ..Default::default() }
    }

    #[test]
    fn without_the_real_tyre_the_stock_force_bit_for_bit() {
        // not live (Realistic physics off, an AI copy, no rigid body): 1.0,
        // exactly, whatever came before
        let mut f = input(axle(-0.010));
        f.tyre.live = false;
        f.tyre.present = 0;
        assert_eq!(tyre_gain(&f, DT), 1.0);
        // and it resets the state, so the stock force returns without a step
        assert_eq!(tyre_gain(&f, DT), 1.0);
    }

    #[test]
    fn the_calibration_point_reads_stock() {
        // the reference the chain was tuned on (40 km/h, 3 m/s^2, dry, loaded
        // at rest): the gain is neutral there, within 2 % - the modulation
        // speaks at the limit, not in the middle of a normal bend
        let g = raw_gain(&axle(-0.004));
        assert!((g - 1.0).abs() < 0.02, "at the reference: {g}");
    }

    #[test]
    fn the_collapse_lightens_the_wheel_as_the_circle_closes() {
        let light = raw_gain(&axle(-0.002));
        let working = raw_gain(&axle(-0.010));
        let hard = raw_gain(&axle(-0.020));
        let slide = raw_gain(&axle(-0.050)); // past the circle: sat clamped at 1
        assert!(light > working && working > hard, "{light} {working} {hard}");
        assert!(slide < 0.62, "at full slide the wheel goes light: {slide}");
        assert!(slide >= G_MIN && light <= G_MAX);
    }

    #[test]
    fn a_locked_wheel_lets_go_of_the_steering() {
        let free = raw_gain(&axle(-0.010));
        let mut locked = axle(-0.010);
        locked.locked = [true, true];
        let g = raw_gain(&locked);
        assert!(g < 0.70, "locked: {g}");
        assert!(g < free, "lighter than rolling free: {g} vs {free}");
    }

    #[test]
    fn a_wheel_in_the_air_lightens_the_axle() {
        let both = raw_gain(&axle(-0.004));
        let mut lifted = axle(-0.004);
        lifted.on_ground = [false, true];
        lifted.load = [0.0, 25_000.0];
        let g = raw_gain(&lifted);
        assert!(g < both, "one wheel lifted: {g} vs {both}");
        assert!(g > G_MIN);
    }

    #[test]
    fn load_transfer_reads_heavier_and_lift_lighter() {
        let mut dive = axle(-0.004); // braking: the axle loaded past its rest
        dive.load = [30_000.0, 30_000.0];
        assert!(raw_gain(&dive) > 1.0);
        let mut lift = axle(-0.004); // unloading: the axle floats
        lift.load = [15_000.0, 15_000.0];
        assert!(raw_gain(&lift) < 1.0);
    }

    #[test]
    fn a_wet_road_reaches_the_circle_sooner() {
        // the same deflection on mu 0.3: the tyre sits at its (lower) circle
        let dry = raw_gain(&axle(-0.010));
        let mut wet = axle(-0.010);
        wet.mu = [0.3, 0.3];
        assert!(raw_gain(&wet) < dry, "wet lighter than dry");
    }

    #[test]
    fn the_gain_relaxes_instead_of_stepping() {
        // reset the state through the fallback, then a step of tyre state:
        // the first frame moves part of the way only, and it converges
        let mut off = input(axle(-0.010));
        off.tyre.live = false;
        off.tyre.present = 0;
        assert_eq!(tyre_gain(&off, DT), 1.0);
        let f = input(axle(-0.050));
        let g1 = tyre_gain(&f, DT);
        let target = raw_gain(&f.tyre);
        assert!(g1 < 1.0 && (1.0 - g1) < (1.0 - target), "no step: {g1}");
        let mut g = g1;
        for _ in 0..60 {
            g = tyre_gain(&f, DT);
        }
        assert!((g - target).abs() < 0.01, "converged: {g} vs {target}");
    }

    #[test]
    fn the_gain_stays_bounded_under_garbage() {
        // extremes of every field: the multiplier cannot leave its bounds
        let mut wild = axle(-1000.0);
        wild.load = [1e9, 0.0];
        wild.rest_load = [0.0, 1e9];
        wild.rated = [1.0, 1e12];
        wild.mu = [100.0, 0.0];
        wild.radius = [100.0, 0.0];
        wild.slipping = [true, true];
        let g = raw_gain(&wild);
        assert!(g >= G_MIN && g <= G_MAX, "bounded: {g}");
        // and the mirror case
        let g2 = raw_gain(&axle(1000.0));
        assert!(g2 >= G_MIN && g2 <= G_MAX, "bounded: {g2}");
    }

    #[test]
    fn the_gain_is_never_a_sign_flip() {
        // the whole point of the modulation: over the working range the gain
        // is strictly positive, so the force keeps the stock's sign, always
        for lat in [-0.05, -0.01, -0.002, 0.0, 0.002, 0.01, 0.05] {
            assert!(raw_gain(&axle(lat)) > 0.5);
        }
    }
}
