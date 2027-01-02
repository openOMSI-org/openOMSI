//! One step of the traffic simulation: who is where, the light requests, every car's
//! plan and its drive, then the bodies and scripts on the workers.

use super::*;

/// Seconds a random car stands before it gives up and leaves out of sight (Omsi.exe: 200).
pub const GIVE_UP_STOOD: f32 = 200.0;

/// Seconds a timetable bus stands in the road before it gives up the same way (#4035: a bus
/// stuck across its lane at an odd angle stood there for good and the traffic behind it with
/// it). Its waits at stops, termini, lights and in a queue do not count (`gives_up`), so a
/// minute and a half in the road is stuck; the timetable sends the bus again for its tour.
pub const GIVE_UP_STOOD_BUS: f32 = 90.0;

/// Whether a car that has stood `stood` s gives up and is taken off once out of sight. Never
/// while a light holds it. A random car after `GIVE_UP_STOOD`. A timetable bus after
/// `GIVE_UP_STOOD_BUS`, but not at the end of its trip (it waits for the timetable there) and
/// not in line behind another vehicle or the player's (`in_line`: a queue at a stop, a
/// terminus or in a jam), so that the one holding the queue goes, not the queue. (Its time
/// at a stop does not count: see `drive_car`.)
pub fn gives_up(stood: f32, bus: bool, trip_done: bool, in_line: bool, light_hold: bool) -> bool {
    if light_hold {
        return false;
    }
    if bus {
        stood > GIVE_UP_STOOD_BUS && !trip_done && !in_line
    } else {
        stood > GIVE_UP_STOOD
    }
}

/// Seconds a timetable bus waits where the route it has ends for the rest of its route
/// (tiles bring it as they load) before it gives the trip up (see `Traffic::tick`).
pub const ROUTE_WAIT_MAX: f32 = 40.0;

/// A car edging out round something standing keeps to `PULL_OUT_ACCEL` until its front is
/// this far past the obstacle's rear (m).
pub const CREEP_PAST: f32 = 2.0;
pub const PLAYER_AT_LIGHT: f32 = 55.0;

/// Where every car is (see `Traffic::occupancy`): per lane, (car, distance along the lane,
/// lateral place, out on that lane passing something).
pub type ByLane = HashMap<usize, Vec<(usize, f32, f32, bool)>>;

/// What a car follows: the gap to it and who it is (a car's index, `usize::MAX` the player's bus or a
/// LAN player's, None a parked car).
pub type LeadOf = Option<(Lead, Option<usize>)>;
/// The cars coming to each junction lane: (car, distance from its origin to the lane start).
pub type Coming = HashMap<usize, Vec<(usize, f32)>>;
/// The cars that have claimed each junction lane.
pub type Claims = HashMap<usize, Vec<usize>>;
/// `Traffic::right_of_way`: a car's way ahead, where a light holds it, where it gives way.
type RightOfWay = (Vec<(usize, f32)>, Option<f32>, Option<f32>);

/// One car's share of `step_bodies`: its way, body, vehicle, plan of the step, rail trail,
/// the seconds its body and scripts took the step before, its scenery guard.
type BodyWork<'a> = (
    &'a mut AiState,
    &'a mut AiBody,
    &'a mut VehicleInstance,
    &'a mut AiFrame,
    &'a mut std::collections::VecDeque<(f64, DVec3)>,
    &'a mut f32,
    &'a mut super::scenery::SceneryGuard,
    &'a mut f32,
);

/// A worker more helps with the cars' bodies and scripts per this much of their work (s,
/// by the cars' times of the step before): below it the frame's thread runs them alone.
pub const BODY_SECS_PER_HELPER: f64 = 0.5e-3;

/// One car's body and scripts in a step (see `TrafficSim::step_bodies`).
fn step_body(net: &Network, dt: f32, scripts: bool, profile: bool, w: &mut BodyWork) {
    let (state, body, vehicle, frame, trail, secs, guard, owed) = (
        &mut *w.0, &mut *w.1, &mut *w.2, &mut *w.3, &mut *w.4, &mut *w.5, &mut *w.6, &mut *w.7,
    );
    let t0 = std::time::Instant::now();
    let ground = vehicle.ground.clone();
    let contact = vehicle.contact.clone();
    let rail = body.kind == MotionKind::Rail;
    if rail {
        record_rail_trail(trail, state.odometer as f64, state.way_point(net, 0.0));
    }
    let trail = &*trail;
    let behind = |d: f64| rail_behind(trail, state, net, d);
    let way = state.way(net);
    // (watched near the scenery, and where it got to for the planner's next step)
    let link = guard.step(
        body,
        (state, net, dt),
        &|d| {
            if rail && d < 0.0 {
                behind(-d as f64)
            } else {
                way.point(d)
            }
        },
        ground
            .as_ref()
            .map(|g| g.as_ref() as &dyn Fn(f64, f64) -> Option<f64>),
        contact.as_deref(),
    );
    body.apply(vehicle);
    if rail && !vehicle.trailers.is_empty() {
        // the coupled cars (a train's, a tram's sections) on the track it
        // came along, not dragged round the bends like a road trailer; with the step's
        // time, as this is where they animate (`update_trailers` leaves a train's cars
        // standing on their track alone, and the scripts' frame skips them)
        vehicle.retrail(dt, &|d| Some(behind(d)));
    } else if !vehicle.trailers.is_empty() {
        // (a road trailer, an articulated bus's rear section: with its front in every step)
        vehicle.step_ai_trailers(dt);
    }
    state.body = link;
    frame.steer_deg = body.steer;
    let t1 = std::time::Instant::now();
    // (the scripts once a frame, with the steps' time since they last ran: see
    // `TrafficSim::scripts_due`)
    *owed += dt;
    if !scripts || *owed < vehicle.ai_script_period {
        return;
    }
    super::rail_feel::feel(net, state, body, vehicle);
    vehicle.update_ai(std::mem::take(owed), frame);
    vehicle.work_stock_ramp();
    *secs = t0.elapsed().as_secs_f32();
    if profile && t0.elapsed().as_secs_f64() > 0.01 {
        log::info!(
            "  slow AI frame: {} body {:.1} ms, scripts {:.1} ms",
            vehicle.ty.def.path.display(),
            (t1 - t0).as_secs_f64() * 1000.0,
            t1.elapsed().as_secs_f64() * 1000.0
        );
    }
}

/// What every car's plan in a tick reads of the tick's start: who is where, the player's
/// vehicle and the LAN players'.
pub struct TickScene {
    pub dt: f32,
    pub debug: bool,
    pub player: Option<PlayerBox>,
    /// Seconds the player's vehicle has stood.
    pub player_standing: f32,
    pub others: Vec<(u32, PlayerBox)>,
    pub feet: super::foot_grid::Feet,
    pub by_lane: ByLane,
    /// Cars coming to a junction or merge lane, with the distance to its start.
    pub coming: Coming,
    /// Pedestrians on the footpaths by lane (distance along it).
    pub walkers: HashMap<usize, Vec<f32>>,
}

impl TrafficSim {
    /// Advance all cars.
    /// `player`: (centre, heading in degrees, half length, half width, speed) of the
    /// player's vehicle.
    pub fn tick(&mut self, dt: f32, player: Option<PlayerBox>) {
        self.lamp_dt += dt;
        if self.mirror {
            self.mirror_tick(dt, player);
            return;
        }
        let t_start = std::time::Instant::now();
        omsi_cfg::add_seconds(&mut self.time, &mut self.time_rest, dt);
        self.day_time += dt as f64 * self.time_scale;
        self.last_dt = dt;
        self.since_player_at_stop = if self.player_at_stop {
            0.0
        } else {
            self.since_player_at_stop + dt
        };
        self.held_at_red = 0;
        self.player_turn = player_turn_of(self.player_turn, self.player, player, dt);
        self.player = player;
        // (refilled, not made anew: fifty times a second, for every car)
        self.geo_prev.clear();
        self.geo_prev
            .extend(self.cars.iter_mut().map(|c| c.geo_block.take()));
        self.index_of.clear();
        self.index_of
            .extend(self.cars.iter().enumerate().map(|(i, c)| (c.id, i)));
        self.police_step(dt);
        let debug = omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set();
        self.stats_before();
        self.cars.iter_mut().for_each(|c| c.tail = body_tail(c));
        self.step_signal_routes();
        self.find_joiners();
        self.step_incidents();
        self.update_lane_closures();
        self.berths_begin_step();
        self.greeting_flashes(dt);
        self.refresh_lane_load();
        let (by_lane, coming, mut reservations) = self.occupancy();
        self.request_lights(player);
        let walkers = self.walker_requests();
        self.run_light_programs(dt);
        let (others, player_standing) = self.track_players(dt, player);
        self.others_now = others.iter().map(|o| o.1).collect();
        let t_plan = std::time::Instant::now();
        let mut remove = Vec::new();
        let mut frames = std::mem::take(&mut self.frames_buf);
        frames.clear();
        frames.resize(self.cars.len(), None);
        let feet = super::foot_grid::Feet::new(self.footprints());
        self.break_lead_pairs();
        self.resolve_waits();
        self.break_jams(dt);
        self.collect_change_claims();
        let ts = TickScene {
            dt,
            debug,
            player,
            player_standing,
            others,
            feet,
            by_lane,
            coming,
            walkers,
        };
        // the emergency vehicles, who makes way for them and the junctions kept for them
        self.emergency_begin_step(&ts);
        // (the cars plan one after the other, in the order of their ids: in the order they
        // stand in the list, which a removal reshuffles, two runs of one session decided
        // differently where one car's plan reads what another's did this step)
        let mut order = std::mem::take(&mut self.order_buf);
        order.clear();
        order.extend(0..self.cars.len());
        order.sort_unstable_by_key(|&i| self.cars[i].id);
        for &i in &order {
            match self.plan_car(i, &ts, &mut reservations) {
                Some(f) => frames[i] = Some(f),
                None => remove.push(i),
            }
            self.keep_given(i, dt);
        }
        remove.sort_unstable();
        self.sound_horns(ts.player, ts.player_standing);
        let others = ts.others;
        self.set_visibility();
        let t_par = std::time::Instant::now();
        self.step_bodies(dt, &mut frames);
        self.step_speed_cameras(dt);
        self.cars_hit_cars(dt);
        self.tick_split = [
            (t_plan - t_start).as_secs_f64(),
            (t_par - t_plan).as_secs_f64(),
            t_par.elapsed().as_secs_f64(),
        ];
        self.debug_tick(debug, player, &others, &frames);
        self.frames_buf = frames;
        self.order_buf = order;
        self.stats_after(dt, &remove);
        for i in remove.into_iter().rev() {
            let c = self.take_off(i, Removal::Finished);
            // its sounds stop and the renders go back to the world at the next sync
            self.retired.push(c.id);
        }
    }

    /// Count the random cars on the lanes by traffic group, for the choice at the forks
    /// (`Network::refresh_load`; Omsi.exe keeps the count in its chains, FUN_0071dc9c).
    pub(crate) fn refresh_lane_load(&mut self) {
        let cars = self.cars.iter().filter(|c| !c.is_bus()).map(|c| {
            let st = &c.state;
            let group = crate::traffic::load_group(st.traffic_pool.as_ref().map(|p| p.0));
            (st.lane, group, st.upcoming())
        });
        self.net.refresh_load(cars);
    }

    /// Where every car is: its lane with its lateral place (and the lane a passing car is
    /// over on, where it counts for the oncoming traffic), the cars coming to each junction
    /// lane, the junction lanes each has claimed and the room promised on the exits.
    fn occupancy(&self) -> (ByLane, Coming, ClaimBook) {
        let mut by_lane: HashMap<usize, Vec<(usize, f32, f32, bool)>> = HashMap::new();
        // cars coming to a junction lane: (car, distance from its origin to the lane start)
        let mut coming: HashMap<usize, Vec<(usize, f32)>> = HashMap::new();
        let mut reservations = ClaimBook::default();
        for (i, c) in self.cars.iter().enumerate() {
            by_lane
                .entry(c.state.lane)
                .or_default()
                .push((i, c.state.s, c.state.lateral, false));
            // the rear of the vehicle still stands in the lane it came from: whoever crosses
            // or follows that lane waits until it is out (a bus that had turned into the next
            // lane with its front used to count as gone from the junction it still filled)
            if let Some(p) = c.state.prev_lane {
                if c.state.s < c.tail + 1.0 && c.state.change.is_none() {
                    by_lane.entry(p).or_default().push((
                        i,
                        self.net.lanes[p].length() + c.state.s,
                        c.state.lateral,
                        false,
                    ));
                }
            }
            // (and on the junction lanes further back that a long body still covers)
            tail_bodies(&self.net, i, c, &mut by_lane);
            if let Some(ch) = c.state.change {
                by_lane
                    .entry(ch.to)
                    .or_default()
                    .push((i, ch.s_to, 0.0, false));
            }
            if let Some(p) = c.passing {
                // Out on the oncoming lane: the traffic there stops short of the place where
                // the car will be back out of their way (it is headed there, and that place
                // does not move). One that gave up counts only while it still stands too far
                // out for them to get by.
                let deep = c.state.lateral * self.net.oncoming_sign();
                let out = if p.aborted {
                    deep > p.side - c.half_width - 1.45
                } else {
                    deep > 1.2
                };
                if out {
                    if let Some((l, s, _)) = self
                        .net
                        .opposite(c.state.lane, c.state.s)
                        .filter(|o| o.0 == p.lane || (o.2 - p.side).abs() < 1.5)
                    {
                        let r = if p.aborted {
                            0.0
                        } else {
                            (p.clear_at(c.half_width) - c.state.odometer).max(0.0)
                        };
                        let at = s - r;
                        if at >= 0.0 {
                            by_lane.entry(l).or_default().push((i, at, 0.0, true));
                        } else {
                            // (that place lies on the lanes before it)
                            for (ul, off, _) in
                                self.net.upstream(l, at, 1.0, 12).into_iter().skip(1)
                            {
                                let x = at - off;
                                if x >= 0.0 && x <= self.net.lanes[ul].length() {
                                    by_lane.entry(ul).or_default().push((i, x, 0.0, true));
                                }
                            }
                        }
                    }
                }
            }
            let way = self.way_lanes(&c.state, way_seen(c.state.speed));
            for (l, d) in self.seen_coming(&c.state, &way) {
                coming.entry(l).or_default().push((i, d));
            }
            for (l, d) in way.into_iter().skip(1) {
                // Two short arcs can make up the whole taper. The approaching
                // drivers need to see each other before either reaches the last arc.
                let merge = d < 60.0
                    && self.net.lanes[l]
                        .next
                        .iter()
                        .any(|&n| self.net.prev.get(n).is_some_and(|v| v.len() > 1));
                if merge || !self.net.crossings[l].is_empty() {
                    coming.entry(l).or_default().push((i, d));
                }
            }
            reservations.add_car(i, c);
        }
        (by_lane, coming, reservations)
    }

    /// The light programs' requests: of every car, of the player's bus and the other
    /// players' vehicles.
    pub(super) fn request_lights(&mut self, player: Option<PlayerBox>) {
        // the light programs: requests of whoever is coming, then the cycle clocks
        for c in self.lights.iter_mut() {
            c.request.iter_mut().for_each(|r| *r = false);
            c.trains.clear();
        }
        // How far ahead a vehicle asks for a light or a crossing: as far as the farthest
        // `[approachdist]` of the map's lights says (OMSI takes them up to 1000 m), at least
        // the 160 m it always was. Held to 160, a railway crossing set to ring 300 m before
        // the train never rang (#1421).
        let reach = self
            .lights
            .iter()
            .flat_map(|c| c.approach.iter().flatten().copied())
            .fold(160.0f32, f32::max)
            .min(1200.0);
        let mut indicating: Vec<(PlayerBox, u8, Asker)> = Vec::new();
        let mut tails: Vec<(Vec<super::lights::TailPart>, LaneKind, Asker)> = Vec::new();
        for c in &self.cars {
            let who = Asker::of(&c.vehicle, c.is_bus(), false);
            // (a car indicating stands on the paths marked with its turn: the rear sections
            // of an articulated bus too)
            if matches!(c.state.blinker, 1 | 2) {
                let v = &c.vehicle;
                let bb = v.ty.def.bounding_box.unwrap_or(model::DEFAULT_BOX);
                indicating.push((
                    light_paths::box_outline(v.position, v.heading, bb, c.state.speed),
                    c.state.blinker as u8,
                    who,
                ));
                for t in &v.trailers {
                    if let Some(bb) = t.ty.def.bounding_box {
                        indicating.push((
                            light_paths::box_outline(t.position, t.heading, bb, c.state.speed),
                            c.state.blinker as u8,
                            who,
                        ));
                    }
                }
            }
            // (as far as its path search runs, by its `[type]`: the lights on the rails
            // within it are asked whatever their distance, the others within theirs)
            let range = super::model::ai_search_range(&c.vehicle.ty.def);
            let train = c.is_train();
            let on_rails = train
                || self
                    .net
                    .lanes
                    .get(c.state.lane)
                    .is_some_and(|l| l.kind == LaneKind::Rail);
            let way = if on_rails {
                self.train_way(&c.state, range)
            } else {
                self.way_lanes(&c.state, reach.min(range))
            };
            // (its sections behind the lane its front is on, #3248)
            if !c.vehicle.trailers.is_empty() || c.state.s < c.state.rear {
                let kind = if on_rails {
                    LaneKind::Rail
                } else {
                    LaneKind::Street
                };
                tails.push((
                    super::lights::tail_parts(&c.vehicle, c.state.rear),
                    kind,
                    who,
                ));
            }
            for (k, &(l, d)) in way.iter().enumerate() {
                let rail = self.net.lanes[l].kind == LaneKind::Rail;
                let light = if on_rails || k == 0 {
                    self.net.lanes[l].traffic_light
                } else {
                    super::lights::entry_light(&self.net, &way, k)
                };
                if let Some((ci, li)) = light {
                    if let Some(ctl) = self.lights.get_mut(ci) {
                        let gap = d - c.state.front;
                        // (asked until its rear has left the lane, not its middle; a car
                        // standing at the line asks whatever the light's distance)
                        if gap < range
                            && ctl.is_asked_by(li, gap, c.state.speed, rail)
                            && d + self.net.lanes[l].length() + c.state.rear >= 0.0
                        {
                            ctl.ask(li, &who);
                        }
                    }
                }
            }
        }
        let (own, player_tail) = (self.player_asker, std::mem::take(&mut self.player_tail));
        let kind = if self.player_rail.is_some() {
            LaneKind::Rail
        } else {
            LaneKind::Street
        };
        tails.push((player_tail, kind, own));
        for (parts, kind, who) in &tails {
            self.request_tail(parts, *kind, who);
        }
        // the player's tram or train asks the lights on the track ahead as an AI one does (a
        // train a level crossing from far off), on every branch of a fork: the points
        // decide which it takes, and the light of the other branch turns for nobody
        if let (Some(r), Some(p)) = (self.player_rail, player) {
            let (half_len, speed) = (p.2, p.4);
            // (only driving the lanes' way: their lights are for that direction)
            let forward = if speed.abs() < 0.3 {
                r.along
            } else {
                r.along == (speed > 0.0)
            };
            if forward && r.lane < self.net.lanes.len() {
                let range = crate::traffic::PLAYER_SEARCH_RANGE;
                let ahead = self.track_after(r.lane, -r.s, range);
                let lit: Vec<(usize, usize, f32, f32, bool)> = std::iter::once((r.lane, -r.s))
                    .chain(ahead)
                    .filter_map(|(lane, d)| {
                        let lane = &self.net.lanes[lane];
                        lane.traffic_light
                            .map(|(ci, li)| (ci, li, d, lane.length(), lane.kind == LaneKind::Rail))
                    })
                    .collect();
                for (ci, li, d, lane_len, rail) in lit {
                    // (while some of the player's vehicle is still on the light's lane)
                    let still_on = d + lane_len + half_len >= 0.0;
                    let Some(ctl) = self.lights.get_mut(ci) else {
                        continue;
                    };
                    if still_on && d < range && ctl.is_asked_by(li, d - half_len, speed, rail) {
                        ctl.ask(li, &own);
                    }
                }
            }
        }
        // the player's bus and the other players' vehicles ask too: a depot gate (Spandau's
        // `Omnibushof_S_1`, the exit arm on light 1) opens only for whoever asks, and the
        // player driving out of the depot at the start of a duty found it shut
        // (of another player's vehicle no trip is known here)
        let askers: Vec<(PlayerBox, u8, Asker)> = player
            .iter()
            .map(|p| (*p, self.player_blinker, own))
            .chain(self.others.iter().map(|(id, b)| {
                let blinker = self.other_blinkers.get(id).copied().unwrap_or(0);
                (*b, blinker, Asker::PLAYER)
            }))
            .collect();
        indicating.extend(askers.iter().copied());
        for (b, blinker, who) in &indicating {
            self.request_indicated(b, *blinker, who);
        }
        for &((pos, heading, ..), _, who) in &askers {
            // (off the lanes - a depot yard, a car park - a gate's lane that starts just
            // ahead, the way the bus is facing, is asked all the same: standing a few metres
            // beside every lane there, the bus never opened the barrier in front of it.
            // Only off the lanes: on the road it asked the lights of every lane up to 6 m
            // beside it - Winsenburg's bus light jumped for a bus driving past on the road
            // next to the bus bays, #1790; on a lane, the lanes ahead below ask. Only road
            // lights: a bus waiting beside a level crossing rang its barriers shut for
            // nobody, the rail lane starting just ahead of it)
            if self
                .net
                .lane_along(pos, heading, LaneKind::Street, 2.5, 45.0)
                .is_some()
            {
                continue;
            }
            let h = heading.to_radians();
            let fwd = glam::DVec2::new(h.sin(), h.cos());
            for l in crate::traffic::way::lanes_near(&self.net, pos.truncate(), 80.0) {
                let lane = &self.net.lanes[l];
                let Some((ci, li)) = lane.traffic_light else {
                    continue;
                };
                if lane.kind != LaneKind::Street {
                    continue;
                }
                let (p0, h0) = lane.at(0.0);
                let d = (p0 - pos).truncate();
                let (along, across) = (d.dot(fwd), d.perp_dot(fwd).abs());
                let turn = ((h0 as f64 - heading + 540.0).rem_euclid(360.0) - 180.0).abs();
                if (-2.0..25.0).contains(&along)
                    && across < 6.0
                    && turn < 60.0
                    && (p0.z - pos.z).abs() < 4.0
                {
                    if let Some(c) = self.lights.get_mut(ci) {
                        c.ask(li, &who);
                    }
                }
            }
        }
        // the lights ahead within their approach distance, asked as the indicator says
        // (`indicated_requests`, #2532)
        for ((pos, heading, half_len, _, speed), blinker, who) in askers {
            let mut near: Vec<(usize, usize, i32, f32)> = Vec::new();
            for (l, d) in
                self.lanes_ahead_of(pos, heading, reach.min(crate::traffic::PLAYER_SEARCH_RANGE))
            {
                if let Some((ci, li)) = self.net.lanes[l].traffic_light {
                    // (`d` from the vehicle's middle; standing at the line it asks)
                    if self.lights.get(ci).is_some_and(|ctl| {
                        d <= ctl.approach_dist(li)
                            || ctl.is_asked_by(li, d - half_len, speed, false)
                    }) {
                        near.push((ci, li, self.net.lanes[l].turn, d));
                    }
                }
            }
            for (ci, li) in light_paths::indicated_requests(&near, blinker) {
                if let Some(c) = self.lights.get_mut(ci) {
                    c.ask(li, &who);
                }
            }
        }
    }

    /// The pedestrians by lane, and the push buttons of the pedestrian lights they come to.
    fn walker_requests(&mut self) -> HashMap<usize, Vec<f32>> {
        let mut walkers: HashMap<usize, Vec<f32>> = HashMap::new();
        for &(l, s) in &self.walkers {
            walkers.entry(l).or_default().push(s);
            let Some(lane) = self.net.lanes.get(l) else {
                continue;
            };
            // the push button of a pedestrian light on the way
            for (ahead, dist) in lane
                .next
                .iter()
                .map(|&n| (n, lane.length() - s))
                .chain(self.net.prev.get(l).into_iter().flatten().map(|&p| (p, s)))
                .chain(std::iter::once((l, 0.0)))
            {
                if let Some((ci, li)) = self.net.lanes.get(ahead).and_then(|x| x.traffic_light) {
                    if let Some(ctl) = self.lights.get_mut(ci) {
                        if dist <= ctl.approach_dist(li).min(10.0) {
                            if let Some(r) = ctl.request.get_mut(li) {
                                *r = true;
                            }
                        }
                    }
                }
            }
        }
        walkers
    }

    /// The light programs' clocks move on.
    fn run_light_programs(&mut self, dt: f32) {
        let day_time = self.day_time;
        for c in self.lights.iter_mut() {
            // A crossing with `[traffic_light_time]` programs changes over here, at the time
            // of day; one without them never does.
            c.select_time_program(day_time);
            c.start(day_time);
            c.advance(dt);
        }
        self.log_lights();
    }

    /// How long the player's vehicle and the LAN players' have stood, the player's
    /// indicator, and all of them on the lanes for the right of way. Returns the LAN
    /// players' vehicles (taken from `others`) and the seconds the player's has stood.
    fn track_players(
        &mut self,
        dt: f32,
        player: Option<PlayerBox>,
    ) -> (Vec<(u32, PlayerBox)>, f32) {
        self.player_still = match player {
            Some(p) if p.4.abs() < 0.3 => self.player_still + dt,
            _ => 0.0,
        };
        let player_standing = self.player_still;
        let others = std::mem::take(&mut self.others);
        let mut others_still: HashMap<u32, f32> = HashMap::new();
        for (id, b) in &others {
            let before = self.others_still.get(id).copied().unwrap_or(0.0);
            others_still.insert(*id, if b.4.abs() < 0.3 { before + dt } else { 0.0 });
        }
        self.others_still = others_still;
        // the indicator towards the traffic (left, or right on a left-hand-traffic map),
        // remembered across the dark half of the lamps' cycle
        let out_side = if self.net.left_hand { 2 } else { 1 };
        let signal = |(age, time): (f32, f32), on: bool| {
            let age = if on { 0.0 } else { age + dt };
            (age, if age < 1.0 { time + dt } else { 0.0 })
        };
        // (a bus that indicates and stays for long is not waited for: it is passed)
        let goes = |(age, time): (f32, f32), b: &PlayerBox| {
            age <= 1.0 && b.4.abs() <= 3.0 && (time <= 20.0 || b.4.abs() >= 0.3)
        };
        let own = (self.player_signal_age, self.player_signalling);
        let own = signal(own, self.player_blinker == out_side);
        (self.player_signal_age, self.player_signalling) = own;
        self.pulling_out.clear();
        self.pulling_out.extend(player.filter(|p| goes(own, p)));
        let mut others_signal = HashMap::new();
        for (id, b) in others.iter().filter(|(id, _)| *id < 0xFFF0_0000) {
            let before = self.others_signal.get(id).copied();
            let on = self.other_blinkers.get(id) == Some(&out_side);
            let now = signal(before.unwrap_or((f32::MAX, 0.0)), on);
            others_signal.insert(*id, now);
            self.pulling_out.extend(Some(*b).filter(|b| goes(now, b)));
        }
        self.others_signal = others_signal;
        // the player's vehicle and the LAN players' on the lanes, for the right of way (the
        // rear sections and the vehicles placed by hand stand, they do not come)
        let mut users: Vec<WayUser> = Vec::new();
        if let Some(p) = player.as_ref().filter(|_| !self.player_waving()) {
            users.extend(way_user_on(
                &self.net,
                p,
                self.player_blinker,
                player_standing,
                self.player_priority,
            ));
        }
        for (id, b) in others.iter().filter(|(id, _)| *id < 0xFFF0_0000) {
            users.extend(way_user_on(
                &self.net,
                b,
                0,
                self.others_still.get(id).copied().unwrap_or(0.0),
                self.other_priority.contains(id),
            ));
        }
        self.way_users = users;
        (others, player_standing)
    }

    /// Car `i`'s plan for this tick and its drive: its frame for the body and the scripts,
    /// None when it ran out of road (it is taken off).
    fn plan_car(
        &mut self,
        i: usize,
        ts: &TickScene,
        reservations: &mut ClaimBook,
    ) -> Option<AiFrame> {
        if self.cars[i].body.is_loose() {
            // knocked loose while backing up: the accident ends the maneuver
            let car = &mut self.cars[i];
            car.recovery.active = false;
            car.state.reverse_target = None;
            return Some(self.stand_loose(i));
        }
        if self.cars[i].recovery.active {
            return self.reverse_car(i, ts);
        }
        let (lead, player, player_standing, max_body) = self.car_lead(i, ts);
        let (lead, parked_ahead, parked_box, kerb_swerve) =
            self.kerb_and_squeeze(i, lead, &ts.by_lane);
        let (standing, obstacle_len, at_stop, keep_back) =
            self.keep_back(i, lead, parked_ahead, player, player_standing);
        // where it goes across the road: decided in one place (`lateral`)
        let scene = SideScene {
            lead,
            obstacle_len,
            standing,
            parked_ahead,
            at_stop,
            player,
            parked_box,
            kerb_swerve,
        };
        let SideOut {
            merge_wait,
            park,
            make_way,
            horn_room,
        } = self.steer_sideways(i, ts, &scene);
        let (way, light, yield_at) = self.right_of_way(i, ts, lead, reservations);
        self.speed_this_tick(i, &way, ts, lead, max_body);
        let (stop_at, why) = self.stop_points(
            i,
            ts,
            &way,
            lead,
            light,
            yield_at,
            [merge_wait, make_way, horn_room],
            keep_back,
        );
        let (stop_at, why) = self.service_and_park(i, ts, &way, kerb_swerve, park, stop_at, why);
        // Use the ordinary retirement path before any movement can be planned.
        if !self.kept(i) && self.cars[i].bus.as_ref().is_some_and(|s| s.door_failure()) {
            return None;
        }
        let (stop_at, why) = self.end_of_way(i, ts, &way, stop_at, why);
        let (stop_at, why) = self.scenery_stop(i, ts, stop_at, why);
        self.drive_car(i, ts, lead, stop_at, why, light, yield_at, merge_wait)
    }

    /// What car `i` follows: the car ahead (it may change lanes first), the player's bus or
    /// a LAN player's where it is in the way, another body off the lanes. Also the player's
    /// vehicle that stands for "the player's bus" from here on, how long it has stood, and
    /// what a lead of `usize::MAX` is (`players_lead`).
    fn car_lead(
        &mut self,
        i: usize,
        ts: &TickScene,
    ) -> (LeadOf, Option<PlayerBox>, f32, manners::Body) {
        let (by_lane, feet, debug) = (&ts.by_lane, &ts.feet, ts.debug);
        let ahead =
            self.obstacle_ahead(i, look_ahead(self.cars[i].state.speed), by_lane, &ts.coming);
        // remember whom it lets in at a merge (a car on another lane)
        let merging = ahead
            .filter(|(_, j)| {
                self.cars[*j].state.lane != self.cars[i].state.lane
                    && !self.cars[i]
                        .state
                        .upcoming()
                        .any(|u| u == self.cars[*j].state.lane)
            })
            .map(|(_, j)| self.cars[j].id);
        self.cars[i].merge_after = merging;
        let lead = ahead.map(|(l, j)| (l, Some(j)));
        let (mut lead, player, player_standing, max_body) = self.players_lead(i, lead, ts);
        // other vehicles' bodies in the way off the lanes
        if let Some((l, j)) = self.body_in_way(i, feet, by_lane) {
            self.cars[i].geo_block = Some(self.cars[j].id);
            if lead.map(|x| l.gap < x.0.gap - 0.5).unwrap_or(true) {
                if debug
                    && l.gap < 3.0
                    && l.speed < 0.5
                    && self.cars[i].stopped == 0.0
                    && self.cars[i].state.speed > 0.5
                {
                    log::info!(
                        "t={:.1}: car {} stops for the body of car {} in its way ({:.1} m) off the lanes",
                        self.time,
                        self.cars[i].id,
                        self.cars[j].id,
                        l.gap
                    );
                }
                lead = Some((l, Some(j)));
            }
        }
        // Keep the walking-speed release on the same lane and at a slip road.
        // A body across a turning path still takes precedence.
        self.cars[i].ignoring = false;
        if let Some((l, Some(j))) = lead {
            if j < self.cars.len()
                && self.cars[i]
                    .ignore_lead
                    .is_some_and(|(id, until)| id == self.cars[j].id && (self.time as f64) < until)
                && (self.cars[i].geo_block != Some(self.cars[j].id)
                    || self.cars[i].state.lane == self.cars[j].state.lane
                    || self.same_motorway_joint(self.cars[i].state.lane, self.cars[j].state.lane))
            {
                self.cars[i].ignoring = l.gap < obstacles::IGNORE_CLOSE;
                lead = None;
            }
        }
        (lead, player, player_standing, max_body)
    }

    /// Parked cars: stop behind one in the lane, swerve round one at the kerb; squeeze past
    /// a bus standing half in its bay.
    fn kerb_and_squeeze(
        &mut self,
        i: usize,
        mut lead: LeadOf,
        by_lane: &ByLane,
    ) -> (LeadOf, bool, Option<Obb>, Option<f32>) {
        // parked cars: stop behind one in the middle of the lane, swerve round one at
        // the kerb (a parked car eats the right half of the lane; the passing car
        // moves left by what is missing, and back once it is past)
        let mut parked_ahead = false;
        let mut parked_box: Option<Obb> = None;
        let kerb_swerve: Option<f32>;
        let mut squeeze: Option<u64> = None;
        {
            let car = &self.cars[i];
            let st = &car.state;
            let near_way = self.way_lanes(st, 100.0);
            let (passing, drive_through) = (
                car.passing.map(|p| !p.aborted).unwrap_or(false),
                self.drive_through_parked,
            );
            let mut swerve: Option<f32> = None;
            let mut stand: Option<(f32, usize, f32, f32)> = None;
            let mut check = |along: f32, lat: f32, lane: usize, at: f32| {
                if !(-6.0..=100.0).contains(&along) {
                    return;
                }
                let a = lat.abs();
                // in the way at the side the car is on now (a car pulled out onto the
                // other half passes it)
                let blocks = if passing {
                    (lat - st.lateral_ahead(along)).abs() < car.half_width + 0.9 + 0.2
                } else {
                    a < 0.9
                };
                if blocks {
                    if along > 0.0 && !drive_through {
                        let gap = along - 2.3 - st.front;
                        if stand.map(|o| gap < o.0).unwrap_or(true) {
                            stand = Some((gap, lane, at, lat));
                        }
                    }
                } else if !passing && a < car.half_width + 0.9 + 0.15 && along < 30.0 {
                    // (only as far as the two bodies would touch: OMSI's cars keep to
                    // their paths, and moved out by a margin of our own round every car
                    // at the kerb - 2.7 m from the lane's middle - the traffic of a
                    // narrow British street lined with parked cars wove to and fro
                    // across the road instead of keeping to its lane)
                    let need = (car.half_width + 0.9 + 0.15 - a) * -lat.signum();
                    swerve = Some(
                        swerve
                            .map(|w| if w.abs() > need.abs() { w } else { need })
                            .unwrap_or(need),
                    );
                }
            };
            // (once committed to a lane change - well over, or pulling out round what
            // stands in the way - the parked cars of the lane it leaves hold it no more,
            // as the cars standing there do not, `obstacle_ahead`: counted still, the car
            // that had begun to pull out round a row of them stopped with its nose on the
            // first, and a lane change that moves on with the car never got anywhere -
            // six cars queued for good behind the parked row on the Heerstraße)
            let leaving = st
                .change
                .filter(|c| c.t > 0.4 || (c.bypass && c.wait <= 0.0))
                .map(|_| st.lane);
            for &(l, d) in &near_way {
                if Some(l) == leaving {
                    continue;
                }
                for &(s, lat) in self.parked.get(&l).map(|v| v.as_slice()).unwrap_or(&[]) {
                    check(d + s, lat, l, s);
                }
            }
            // a bus standing half in its bay: squeeze past on
            // the other side when a metre is enough, instead of queueing behind it -
            // and stay out until past its front (moving back in while still beside it
            // steered the car into the bus)
            if !passing {
                let swerving = st.lateral_target.abs() > 0.1;
                for &(l, d) in &near_way {
                    for &(j, os, lat, foreign) in
                        by_lane.get(&l).map(|v| v.as_slice()).unwrap_or(&[])
                    {
                        let o = &self.cars[j];
                        let along = d + os;
                        if foreign
                            || j == i
                            || lat.abs() < 0.5
                            || !(-(o.state.front + st.rear + 1.0)..=40.0).contains(&along)
                        {
                            continue;
                        }
                        // a bus that is about to pull away (its last seconds at the stop, the
                        // indicator on) is not started round; one the car is already going
                        // round is passed, unless the car can still stop behind it gently
                        // (only a bus at its stop stands out of the lane on purpose: a car
                        // off the middle is squeezing past something itself)
                        let standing = o.state.speed < 0.3 && o.standing_for(self.day_time) > 3.0;
                        let keep = swerving
                            && car.squeeze == Some(o.id)
                            && (o.state.speed < 2.0
                                || along
                                    < o.state.front
                                        + st.front
                                        + st.speed * st.speed / (2.0 * st.decel.max(1.0)));
                        if !standing && !keep {
                            continue;
                        }
                        let need = car.half_width + o.half_width + 0.35 - lat.abs();
                        if need > 0.0 && need <= 1.1 {
                            let w = need * -lat.signum();
                            if swerve.map(|v: f32| w.abs() > v.abs()).unwrap_or(true) {
                                swerve = Some(w);
                                squeeze = Some(o.id);
                            }
                        }
                    }
                }
            }
            if let Some((gap, pl, ps, lat)) = stand {
                // stop a little further back than behind a car that will move on
                let l = Lead {
                    gap: (gap - 2.0).max(0.0),
                    speed: 0.0,
                    acc: 0.0,
                };
                if lead.map(|x| l.gap < x.0.gap).unwrap_or(true) {
                    lead = Some((l, None));
                    parked_ahead = true;
                    // (a parked car's box, for pulling out round it)
                    let (q, h) = self.net.lanes[pl].at(ps);
                    let hr = (h as f64).to_radians();
                    let centre = q.truncate() + DVec2::new(hr.cos(), -hr.sin()) * lat as f64;
                    parked_box = Some(Obb::vehicle(centre, h as f64, 2.3, 2.3, 0.9));
                }
            }
            kerb_swerve = swerve;
        }
        if squeeze.is_some()
            && self.cars[i].squeeze.is_none()
            && self.first_passer.is_none()
            && !self.cars[i].is_bus()
        {
            self.first_passer = Some((self.cars[i].id, self.time));
        }
        self.cars[i].squeeze = squeeze;
        (lead, parked_ahead, parked_box, kerb_swerve)
    }

    /// Something standing ahead: how long it is, whether it is a queue at a stop, and how
    /// far behind it car `i` stops to be able to pull out round it later.
    fn keep_back(
        &mut self,
        i: usize,
        lead: LeadOf,
        parked_ahead: bool,
        player: Option<PlayerBox>,
        player_standing: f32,
    ) -> (bool, f32, bool, Option<f32>) {
        let standing = self.standing_obstacle(i, lead, parked_ahead, player_standing);
        // (a queue at a stop is passed as a whole)
        let (obstacle_len, at_stop) = match lead.and_then(|l| l.1) {
            Some(usize::MAX) => (
                player.map(|p| p.2 * 2.0).unwrap_or(12.0),
                player_standing > 10.0,
            ),
            Some(j) if j < self.cars.len() => {
                let (len, long) = self.standing_queue(j);
                // (an emergency vehicle goes round the cars standing aside for it as a whole)
                let aside = self.cars[j]
                    .make_way
                    .is_some_and(|w| w.from == self.cars[i].id);
                (
                    if aside {
                        len.max(self.aside_queue(j, i))
                    } else {
                        len
                    },
                    long,
                )
            }
            _ => (4.8, false),
        };
        self.cars[i].lead_info = lead.and_then(|(l, who)| {
            who.filter(|&j| j < self.cars.len())
                .map(|j| (self.cars[j].id, l.gap))
        });
        // Something that may stand for a while (a bus at its stop, the player's bus that
        // has stopped) is waited behind with room to pull out round it later: a car that
        // had stopped a metre behind the player's bus scraped its corner when it went
        // round, and no car can steer out of that.
        let may_stand = lead
            .map(|(l, who)| {
                l.speed.abs() < 0.3
                    && match who {
                        Some(usize::MAX) => player.map(|p| p.4.abs() < 0.3).unwrap_or(false),
                        Some(j) if j < self.cars.len() => self.cars[j].at_stop(),
                        _ => false,
                    }
            })
            .unwrap_or(false);
        // It stops `pass_room` short of it (the room its own steering needs to get out
        // round it), or as far back as it can without braking hard. The two metres taken
        // off the gap it keeps to such a thing were not enough: the car still crept up to
        // under three metres behind the player's bus and never got round it.
        let mut keep_back: Option<f32> = None;
        if standing || may_stand {
            if let Some((l, who)) = lead.filter(|_| !parked_ahead) {
                let car = &self.cars[i];
                let st = &car.state;
                let real = l.gap
                    + if who == Some(usize::MAX) {
                        PLAYER_BOX_MARGIN
                    } else {
                        0.0
                    };
                // (a timetable bus queueing for its own stop is not going round it)
                let queues = car
                    .next_stop()
                    .map(|(ri, ss)| {
                        ri >= st.route_index
                            && st.route_distance(&self.net, ri, ss)
                                < real + obstacle_len + st.front + 15.0
                    })
                    .unwrap_or(false);
                let want = if queues {
                    st.min_gap + 2.0
                } else {
                    car.pass_room.max(st.min_gap)
                };
                let comfortable = st.speed * st.speed / (2.0 * st.decel.max(1.0));
                let stop_gap = if real - want >= comfortable {
                    want
                } else {
                    // (a gap wanted under half a metre is the floor itself: clamp
                    // panicked with its bounds the wrong way round, #138)
                    (real - comfortable).clamp(real.min(0.5).min(want), want)
                };
                keep_back = Some(st.front + (real - stop_gap).max(0.0) + 0.6);
            }
        }
        // a pass it gave up or holds for the bus: stop where it said it would
        if let Some(p) = self.cars[i].passing.filter(|p| p.aborted || p.waits) {
            let st = &self.cars[i].state;
            let at = st.front + (p.hold - st.odometer).max(0.0) + 0.6;
            keep_back = Some(keep_back.map(|k| k.min(at)).unwrap_or(at));
        }
        (standing, obstacle_len, at_stop, keep_back)
    }

    /// The lights and the right of way at the junction ahead: (car `i`'s way ahead, where a
    /// light holds it, where it gives way).
    fn right_of_way(
        &mut self,
        i: usize,
        ts: &TickScene,
        lead: LeadOf,
        reservations: &mut ClaimBook,
    ) -> RightOfWay {
        let (by_lane, coming, walkers, dt) = (&ts.by_lane, &ts.coming, &ts.walkers, ts.dt);
        let st = &self.cars[i].state;
        let way = self.way_lanes(st, stop_reach(st.speed) + 50.0);
        // traffic lights
        let light = if self.net.lanes[self.cars[i].state.lane].kind == LaneKind::Air {
            None
        } else {
            self.light_stop_by_law(i, &way, ts)
        };
        // (an emergency vehicle crosses against it on the movement kept for it)
        let light = self.emergency_light(i, &way, light);
        // a train also stops before a block another train is in, and at the map's signals
        let light = [light, self.block_stop(i), self.signal_stop(i)]
            .into_iter()
            .flatten()
            .reduce(f32::min);
        let jammed = self.signal_routes.jammed(self.cars[i].id, self.time);
        self.cars[i].light_hold = light.is_some() && !jammed;
        let player_at_light = light.zip(lead).is_some_and(|(at, (l, who))| {
            who == Some(usize::MAX) && at - self.cars[i].state.front - l.gap < PLAYER_AT_LIGHT
        });
        self.cars[i].since_player_at_light = if player_at_light {
            0.0
        } else {
            self.cars[i].since_player_at_light + dt
        };
        self.cars[i].light_at = light;
        if light.is_some() && self.cars[i].state.speed < 0.5 {
            self.held_at_red += 1;
            if self.first_red.is_none() && self.cars[i].state.speed < 0.2 && !self.cars[i].is_bus()
            {
                self.first_red = Some((self.cars[i].id, self.time));
            }
        }
        // right of way: at every junction before the red light's line (and in the one the
        // car is in already) - skipping them all whenever some light ahead was red let a
        // car cross another's path unchecked on its way to a light further on
        let junction = if self.net.lanes[self.cars[i].state.lane].kind == LaneKind::Air {
            None
        } else {
            self.junction_ahead(&way).filter(|jn| {
                light
                    .map(|l| jn.inside || jn.lanes[0].1 < l - 0.5)
                    .unwrap_or(true)
            })
        };
        let yield_at = match &junction {
            Some(jn) => self.junctions_stop(
                i,
                jn,
                &way,
                lead.map(|l| l.0),
                by_lane,
                coming,
                reservations,
                walkers,
            ),
            None => {
                self.cars[i].exit_wait = false;
                self.cars[i].holds.clear();
                self.keep_tail_claims(i, &way);
                let old = std::mem::take(&mut self.cars[i].reserved);
                reservations.release(i, &old);
                None
            }
        };
        // what it has claimed and is through with no longer counts once its tail is off it
        self.keep_tail_claims(i, &way);
        {
            let car = &mut self.cars[i];
            car.yielding = yield_at.is_some();
            car.wait_at = yield_at;
            let st = &mut car.state;
            if yield_at.is_some() && st.speed < 0.3 {
                st.yield_time += dt;
            } else if yield_at.is_none() && st.speed > 1.0 {
                // (only once it is on its way: let go for a step and held again before it
                // has moved, a driver at a side road started his wait afresh each time, and
                // the main road's queue never saw him as waiting long)
                st.yield_time = 0.0;
            }
            // (`--follow yield`: a car that has stood for a couple of seconds giving way at
            // a junction without lights)
            if car.yielding
                && st.yield_time >= 2.0
                && st.yield_time - dt < 2.0
                && self.first_yield.is_none()
                && !car.is_bus()
                && junction
                    .as_ref()
                    .map(|j| {
                        j.lanes.iter().all(|l| {
                            self.net.lanes[l.0].traffic_light.is_none()
                                && self.net.prev[l.0]
                                    .iter()
                                    .all(|&p| self.net.lanes[p].traffic_light.is_none())
                        })
                    })
                    .unwrap_or(false)
            {
                self.first_yield = Some((car.id, self.time));
            }
        }
        (way, light, yield_at)
    }

    /// Where car `i` has to stop (distance from its origin) and what holds it: the light,
    /// the junction, the merge, what it keeps back from, people on foot, its own pulling
    /// out of a parking space, the player's bus leaving its stop.
    #[allow(clippy::too_many_arguments)]
    fn stop_points(
        &mut self,
        i: usize,
        ts: &TickScene,
        way: &[(usize, f32)],
        lead: LeadOf,
        light: Option<f32>,
        yield_at: Option<f32>,
        [merge_wait, make_way, horn_room]: [Option<f32>; 3],
        keep_back: Option<f32>,
    ) -> (Option<f32>, (&'static str, f32)) {
        let (debug, dt) = (ts.debug, ts.dt);
        let (light, yield_at, horn_room) = self.horn_room_hold(i, way, light, yield_at, horn_room);
        let for_people = if self.net.lanes[self.cars[i].state.lane].kind == LaneKind::Air {
            None
        } else {
            self.people_stop(i, way)
        };
        if let Some((at, who)) = for_people {
            let car = &self.cars[i];
            if debug && car.state.speed > 0.5 {
                log::info!(
                    "t={:.2}: car {} stops for somebody on foot {:.1} m ahead",
                    self.time,
                    car.id,
                    at - car.state.front
                );
            }
            // somebody who never moves out of the way (standing in the carriageway)
            if car.stopped >= 20.0 && car.stopped - dt < 20.0 {
                log::info!(
                    "car {} has stood 20 s for somebody on foot at ({:.1}, {:.1})",
                    car.id,
                    who.x,
                    who.y
                );
            }
        }
        let people = for_people.map(|x| x.0);
        // a car that has just left its parking space waits a moment before pulling out
        let parked_wait = (self.cars[i].pull_out > 0.0).then(|| self.cars[i].state.front + 0.1);
        // a player's bus indicating out of its stop. Once the lane change for it has begun
        // (`OMSI_AI_YIELD_OUT_CHANGE` or recklessness, as in `lateral`), holding the car here
        // would brake it in the middle of the move; otherwise it keeps back until the bus is
        // clear.
        let early_out = self.yield_out_lane_change || self.recklessness > 0.0;
        let let_out = if early_out && self.cars[i].state.change.is_some_and(|c| c.bypass) {
            None
        } else {
            (self.pulling_out.iter())
                .filter_map(|p| self.letting_out(i, p))
                .reduce(f32::min)
                .map(|g| self.cars[i].state.front + (g - 1.0).max(0.0))
        };
        // a trolleybus on the wire of the opposite direction has no current: it brakes gently to
        // a stand and stays until its poles are off that wire
        let no_current = self.cars[i].vehicle.ai_without_current().then(|| {
            let st = &self.cars[i].state;
            st.front + 0.1 + st.speed * st.speed / 3.0
        });
        let stop_at = [
            light,
            yield_at,
            merge_wait,
            keep_back,
            people,
            parked_wait,
            let_out,
            make_way,
            no_current,
            horn_room,
        ]
        .into_iter()
        .flatten()
        .reduce(f32::min);
        let mut why: (&'static str, f32) = ("", f32::MAX);
        for (name, v) in [
            ("light", light),
            ("yield", yield_at),
            ("merge", merge_wait),
            ("keep_back", keep_back),
            ("people", people),
            ("pull_out", parked_wait),
            ("let_out", let_out),
            ("emergency", make_way),
            ("no_current", no_current),
            ("horn_room", horn_room),
        ] {
            if let Some(v) = v {
                if v < why.1 {
                    why = (name, v);
                }
            }
        }
        self.cars[i].held = stop_at.is_some() || lead.map(|l| l.0.gap < 12.0).unwrap_or(false);
        (stop_at, why)
    }

    /// A timetable bus's service (its stops and its place at them); where a car parking
    /// stops beside its space (`park`, from `steer_sideways`).
    #[allow(clippy::too_many_arguments)]
    fn service_and_park(
        &mut self,
        i: usize,
        ts: &TickScene,
        way: &[(usize, f32)],
        kerb_swerve: Option<f32>,
        park: Option<f32>,
        mut stop_at: Option<f32>,
        mut why: (&'static str, f32),
    ) -> (Option<f32>, (&'static str, f32)) {
        let (debug, dt) = (ts.debug, ts.dt);
        let berth = if self.cars[i].is_bus() {
            self.berth_scene(i, ts)
        } else {
            Default::default()
        };
        let berths = &mut self.berths;
        let car = &mut self.cars[i];
        if let Some(service) = car.bus.as_mut() {
            let wanted = self.stop_wishes.as_ref().map(|(alighting, waiting)| {
                service.rung
                    || alighting.contains(&car.id)
                    || service
                        .stops
                        .front()
                        .is_some_and(|s| waiting.contains(&s.id))
            });
            let ctx = super::bus_service::Ctx {
                wanted,
                net: &self.net,
                way,
                day_time: self.day_time,
                dt,
                id: car.id,
                stopped: car.stopped,
                passing: car.passing.is_some(),
                kerb_swerve,
                debug: debug || omsi_cfg::flags::OMSI_DEBUG_PAX.is_set(),
                early_waits: self.early_waits,
                time: self.time,
                berth,
            };
            if let Some(at) = service.step(&mut car.state, &mut car.vehicle, &ctx, berths) {
                stop_at = Some(stop_at.map(|x| x.min(at)).unwrap_or(at));
                if at < why.1 {
                    why = ("service", at);
                }
            }
            service.feed_timetable(&mut car.vehicle, self.day_time);
        }
        if let Some(at) = park {
            stop_at = Some(stop_at.map(|x| x.min(at)).unwrap_or(at));
            if at < why.1 {
                why = ("park", at);
            }
        }
        (stop_at, why)
    }

    /// The end of the way: a timetable bus at the end of its trip drives on as ordinary
    /// traffic until it is out of sight; a dead end is a place to stop.
    fn end_of_way(
        &mut self,
        i: usize,
        ts: &TickScene,
        way: &[(usize, f32)],
        mut stop_at: Option<f32>,
        mut why: (&'static str, f32),
    ) -> (Option<f32>, (&'static str, f32)) {
        let (debug, kept) = (ts.debug, self.kept(i));
        // Streaming can leave a temporary end on an otherwise continuous
        // road. Let the population manager retire the car out of sight.
        let visible_end = way.last().is_some_and(|&(lane, d)| {
            let l = &self.net.lanes[lane];
            l.kind == LaneKind::Street
                && l.next.is_empty()
                && d + l.length() < 150.0
                && (!self.cars[i].is_bus() || self.cars[i].gone)
                && !self.every_eye(|v| v.clears_road_end(l.end(), 4.0))
        });
        // the end of the way: a timetable bus at the end of its trip drives on as
        // ordinary traffic until it is out of sight; a dead end is a place to stop
        {
            let car = &mut self.cars[i];
            let st = &mut car.state;
            let (last, end) = way
                .last()
                .map(|&(l, d)| (l, d + self.net.lanes[l].length()))
                .unwrap_or((st.lane, 0.0));
            let exhausted = if st.route.is_empty() {
                self.net.lanes[last].next.is_empty() || (kept && st.way_ends(&self.net))
            } else {
                st.route.last() == Some(&last)
            };
            let air = self.net.lanes[st.lane].kind == LaneKind::Air;
            if exhausted && st.change.is_none() && end < stop_reach(st.speed) {
                let service = car.bus.as_deref_mut();
                let in_service = service
                    .as_ref()
                    .map(|b| b.route_open || (b.stops.is_empty() && !b.at_stop()))
                    .unwrap_or(false);
                let stops_left = service
                    .as_ref()
                    .map(|b| !b.stops.is_empty() || b.at_stop())
                    .unwrap_or(car.police.is_some());
                let waited_out = car.stopped > ROUTE_WAIT_MAX
                    && service.as_ref().map(|b| b.route_open).unwrap_or(false);
                if waited_out && !air {
                    // it has waited long for more route where the tiles are loaded: the
                    // rest of its trip does not join what it has (a track the map does
                    // not have any more). It stood in the carriageway for good, the
                    // traffic queued behind it; now it drives on as ordinary traffic
                    // and leaves once out of sight.
                    if let Some(b) = service {
                        b.route_open = false;
                        b.stops.clear();
                    }
                    st.route.clear();
                    st.route_index = 0;
                    st.planned_next = None;
                    st.ahead.clear();
                    st.plan_next(&self.net);
                    car.gone = true;
                    log::info!(
                        "timetable bus {} waited {:.0} s for the rest of its route at ({:.0}, {:.0}): it does not join; the bus drives on and leaves",
                        car.id,
                        car.stopped,
                        car.vehicle.position.x,
                        car.vehicle.position.y
                    );
                } else if !st.route.is_empty() && in_service && !air && !car.gone {
                    // the end of the route it has: where the loaded tiles end, it waits
                    // for more route (or to be taken off out of sight); at the end of its
                    // trip, it stops there and waits for the timetable
                    let at = end - 0.5;
                    stop_at = Some(stop_at.map(|x| x.min(at)).unwrap_or(at));
                    if at < why.1 {
                        why = ("end", at);
                    }
                    let b = service.unwrap();
                    if !b.route_open && st.speed < 0.3 && !b.trip_done() {
                        b.phase = Phase::TripDone;
                        b.phase_t = 0.0;
                        if debug {
                            log::info!(
                                "t={:.1}: timetable bus {} at the end of its trip",
                                self.time,
                                car.id
                            );
                        }
                    }
                } else if !st.route.is_empty() && !stops_left {
                    st.route.clear();
                    st.route_index = 0;
                    st.planned_next = None;
                    st.ahead.clear();
                    st.plan_next(&self.net);
                    car.gone = true;
                    if debug {
                        log::info!(
                            "t={:.1}: car {} finished its trip, drives on until out of sight",
                            self.time,
                            car.id
                        );
                    }
                } else if st.route.is_empty() && (kept || visible_end) && !air {
                    if !kept {
                        car.gone = true;
                    }
                    let at = end - 0.5;
                    stop_at = Some(stop_at.map(|x| x.min(at)).unwrap_or(at));
                    if at < why.1 {
                        why = ("end", at);
                    }
                } else if st.route.is_empty() {
                    // An unseen exit needs no brake. Aircraft also fly on.
                    car.gone = true;
                }
            }
        }
        (stop_at, why)
    }

    /// Car `i` drives: what it waited for, its speed, and its frame for the body and the
    /// scripts (None: it ran out of road).
    #[allow(clippy::too_many_arguments)]
    fn drive_car(
        &mut self,
        i: usize,
        ts: &TickScene,
        lead: LeadOf,
        stop_at: Option<f32>,
        why: (&'static str, f32),
        light: Option<f32>,
        yield_at: Option<f32>,
        merge_wait: Option<f32>,
    ) -> Option<AiFrame> {
        let (debug, dt) = (ts.debug, ts.dt);
        let kept = self.kept(i);
        let start_reverse = self.may_start_reverse(i, ts, lead, stop_at, why);
        let lead_id = lead
            .and_then(|l| l.1)
            .filter(|&j| j < self.cars.len())
            .map(|j| self.cars[j].id);
        let priority_warning = self.priority_warning(i, lead.map(|l| l.0));
        // (behind the player's bus, a LAN player's or another vehicle of the traffic: in
        // line, see `gives_up`; a parked car ahead is no queue)
        let in_line = lead
            .and_then(|l| l.1)
            .is_some_and(|j| j == usize::MAX || j < self.cars.len());
        let car = &mut self.cars[i];
        car.lead_car = lead_id;
        if car.state.speed.abs() < 0.1 && !car.at_stop() {
            car.stand(dt);
        } else {
            car.stopped = 0.0;
        }
        if car.state.speed.abs() < 1.0 && !car.at_stop() {
            car.crawl += dt;
        } else {
            car.crawl = 0.0;
        }
        if (car.state.odometer - car.progress.0).abs() > 2.0 || car.at_stop() {
            car.progress = (car.state.odometer, 0.0);
        } else {
            car.progress.1 += dt;
        }
        let stood = car.stopped.max(car.progress.1);
        // a random car that has stood for long has given up: it leaves as soon as nobody
        // sees it. Omsi.exe deletes random traffic after 200 s standing (FUN_007d9128,
        // inst+0x870 > 200); taken off after a minute, the cars waiting at a side road's
        // line for a gap in a busy main road were taken away one after the other (their
        // giving way flickers off for a step as the gap is weighed again), Grundorf.
        // (a train waits at a loop or a signal as long as it must: taken off only when it
        // waits there for good)
        let bus = car.is_bus();
        let waits = car.is_rail() && !self.signal_routes.jammed(car.id, self.time);
        if !car.gone
            && !kept
            && !waits
            && gives_up(stood, bus, car.trip_done(), in_line, car.light_hold)
        {
            car.gone = true;
            if let Some(s) = self.stats.as_mut() {
                s.window.gave_up += 1;
            }
            if bus {
                log::info!(
                    "t={:.1}: timetable bus {} stood for {:.0} s at ({:.0}, {:.0}) ({}): taken off once out of sight",
                    self.time,
                    car.id,
                    stood,
                    car.vehicle.position.x,
                    car.vehicle.position.y,
                    car.why.0
                );
            } else if debug {
                log::info!(
                    "t={:.1}: car {} stood for {:.0} s: taken off once out of sight",
                    self.time,
                    car.id,
                    stood
                );
            }
        }
        let lane_before = car.state.lane;
        let lead_now = lead.map(|l| l.0);
        car.why = match (why.1 < f32::MAX, lead_now) {
            (_, Some(l)) if l.gap + car.state.front < why.1 => (
                match lead.and_then(|l| l.1) {
                    Some(usize::MAX) => "player",
                    Some(_) => "lead",
                    None => "parked",
                },
                l.gap,
            ),
            (true, _) => (why.0, why.1 - car.state.front),
            _ => ("", 0.0),
        };
        // whom it stands for (the waits-for graph of `stats`)
        car.waits_on = match car.why.0 {
            "lead" | "keep_back" => lead_id,
            "player" => Some(stats::WAITS_ON_PLAYER),
            "yield" => car.yield_to,
            _ => None,
        };
        super::reversing::maybe_begin_reverse(car, start_reverse);
        super::reversing::ease_fresh_car(&self.net, car, dt, lead_now, stop_at);
        car.state.accel_cap = car.creep_cap();
        let (speed_before, lane_now, s_now) = (car.state.speed, car.state.lane, car.state.s);
        if debug && car.stopped > 30.0 {
            car.holding = Some(format!(
                "lead {:?} (car {:?}), stop {:?} (light {:?}, junction {:?}, merge {:?}), bus {:?}, lane {} s {:.1} of {:.1}, next {:?}, lateral {:.2}, stops {:?}",
                lead_now,
                lead_id,
                stop_at.map(|x| x - car.state.front),
                light,
                yield_at,
                merge_wait,
                car.bus.as_ref().map(|b| (b.phase, b.phase_t as i32)),
                car.state.lane,
                car.state.s,
                self.net.lanes[car.state.lane].length(),
                car.state.planned_next,
                car.state.lateral,
                car.next_stop()
            ));
            if car.stopped - dt <= 30.0 {
                log::info!(
                    "t={:.1}: car {} ({}) has stood for 30 s at ({:.0}, {:.0}): {}",
                    self.time,
                    car.id,
                    car.vehicle.ty.def.type_name,
                    car.vehicle.position.x,
                    car.vehicle.position.y,
                    car.holding.as_deref().unwrap_or("-")
                );
            }
        }
        if omsi_cfg::flags::OMSI_DEBUG_CAR.parse::<u64>() == Some(car.id) {
            let up: Vec<usize> = car.state.upcoming().take(4).collect();
            log::info!(
                "t={:.2} car {}: v {:.2} lane {} s {:.1}/{:.1} upcoming {:?} bend {:.2} desired {:.2} lead {:?} stop {:?} why {:?}",
                self.time,
                car.id,
                car.state.speed,
                car.state.lane,
                car.state.s,
                self.net.lanes[car.state.lane].length(),
                up,
                car.state.curve_speed(&self.net),
                car.state.desired_accel(&self.net, lead_now, stop_at),
                lead_now.map(|l| l.gap),
                stop_at.map(|x| x - car.state.front),
                car.why
            );
        }
        let drives = car.state.drive(&self.net, dt, lead_now, stop_at);
        if !drives
            && (kept
                || (car.gone
                    && car.state.route.is_empty()
                    && self.net.lanes[car.state.lane].kind == LaneKind::Street
                    && why.0 == "end"))
        {
            car.stand_at_road_end(&self.net);
        } else if !drives {
            if debug {
                // (where, and the nearest lane start beyond the end: a network gap the map's
                // paths do not close shows here)
                let lane = &self.net.lanes[car.state.lane];
                let end = lane.end();
                let near = (0..self.net.lanes.len())
                    .filter(|&l| l != car.state.lane && self.net.lanes[l].kind == lane.kind)
                    .map(|l| (l, (self.net.lanes[l].start() - end).length()))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                log::info!(
                    "t={:.1}: car {} ran out of road at {:.1} m/s on lane {} ending at ({:.1}, {:.1}, {:.1}) heading {:.0}: taken off (nearest lane start {:?}, next {:?}, route {}, pool {:?}, type {})",
                    self.time,
                    car.id,
                    car.state.speed,
                    car.state.lane,
                    end.x,
                    end.y,
                    end.z,
                    lane.headings.last().copied().unwrap_or(0.0),
                    near.map(|(l, d)| (
                        l,
                        d,
                        self.net.lanes[l].headings.first().copied().unwrap_or(0.0),
                        self.net.lanes[l].start().z
                    )),
                    lane.next
                        .iter()
                        .map(|&n| (n, self.net.lanes[n].no_cars, self.net.lanes[n].density))
                        .collect::<Vec<_>>(),
                    car.state.route.len(),
                    car.state.traffic_pool.as_ref().map(|p| p.0),
                    car.state.veh_type
                );
            }
            return None;
        }
        if debug && (car.state.acc < -4.5 || car.state.emergency_began) {
            // hard braking is for emergencies: say what asked for it (and if the emergency channel did)
            let who = match lead.and_then(|l| l.1) {
                Some(usize::MAX) => "the player".to_string(),
                Some(_) => format!("car {}", lead_id.unwrap_or(0)),
                None if lead.is_some() => "a parked car".to_string(),
                None => "-".to_string(),
            };
            log::info!(
                "t={:.2}: car {} brakes {:.1} m/s²{} at {:.1} m/s on lane {lane_now} s {s_now:.2} (len {:.1}): lead {:?} ({who}), stop {:?} (light {:?}, junction {:?}, merge {:?})",
                self.time,
                car.id,
                car.state.acc,
                if car.state.emergency {
                    " (emergency)"
                } else {
                    ""
                },
                speed_before,
                self.net.lanes[lane_now].length(),
                lead_now,
                stop_at.map(|x| x - car.state.front),
                light.map(|x| x - car.state.front),
                yield_at.map(|x| x - car.state.front),
                merge_wait
            );
        }
        if car.state.lane != lane_before
            && self.first_turner.is_none()
            && !car.is_bus()
            && self.net.lanes[car.state.lane].turn != 0
        {
            self.first_turner = Some((car.id, self.time));
        }
        super::signals::update_blinker(car, &self.net, self.recklessness);
        if omsi_cfg::flags::OMSI_DEBUG_DOORS.is_set()
            && car.is_bus()
            && (self.time * 2.0).floor() != ((self.time - dt) * 2.0).floor()
        {
            let v = &car.vehicle;
            let g = |n: &str| v.var(n).map(|x| format!("{x:.2}")).unwrap_or("-".into());
            let st = g("AI_Scheduled_AtStation");
            if st != "0.00" || car.bus.as_ref().is_some_and(|b| b.at_stop()) {
                log::info!(
                    "doors t={:.1} car {} {} phase {:?} speed {:.1}: AtStation {st} door {} {} {} {} target {} {} {} halte {} timer {}",
                    self.time,
                    car.id,
                    v.ty.def.type_name,
                    car.bus.as_ref().map(|b| b.phase),
                    car.state.speed,
                    g("door_0"),
                    g("door_1"),
                    g("door_2"),
                    g("door_3"),
                    g("doorTarget_0"),
                    g("doorTarget_1"),
                    g("doorTarget_2"),
                    g("bremse_halte_sw"),
                    g("door_AI_timer")
                );
            }
        }
        // Full drivetrain scripts read the ordinary pedals even under AI control. Leaving
        // them at zero keeps fuel injection and the loaded engine sounds at idle.
        let (throttle, brake) = model::script_pedals(&car.state);
        car.vehicle.set_controls(crate::Controls {
            throttle,
            brake,
            ..Default::default()
        });
        // An emergency vehicle on an active drive is told `TrafficPriorityWarningNeeded`
        // (`priority_warning`) while it crosses against a red light or has a vehicle in its
        // way close ahead: its script sounds the siren or the horn on it.
        Some(AiFrame {
            speed: car.state.signed_speed(),
            odometer: car.state.odometer,
            steer_deg: 0.0,
            blinker: car.state.blinker,
            brake: car.state.braking,
            lights: self.night,
            high_beam: self.greeting_flash.lit(car.id),
            at_station: car.at_station() as i32,
            at_station_side: car.at_station_side(),
            // (the police sound it all the way to an accident)
            priority_warning: priority_warning || self.police.drives_to_call(car.id),
            engine_off: car
                .bus
                .as_ref()
                .is_some_and(|b| !b.engine_running(self.day_time)),
        })
    }

    /// The bodies and the scripts of the AI vehicles: on the frame's own thread while they
    /// are little work, shared with the workers when there is more.
    fn step_bodies(&mut self, dt: f32, frames: &mut [Option<AiFrame>]) {
        // Each car follows its own way and its OMSI script is its own little machine reading
        // only its own state, so the cars may run in any order and on any thread: the same
        // step comes out either way. With thirty cars and a dozen timetable buses they were
        // the largest single cost of a frame - but most of that was the frame's thread
        // waiting for the workers: handed the whole step, it slept until every one of them
        // had woken, taken its jobs and finished, which on a busy machine was milliseconds
        // for a step of a few tenths of a millisecond of work (see `omsi_cfg::par`).
        let net = &self.net;
        let trolley_wires = self.trolley_wires.as_ref();
        let profile = omsi_cfg::flags::OMSI_PROFILE.is_set();
        let mut work: Vec<BodyWork> = self
            .cars
            .iter_mut()
            .zip(frames.iter_mut())
            .filter_map(|(c, f)| {
                let f = f.as_mut()?;
                if let Some(wires) = trolley_wires.filter(|_| c.vehicle.supports_ai_trolley()) {
                    super::trolley_route::follow(c, wires, net);
                }
                Some((
                    &mut c.state,
                    &mut c.body,
                    &mut c.vehicle,
                    f,
                    &mut c.rail_trail,
                    &mut c.ai_secs,
                    &mut c.guard,
                    &mut c.script_owed,
                ))
            })
            .collect();
        // (the slowest first, by what each took the step before: the last ones taken are
        // short, so nobody waits long for whoever holds one)
        work.sort_by(|a, b| b.5.total_cmp(a.5));
        let total: f32 = work.iter().map(|w| *w.5).sum();
        let scripts = self.step_scripts;
        // (a step without the scripts is the bodies alone, a small part of what the cars
        // took when their scripts ran: the workers are woken for it only when even that
        // share is worth it)
        let share = if scripts { 1.0 } else { 0.2 };
        let helpers = omsi_cfg::par::helpers_for(total as f64 * share, BODY_SECS_PER_HELPER);
        omsi_cfg::par::frame_each(&mut work, helpers, |w| {
            step_body(net, dt, scripts, profile, w)
        });
    }
}

mod diagnostics;
