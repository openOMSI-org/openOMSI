//! Particle systems: `[smoke]` and `[particle_emitter]` of vehicles and scenery objects, as
//! OMSI runs them (TRauch / TRauchInst: the original emits, the original sets a particle
//! off, the original moves it). An emitter keeps at most 100 particles. A particle leaves along
//! the emitter's direction at its speed plus a random spread; every frame its velocity is
//! multiplied by the brake factor raised to 20 times the frame's seconds (Omsi.exe keeps
//! 20 ln(brake) per emitter, 0x5a145c, and takes e to that times dt, 0x5a238c: the factor
//! is per twentieth of a second, whatever the frame rate) and gravity pulls it down (a
//! negative factor makes it rise); it grows from its start size by `size_grow` a second, and
//! its alpha goes linearly from the initial value at birth to the final one at the end of
//! its life (0x5a183c). Its picture is turned by a random angle (0x5a1d54).
//!
//! Nothing stops one at the ground: Omsi.exe lets it fall on through the road until its
//! life is over (0x5a238c moves it and tests nothing but its age). Each particle remembers
//! the height of the ground under the place it was set off from, though - the plane its
//! owner stands on - so that the renderer can let it fade out into the road instead of
//! being cut off by it in a straight line (see `omsi_render::SmokeParticle::ground`).

use glam::{DVec3, Mat4, Vec3};
use omsi_model::{ParticleSystemDef, PsRange, PsValue};
use std::sync::RwLock;

/// Particles an emitter keeps at most (OMSI's 100).
pub const MAX_PER_EMITTER: usize = 100;
/// How many times a second a particle's brake factor slows it (Omsi.exe 0x5a145c keeps
/// 20 ln(brake), of a brake no lower than 0.1).
const BRAKE_RATE: f32 = 20.0;
/// The lowest brake factor Omsi.exe takes (0x5a145c).
const BRAKE_MIN: f32 = 0.1;

/// A burst has all its particles up to here (m); farther off, fewer.
const BURST_FULL: f32 = 250.0;

/// The share of a burst's particles set off this far from the camera: a town's fireworks
/// put over 100 000 sparks in the air at once, most of them a pixel wide.
fn burst_share(dist: f32, room: f32) -> f32 {
    // (a rocket over the camera still opens when the sky is full)
    let near = if dist <= BURST_FULL { 0.5 } else { 0.0 };
    (BURST_FULL * room / dist.max(1.0)).clamp((0.25 * room).max(near), 1.0)
}

/// The room left for bursts (1 to 0) with `live` particles in the air and a ceiling of
/// `most`: all of it up to half the ceiling, none at the ceiling. The far bursts thin out
/// first, and the near ones keep half of theirs (`burst_share`).
pub fn burst_room(live: usize, most: usize) -> f32 {
    (2.0 - 2.0 * live as f32 / most.max(1) as f32).clamp(0.0, 1.0)
}

/// Where the camera is: emitters farther than their `calc_dist` send no new particles.
static EYE: RwLock<Option<DVec3>> = RwLock::new(None);

pub fn set_eye(p: DVec3) {
    *EYE.write().unwrap_or_else(|e| e.into_inner()) = Some(p);
}

fn eye() -> Option<DVec3> {
    *EYE.read().unwrap_or_else(|e| e.into_inner())
}

/// How much of its spray the road gives a tyre at world (x, y, z): 0 on dry or damp road, or
/// under a bridge, 1 deep in a puddle.
pub type RoadWater = std::sync::Arc<dyn Fn(f64, f64, f64) -> f32 + Send + Sync>;

/// The water on the roads, as `set_road_water` has it.
static ROAD_WATER: RwLock<Option<RoadWater>> = RwLock::new(None);

/// The water the tyre spray comes from (the game's, every frame; None: no scaling). The
/// stock scripts switch a wheel's `[smoke]` spray on for any wet road (`StreetCond` above 0,
/// `tire_wet_freq` = the speed) and leave it on for as long as the road is not quite dry, in
/// rain and long after it; with this each such emitter sprays as much as the water under it.
pub fn set_road_water(f: Option<RoadWater>) {
    *ROAD_WATER.write().unwrap_or_else(|e| e.into_inner()) = f;
}

/// Whether a particle system is a wheel's spray: driven by `tire_wet_freq` / `tire_wet_live`.
pub fn is_tyre_spray(def: &ParticleSystemDef) -> bool {
    let wet = |v: &PsValue| matches!(v, PsValue::Var(n) if n.as_bytes().get(..8).is_some_and(|p| p.eq_ignore_ascii_case(b"tire_wet")));
    wet(&def.freq.0) || wet(&def.life.0)
}

/// Whether a particle system is the exhaust: driven by `auspuff_*` (the stock scripts) or
/// `exhaust_*` (add-ons, cars).
pub fn is_exhaust(def: &ParticleSystemDef) -> bool {
    matches!(&def.freq.0, PsValue::Var(n) if ["auspuff", "exhaust"]
        .iter()
        .any(|w| n.get(..7).is_some_and(|p| p.eq_ignore_ascii_case(w))))
}

#[derive(Debug, Clone)]
pub struct Particle {
    pub pos: DVec3,
    pub vel: Vec3,
    pub age: f32,
    pub life: f32,
    pub size0: f32,
    pub grow: f32,
    pub alpha0: f32,
    pub alpha1: f32,
    pub color: [f32; 3],
    pub brake: f32,
    pub gravity: f32,
    /// The angle its picture is turned by about the line of sight (radians, 0..2 pi; drawn
    /// so by Omsi.exe, 0x5a1d54 -> 0x5a2b5c).
    pub spin: f32,
    /// How many times as thick it is drawn: 1, more for a damaged engine's black smoke (one
    /// puff of `rauch.tga` hides a sixth of what is behind it at most).
    pub dense: f32,
    /// World z of the ground under where it was set off (the plane its owner stands on;
    /// minus infinity where it has none).
    pub ground: f64,
    /// Glass that has come to lie on the ground.
    pub lying: bool,
}

/// Glass that found no ground is given up after this long (s).
const GLASS_FALL_MAX: f32 = 4.0;

impl Particle {
    /// A piece of glass moved: it hops once or twice on the ground and then lies there.
    fn land(&mut self) {
        if self.pos.z > self.ground || self.vel.z > 0.0 {
            return;
        }
        self.pos.z = self.ground;
        self.lying = self.vel.z > -1.0;
        self.vel = if self.lying {
            Vec3::ZERO
        } else {
            self.vel * Vec3::new(0.4, 0.4, -0.2)
        };
    }

    /// Its width (m): the start size plus the growth over its age.
    pub fn size(&self) -> f32 {
        (self.size0 + self.grow * self.age).max(0.0)
    }

    pub fn alpha(&self) -> f32 {
        let t = (self.age / self.life.max(1e-3)).clamp(0.0, 1.0);
        (self.alpha0 + (self.alpha1 - self.alpha0) * t).clamp(0.0, 1.0) * self.dense
    }
}

#[derive(Debug, Clone)]
pub struct Emitter {
    pub def: std::sync::Arc<ParticleSystemDef>,
    pub particles: Vec<Particle>,
    /// Particles owed from fractions of frames.
    carry: f32,
    /// The burst of a free emitter has gone off.
    burst_done: bool,
    /// Where and how fast its particles were going when they ended this frame, and the
    /// ground under them (for an emitter attached in burst mode).
    ended: Vec<(DVec3, Vec3, f64)>,
}

/// The weather's wind (m/s, world, x east y north), as the air the particles move in
/// (`set_wind`): smoke drifts with it.
static WIND: std::sync::Mutex<[f32; 3]> = std::sync::Mutex::new([0.0; 3]);

/// The wind the particles drift in from now on (the weather's, every frame).
pub fn set_wind(w: Vec3) {
    *WIND.lock().unwrap_or_else(|e| e.into_inner()) = w.to_array();
}

/// The particle systems of one vehicle part or scenery object.
#[derive(Debug, Clone, Default)]
pub struct ParticleSet {
    pub emitters: Vec<Emitter>,
    rng: u64,
    quiet: bool,
    /// See [`burst_room`]: 1 unless the owner shares a ceiling with others.
    pub burst_room: f32,
}

fn eval(v: &PsValue, value: &dyn Fn(&str) -> f32) -> f32 {
    match v {
        PsValue::Const(x) => *x,
        PsValue::Var(n) => value(n),
    }
}

impl Emitter {
    pub(crate) fn new(def: ParticleSystemDef) -> Emitter {
        Emitter {
            def: def.into(),
            particles: Vec::new(),
            carry: 0.0,
            burst_done: false,
            ended: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn end_burst(&mut self) {
        self.burst_done = true;
    }
}

impl ParticleSet {
    pub fn new(defs: Vec<ParticleSystemDef>, seed: u64) -> ParticleSet {
        ParticleSet {
            emitters: defs.into_iter().map(Emitter::new).collect(),
            rng: seed | 1,
            quiet: false,
            burst_room: 1.0,
        }
    }

    /// Each emitter starts somewhere in its period: neighbours do not fire together.
    pub fn out_of_step(mut self) -> ParticleSet {
        // (the first numbers of seeds that differ in a low bit are the same)
        for _ in 0..8 {
            self.rand();
        }
        for i in 0..self.emitters.len() {
            self.emitters[i].carry = (self.rand() + 1.0) * 0.5;
        }
        self
    }

    /// Whether an update would send anything off: a free emitter within reach of the camera
    /// has a frequency above 0, or its burst still to come.
    pub fn wakes(&self, origin: DVec3, rot: Mat4, value: &dyn Fn(&str) -> f32) -> bool {
        let eye = eye();
        self.emitters.iter().any(|e| {
            let def = &e.def;
            if def.attach.is_some() {
                return false;
            }
            let own = origin + rot.transform_vector3(Vec3::from(def.pos)).as_dvec3();
            if eye.is_some_and(|eye| (own - eye).length() > def.calc_dist.max(50.0) as f64) {
                return false;
            }
            let timed = def.freq.0 != PsValue::Const(0.0);
            (def.burst.is_some() && !e.burst_done && !timed) || eval(&def.freq.0, value) > 0.0
        })
    }

    /// The last update left nothing in the air and no emitter could send anything off.
    pub fn quiet(&self) -> bool {
        self.quiet
    }

    pub fn is_empty(&self) -> bool {
        self.emitters.is_empty()
    }

    /// Add an emitter after the model's own (the realistic damage's smoke and glass
    /// crumbs); its index. It may be attached to none of them: the model's own keep their
    /// indices.
    pub fn push(&mut self, def: ParticleSystemDef) -> usize {
        self.emitters.push(Emitter::new(ParticleSystemDef {
            attach: None,
            ..def
        }));
        self.emitters.len() - 1
    }

    /// An emitter of glass crumbs whose burst has gone off and left nothing.
    pub(crate) fn spent_glass(&mut self) -> Option<&mut Emitter> {
        (self.emitters.iter_mut()).find(|e| e.def.glass && e.burst_done && e.particles.is_empty())
    }

    pub fn live(&self) -> usize {
        self.emitters.iter().map(|e| e.particles.len()).sum()
    }

    /// Nothing in the air any more (its owner is switched off).
    pub fn clear(&mut self) {
        for e in &mut self.emitters {
            e.particles.clear();
            e.ended.clear();
        }
        self.quiet = true;
    }

    /// Live particles of every emitter, and whether each glows (`--PS_emissive--`) and its
    /// picture.
    pub fn particles(&self) -> impl Iterator<Item = (&Particle, &ParticleSystemDef)> {
        self.emitters
            .iter()
            .flat_map(|e| e.particles.iter().map(move |p| (p, &*e.def)))
    }

    /// -1..1
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        ((self.rng >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }

    fn draw(&mut self, r: &PsRange, value: &dyn Fn(&str) -> f32) -> f32 {
        let (base, spread) = (eval(&r.0, value), eval(&r.1, value));
        base + spread * self.rand()
    }

    /// One frame: age and move the particles and send new ones off. `origin` and `rot` place
    /// the owner (a vehicle's frame: x right, y forward, z up), `value` reads its variables.
    /// The ground is the owner's own z = 0 (a scenery object stands on it).
    pub fn update(&mut self, dt: f32, origin: DVec3, rot: Mat4, value: &dyn Fn(&str) -> f32) {
        self.update_over(dt, origin, rot, &|| [0.0; 3], value);
    }

    /// `update` for an owner whose ground is the plane z = p[0] + p[1] x + p[2] y of its own
    /// frame (a vehicle's: where its wheels touch the road, see
    /// `VehicleInstance::contact_plane`). `ground` is asked at most once, and only when a
    /// particle is set off from the emitter itself.
    pub fn update_over(
        &mut self,
        dt: f32,
        origin: DVec3,
        rot: Mat4,
        ground: &dyn Fn() -> [f32; 3],
        value: &dyn Fn(&str) -> f32,
    ) {
        if self.emitters.is_empty() || dt <= 0.0 {
            return;
        }
        let mut plane: Option<[f32; 3]> = None;
        let mut sending = false;
        let eye = eye();
        let wind = Vec3::from(*WIND.lock().unwrap_or_else(|e| e.into_inner()));
        let road_water = ROAD_WATER.read().unwrap_or_else(|e| e.into_inner()).clone();
        for i in 0..self.emitters.len() {
            // move what is there
            let mut ended = Vec::new();
            {
                let e = &mut self.emitters[i];
                let glass = e.def.glass;
                // (an emitter's particles share their brake: one `powf` for the lot)
                let mut slowed = (f32::NAN, 0.0);
                e.particles.retain_mut(|p| {
                    p.age += dt;
                    if p.age >= p.life || (glass && !p.lying && p.age > GLASS_FALL_MAX) {
                        ended.push((p.pos, p.vel, p.ground));
                        return false;
                    }
                    if p.lying {
                        return true;
                    }
                    // (braked against the air, which moves with the wind: smoke drifts off
                    // with it - it rose straight up in a gale, #1798)
                    if p.brake != slowed.0 {
                        slowed = (p.brake, p.brake.clamp(BRAKE_MIN, 1.5).powf(dt * BRAKE_RATE));
                    }
                    p.vel = wind + (p.vel - wind) * slowed.1;
                    p.vel.z -= 9.81 * p.gravity * dt;
                    p.pos += p.vel.as_dvec3() * dt as f64;
                    if glass {
                        p.land();
                    }
                    true
                });
                e.ended = ended;
            }
            let def = self.emitters[i].def.clone();
            let own = origin + rot.transform_vector3(Vec3::from(def.pos)).as_dvec3();
            if let Some(eye) = eye {
                if (own - eye).length() > def.calc_dist.max(50.0) as f64 {
                    continue;
                }
            }
            let dir = rot
                .transform_vector3(Vec3::from(def.dir))
                .normalize_or_zero();
            // where new particles start: the emitter itself, or the particles of the one it
            // is attached to - and the ground under them: the owner's under the emitter, a
            // parent particle's own
            let mut freq = eval(&def.freq.0, value).max(0.0);
            if let Some(water) = road_water
                .as_ref()
                .filter(|_| freq > 0.0 && is_tyre_spray(&def))
            {
                let k = water(own.x, own.y, own.z);
                freq *= if k.is_finite() {
                    k.clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            let mut sources: Vec<(DVec3, Vec3, f64)> = Vec::new();
            let mut burst_sources: Vec<(DVec3, Vec3, f64)> = Vec::new();
            match def.attach {
                Some((parent, mode)) if parent < i => {
                    let pe = &self.emitters[parent];
                    match mode {
                        1 => burst_sources = pe.ended.clone(),
                        _ => {
                            sources = pe
                                .particles
                                .iter()
                                .map(|p| (p.pos, if mode == 2 { -p.vel } else { dir }, p.ground))
                                .collect()
                        }
                    }
                }
                Some(_) => {}
                None => {
                    // (the fireworks' controller: its script holds the frequency at 0 most days)
                    let timed = def.freq.0 != PsValue::Const(0.0);
                    let bursts = !self.emitters[i].burst_done && def.burst.is_some() && !timed;
                    // (asked for only when something will be set off from here)
                    let floor = if freq > 0.0 || bursts {
                        let g = *plane.get_or_insert_with(ground);
                        let under = Vec3::new(
                            def.pos[0],
                            def.pos[1],
                            g[0] + g[1] * def.pos[0] + g[2] * def.pos[1],
                        );
                        origin.z + rot.transform_vector3(under).z as f64
                    } else {
                        f64::NEG_INFINITY
                    };
                    sources.push((own, dir, floor));
                    if bursts {
                        burst_sources.push((own, dir, floor));
                        self.emitters[i].burst_done = true;
                    }
                }
            }
            // continuous emission
            let mut n = 0usize;
            if freq > 0.0 && !sources.is_empty() {
                sending = true;
                let e = &mut self.emitters[i];
                e.carry += freq * dt;
                n = e.carry.floor() as usize;
                e.carry -= n as f32;
            }
            let mut spawn: Vec<(DVec3, Vec3, f64)> = Vec::new();
            for _ in 0..n {
                spawn.extend(sources.iter().copied());
            }
            if let Some(b) = &def.burst {
                for s in &burst_sources {
                    let room = self.burst_room;
                    let share = eye.map_or(room, |e| burst_share((s.0 - e).length() as f32, room));
                    let count = (self.draw(b, value) * share).round().max(0.0) as usize;
                    spawn.extend(std::iter::repeat(*s).take(count));
                }
            }
            for (at, d, floor) in spawn {
                if self.emitters[i].particles.len() >= MAX_PER_EMITTER {
                    break;
                }
                let at = if def.spread == [0.0; 3] {
                    at
                } else {
                    let off = Vec3::new(self.rand(), self.rand(), self.rand());
                    at + rot
                        .transform_vector3(off * Vec3::from(def.spread))
                        .as_dvec3()
                };
                let mut p = self.new_particle(&def, at, d.normalize_or_zero(), value);
                p.ground = floor;
                self.emitters[i].particles.push(p);
            }
        }
        self.quiet = !sending && self.emitters.iter().all(|e| e.particles.is_empty());
    }

    fn new_particle(
        &mut self,
        def: &ParticleSystemDef,
        at: DVec3,
        dir: Vec3,
        value: &dyn Fn(&str) -> f32,
    ) -> Particle {
        let speed = eval(&def.velocity.0, value);
        let spread = eval(&def.velocity.1, value);
        let vel = if def.velocity_all_round {
            let v = Vec3::new(self.rand(), self.rand(), self.rand()).normalize_or(Vec3::Z);
            v * (speed + spread * self.rand())
        } else {
            dir * speed + Vec3::new(self.rand(), self.rand(), self.rand()) * spread
        };
        let color = [
            self.draw(&def.rgb[0], value).clamp(0.0, 1.0),
            self.draw(&def.rgb[1], value).clamp(0.0, 1.0),
            self.draw(&def.rgb[2], value).clamp(0.0, 1.0),
        ];
        Particle {
            pos: at,
            vel,
            age: 0.0,
            life: self.draw(&def.life, value).max(0.05),
            size0: self.draw(&def.size_start, value),
            grow: self.draw(&def.size_grow, value),
            alpha0: self.draw(&def.alpha_initial, value),
            alpha1: self.draw(&def.alpha_final, value),
            color,
            brake: self.draw(&def.brake, value),
            gravity: self.draw(&def.gravity, value),
            spin: (self.rand() + 1.0) * std::f32::consts::PI,
            dense: 1.0,
            ground: f64::NEG_INFINITY,
            lying: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_falls_from_all_over_its_pane_and_stays_on_the_road() {
        let c = |x| (PsValue::Const(x), PsValue::Const(0.0));
        let def = ParticleSystemDef {
            pos: [0.0, 0.0, 2.0],
            spread: [0.0, 1.0, 0.4],
            velocity: (PsValue::Const(0.0), PsValue::Const(0.5)),
            burst: Some(c(80.0)),
            life: c(60.0),
            brake: c(1.0),
            gravity: c(1.0),
            size_start: c(0.1),
            alpha_initial: c(1.0),
            glass: true,
            ..Default::default()
        };
        let mut s = ParticleSet::new(vec![def], 3);
        let mut run = |seconds: f32| {
            for _ in 0..(seconds * 60.0) as usize {
                s.update(
                    1.0 / 60.0,
                    DVec3::new(0.0, 0.0, 30.0),
                    Mat4::IDENTITY,
                    &|_| 0.0,
                );
            }
            s.particles().map(|(p, _)| p.clone()).collect::<Vec<_>>()
        };
        let down = run(3.0);
        assert_eq!(down.len(), 80);
        assert!(down.iter().all(|p| p.lying && p.pos.z == 30.0));
        let y = |f: fn(f64, f64) -> f64, from| down.iter().map(|p| p.pos.y).fold(from, f);
        assert!(y(f64::max, f64::MIN) - y(f64::min, f64::MAX) > 1.5);
        let later = run(10.0);
        assert!(later.iter().zip(&down).all(|(a, b)| a.pos == b.pos));
        assert!(run(60.0).is_empty());
    }

    fn smoke(freq: f32) -> ParticleSystemDef {
        let p: Vec<String> = [
            "0",
            "-5",
            "0.4",
            "0",
            "-1",
            "0",
            "2",
            "0.2",
            &freq.to_string(),
            "2",
            "0.95",
            "-0.2",
            "0.5",
            "3",
            "0.8",
            "0",
            "0.6",
            "0.6",
            "0.6",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        ParticleSystemDef::from_smoke(&p)
    }

    #[test]
    fn exhaust_puffs_rise_grow_and_fade() {
        let mut s = ParticleSet::new(vec![smoke(20.0)], 7);
        for _ in 0..30 {
            s.update(
                1.0 / 30.0,
                DVec3::new(100.0, 200.0, 10.0),
                Mat4::IDENTITY,
                &|_| 0.0,
            );
        }
        let ps: Vec<&Particle> = s.particles().map(|(p, _)| p).collect();
        assert!(
            ps.len() >= 18 && ps.len() <= 21,
            "{} particles after a second at 20/s",
            ps.len()
        );
        let oldest = ps.iter().max_by(|a, b| a.age.total_cmp(&b.age)).unwrap();
        assert!(
            oldest.pos.y < 195.0,
            "blown out backwards: {:?}",
            oldest.pos
        );
        assert!(oldest.size() > 2.5, "grown to {}", oldest.size());
        assert!(oldest.alpha() < 0.5, "faded to {}", oldest.alpha());
        assert!(
            oldest.vel.length() < 2.0,
            "slowed to {}",
            oldest.vel.length()
        );
    }

    /// One puff of `def` set off on the first frame (its frequency read from `f`), then
    /// `frames` more of `dt`.
    fn one_puff(mut def: ParticleSystemDef, dt: f32, frames: usize) -> Particle {
        def.freq.0 = PsValue::Var("f".into());
        let mut s = ParticleSet::new(vec![def], 11);
        s.update(dt, DVec3::ZERO, Mat4::IDENTITY, &|_| 1.01 / dt);
        for _ in 0..frames {
            s.update(dt, DVec3::ZERO, Mat4::IDENTITY, &|_| 0.0);
        }
        let ps: Vec<&Particle> = s.particles().map(|(p, _)| p).collect();
        assert_eq!(ps.len(), 1);
        ps[0].clone()
    }

    /// Omsi.exe brakes a particle by its factor every twentieth of a second (0x5a145c keeps
    /// 20 ln(brake), 0x5a238c takes e to that times dt), whatever the frame rate.
    #[test]
    fn a_brake_factor_is_per_twentieth_of_a_second() {
        let mut def = smoke(0.0);
        def.brake = (PsValue::Const(0.5), PsValue::Const(0.0));
        def.gravity = (PsValue::Const(0.0), PsValue::Const(0.0));
        def.velocity = (PsValue::Const(2.0), PsValue::Const(0.0));
        let at_60 = one_puff(def.clone(), 1.0 / 60.0, 30).vel.length();
        let at_30 = one_puff(def, 1.0 / 30.0, 15).vel.length();
        let want = 2.0 * 0.5f32.powi(10);
        assert!(
            (at_60 - want).abs() < want * 0.01 && (at_30 - want).abs() < want * 0.01,
            "half a second at 60 fps {at_60}, at 30 fps {at_30}, want {want}"
        );
    }

    /// A puff remembers the height of the ground under where it was set off: the plane its
    /// owner stands on (a vehicle's tilted with the road), or the owner's own z = 0.
    #[test]
    fn a_puff_knows_the_ground_it_was_set_off_over() {
        let asked = std::cell::Cell::new(0);
        let plane = || {
            asked.set(asked.get() + 1);
            [-0.1, 0.0, 0.02]
        };
        let rot = Mat4::from_rotation_z(1.0);
        let mut s = ParticleSet::new(vec![smoke(31.0)], 5);
        s.update_over(
            1.0 / 30.0,
            DVec3::new(100.0, 200.0, 10.0),
            rot,
            &plane,
            &|_| 0.0,
        );
        let p = s.particles().next().unwrap().0;
        // the emitter at (0, -5, 0.4): the plane 0.2 m under the origin there
        assert!((p.ground - 9.8).abs() < 1e-4, "ground {}", p.ground);
        assert!(
            p.pos.z > p.ground,
            "set off {} over the ground {}",
            p.pos.z,
            p.ground
        );
        assert_eq!(asked.get(), 1);
        // (nothing set off: the plane is not asked for)
        let mut quiet = ParticleSet::new(vec![smoke(0.0)], 5);
        quiet.update_over(1.0 / 30.0, DVec3::ZERO, rot, &plane, &|_| 0.0);
        assert_eq!(asked.get(), 1);
        // a scenery object's: its own z = 0
        let mut o = ParticleSet::new(vec![smoke(31.0)], 5);
        o.update(
            1.0 / 30.0,
            DVec3::new(0.0, 0.0, 33.0),
            Mat4::IDENTITY,
            &|_| 0.0,
        );
        assert_eq!(o.particles().next().unwrap().0.ground, 33.0);
    }

    /// Every puff's picture is turned its own way (Omsi.exe 0x5a1d54: a random angle).
    #[test]
    fn every_puff_is_turned_its_own_way() {
        let mut s = ParticleSet::new(vec![smoke(60.0)], 9);
        for _ in 0..30 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 0.0);
        }
        let spins: Vec<f32> = s.particles().map(|(p, _)| p.spin).collect();
        assert!(spins.len() > 40);
        assert!(
            spins
                .iter()
                .all(|a| (0.0..std::f32::consts::TAU).contains(a)),
            "{spins:?}"
        );
        let (lo, hi) = spins
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), a| (lo.min(*a), hi.max(*a)));
        assert!(lo < 1.0 && hi > 5.0, "spins {lo}..{hi}");
    }

    #[test]
    fn a_variable_frequency_of_zero_sends_nothing_and_the_cap_holds() {
        let mut p = smoke(0.0);
        p.freq.0 = PsValue::Var("auspuff_freq".into());
        let mut s = ParticleSet::new(vec![p], 3);
        for _ in 0..30 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|n| {
                if n == "auspuff_freq" { 0.0 } else { 1.0 }
            });
        }
        assert_eq!(s.particles().count(), 0);
        for _ in 0..60 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 500.0);
        }
        assert!(s.particles().count() <= MAX_PER_EMITTER);
    }

    #[test]
    fn a_burst_emitter_with_a_frequency_waits_for_it() {
        let mut p = smoke(0.0);
        p.freq.0 = PsValue::Var("frequency".into());
        p.burst = Some((PsValue::Const(1.0), PsValue::Const(0.0)));
        p.life.0 = PsValue::Const(15.0);
        let mut s = ParticleSet::new(vec![p], 3);
        for _ in 0..30 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 0.0);
        }
        assert_eq!(s.particles().count(), 0, "nothing goes off at the start");
        assert!(s.quiet());
        assert!(!s.wakes(DVec3::ZERO, Mat4::IDENTITY, &|_| 0.0));
        assert!(s.wakes(DVec3::ZERO, Mat4::IDENTITY, &|_| 2.0));
        s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 2.0);
        assert!(!s.quiet(), "a particle is on its way");
        for _ in 0..39 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 2.0);
        }
        assert_eq!(s.particles().count(), 2);
    }

    #[test]
    fn a_far_burst_has_fewer_particles() {
        assert_eq!(burst_share(0.0, 1.0), 1.0);
        assert_eq!(burst_share(250.0, 1.0), 1.0);
        assert_eq!(burst_share(500.0, 1.0), 0.5);
        assert_eq!(burst_share(5000.0, 1.0), 0.25);
    }

    #[test]
    fn the_far_bursts_go_first_as_the_sky_fills() {
        assert_eq!(burst_room(0, 1000), 1.0);
        assert_eq!(burst_room(500, 1000), 1.0);
        assert_eq!(burst_room(750, 1000), 0.5);
        assert_eq!(burst_room(1000, 1000), 0.0);
        assert_eq!(burst_room(5000, 1000), 0.0);
        assert_eq!(burst_share(100.0, 0.5), 1.0);
        assert_eq!(burst_share(500.0, 0.5), 0.25);
        assert_eq!(burst_share(5000.0, 0.5), 0.125);
        assert_eq!(burst_share(10.0, 0.0), 0.5);
        assert_eq!(burst_share(250.0, 0.0), 0.5);
        assert_eq!(burst_share(300.0, 0.0), 0.0);
    }

    #[test]
    fn sets_out_of_step_do_not_fire_together() {
        let first = |seed| {
            let mut p = smoke(0.0);
            p.freq.0 = PsValue::Const(0.5);
            let mut s = ParticleSet::new(vec![p], seed).out_of_step();
            (1..200)
                .find(|_| {
                    s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 0.0);
                    s.particles().count() > 0
                })
                .unwrap()
        };
        assert_ne!(first(3), first(4));
    }

    #[test]
    fn a_set_is_quiet_again_when_its_frequency_is_back_at_zero() {
        let mut p = smoke(0.0);
        p.freq.0 = PsValue::Var("frequency".into());
        let mut s = ParticleSet::new(vec![p], 3);
        for _ in 0..40 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 2.0);
        }
        assert!(!s.quiet());
        for _ in 0..90 {
            s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 0.0);
        }
        assert_eq!(s.particles().count(), 0);
        assert!(s.emitters[0].carry > 0.0);
        assert!(s.quiet());
    }

    /// A wheel's `[smoke]` spray, which the scripts switch on for any wet road, sprays only
    /// as much as the water under it (and nothing once that has dried); other emitters are
    /// not touched.
    #[test]
    fn a_wheels_spray_goes_with_the_water_under_it() {
        let wheel = |name: &str| {
            let mut d = smoke(0.0);
            d.freq.0 = PsValue::Var(name.into());
            ParticleSet::new(vec![d], 5)
        };
        let count = |mut s: ParticleSet| {
            for _ in 0..30 {
                s.update(1.0 / 30.0, DVec3::ZERO, Mat4::IDENTITY, &|_| 20.0);
            }
            s.particles().count()
        };
        assert!(
            is_tyre_spray(&wheel("Tire_Wet_Freq").emitters[0].def)
                && !is_tyre_spray(&wheel("auspuff_freq").emitters[0].def)
        );
        set_road_water(Some(std::sync::Arc::new(|_, _, _| 1.0)));
        let puddle = count(wheel("tire_wet_freq"));
        set_road_water(Some(std::sync::Arc::new(|_, _, _| 0.0)));
        let (dry, exhaust) = (count(wheel("tire_wet_freq")), count(wheel("auspuff_freq")));
        set_road_water(None);
        assert!(puddle >= 18, "{puddle} puffs in a puddle");
        assert_eq!(dry, 0, "a wet road without a puddle sprays nothing");
        assert!(exhaust >= 18, "an exhaust is not a tyre: {exhaust}");
    }
}
