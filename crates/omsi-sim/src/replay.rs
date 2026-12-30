//! The last minutes of the drive, to be looked at again (#902): ten times a second where
//! the player's bus and the traffic round it stand and the values of the bus's script
//! variables, which turn its wheels, move its doors and light its lamps.

use crate::VehicleInstance;
use crate::ai_traffic::TrafficSim;
use crate::ai_traffic::fixed_step::PartPose;
use crate::tick::{BodyPose, poses_of};
use hashbrown::HashMap;
use std::collections::VecDeque;

pub mod file;

/// How far back it goes (s).
pub const LENGTH: f64 = 180.0;
/// The time between two shots (s).
pub const EVERY: f64 = 0.1;
/// The traffic within this distance of the bus is kept (m).
const NEAR: f64 = 400.0;
/// The cars remembered before those of no shot any more are forgotten.
const MOST_SEEN: usize = 2_000;

/// One moment of the drive.
#[derive(Default)]
struct Shot {
    t: f64,
    bus: Vec<BodyPose>,
    vars: Vec<f32>,
    /// Each car's id and the run of its parts in `parts`.
    cars: Vec<(u64, usize, usize)>,
    parts: Vec<PartPose>,
}

/// A moment as it is shown.
#[derive(Default, Clone)]
pub struct View {
    pub bus: Vec<BodyPose>,
    pub vars: Vec<f32>,
    pub cars: HashMap<u64, Vec<PartPose>>,
}

#[derive(Default)]
pub struct Recorder {
    shots: VecDeque<Shot>,
    /// Whose drive it is (the player's vehicle's number).
    of: u64,
    /// What the cars are, by id: one may have left the road by the time it is saved.
    seen: HashMap<u64, file::Car>,
}

impl Recorder {
    pub fn clear(&mut self) {
        self.shots.clear();
        self.seen.clear();
    }

    /// The first and the last moment kept.
    pub fn span(&self) -> Option<(f64, f64)> {
        Some((self.shots.front()?.t, self.shots.back()?.t))
    }

    /// Takes a shot at `t` (s) when one is due. Another vehicle, or a time gone back (a
    /// loaded situation), begins a new recording.
    pub fn take(&mut self, t: f64, of: u64, bus: &VehicleInstance, traffic: Option<&TrafficSim>) {
        let last = self.shots.back().map(|s| (s.t, s.vars.len()));
        let vars = &bus.state.vars;
        if of != self.of || last.is_some_and(|(at, n)| t < at || n != vars.len()) {
            self.clear();
            self.of = of;
        } else if last.is_some_and(|(at, _)| t < at + EVERY - 1e-6) {
            return;
        }
        // (the oldest shot's buffers serve again)
        let old = self.shots.front().is_some_and(|s| s.t < t - LENGTH);
        let mut shot = if old {
            self.shots.pop_front().unwrap_or_default()
        } else {
            Shot::default()
        };
        shot.t = t;
        shot.bus = poses_of(bus);
        shot.vars.clone_from(vars);
        shot.cars.clear();
        shot.parts.clear();
        for c in traffic.iter().flat_map(|t| &t.cars) {
            let v = &c.vehicle;
            if (v.position - bus.position).length() > NEAR {
                continue;
            }
            let from = shot.parts.len();
            shot.parts.push((v.position, v.heading, v.pitch, v.bank));
            let trailers = v.trailers.iter();
            shot.parts
                .extend(trailers.map(|t| (t.position, t.heading, t.pitch, t.bank)));
            shot.cars.push((c.id, from, shot.parts.len()));
            self.seen.entry(c.id).or_insert_with(|| car_of(v));
        }
        self.shots.push_back(shot);
        if self.seen.len() > MOST_SEEN {
            let shots = &self.shots;
            let kept: hashbrown::HashSet<u64> =
                (shots.iter().flat_map(|s| &s.cars)).map(|c| c.0).collect();
            self.seen.retain(|id, _| kept.contains(id));
        }
    }

    /// The moment `t`: the vehicles between the shots before and after it, the variables of
    /// the one before.
    pub fn at(&self, t: f64) -> Option<View> {
        let k = self.shots.partition_point(|s| s.t <= t).max(1) - 1;
        let a = self.shots.get(k)?;
        let b = self.shots.get(k + 1).unwrap_or(a);
        let w = if b.t > a.t {
            ((t - a.t) / (b.t - a.t)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let mix = |x: &BodyPose, y: &BodyPose| BodyPose::between(x, y, w);
        let later: HashMap<u64, &[PartPose]> = b
            .cars
            .iter()
            .map(|&(id, from, to)| (id, &b.parts[from..to]))
            .collect();
        let cars = a
            .cars
            .iter()
            .map(|&(id, from, to)| {
                let now = &a.parts[from..to];
                let then = later.get(&id).filter(|p| p.len() == now.len());
                let parts = now
                    .iter()
                    .zip(*then.unwrap_or(&now))
                    .map(|(x, y)| part(&mix(&body(x), &body(y))))
                    .collect();
                (id, parts)
            })
            .collect();
        Some(View {
            bus: a.bus.iter().zip(&b.bus).map(|(x, y)| mix(x, y)).collect(),
            vars: a.vars.clone(),
            cars,
        })
    }
}

/// A vehicle's file from its `Vehicles` folder on, as another installation finds it.
pub fn file_of(v: &VehicleInstance) -> String {
    let path = v.ty.def.path.to_string_lossy().replace('\\', "/");
    match path.to_ascii_lowercase().rfind("/vehicles/") {
        Some(i) => path[i + 1..].to_string(),
        None => path,
    }
}

fn car_of(v: &VehicleInstance) -> file::Car {
    let scheme = v.host.paint_scheme.flatten();
    let paint = scheme.and_then(|k| v.ty.paint_schemes.get(k));
    file::Car {
        file: file_of(v),
        paint: paint.map(|p| p.name.trim().to_string()).unwrap_or_default(),
    }
}

fn body(p: &PartPose) -> BodyPose {
    BodyPose {
        position: p.0,
        heading: p.1,
        pitch: p.2,
        bank: p.3,
    }
}

fn part(p: &BodyPose) -> PartPose {
    (p.position, p.heading, p.pitch, p.bank)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_traffic::lateral_tests::{Fixture, add_car, net_of, street, traffic};

    /// Ten seconds of a bus going north at 10 m/s beside a car at 5 m/s, a shot asked for
    /// every fiftieth of a second.
    fn drive(secs: f64) -> (Recorder, u64) {
        let f = Fixture::new();
        let mut t = traffic(&f, net_of(vec![street(0.0, 0.0, 0.0, 4000.0)], &[]));
        let id = add_car(&mut t, &f, 0, 10.0, 0xa1, Some(0.0));
        let mut bus = f.vehicle();
        bus.state.vars = vec![0.0; 3];
        let mut r = Recorder::default();
        for k in 0..=(secs * 50.0).round() as usize {
            let now = k as f64 / 50.0;
            bus.position.y = now * 10.0;
            bus.state.vars[1] = now as f32;
            t.cars[0].vehicle.position.y = now * 5.0;
            r.take(now, 1, &bus, Some(&t));
        }
        (r, id)
    }

    #[test]
    fn a_moment_between_two_shots_is_between_them() {
        let (r, id) = drive(10.0);
        let (from, to) = r.span().unwrap();
        assert!(from == 0.0 && (to - 10.0).abs() < 1e-6);
        assert!(r.shots.len() <= 101, "{} shots", r.shots.len());
        let v = r.at(4.05).unwrap();
        assert!((v.bus[0].position.y - 40.5).abs() < 0.01, "{:?}", v.bus[0]);
        assert!((v.cars[&id][0].0.y - 20.25).abs() < 0.01);
        assert!((v.vars[1] - 4.0).abs() < 0.03, "{}", v.vars[1]);
        // before the first and after the last: those
        assert_eq!(r.at(-5.0).unwrap().bus[0].position.y, 0.0);
        assert!((r.at(99.0).unwrap().bus[0].position.y - 100.0).abs() < 1e-6);
        assert!(Recorder::default().at(0.0).is_none());
    }

    #[test]
    fn it_keeps_the_last_minutes_of_one_vehicle() {
        let (mut r, _) = drive(LENGTH + 20.0);
        let (from, to) = r.span().unwrap();
        assert!((to - from - LENGTH).abs() < 0.3, "{from} to {to}");
        // another vehicle, then a time gone back
        let f = Fixture::new();
        let mut bus = f.vehicle();
        bus.state.vars = vec![0.0; 3];
        r.take(to + 1.0, 2, &bus, None);
        assert_eq!(r.span(), Some((to + 1.0, to + 1.0)));
        r.take(5.0, 2, &bus, None);
        assert_eq!(r.span(), Some((5.0, 5.0)));
    }
}
