//! The other players on foot between two states: a state tells where they were, at most twenty
//! times a second and later than that on a slow line, and drawn from it alone they went in jerks.
//! They walk on the way they were going, and are eased onto what the next state says.

use glam::{DVec2, DVec3, Vec3};
use omsi_net::Walker;

/// Walked on without news for this long at most (s).
const AHEAD: f64 = 0.4;
/// Time constants (s): onto the way they went, up and down a step, in a jump.
const EASE: f64 = 0.12;
const EASE_LIFT: f64 = 0.05;
/// Further off than this (m) they are put there: sent back, or teleported.
const TOO_FAR: f64 = 3.0;

/// A player on foot as drawn.
#[derive(Debug, Clone)]
pub struct Glide {
    told: Walker,
    /// Seconds since that state came, and how fast they went up in it (m/s).
    age: f64,
    rise: f64,
    /// Where they are drawn: the ground under them, and how high above it.
    ground: DVec3,
    lift: f64,
    local: Vec3,
}

fn ground(w: &Walker) -> DVec3 {
    DVec3::new(w.x, w.y, w.z - w.lift as f64)
}

/// The way they go, as a velocity (`Glide::advance` gave them a course).
pub fn velocity(w: &Walker) -> DVec2 {
    let (s, c) = (w.course as f64).to_radians().sin_cos();
    DVec2::new(s, c) * w.speed as f64
}

fn bus_of(w: &Walker) -> Option<(u32, Option<u16>)> {
    w.aboard.map(|a| (a.owner, a.seat))
}

impl Glide {
    pub fn new(w: &Walker) -> Glide {
        Glide {
            told: *w,
            age: 0.0,
            rise: 0.0,
            ground: ground(w),
            lift: w.lift as f64,
            local: w.aboard.map(|a| Vec3::from(a.local)).unwrap_or_default(),
        }
    }

    /// `dt` seconds on, `w` the state last received; the walker to draw.
    pub fn advance(&mut self, w: &Walker, dt: f64) -> Walker {
        // (an older game's NaN is not equal to itself: news in every frame)
        let w = &Walker {
            course: if w.course.is_finite() {
                w.course
            } else {
                w.heading
            },
            ..*w
        };
        if *w != self.told {
            if bus_of(w) != bus_of(&self.told) {
                *self = Glide::new(w);
            }
            let since = self.age.max(0.02);
            self.rise = if w.lift > 0.0 {
                ((w.lift - self.told.lift) as f64 / since).clamp(-6.0, 5.0)
            } else {
                0.0
            };
            self.told = *w;
            self.age = 0.0;
        }
        self.age += dt;
        let k = |tau: f64| 1.0 - (-dt / tau).exp();
        // walked on with them, not only drawn after them: no lag at a steady pace
        let going = if self.age < AHEAD {
            velocity(w)
        } else {
            DVec2::ZERO
        };
        self.ground += (going * dt).extend(0.0);
        let there = ground(w) + (velocity(w) * self.age.min(AHEAD)).extend(0.0);
        let off = there - self.ground;
        self.ground += if off.length() > TOO_FAR {
            off
        } else {
            off * k(EASE)
        };
        let t = self.age.min(AHEAD);
        let up = match w.lift > 0.0 {
            true => (w.lift as f64 + self.rise * t - 4.9 * t * t).max(0.0),
            false => 0.0,
        };
        self.lift += (up - self.lift) * k(EASE_LIFT);
        if up == 0.0 && self.lift < 0.01 {
            self.lift = 0.0;
        }
        let mut out = *w;
        (out.x, out.y) = (self.ground.x, self.ground.y);
        out.z = self.ground.z + self.lift;
        out.lift = self.lift as f32;
        if let Some(a) = out.aboard.as_mut() {
            let off = Vec3::from(a.local) - self.local;
            self.local += if off.length() > TOO_FAR as f32 {
                off
            } else {
                off * k(EASE) as f32
            };
            a.local = self.local.to_array();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    /// Told of ten times a second, somebody walking goes evenly, where they are.
    #[test]
    fn a_walker_goes_evenly_between_two_states() {
        let at = |t: f64| Walker {
            x: 1.4 * t,
            heading: 90.0,
            course: 90.0,
            speed: 1.4,
            ..Default::default()
        };
        let mut g = Glide::new(&at(0.0));
        let (mut last, mut told) = (0.0, at(0.0));
        for i in 1..300 {
            let t = i as f64 * DT;
            if i % 6 == 0 {
                told = at(t);
            }
            let w = g.advance(&told, DT);
            let step = (w.x - last) / DT;
            assert!((step - 1.4).abs() < 0.25, "{i}: {step} m/s");
            assert!((w.x - 1.4 * t).abs() < 0.05, "{i}: {} m off", w.x - 1.4 * t);
            last = w.x;
        }
        // (no more news: they stop, they do not walk off)
        let before = last;
        for _ in 0..300 {
            last = g.advance(&told, DT).x;
        }
        assert!(last - before < 0.7, "{}", last - before);
    }

    #[test]
    fn a_jump_goes_up_and_comes_down() {
        let lift = |t: f64| (4.0 * t - 4.9 * t * t).max(0.0) as f32;
        let mut g = Glide::new(&Walker::default());
        let mut told = Walker::default();
        let (mut top, mut last) = (0.0f32, 0.0f32);
        for i in 0..120 {
            let t = i as f64 * DT;
            if i % 6 == 0 {
                told = Walker {
                    z: lift(t) as f64,
                    lift: lift(t),
                    ..Default::default()
                };
            }
            let w = g.advance(&told, DT);
            assert!((w.lift - last).abs() < 0.16, "{i}: {last} to {}", w.lift);
            assert!((w.z - w.lift as f64).abs() < 0.12, "{i}: off the ground");
            (top, last) = (top.max(w.lift), w.lift);
        }
        assert!((0.6..1.0).contains(&top), "{top}");
        assert_eq!(last, 0.0);
    }

    #[test]
    fn one_who_was_sent_elsewhere_is_there_at_once() {
        let mut g = Glide::new(&Walker::default());
        let there = Walker {
            x: 500.0,
            ..Default::default()
        };
        assert_eq!(g.advance(&there, DT).x, 500.0);
    }
}
