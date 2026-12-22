//! Cars waiting at a junction that make room for a honking bus (#3441): turning into a narrow
//! side street, the bus has to swing over into the lane of the cars waiting at its end, at a
//! red light or giving way, with a metre or so to spare. A honk from the bus (the player's or
//! a LAN player's, `horn_events`) asks the first cars of that queue to make room.
//!
//! A car answers a second or two after the honk, if it can do so safely: one of the first
//! `QUEUE` cars standing near the end of the innermost lane of a street, held there by a red
//! light or giving way (`waits_at_junction`), in front of the bus within `REACH`. It moves over towards the kerb within its lane - at most `SHIFT` m - while
//! it rolls forward `CREEP_MIN`..`CREEP_MAX` m: a car cannot move sideways standing. With no
//! room to roll into (the car ahead, somebody on foot, scenery, anything the whole move
//! would touch), or no room across its lane, it stays where it is. It then waits there, past
//! its stop line if need be, until its way opens; it drives on at its new place and goes
//! back to the middle of its lane `BACK_AFTER` m later.

use super::*;
use crate::horn_events::HornPress;
use crate::traffic::TrafficLightController;

/// A honk is for the cars up to this far in front of the bus's front (m) ...
const REACH: f64 = 25.0;
/// ... and this far to either side of its middle (m).
const SIDE_REACH: f64 = 12.0;
/// Only the first cars of a queue answer: this many, standing within this distance of
/// the end of their lane (m), for at least this long (s).
const QUEUE: usize = 3;
const LANE_END: f32 = 30.0;
const STOOD: f32 = 0.5;
/// The answer comes this long after the honk (s).
const REPLY: (f32, f32) = (1.0, 2.5);
/// How far it moves across its lane at most (m), and less than this is not worth a move.
const SHIFT: f32 = 1.5;
const SHIFT_MIN: f32 = 0.3;
/// How far it rolls forward meanwhile (m): no less, or it stays.
const CREEP_MIN: f32 = 1.0;
const CREEP_MAX: f32 = 2.0;
/// Where the lane has no other lane on its kerb side, the car may use this much of the
/// kerb's side beyond its lane (m) - whatever stands there vetoes the move.
const KERB_SPARE: f32 = 0.4;
/// The light it waits at lies within this far of its front (m).
const LIGHT_REACH: f32 = 30.0;
/// It stops this far short of where another path of the junction meets its way (m).
const CROSS_CLEAR: f32 = 0.5;
/// Back to the middle of its lane this far after it drives on (m).
const BACK_AFTER: f32 = 15.0;
/// The move is checked at this many steps along it (even: the last is checked for scenery).
const CHECKS: usize = 6;
/// It gives up waiting at its new place after this long (s).
const HOLD_MAX: f32 = 90.0;

/// A car making room for a honking bus (see the module).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HornRoom {
    /// The bus that honked (`HornPress::key`).
    pub from: u64,
    /// Seconds until it answers; then the move, once begun.
    pub reply: f32,
    pub moved: Option<Moved>,
}

/// The move a car makes for a honk: to where across the lane, along which S-curve, where it
/// stops (odometer), how long it has waited there, and once its way opens, where it drove
/// on (odometer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub target: f32,
    pub ramp: (f32, f32, f32, f32),
    pub hold: f32,
    pub waited: f32,
    pub drove_on: Option<f32>,
    /// The light that held it when it made room (controller, light): it waits for that one
    /// to show go, though its front may be past the line, where the light holds it no more.
    pub light: Option<(usize, usize)>,
}

impl TrafficSim {
    /// Car `i` making room for a honk, this step's part of it (see the module). None when it
    /// makes none (the lateral place is the lane's); else where it stops (from its origin),
    /// None once it drives on.
    pub(super) fn horn_room_way(
        &mut self,
        i: usize,
        ts: &TickScene,
        sc: &super::lateral::SideScene,
    ) -> Option<Option<f32>> {
        let Some(mut w) = self.cars[i].horn_room else {
            let from = self
                .honks_now
                .iter()
                .find(|p| self.honk_for(i, p))
                .map(|p| p.key)?;
            if !self.may_make_room(i, ts) {
                return None;
            }
            let r = roll(self.cars[i].id ^ 0x40_4E, self.time);
            self.cars[i].horn_room = Some(HornRoom {
                from,
                reply: REPLY.0 + (REPLY.1 - REPLY.0) * r,
                moved: None,
            });
            return None;
        };
        // (anything else that moves it sideways comes first: it gives up)
        let car = &self.cars[i];
        if self.emergency.requests.contains_key(&car.id)
            || super::emergency::active(car)
            || car.state.change.is_some()
            || car.passing.is_some()
            || car.park.is_some()
            || car.double_park.is_some()
            || car.recovery.active
        {
            self.cars[i].horn_room = None;
            return None;
        }
        let Some(mut m) = w.moved else {
            w.reply -= ts.dt;
            // (it drove off meanwhile: nothing to make room for)
            if self.cars[i].state.speed > 0.5 {
                self.cars[i].horn_room = None;
                return None;
            }
            if w.reply > 0.0 {
                self.cars[i].horn_room = Some(w);
                return None;
            }
            // (its way opened meanwhile, though it has not set off yet: nor then)
            let plan = self
                .waits_at_junction(i, ts)
                .then(|| self.plan_room(i, ts, sc, w.from))
                .flatten();
            let Some(m) = plan else {
                self.cars[i].horn_room = None;
                return None;
            };
            w.moved = Some(m);
            self.cars[i].horn_room = Some(w);
            return self.horn_room_way(i, ts, sc);
        };
        // (it gives up waiting after `HOLD_MAX`, but never on the red of the light that held
        // it: past its line, that light holds it no more but through this)
        let red = self.held_by_red(m.light);
        let car = &mut self.cars[i];
        let st = &mut car.state;
        if let Some(at) = m.drove_on {
            if st.odometer - at > BACK_AFTER {
                car.horn_room = None;
                return None;
            }
        } else {
            m.waited += ts.dt;
            if m.waited > HOLD_MAX && !red {
                m.drove_on = Some(st.odometer);
            }
        }
        st.lateral_target = m.target;
        st.lateral_ramp = m.ramp;
        let stop = m
            .drove_on
            .is_none()
            .then(|| st.front + (m.hold - st.odometer).max(0.0) + crate::traffic::STOP_LINE_GAP);
        w.moved = Some(m);
        car.horn_room = Some(w);
        Some(stop)
    }

    /// Where car `i` waits once it has made room (`stop`, from `horn_room_way`), instead of
    /// at its light or give-way line (`light`, `yield_at`), which it may have rolled past:
    /// (light, yield_at, its own stop). With neither left, and the light that held it when it
    /// made room showing go, its way is open: it drives on.
    pub(super) fn horn_room_hold(
        &mut self,
        i: usize,
        way: &[(usize, f32)],
        light: Option<f32>,
        yield_at: Option<f32>,
        stop: Option<f32>,
    ) -> (Option<f32>, Option<f32>, Option<f32>) {
        let Some(stop) = stop else {
            return (light, yield_at, None);
        };
        // (the light ahead that holds it now: the first on its way within reach)
        if light.is_some() {
            let front = self.cars[i].state.front;
            let held = (1..way.len())
                .take_while(|&k| way[k].1 < front + LIGHT_REACH)
                .find_map(|k| self.light_at_entry(way, k));
            if let Some(m) = self.cars[i]
                .horn_room
                .as_mut()
                .and_then(|w| w.moved.as_mut())
            {
                if m.light.is_none() {
                    m.light = held;
                }
            }
        }
        let red = self.held_by_red(
            self.cars[i]
                .horn_room
                .and_then(|w| w.moved)
                .and_then(|m| m.light),
        );
        if light.is_some() || yield_at.is_some() || red {
            return (None, None, Some(stop));
        }
        let car = &mut self.cars[i];
        let odo = car.state.odometer;
        if let Some(m) = car.horn_room.as_mut().and_then(|w| w.moved.as_mut()) {
            m.drove_on.get_or_insert(odo);
        }
        (light, yield_at, None)
    }

    /// Whether `light` (controller, light), the one that held a car when it made room, shows
    /// anything but go.
    fn held_by_red(&self, light: Option<(usize, usize)>) -> bool {
        light.is_some_and(|(c, li)| {
            self.lights
                .get(c)
                .is_some_and(|ctl| !TrafficLightController::allows_go(ctl.state(li)))
        })
    }

    /// The room car `i` may roll forward into without reaching a place where another path
    /// of the junction meets its way: `CROSS_CLEAR` short of the first meeting place (m).
    fn short_of_crossing(&self, i: usize) -> f32 {
        let st = &self.cars[i].state;
        self.way_lanes(st, st.front + CREEP_MAX + 30.0)
            .iter()
            .skip(1)
            .find_map(|&(l, d)| {
                self.net.crossings[l]
                    .iter()
                    .map(|c| d + c.at - c.before)
                    .reduce(f32::min)
            })
            .map_or(f32::INFINITY, |meet| meet - st.front - CROSS_CLEAR)
    }

    /// Whether honk `press` is for car `i`: in front of the bus, within `REACH` of its front
    /// and `SIDE_REACH` to either side.
    fn honk_for(&self, i: usize, press: &HornPress) -> bool {
        let car = &self.cars[i];
        let h = press.heading.to_radians();
        let fwd = DVec2::new(h.sin(), h.cos());
        let rel = (car.vehicle.position - press.centre()).truncate();
        let (half_len, _) = press.half();
        let along = rel.dot(fwd);
        along > half_len - 3.0 && along < half_len + REACH && rel.perp_dot(fwd).abs() < SIDE_REACH
    }

    /// Whether car `i` stands at a junction: a light holds it, or it gives way there, or one
    /// ahead of it in its lane does (the queue behind the first). A car standing at a mere
    /// joint of the road, behind a stopped bus say, has no junction to clear.
    fn waits_at_junction(&self, i: usize, ts: &TickScene) -> bool {
        let held = |j: usize| {
            let car = &self.cars[j];
            let near = |at: Option<f32>| at.is_some_and(|at| at - car.state.front < LIGHT_REACH);
            near(car.light_at) || car.yielding && near(car.wait_at)
        };
        let st = &self.cars[i].state;
        held(i)
            || ts
                .by_lane
                .get(&st.lane)
                .into_iter()
                .flatten()
                .any(|e| !e.3 && e.0 != i && e.1 > st.s && held(e.0))
    }

    /// Whether car `i` is one that makes room (see the module): an ordinary car, standing
    /// among the first of the queue that waits at the end of the innermost lane of a street.
    fn may_make_room(&self, i: usize, ts: &TickScene) -> bool {
        let car = &self.cars[i];
        let st = &car.state;
        let lane = &self.net.lanes[st.lane];
        let inner = if self.net.left_hand {
            lane.right.is_none()
        } else {
            lane.left.is_none()
        };
        let ahead = ts
            .by_lane
            .get(&st.lane)
            .into_iter()
            .flatten()
            .filter(|e| !e.3 && e.0 != i && e.1 > st.s)
            .count();
        !car.is_bus()
            && !car.is_rail()
            && car.bus.is_none()
            && car.park.is_none()
            && car.make_way.is_none()
            && car.double_park.is_none()
            && !car.recovery.active
            && car.passing.is_none()
            && !super::emergency::active(car)
            && st.change.is_none()
            && st.speed < 0.3
            && car.stopped >= STOOD
            && lane.kind == LaneKind::Street
            && !lane.invisible
            && !lane.ring
            && self.net.crossings[st.lane].is_empty()
            && inner
            && ahead < QUEUE
            && lane.length() - (st.s + st.front) < LANE_END
            && self.waits_at_junction(i, ts)
    }

    /// The move car `i` makes for the honk of `from`: over towards the kerb while it rolls
    /// forward; None where there is no room for it (see the module).
    fn plan_room(
        &self,
        i: usize,
        ts: &TickScene,
        sc: &super::lateral::SideScene,
        from: u64,
    ) -> Option<Moved> {
        let car = &self.cars[i];
        let st = &car.state;
        let lane = &self.net.lanes[st.lane];
        let (kerb, kerb_lane) = if self.net.left_hand {
            (-1.0, lane.left)
        } else {
            (1.0, lane.right)
        };
        let spare = if kerb_lane.is_none() { KERB_SPARE } else { 0.0 };
        let room = (lane.width.max(3.0) * 0.5 - car.half_width - 0.1).max(0.0) + spare;
        let target = kerb * room.min(SHIFT);
        if (target - st.lateral).abs() < SHIFT_MIN {
            return None;
        }
        // (never into the junction's crossing traffic: at a tight junction the paths cross
        // within a metre or two of the stop line)
        let creep = sc
            .lead
            .map_or(CREEP_MAX, |l| l.0.gap - 1.0)
            .min(CREEP_MAX)
            .min(self.short_of_crossing(i));
        if creep < CREEP_MIN {
            return None;
        }
        let odo = st.odometer;
        let ramp = (st.lateral, target, odo, creep);
        let mut hyp = st.clone();
        hyp.lateral_target = target;
        hyp.lateral_ramp = ramp;
        let skip: Vec<usize> = ts
            .by_lane
            .get(&st.lane)
            .into_iter()
            .flatten()
            .filter(|e| !e.3 && e.0 != i && e.1 > st.s + creep + st.front + 1.0)
            .map(|e| e.0)
            .collect();
        let parked = self.parked_along(i, creep + st.front + 2.0);
        let net = &self.net;
        // (looked at in `CHECKS` steps, not metre by metre: `ghost_blocked` looks at the
        // scenery every second step, which on a move this short missed its end)
        let len = creep + 0.5;
        if let Some(what) = self.ghost_blocked(
            i,
            &|d| hyp.way_point(net, d),
            (len, len / CHECKS as f32),
            &ts.feet,
            &skip,
            &parked,
        ) {
            if ts.debug {
                log::info!(
                    "t={:.1}: car {} makes no room for the horn of {from}: {what}",
                    self.time,
                    car.id
                );
            }
            return None;
        }
        if ts.debug {
            log::info!(
                "t={:.1}: car {} makes room for the horn of {from}: to {target:+.2} m over {creep:.1} m",
                self.time,
                car.id
            );
        }
        Some(Moved {
            target,
            ramp,
            hold: odo + creep,
            waited: 0.0,
            drove_on: None,
            light: None,
        })
    }
}

/// A number in [0, 1) from the car and the time, the same for the same car at the same time.
fn roll(id: u64, time: f32) -> f32 {
    let mut h = (id.rotate_left(23) ^ time.to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32
}
