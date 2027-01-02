//! Cats and dogs: dogs walk on a lead beside some of the people who stroll, cats sit and roam
//! by the houses and run off.

pub mod model;
mod stance;

use crate::{
    Air, Danger, Figure, Moment, Rng, Surroundings, Wardrobe, ahead, heading_of, stands, turned,
};
use glam::{DVec2, DVec3};
use model::{DOGS, Joints, Kind, LOOKS};
use stance::Stance;

/// Parts of a pet: trunk, head, tail, the legs (front right and left, hind right and left,
/// each above and below the knee) and the lead.
pub const PARTS: usize = 12;

const MOST_DOGS: usize = 4;
/// One in so many of those who stroll has a dog.
const OWNERS: u32 = 6;
const CATS: usize = 2;
const NEAR: f64 = 12.0;
const FAR: f64 = 45.0;
const GONE: f64 = 75.0;
/// Seconds a cat waits after it found no way out.
const TRAPPED: f32 = 0.5;

/// Somebody who strolls.
#[derive(Clone, Copy, Debug)]
pub struct Stroller {
    pub id: u32,
    pub at: DVec3,
    /// Radians clockwise from north.
    pub heading: f64,
    pub vel: DVec2,
}

impl Stroller {
    fn mixed(&self) -> u32 {
        let h = self.id.wrapping_mul(0x9E37_79B1);
        (h ^ (h >> 15)).wrapping_mul(0x85EB_CA77) >> 8
    }

    fn has_a_dog(&self) -> bool {
        self.mixed().is_multiple_of(OWNERS)
    }

    /// The hand that holds the lead.
    fn hand(&self) -> DVec3 {
        let way = ahead(self.heading);
        let right = DVec2::new(way.y, -way.x);
        self.at + (right * 0.27 + way * 0.06).extend(0.82)
    }
}

/// How something on four legs moves.
#[derive(Clone, Copy, Debug)]
struct Body {
    at: DVec3,
    heading: f64,
    /// m/s, and how far into its step it is (0..1).
    speed: f32,
    gait: f32,
    checked: f32,
    clock: f32,
}

impl Body {
    fn new(at: DVec3, heading: f64, rng: &mut Rng) -> Body {
        Body {
            at,
            heading,
            speed: 0.0,
            gait: rng.unit(),
            checked: 0.0,
            clock: rng.between(0.0, 60.0),
        }
    }

    /// `dt` seconds on at `vel`, legs `long` metres long; false where there is no ground.
    fn go(&mut self, vel: DVec2, dt: f32, long: f32, s: &impl Surroundings) -> bool {
        let step = f64::from(dt);
        self.clock += dt;
        let speed = vel.length();
        self.at += (vel * step).extend(0.0);
        self.speed += (speed as f32 - self.speed) * (dt * 8.0).min(1.0);
        if speed > 0.15 {
            self.heading = turned(self.heading, heading_of(vel), 6.0 * step);
        }
        self.gait = (self.gait + dt * stance::steps(self.speed, long)).fract();
        self.checked -= dt;
        if self.checked > 0.0 || speed == 0.0 {
            return true;
        }
        self.checked = 0.12;
        match s.floor(self.at.truncate(), self.at.z) {
            Some(z) if (z - self.at.z).abs() < 0.45 => {
                self.at.z = z;
                true
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
struct Dog {
    owner: u32,
    look: usize,
    body: Body,
    sitting: f32,
    rest: f32,
    /// Until the next sniff; below zero it sniffs.
    nose: f32,
    hand: DVec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Sit(f32),
    Stand(f32),
    Walk(DVec2),
    Run(DVec2),
}

#[derive(Clone, Debug)]
struct Cat {
    look: usize,
    body: Body,
    sitting: f32,
    doing: Doing,
    trapped: f32,
}

pub struct Pets {
    dogs: Vec<Dog>,
    cats: Vec<Cat>,
    joints: [Joints; 4],
    rng: Rng,
    wait: f32,
    eye: Option<DVec3>,
}

impl Default for Pets {
    fn default() -> Pets {
        let of = |k| model::model(k).joints;
        Pets {
            dogs: Vec::new(),
            cats: Vec::new(),
            joints: [Kind::Retriever, Kind::Shepherd, Kind::Terrier, Kind::Cat].map(of),
            rng: Rng::new(5377),
            wait: 0.0,
            eye: None,
        }
    }
}

/// How many cats are about.
pub fn cats_wanted(air: Air) -> usize {
    if air.falling > 0.2 || air.temp < -6.0 || air.urban < 0.03 {
        return 0;
    }
    if air.sun < 8.0 || air.urban < 0.35 {
        CATS
    } else {
        1
    }
}

/// The models and coats of [`LOOKS`], with the lead in each.
pub fn wardrobe() -> Wardrobe {
    let kinds = [Kind::Retriever, Kind::Shepherd, Kind::Terrier, Kind::Cat];
    Wardrobe {
        models: kinds.map(|k| stance::meshes(model::model(k))).into(),
        looks: LOOKS
            .iter()
            .map(|(kind, coat)| (*kind as usize, model::coat(*coat)))
            .collect(),
        picture: model::PICTURE,
        detail: 0.5,
    }
}

impl Pets {
    pub fn is_empty(&self) -> bool {
        self.dogs.is_empty() && self.cats.is_empty()
    }

    pub fn figures(&self) -> impl Iterator<Item = Figure<PARTS>> {
        let joints = |look: usize| &self.joints[LOOKS[look].0 as usize];
        let dogs = self.dogs.iter().map(move |d| {
            let b = &d.body;
            let sniffs = f32::from(u8::from(d.nose < 0.0 && d.sitting < 0.1));
            let stance = Stance {
                sitting: d.sitting,
                nod: -0.95 * sniffs,
                turn: 0.25 * (b.clock * 0.5).sin(),
                tail: 0.45,
                wag: 0.5 * (b.clock * 9.0).sin() * (0.35 + 0.65 * (1.0 - sniffs)),
                speed: b.speed,
                gait: b.gait,
            };
            let mut parts = stance.parts(joints(d.look), b.heading);
            let trunk = parts[0].unwrap_or_default();
            parts[PARTS - 1] = Some(stance::lead(trunk, joints(d.look).collar, d.hand - b.at));
            Figure {
                look: d.look,
                at: b.at,
                parts,
            }
        });
        let cats = self.cats.iter().map(move |c| {
            let b = &c.body;
            let runs = b.speed > 2.0;
            let stance = Stance {
                sitting: c.sitting,
                nod: if runs {
                    -0.1
                } else {
                    0.05 * (b.clock * 0.7).sin()
                },
                turn: 0.8
                    * ((b.clock * 0.35).sin() * 1.7).clamp(-1.0, 1.0)
                    * (1.0 - b.speed.min(1.0)),
                tail: if runs { 0.1 } else { 0.35 },
                wag: 0.25 * (b.clock * 1.3).sin(),
                speed: b.speed,
                gait: b.gait,
            };
            Figure {
                look: c.look,
                at: b.at,
                parts: stance.parts(joints(c.look), b.heading),
            }
        });
        dogs.chain(cats)
    }

    /// What the other animals keep away from.
    pub fn dangers(&self) -> impl Iterator<Item = Danger> {
        let spot = |at: DVec3| Danger {
            from: at,
            to: at,
            radius: 1.6,
        };
        let dogs = self.dogs.iter().map(move |d| spot(d.body.at));
        dogs.chain(self.cats.iter().map(move |c| spot(c.body.at)))
    }

    pub fn step(&mut self, m: &Moment, s: &impl Surroundings, strollers: &[Stroller], cats: usize) {
        if m.dt <= 0.0 || !m.eye.is_finite() {
            return;
        }
        let dt = m.dt.min(0.1);
        let near = |p: DVec3, far: f64| (p - m.eye).truncate().length() < far;
        if self.eye.is_some_and(|e| e.distance(m.eye) > 60.0) {
            self.cats.clear();
            self.wait = 0.0;
        }
        self.eye = Some(m.eye);
        self.walk_dogs(dt, s, strollers, |p| near(p, GONE));
        self.cats.retain(|c| near(c.body.at, GONE));
        while self.cats.len() > cats {
            let Some(i) = self.cats.iter().position(|c| !near(c.body.at, 35.0)) else {
                break;
            };
            self.cats.swap_remove(i);
        }
        self.wait -= dt;
        if self.wait <= 0.0 {
            self.wait = 1.0;
            if self.cats.len() < cats {
                self.cats.extend(Cat::settle(m, s, &mut self.rng));
            }
        }
        let long = -self.joints[Kind::Cat as usize].front.z;
        for c in &mut self.cats {
            c.step(m, dt, long.abs(), s, &mut self.rng);
        }
    }

    fn walk_dogs(
        &mut self,
        dt: f32,
        s: &impl Surroundings,
        strollers: &[Stroller],
        near: impl Fn(DVec3) -> bool,
    ) {
        self.dogs.retain(|d| {
            let owner = strollers.iter().find(|o| o.id == d.owner);
            owner.is_some_and(|o| near(o.at) && o.at.distance(d.body.at) < 4.0)
        });
        for o in strollers.iter().filter(|o| o.has_a_dog() && near(o.at)) {
            if self.dogs.len() >= MOST_DOGS || self.dogs.iter().any(|d| d.owner == o.id) {
                continue;
            }
            let Some(at) = place_beside(o, 0.0, s) else {
                continue;
            };
            self.dogs.push(Dog {
                owner: o.id,
                look: (o.mixed() / OWNERS) as usize % DOGS,
                body: Body::new(at, o.heading, &mut self.rng),
                sitting: 0.0,
                rest: 0.0,
                nose: self.rng.between(4.0, 15.0),
                hand: o.hand(),
            });
        }
        for d in &mut self.dogs {
            if let Some(o) = strollers.iter().find(|o| o.id == d.owner) {
                let long = self.joints[LOOKS[d.look].0 as usize].front.z;
                d.step(o, dt, long, s, &mut self.rng);
            }
        }
    }
}

/// Where a dog walks by its owner, `ahead_by` metres before them: at the right, behind them
/// where there is no room.
fn place_beside(o: &Stroller, ahead_by: f64, s: &impl Surroundings) -> Option<DVec3> {
    let way = ahead(o.heading);
    let right = DVec2::new(way.y, -way.x);
    [right * 0.62 + way * ahead_by, way * -0.95]
        .into_iter()
        .find_map(|by| {
            let p = o.at.truncate() + by;
            let at = p.extend(s.floor(p, o.at.z)?);
            ((at.z - o.at.z).abs() < 0.3 && !s.covered(at)).then_some(at)
        })
}

impl Dog {
    fn step(&mut self, o: &Stroller, dt: f32, long: f32, s: &impl Surroundings, rng: &mut Rng) {
        self.hand = o.hand();
        self.nose -= dt;
        if self.nose < -2.2 {
            self.nose = rng.between(7.0, 22.0);
        }
        let stands = o.vel.length() < 0.1;
        let by = if self.nose < 0.0 { -0.75 } else { 0.45 };
        let goal = place_beside(o, by, s).unwrap_or(o.at);
        let way = (goal - self.body.at).truncate();
        let resting = stands && way.length() < if self.rest > 0.0 { 1.0 } else { 0.25 };
        let vel = if resting {
            self.rest += dt;
            DVec2::ZERO
        } else {
            self.rest = 0.0;
            (o.vel + way * 1.8).clamp_length_max(3.4)
        };
        let sits = self.rest > 2.5;
        let up = if sits { 1.0 } else { -3.0 };
        self.sitting = (self.sitting + up * dt * 1.3).clamp(0.0, 1.0);
        if !self.body.go(vel, dt, long, s) {
            self.body.at.z += (o.at.z - self.body.at.z) * 0.5;
        }
    }
}

/// Whether the straight way from `a` to `b` is open and level.
fn way_open(s: &impl Surroundings, a: DVec3, b: DVec2) -> bool {
    let way = b - a.truncate();
    let n = (way.length() / 0.9).ceil().max(1.0) as usize;
    let mut z = a.z;
    (1..=n).all(|k| {
        let p = a.truncate() + way * (k as f64 / n as f64);
        stands(s, p, z).is_some_and(|q| {
            z = q.z;
            true
        })
    })
}

impl Cat {
    fn settle(m: &Moment, s: &impl Surroundings, rng: &mut Rng) -> Option<Cat> {
        let at = (0..10).find_map(|_| {
            let p = m.eye.truncate() + rng.ring(NEAR, FAR);
            let at = stands(s, p, s.floor(p, m.eye.z)?)?;
            let by_a_house = (0..8).any(|k| {
                let way = DVec2::from_angle(f64::from(k) * std::f64::consts::FRAC_PI_4);
                s.covered(at + (way * 6.0).extend(0.5))
            });
            let safe = m.dangers.iter().all(|d| d.clear(at) > 2.0);
            (by_a_house && safe).then_some(at)
        })?;
        let heading = f64::from(rng.between(0.0, std::f32::consts::TAU));
        Some(Cat {
            look: DOGS + rng.below(LOOKS.len() - DOGS),
            body: Body::new(at, heading, rng),
            sitting: 1.0,
            doing: Doing::Sit(rng.between(5.0, 25.0)),
            trapped: 0.0,
        })
    }

    fn flee(
        &self,
        m: &Moment,
        from: &Danger,
        s: &impl Surroundings,
        rng: &mut Rng,
    ) -> Option<DVec2> {
        let here = self.body.at;
        (0..18).find_map(|_| {
            let p = here.truncate() + rng.ring(6.0, 16.0);
            let there = p.extend(here.z);
            let away = from.clear(there) > from.clear(here) + 3.0;
            let safe = m.dangers.iter().all(|d| d.clear(there) > 1.0);
            (away && safe && way_open(s, here, p)).then_some(p)
        })
    }

    fn step(&mut self, m: &Moment, dt: f32, long: f32, s: &impl Surroundings, rng: &mut Rng) {
        let at = self.body.at;
        self.trapped -= dt;
        if self.trapped <= 0.0 && !matches!(self.doing, Doing::Run(_)) {
            if let Some(d) = m.dangers.iter().find(|d| d.clear(at) < 0.9) {
                match self.flee(m, d, s, rng) {
                    Some(to) => self.doing = Doing::Run(to),
                    None => self.trapped = TRAPPED,
                }
            }
        }
        let goes = match self.doing {
            Doing::Walk(to) => Some((to, 0.75)),
            Doing::Run(to) => Some((to, 5.5)),
            _ => None,
        };
        let sits_now = matches!(self.doing, Doing::Sit(_));
        let up = if sits_now { 1.4 } else { -5.0 };
        self.sitting = (self.sitting + up * dt).clamp(0.0, 1.0);
        let vel = match goes {
            Some((to, pace)) if self.sitting < 0.4 => {
                let way = to - at.truncate();
                let want = heading_of(way);
                let facing = crate::angle_to(self.body.heading, want).abs();
                self.body.heading = turned(self.body.heading, want, 9.0 * f64::from(dt));
                let gather = f64::from(self.body.speed) + 9.0 * f64::from(dt);
                let pace = f64::min(pace, gather.max(0.3)).min(way.length() * 3.0 + 0.2);
                if facing < 0.9 {
                    way.normalize_or_zero() * pace
                } else {
                    DVec2::ZERO
                }
            }
            _ => DVec2::ZERO,
        };
        let on_ground = self.body.go(vel, dt, long, s);
        self.doing = match self.doing {
            Doing::Sit(left) | Doing::Stand(left) if left <= 0.0 => {
                let p = at.truncate() + rng.ring(1.5, 7.0);
                if rng.unit() < 0.55 && way_open(s, at, p) {
                    Doing::Walk(p)
                } else {
                    Doing::Sit(rng.between(8.0, 35.0))
                }
            }
            Doing::Sit(left) => Doing::Sit(left - dt),
            Doing::Stand(left) => Doing::Stand(left - dt),
            Doing::Walk(to) | Doing::Run(to)
                if !on_ground || (to - self.body.at.truncate()).length() < 0.15 =>
            {
                Doing::Stand(rng.between(0.5, 3.0))
            }
            same => same,
        };
    }
}

#[cfg(test)]
mod tests;
