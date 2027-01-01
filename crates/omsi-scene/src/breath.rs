//! People's breath in cold air: a few small puffs from the mouth each time they breathe out.

use crate::puddles::smoothstep;
use glam::{DVec3, Vec3};
use omsi_render::SmokeParticle;

/// Breath begins to show below the first temperature (°C) and is thickest from the second.
const WARM: f32 = 7.0;
const COLD: f32 = -5.0;

/// How near the eye people's breath is drawn (m).
pub const RANGE: f64 = 25.0;
const FADE: f64 = 7.0;

const LIFE: f32 = 1.5;
/// Puffs in a breath, and the seconds between them.
const PUFFS: u32 = 8;
const SPACING: f64 = 0.12;
const MOST: usize = 200;

/// The mouth of somebody who breathes.
pub struct Mouth {
    pub id: u32,
    pub at: DVec3,
    pub forward: Vec3,
    pub vel: Vec3,
}

struct Puff {
    pos: DVec3,
    vel: Vec3,
    age: f32,
    strength: f32,
}

#[derive(Default)]
pub struct Breath {
    puffs: Vec<Puff>,
    clock: f64,
}

/// How much of a breath shows at `temp` °C, 0..1.
pub fn strength(temp: f32) -> f32 {
    smoothstep(0.0, 1.0, (WARM - temp) / (WARM - COLD))
}

/// How many puffs person `id` has breathed out by the time `t`.
fn breathed(id: u32, t: f64) -> i64 {
    let h = id.wrapping_mul(0x9E37_79B1);
    let period = 3.2 + 1.4 * (h >> 16) as f64 / 65_536.0;
    let t = t + period * (h & 0xFFFF) as f64 / 65_536.0;
    let now = ((t.rem_euclid(period) / SPACING) as i64 + 1).min(PUFFS as i64);
    t.div_euclid(period) as i64 * PUFFS as i64 + now
}

impl Breath {
    pub fn is_empty(&self) -> bool {
        self.puffs.is_empty()
    }

    /// Move the puffs on by `dt` in the `wind` and breathe out new ones at `temp` °C.
    pub fn step(&mut self, dt: f32, temp: f32, wind: Vec3, mouths: impl Iterator<Item = Mouth>) {
        let was = self.clock;
        self.clock += dt as f64;
        let slowed = (-3.0 * dt).exp();
        self.puffs.retain_mut(|p| {
            p.age += dt;
            p.vel = wind + (p.vel - wind) * slowed;
            p.pos += (p.vel + Vec3::Z * 0.1).as_dvec3() * dt as f64;
            p.age < LIFE
        });
        let strength = strength(temp);
        if strength <= 0.0 {
            return;
        }
        for m in mouths {
            if self.puffs.len() >= MOST {
                return;
            }
            if breathed(m.id, self.clock) > breathed(m.id, was) && m.at.is_finite() {
                self.puffs.push(Puff {
                    pos: m.at,
                    vel: m.vel + m.forward * 0.8 - Vec3::Z * 0.15,
                    age: 0.0,
                    strength,
                });
            }
        }
    }

    pub fn sprites(&self, eye: DVec3, out: &mut Vec<SmokeParticle>) {
        out.extend(self.puffs.iter().filter_map(|p| {
            let size = 0.03 + 0.13 * p.age;
            let d = (p.pos - eye).length();
            let left = 1.0 - p.age / LIFE;
            let alpha = p.strength
                * left
                * left
                * smoothstep(0.0, 1.0, ((RANGE - d) / FADE) as f32)
                * smoothstep(0.5, 1.0, d as f32 / (size * 2.0 + 0.5));
            (alpha > 0.01).then(|| SmokeParticle {
                position: p.pos,
                size,
                color: [1.0; 3],
                alpha,
                ..Default::default()
            })
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(temp: f32, seconds: f32) -> (Breath, usize) {
        let mut breath = Breath::default();
        let mut most = 0;
        for _ in 0..(seconds * 60.0) as usize {
            let mouths = (0..3).map(|id| Mouth {
                id,
                at: DVec3::new(id as f64, 0.0, 1.6),
                forward: Vec3::Y,
                vel: Vec3::ZERO,
            });
            breath.step(1.0 / 60.0, temp, Vec3::ZERO, mouths);
            most = most.max(breath.puffs.len());
        }
        (breath, most)
    }

    #[test]
    fn breath_shows_in_the_cold_only() {
        assert_eq!(run(15.0, 10.0).1, 0);
        let (_, most) = run(-5.0, 10.0);
        assert!((PUFFS as usize..=3 * 2 * PUFFS as usize).contains(&most));
    }

    #[test]
    fn a_breath_is_a_few_puffs_and_then_a_pause() {
        for id in 0..50 {
            let n = breathed(id, 46.0) - breathed(id, 0.0);
            let breaths = n / PUFFS as i64;
            assert!((9..=15).contains(&breaths), "{id}: {breaths}");
            assert!((0..100).any(|k| {
                let t = k as f64 * 0.1;
                breathed(id, t + 1.0) == breathed(id, t)
            }));
        }
    }

    #[test]
    fn breath_floats_off_ahead_and_fades_far_away_and_before_the_eye() {
        let (breath, _) = run(-5.0, 10.0);
        let shown = |eye: DVec3| {
            let mut out = Vec::new();
            breath.sprites(eye, &mut out);
            out
        };
        let near = shown(DVec3::new(1.0, 5.0, 1.6));
        assert!(!near.is_empty());
        assert!(near.iter().all(|p| (0.0..0.8).contains(&p.position.y)));
        assert!(shown(DVec3::new(0.0, 40.0, 1.6)).is_empty());
    }

    #[test]
    fn what_is_in_the_air_goes_when_it_gets_warm() {
        let (mut breath, _) = run(-5.0, 10.0);
        for _ in 0..120 {
            breath.step(1.0 / 60.0, 20.0, Vec3::ZERO, std::iter::empty());
        }
        assert!(breath.is_empty());
    }
}
