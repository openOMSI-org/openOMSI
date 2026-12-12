//! The force feedback model of a wheel: what the rim is told each frame. The steering part
//! (parking drag, self-centring, the steering box's damping) and over it the vibrations -
//! the wheels' jolts, the scripts' shaking and the tremble of the tarmac and the engine
//! (`Micro`), every one of them eased away rather than cut off when it ends.

use super::Controllers;

/// What the force feedback is made of this frame (OMSI's `FF_*` variables of the bus and
/// its speed).
#[derive(Debug, Clone, Copy, Default)]
pub struct FfInput {
    /// Driving (from the driver's seat): the forces are on; else the wheel is let go.
    pub on: bool,
    pub kmh: f32,
    /// Sideways acceleration in the bus frame (m/s^2, right positive).
    pub lateral_accel: f32,
    /// Short jolt from wheel suspension travel or an impact, 0..1.
    pub wheel_bump: f32,
    /// Time since the latest wheel jolt, for a repeatable initial kick.
    pub wheel_bump_age: f32,
    /// Sideways kick on a steered wheel from grazing or hitting a curb, -1..1 (positive
    /// pushes the steering wheel right, negative left).
    pub curb_kick: f32,
    /// `FF_Vib_Amp` 0..1 and `FF_Vib_Period` (hundredths of a second) of the scripts.
    pub vib_amp: f32,
    pub vib_period: f32,
    /// `StreetCond` of the road under the wheels: 0 dry, 1 wet, 2 covered in snow.
    pub street_cond: f32,
    pub surface: Option<u8>,
    /// The engine's speed (rpm; 0 while it is not running).
    pub engine_rpm: f32,
    /// How hard the engine is working (0..1).
    pub engine_load: f32,
    /// The trembling of the tarmac and the engine, worked out here from the four above
    /// (see `Micro`); the caller leaves it at 0.
    pub micro: f32,
    /// The steered axle's tyres as the rigid body sees them (v2): the game's own
    /// slip-angle state, for the wheel to render instead of the invented tyre.
    pub tyre: FfTyre,
    pub dt: f32,
}

/// What the steered axle's tyres are doing this frame, taken from the game's own rigid
/// body (v2). The game integrates every tyre's contact patch (`lat_defl`) in its
/// slip-angle model (`rigid::slip_across`): the patch lags behind the wheel and the
/// tyre pulls back with `C.alpha / sigma x lat_defl` - that force IS the side force the
/// steering feels, capped by the friction ellipse, gone when the wheel locks or spins.
/// OMSI's original variables never say any of this; the rigid body always does, when
/// the "Realistic road physics" setting is on (else it plays OMSI 2's follow-the-wheels
/// body and `realistic` is false: the caller leaves this at `Default` and the steering
/// chain keeps its own invented tyre, the v9's).
#[derive(Debug, Clone, Copy, Default)]
pub struct FfTyre {
    /// Whether the numbers are the live game state at all (no rigid body, an AI copy,
    /// realistic road physics off: all zeros and this false - the chain's fallback).
    pub live: bool,
    /// How many of the pairs below are filled: 0, 1 or 2 steered wheels (left, right).
    pub present: u8,
    /// Each steered wheel's own steering angle this step (rad, positive right): the
    /// Ackermann angle the game gave that wheel, not the hand wheel's position.
    pub steer: [f32; 2],
    /// How far the contact patch lags behind the wheel across (m, positive right): the
    /// game's own tyre state, whose spring force is the real side force.
    pub lat_defl: [f32; 2],
    /// Load on the tyre this step and at rest (N), and what the tyre is built for
    /// (`max_force`, N): the load transfer the wheel feels, and the saturation.
    pub load: [f32; 2],
    pub rest_load: [f32; 2],
    pub rated: [f32; 2],
    /// The wheel's radius (m).
    pub radius: [f32; 2],
    /// The road's own grip factor under the wheel: `mu_scale` x the body's friction.
    pub mu: [f32; 2],
    /// A wheel in the air carries nothing and steers freely.
    pub on_ground: [bool; 2],
    /// Spinning or locked: the friction ellipse has already taken the side's share, and
    /// the deflection the game holds shows it.
    pub slipping: [bool; 2],
    pub locked: [bool; 2],
    /// The body's yaw rate (rad/s, body frame).
    pub yaw_rate: f32,
    /// The curvature the steering asks for this step (1/m, positive right).
    pub kappa: f32,
}

/// The steered axle nearest the front out of the rigid body, as `FfTyre`. The front is
/// where the driver's hands are: the steered wheel with the largest `attach.y` (the
/// hub's forward offset), then every steered wheel of that axle, left then right.
pub fn tyre_state(body: Option<&omsi_sim::rigid::RigidBody>) -> FfTyre {
    let Some(body) = body else { return FfTyre::default() };
    let mut front: Option<usize> = None;
    for (i, w) in body.wheels.iter().enumerate() {
        if !w.steered {
            continue;
        }
        if front.is_none_or(|f| w.attach.y > body.wheels[f].attach.y) {
            front = Some(i);
        }
    }
    let Some(first) = front else { return FfTyre::default() };
    let axle = body.wheel_axle[first];
    let mut t = FfTyre {
        yaw_rate: body.omega.z,
        kappa: body.kappa,
        ..Default::default()
    };
    let mut k = 0;
    for (i, w) in body.wheels.iter().enumerate() {
        if body.wheel_axle[i] != axle || !w.steered || k >= 2 {
            continue;
        }
        t.steer[k] = w.steer;
        t.lat_defl[k] = w.lat_defl;
        t.load[k] = w.load.max(0.0);
        t.rest_load[k] = w.rest_load.max(0.0);
        t.rated[k] = w.max_force.max(1.0);
        t.radius[k] = w.radius.max(0.2);
        t.mu[k] = w.mu_scale * body.friction;
        t.on_ground[k] = w.on_ground;
        t.slipping[k] = w.slipping;
        t.locked[k] = w.locked;
        k += 1;
    }
    t.present = k as u8;
    t.live = body.realistic && k > 0;
    t
}

pub(super) fn surface_rumble(surface: Option<u8>) -> f32 {
    match surface {
        None | Some(1) | Some(6..) => 1.0,
        Some(0) => 0.4,
        Some(2) => 1.8,
        Some(3) => 1.4,
        Some(4) => 1.2,
        Some(_) => 1.6,
    }
}

/// How long (s) a jolt's or a script's vibration eases away once it stops, unless the
/// settings say otherwise (`ff_fade`).
pub(super) const FF_FADE: f32 = 0.28;

/// What is left of a vibration `t` seconds after its source stopped: all of it while it is
/// still coming, then easing away over `fade` seconds. A force that falls to zero in a
/// single step is a jolt of its own - the rim feels it and the wheel's motor clunks - so
/// everything that shakes the wheel once eases out rather than letting go. `fade` 0 is the
/// old behaviour of stopping where it stands.
fn fade_gain(t: f32, fade: f32) -> f32 {
    if fade <= 0.0 {
        return 1.0;
    }
    if t >= fade {
        return 0.0;
    }
    // a smoothstep, so the fade neither starts nor ends with a step of its own
    let k = 1.0 - t / fade;
    k * k * (3.0 - 2.0 * k)
}

/// A script's shaking (`FF_Vib_Amp` and `FF_Vib_Period`) and the little state its fade
/// needs. The scripts write both afresh every frame, so once they stop there is nothing
/// left to ease away unless the last of what they asked for is kept here.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ScriptVib {
    /// The last amplitude the scripts reached the wheel with.
    pub(super) amp: f32,
    /// The period that came with it: the scripts stop writing that too, and a rattle eased
    /// away at the wrong period would not be the one that stopped.
    pub(super) period: f32,
    /// How long ago (s) they last reached the wheel.
    pub(super) t: f32,
}

impl ScriptVib {
    /// What the wheel is told this frame: the retained amplitude eased on the settings'
    /// fade since the scripts went quiet, and the period to shake it at.
    ///
    /// The fade cannot be a gain applied to the incoming amplitude, because that amplitude
    /// is already zero on the frame the scripts stop and any gain leaves zero at zero - the
    /// wheel then drops the shake in a single step, which is the jolt the fade is here to
    /// avoid. It shows on the DirectInput path, where a zero amplitude stops the periodic
    /// effect outright, and on the fallback, whose shake is worked out of the same
    /// amplitude. The fade at zero stops the shake where it stands, as it always did.
    pub(super) fn step(
        &mut self,
        on: bool,
        incoming: f32,
        period: f32,
        fade: f32,
        dt: f32,
    ) -> (f32, f32) {
        let incoming = if on { incoming.clamp(0.0, 1.0) } else { 0.0 };
        if incoming > 0.004 {
            self.amp = incoming;
            if period > 0.0 {
                self.period = period;
            }
            self.t = 0.0;
        } else if on && fade > 0.01 {
            self.t += dt.max(0.0);
        } else {
            self.amp = 0.0;
            self.t = 0.0;
        }
        (self.amp * fade_gain(self.t, fade), self.period)
    }
}

/// The trembling that never stops while the bus runs: the grain of the tarmac under the
/// wheels, and the engine's own buzz coming up through the frame.
///
/// Both are small - a tenth of the wheel's lock at most, and a wheel with a real motor
/// spends most of its travel on parking resistance anyway - and both are fast enough to be
/// felt, which is why a wheel feels them as a buzz and not as a push. A constant-force
/// wheel can only be told one force at a time; a force that changes every few milliseconds
/// comes out of the motor as a tremble rather than as a movement of the wheel, which is
/// what the road is. A slow one is felt as nothing at all: the rim goes where it is told and
/// the hands go with it, so the rate matters more here than the size. And a force that lines
/// up with itself is felt as something solid being carried while one that does not is felt
/// as a loose surface, so most of the road is sines and only a little of it is noise.
///
/// It keeps a little state of its own: the distance the bus has rolled (the grain is read
/// along the road, so a bus standing still feels none of it and the same stretch of tarmac
/// shakes the same way twice) and the engine's angle (so its buzz is at the engine's own
/// rate whatever gear the bus is in, and a script's rpm that twitches does not reach the
/// wheel as a rattle).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Micro {
    /// The distance the bus has rolled (m).
    pub(super) roll: f32,
    /// The engine's speed, with the twitches of the script that writes it taken out (rpm).
    pub(super) rpm: f32,
    /// Where each part of the engine's buzz stands (rad). Each is kept on its own because a
    /// phase reduced on its own rate is exact for that rate, and a phase shared between them
    /// is not: wrap the crank angle into a single turn, then take half or a quarter of it,
    /// and you land on a different half turn every time instead of carrying on.
    pub(super) crank: f32,
    pub(super) firing: f32,
    pub(super) mass: f32,
}

impl Micro {
    /// How much the wheel trembles this frame, of its full lock (-1..1). `road` and
    /// `engine` are the settings' strengths (0 = neither); the rest is what the bus is
    /// doing - `kmh`, the road's `street_cond` (0 dry, 1 wet, 2 snow), the engine's rpm and
    /// how hard it is working.
    pub(super) fn sample(
        &mut self,
        dt: f32,
        kmh: f32,
        street_cond: f32,
        rpm: f32,
        load: f32,
        road: f32,
        engine: f32,
    ) -> f32 {
        let dt = dt.clamp(0.0, 0.1);
        // The grain of the road: nothing at all at a standstill, all of it by 30 km/h, and
        // a wet or snowy road hums under the tyres more than dry asphalt does.
        let v = kmh.abs() / 3.6;
        let drive = (v / 8.5).min(1.0);
        let rough = 0.6 + 0.25 * street_cond.clamp(0.0, 2.0);
        self.roll += v * dt;
        // The road, read along the distance: mostly its ride - the shapes the whole bus is
        // being carried over - and only a seventh its grain. A wheel is told one force at a
        // time, and the difference the driver feels between a bus that feels heavy and one
        // whose wheel rattles is whether that force lines up with itself. Noise never does:
        // read along the road it gives every part of the spectrum a share, and a signal with
        // no shape to it is felt as a loose surface however fast it is felt. A ride made of
        // sines whose lengths do not fit together lines up and never repeats over a stretch
        // of road, and that is what reads as one solid weight being carried. The grain is
        // left in under it, small, because it is what says the road is made of something and
        // not polished. The three lengths are six metres, two and a quarter and nine
        // tenths: the deep ones are the mass, the last is what the tyre feels, and none of
        // them is so short that it comes back as a beat of its own before a wheel cannot be
        // told about it (a hundred times a second, so the 0.1 m grain is let go above 40 Hz,
        // where the 0.9 m one carries the surface on its own).
        let fine = 1.0 - (v / 0.4 / 40.0).clamp(0.0, 1.0);
        let shape = ride(self.roll / 6.0) * 0.34
            + ride(self.roll / 2.2 + 5.3) * 0.26
            + ride(self.roll / 0.9 + 11.9) * 0.4;
        let surface = grain(self.roll / 0.25) * 0.55 + grain(self.roll / 0.1 + 31.7) * 0.45 * fine;
        let tarmac = (shape * 0.85 + surface * 0.15) * drive * rough * 0.25 * road;
        // The engine's buzz, each part on the rate it really runs at: the crankshaft
        // turning, the firing pulses above it, and a low rumble under both standing for the
        // mass the frame works against. A wheel is told its force once a frame, so nothing
        // above about 28 Hz can be carried at all and each part is let go as it reaches for
        // it; above the revs where that has happened the crank and the pulses are both gone
        // and what is left is the low rumble.
        let turn = std::f32::consts::TAU * dt;
        self.rpm += (rpm.clamp(0.0, 4500.0) - self.rpm) * (dt / 0.08).min(1.0);
        let spin = |p: &mut f32, per_turn: f32| {
            *p = (*p + self.rpm / per_turn * turn).rem_euclid(std::f32::consts::TAU)
        };
        // a wheel is told its force once a frame, so nothing above about 28 Hz can be
        // carried at all and each part is let go over the last stretch before that
        let room = |f: f32| 1.0 - ((f - 28.0) / 7.0).clamp(0.0, 1.0);
        spin(&mut self.crank, 60.0);
        spin(&mut self.firing, 30.0);
        spin(&mut self.mass, 240.0);
        let running = ((self.rpm - 150.0) / 400.0).clamp(0.0, 1.0);
        // an engine working against its mounts twists harder than one idling
        let mount = 0.7 + 0.6 * load.clamp(0.0, 1.0);
        let lump = 0.6 + 0.4 * (self.rpm / 2400.0).clamp(0.0, 1.0);
        let hum = running
            * mount
            * lump
            * (self.crank.sin() * room(self.rpm / 60.0) * 0.03
                + self.firing.sin() * room(self.rpm / 30.0) * 0.02
                + self.mass.sin() * (self.rpm / 2400.0).min(1.0) * 0.055)
            * engine;
        tarmac + hum
    }
}

/// The ride of the road under the wheels: smooth, always moving, and never the same twice.
///
/// Where `grain` reads the surface, this reads the shape. It is sines whose lengths do not
/// fit into one another, so it never repeats itself over a stretch of road and never jumps
/// either. Its sum is 1 at the very most, so it can be mixed by eye.
fn ride(x: f32) -> f32 {
    let t = std::f32::consts::TAU * x;
    t.sin() * 0.55 + (t * 1.7 + 1.3).sin() * 0.3 + (t * 2.9 + 4.2).sin() * 0.15
}

/// Value noise along one line, -1..1. The grain of a road surface is not a sine wave, and
/// a wheel handed the same sine wave every few metres reads it as a whine from the gearbox
/// rather than as tarmac.
fn grain(x: f32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let s = f * f * (3.0 - 2.0 * f); // the lattice's points, eased into one another
    let a = lattice(i as i32);
    let b = lattice(i as i32 + 1);
    (a + (b - a) * s) * 2.0 - 1.0
}

/// One point of the grain's lattice, hashed from its place in whole metres (so a long
/// drive does not walk the pattern off).
fn lattice(i: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x27d4_eb2d) ^ 0x9e37_79b1;
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    (h >> 8) as f32 / 16_777_216.0
}

/// Front-wheel contact reaches the steering linkage directly; rear-wheel contact
/// reaches it through the bus body at a lower strength.
impl Controllers {
    /// The wheels' jolt this frame (None: not driving, the travel is settled anew on return).
    pub fn wheel_bump(
        &mut self,
        vehicle: Option<&omsi_sim::vehicle::VehicleInstance>,
        kmh: f32,
        dt: f32,
    ) -> f32 {
        let Some(vehicle) = vehicle else {
            self.settled.clear();
            return 0.0;
        };
        let mut travel = Vec::new();
        if let Some(body) = vehicle.rigid.as_ref() {
            travel.extend(body.wheels.iter().map(|w| w.compression));
        }
        // A coupled axle is kinematic: its suspension travel is written to the leading
        // vehicle's `Axle_Suspension_*` variables, not to a `RigidBody` wheel (#3745).
        vehicle.trailer_bump_travel(&mut travel);
        bump_from_travel(&mut self.settled, vehicle.rigid.as_ref(), travel, kmh, dt)
    }

    /// Signed sideways kick on the steering linkage when a steered wheel hits or grazes a
    /// curb (-1..1: positive pushes the wheel right, negative left), scaled by impact speed
    /// and contact angle even at low crawling speeds (3-4 km/h).
    pub fn curb_kick(&self, body: Option<&omsi_sim::rigid::RigidBody>) -> f32 {
        let Some(body) = body.filter(|b| !b.wheel_impacts.is_empty()) else {
            return 0.0;
        };
        curb_kick_for(body.orientation, &body.wheel_impacts, |i| {
            body.wheels.get(i).is_some_and(|w| w.steered)
        })
    }
}

pub(super) fn curb_kick_for(
    orientation: glam::Quat,
    impacts: &[omsi_sim::rigid::Impact],
    is_steered: impl Fn(usize) -> bool,
) -> f32 {
    let body_right = orientation * glam::Vec3::X;
    impacts
        .iter()
        .filter_map(|hit| {
            if !is_steered(hit.obstacle) {
                return None;
            }
            // `hit.push` points into the obstacle; `-hit.push` pushes the tyre back out.
            let n = -hit.push;
            let side = n.dot(body_right).clamp(-1.0, 1.0);
            let speed = ((hit.speed - 0.04) / 0.8).clamp(0.0, 1.0).sqrt();
            Some(side * speed)
        })
        .sum::<f32>()
        .clamp(-1.0, 1.0)
}

/// One frame's jolt from the compression samples, lead wheels first and coupled axles after
/// them. A steered wheel reaches the linkage directly; the others, including every coupled
/// axle (which has no impact records), reach it through the body at a lower strength.
fn bump_from_travel(
    settled: &mut Vec<f32>,
    body: Option<&omsi_sim::rigid::RigidBody>,
    travel: Vec<f32>,
    kmh: f32,
    dt: f32,
) -> f32 {
    let lead = body.map_or(0, |b| b.wheels.len());
    let ripples = settle(settled, &travel, dt);
    ripples
        .into_iter()
        .enumerate()
        .map(|(i, ripple)| {
            let (weight, impact) = match body.filter(|_| i < lead) {
                Some(body) => {
                    let impact = body
                        .wheel_impacts
                        .iter()
                        .filter(|hit| hit.obstacle == i)
                        .map(|hit| hit.speed)
                        .fold(0.0, f32::max);
                    (if body.wheels[i].steered { 1.0 } else { 0.55 }, impact)
                }
                None => (0.55, 0.0),
            };
            bump_strength(ripple, impact, kmh) * weight
        })
        .fold(0.0, f32::max)
}

/// How far each wheel's travel leaves where it settled (a 1-2 cm road seam is no jolt).
fn settle(settled: &mut Vec<f32>, travel: &[f32], dt: f32) -> Vec<f32> {
    if settled.len() != travel.len() {
        *settled = travel.to_vec();
    }
    let k = 1.0 - (-dt.max(0.0) / 0.1).exp();
    travel
        .iter()
        .zip(settled.iter_mut())
        .map(|(t, s)| {
            let ripple = t - *s;
            *s += ripple * k;
            ripple
        })
        .collect()
}

fn bump_strength(ripple: f32, impact_speed: f32, kmh: f32) -> f32 {
    let suspension = ((ripple.abs() - 0.012) / 0.09).clamp(0.0, 1.0);
    let impact = ((impact_speed - 0.12) / 1.1).clamp(0.0, 1.0);
    suspension.max(impact) * (kmh.abs() / 4.0).clamp(0.0, 1.0)
}

/// How much of the full force `FF_Vib_Amp` 1 shakes the wheel with.
pub(super) const VIB_SHARE: f32 = 0.25;

/// Per-wheel force feedback tuning, `[openOMSI.FFTuning]` in gamectrler.cfg (OMSI 2 ignores it).
///
/// Wheels differ more than the bus does: a direct-drive base passes on the smallest force
/// as it is, while a belt- or gear-driven one swallows the first few per cent of its range
/// in friction, and a light rim swings past the centre where a heavy one settles. So the
/// parts of the steering force can be weighted per wheel, a wheel that loses small forces
/// can have them lifted past its dead zone, and a wheel that buzzes on a frame-rate force
/// can have the steering part smoothed. The vibrations are not touched: they are
/// `[FFScale]`'s second value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfTune {
    /// Self-centring (the tyres' aligning torque and the turn's lateral pull), 0..2.
    pub centring: f32,
    /// The steering box's damping, the quick return's included, 0..3.
    pub damping: f32,
    /// The tyres' scrub when the wheel is turned, which is what a parked bus is made of, 0..2.
    pub parking: f32,
    /// 0..0.2: lifts small steering forces above a belt or gear wheel's dead zone.
    pub min_force: f32,
    /// Seconds 0..0.05: a one-pole low-pass on the steering part only.
    pub smoothing: f32,
    /// The v9 steering chain (ffb_supric.rs): 0..1 blends it over the stock return
    /// torque (above 1 stays at 1). 0 = off (bit-for-bit the stock force).
    pub supric: f32,
}

impl Default for FfTune {
    fn default() -> Self {
        Self {
            centring: 1.0,
            damping: 1.0,
            parking: 1.0,
            min_force: 0.0,
            smoothing: 0.0,
            supric: 0.0,
        }
    }
}

impl FfTune {
    /// Each value's range, in the order of the file's lines.
    pub const RANGES: [(f32, f32); 6] =
        [(0.0, 2.0), (0.0, 3.0), (0.0, 2.0), (0.0, 0.2), (0.0, 0.05), (0.0, 2.0)];

    /// The values in the order the file keeps them.
    pub fn values(&self) -> [f32; 6] {
        [
            self.centring,
            self.damping,
            self.parking,
            self.min_force,
            self.smoothing,
            self.supric,
        ]
    }

    /// From the file's order, each value brought into its range (a value that is no number
    /// at all, or missing, is the default).
    pub fn from_values(values: &[f32]) -> FfTune {
        let d = FfTune::default().values();
        let v: [f32; 6] = std::array::from_fn(|i| {
            let (lo, hi) = FfTune::RANGES[i];
            // (+ 0.0: a -0 is written "-0.000", which is no default to the file)
            values
                .get(i)
                .copied()
                .filter(|v| !v.is_nan())
                .map_or(d[i], |v| v.clamp(lo, hi) + 0.0)
        });
        FfTune {
            centring: v[0],
            damping: v[1],
            parking: v[2],
            min_force: v[3],
            smoothing: v[4],
            supric: v[5],
        }
    }

    /// The same tuning with every value in its range.
    pub fn clamped(&self) -> FfTune {
        FfTune::from_values(&self.values())
    }
}

/// The force on a wheel as the bus feels it, with the stock tuning and no smoothing (the
/// tests' way into `tuned_wheel_force`).
#[cfg(test)]
pub(super) fn wheel_force(
    f: &FfInput,
    x: f32,
    x0: f32,
    t: &mut f32,
    k_springs: f32,
    k_effects: f32,
) -> f32 {
    tuned_wheel_force(
        f,
        x,
        x0,
        t,
        &mut 0.0,
        k_springs,
        k_effects,
        &FfTune::default(),
    )
}

/// The force on a wheel standing at `x` (-1 full left .. 1), `x0` the frame before: -1..1.
/// Tyre scrub resists turning the wheel at a standstill and falls away once the bus rolls.
/// Self-aligning torque then returns the wheel to centre, with a softer response near full
/// lock and feedback from the bus's lateral acceleration. On top of that come front-wheel
/// jolts, the scripts' shaking and the tremble of the tarmac and the engine.
///
/// `tune` weights the parts of the steering force for this wheel; `smoothed` is the
/// steering force its low-pass last handed on, kept by the caller beside `t`. With the
/// default tuning the force is the very same as it was before the tuning existed: every
/// weight is a multiplication by one, which changes no bit of a float.
#[allow(clippy::too_many_arguments)]
pub(super) fn tuned_wheel_force(
    f: &FfInput,
    x: f32,
    x0: f32,
    t: &mut f32,
    smoothed: &mut f32,
    k_springs: f32,
    k_effects: f32,
    tune: &FfTune,
) -> f32 {
    let dt = f.dt.max(1e-3);
    let v = f.kmh.abs();
    let x = x.clamp(-1.0, 1.0);
    // A parked bus has no rolling self-aligning torque. Ignore tiny physics
    // speed fluctuations, then smoothly restore the usual forces by 5 km/h.
    let rolling = ((v - 0.5) / 4.5).clamp(0.0, 1.0);
    let rolling = rolling * rolling * (3.0 - 2.0 * rolling);
    // At road speed, power steering gives the driver a firmer sense of direction.
    // Keep parking and town-speed forces familiar while separating 70 km/h from 10 km/h.
    let road_speed = ((v - 20.0) / 50.0).clamp(0.0, 1.0);
    // The tyres' aligning torque is their side force times the pneumatic trail, and the side
    // force grows with the speed through the turn: crawling round a corner it is the caster
    // alone that brings the wheel back, slowly - the bus driver lets the wheel slide back
    // through the hands. Firmer only as the speed builds (#2103: a strong pull at town speed
    // snapped the wheel back as if the tyres had no grip).
    let spring_strength = (0.12 + 0.38 * v / (v + 20.0)) * (1.0 + 0.5 * road_speed);
    let moving_steering_gain = 1.0 + 0.18 * v / (v + 8.0);
    // More return torque at small and medium angles, where wheel friction can
    // otherwise stop the return. Compensate wheel friction near the centre with
    // a smooth extra torque, tapered away at larger angles. It crosses zero
    // continuously so there is no fixed kick when the wheel passes the centre.
    let centre_return = 0.025 * x / (x * x + 0.004 * 0.004).sqrt() / (1.0 + (x / 0.12).powi(4));
    // The tyre cannot self-align the steering while the bus is stationary. Preserve
    // parking drag against wheel movement, and bring the spring back as it rolls.
    let spring = -(spring_strength * x / (0.5 + 1.15 * x.abs()) + centre_return) * rolling;
    let road_align =
        -(f.lateral_accel / 9.81).clamp(-0.45, 0.45) * 0.25 * (v / 5.0).clamp(0.0, 1.0) * rolling;
    // Assisted steering should not demand ever more hand force near full lock.
    let lock_assist = 1.0 / (1.0 + 0.55 * x * x);
    let turning_speed = ((x - x0) / dt).clamp(-4.0, 4.0);
    // Without a steering-column torque sensor, motion away from the centre is our
    // indication that the driver is actively turning. Assist that motion, but keep
    // the full self-aligning torque when the wheel is held or let go.
    let turning_out = (x * turning_speed * 2.0).clamp(0.0, 1.0);
    let assist = 1.0 - (0.4 - 0.16 * (v / 80.0).min(1.0)) * turning_out;
    let parking_drag = 0.018 + 0.12 / (1.0 + (v / 6.0).powi(2));
    // Once rolling, reduce drag on return so it does not cancel the centring
    // force. At a standstill, resist motion equally in either direction.
    let returning = x * turning_speed < 0.0;
    let drag = -turning_speed * parking_drag * if returning { 1.0 - 0.8 * rolling } else { 1.0 };
    // Keep some damping on return as well as when turning out. Reducing all
    // resistance on return lets a quick wheel overshoot and oscillate around
    // the centre, especially when force commands arrive at a low frame rate.
    // This only resists motion: it adds no holding force or parked centring.
    // A wheel let go comes back through the steering box's hydraulic damping: more of it
    // on the way back, so that it settles at the centre instead of swinging past (#2103).
    // (only on a wheel coming back quickly, fading out across the centre: the last slow
    // degrees of a return are left to the centring, which a wheel's own friction would
    // otherwise stop short)
    let back = ((0.03 - x * turning_speed.signum()) / 0.06).clamp(0.0, 1.0);
    let fast_back = 0.35
        * (turning_speed.abs() - 0.15).max(0.0)
        * turning_speed.signum()
        * back
        * back
        * (3.0 - 2.0 * back);
    let damping = -(0.03 * turning_speed + fast_back) * rolling;
    *t += dt;
    let period = (f.vib_period * 0.01).max(0.02);
    let shake = f.vib_amp.clamp(0.0, 1.0) * VIB_SHARE * (std::f32::consts::TAU * *t / period).sin();
    // Preserve small road details while softening kerb-sized peaks. One short
    // kick and rebound feels less like a continuously shaking wheel mount.
    let bump = f.wheel_bump.clamp(0.0, 1.0).sqrt()
        * 0.46
        * (std::f32::consts::TAU * f.wheel_bump_age * 6.5).cos();
    let tune = tune.clamped();
    // The real tyre (v3, ffb_supric.rs): the game's own front-axle state, when
    // it is live ("Realistic road physics"), modulates the stock return torque
    // instead of replacing it. The best sims build the steering force out of the
    // front tyres' self-aligning moment, and its key message is that the wheel
    // LIGHTENS as the tyre closes on its friction circle (the pneumatic trail
    // collapsing), heavier under load transfer, loose with a wheel locked or in
    // the air. `tyre_gain` carries that onto the stock force as a strictly
    // positive multiplier in 0.55..1.40: the force keeps the stock's sign and
    // its dissipation, so the wheel cannot run away from it - the v9 chain,
    // which replaced the stock force and its signs wholesale, could and did.
    // `supric` 0..1 blends the modulation (above 1 stays at 1); at 0, or when
    // the tyre state is not live, the stock branch runs, bit for bit. The
    // stock drag and damping stay at full strength at every blend: the wheel
    // keeps its dissipation always.
    let mut steering = if tune.supric > 0.0 {
        let k = super::ffb_supric::tyre_gain(f, dt);
        let w = tune.supric.min(1.0);
        let k = 1.0 + (k - 1.0) * w;
        ((spring + road_align) * k * tune.centring * lock_assist * assist + drag * tune.parking)
            * moving_steering_gain
            + damping * tune.damping
    } else {
        ((spring + road_align) * tune.centring * lock_assist * assist + drag * tune.parking)
            * moving_steering_gain
            + damping * tune.damping
    };
    // A belt- or gear-driven wheel loses the first few per cent of its force in its own
    // friction, so the last degrees of a return and the light pull of a gentle curve never
    // reach the hands. Lift every force past that by `min_force`, eased in over a force
    // window: the stock's first 2 % of force, widened under the v9 model (0.1 at the full
    // blend), whose near-flat curve near the centre would otherwise turn the stock's
    // quick lift into a step of position - the very staircase the model is here to remove.
    // It is kept at full strength at every blend: it compensates the wheel's own hardware
    // (the G29's belt), which the chain's software column friction does not replace.
    if tune.min_force > 0.0 {
        let window = 0.02 + tune.supric.min(1.0) * 0.08;
        let k = (steering.abs() / window).clamp(0.0, 1.0);
        steering += tune.min_force * steering.signum() * k * k * (3.0 - 2.0 * k);
    }
    // A wheel that buzzes on a force changing at the frame rate is handed the steering part
    // through a low-pass of its own; the vibrations stay sharp, since they are the point.
    steering = if tune.smoothing > 0.0 {
        *smoothed + (steering - *smoothed) * (1.0 - (-dt / tune.smoothing).exp())
    } else {
        steering
    };
    *smoothed = steering;
    let curb = f.curb_kick.clamp(-1.0, 1.0) * 0.65;
    let steer = if curb == 0.0 {
        steering
    } else {
        steering + curb
    };
    let micro = f.micro.clamp(-1.0, 1.0);
    let force = (steer * k_springs.clamp(0.0, 2.0)
        + (shake + bump + micro) * k_effects.clamp(0.0, 2.0))
        .clamp(-1.0, 1.0);
    // FFB v4: with `OMSI_FFB_BRAIN` the external program owns the force. The
    // game still computes and hands on this value - as its own intent, into
    // the state file - and the brain's file decides what the wheel feels.
    super::ffb_shm::export(f, x, x0, force);
    force
}

#[cfg(test)]
#[path = "ffb_tests.rs"]
mod ffb_tests;

#[cfg(test)]
#[path = "curb_kick_tests.rs"]
mod curb_kick_tests;
