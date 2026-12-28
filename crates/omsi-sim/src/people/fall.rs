//! A hard bend, braking or start now and then throws a rider of the player's bus who is on
//! their feet to the floor. They cry out, lie there a moment and get up again.

use super::*;
use crate::human::Tumble;

/// The chance of it for each of them, each time.
pub(super) const CHANCE: f64 = 0.08;
/// The most who are on the floor at once: the others hold on.
pub(super) const MOST: usize = 3;
/// Seconds they take to go down, to come to themselves (at least, and at most that much more)
/// and to get up.
const DOWN: f64 = 0.95;
const LIE: f64 = 0.9;
const LIE_MORE: f64 = 1.6;
const UP: f64 = 2.0;
/// Where a body that falls comes to lie, along its way down from where it stood (m), and how
/// far from its middle a seat's and the bus's side have to be.
const LIES: [f64; 5] = [-0.55, 0.3, 0.6, 0.9, 1.2];
const FROM_SEAT: f64 = 0.42;
const FROM_SIDE: f64 = 0.4;
/// How far it may be from where people walk or stand (m): a cabin does not tell where its
/// partitions are.
const FROM_WAY: f64 = 0.45;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fall {
    since: f64,
    now: f64,
    /// Which way they go down: a direction of the bus's floor (x right, y forward).
    dir: DVec2,
    lie: f64,
    left: bool,
}

/// Somebody crying out, for the app to play.
#[derive(Debug, Clone, Copy)]
pub struct Cry {
    pub position: DVec3,
    pub speaker: u32,
    /// A woman's or a child's voice.
    pub high: bool,
}

impl Fall {
    /// `luck` 0 … 1: how this one goes.
    pub(super) fn new(since: f64, dir: DVec2, luck: f64) -> Fall {
        Fall {
            since,
            now: since,
            dir,
            lie: LIE + LIE_MORE * luck,
            left: (luck * 8.0) as u32 % 2 == 1,
        }
    }

    pub(super) fn over(&self) -> bool {
        !(0.0..DOWN + self.lie + UP).contains(&(self.now - self.since))
    }

    /// How somebody facing `yaw` (radians, in the bus) is falling now.
    pub(super) fn tumble(&self, yaw: f64) -> Tumble {
        let t = self.now - self.since;
        let at = if t < DOWN {
            t / DOWN
        } else if t < DOWN + self.lie {
            1.0 + (t - DOWN) / self.lie
        } else {
            2.0 + (t - DOWN - self.lie) / UP
        };
        let to = (self.dir.x.atan2(self.dir.y) - yaw).to_degrees();
        let to = (to + 180.0).rem_euclid(360.0) - 180.0;
        let back = to.abs() > 90.0;
        Tumble {
            at: at as f32,
            turn: if back { to - 180f64.copysign(to) } else { to } as f32,
            back,
            left: self.left,
        }
    }
}

/// The way down for somebody at `at` who is `thrown` that way: the nearest to it with the floor
/// free. None: they fall against something and stay on their feet.
pub(super) fn way_down(bus: &BusNow, at: DVec2, thrown: DVec2) -> Option<DVec2> {
    let cabin = &bus.cabin;
    let near = |p: DVec2, q: DVec2, far: f64| p.distance_squared(q) < far * far;
    let point = |k: i32| {
        let q = cabin.graph.points.get(k as usize)?;
        Some(q.truncate().as_dvec2())
    };
    let walked = |p: DVec2| {
        cabin.links.iter().any(|(a, b, _)| {
            point(*a).zip(point(*b)).is_some_and(|(a, b)| {
                near(p, crate::crowd::project_on_segment(p, a, b).0, FROM_WAY)
            })
        })
    };
    let seat = |s: &Seat| s.pos.truncate().as_dvec2();
    let free = |dir: &DVec2| {
        LIES.iter().all(|far| {
            let p = at + *dir * *far;
            let (off, here) = (p - bus.centre, at - bus.centre);
            off.x.abs() < (bus.half.x - FROM_SIDE).max(here.x.abs())
                && off.y.abs() < bus.half.y - FROM_SIDE
                && !cabin
                    .seats
                    .iter()
                    .any(|s| s.seated && near(p, seat(s), FROM_SEAT))
                && (*far < 0.0
                    || walked(p)
                    || cabin
                        .seats
                        .iter()
                        .any(|s| !s.seated && near(p, seat(s), FROM_WAY)))
        })
    };
    (0..13)
        .map(|k| (k as f64 / 2.0).ceil() * if k % 2 == 0 { 15f64 } else { -15.0 })
        .map(|deg| DVec2::from_angle(deg.to_radians()).rotate(thrown))
        .find(free)
}

impl PeopleSim {
    /// Who cried out since the last call.
    pub fn take_cries(&mut self) -> Vec<Cry> {
        std::mem::take(&mut self.cries)
    }

    /// The player's bus has just been driven hard: each rider on their feet may fall.
    pub(super) fn throw_riders(&mut self, bus: &BusNow) {
        // (away from the bus's acceleration)
        let push = DVec2::new(self.comfort.slow_lat as f64, self.comfort.fast_long as f64);
        let thrown = -push.normalize_or(DVec2::Y);
        let n = self.people.len();
        let down = |i: &usize| self.pax(*i).is_some_and(|p| p.fall.is_some());
        let mut room = MOST.saturating_sub((0..n).filter(down).count());
        // (from anywhere in the list, or the same ones would always be the first)
        let first = (self.rand_f() * n as f64) as usize;
        for i in (0..n).map(|k| (first + k) % n) {
            if room == 0 {
                break;
            }
            if self.may_fall(i) && self.rand_f() < CHANCE {
                let at = self.pax(i).unwrap().pos.truncate();
                let Some(dir) = way_down(bus, at, thrown) else {
                    continue;
                };
                let luck = self.rand_f();
                self.fall(i, Fall::new(self.time, dir, luck));
                room -= 1;
            }
        }
    }

    fn may_fall(&self, i: usize) -> bool {
        let x = &self.people[i];
        let steady = matches!(x.carry, Carry::Rollator | Carry::Pram | Carry::Wheelchair);
        !steady
            && !x.remote
            && x.puppet.is_none()
            && self.pax(i).is_some_and(|p| {
                p.inside == Some(BusId::Player)
                    && p.pax_state < 1.5
                    && p.fall.is_none()
                    && matches!(
                        p.task,
                        Task::InBusToPlace | Task::InBusToExit | Task::SittingInBus
                    )
            })
    }

    fn fall(&mut self, i: usize, fall: Fall) {
        let p = self.pax_mut(i).unwrap();
        p.fall = Some(fall);
        (p.speed, p.moved) = (0.0, 0.0);
        let x = &self.people[i];
        if debug_pax() {
            log::info!("t={:.1} pax {} falls over", self.time, x.label());
        }
        let manner = x.ty.manner();
        // (a run without sound never collects them)
        if self.voices == 0 && self.cries.len() < 16 {
            self.cries.push(Cry {
                position: x.position + DVec3::Z * 1.4,
                speaker: x.id,
                high: manner.female || manner.child,
            });
        }
    }

    /// Person `i` lies on the floor or is getting up: they do nothing else meanwhile.
    pub(super) fn on_the_floor(&mut self, i: usize) -> bool {
        let now = self.time;
        let Some(p) = self.pax_mut(i) else {
            return false;
        };
        if let Some(f) = &mut p.fall {
            f.now = now;
        }
        if p.fall.is_some_and(|f| f.over()) {
            p.fall = None;
        }
        p.fall.is_some()
    }
}
