//! Birds high over the viewer: wild geese on their way in autumn and spring, swifts that
//! circle over the houses in summer, and rooks the whole year.

pub mod model;

use crate::{Air, Figure, Moment, Rng, Surroundings, ahead, heading_of, ramp, turned};
use glam::{DVec2, DVec3, Mat4, Vec3};
use model::Kind;
use std::f32::consts::TAU;

/// The body and the two wings.
pub const PARTS: usize = 3;

const FLOCKS: usize = 2;
/// A flock comes from this far off and is forgotten beyond [`GONE`] (m).
const FROM: f64 = 420.0;
const GONE: f64 = 480.0;
/// The swifts come down from this far up (m), where they are too small to be seen.
const DOWN: f64 = 130.0;
/// Seconds between two flocks.
const PAUSE: (f32, f32) = (25.0, 90.0);

/// A time of the year, as days of it.
const AUTUMN: (i32, i32) = (263, 334);
const SPRING: (i32, i32) = (46, 90);
const SWIFTS: (i32, i32) = (125, 217);

#[derive(Clone, Debug)]
struct Bird {
    at: DVec3,
    /// Its place in the flock: to the right, ahead and above (m).
    place: Vec3,
    heading: f64,
    roll: f32,
    wing: f32,
    /// Its own beat and time.
    own: f32,
}

#[derive(Clone, Debug)]
struct Flock {
    kind: Kind,
    middle: DVec3,
    heading: f64,
    age: f32,
    looked: f32,
    /// Added to its height to clear the houses.
    over: f64,
    /// What it still has to come down (m).
    down: f64,
    birds: Vec<Bird>,
}

pub struct Sky {
    flocks: Vec<Flock>,
    rng: Rng,
    wait: f32,
    eye: Option<DVec3>,
}

impl Default for Sky {
    fn default() -> Sky {
        Sky {
            flocks: Vec::new(),
            rng: Rng::new(1706),
            wait: 4.0,
            eye: None,
        }
    }
}

/// The ground under `p`, also where it is higher than `p`.
fn ground(s: &impl Surroundings, p: DVec3) -> Option<f64> {
    s.floor(p.truncate(), p.z + 300.0)
}

fn within(day: i32, (first, last): (i32, i32)) -> bool {
    (first..=last).contains(&day)
}

/// The birds that fly on this `day` of the year, the likeliest first.
pub fn abroad(day: i32, air: Air) -> Vec<Kind> {
    if air.sun < -1.0 || air.falling > 0.3 {
        return Vec::new();
    }
    let mut kinds = Vec::new();
    if (within(day, AUTUMN) || within(day, SPRING)) && air.temp > -6.0 {
        kinds.push(Kind::Goose);
    }
    if within(day, SWIFTS) && air.temp > 11.0 && air.falling < 0.1 {
        kinds.push(Kind::Swift);
    }
    kinds.push(Kind::Rook);
    kinds
}

impl Sky {
    pub fn is_empty(&self) -> bool {
        self.flocks.is_empty()
    }

    pub fn figures(&self) -> impl Iterator<Item = Figure<PARTS>> {
        let all = self
            .flocks
            .iter()
            .flat_map(|f| f.birds.iter().map(move |b| (f.kind, b)));
        all.map(|(kind, b)| {
            let body = Mat4::from_rotation_z(-b.heading as f32)
                * Mat4::from_rotation_y(b.roll)
                * Mat4::from_scale(Vec3::splat(model::size(kind)));
            let wing = |s: f32| {
                let root = model::shoulder(kind) * Vec3::new(s, 1.0, 1.0);
                Some(body * Mat4::from_translation(root) * Mat4::from_rotation_y(-b.wing * s))
            };
            Figure {
                look: kind as usize,
                at: b.at,
                parts: [Some(body), wing(1.0), wing(-1.0)],
            }
        })
    }

    pub fn step(&mut self, m: &Moment, s: &impl Surroundings, day: i32, air: Air) {
        if m.dt <= 0.0 || !m.eye.is_finite() {
            return;
        }
        let dt = m.dt.min(0.1);
        if self.eye.is_some_and(|e| e.distance(m.eye) > 150.0) {
            self.flocks.clear();
            self.wait = 1.0;
        }
        self.eye = Some(m.eye);
        self.flocks.retain(|f| {
            let far = (f.middle - m.eye).truncate();
            let behind = far.dot(ahead(f.heading)) > 0.0;
            let gone = match f.kind {
                Kind::Swift => 190.0,
                _ if behind => GONE,
                _ => 2.0 * GONE,
            };
            far.length() < gone
        });
        self.wait -= dt;
        if self.wait <= 0.0 && self.flocks.len() < FLOCKS {
            self.wait = self.rng.between(PAUSE.0, PAUSE.1);
            let kinds = abroad(day, air);
            if !kinds.is_empty() {
                let first = self.rng.unit() < 0.7;
                let kind = kinds[if first {
                    0
                } else {
                    self.rng.below(kinds.len())
                }];
                let twice = kind == Kind::Swift && self.flocks.iter().any(|f| f.kind == kind);
                if !twice {
                    let mut flock = Flock::new(kind, day, m.eye, &mut self.rng);
                    flock.lift(s);
                    self.flocks.push(flock);
                }
            }
        }
        for f in &mut self.flocks {
            f.step(dt, s);
        }
    }
}

impl Flock {
    fn new(kind: Kind, day: i32, eye: DVec3, rng: &mut Rng) -> Flock {
        let many = match kind {
            Kind::Goose => 11 + rng.below(12),
            Kind::Swift => 6 + rng.below(6),
            Kind::Rook => 10 + rng.below(12),
        };
        let heading = match kind {
            Kind::Goose => {
                let south_west = 1.25 * std::f32::consts::PI;
                let turn = if within(day, SPRING) { 0.5 * TAU } else { 0.0 };
                f64::from(south_west + turn + rng.between(-0.35, 0.35))
            }
            _ => f64::from(rng.between(0.0, TAU)),
        };
        let way = ahead(heading);
        let aside = match kind {
            Kind::Goose => 90.0,
            Kind::Swift => 20.0,
            Kind::Rook => 45.0,
        };
        let beside = f64::from(rng.between(-aside, aside));
        let (off, high) = match kind {
            Kind::Goose => (-way * FROM, rng.between(50.0, 85.0)),
            Kind::Swift => (-way * 70.0, rng.between(13.0, 24.0)),
            Kind::Rook => (-way * FROM, rng.between(18.0, 32.0)),
        };
        let down = if kind == Kind::Swift { DOWN } else { 0.0 };
        let middle = (eye.truncate() + off + DVec2::new(way.y, -way.x) * beside)
            .extend(eye.z + f64::from(high) + down);
        let age = rng.between(0.0, 50.0);
        let birds = (0..many).map(|i| {
            let place = match kind {
                Kind::Goose => {
                    let row = i.div_ceil(2) as f32;
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    // (one arm of the V is the longer)
                    let row = if side < 0.0 { row } else { row * 0.95 };
                    Vec3::new(side * row * 1.75, -row * 1.9, 0.0)
                        + Vec3::new(rng.between(-0.3, 0.3), rng.between(-0.4, 0.4), 0.0)
                }
                Kind::Swift => Vec3::new(
                    rng.between(14.0, 34.0),
                    rng.between(14.0, 34.0),
                    rng.between(-5.0, 5.0),
                ),
                Kind::Rook => {
                    let p = rng.ring(0.0, 15.0).as_vec2();
                    Vec3::new(p.x, p.y, rng.between(-4.0, 4.0))
                }
            };
            Bird {
                at: middle,
                place,
                heading,
                roll: 0.0,
                wing: 0.0,
                own: rng.unit(),
            }
        });
        let mut flock = Flock {
            kind,
            middle,
            heading,
            age,
            looked: 0.0,
            over: 0.0,
            down,
            birds: birds.collect(),
        };
        flock.place(0.0);
        flock
    }

    /// Up over the ground it would start in.
    fn lift(&mut self, s: &impl Surroundings) {
        if let Some(z) = ground(s, self.middle) {
            self.middle.z = self.middle.z.max(z + 18.0);
            self.place(0.0);
        }
    }

    /// Whether the ground comes near where it is about to be.
    fn meets_a_hill(&self, s: &impl Surroundings, way: DVec3) -> bool {
        let near = |p: DVec3, room: f64| ground(s, p).is_some_and(|z| p.z < z + room);
        let under_all = self.birds.iter().any(|b| near(b.at, 6.0));
        under_all
            || if self.kind == Kind::Swift {
                (0..8).any(|k| {
                    let side = DVec2::from_angle(f64::from(k) * std::f64::consts::FRAC_PI_4);
                    near(self.middle + (side * 40.0).extend(0.0), 13.0)
                })
            } else {
                [2.0, 4.0, 6.0]
                    .iter()
                    .any(|t| near(self.middle + way * *t, 12.0))
            }
    }

    fn step(&mut self, dt: f32, s: &impl Surroundings) {
        let step = f64::from(dt);
        self.age += dt;
        let speed = match self.kind {
            Kind::Goose => 16.0,
            Kind::Swift => 2.2,
            Kind::Rook => 10.0,
        };
        self.looked -= dt;
        if self.looked <= 0.0 {
            self.looked = 0.3;
            let way = ahead(self.heading).extend(0.0) * speed;
            let low = self.birds.iter().any(|b| {
                let below = b.at - DVec3::Z * 6.0;
                s.covered(below) || s.covered(below + way * 2.0)
            });
            let low = low || self.meets_a_hill(s, way);
            self.over = if low { 5.0 } else { 0.0 };
            if low {
                self.down = 0.0;
            }
        }
        let sink = (self.down * 0.3).min(9.0);
        self.down -= sink * step;
        self.middle += (ahead(self.heading) * speed).extend(self.over - sink) * step;
        self.place(dt);
    }

    fn place(&mut self, dt: f32) {
        let way = ahead(self.heading);
        let right = DVec2::new(way.y, -way.x);
        let t = self.age;
        for b in &mut self.birds {
            let p = b.place;
            let phase = b.own * TAU;
            if self.kind == Kind::Swift {
                let pace = 11.0 / p.x.max(p.y);
                let a = f64::from(t * pace * if b.own < 0.3 { -1.0 } else { 1.0 } + phase);
                let b2 = f64::from(t * pace * 0.37 + phase * 3.0);
                let (wide, long) = (f64::from(p.x), f64::from(p.y));
                let to = DVec3::new(
                    wide * a.cos() + 9.0 * b2.sin(),
                    long * a.sin() + 9.0 * b2.cos(),
                    f64::from(p.z + 3.0 * (t * 0.7 + phase).sin()),
                );
                let new = self.middle + to;
                if dt > 0.0 {
                    let goes = (new - b.at).truncate();
                    let heading = heading_of(goes);
                    let turn = crate::angle_to(b.heading, heading) as f32 / dt;
                    b.roll += ((turn * 0.9).clamp(-1.0, 1.0) - b.roll) * (dt * 6.0).min(1.0);
                    b.heading = heading;
                }
                b.at = new;
                let glides = ramp(-0.1, 0.2, (t * 1.1 + phase * 2.0).sin());
                b.wing = 0.08 + 0.55 * (1.0 - glides) * (t * 48.0 + phase).sin();
                continue;
            }
            let (drift, beat, high) = match self.kind {
                Kind::Goose => (0.25, 21.0, 0.55),
                _ => (1.8, 19.0, 0.6),
            };
            let sway = drift * (t * 0.45 + phase).sin();
            let along = drift * (t * 0.37 + phase * 2.0).sin();
            let side = right * f64::from(p.x + sway) + way * f64::from(p.y + along);
            let up = f64::from(p.z + 0.6 * drift * (t * 0.6 + phase * 3.0).sin());
            b.at = self.middle + side.extend(up);
            let yaw = drift * 0.45 * (t * 0.45 + phase).cos() / 12.0;
            b.heading = turned(b.heading, self.heading + f64::from(yaw), f64::from(dt));
            b.roll = yaw * 1.5;
            let pace = beat * (0.94 + 0.12 * b.own);
            b.wing = 0.1 + high * (t * pace + phase).sin();
        }
    }
}

#[cfg(test)]
mod tests;
