//! Riders standing in the aisle step aside for somebody on the way to a door (#4987), where
//! the bus leaves them the room: not into a wall, a seat or another rider. Once the person
//! is past they step back to their place. Off by default (`PeopleSim::aisle_room`): as in
//! OMSI, they stand still and are walked through.

use super::*;

/// How far ahead of (and behind) the person walking to the door a rider makes way (m).
const AHEAD: f64 = 1.6;
const BEHIND: f64 = 0.4;
/// The room left between the walker's way and the rider's middle (m).
const CLEAR: f64 = 0.55;
/// The farthest a rider steps from their place (m), and the steps it is tried in.
const STEP_MAX: f64 = 0.6;
const PROBE: f64 = 0.1;
/// Kept from the bus's sides, a seat and another rider (m).
const FROM_WALL: f64 = 0.3;
const FROM_SEAT: f64 = 0.4;
const FROM_RIDER: f64 = 0.35;
/// The same deck: no farther up or down than this (m).
const DECK: f64 = 1.0;
/// Their pace (m/s), and how long they stay aside once nobody comes any more (s).
const PACE: f64 = 0.7;
const STAY: f32 = 0.8;

/// A standing rider who stepped aside: their place, how far from it they mean to stand (bus
/// frame), for how long yet, and how far they walked this step (see `pax_move`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aside {
    home: DVec3,
    off: DVec2,
    stay: f32,
    walked: f32,
}

impl Aside {
    /// Metres walked this step.
    pub fn walked(&self) -> f32 {
        self.walked
    }
}

/// Somebody walking to a door: the bus, where they are and which way they go (bus frame).
struct Leaver {
    bus: BusId,
    at: DVec3,
    dir: DVec2,
}

impl PeopleSim {
    /// The standing riders' step aside and back, once a step before the people move.
    pub(super) fn make_aisle_room(
        &mut self,
        dt: f32,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) {
        if self.mirror || !(self.aisle_room || self.asides > 0) {
            return;
        }
        let leavers = if self.aisle_room {
            self.leavers(buses, bus_ix)
        } else {
            Vec::new()
        };
        if leavers.is_empty() && self.asides == 0 {
            return;
        }
        self.asides = 0;
        for i in 0..self.people.len() {
            let Some(p) = self.pax(i) else { continue };
            let bus = (p.inside).and_then(|b| bus_ix.get(&b).map(|k| &buses[*k]));
            let place = bus.and_then(|bn| bn.cabin.seats.get(p.seat?));
            let stands = p.task == Task::SittingInBus && p.st == 0;
            let (Some(bn), Some(place)) = (bus, place.filter(|s| stands && !s.seated)) else {
                if p.aside.is_some() {
                    self.pax_mut(i).unwrap().aside = None;
                }
                continue;
            };
            let now = p.aside;
            let home = now.map_or(p.pos, |a| a.home);
            let comes = (leavers.iter())
                .filter(|l| l.bus == bn.id)
                .find_map(|l| way_out_of(home, l).map(|side| (l, side)));
            let off = comes.map(|(l, side)| {
                // (once aside for them, the same spot: no new choice at every step)
                now.map(|a| a.off)
                    .filter(|o| *o != DVec2::ZERO && clears(home, *o, l))
                    .unwrap_or_else(|| self.room_aside(i, bn, home, l, side))
            });
            let a = match (off, now) {
                (Some(off), _) if off != DVec2::ZERO => Aside {
                    home,
                    off,
                    stay: STAY,
                    walked: 0.0,
                },
                (_, Some(a)) => Aside {
                    stay: a.stay - dt,
                    ..a
                },
                _ => continue,
            };
            if now.is_none() && debug_pax() {
                log::info!("t={:.1} pax #{} makes way", self.time, self.people[i].id);
            }
            self.step_aside(i, a, place.rot, dt);
        }
    }

    /// Everybody walking to a door of a bus.
    fn leavers(&self, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>) -> Vec<Leaver> {
        let mut out = Vec::new();
        for person in &self.people {
            let State::Pax(p) = &person.state else {
                continue;
            };
            if p.task != Task::InBusToExit || p.st != 5 {
                continue;
            }
            let Some(bus) = p.inside.filter(|b| bus_ix.contains_key(b)) else {
                continue;
            };
            let to = (p.pt)
                .and_then(|pt| buses[bus_ix[&bus]].cabin.graph.points.get(pt))
                .map(|q| (q.as_dvec3() - p.pos).truncate())
                .filter(|d| d.length() > 0.2)
                .unwrap_or(DVec2::new(p.yaw.sin(), p.yaw.cos()));
            out.push(Leaver {
                bus,
                at: p.pos,
                dir: to.normalize_or_zero(),
            });
        }
        out
    }

    /// The step (bus frame) that takes rider `i` out of `l`'s way, on the side they stand on
    /// already or else the other; zero where neither has the room.
    fn room_aside(&self, i: usize, bn: &BusNow, home: DVec3, l: &Leaver, side: f64) -> DVec2 {
        let across = DVec2::new(l.dir.y, -l.dir.x);
        let off = (home - l.at).truncate().dot(across);
        for s in [side, -side] {
            let need = CLEAR - off * s;
            if need > STEP_MAX {
                continue;
            }
            let step = across * s;
            let mut d = PROBE.min(need);
            while self.free_at(i, bn, home, home.truncate() + step * d) {
                if d >= need {
                    return step * need;
                }
                d = (d + PROBE).min(need);
            }
        }
        DVec2::ZERO
    }

    /// Whether rider `i` can stand at `at` of the bus, on the deck of `home`.
    fn free_at(&self, i: usize, bn: &BusNow, home: DVec3, at: DVec2) -> bool {
        let same_deck = |z: f64| (z - home.z).abs() < DECK;
        if !in_section(bn, home, at) {
            return false;
        }
        let seat = (bn.cabin.seats.iter()).any(|s| {
            s.seated
                && same_deck(s.pos.z as f64)
                && (s.pos.as_dvec3().truncate() - at).length() < FROM_SEAT
        });
        !seat
            && !self.people.iter().enumerate().any(|(j, o)| match &o.state {
                State::Pax(o) => {
                    j != i
                        && o.inside == Some(bn.id)
                        && o.st == 0
                        && same_deck(o.pos.z)
                        && (o.pos.truncate() - at).length() < FROM_RIDER
                }
                _ => false,
            })
    }

    /// One step of rider `i` to where `a` has them, or back to their place, where they face
    /// the way it does (`rot`, degrees).
    fn step_aside(&mut self, i: usize, mut a: Aside, rot: f32, dt: f32) {
        let back = a.stay <= 0.0;
        let target = a.home.truncate() + if back { DVec2::ZERO } else { a.off };
        let p = self.pax_mut(i).unwrap();
        let to = target - p.pos.truncate();
        let step = PACE * dt as f64;
        if to.length() <= step {
            a.walked = to.length() as f32;
            p.pos = target.extend(a.home.z);
            (p.pax_state, p.speed) = (0.0, 0.0);
            if back {
                p.yaw = (rot as f64).to_radians();
                p.aside = None;
                return;
            }
        } else {
            a.walked = step as f32;
            p.pos += (to.normalize() * step).extend(0.0);
            (p.pax_state, p.speed) = (1.0, PACE as f32);
        }
        p.aside = Some(a);
        self.asides += 1;
    }
}

/// Whether `at` is clear of the walls, front and rear ends included, of the section of the bus
/// `home` is in: an articulated bus has a box for each. A place nearer to a wall than that
/// (a rider leaning on the rear window) may be left along the wall, not towards it.
pub(super) fn in_section(bn: &BusNow, home: DVec3, at: DVec2) -> bool {
    let rear = (bn.trailers.iter()).rfind(|t| behind(t, home.y as f32) >= 0.5);
    let (centre, half) = rear.map_or((bn.centre, bn.half), |t| {
        (t.centre + t.offset.truncate().as_dvec2(), t.half)
    });
    let room = (half - DVec2::splat(FROM_WALL)).max((home.truncate() - centre).abs());
    (at - centre).abs().cmple(room + DVec2::splat(1e-6)).all()
}

/// Whether somebody whose place is `home` is in the way of `l`, and the side of the way they
/// stand on (1: right, -1: left).
fn way_out_of(home: DVec3, l: &Leaver) -> Option<f64> {
    let d = home - l.at;
    let ahead = d.truncate().dot(l.dir);
    let off = d.truncate().dot(DVec2::new(l.dir.y, -l.dir.x));
    let near = d.z.abs() < DECK && (-BEHIND..AHEAD).contains(&ahead) && off.abs() < CLEAR;
    near.then_some(if off < 0.0 { -1.0 } else { 1.0 })
}

/// Whether the step `off` from `home` leaves `l`'s way free (to a hand's breadth).
fn clears(home: DVec3, off: DVec2, l: &Leaver) -> bool {
    let d = (home - l.at).truncate() + off;
    d.dot(DVec2::new(l.dir.y, -l.dir.x)).abs() > CLEAR - 0.1
}
