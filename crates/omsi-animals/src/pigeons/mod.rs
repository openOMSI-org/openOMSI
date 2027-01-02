//! Town pigeons: small flocks on the pavements near the viewer that walk about and peck, and
//! fly off together to another place when a bus or somebody comes too near.

pub mod model;

use crate::{
    Air, Danger, Figure, Moment, Rng, Surroundings, Wardrobe, ahead, angle_to, heading_of, ramp,
    sits, turned,
};
use glam::{DVec2, DVec3, Mat4, Vec3};
use std::f32::consts::TAU;

/// On the ground a bird's legs, body and head, in the air its body and wings.
pub const PARTS: usize = 6;

/// Birds and flocks at most.
const MOST: usize = 30;
const FLOCKS: usize = 3;
/// A flock is put out within these distances of the viewer and forgotten beyond the last (m).
const NEAR: f64 = 14.0;
const FAR: f64 = 42.0;
const GONE: f64 = 110.0;

const WALK: f32 = 0.32;
const CRUISE: f64 = 9.5;
/// The house in the way is looked for this far ahead (m) and this often (s).
const LOOK: f64 = 16.0;
const LOOK_EVERY: f32 = 0.2;
/// Seconds between two looks for somebody who comes near.
const WATCH_EVERY: f32 = 0.1;
/// A bird in the air longer than this (s) flies away for good.
const TIRED: f32 = 25.0;
/// One that leaves and still has the viewer beside it is taken away after this long (s).
const LOST: f32 = 55.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Stand(f32),
    Peck(f32),
    Walk(DVec2),
    /// Off in so many seconds.
    Startled(f32),
    Fly(Flight),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Flight {
    to: DVec3,
    over: f64,
    speed: f64,
    climb: f64,
    age: f32,
    looked: f32,
    /// A way round a house, kept until the next look.
    detour: Option<f64>,
    leaving: bool,
}

#[derive(Clone, Debug)]
pub struct Bird {
    pub at: DVec3,
    /// Radians clockwise from north.
    pub heading: f64,
    pub look: usize,
    /// Nose up and right wing down (radians).
    pitch: f32,
    roll: f32,
    /// The wings' beat; only in the air.
    wing: f32,
    gait: f32,
    checked: f32,
    doing: Doing,
}

/// How a bird holds itself.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pose {
    Ground {
        /// The body's nose down, and the head's place, nodding and turning on it.
        bow: f32,
        head: Vec3,
        nod: f32,
        turn: f32,
    },
    /// The right wing's angle over the level (radians).
    Air { wing: f32 },
}

impl Bird {
    fn new(at: DVec3, rng: &mut Rng) -> Bird {
        const OFTEN: [usize; 10] = [0, 0, 0, 1, 1, 2, 2, 2, 3, 4];
        Bird {
            at,
            heading: f64::from(rng.between(0.0, TAU)),
            look: OFTEN[rng.below(OFTEN.len())],
            pitch: 0.0,
            roll: 0.0,
            wing: rng.between(0.0, TAU),
            gait: rng.unit(),
            checked: rng.unit() * 0.25,
            doing: Doing::Stand(rng.between(0.0, 2.0)),
        }
    }

    pub fn flying(&self) -> bool {
        matches!(self.doing, Doing::Fly(_))
    }

    fn pose(&self) -> Pose {
        let ground = |bow, head, nod, turn| Pose::Ground {
            bow,
            head,
            nod,
            turn,
        };
        match self.doing {
            Doing::Fly(f) => {
                let glides = f.climb < -0.8 && f.speed > 4.0;
                let wing = if glides {
                    0.3 + 0.05 * self.wing.sin()
                } else {
                    let strong = ramp(7.0, 2.0, f.speed as f32);
                    0.18 + (0.62 + 0.4 * strong) * self.wing.sin()
                };
                Pose::Air { wing }
            }
            Doing::Walk(_) => {
                // (the head stays where it is in the world, then is thrust ahead)
                let held = 0.72;
                let y = if self.gait < held {
                    0.014 - 0.028 * self.gait / held
                } else {
                    -0.014 + 0.028 * ramp(held, 1.0, self.gait)
                };
                ground(0.04, Vec3::new(0.0, y, 0.0), 0.0, 0.0)
            }
            Doing::Peck(left) => {
                let down = ramp(0.0, 0.25, left) * (0.72 + 0.28 * (left * 9.0).sin());
                ground(0.8 * down, Vec3::ZERO, 1.15 * down, 0.0)
            }
            Doing::Startled(_) => ground(-0.1, Vec3::new(0.0, 0.0, 0.01), 0.0, 0.0),
            Doing::Stand(left) => {
                let turn = ((left * 0.8 + self.gait * TAU).sin() * 1.6).clamp(-1.0, 1.0);
                ground(0.0, Vec3::ZERO, 0.0, 0.7 * turn)
            }
        }
    }

    fn figure(&self) -> Figure<PARTS> {
        let heading = Mat4::from_rotation_z(-self.heading as f32);
        let mut parts = [None; PARTS];
        match self.pose() {
            Pose::Ground {
                bow,
                head,
                nod,
                turn,
            } => {
                let body = heading
                    * Mat4::from_translation(model::HIP)
                    * Mat4::from_rotation_x(self.pitch - bow);
                let head = body
                    * Mat4::from_translation(model::NECK - model::HIP + head)
                    * Mat4::from_rotation_z(turn)
                    * Mat4::from_rotation_x(-nod);
                parts[..3].copy_from_slice(&[Some(heading), Some(body), Some(head)]);
            }
            Pose::Air { wing } => {
                let body =
                    heading * Mat4::from_rotation_x(self.pitch) * Mat4::from_rotation_y(self.roll);
                let side = |s: f32| {
                    let root = model::SHOULDER * Vec3::new(s, 1.0, 1.0);
                    Some(body * Mat4::from_translation(root) * Mat4::from_rotation_y(-wing * s))
                };
                parts[3..].copy_from_slice(&[Some(body), side(1.0), side(-1.0)]);
            }
        }
        Figure {
            look: self.look,
            at: self.at,
            parts,
        }
    }
}

#[derive(Clone, Debug)]
struct Flock {
    home: DVec3,
    birds: Vec<Bird>,
    /// It goes for good, though some birds may still be on the ground.
    leaving: bool,
}

pub struct Pigeons {
    flocks: Vec<Flock>,
    rng: Rng,
    wait: f32,
    watch: f32,
    eye: Option<DVec3>,
    speed: f64,
}

impl Default for Pigeons {
    fn default() -> Pigeons {
        Pigeons {
            flocks: Vec::new(),
            rng: Rng::new(2080),
            wait: 0.0,
            watch: 0.0,
            eye: None,
            speed: 0.0,
        }
    }
}

/// How many flocks are about.
pub fn wanted(air: Air) -> usize {
    let day = ramp(-3.0, 3.0, air.sun);
    let warm = 0.3 + 0.7 * ramp(-4.0, 12.0, air.temp);
    let dry = 1.0 - 0.6 * air.falling.clamp(0.0, 1.0);
    let place = 0.35 + 0.65 * ramp(0.05, 0.35, air.urban);
    (FLOCKS as f32 * day * warm * dry * place).round() as usize
}

/// The models and plumages of the birds.
pub fn wardrobe() -> Wardrobe {
    let m = model::model();
    let [right, left] = m.wings;
    Wardrobe {
        models: vec![vec![m.legs, m.body, m.head, m.flying, right, left]],
        looks: (0..model::LOOKS).map(|l| (0, model::plumage(l))).collect(),
        picture: model::PICTURE,
        detail: 0.4,
    }
}

impl Pigeons {
    pub fn figures(&self) -> impl Iterator<Item = Figure<PARTS>> {
        self.birds().map(Bird::figure)
    }

    pub fn birds(&self) -> impl Iterator<Item = &Bird> {
        self.flocks.iter().flat_map(|f| &f.birds)
    }

    pub fn is_empty(&self) -> bool {
        self.flocks.is_empty()
    }

    /// `wanted`: how many flocks there should be ([`wanted`]).
    pub fn step(&mut self, m: &Moment, s: &impl Surroundings, wanted: usize) {
        if m.dt <= 0.0 || !m.eye.is_finite() {
            return;
        }
        let dt = m.dt.min(0.1);
        let moved = self.eye.map_or(0.0, |e| e.distance(m.eye));
        let jumped = self.eye.is_none() || moved > 60.0;
        self.eye = Some(m.eye);
        if jumped {
            self.flocks.clear();
            self.wait = 0.0;
        } else {
            let now = moved / f64::from(m.dt);
            self.speed += (now - self.speed) * f64::from(dt).min(1.0);
        }
        self.flocks.retain_mut(|f| {
            f.birds
                .retain(|b| (b.at - m.eye).truncate().length() < GONE);
            !f.birds.is_empty()
        });
        self.wait -= dt;
        if self.wait <= 0.0 {
            self.wait = 0.5;
            let staying = self.flocks.iter().filter(|f| !f.leaving).count();
            if staying < wanted {
                self.arrive(m, s, jumped);
            } else if staying > wanted {
                self.send_off(m, s);
            }
        }
        self.watch -= dt;
        if self.watch <= 0.0 {
            self.watch = WATCH_EVERY;
            for flock in &mut self.flocks {
                flock.watch(m, s, &mut self.rng);
            }
        }
        for flock in &mut self.flocks {
            flock.step(dt, s, &mut self.rng);
        }
        self.flocks.retain(|f| !f.birds.is_empty());
    }

    /// A new flock: on the ground when nobody can have looked there yet or it is far off,
    /// flying in from afar otherwise.
    fn arrive(&mut self, m: &Moment, s: &impl Surroundings, unseen: bool) {
        let room = MOST - self.birds().count().min(MOST);
        let many = (4 + self.rng.below(8)).min(room);
        if many < 3 {
            return;
        }
        let fast = self.speed > 4.0;
        let near = if fast { 35.0 } else { NEAR };
        let far = if fast { 90.0 } else { FAR };
        let homes: Vec<DVec3> = self.flocks.iter().map(|f| f.home).collect();
        let Some(home) = spot(m, s, &mut self.rng, m.eye, (near, far), None, &homes) else {
            return;
        };
        let wide = wide(many);
        let mut birds: Vec<Bird> = Vec::with_capacity(many);
        for _ in 0..many * 4 {
            if birds.len() == many {
                break;
            }
            let p = home.truncate() + self.rng.ring(0.0, wide);
            let free = |b: &Bird| (b.at.truncate() - p).length() > 0.3;
            if let (Some(at), true) = (sits(s, p, home.z), birds.iter().all(free)) {
                birds.push(Bird::new(at, &mut self.rng));
            }
        }
        if !unseen && !fast {
            let from = home.truncate() + self.rng.ring(70.0, 95.0);
            for b in &mut birds {
                let to = b.at;
                let start = from + self.rng.ring(0.0, 6.0);
                b.at = start.extend(home.z + f64::from(self.rng.between(16.0, 20.0)));
                b.heading = heading_of(to.truncate() - start);
                b.doing = Doing::Fly(Flight::new(to, &mut self.rng, CRUISE));
            }
            birds.retain(|b| !s.covered(b.at));
        }
        if birds.len() > 2 {
            self.flocks.push(Flock {
                home,
                birds,
                leaving: false,
            });
        }
    }

    fn send_off(&mut self, m: &Moment, s: &impl Surroundings) {
        let Self { flocks, rng, .. } = self;
        if let Some(f) = flocks.iter_mut().find(|f| !f.leaving) {
            f.flee(m, s, rng, m.eye, true);
        }
    }
}

/// How far a flock of `many` spreads (m).
fn wide(many: usize) -> f64 {
    0.5 + 0.75 * (many as f64).sqrt()
}

/// Somewhere for a flock, `range` metres from `around` and, if it flees, not past `from`.
fn spot(
    m: &Moment,
    s: &impl Surroundings,
    rng: &mut Rng,
    around: DVec3,
    range: (f64, f64),
    from: Option<DVec3>,
    others: &[DVec3],
) -> Option<DVec3> {
    (0..14).find_map(|_| {
        let way = rng.ring(range.0, range.1);
        if from.is_some_and(|f| way.dot((around - f).truncate()) < 0.0) {
            return None;
        }
        let p = around.truncate() + way;
        let at = p.extend(s.floor(p, around.z)?);
        let level = [DVec2::X, DVec2::Y, -DVec2::X, -DVec2::Y]
            .iter()
            .all(|d| sits(s, p + *d * 0.8, at.z).is_some());
        let safe = m.dangers.iter().all(|d| d.clear(at) > 3.0);
        let alone = others.iter().all(|o| o.distance(at) > 9.0);
        (level && safe && alone).then_some(at)
    })
}

impl Flight {
    fn new(to: DVec3, rng: &mut Rng, speed: f64) -> Flight {
        Flight {
            to,
            over: f64::from(rng.between(5.0, 9.0)),
            speed,
            climb: 0.0,
            age: 0.0,
            looked: rng.unit() * LOOK_EVERY,
            detour: None,
            leaving: false,
        }
    }
}

impl Flock {
    fn flee(
        &mut self,
        m: &Moment,
        s: &impl Surroundings,
        rng: &mut Rng,
        from: DVec3,
        for_good: bool,
    ) {
        let others = [self.home];
        let next = (!for_good)
            .then(|| spot(m, s, rng, self.home, (22.0, 48.0), Some(from), &others))
            .flatten();
        let away = (self.home - from).truncate().normalize_or(DVec2::Y);
        let wide = wide(self.birds.len());
        for b in self.birds.iter_mut().filter(|b| !b.flying()) {
            let late = 0.05 * (b.at - from).length() as f32;
            b.doing = Doing::Startled(rng.between(0.0, 0.25) + late.min(0.5));
        }
        self.leaving = next.is_none();
        self.home = next.unwrap_or(self.home + (away * 160.0).extend(25.0));
        for b in &mut self.birds {
            if let Doing::Fly(f) = &mut b.doing {
                let p = self.home.truncate() + rng.ring(0.0, wide);
                f.to = sits(s, p, self.home.z).unwrap_or(self.home);
                f.leaving = self.leaving;
            }
        }
    }

    fn watch(&mut self, m: &Moment, s: &impl Surroundings, rng: &mut Rng) {
        let close = |d: &&Danger| d.clear(self.home) < 12.0 + wide(self.birds.len());
        let scared = m.dangers.iter().filter(close).find(|d| {
            let on_ground = |b: &&Bird| !b.flying() && !matches!(b.doing, Doing::Startled(_));
            self.birds
                .iter()
                .filter(on_ground)
                .any(|b| d.clear(b.at) < 0.0)
        });
        if let Some(d) = scared.copied() {
            let (a, b) = (d.from, d.to);
            let t = (self.home - a).dot(b - a) / (b - a).length_squared().max(1e-9);
            self.flee(m, s, rng, a + (b - a) * t.clamp(0.0, 1.0), false);
        }
    }

    fn step(&mut self, dt: f32, s: &impl Surroundings, rng: &mut Rng) {
        let (home, wide) = (self.home, wide(self.birds.len()));
        let leaving = self.leaving;
        let idle =
            |b: &Bird| matches!(b.doing, Doing::Stand(left) | Doing::Peck(left) if left <= 0.0);
        let places: Vec<DVec2> = if self.birds.iter().any(idle) {
            self.birds.iter().map(|b| b.at.truncate()).collect()
        } else {
            Vec::new()
        };
        for (i, b) in self.birds.iter_mut().enumerate() {
            b.doing = match b.doing {
                Doing::Startled(left) if left > 0.0 => Doing::Startled(left - dt),
                Doing::Startled(_) => {
                    let p = home.truncate() + rng.ring(0.0, wide);
                    let to = sits(s, p, home.z).unwrap_or(home);
                    b.heading = heading_of(to.truncate() - b.at.truncate());
                    let mut f = Flight::new(to, rng, 1.5);
                    f.climb = 2.6;
                    f.leaving = leaving;
                    b.wing = 0.0;
                    Doing::Fly(f)
                }
                Doing::Fly(f) => b.fly(f, dt, s, rng),
                Doing::Walk(to) => b.walk(to, dt, s, rng),
                Doing::Stand(left) | Doing::Peck(left) if left <= 0.0 => {
                    let p = home.truncate() + rng.ring(0.0, wide);
                    let free = |(k, q): (usize, &DVec2)| k == i || q.distance(p) > 0.3;
                    match rng.unit() {
                        r if r < 0.45 => Doing::Peck(rng.between(0.8, 3.0)),
                        r if r < 0.9
                            && places.iter().enumerate().all(free)
                            && sits(s, p, b.at.z).is_some() =>
                        {
                            Doing::Walk(p)
                        }
                        _ => Doing::Stand(rng.between(0.6, 3.5)),
                    }
                }
                Doing::Stand(left) => Doing::Stand(left - dt),
                Doing::Peck(left) => Doing::Peck(left - dt),
            };
        }
        self.birds
            .retain(|b| !matches!(b.doing, Doing::Fly(f) if f.leaving && f.age > LOST));
    }
}

impl Bird {
    fn walk(&mut self, to: DVec2, dt: f32, s: &impl Surroundings, rng: &mut Rng) -> Doing {
        let way = to - self.at.truncate();
        if way.length() < 0.08 {
            return Doing::Peck(rng.between(0.8, 2.5));
        }
        let want = heading_of(way);
        self.heading = turned(self.heading, want, 4.0 * f64::from(dt));
        let straight = angle_to(self.heading, want).cos().max(0.0);
        let by = ahead(self.heading) * (f64::from(WALK * dt) * straight);
        self.at += by.extend(0.0);
        self.gait = (self.gait + dt * 2.9).fract();
        self.checked -= dt;
        if self.checked <= 0.0 {
            self.checked = 0.25;
            match s.floor(self.at.truncate(), self.at.z) {
                Some(z) if (z - self.at.z).abs() < 0.2 => self.at.z = z,
                _ => return Doing::Stand(1.0),
            }
        }
        Doing::Walk(to)
    }

    fn fly(&mut self, mut f: Flight, dt: f32, s: &impl Surroundings, rng: &mut Rng) -> Doing {
        let step = f64::from(dt);
        f.age += dt;
        if !f.leaving && f.age > TIRED {
            f.leaving = true;
            f.to = self.at + (ahead(self.heading) * 2.0 * GONE).extend(0.0);
        }
        let way = (f.to - self.at).truncate();
        let far = way.length();
        if !f.leaving && far < 0.35 && self.at.z - f.to.z < 0.3 {
            self.at = f.to;
            (self.pitch, self.roll) = (0.0, 0.0);
            return Doing::Stand(rng.between(0.3, 1.5));
        }
        let want = heading_of(way);
        f.looked -= dt;
        if f.looked <= 0.0 {
            f.looked = LOOK_EVERY;
            let reach = LOOK.min(far);
            let open = |h: f64| {
                let way = ahead(h).extend((f.climb / f.speed.max(2.0)).clamp(-0.5, 0.5));
                (1..=8).all(|k| !s.covered(self.at + way * (reach * f64::from(k) / 8.0)))
            };
            let ways = [0.0, 0.5, -0.5, 1.0, -1.0, 1.6, -1.6, 2.4, -2.4];
            let clear = ways.into_iter().map(|a| want + a).find(|h| open(*h));
            f.detour = clear.filter(|h| *h != want);
            if clear != Some(want) {
                f.over = (f.over + 1.5).min(45.0);
            }
        }
        let was = self.heading;
        let nimble = if far < 8.0 { 7.0 } else { 2.8 };
        self.heading = turned(was, f.detour.unwrap_or(want), nimble * step);
        let landing = !f.leaving && f.detour.is_none() && far < 18.0;
        let speed = if landing {
            (far * 1.0).clamp(0.9, CRUISE)
        } else {
            CRUISE
        };
        let gain = if speed > f.speed { 7.0 } else { 9.0 };
        f.speed += (speed - f.speed).clamp(-gain * step, gain * step);
        let high = if f.leaving {
            self.at.z + 3.0
        } else if landing {
            f.to.z + far * 0.42
        } else {
            f.to.z + f.over
        };
        let climb = ((high - self.at.z) * 1.6).clamp(-3.6, 4.2);
        f.climb += (climb - f.climb).clamp(-9.0 * step, 9.0 * step);
        let to = self.at + (ahead(self.heading) * f.speed).extend(f.climb) * step;
        if s.covered(to) && !s.covered(self.at) {
            self.at.z += 3.0 * step;
            f.speed = 1.5;
            f.looked = 0.0;
        } else {
            self.at = to;
        }
        if !f.leaving && self.at.z < f.to.z {
            self.at.z = f.to.z;
            f.climb = f.climb.max(0.0);
        }
        let bank = (angle_to(was, self.heading) / step.max(1e-6) * 0.3).clamp(-0.9, 0.9) as f32;
        self.roll += (bank - self.roll) * (dt * 6.0).min(1.0);
        let slow = ramp(5.0, 1.5, f.speed as f32);
        let nose = 0.75 * slow + 0.06 * f.climb as f32 * (1.0 - slow);
        self.pitch += (nose - self.pitch) * (dt * 7.0).min(1.0);
        let beat = 6.0 + 3.0 * ramp(7.0, 2.0, f.speed as f32);
        self.wing = (self.wing + dt * beat * TAU) % TAU;
        Doing::Fly(f)
    }
}

#[cfg(test)]
mod tests;
