//! What a blow leaves broken for the driver: lamps that flicker or go out, and a steering
//! that pulls to one side, turns slowly and jams once wrecked. Each has its own setting
//! under the realistic damage (`damage_lamps`, `damage_steering`), as the engine has
//! (`damage_engine`).

use super::*;

static LAMPS: AtomicBool = AtomicBool::new(true);
static STEERING: AtomicBool = AtomicBool::new(true);
static ENGINE: AtomicBool = AtomicBool::new(true);

/// Turn the lamps' damage on or off for every vehicle. Off, broken lamps light again.
pub fn set_lamp_damage(on: bool) {
    LAMPS.store(on, Ordering::Relaxed);
}

/// Turn the steering's damage on or off for every vehicle. Off, it steers as if sound.
pub fn set_steering_damage(on: bool) {
    STEERING.store(on, Ordering::Relaxed);
}

/// Turn the engine's damage on or off for every vehicle. Off, it runs as if sound.
pub fn set_engine_damage(on: bool) {
    ENGINE.store(on, Ordering::Relaxed);
}

/// A lamp hurt this much flickers; at 1 it is out.
const FLICKERS: f32 = 0.4;
/// A steering hurt this much is jammed.
const JAMMED: f32 = 0.98;

#[derive(Debug, Clone, Default)]
pub(in crate::vehicle) struct Faults {
    /// How hurt each `[light_enh_2]` of the vehicle's own model is, in order; empty while
    /// all are sound.
    pub(super) lamps: Vec<f32>,
    clock: f32,
    /// The steering: 0 sound, 1 wrecked.
    pub(super) steering: f32,
    /// The side it pulls to: -1 left, 1 right.
    pull: f32,
    /// Where the steering stands now (-1..1).
    stands: f32,
}

impl Faults {
    pub(super) fn any(&self) -> bool {
        self.steering > 0.0 || !self.lamps.is_empty()
    }

    pub(super) fn tick(&mut self, dt: f32) {
        self.clock = (self.clock + dt) % 3600.0;
    }
}

fn chance(a: i32, b: i32, c: i32, seed: u32) -> f32 {
    let mut h = seed ^ 0x9e37_79b9;
    for x in [a, b, c] {
        h = (h ^ x as u32).wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
    }
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// The places of a body's `[light_enh_2]` lamps, in order (its frame).
fn lamp_places(ty: &VehicleType, mesh_transforms: &[Mat4]) -> Vec<Vec3> {
    let mut out = Vec::new();
    for (d, md) in ty.model.meshes.iter().enumerate() {
        if md.light_enh_2.is_empty() {
            continue;
        }
        let mesh = ty.meshes.iter().position(|m| m.def_index == d);
        let xf = mesh
            .and_then(|i| mesh_transforms.get(i).copied())
            .unwrap_or(Mat4::IDENTITY);
        let places = md.light_enh_2.iter().map(|l| Vec3::from(l.pos));
        out.extend(places.map(|p| xf.transform_point3(p)));
    }
    out
}

impl VehicleInstance {
    /// The type, the mesh transforms and the faults of part `part` (0: the vehicle itself,
    /// then its coupled parts).
    fn part_faults(&self, part: usize) -> (&VehicleType, &[Mat4], &Faults) {
        match part.checked_sub(1) {
            None => (&self.ty, &self.mesh_transforms, &self.damage.faults),
            Some(k) => {
                let t = &self.trailers[k];
                (&t.ty, &t.mesh_transforms, &t.damage.faults)
            }
        }
    }

    pub(super) fn break_lamps(&mut self, point: Vec3, energy: f32, seed: u32) {
        if !LAMPS.load(Ordering::Relaxed) || energy < 12_000.0 {
            return;
        }
        let reach = ((energy / 60_000.0).sqrt() * 0.5).clamp(0.3, 1.2);
        // (well inside the driver's place: on some buses its edge is a hand from a headlamp)
        let edge = Vec3::new(0.2, 0.2, 0.0);
        let cockpit = self.cockpit().map(|(lo, hi)| (lo + edge, hi - edge));
        let places = lamp_places(&self.ty, &self.mesh_transforms);
        for (k, p) in places.iter().enumerate() {
            let d = p.distance(point);
            let dashboard = cockpit.is_some_and(|(lo, hi)| p.cmpge(lo).all() && p.cmple(hi).all());
            if !(d < reach) || dashboard {
                continue;
            }
            // (by its place: the bulbs of one housing fare alike)
            let at = (*p * 10.0).round().as_ivec3();
            let luck = 0.6 + 0.8 * chance(at.x, at.y, at.z, seed);
            let lamps = &mut self.damage.faults.lamps;
            lamps.resize(places.len(), 0.0);
            lamps[k] = (lamps[k] + energy / 60_000.0 * (1.0 - d / reach) * luck).min(1.0);
        }
    }

    pub(super) fn bend_steering(&mut self, point: Vec3, energy: f32, seed: u32) {
        if !STEERING.load(Ordering::Relaxed) || energy < 40_000.0 || self.ty.def.is_rail() {
            return;
        }
        let Some(axle) = self.physics.wheels.get(self.steered_axle()) else {
            return;
        };
        if point.y < axle[0].long - 1.0 {
            return;
        }
        let hurt = (energy - 40_000.0) / (600_000.0 * self.ty.def.damage.stiffness);
        let bb = self.damage_box();
        // (a blow in the middle bends it to either side)
        let side = ((point.x - bb[3]) / (bb[0] * 0.5).max(0.1)).clamp(-1.0, 1.0);
        let side = if side.abs() < 0.3 {
            chance(1, 2, 3, seed) - 0.5
        } else {
            side
        };
        let f = &mut self.damage.faults;
        f.steering = (f.steering + hurt).min(1.0);
        f.pull = (f.pull + side * hurt).clamp(-1.0, 1.0);
    }

    /// Where the wheels stand when the driver asks for `asked` (-1..1).
    pub(in crate::vehicle) fn damaged_steering(&mut self, asked: f32, dt: f32) -> f32 {
        let on = self.damage_on() && STEERING.load(Ordering::Relaxed);
        let f = &mut self.damage.faults;
        if !on || f.steering <= 0.0 {
            f.stands = asked;
            return asked;
        }
        if f.steering < JAMMED {
            let sound = 1.0 - f.steering;
            let target = (asked * (1.0 - 0.5 * f.steering) + 0.1 * f.pull).clamp(-1.0, 1.0);
            let most = (0.2 + 2.5 * sound * sound) * dt;
            f.stands += (target - f.stands).clamp(-most, most);
        }
        f.stands
    }

    /// How hurt the engine runs (0 sound .. 1 wrecked), wherever in the train it is (a
    /// pusher's is in its rear section): 0 with its damage switched off.
    pub(super) fn engine_hurt(&self) -> f32 {
        if self.damage_on() && ENGINE.load(Ordering::Relaxed) {
            self.worst_engine()
        } else {
            0.0
        }
    }

    /// The damage of the train's worst engine, its setting on or off.
    pub(super) fn worst_engine(&self) -> f32 {
        let parts = self.trailers.iter().map(|t| t.damage.engine);
        parts.fold(self.damage.engine, f32::max)
    }

    /// Make `to` the damage of the train's worst engine: the section with the worst one takes
    /// it, or while all are sound the first with an engine, and no other stays above it.
    pub(super) fn set_worst_engine(&mut self, to: f32) {
        let mut worst = &mut self.damage.engine;
        let mut has_engine = self.ty.def.damage.engine_pos().is_some();
        for t in &mut self.trailers {
            let mut other = &mut t.damage.engine;
            let here = t.ty.def.damage.engine_pos().is_some();
            if (*other, here) > (*worst, has_engine) {
                std::mem::swap(&mut worst, &mut other);
                has_engine = here;
            }
            *other = other.min(to);
        }
        *worst = to;
    }

    /// What is left of the light of the `k`-th `[light_enh_2]` of part `part` (0..1).
    pub(in crate::vehicle) fn lamp_level(&self, part: usize, k: usize) -> f32 {
        let (ty, _, f) = self.part_faults(part);
        let hurt = f.lamps.get(k).copied().unwrap_or(0.0);
        let on = realistic_damage() && !ty.def.damage.off;
        if hurt < FLICKERS || !on || !LAMPS.load(Ordering::Relaxed) {
            return 1.0;
        }
        if hurt >= 1.0 {
            return 0.0;
        }
        // now and then a second of loose contact, the more often the worse it is
        let k = k as i32;
        if chance(k, (f.clock * 1.3) as i32, 0, 7) > hurt {
            1.0
        } else if chance(k, (f.clock * 17.0) as i32, 1, 7) < 0.5 {
            0.05
        } else {
            0.9
        }
    }

    /// Whether the lamp of part `part` a beam leaves from at `at` (the part's frame) is dark
    /// by damage.
    pub fn beam_out(&self, part: usize, at: Vec3) -> bool {
        let (ty, mesh_transforms, faults) = self.part_faults(part);
        !faults.lamps.is_empty()
            && lamp_places(ty, mesh_transforms)
                .into_iter()
                .map(|p| p.distance(at))
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .is_some_and(|(k, d)| d < 0.6 && self.lamp_level(part, k) < 0.5)
    }
}
