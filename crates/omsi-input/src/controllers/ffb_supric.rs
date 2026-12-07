//! v9/v2 - the steering chain: tyre, then steering gear and assist, then the hand.
//!
//! v9 is the v8 chain assembled whole: the hook in `ffb.rs` now scales the stock drag
//! and damping by `1 - supric` (this model carries its own friction and damping), and
//! the chain's defining property is tested for what it is: the force is no longer a
//! function of the wheel's position alone. Two histories that end at the same position
//! and speed feel different (the tyre's slip is still building), and past the limit the
//! aligning torque FALLS as the wheel is turned further - no spring, whatever its gain,
//! can do either. That is the A != B of the trace's discovery, locked in by tests.
//!
//! OMSI's body is close to kinematic (the trace shows `lateral_accel` = 0.133 * v^2 *
//! wheel position at r = 0.98..1.00, with no lag and no saturation up to 3.9 m/s^2), so
//! the lateral acceleration carries nothing the wheel's position does not already say.
//! What a real bus has between the road and the driver's hands is simulated here, in
//! three stages, from what OMSI does give: the speed, the lateral acceleration as the
//! load the front axle must carry, the road's grip (`street_cond`) and the wheel's own
//! motion.
//!
//! 1. The tyre. The lateral load asked of the front axle, relative to what the road
//!    can give (mu * A_PEAK), becomes a slip through the inverse of a saturating
//!    tyre curve. The slip builds with the tyre's relaxation (RELAX_LEN / v): slowly
//!    when crawling, almost at once at road speed. The side force follows the curve
//!    and the pneumatic trail collapses as the tyre slides, so the aligning torque
//!    rises, peaks, and falls. A wet or snowy road lowers the limit and the wheel
//!    lightens sooner.
//! 2. The steering chain. The tyre's aligning torque plus the caster's geometric
//!    return is the load on the rack. A hydraulic assist, strong when parked and
//!    weaker at speed, lifts most of it past a knee: small loads reach the hands
//!    unassisted (the sense of direction on centre), larger ones are eased.
//! 3. The hand wheel. The steering gear's friction (Stribeck, with hysteresis), a
//!    viscous damping and a soft stop in the last 2 % of the course act on the
//!    wheel's own motion.
//!
//! `supric` in `[openOMSI.FFTuning]` blends this over the stock return torque (0 =
//! the stock force bit for bit, 1 = this model alone). This model carries its own
//! friction and damping: the hook in `ffb.rs` scales the stock drag and damping by
//! `1 - supric` so they are not counted twice.

use super::{FfInput, FfTyre};

// ============================ TUNING (starting points) =======================
/// Lateral acceleration (m/s^2) at the limit of a dry road. A city bus's body limits
/// the real value well below a tyre's own; this is where the wheel starts to lighten.
pub(super) const A_PEAK: f32 = 5.5;
/// Tyre curve Fy = sin(C * atan(B * s)), s = slip / slip at the force's peak.
const TYRE_B: f32 = 1.73;
const TYRE_C: f32 = 1.5;
/// Slip (relative to the peak) where the pneumatic trail has fully collapsed.
const SLIDE_SLIP: f32 = 1.8;
/// Trails, as a share of the total at zero slip: pneumatic (collapses) and mechanical
/// (the caster's, stays).
const TRAIL_PNEUMATIC: f32 = 0.65;
const TRAIL_MECHANICAL: f32 = 0.35;
/// Tyre relaxation length (m): the force follows the slip with RELAX_LEN / v of lag.
const RELAX_LEN: f32 = 0.8;
/// Speed (m/s) under which the relaxation stops getting slower.
const V_MIN: f32 = 1.0;
/// The caster's geometric return at full lock (of the rack load) and its softness.
const GEO_GAIN: f32 = 0.25;
const GEO_SOFT: f32 = 0.25;
/// Assist: knee of the valve (rack load), boost parked and at ASSIST_V km/h and above.
const ASSIST_KNEE: f32 = 0.25;
const ASSIST_LOW: f32 = 3.0;
const ASSIST_HIGH: f32 = 0.8;
const ASSIST_V: f32 = 60.0;
/// Hand torque to wheel force.
const OUT_GAIN: f32 = 1.0;
/// Steering gear friction: sliding, at rest, the speed (wheel travel per second) of the
/// transition, and the smoothing of the sign. Viscous damping parked and at speed,
/// the share of it kept while the wheel returns, the hand's speed filter (s).
const FRIC_COULOMB: f32 = 0.025;
const FRIC_STATIC: f32 = 0.045;
const FRIC_VS: f32 = 0.15;
const FRIC_EPS: f32 = 0.02;
const DAMP_LOW: f32 = 0.07;
const DAMP_HIGH: f32 = 0.05;
const RETURN_RELIEF: f32 = 0.6;
const HAND_TAU: f32 = 0.03;
/// Soft stop: starts at LOCK_START of the course, of the wheel's full force.
const LOCK_START: f32 = 0.98;
const LOCK_FORCE: f32 = 0.4;
/// Soft ceiling of the whole block and its slew limit (full force per second).
const SOFT_MAX: f32 = 0.85;
const SLEW: f32 = 8.0;
// ==============================================================================

#[derive(Default)]
struct ChainState {
    /// Signed slip of the front tyres, relative to the force's peak.
    slip: f32,
    /// The wheel's speed, low-passed (wheel travel per second).
    vh: f32,
    /// The last output, for the slew limit.
    out: f32,
    on: bool,
}

static STATE: std::sync::Mutex<ChainState> = std::sync::Mutex::new(ChainState {
    slip: 0.0,
    vh: 0.0,
    out: 0.0,
    on: false,
});

fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let k = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Grip of the road: 1 dry, 0.7 wet, 0.3 snow (`StreetCond`: 0, 1, 2), linear between.
fn grip(street_cond: f32) -> f32 {
    1.0 - 0.3 * street_cond.clamp(0.0, 1.0) - 0.4 * (street_cond - 1.0).clamp(0.0, 1.0)
}

/// Side force of the tyre at slip `s` (0..), relative to its peak.
fn tyre_force(s: f32) -> f32 {
    if s <= 1.0 {
        (TYRE_C * (TYRE_B * s).atan()).sin()
    } else {
        // past the peak the tyre slides and gives a little less
        (1.0 - 0.08 * (s - 1.0)).max(0.5)
    }
}

/// The slip that carries the demand `d` (the load asked, relative to the limit).
fn slip_for_demand(d: f32) -> f32 {
    if d <= 1.0 {
        ((d.asin()) / TYRE_C).tan() / TYRE_B
    } else {
        1.0 + 1.5 * (d - 1.0)
    }
}

/// The trail at slip `s`: the pneumatic part collapses, the mechanical stays.
fn trail(s: f32) -> f32 {
    TRAIL_PNEUMATIC * (1.0 - smoothstep(0.0, SLIDE_SLIP, s)) + TRAIL_MECHANICAL
}

/// The hydraulic assist on a rack load `m`: unassisted for small loads, eased by
/// `boost` for large ones, and increasing with the load all the way.
fn assist_map(m: f32, boost: f32) -> f32 {
    let u = m.abs() / ASSIST_KNEE;
    let h = u * u / (1.0 + u * u);
    m / (1.0 + boost * h)
}

/// The self-aligning moment of the steered axle from the game's own tyre state (v2),
/// in the chain's normalized scale. Each tyre on the ground is the string the game
/// itself integrates: its side force is `c_alpha / sigma * lat_defl` (`slip_across`'s
/// own identity, with the game's CORNERING and RELAXATION), its grip `mu * load`; as
/// the side force closes on the grip the tyre saturates and the kingpin trail
/// shortens (the pneumatic trail collapsing), so the moment peaks and falls to zero
/// at full slide. Normalized by the axle's grip at the full trail the result is
/// `HAND_SCALE * sat * sqrt(1 - sat^2)`: zero on centre, at most half the scale.
pub(super) fn tyre_moment(t: &FfTyre) -> f32 {
    // the game's own tyre constants (rigid::tyre)
    const CORNERING: f32 = 14.0; // 1/N/rad
    const RELAXATION: f32 = 0.9; // in radii
    // Kingpin trail, pneumatic + mechanical (m). It cancels exactly in the
    // normalization below (the moment is divided by the grip at the same trail), so
    // it sets no behaviour - it is here so `mz` reads in Nm at the kingpins.
    const KINGPIN_TRAIL: f32 = 0.040;
    // Hand-wheel scale: the one open number, and it is closed by a measurement - a
    // steady 3 m/s^2 bend at 40 km/h holds the moment the v9 gave there (the v9's
    // own chain at the reference point: d = 0.545, slip 0.234, m_sat 0.529, against
    // sat = 3 / (0.85 g) = 0.360, sat * sqrt(1 - sat^2) = 0.336 -> 1.576, so 1.6).
    // Measured against the v9's curve this tracks it within +/-4 % over the whole
    // working range (0.5..4.5 m/s^2), then holds the true friction circle past it.
    const HAND_SCALE: f32 = 1.6;
    let mut mz = 0.0; // Nm at the kingpins
    // the axle's grip at rest: the scale of this bus's steering. Normalizing by it
    // and not by the instant grip makes the moment one the hands feel: a wheel in
    // the air halves it, a braked front axle (load above rest) reads heavier.
    let mut grip_axle = 0.0; // N
    for k in 0..(t.present.min(2) as usize) {
        let mu = t.mu[k].max(0.05);
        grip_axle += mu * t.rest_load[k].max(t.load[k]);
        if !t.on_ground[k] {
            continue; // in the air: nothing to align with
        }
        let load = t.load[k];
        if load < 50.0 {
            continue; // barely touching
        }
        // the game's own cornering stiffness at this load (slip_across)
        let rated = t.rated[k].max(1.0);
        let c_alpha = CORNERING * load * (rated / load.max(0.2 * rated)).powf(0.15).min(1.5);
        let sigma = RELAXATION * t.radius[k].max(0.2);
        let f_y = c_alpha / sigma * t.lat_defl[k]; // N, the game's own identity
        let g = mu * load;
        let sat = (f_y.abs() / g).min(1.0); // how close to the friction circle
        mz += f_y * KINGPIN_TRAIL * (1.0 - sat * sat).sqrt();
    }
    if grip_axle < 50.0 {
        return 0.0;
    }
    (mz / (grip_axle * KINGPIN_TRAIL)) * HAND_SCALE
}

/// One frame of the chain. The state is handed in so the tests drive a fresh one.
fn step(s: &mut ChainState, f: &FfInput, x: f32, x0: f32, dt: f32, rolling: f32) -> f32 {
    if !f.on {
        *s = ChainState::default();
        return 0.0;
    }
    let dt = dt.max(1e-3);
    if !s.on {
        // back at the driver's seat: start from silence, not from stale values
        *s = ChainState::default();
        s.on = true;
    }
    let kmh = f.kmh.abs();
    let v = kmh / 3.6;

    // 1. the tyre. When the game's own slip-angle model is live (v2: "Realistic road
    // physics" on), the steered axle's real state drives the moment and the invented
    // tyre below stands down. Otherwise - the setting off, an AI copy, no rigid body -
    // the v9's own tyre, built from the body's lateral acceleration, unchanged.
    let m_sat = if f.tyre.live && f.tyre.present > 0 {
        tyre_moment(&f.tyre)
    } else {
        // demand -> slip (relaxing) -> side force and trail -> aligning torque
        let d = (f.lateral_accel.abs() / (grip(f.street_cond) * A_PEAK)).min(2.0);
        let sign = if f.lateral_accel >= 0.0 { 1.0 } else { -1.0 };
        let target = sign * slip_for_demand(d);
        let k = 1.0 - (-dt * v.max(V_MIN) / RELAX_LEN).exp();
        s.slip += (target - s.slip) * k;
        let slip = s.slip.abs();
        -(if s.slip >= 0.0 { 1.0 } else { -1.0 }) * tyre_force(slip) * trail(slip)
    };

    // 2. the steering chain: the caster's return, then the hydraulic assist
    let sp = smoothstep(0.0, 40.0, kmh);
    let geo = -GEO_GAIN * (x / GEO_SOFT).tanh() * (0.25 + 0.75 * sp);
    let boost = ASSIST_LOW + (ASSIST_HIGH - ASSIST_LOW) * smoothstep(0.0, ASSIST_V, kmh);
    let hand = assist_map(m_sat + geo, boost);

    // 3. the hand wheel: friction with hysteresis, damping, the soft stop
    let raw = ((x - x0) / dt).clamp(-4.0, 4.0);
    s.vh += (raw - s.vh) * (1.0 - (-dt / HAND_TAU).exp());
    let vh = s.vh;
    let stribeck = FRIC_COULOMB + (FRIC_STATIC - FRIC_COULOMB) * (-(vh / FRIC_VS).powi(2)).exp();
    let friction = -stribeck * (vh / FRIC_EPS).tanh();
    let relief = if x * vh < 0.0 { 1.0 - RETURN_RELIEF * sp } else { 1.0 };
    let damping = -(DAMP_LOW + (DAMP_HIGH - DAMP_LOW) * sp) * vh * relief;
    // v1 fix: the end-stop is a mechanical lock; a parked wheel has none.
    // The trace measured 0.41 of full force held against a parked wheel at
    // |pos| = 1 (the "brick wall when parked" defect); gated by rolling the
    // parked force is the parking return alone: 0.053.
    let stop = -LOCK_FORCE * smoothstep(LOCK_START, 1.0, x.abs())
        * if x >= 0.0 { 1.0 } else { -1.0 }
        * rolling;

    let whole = OUT_GAIN * hand + friction + damping + stop;
    let whole = SOFT_MAX * (whole / SOFT_MAX).tanh();
    let reach = SLEW * dt;
    s.out += (whole - s.out).clamp(-reach, reach);
    s.out
}

/// The chain's force this frame, -SOFT_MAX..SOFT_MAX of the wheel's full force. The
/// sign follows the stock's: it pulls against the position and the turn's lateral
/// acceleration. Called from `ffb.rs`'s `tuned_wheel_force` when `tune.supric` is
/// above 0; `rolling` gates the end-stop, which must not push on a parked
/// wheel.
pub(super) fn supric_force(f: &FfInput, x: f32, x0: f32, dt: f32, rolling: f32) -> f32 {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    step(&mut s, f, x, x0, dt, rolling)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 35.0;
    /// The trace's own ratio: lateral acceleration = K * v^2 * wheel position.
    const K: f32 = 0.1326;

    fn input(kmh: f32, lateral: f32, street_cond: f32) -> FfInput {
        FfInput {
            on: true,
            kmh,
            lateral_accel: lateral,
            street_cond,
            dt: DT,
            ..Default::default()
        }
    }

    /// The lateral acceleration OMSI gives at `kmh` with the wheel at `x`.
    fn lat(kmh: f32, x: f32) -> f32 {
        let v = kmh / 3.6;
        K * v * v * x
    }

    /// The caller's own rolling gate, the one `ffb.rs` computes. The Python
    /// port replays the trace with this exact curve, so the tests may reuse it.
    fn rolling_of(kmh: f32) -> f32 {
        let r = ((kmh - 0.5) / 4.5).clamp(0.0, 1.0);
        r * r * (3.0 - 2.0 * r)
    }

    /// `frames` of one steady situation from a fresh state.
    fn settled(kmh: f32, x: f32, street_cond: f32, frames: usize) -> f32 {
        let f = input(kmh, lat(kmh, x), street_cond);
        let mut s = ChainState::default();
        let mut out = 0.0;
        for _ in 0..frames {
            out = step(&mut s, &f, x, x, DT, rolling_of(kmh));
        }
        out
    }

    #[test]
    fn a_parked_wheel_is_light_at_any_position() {
        for x in [0.0, 0.2, 0.5, 0.8, 0.95] {
            let out = settled(0.0, x, 0.0, 300);
            assert!(out.abs() < 0.08, "x={x}: {out}");
        }
    }

    #[test]
    fn the_force_has_no_staircase_in_the_working_range() {
        let mut worst = 0.0f32;
        let mut last = settled(30.0, 0.0, 0.0, 200);
        for i in 1..=180 {
            let x = i as f32 * 0.005;
            let now = settled(30.0, x, 0.0, 200);
            worst = worst.max((now - last).abs());
            last = now;
        }
        assert!(worst < 0.03, "the force steps {worst} between neighbours");
    }

    #[test]
    fn the_force_depends_on_the_speed() {
        let slow = settled(5.0, 0.2, 0.0, 300).abs();
        let town = settled(30.0, 0.2, 0.0, 300).abs();
        let fast = settled(50.0, 0.2, 0.0, 300).abs();
        assert!(slow < town && town < fast, "{slow} {town} {fast}");
    }

    #[test]
    fn the_aligning_torque_opposes_the_turn() {
        let f = input(50.0, 3.0, 0.0);
        let mut s = ChainState::default();
        let mut out = 0.0;
        for _ in 0..200 {
            out = step(&mut s, &f, 0.0, 0.0, DT, rolling_of(50.0));
        }
        assert!(out < -0.05, "{out}");
        let f = input(50.0, -3.0, 0.0);
        let mut s = ChainState::default();
        for _ in 0..200 {
            out = step(&mut s, &f, 0.0, 0.0, DT, rolling_of(50.0));
        }
        assert!(out > 0.05, "{out}");
    }

    #[test]
    fn a_slippery_road_lightens_the_wheel_sooner() {
        let dry = settled(30.0, 0.6, 0.0, 300).abs();
        let snow = settled(30.0, 0.6, 2.0, 300).abs();
        assert!(snow < dry, "snow {snow} against dry {dry}");
    }

    #[test]
    fn the_tyre_builds_its_slip_more_slowly_when_crawling() {
        let slip_after = |kmh: f32| {
            let f = input(kmh, 3.0, 0.0);
            let mut s = ChainState::default();
            for _ in 0..3 {
                step(&mut s, &f, 0.0, 0.0, DT, rolling_of(kmh));
            }
            s.slip.abs()
        };
        assert!(slip_after(5.0) < slip_after(50.0));
    }

    #[test]
    fn the_friction_has_hysteresis_across_the_centre() {
        // a slow sweep at 30 km/h: going up the force at the centre is negative
        // (friction against the motion), coming down it is positive
        let mut s = ChainState::default();
        let (mut up, mut down, mut nu, mut nd) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut x0 = 0.0f32;
        for i in 0..700 {
            let phase = i as f32 / 350.0 * std::f32::consts::TAU;
            let x = 0.3 * phase.sin();
            let f = input(30.0, lat(30.0, x), 0.0);
            let out = step(&mut s, &f, x, x0, DT, rolling_of(30.0));
            x0 = x;
            if i > 350 && x.abs() < 0.02 {
                if phase.cos() > 0.0 {
                    up += out;
                    nu += 1.0;
                } else {
                    down += out;
                    nd += 1.0;
                }
            }
        }
        assert!(nu > 0.0 && nd > 0.0);
        assert!(up / nu < -0.006, "going up: {}", up / nu);
        assert!(down / nd > 0.006, "coming down: {}", down / nd);
    }

    #[test]
    fn the_assist_map_rises_with_the_load() {
        for boost in [0.8f32, 3.0, 6.0] {
            let mut last = 0.0f32;
            for i in 1..=3000 {
                let m = i as f32 * 0.001;
                let v = assist_map(m, boost);
                assert!(v >= last, "boost {boost}, load {m}: {v} < {last}");
                last = v;
            }
        }
    }

    /// v1: the end-stop is gated by rolling. The lock is a real mechanical
    /// end of travel, so it stays when the bus rolls (measured: +0.33 of full
    /// force past 0.98 at 50 km/h); a parked wheel must not lean against a
    /// wall (measured: 0.053, the parking return alone, kept on purpose so the
    /// wheel stays alive at a standstill).
    #[test]
    fn the_stop_lives_only_when_rolling() {
        let before = settled(50.0, 0.96, 0.0, 300).abs();
        let at = settled(50.0, 1.0, 0.0, 300).abs();
        assert!(at - before > 0.25, "the lock must be there when rolling: {at} - {before}");
        let parked = settled(0.0, 1.0, 0.0, 300).abs();
        assert!(parked < 0.06, "no wall on a parked wheel: {parked}");
    }

    #[test]
    fn the_force_stays_under_the_soft_ceiling() {
        let mut s = ChainState::default();
        let mut peak = 0.0f32;
        let mut x0 = -1.0f32;
        for i in 0..400 {
            let x = -1.0 + i as f32 * 0.005;
            let f = input(80.0, 20.0, 0.0);
            peak = peak.max(step(&mut s, &f, x, x0, DT, rolling_of(80.0)).abs());
            x0 = x;
        }
        assert!(peak <= SOFT_MAX + 1e-6, "{peak}");
    }

    #[test]
    fn the_grip_values() {
        assert_eq!(grip(0.0), 1.0);
        assert!((grip(1.0) - 0.7).abs() < 1e-6);
        assert!((grip(2.0) - 0.3).abs() < 1e-6);
    }

    /// The trace's discovery: the stock force is a function of the position alone
    /// (lateral = K * v^2 * pos), so no gain change could ever make it new. The chain
    /// is built to break that: past the limit of grip the aligning torque FALLS as the
    /// wheel is turned further, at the same speed. A spring, whatever its gain, cannot.
    #[test]
    fn the_force_falls_past_the_limit_which_no_spring_can() {
        let gentle = settled(50.0, 0.15, 0.0, 300).abs();
        let hard = settled(50.0, 0.30, 0.0, 300).abs();
        let past = settled(50.0, 0.45, 0.0, 300).abs();
        assert!(hard < gentle, "the wheel must lighten past the limit: {hard} >= {gentle}");
        assert!(past < hard, "further past, lighter still: {past} >= {hard}");
    }

    /// The other half of A != B: the same position and speed, reached by two
    /// histories, does not feel the same. The tyre's slip is still building after a
    /// fresh entry, so a wheel just thrown into a hard town-speed corner is ~30 %
    /// lighter than one held there - the relaxation the trace asked for.
    #[test]
    fn the_same_position_feels_different_by_history() {
        let mut fresh = ChainState::default();
        let f = input(25.0, lat(25.0, 0.7), 0.0);
        let mut just_entered = 0.0;
        for _ in 0..2 {
            just_entered = step(&mut fresh, &f, 0.7, 0.7, DT, rolling_of(25.0));
        }
        let held = settled(25.0, 0.7, 0.0, 300);
        assert!(
            just_entered.abs() < held.abs() * 0.8,
            "a fresh entry must be lighter: {just_entered} against {held}"
        );
        assert!(held.abs() > 0.05, "the held force must mean something: {held}");
    }

    #[test]
    fn the_block_is_silent_when_off_and_starts_from_silence() {
        let off = FfInput {
            on: false,
            kmh: 30.0,
            lateral_accel: 3.0,
            dt: DT,
            ..Default::default()
        };
        let mut s = ChainState::default();
        assert_eq!(step(&mut s, &off, 0.5, 0.5, DT, rolling_of(30.0)), 0.0);
        for _ in 0..60 {
            step(&mut s, &input(30.0, 3.0, 0.0), 0.5, 0.5, DT, rolling_of(30.0));
        }
        assert_eq!(step(&mut s, &off, 0.5, 0.5, DT, rolling_of(30.0)), 0.0);
        let first = step(&mut s, &input(30.0, 3.0, 0.0), 0.5, 0.5, DT, rolling_of(30.0));
        assert!(first.abs() < 0.3, "{first}");
        assert_eq!(supric_force(&off, 0.5, 0.5, DT, 0.5), 0.0);
    }

    /// A steered axle in a steady right bend, as the game's rigid body holds it.
    fn live_tyre(lat_defl: f32) -> FfTyre {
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

    #[test]
    fn the_real_tyre_takes_over_and_the_fallback_is_the_v9_bit_for_bit() {
        // no live tyre (realistic physics off, an AI copy): the v9 chain, unchanged
        let f = input(40.0, 3.0, 0.0);
        assert!(!f.tyre.live && f.tyre.present == 0);
        let mut s3 = ChainState::default();
        let without = step(&mut s3, &f, 0.5, 0.5, DT, rolling_of(40.0));
        // tyre data present but not live (realistic physics off): the gate is
        // `live`, not the numbers - the v9's moment, bit for bit
        let mut f3 = f;
        f3.tyre = live_tyre(-0.004);
        f3.tyre.live = false;
        let mut s5 = ChainState::default();
        assert_eq!(step(&mut s5, &f3, 0.5, 0.5, DT, rolling_of(40.0)), without);
        // the same state, the game's own tyre live: a different moment at once (the
        // invented one needs frames to build its slip; the real one is already there)
        let mut f2 = f;
        f2.tyre = live_tyre(-0.004);
        let mut s4 = ChainState::default();
        let with = step(&mut s4, &f2, 0.5, 0.5, DT, rolling_of(40.0));
        assert_ne!(with, without);
    }

    #[test]
    fn the_saturated_tyre_lets_go_of_the_wheel() {
        // the game's deflection grows with the cornering until the tyre sits at the
        // friction circle: the moment peaks and falls, as the invented tyre models
        let m = |lat_defl: f32| {
            let mut f = input(40.0, 0.0, 0.0);
            f.tyre = live_tyre(lat_defl);
            tyre_moment(&f.tyre)
        };
        let small = m(-0.002);
        let peak = m(-0.017); // at the axle's friction circle: the trail collapsing
        let slide = m(-0.5); // sliding: the game caps the deflection at the grip
        assert!(small.abs() < peak.abs(), "small {small} peak {peak}");
        assert!(slide.abs() < peak.abs(), "slide {slide} peak {peak}");
        assert!(slide.abs() < 0.001, "at full slide the wheel goes light: {slide}");
    }

    #[test]
    fn a_tyre_in_the_air_carries_no_moment() {
        let mut f = input(40.0, 0.0, 0.0);
        f.tyre = live_tyre(-0.010);
        f.tyre.on_ground = [false, false];
        assert_eq!(tyre_moment(&f.tyre), 0.0);
        // one wheel lifted, one on the road: the axle still speaks, half as loud
        f.tyre.on_ground = [false, true];
        let half = tyre_moment(&f.tyre);
        f.tyre.on_ground = [true, true];
        let full = tyre_moment(&f.tyre);
        // the hands feel the absolute moment: one wheel lifted is half the axle
        assert!(half > 0.0 && (2.0 * half - full).abs() < 1e-6,
            "half {half} full {full}");
    }

    #[test]
    fn the_moment_follows_the_v9_s_sign_convention() {
        // Convention, to be confirmed against the v2 trace's own columns: in a right
        // bend the game holds the patch behind the wheel (lat_defl < 0), the tyre
        // pulls the wheel back toward the centre - negative, like the v9's m_sat.
        let mut f = input(40.0, 0.0, 0.0);
        f.tyre = live_tyre(-0.010);
        let right = tyre_moment(&f.tyre);
        f.tyre = live_tyre(0.010);
        let left = tyre_moment(&f.tyre);
        assert!(right < 0.0, "right bend: {right}");
        assert!(left > 0.0, "left bend: {left}");
        assert!((right + left).abs() < 1e-6, "symmetric: {right} {left}");
    }
}
