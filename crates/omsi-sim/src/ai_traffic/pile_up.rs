//! AI vehicles that run into each other: both are knocked off their routes, as the player's bus
//! knocks a car off its (`accident`), and what one of them slides into is hit in its turn. A
//! crash the player had no part in clears up by itself: the cars drive on and leave the map once
//! nobody sees them.

use super::control::CAR_BOX;
use super::*;
use crate::ai_motion::MotionKind;
use crate::vehicle::crash_energy;

/// m/s the two close at: from here on a crash, and from `BUMP` a knock both drive on from.
const CRASH: f64 = 4.0;
const BUMP: f64 = 0.5;
/// m the bodies are into each other before it counts.
const DEEP: f64 = 0.05;
/// m/s two bodies left in each other are moved apart at.
const PART: f64 = 2.0;
/// s the wrecks stand, s more at least once another car has run into them, and s at the most:
/// the street behind them must not stay shut.
const STANDS: f32 = 20.0;
const STANDS_MORE: f32 = 8.0;
const STANDS_MAX: f32 = 40.0;

/// A crash among the traffic alone.
#[derive(Debug)]
pub(super) struct Scene {
    cars: Vec<u64>,
    left: f32,
    at_most: f32,
}

impl accident::Accidents {
    /// These cars are a player's accident now: only the player's call clears them.
    pub(super) fn leave_scenes(&mut self, cars: &[u64]) {
        for s in &mut self.scenes {
            s.cars.retain(|c| !cars.contains(c));
        }
    }
}

struct Touch {
    /// From the second car towards the first (unit).
    normal: DVec2,
    depth: f64,
    point: DVec3,
    /// m/s, positive while they come together.
    closing: f64,
}

pub(super) fn bodies(c: &AiCar) -> Vec<Obb> {
    let car = &c.vehicle;
    let v = velocity(c);
    let main = car.ty.def.crash_box().unwrap_or(CAR_BOX);
    let rear = (car.trailers.iter())
        .filter_map(|t| Some((t.ty.def.crash_box()?, t.position, t.body_heading())));
    std::iter::once((main, car.position, car.body_heading()))
        .chain(rear)
        .map(|(bb, at, heading)| {
            Obb::from_box(bb, at, heading).moving(v, car.physics.mass_kg, c.id)
        })
        .collect()
}

fn touch(a: &AiCar, b: &AiCar) -> Option<Touch> {
    let (a, b) = (bodies(a), bodies(b));
    let (c, closing) = (a.iter())
        .flat_map(|x| b.iter().map(move |y| (x, y)))
        .filter_map(|(x, y)| {
            let c = x.contact(y)?;
            Some((c, (y.velocity - x.velocity).dot(c.normal)))
        })
        .max_by(|p, q| p.0.depth.total_cmp(&q.0.depth))?;
    Some(Touch {
        normal: c.normal,
        depth: c.depth,
        point: c.point.extend(crate::collision::impact_height(c.z0, c.z1)),
        closing,
    })
}

fn velocity(c: &AiCar) -> DVec2 {
    let h = c.vehicle.body_heading().to_radians();
    DVec2::new(h.sin(), h.cos()) * c.state.signed_speed() as f64 + c.body.impact_velocity()
}

/// Two cars on their ways that hardly move against each other (a queue) have nothing to settle.
fn can_hit(a: &AiCar, b: &AiCar) -> bool {
    a.body.is_loose()
        || b.body.is_loose()
        || (velocity(a) - velocity(b)).length_squared() > BUMP * BUMP
}

fn moves(c: &AiCar) -> bool {
    c.state.speed.abs() > 0.3 || c.body.impact_velocity().length_squared() > 0.01
}

impl TrafficSim {
    /// After the bodies have moved.
    pub(super) fn cars_hit_cars(&mut self, dt: f32) {
        self.see_to_scenes(dt);
        // (from west to east: each car looks only at those its reach comes near)
        let mut row: Vec<(DVec3, f64, usize)> = (self.cars.iter().enumerate())
            .map(|(k, c)| {
                let long = c.state.front.max(c.state.rear).max(c.tail);
                (c.vehicle.position, (long + c.half_width) as f64, k)
            })
            .collect();
        row.sort_unstable_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.2.cmp(&b.2)));
        let widest = row.iter().fold(0.0, |w: f64, r| w.max(r.1));
        for (n, &(at, reach, a)) in row.iter().enumerate() {
            for &(to, r, b) in &row[n + 1..] {
                let d = to - at;
                if d.x > reach + widest {
                    break;
                }
                let near = d.truncate().length_squared() <= (reach + r) * (reach + r);
                if !near || d.z.abs() > 4.0 {
                    continue;
                }
                let moving = [a, b]
                    .map(|k| self.cars[k].body.kind == MotionKind::Road && moves(&self.cars[k]));
                let (i, j) = if moving[0] { (a, b) } else { (b, a) };
                let other = &self.cars[j];
                if !(moving[0] || moving[1]) || other.body.kind == MotionKind::Air {
                    continue;
                }
                if !can_hit(&self.cars[i], other) {
                    continue;
                }
                if let Some(t) = touch(&self.cars[i], other).filter(|t| t.depth > DEEP) {
                    if t.closing > CRASH {
                        self.crash(i, j, &t);
                    } else if t.closing > BUMP {
                        self.bump(i, j, &t);
                    }
                    self.part(i, j, &t, dt);
                }
            }
        }
    }

    /// They bounce off each other and stop, and go back onto their ways.
    fn bump(&mut self, i: usize, j: usize, t: &Touch) {
        let mass = [i, j].map(|k| self.cars[k].vehicle.physics.mass_kg);
        for (k, push, own, striker) in [
            (i, t.normal, mass[0], mass[1]),
            (j, -t.normal, mass[1], mass[0]),
        ] {
            let car = &mut self.cars[k];
            if car.body.kind != MotionKind::Road {
                continue;
            }
            car.body
                .collision_impulse(push, t.closing as f32, striker, own);
            let h = car.vehicle.heading.to_radians();
            if DVec2::new(h.sin(), h.cos()).dot(push) * (car.state.signed_speed() as f64) < 0.0 {
                car.state.speed = 0.0;
            }
        }
    }

    fn crash(&mut self, i: usize, j: usize, t: &Touch) {
        let mass = [i, j].map(|k| self.cars[k].vehicle.physics.mass_kg);
        let speed = t.closing as f32;
        let energy = 0.5 * crash_energy(speed, mass[0], mass[1]);
        log::info!(
            "AI cars {} and {} crashed at {:.0} km/h at ({:.1}, {:.1})",
            self.cars[i].id,
            self.cars[j].id,
            speed * 3.6,
            t.point.x,
            t.point.y
        );
        for (k, push, striker) in [(i, t.normal, mass[1]), (j, -t.normal, mass[0])] {
            let car = &mut self.cars[k];
            if car.body.kind == MotionKind::Road && !car.vehicle.ty.def.fixed {
                car.body.knock_loose(car.state.signed_speed());
                car.state.speed = 0.0;
                car.state.reverse_target = None;
                car.recovery.active = false;
            }
            let own = car.vehicle.physics.mass_kg;
            let dv = car.body.collision_impulse(push, speed, striker, own);
            let lever = (t.point - car.vehicle.position).truncate();
            car.body
                .collision_spin(lever, push, dv, 2.0 * car.half_width);
            car.vehicle
                .dented_by(t.point, push.extend(0.0), speed, energy);
        }
        self.book_crash(i, j);
    }

    /// Whose accident it is, for the cars knocked loose: a car the player's crash threw into
    /// another makes that one the player's too, without a second accident being counted, and
    /// one run into a wreck the police see to is theirs as well.
    pub(super) fn book_crash(&mut self, i: usize, j: usize) {
        let loose = [i, j].map(|k| &self.cars[k]).into_iter();
        let (police, ids): (Vec<u64>, Vec<u64>) = (loose.filter(|c| c.body.is_loose()))
            .map(|c| c.id)
            .partition(|&id| self.police.on_call(id));
        // (it is on its way to an accident and drives on by itself)
        self.open_scene(&police);
        if self.police.sees_to(&ids, &self.accident.by_car) {
            self.accident.leave_scenes(&ids);
            return;
        }
        let by_car = &mut self.accident.by_car;
        if let Some(by) = ids.iter().find_map(|id| by_car.get(id).copied()) {
            for &id in &ids {
                by_car.entry(id).or_insert(by);
            }
            self.accident.leave_scenes(&ids);
            return;
        }
        self.open_scene(&ids);
    }

    fn open_scene(&mut self, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        let scenes = &mut self.accident.scenes;
        match (scenes.iter_mut()).find(|s| s.cars.iter().any(|c| ids.contains(c))) {
            Some(s) => {
                s.cars.extend(ids);
                s.cars.sort_unstable();
                s.cars.dedup();
                s.left = s.left.max(STANDS_MORE);
            }
            None => scenes.push(Scene {
                cars: ids.to_vec(),
                left: STANDS,
                at_most: STANDS_MAX,
            }),
        }
    }

    fn see_to_scenes(&mut self, dt: f32) {
        let mut over = Vec::new();
        self.accident.scenes.retain_mut(|s| {
            s.left -= dt;
            s.at_most -= dt;
            let stands = s.left.min(s.at_most) > 0.0;
            if !stands {
                over.append(&mut s.cars);
            }
            stands
        });
        if over.is_empty() {
            return;
        }
        self.let_go(&over);
        // (a timetable bus goes on with its trip)
        for c in (self.cars.iter_mut()).filter(|c| over.contains(&c.id) && !c.is_bus()) {
            c.gone = true;
            c.recovery.leaving_crash = true;
            c.recovery.origin_odometer = c.state.odometer;
        }
    }

    /// Bodies left in each other move apart; one on its route does not give way.
    fn part(&mut self, i: usize, j: usize, t: &Touch, dt: f32) {
        let loose = [i, j].map(|k| self.cars[k].body.is_loose());
        let by = t.normal * t.depth.min(PART * dt as f64);
        let share = if loose[0] && loose[1] { 0.5 } else { 1.0 };
        self.cars[i].body.push_out(by * share);
        self.cars[j].body.push_out(-by * share);
    }
}
