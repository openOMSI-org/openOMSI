//! Lost property ("Lost property", #5337): now and then somebody getting up from a seat of the
//! player's bus leaves a thing on it. It lies there until the driver finds it, or until its
//! owner is waiting further on; what was found is handed in at the end of the duty.

use super::*;
use crate::human::carried::{Piece, mesh};

/// One in so many of those getting up from a seat leaves something.
const ONE_IN: u64 = 90;
/// No more than this lies about in the bus.
const MOST: usize = 4;
/// One in so many of the things is asked for at a stop.
const ASKED_ONE_IN: u64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostKind {
    Umbrella,
    Bag,
    Phone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LostThing {
    pub id: u64,
    pub kind: LostKind,
    /// Where it lies on the seat and how it is turned (the bus's own axes; radians).
    pub at: Vec3,
    pub turn: f32,
    /// Stops the bus still makes before its owner asks for it there (None: never).
    owner_in: Option<u8>,
    /// The driver has it.
    pub found: bool,
}

/// What there is to tell the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostNews {
    /// The owner asks for it, and it has not been found yet.
    Asked(LostKind),
    /// The owner got it back from the driver.
    Returned(LostKind),
}

#[derive(Clone, Debug, Default)]
pub struct LostProperty {
    /// The setting "Lost property".
    pub on: bool,
    pub things: Vec<LostThing>,
    /// Grows with every change of `things`: what is drawn is made anew then.
    pub changed: u64,
    news: Vec<LostNews>,
    next: u64,
    /// The bus stands at a stop with a door open.
    at_stop: bool,
}

impl LostProperty {
    fn leave(&mut self, kind: LostKind, at: Vec3, turn: f32, owner_in: Option<u8>) {
        self.next += 1;
        self.changed += 1;
        self.things.push(LostThing {
            id: self.next,
            kind,
            at,
            turn,
            owner_in,
            found: false,
        });
    }

    /// One frame: the bus stands at a stop with a door open or it does not. The owners of
    /// some of the things wait at the stops further on.
    fn frame(&mut self, at_stop: bool) {
        if !std::mem::replace(&mut self.at_stop, at_stop) && at_stop {
            let news = &mut self.news;
            // (one given back is no longer the driver's to hand in)
            self.things.retain_mut(|t| {
                let Some(n) = t.owner_in else { return true };
                t.owner_in = n.checked_sub(1);
                if n > 0 {
                    return true;
                }
                news.push(if t.found {
                    LostNews::Returned(t.kind)
                } else {
                    LostNews::Asked(t.kind)
                });
                !t.found
            });
        }
    }

    pub fn take_news(&mut self) -> Option<LostNews> {
        (!self.news.is_empty()).then(|| self.news.remove(0))
    }

    /// The thing a look from `eye` along `dir` (both in the bus's axes) falls on, within
    /// reach of an arm.
    pub fn seen(&self, eye: Vec3, dir: Vec3) -> Option<u64> {
        let dir = dir.normalize_or_zero();
        let hit = |t: &LostThing| {
            let to = t.at + Vec3::Z * 0.08 - eye;
            let along = to.dot(dir);
            let off = (to - dir * along).length();
            (!t.found && (0.0..2.2).contains(&along) && off < 0.22).then_some((off, t.id))
        };
        let best = self.things.iter().filter_map(hit);
        best.min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
    }

    pub fn pick_up(&mut self, id: u64) -> Option<LostKind> {
        let t = self.things.iter_mut().find(|t| t.id == id && !t.found)?;
        t.found = true;
        self.changed += 1;
        Some(t.kind)
    }

    /// The duty is over: what the driver found is handed in. How many things.
    pub fn hand_in(&mut self) -> usize {
        let before = self.things.len();
        self.things.retain(|t| !t.found);
        before - self.things.len()
    }

    /// Another bus: what lay in the one before is out of sight.
    pub fn new_bus(&mut self) {
        self.things.retain(|t| t.found);
        self.changed += 1;
    }

    /// Lost property was switched off: clear items and any waiting news.
    pub fn clear(&mut self) {
        if !self.things.is_empty() {
            self.things.clear();
            self.changed += 1;
        }
        self.news.clear();
    }
}

impl PeopleSim {
    /// Passenger `i` gets up from their seat in bus `bn`; the player's may keep something.
    pub(super) fn may_leave_something(&mut self, i: usize, bn: &BusNow) {
        if !self.lost.on || bn.id != BusId::Player || self.lost.things.len() >= MOST {
            return;
        }
        let seat = self.pax(i).and_then(|p| p.seat);
        // (the things are drawn in the front part of the bus)
        let seat = seat.and_then(|k| bn.cabin.seats.get(k));
        let Some(seat) = seat.filter(|s| s.seated && s.part == 0) else {
            return;
        };
        let (floor, height) = (seat.floor, seat.height);
        let (hip, rot) = (seat.pos, seat.rot);
        if self.rand() % ONE_IN != 0 {
            return;
        }
        let kind = match (self.rand() % 3, self.people[i].carry) {
            (_, Carry::ShoppingBag | Carry::Handbag) | (0, _) => LostKind::Bag,
            (1, _) => LostKind::Umbrella,
            _ => LostKind::Phone,
        };
        let top = if height > 0.0 {
            floor.z + height
        } else {
            hip.z
        };
        let owner = (self.rand() % ASKED_ONE_IN == 0).then_some(1);
        let at = Vec3::new(hip.x, hip.y, top);
        self.lost.leave(kind, at, rot.to_radians(), owner);
        log::info!("lost property: a {kind:?} was left on a seat");
    }

    /// Once a frame, with the player's bus (none: no bus) and the stops in its reach.
    pub(super) fn lost_property_frame(&mut self, bn: Option<&BusNow>, near: &[i64]) {
        if self.lost.things.is_empty() {
            return;
        }
        let open = |b: &BusNow| b.exit_open.iter().any(|o| *o) && b.speed.abs() < 0.5;
        self.lost.frame(bn.is_some_and(open) && !near.is_empty());
    }
}

/// The thing's shape as it lies, its middle on the seat: positions, normals and triangles in
/// the bus's axes, and its colour.
#[derive(Clone, Debug)]
pub struct Shape {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub color: [f32; 4],
}

pub fn shape(t: &LostThing) -> Shape {
    let turn = glam::Quat::from_rotation_z(-t.turn);
    let (mut positions, mut normals, indices, color) = match t.kind {
        LostKind::Bag => {
            let m = mesh::build(Piece::Handbag);
            let low = m.positions.iter().fold(f32::MAX, |a, p| a.min(p.z));
            let up = m.positions.iter().map(|p| *p - Vec3::Z * low).collect();
            (up, m.normals, m.indices, [0.30, 0.17, 0.09, 1.0])
        }
        // (rolled up, across the seat)
        LostKind::Umbrella => {
            let (p, n, i) = block(Vec3::new(0.28, 0.025, 0.025));
            (p, n, i, [0.05, 0.07, 0.16, 1.0])
        }
        LostKind::Phone => {
            let (p, n, i) = block(Vec3::new(0.037, 0.075, 0.005));
            (p, n, i, [0.03, 0.03, 0.035, 1.0])
        }
    };
    positions.iter_mut().for_each(|p| *p = turn * *p + t.at);
    normals.iter_mut().for_each(|n| *n = turn * *n);
    Shape {
        positions: positions.iter().map(|p| p.to_array()).collect(),
        normals: normals.iter().map(|n| n.to_array()).collect(),
        indices,
        color,
    }
}

/// A block of half sizes `half` standing on the ground.
fn block(half: Vec3) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>) {
    let (mut p, mut n, mut i) = (Vec::new(), Vec::new(), Vec::new());
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let mut out = Vec3::ZERO;
            out[axis] = sign;
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let first = p.len() as u32;
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut q = out * half;
                q[u] = a * half[u];
                q[v] = b * half[v];
                p.push(q + Vec3::Z * half.z);
                n.push(out);
            }
            i.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
        }
    }
    (p, n, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(owner: Option<u8>) -> LostProperty {
        let mut l = LostProperty::default();
        l.leave(LostKind::Umbrella, Vec3::new(0.8, 2.0, 1.2), 0.0, owner);
        l
    }

    #[test]
    fn a_thing_is_found_by_looking_at_it_from_near() {
        let mut l = with(None);
        let eye = Vec3::new(0.0, 2.0, 2.0);
        assert_eq!(l.seen(eye, Vec3::new(0.8, 0.0, -0.75)), Some(1));
        assert_eq!(l.seen(eye, Vec3::Y), None);
        let far = eye - Vec3::Y * 5.0;
        assert_eq!(l.seen(far, Vec3::new(0.8, 5.0, -0.75)), None);
        assert_eq!(l.pick_up(1), Some(LostKind::Umbrella));
        assert_eq!(l.pick_up(1), None);
        assert_eq!(l.seen(eye, Vec3::new(0.8, 0.0, -0.75)), None);
        assert_eq!((l.hand_in(), l.hand_in()), (1, 0));
    }

    #[test]
    fn the_owner_asks_at_the_stop_after_the_next() {
        for found in [false, true] {
            let mut l = with(Some(1));
            if found {
                l.pick_up(1);
            }
            l.frame(true);
            l.frame(true);
            assert_eq!(l.take_news(), None);
            l.frame(false);
            l.frame(true);
            let k = LostKind::Umbrella;
            let news = if found {
                LostNews::Returned(k)
            } else {
                LostNews::Asked(k)
            };
            assert_eq!(l.take_news(), Some(news));
            assert_eq!(l.things.is_empty(), found);
            assert_eq!(l.hand_in(), 0);
        }
    }

    #[test]
    fn clear_removes_things_and_news_and_marks_changed() {
        let mut l = with(Some(1));
        l.frame(true);
        l.frame(false);
        l.frame(true);
        let changed = l.changed;
        l.clear();
        assert!(l.things.is_empty());
        assert_eq!(l.take_news(), None);
        assert_eq!(l.changed, changed + 1);
        l.clear();
        assert_eq!(l.changed, changed + 1);
    }

    #[test]
    fn every_thing_has_a_shape_on_its_seat() {
        for kind in [LostKind::Umbrella, LostKind::Bag, LostKind::Phone] {
            let mut l = LostProperty::default();
            l.leave(kind, Vec3::new(1.0, 3.0, 1.5), 1.0, None);
            let s = shape(&l.things[0]);
            assert_eq!(s.positions.len(), s.normals.len());
            assert!(s.positions.iter().all(|p| p[2] > 1.49), "{kind:?}");
        }
    }
}
