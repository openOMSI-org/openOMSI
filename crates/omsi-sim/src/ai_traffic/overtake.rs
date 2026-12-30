//! Overtaking a bus on the move (#1575, the `ai_overtake_buses` setting, off by default): a
//! car held up by a slow bus on a road with one lane each way goes past it on the oncoming
//! half. One of openOMSI's cyclists is gone past in the same way, whatever the setting says.
//! Going round something that stands is `planning::plan_pass`'s.
//!
//! The place where the car is back in is reckoned before it starts, with the bus as fast as
//! it may get: the oncoming traffic stops short of it (see `Passing`). An AI bus being
//! overtaken does not speed up meanwhile. The player's may, so the pass is watched all the
//! way (`still_past`): the car goes back in only once it is really past, and where that
//! takes it further than the road and the oncoming traffic allow, it drops back behind the
//! bus.

use super::planning::{ONCOMING_SEEN, PASS_SPEED, divided_carriageway, oncoming_speed, pass_time};
use super::*;

/// The slowest and fastest bus that is overtaken (m/s). One slower is about to stand.
const BUS_SPEED: (f32, f32) = (1.5, 11.5);
/// How much faster the car wants to go than the bus (m/s).
const WORTH_IT: f32 = 4.0;
/// The gap to the bus from which a car pulls out (m).
const GAP: (f32, f32) = (2.5, 30.0);
/// The longest a car is out on the oncoming half (s).
const LONGEST: f32 = 16.0;
/// Room left between the two when the car goes back in (m).
const PAST: f32 = 4.0;
/// The road turns by no more than this over the whole stretch (degrees): one sees along it.
const SIGHT_TURN: f32 = 20.0;
/// How long a car that found no chance waits before it looks again (s).
const RETRY: f32 = 1.0;
/// How much slower than the bus a car drops back behind it (m/s).
const FALL: f32 = 3.0;

/// The ids in `TrafficSim::others` from which on they are not players but parts of one
/// (`traffic_link` in the game gives them): the other players' rear sections, sixteen ids to
/// a player, then the vehicles placed by hand, and this player's own rear sections.
const REAR: u32 = 0xFFF0_0000;
const PLACED: u32 = 0xFFF8_0000;
const OWN: u32 = 0xFFFF_0000;

/// Whose vehicle the box `id` of `others` is a part of: an articulated bus or one with a
/// trailer is one bus to overtake, whichever section the car follows.
pub fn part_of(id: u32, others: &[(u32, PlayerBox)]) -> Whom {
    if id >= OWN {
        return Whom::Player;
    }
    if id < REAR {
        return Whom::Other(id);
    }
    let first = id & !15;
    let front = |o: &&(u32, PlayerBox)| o.0 < REAR && REAR + (o.0 & 0x7FFF) * 16 == first;
    let towing = others.iter().filter(|_| id < PLACED).find(front);
    Whom::Other(towing.map_or(first, |o| o.0))
}

/// Whom a car overtakes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Whom {
    /// A timetable bus, by its car's id.
    Ai(u64),
    /// This game's player.
    Player,
    /// Another player, by the session id.
    Other(u32),
}

/// One car's way past a moving bus.
#[derive(Debug, Clone, Copy)]
pub struct Overtake {
    pub whom: Whom,
    /// The speed the bus was reckoned with (m/s): an AI bus keeps to it.
    pub held: f32,
    /// The odometer reading by which it was to be past: beyond that the road and the
    /// oncoming traffic were not looked at when it started.
    pub planned: f32,
    /// Given up: the car drops back behind the bus, then goes back in.
    pub dropping: bool,
}

/// The setting, and who is overtaking (by the car's id).
#[derive(Debug, Clone, Default)]
pub struct Overtaking {
    pub on: bool,
    pub now: HashMap<u64, Overtake>,
    /// When a car looks for its chance again (`TrafficSim::time`).
    retry: HashMap<u64, f32>,
}

/// A vehicle as an overtaking car sees it: its origin, how far it reaches ahead of it and
/// behind it, its speed.
type Seen = (DVec3, f32, f32, f32);

/// How long it takes to get `gain` metres further than a bus at `v_bus`, and how far the car
/// drives meanwhile. It speeds up from `v` by `accel` to `v_max` once it has moved over
/// (`out` seconds). None: not within `LONGEST`.
pub fn time_past(
    gain: f32,
    v: f32,
    v_bus: f32,
    accel: f32,
    v_max: f32,
    out: f32,
) -> Option<(f32, f32)> {
    const STEP: f32 = 0.1;
    let (mut t, mut x, mut v) = (0.0f32, 0.0f32, v);
    while t < LONGEST {
        if x - v_bus * t >= gain {
            return Some((t, x));
        }
        if t >= out {
            v = (v + accel * STEP).min(v_max.max(v));
        }
        x += v * STEP;
        t += STEP;
    }
    None
}

/// The speed (m/s) a car at `st` gets up to at most going round something on `lane`, in the
/// weather there is: counted on a clear day's, a pass in fog took longer than it was given.
pub(super) fn pass_speed(st: &AiState, lane: &crate::traffic::Lane) -> f32 {
    let dry = (lane.speed_limit_kmh * st.desire).min(st.max_speed_kmh) / 3.6;
    st.weather_speed(dry.clamp(4.0, PASS_SPEED))
}

impl TrafficSim {
    fn overtaken(&self, whom: Whom, ts: &TickScene) -> Option<Seen> {
        // (all its sections: how far the last of them reaches behind the first)
        let boxed = |b: &PlayerBox| {
            let h = b.1.to_radians();
            let fwd = DVec2::new(h.sin(), h.cos());
            let parts = ts.others.iter();
            let rear = parts
                .filter(|o| part_of(o.0, &ts.others) == whom)
                .map(|(_, o)| (b.0 - o.0).truncate().dot(fwd) as f32 + o.2)
                .fold(b.2, f32::max);
            (b.0, b.2, rear, b.4)
        };
        match whom {
            Whom::Ai(id) => {
                let c = self.cars.get(*self.index_of.get(&id)?)?;
                let st = &c.state;
                (c.id == id).then_some((c.vehicle.position, st.front, st.rear, st.speed))
            }
            Whom::Player => ts.player.as_ref().map(boxed),
            Whom::Other(id) => ts.others.iter().find(|o| o.0 == id).map(|o| boxed(&o.1)),
        }
    }

    /// The speed a car keeps to because of an overtaking: the bus being overtaken does not
    /// speed up, and a car that gave up falls behind it.
    pub(super) fn overtaking_cap(&self, i: usize, ts: &TickScene) -> Option<f32> {
        let id = self.cars[i].id;
        if let Some(o) = self.overtaking.now.get(&id).filter(|o| o.dropping) {
            return Some((self.overtaken(o.whom, ts)?.3 - FALL).max(0.0));
        }
        self.overtaking
            .now
            .iter()
            .filter(|(by, o)| {
                o.whom == Whom::Ai(id)
                    && self
                        .index_of
                        .get(*by)
                        .and_then(|&k| self.cars.get(k))
                        .is_some_and(|c| c.passing.is_some())
            })
            .map(|(_, o)| o.held)
            .reduce(f32::min)
    }

    /// Is a player's vehicle other than `whom` ahead within `reach` metres on this road, or
    /// somebody on foot on the oncoming half (`side` metres over)? The traffic's own lists
    /// (`oncoming_block`) know neither.
    fn somebody_ahead(
        &self,
        i: usize,
        whom: Whom,
        side: f32,
        (stretch, reach): (f32, f32),
        ts: &TickScene,
    ) -> bool {
        let car = &self.cars[i];
        let st = &car.state;
        let (at, h) = self.net.lanes[st.lane].at(st.s);
        let hr = (h as f64).to_radians();
        let fwd = DVec2::new(hr.sin(), hr.cos());
        let right = DVec2::new(hr.cos(), -hr.sin());
        let out = self.net.oncoming_sign() as f64;
        let place = |p: DVec3| {
            let d = (p - at).truncate();
            (d.dot(fwd) as f32, (d.dot(right) * out) as f32)
        };
        let mine = ts
            .player
            .iter()
            .filter(|_| whom != Whom::Player)
            .chain(
                ts.others
                    .iter()
                    .filter(|o| part_of(o.0, &ts.others) != whom)
                    .map(|o| &o.1),
            )
            .any(|b| {
                let (along, over) = place(b.0);
                (-b.2..reach + b.2).contains(&along) && over.abs() < side + 8.0
            });
        mine || self.people.iter().any(|(p, _, _)| {
            let (along, over) = place(*p);
            (0.0..stretch).contains(&along) && over > 0.5 && over < side + car.half_width + 0.5
        })
    }

    /// Whom car `i` follows and could overtake, and that vehicle.
    fn slow_bus_ahead(&self, i: usize, sc: &SideScene, ts: &TickScene) -> Option<(Whom, Seen)> {
        let whom = match sc.lead?.1? {
            usize::MAX => {
                let b = sc.player?;
                let whom = if ts.player.is_some_and(|p| p.0 == b.0) {
                    Whom::Player
                } else {
                    part_of(ts.others.iter().find(|o| o.1.0 == b.0)?.0, &ts.others)
                };
                // (indicating towards the traffic: it is about to move over itself)
                let out = if self.net.left_hand { 2 } else { 1 };
                let moves_over = match whom {
                    Whom::Other(id) => self.other_blinkers.get(&id) == Some(&out),
                    _ => self.player_signal_age < 1.0,
                };
                if moves_over {
                    return None;
                }
                whom
            }
            j => {
                let c = self.cars.get(j)?;
                let st = &c.state;
                let steady = (c.is_bus() || st.cyclist)
                    && !c.at_stop()
                    && !c.yielding
                    && !c.light_hold
                    && st.change.is_none()
                    && c.passing.is_none()
                    && (st.cyclist || st.lateral.abs() < 0.4)
                    && (st.blinker == 0 || (st.blinker == 1) == self.net.left_hand);
                if !steady {
                    return None;
                }
                Whom::Ai(c.id)
            }
        };
        // (one at a time)
        if self.overtaking.now.values().any(|o| o.whom == whom) {
            return None;
        }
        Some((whom, self.overtaken(whom, ts)?))
    }

    /// Pull out to overtake the bus ahead where the road, the oncoming traffic and the room
    /// ahead of the bus allow it all the way.
    pub(super) fn plan_overtake(&mut self, i: usize, sc: &SideScene, ts: &TickScene) {
        let behind_cyclist = sc
            .lead
            .and_then(|l| self.cars.get(l.1?))
            .is_some_and(|c| c.state.cyclist);
        if !self.overtaking.on && !behind_cyclist {
            return;
        }
        let car = &self.cars[i];
        let st = &car.state;
        if (car.is_bus() && (!behind_cyclist || car.at_stop()))
            || st.is_bicycle
            || car.is_rail()
            || car.passing.is_some()
            || car.yielding
            || car.light_hold
            || st.change.is_some()
            || st.lateral.abs() > 0.4
            || st.speed < BUS_SPEED.0
            || self.net.lanes[st.lane].kind != LaneKind::Street
        {
            return;
        }
        let id = car.id;
        if self
            .overtaking
            .retry
            .get(&id)
            .is_some_and(|&t| self.time < t)
        {
            return;
        }
        // (forget the cars that are gone first: one removed while it was out would keep the
        // others behind the bus it was overtaking for good)
        let (cars, time) = (&self.index_of, self.time);
        self.overtaking.now.retain(|c, _| cars.contains_key(c));
        let Some((whom, bus)) = self.slow_bus_ahead(i, sc, ts) else {
            return;
        };
        let planned = self.weigh_overtake(i, sc, whom, bus, ts);
        self.overtaking.retry.retain(|_, t| time < *t);
        let (pass, ramp, held) = match planned {
            Ok(p) => p,
            Err(why) => {
                self.overtaking.retry.insert(id, time + RETRY);
                if omsi_cfg::flags::OMSI_DEBUG_PASS.is_set() {
                    log::info!("t={time:.1}: car {id} does not overtake: {why}");
                }
                return;
            }
        };
        let out = self.net.oncoming_sign();
        let car = &mut self.cars[i];
        let st = &mut car.state;
        st.lateral_target = pass.side * out;
        st.lateral_ramp = (st.lateral, pass.side * out, st.odometer, ramp);
        if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
            log::info!(
                "t={time:.1}: car {id} overtakes {whom:?} at {:.0} km/h, back in after {:.0} m",
                bus.3 * 3.6,
                pass.until - st.odometer
            );
        }
        car.passing = Some(pass);
        let overtake = Overtake {
            whom,
            held,
            planned: pass.until,
            dropping: false,
        };
        self.overtaking.now.insert(id, overtake);
    }

    /// The pass, the length of its S-curve out and the bus's speed it was reckoned with, or
    /// why it cannot be.
    fn weigh_overtake(
        &self,
        i: usize,
        sc: &SideScene,
        whom: Whom,
        (_, bus_front, bus_rear, v_bus): Seen,
        ts: &TickScene,
    ) -> Result<(Passing, f32, f32), String> {
        let no = |why: &str| Err(why.to_string());
        let car = &self.cars[i];
        let st = &car.state;
        let lane = &self.net.lanes[st.lane];
        let gap = sc.lead.map_or(0.0, |l| l.0.gap)
            + if matches!(whom, Whom::Ai(_)) {
                0.0
            } else {
                PLAYER_BOX_MARGIN
            };
        if !(BUS_SPEED.0..BUS_SPEED.1).contains(&v_bus) || !(GAP.0..GAP.1).contains(&gap) {
            return no("the bus is too fast, too slow or too far off");
        }
        let v_max = st.lane_speed(lane);
        if v_max < v_bus + WORTH_IT {
            return no("it is not worth it");
        }
        let Some((opp, os, side)) = self.net.opposite(st.lane, st.s) else {
            return no("no oncoming lane");
        };
        // (an AI bus is held to `held`; the player's is only reckoned to get that fast)
        let held = match whom {
            Whom::Ai(_) => v_bus + 0.3,
            _ => v_bus * 1.15 + 0.5,
        };
        let lat_accel = st.lat_accel.min(BACK_IN_LAT_ACCEL);
        let ramp = back_in_ramp(side, st.speed, lat_accel);
        let gain = gap + bus_front + bus_rear + st.front + car.tail + PAST;
        let out_time = ramp / st.speed.max(1.0);
        let Some((t, until)) = time_past(gain, st.speed, held, st.accel * 0.85, v_max, out_time)
        else {
            return no("it takes too long");
        };
        let back = back_in_ramp(side, v_max, lat_accel);
        let pass = Passing {
            lane: opp,
            side,
            until: st.odometer + until,
            block: st.odometer + gap,
            back,
            aborted: false,
            hold: 0.0,
            creep: false,
            // (`overtake_step` watches this one)
            round_player: false,
            waits: false,
        };
        let clear_d = pass.clear_at(car.half_width) - st.odometer;
        let t_need = t + (clear_d - until).max(0.0) / v_max.max(1.0) + 2.0;
        let coming = oncoming_speed(&self.net, opp);
        if coming * (t_need + 1.0) + 20.0 > ONCOMING_SEEN {
            return no("it does not see far enough");
        }
        let stretch = until + back + st.front;
        if car.next_stop().is_some_and(|(ri, s)| {
            ri >= st.route_index && st.route_distance(&self.net, ri, s) < stretch + 15.0
        }) {
            return no("its own stop is near");
        }
        self.open_stretch(i, stretch + 15.0)?;
        // room to get back in ahead of the bus, and to slow down there
        let way = self.way_lanes(st, stretch + 60.0);
        let at = gap + st.front + bus_front + bus_rear;
        let room =
            st.front + car.tail + PAST + v_max * 2.0 + v_max * v_max / (2.0 * st.decel.max(1.0));
        if let Some(k) = way.iter().rposition(|w| w.1 <= at) {
            let rest: Vec<usize> = way.iter().skip(k + 1).map(|w| w.0).collect();
            let ahead = self.obstacle_from(
                i,
                way[k].0,
                at - way[k].1,
                Some(rest.as_slice()),
                room,
                &ts.by_lane,
            );
            if ahead.is_some() {
                return no("no room ahead of the bus");
            }
        }
        // whoever comes the other way, players and people on foot too
        let from = os - st.front - clear_d - 2.0;
        let to = os + car.tail + 8.0;
        if let Some((who, s)) = self.oncoming_block(i, opp, from, to, t_need, true, &ts.by_lane) {
            return Err(format!("car {who} is there in {s:.1} s of {t_need:.1} s"));
        }
        let reach = stretch + 25.0 * t_need;
        if self.somebody_ahead(i, whom, side, (stretch, reach), ts) {
            return no("a player or somebody on foot is in the way");
        }
        Ok((pass, ramp, held))
    }

    /// Is the road open and seen along for `len` metres: one lane each way side by side, no
    /// junction, light or solid centre line, nearly straight, nothing parked in either lane
    /// and nothing of the scenery on the oncoming one?
    fn open_stretch(&self, i: usize, len: f32) -> Result<(), String> {
        let car = &self.cars[i];
        let st = &car.state;
        let way = self.way_lanes(st, len);
        let heading = self.net.lanes[st.lane].at(st.s).1;
        let height = 2.0;
        let mut d = 0.0f32;
        while d <= len {
            let no = |why: &str| Err(format!("{why} {d:.0} m on"));
            let Some(&(l, dl)) = way.iter().rev().find(|w| w.1 <= d) else {
                return no("no road");
            };
            let lane = &self.net.lanes[l];
            let s = d - dl;
            if s > lane.length() + 0.5 {
                return no("the road ends");
            }
            if !self.net.crossings[l].is_empty() || lane.traffic_light.is_some() {
                return no("a junction");
            }
            if lane.left.is_some() || lane.right.is_some() || lane.no_overtaking {
                return no("no overtaking");
            }
            let (_, h) = lane.at(s);
            let turn = (h - heading + 540.0).rem_euclid(360.0) - 180.0;
            if turn.abs() > SIGHT_TURN {
                return no("a bend");
            }
            let Some((opp, os, side)) = self.net.opposite(l, s) else {
                return no("no oncoming lane");
            };
            if side < 2.3 || divided_carriageway(&self.net, l, opp, side) {
                return no("no oncoming lane beside");
            }
            let parked = |lane: usize, s: f32| {
                self.parked
                    .get(&lane)
                    .into_iter()
                    .flatten()
                    .any(|&(ps, lat)| lat.abs() < 1.6 && (ps - s).abs() < 5.0)
            };
            if parked(l, s) || parked(opp, os) {
                return no("a parked car");
            }
            if self.divided_by_scenery((l, s), (opp, os)) {
                return no("something between the lanes");
            }
            let (p, oh) = self.net.lanes[opp].at(os);
            let mut b = Obb::vehicle(p.truncate(), oh as f64, 2.0, 2.0, car.half_width as f64);
            b.z0 = p.z + 0.15;
            b.z1 = p.z + height;
            if self.scenery_blocks(&b) {
                return no("the scenery");
            }
            d += 4.0;
        }
        Ok(())
    }

    /// Where car `i` is past the bus it is out beside (its odometer reading), with the bus as
    /// fast as it is now, or None where it had better drop back: it has `gain` metres to make
    /// good and its front is `behind` the bus's tail. A bus that sped up takes it further than
    /// it looked when it started, so the road and the oncoming traffic are looked at again,
    /// for as long as it is out.
    fn still_past(
        &self,
        i: usize,
        p: &Passing,
        o: &Overtake,
        (gain, behind, v_bus): (f32, f32, f32),
        ts: &TickScene,
    ) -> Option<f32> {
        let car = &self.cars[i];
        let st = &car.state;
        let lane = &self.net.lanes[st.lane];
        let v_max = st.lane_speed(lane);
        let (t, x) = time_past(gain, st.speed, v_bus, st.accel * 0.85, v_max, 0.0)?;
        let until = st.odometer + x;
        if until <= o.planned {
            return Some(o.planned);
        }
        // (beside the bus, on past it may be the shorter way)
        let slower = (st.speed - v_bus + FALL).max(0.0) / st.decel.max(1.0);
        if behind <= 0.0 && t <= slower + (0.5 - behind) / FALL {
            return Some(until);
        }
        let on = Passing { until, ..*p };
        let open = self.open_stretch(i, x + p.back + st.front).is_ok();
        (open && !self.somebody_comes(i, &on, o.whom, ts)).then_some(until)
    }

    /// The step of a car overtaking a moving bus: on, back in once it is past, or behind the
    /// bus again where it does not get past or somebody comes (`still_past`). False:
    /// car `i` overtakes nobody.
    pub(super) fn overtake_step(&mut self, i: usize, ts: &TickScene) -> bool {
        let id = self.cars[i].id;
        let Some(mut o) = self.overtaking.now.get(&id).copied() else {
            return false;
        };
        let Some(p) = self.cars[i].passing else {
            self.overtaking.now.remove(&id);
            return false;
        };
        let car = &self.cars[i];
        let st = &car.state;
        let odo = st.odometer;
        // (how far the car's tail is past the bus's front, and its front short of its tail;
        // a bus that is gone is past)
        let h = (self.net.lanes[st.lane].at(st.s).1 as f64).to_radians();
        let fwd = DVec2::new(h.sin(), h.cos());
        let (past, behind, v_bus) = match self.overtaken(o.whom, ts) {
            Some((at, front, rear, v)) => {
                let rel = (at - car.vehicle.position).truncate().dot(fwd) as f32;
                (-rel - front - car.tail, rel - rear - st.front, v)
            }
            None => (f32::MAX, f32::MIN, 0.0),
        };
        let v = st.speed;
        // on its way back in already: that goes on (`finish_pass`)
        let returning = p.until <= odo && st.lateral_ramp.1.abs() < 1e-3;
        // (a bus that speeds up goes on doing so while the car moves over in front of it, by
        // some 2 m/s²: the room is still there once the car is back in)
        let room = if v_bus > o.held {
            let t = p.back / v.max(1.0);
            PAST + ((v_bus - v) * t + t * t).max(0.0)
        } else {
            PAST
        };
        if !returning {
            if past >= room || (o.dropping && behind > 0.5) {
                let mut p = p;
                p.until = odo;
                if o.dropping {
                    p.back = back_in_ramp(p.side, st.speed, BACK_IN_LAT_ACCEL);
                }
                self.cars[i].passing = Some(p);
            } else {
                if o.dropping {
                    // (a bus that stops beside it is passed after all: there is no falling
                    // behind one that stands)
                    o.dropping = v_bus > 3.0 || behind > 0.0;
                } else {
                    let coming = behind > 0.0 && self.somebody_comes(i, &p, o.whom, ts);
                    match self.still_past(i, &p, &o, (room - past, behind, v_bus), ts) {
                        Some(until) if !coming => {
                            // (the oncoming traffic goes by this)
                            self.cars[i].passing = Some(Passing { until, ..p });
                        }
                        _ => o.dropping = true,
                    }
                }
                self.overtaking.now.insert(id, o);
                return true;
            }
        }
        self.finish_pass(i);
        if returning && v < 0.1 {
            // standing behind the bus, half out: free to look again (`plan_pass`)
            self.cars[i].passing = None;
        }
        if self.cars[i].passing.is_none() {
            self.overtaking.now.remove(&id);
            if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
                let end = if past > 0.0 { "past" } else { "behind" };
                log::info!("t={:.1}: car {id} is back in, {end} the bus", self.time);
            }
        }
        true
    }

    /// Does anybody on the oncoming half get to where the car's front will be before it is
    /// back in?
    fn somebody_comes(&self, i: usize, p: &Passing, whom: Whom, ts: &TickScene) -> bool {
        let car = &self.cars[i];
        let st = &car.state;
        let r = p.clear_at(car.half_width) - st.odometer;
        let Some((opp, os, _)) = self.net.opposite(st.lane, st.s) else {
            return true;
        };
        let lane = &self.net.lanes[st.lane];
        let v_max = st.lane_speed(lane);
        let t = pass_time(r.max(0.0), 0.0, st, v_max) + 1.0;
        let from = os - st.front - r - 1.0;
        self.oncoming_block(i, opp, from, os + car.tail, t, false, &ts.by_lane)
            .is_some()
            || self.somebody_ahead(i, whom, p.side, (r, r + 20.0 * t), ts)
    }
}
