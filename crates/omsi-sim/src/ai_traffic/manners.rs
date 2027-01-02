//! Everyday habits of drivers that are no rule of the road and none of OMSI's either, but
//! that every driver shows:
//!
//! - slowing down to squeeze past something standing close beside its way (a bus at its
//!   stop, a car half in a parking space), or a vehicle coming the other way on a narrow
//!   road, instead of brushing past it at the limit;
//! - keeping further back behind a bus or a lorry, which hides the road ahead;
//! - flashing the hazards when it comes fast up to traffic standing on the road, to warn
//!   whoever follows it;
//! - letting in a car that indicates to move over into its lane because its own way
//!   requires it (its lane closes, its route moves over), when it can do so comfortably.

use super::TrafficSim;
use super::junctions::merging_lead;
use super::model::PlayerBox;
use super::overtake;
use super::tick::{ByLane, LeadOf};
use crate::traffic::LaneKind;
use crate::traffic::Lead;
use glam::DVec2;

/// Beside something standing closer than this to its body (m, gap between the two), a car
/// slows down; the closer, the slower.
pub const SQUEEZE_ROOM: f32 = 0.8;
/// The speed (m/s) it passes at with no room at all (15 km/h), and with `SQUEEZE_ROOM`
/// (50 km/h): in between it goes up in proportion.
pub const SQUEEZE_SLOW: f32 = 15.0 / 3.6;
pub const SQUEEZE_FAST: f32 = 50.0 / 3.6;
/// How far ahead (m) it looks for such a thing (to its near end; one coming the other way
/// is then judged from where the two will meet), and how hard (m/s²) it slows for it.
const SQUEEZE_LOOK: f32 = 40.0;
/// (m) Beyond the half of `SQUEEZE_LOOK` around the middle of the look: the car's own
/// length behind its middle and a long vehicle's half length.
const SQUEEZE_REACH: f32 = 15.0;
const SQUEEZE_DECEL: f32 = 1.2;
/// Behind a vehicle at least this long (m: a bus, a lorry), the time gap is kept this much
/// longer.
pub const HEAVY_LEN: f32 = 8.0;
pub const HEAVY_HEADWAY: f32 = 1.3;
/// Braking (harder than `JAM_BRAKING`, m/s²) at this speed or more (m/s, ~58 km/h) for
/// traffic standing or crawling ahead (`JAM_CRAWL`), a driver puts the hazards on; they stay
/// on while it still rolls, and `JAM_WARN_AFTER` s after it stops.
pub const JAM_WARN_SPEED: f32 = 16.0;
const JAM_BRAKING: f32 = -0.8;
const JAM_CRAWL: f32 = 3.0;
const JAM_WARN_AFTER: f32 = 3.0;

/// A car that has indicated this long (s) to move over for its way is let in, by the first
/// car coming up behind its place in the lane it moves into, within `LET_IN_LOOK` m.
pub const LET_IN_AFTER: f32 = 1.5;
pub const LET_IN_LOOK: f32 = 40.0;
/// The braking (m/s²) a driver accepts to let it in.
const LET_IN_DECEL: f32 = 2.5;
/// A driver this much keener on speed than the limit (`AiState::desire`) does not.
const LET_IN_HURRY: f32 = 1.15;

/// The length (m) and speed (m/s) of what a car follows (`TrafficSim::lead_body`).
pub(super) type Body = Option<(f32, f32)>;

impl TrafficSim {
    /// What car `i` keeps behind out of courtesy, if nearer than `lead`: an AI bus pulling
    /// out of its bay where the map's laws say so (`let_ai_bus_out`), a car waiting to move
    /// over into its lane (`let_merger_in`) - or, no courtesy, one joining its road ahead of
    /// it (`joining_lead`).
    pub(super) fn courtesy_lead(&mut self, i: usize, lead: LeadOf, by_lane: &ByLane) -> LeadOf {
        let found = lead.map(|l| l.1);
        let lead = self.joining_lead(i, lead, by_lane);
        let id = (lead.and_then(|l| l.1).and_then(|j| self.cars.get(j))).map(|c| c.id);
        let joins = lead.map(|l| l.1) != found;
        let car = &mut self.cars[i];
        car.joined = id.filter(|_| joins || car.joined == id);
        let lead = self.let_ai_bus_out(i, lead, by_lane);
        self.let_merger_in(i, lead, by_lane)
    }

    /// A car on a lane beside car `i`'s that has indicated for `LET_IN_AFTER` s to move over
    /// into it for its way, ahead of car `i`: car `i` keeps behind it as behind a car in its
    /// own lane, so that the gap opens up in front of it as the traffic ahead drives on (the
    /// nearer of the two is kept behind, so a car alongside it lets it in after itself).
    /// Only when it can stop for it braking no harder than `LET_IN_DECEL` as it begins to
    /// (`AiCar::letting_in`: braking does not keep the gap above that all the way, and a car
    /// that let go of the merger half way sped up again into the gap it waited for), and not
    /// a driver in a hurry.
    fn let_merger_in(&mut self, i: usize, lead: LeadOf, by_lane: &ByLane) -> LeadOf {
        let mut kept = None;
        let best = self.mergers_let_in(i, lead, by_lane, &mut kept);
        self.cars[i].letting_in = kept.map(|k: (f32, u64)| k.1);
        best
    }

    /// `let_merger_in`'s look at the lanes beside; `kept`: the nearest car it lets in (gap,
    /// id).
    fn mergers_let_in(
        &self,
        i: usize,
        lead: LeadOf,
        by_lane: &ByLane,
        kept: &mut Option<(f32, u64)>,
    ) -> LeadOf {
        let me = &self.cars[i];
        let st = &me.state;
        if me.is_rail() || st.change.is_some() {
            return lead;
        }
        let lane = &self.net.lanes[st.lane];
        let comfortable = st.speed * st.speed / (2.0 * LET_IN_DECEL);
        let mut best = lead;
        let here = lane.at(st.s).0;
        for side in [lane.left, lane.right].into_iter().flatten() {
            for &(j, s, _, foreign) in by_lane.get(&side).map(Vec::as_slice).unwrap_or(&[]) {
                let o = &self.cars[j];
                let waits = o.sideways.waiting.is_some_and(|(to, at)| {
                    to == st.lane && self.time - at < 0.5 && o.state.lane == side
                });
                if j == i || foreign || !waits || o.state.change.is_some() {
                    continue;
                }
                // At a lane drop the first pair should make room while moving.
                // Don't reserve a second place behind a car already moving in.
                let closing = !self.fast_joint(st.lane, side)
                    && self.closing_ahead(j).is_some_and(|end| end <= 60.0);
                if !closing && st.desire > LET_IN_HURRY && !self.advice.gives_way(me.id, self.time)
                {
                    continue;
                }
                if o.sideways.signalled < if closing { 0.5 } else { LET_IN_AFTER } {
                    continue;
                }
                // (too far off to be let in: `beside_s` walks the whole lane)
                let reach = LET_IN_LOOK + o.state.rear.abs() + st.front.abs() + 10.0;
                if self.net.lanes[side].at(s).0.distance_squared(here) > (reach * reach) as f64 {
                    continue;
                }
                let at = self.net.beside_s(side, st.lane, s);
                let gap = at - o.state.rear - (st.s + st.front);
                if closing
                    && lead.is_some_and(|(_, who)| {
                        who.and_then(|k| self.cars.get(k)).is_some_and(|c| {
                            c.id != o.id && c.state.change.is_some_and(|ch| ch.to == st.lane)
                        })
                    })
                {
                    continue;
                }
                // (the comfortable stop asked of one it does not let in yet only)
                if !(1.0..LET_IN_LOOK).contains(&gap)
                    || (gap < comfortable && me.letting_in != Some(o.id))
                {
                    continue;
                }
                if kept.is_none_or(|k| gap < k.0) {
                    *kept = Some((gap, o.id));
                }
                if best.is_none_or(|(l, _)| gap < l.gap) {
                    let l = Lead {
                        gap,
                        speed: o.state.speed.max(0.0),
                        acc: 0.0,
                    };
                    best = Some((l, Some(j)));
                }
            }
        }
        best
    }

    /// `lead` (the car ahead) or, nearer, the player's bus where it overlaps car `i`'s way, a
    /// car it lets in (`courtesy_lead`), one coming to the joint where its lane runs into
    /// its own, or a LAN player's bus in its way. Also the player's vehicle that stands for
    /// "the player's bus" from here on (the nearest in the way), how long it has stood, and
    /// the length and speed of what a lead of `usize::MAX` is: the local player's bus, a LAN
    /// player's and one merging in all lead as `usize::MAX`.
    pub(super) fn players_lead(
        &mut self,
        i: usize,
        mut lead: LeadOf,
        ts: &super::tick::TickScene,
    ) -> (LeadOf, Option<PlayerBox>, f32, Body) {
        let (mut player, mut standing, mut body) = (ts.player, ts.player_standing, None);
        let nearer = |l: &Lead, lead: LeadOf| lead.is_none_or(|x| l.gap < x.0.gap);
        if let Some(p) = ts.player {
            if let Some(l) = self.player_in_way(i, &p).filter(|l| nearer(l, lead)) {
                (lead, body) = (Some((l, Some(usize::MAX))), Some((p.2 * 2.0, p.4)));
            }
        }
        lead = self.courtesy_lead(i, lead, &ts.by_lane);
        // A merging vehicle and every player's trailer share the same lead
        // sentinel. Only this player's own sections share the local duty.
        let mut local = lead.is_some_and(|(_, who)| who == Some(usize::MAX));
        let merging = merging_lead(&self.net, &self.cars[i].state, &self.way_users);
        if let Some((l, len)) = merging.filter(|(l, _)| nearer(l, lead)) {
            local = false;
            (lead, body) = (Some((l, Some(usize::MAX))), Some((len, l.speed)));
        }
        for (id, o) in ts.others.iter() {
            if let Some(l) = self.player_in_way(i, o).filter(|l| nearer(l, lead)) {
                local = overtake::part_of(*id, &ts.others) == overtake::Whom::Player;
                (lead, body) = (Some((l, Some(usize::MAX))), Some((o.2 * 2.0, o.4)));
                player = Some(*o);
                standing = self.others_still.get(id).copied().unwrap_or(0.0);
            }
        }
        self.cars[i].horn.behind_player = local;
        (lead, player, standing, body)
    }

    /// The speed car `i` keeps to this tick: an emergency vehicle's drive and the cars
    /// letting it by (`emergency_speed`), then the habits of this module. `lead`: what it
    /// follows (`TrafficSim::keep_back`'s), the player's bus too; `max_body`: the length and
    /// speed of the vehicle a lead of `usize::MAX` is (`car_lead`'s).
    pub(super) fn speed_this_tick(
        &mut self,
        i: usize,
        way: &[(usize, f32)],
        ts: &super::tick::TickScene,
        lead: LeadOf,
        max_body: Body,
    ) {
        self.emergency_speed(i, way);
        if self.cars[i].is_rail() || self.net.lanes[self.cars[i].state.lane].kind == LaneKind::Air {
            return;
        }
        if let Some(squeeze) = self.squeeze_speed(i, way, ts) {
            let st = &mut self.cars[i].state;
            st.speed_cap = Some(st.speed_cap.map_or(squeeze, |c| c.min(squeeze)));
        }
        let joiner = self.joiner_cap(i, &ts.by_lane);
        self.cars[i].letting_join = joiner.map(|j| j.1);
        if let Some((cap, _)) = joiner {
            let st = &mut self.cars[i].state;
            st.speed_cap = Some(st.speed_cap.map_or(cap, |c| c.min(cap)));
        }
        if let Some(cap) = self.overtaking_cap(i, ts) {
            let st = &mut self.cars[i].state;
            st.speed_cap = Some(st.speed_cap.map_or(cap, |c| c.min(cap)));
        }
        if let Some(cap) = self.advised_cap(i) {
            let st = &mut self.cars[i].state;
            st.speed_cap = Some(st.speed_cap.map_or(cap, |c| c.min(cap)));
        }
        let body = self.lead_body(lead, max_body);
        self.keep_back_from_heavy(i, body);
        self.warn_of_jam(i, ts.dt, body);
    }

    /// The length (m) and speed (m/s) of what car `i` follows: an AI car's, or the player's
    /// bus's own - `AiCar::lead_info` names AI cars only, and a car behind the player's bus
    /// kept its ordinary gap and never warned of it standing. None without a lead, or one
    /// that is no vehicle. A lead of `usize::MAX` is the player's bus, a LAN player's or one
    /// merging in: `max_body`, as `car_lead` found it (not the local player's always).
    fn lead_body(&self, lead: LeadOf, max_body: Body) -> Body {
        match lead?.1? {
            usize::MAX => max_body,
            j => self
                .cars
                .get(j)
                .map(|c| (c.state.front + c.state.rear, c.state.speed)),
        }
    }

    /// The speed car `i` may have now so as to pass what is close beside its way ahead at
    /// `squeeze_cap`: a vehicle standing, a parked car, the player's bus standing, or one of
    /// them coming the other way (on a narrow road the two slow down to meet, each judged
    /// from where they will meet). None with nothing such. `way`: its lanes ahead with their
    /// distance from its origin (`way_lanes`), for the parked cars beyond its own lane.
    fn squeeze_speed(
        &self,
        i: usize,
        way: &[(usize, f32)],
        ts: &super::tick::TickScene,
    ) -> Option<f32> {
        let car = &self.cars[i];
        let st = &car.state;
        let h = car.vehicle.heading.to_radians();
        let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
        let pos = car.vehicle.position.truncate();
        let z = car.vehicle.position.z;
        let hw = car.half_width;
        let mut best: Option<f32> = None;
        // (centre, its forward axis, half length, half width, its speed)
        let mut beside = |c: DVec2, its_fwd: DVec2, half_len: f32, half_w: f32, v_o: f32| {
            // (alongside its way only: what stands at an angle is the lanes' business; of
            // what moves, only what comes the other way - the rest keeps its lane)
            let along_way = its_fwd.dot(fwd);
            let oncoming = v_o.abs() > 0.5;
            if along_way.abs() < 0.94 || (oncoming && along_way > 0.0) {
                return;
            }
            let rel = c - pos;
            let (along, side) = (rel.dot(fwd) as f32, rel.dot(right) as f32);
            let room = side.abs() - half_w - hw;
            let mut ahead = along - half_len - st.front;
            if !(0.0..SQUEEZE_ROOM).contains(&room)
                || along + half_len < -st.rear
                || ahead > SQUEEZE_LOOK
            {
                return;
            }
            if oncoming {
                // (where the two fronts meet: each covers its share of the gap)
                ahead *= st.speed / (st.speed + v_o.abs()).max(0.1);
            }
            let v = squeeze_cap(room);
            let now = (v * v + 2.0 * SQUEEZE_DECEL * ahead.max(0.0)).sqrt();
            best = Some(best.map_or(now, |b| b.min(now)));
        };
        // (from a little behind it to `SQUEEZE_LOOK` and a body ahead: a look centred ahead
        // of it takes in fewer cells of the grid than one around it)
        let ahead_of = pos + fwd * (SQUEEZE_LOOK / 2.0) as f64;
        for f in ts
            .feet
            .near_any(ahead_of, (SQUEEZE_LOOK / 2.0 + SQUEEZE_REACH) as f64)
        {
            if f.car == i || (f.z - z).abs() > 3.0 {
                continue;
            }
            // (nor for one that waits beside the road to join it)
            if f.speed.abs() < 0.5 && self.waits_to_join(f.car, way) {
                continue;
            }
            beside(f.center, f.fwd, f.half_len as f32, f.half_w as f32, f.speed);
        }
        // (the player's bus and the LAN players' alike)
        let players = ts.player.into_iter().chain(ts.others.iter().map(|o| o.1));
        for (c, heading, half_len, half_w, speed) in players {
            if (c.z - z).abs() < 3.0 {
                let ph = heading.to_radians();
                let its_fwd = DVec2::new(ph.sin(), ph.cos());
                beside(c.truncate(), its_fwd, half_len, half_w, speed);
            }
        }
        // parked cars beside its lane and the lanes after it within the look (lateral place
        // from the lane's middle; where along its way: from its origin, the lanes' lengths
        // added up): one just past a lane's end is seen in time on a road of short pieces.
        // While it changes lanes its way runs on the new lane, the lateral place on the old.
        let own = [(st.lane, -st.s)];
        let way = if st.change.is_none() && way.first().is_some_and(|w| w.0 == st.lane) {
            way
        } else {
            &own
        };
        let look = st.front + 2.3 + SQUEEZE_LOOK;
        for (_, _, lat, d) in self.parked_on_way(way, -st.rear - 2.3, look) {
            let room = (lat - st.lateral).abs() - 0.9 - hw;
            let ahead = d - 2.3 - st.front;
            if !(0.0..SQUEEZE_ROOM).contains(&room) {
                continue;
            }
            let v = squeeze_cap(room);
            let now = (v * v + 2.0 * SQUEEZE_DECEL * ahead.max(0.0)).sqrt();
            best = Some(best.map_or(now, |b| b.min(now)));
        }
        best
    }

    /// Behind a bus or a lorry (the player's bus too), car `i` keeps `HEAVY_HEADWAY` times
    /// its own time gap, and on a fast road more to anybody (`motorway_pace`). `lead`: what
    /// it follows, its length and speed (`lead_body`).
    fn keep_back_from_heavy(&mut self, i: usize, lead: Option<(f32, f32)>) {
        let heavy = lead.is_some_and(|(len, _)| len >= HEAVY_LEN);
        let road = self.motorway_pace(i);
        let car = &mut self.cars[i];
        let own = *car.headway_own.get_or_insert(car.state.headway);
        car.state.headway = own * road * if heavy { HEAVY_HEADWAY } else { 1.0 };
    }

    /// Car `i` flashes its hazards coming fast up to standing traffic (`JAM_WARN_SPEED`), the
    /// player's bus standing too. `lead`: what it follows, its length and speed (`lead_body`).
    fn warn_of_jam(&mut self, i: usize, dt: f32, lead: Option<(f32, f32)>) {
        let car = &self.cars[i];
        let st = &car.state;
        let comes_up = car.jam_warn <= 0.0
            && st.speed >= JAM_WARN_SPEED
            && st.acc < JAM_BRAKING
            && lead.is_some_and(|(_, speed)| speed.abs() < JAM_CRAWL);
        // (kept on only while it still closes in on what stands: once the queue moves off
        // the warning runs out, rolling or not)
        // (closing in for real: one crawling behind the queue at its speed is not)
        let closing = st.speed > 2.0
            && lead.is_some_and(|(_, speed)| speed.abs() < JAM_CRAWL && st.speed > speed + 1.0);
        let parked = car.double_park.is_some();
        let car = &mut self.cars[i];
        if comes_up || (car.jam_warn > 0.0 && closing) {
            car.jam_warn = JAM_WARN_AFTER;
        } else if car.jam_warn > 0.0 {
            car.jam_warn -= dt;
            if car.jam_warn <= 0.0 && !parked {
                car.state.hazards = false;
            }
        }
        if car.jam_warn > 0.0 {
            car.state.hazards = true;
        }
    }
}

/// The speed (m/s) to pass at with `room` (m) between the two bodies.
pub fn squeeze_cap(room: f32) -> f32 {
    let k = (room / SQUEEZE_ROOM).clamp(0.0, 1.0);
    SQUEEZE_SLOW + (SQUEEZE_FAST - SQUEEZE_SLOW) * k
}
