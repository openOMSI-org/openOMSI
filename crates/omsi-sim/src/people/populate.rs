//! Filling the map: the bus stops near the player as Omsi.exe sets them up, the people
//! waiting there and the strollers on the pavements.

use super::*;

impl PeopleSim {
    pub fn clear_waiting(&mut self) -> usize {
        let waiting = |p: &Person| {
            p.puppet.is_none()
                && !p.remote
                && matches!(p.place, Place::Ground)
                && matches!(&p.state, State::Pax(x) if x.inside.is_none() && x.bus.is_none() && matches!(x.task, Task::WaitingForBus | Task::WalkingToBusstop))
        };
        let mut gone = 0;
        for i in (0..self.people.len()).rev() {
            if waiting(&self.people[i]) {
                self.release(i);
                let p = self.people.swap_remove(i);
                self.retire(&p);
                gone += 1;
            }
        }
        gone
    }

    /// Put people at the bus stops near `center`: at the start everywhere, later only at
    /// stops out of sight (the others fill with people walking up).
    pub fn populate(&mut self, world: &dyn World, center: DVec3) {
        if self.avatar_only {
            return;
        }
        // whoever stands under the surface there (its tile's pavements and roads came
        // after them), or anyone standing still off it: onto it
        let waiting: Vec<bool> = (0..self.people.len())
            .map(|i| self.waiting_height(i).is_some())
            .collect();
        for (p, waiting) in self.people.iter_mut().zip(waiting) {
            if matches!(p.place, Place::Ground) && !waiting {
                if let Some(z) = world.walk_height_near(p.position.x, p.position.y, p.position.z) {
                    let d = z - p.position.z;
                    let still = p.vel.length() < 0.05;
                    let drop = match p.state {
                        State::Strolling(_) => walk::PATH_DROP,
                        _ => 3.0,
                    };
                    if d < 3.0 && -d < drop && (d > 0.02 || (still && d.abs() > 0.02)) {
                        p.position.z = z;
                    }
                }
            }
        }
        self.populate_with(world, None, center);
    }

    pub fn populate_with(&mut self, world: &dyn World, net: Option<&Network>, center: DVec3) {
        self.center = center;
        // (the stops set up already are passed over before anything is asked of the ground
        // or copied: once the map round the player is up, every call came here for none)
        let list: Vec<(i64, DVec3, f64, String)> = world
            .bus_stops()
            .iter()
            .filter(|s| {
                !self.stops.contains_key(&s.0) && (s.1 - center).length() < STOP_RANGE + 100.0
            })
            .map(|s| (s.0, s.1, s.2, s.3.clone()))
            .collect();
        for (id, pos, rot, name) in list {
            // only once the ground under the stop is there
            if self.stops.contains_key(&id) || world.walk_height(pos.x, pos.y).is_none() {
                continue;
            }
            let st = self.build_pax_stop(world, net, id, pos, rot, &name);
            self.stops.insert(id, st);
        }
        self.started = true;
    }

    /// A stop as Omsi.exe sets it up (sub_620058, sub_620c0c, sub_61c604): its waiting
    /// places are the `[passpos]` of every object near it - within 10 m to the platform's
    /// side and from 10 m behind to the stop's length ahead of it -, the gather point a
    /// metre to the kerb and a metre ahead, the destinations of the trips leaving it.
    pub fn build_pax_stop(
        &mut self,
        world: &dyn World,
        net: Option<&Network>,
        id: i64,
        pos: DVec3,
        heading: f64,
        name: &str,
    ) -> PaxStop {
        let length = world.stop_length(id);
        let side = world.stop_side(id).round().clamp(0.0, 255.0) as u8;
        let left = LEFT_HAND.load(std::sync::atomic::Ordering::Relaxed);
        let (xmax, xmin) = (
            if (side == 1) != left { 0.0 } else { 10.0 },
            if (side == 0) != left { 0.0 } else { -10.0 },
        );
        let h = heading.to_radians();
        let mut spots: Vec<WaitSpot> = Vec::new();
        for w in world.waiting_places() {
            // (sub_7f0db8 / sub_7f0d3c: the stop less the object)
            let v = pos - w.origin;
            // (Omsi.exe looks at every object of the stop's tile and the ones round it; the
            // region below reaches the stop's length ahead, which a long bus station stop
            // takes past 40 m)
            if v.length() > 40.0_f64.max(length as f64 + 15.0) {
                continue;
            }
            // (0x7efb08 with -heading: in the stop's frame)
            let lat = h.cos() * v.x - h.sin() * v.y;
            let along = h.cos() * v.y + h.sin() * v.x;
            if !(-along < 10.0 && -along > -(length as f64).max(10.0) && -lat < xmax && -lat > xmin)
            {
                if debug_pax() && v.length() < 30.0 {
                    log::info!(
                        "stop {id}: object {} (waiting place {:?}) not the stop's: across {:.1}, along {:.1}",
                        w.object,
                        w.pos,
                        -lat,
                        -along
                    );
                }
                continue;
            }
            spots.push(WaitSpot {
                pos: w.pos,
                face: w.face,
                height: w.height,
            });
        }
        // the gather point (+0x48): (1, 0, 1) or (-1, 0, 1) through the stop's turn
        let x = if (side == 1) == left { 1.0 } else { -1.0 };
        let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
        let g = pos.truncate() + right * x + fwd * 1.0;
        let gather = DVec3::new(g.x, g.y, pos.z);
        let lane = net
            .and_then(|n| self.ped.as_ref().and_then(|pn| pn.nearest(n, pos, 12.0)))
            .map(|(l, s, _)| (l, s));
        let (enter_max, enter_min) = world.stop_enter(id);
        let (lines, dests) = self.stop_lines(world, id);
        if debug_pax() {
            log::info!(
                "stop {id} '{name}' at ({:.1}, {:.1}, {:.2}) heading {heading:.0}: {} waiting places, length {length}, side {side}, destinations {dests:?}",
                pos.x,
                pos.y,
                pos.z,
                spots.len(),
            );
        }
        let n = spots.len();
        PaxStop {
            name: name.to_string(),
            alias: self.stop_alias(id),
            pos,
            heading,
            side,
            gather,
            spots,
            taken: vec![false; n],
            enter_max,
            enter_min,
            length,
            lane,
            was_near: false,
            near: false,
            out_of_reach: 0.0,
            clock_ms: 0.0,
            want: 0,
            factor: 1.0,
            buses: Vec::new(),
            dests,
            lines,
        }
    }

    /// What the timetable calls stop `id` - its id when the timetable does not know it, as the
    /// targets then do.
    fn stop_alias(&self, id: i64) -> String {
        match &self.stop_names {
            Some(n) => n.get(&id).cloned().unwrap_or_else(|| id.to_string()),
            None => String::new(),
        }
    }

    /// The timetable's targets, which came after the stops round the player were set up (a duty
    /// picked in the game, in a session without a timetable): those stops get their lines, and
    /// the people already waiting there somewhere to go.
    pub fn set_stop_targets(
        &mut self,
        world: &dyn World,
        targets: HashMap<i64, Vec<(String, HashSet<String>)>>,
        objects: HashMap<i64, HashMap<String, Vec<i64>>>,
    ) {
        self.stop_targets = Some(targets);
        self.stop_target_objects = Some(objects);
        let ids: Vec<i64> = self.stops.keys().copied().collect();
        for id in ids {
            let (lines, dests) = self.stop_lines(world, id);
            let alias = self.stop_alias(id);
            let s = self.stops.get_mut(&id).unwrap();
            (s.lines, s.dests, s.alias) = (lines, dests, alias);
        }
        for i in 0..self.people.len() {
            let State::Pax(x) = &self.people[i].state else {
                continue;
            };
            let (Some(id), None, None) = (x.stop, &x.dest, x.inside) else {
                continue;
            };
            let (dest, line) = self.draw_dest(id);
            if let State::Pax(x) = &mut self.people[i].state {
                (x.dest, x.line) = (dest, line);
            }
        }
    }

    /// The lines of stop `id` and the weights of its destinations.
    fn stop_lines(
        &self,
        world: &dyn World,
        id: i64,
    ) -> (Vec<(String, HashSet<String>)>, Vec<(String, f32)>) {
        // the destinations: the stops the trips from here go on to, as likely as people
        // get off there; each with the termini of the buses that go there
        let lines: Vec<(String, HashSet<String>)> = self
            .stop_targets
            .as_ref()
            .and_then(|m| m.get(&id))
            .cloned()
            .unwrap_or_default();
        // (the weight of the stations the trips from here reach - by their objects, as
        // Omsi.exe takes it from the trip's station record. Looked up by the label among the
        // stops placed so far, every stop on a tile not loaded yet - and every one whose
        // label is not its timetable name - weighed 0.5 whatever its cube said: people got
        // off in numbers where the cube says nobody does, and fewer where many do, #1583)
        let targets = self.stop_target_objects.as_ref().and_then(|m| m.get(&id));
        let weights: Vec<f32> = lines
            .iter()
            .map(|(n, _)| {
                let objects = targets.and_then(|t| t.get(n)).filter(|o| !o.is_empty());
                match objects {
                    Some(o) => o
                        .iter()
                        .map(|k| world.stop_exit_weight(*k))
                        .fold(0.0, f32::max),
                    None => world
                        .bus_stops()
                        .iter()
                        .find(|s| s.3.trim() == n.trim())
                        .map(|s| world.stop_exit_weight(s.0))
                        .unwrap_or(0.5),
                }
            })
            .collect();
        let total: f32 = weights.iter().sum();
        let dests: Vec<(String, f32)> = if total > 0.0 {
            lines
                .iter()
                .zip(&weights)
                .map(|((n, _), w)| (n.clone(), w / total))
                .collect()
        } else {
            Vec::new()
        };
        (lines, dests)
    }

    /// Whether the stops fill by their own numbers rather than by the timetable's trips:
    /// out on a free drive, or on a duty whose timetable has no trip due anywhere (#3841).
    /// A player who turned that off in the settings keeps the timetable rule in either case.
    pub(super) fn stops_fill_by_numbers(&self) -> bool {
        let working = self.duty.is_some()
            && self
                .due_dests
                .as_ref()
                .is_some_and(|d| !d.visits.is_empty());
        self.free_drive_fill.fills(working)
    }

    /// The stops near the player fill with people (sub_61bf94, every frame): a stop coming
    /// into range gets its people at once - its pass_enter mean times its own random factor
    /// times the passenger density (times the share its due trips ask for), at most one per
    /// waiting place. One in range that has fewer than that 10..15 s after it last had them
    /// all gets one more each frame until it has (0x61bd44 adds one, and only a stop at its
    /// number starts its clock again). The people who boarded a bus still count for the stop
    /// while that bus is within 60 m (0x62d75b), and once it has left the stop its trip asks
    /// for nobody there any more (0x61a068, `DueTrips`): the stop does not fill again for the
    /// bus standing at it, nor for the one that has just left. A stop going out of range
    /// loses the people waiting there.
    pub fn stops_tick(&mut self, dt: f32, world: &dyn World) {
        if self.mirror || self.avatar_only {
            return;
        }
        let mut ids: Vec<i64> = self.stops.keys().copied().collect();
        ids.sort_unstable();
        let forced = omsi_cfg::flags::OMSI_PAX_WAITING.parse::<usize>();
        // the people handed over to another player's bus stop counting once it has left
        // their stop (or the session)
        if !self.handed.is_empty() {
            let mut handed = std::mem::take(&mut self.handed);
            handed.retain(|(stop, bus)| {
                let at = remote_bus_player(*bus).and_then(|p| self.remote_place(p));
                self.stops
                    .get(stop)
                    .zip(at)
                    .is_some_and(|(s, (pos, _))| (pos - s.pos).length() < 60.0)
            });
            self.handed = handed;
        }
        // who belongs to each stop, counted once for all of them (a person counted per stop
        // and frame was stops x people every frame). Exact through the loop: a stop's own
        // spawns and departures change its count only, and it is read before them.
        let mut counts: HashMap<i64, usize> = HashMap::with_capacity(ids.len());
        let mut event_counts: HashMap<i64, usize> = HashMap::with_capacity(ids.len());
        for p in &self.people {
            if let State::Pax(x) = &p.state {
                if let Some(s) = x.stop {
                    *counts.entry(s).or_default() += 1;
                    if x.event_stop == Some(s) {
                        *event_counts.entry(s).or_default() += 1;
                    }
                }
            }
        }
        for h in &self.handed {
            *counts.entry(h.0).or_default() += 1;
        }
        let mut asks: Vec<stop_share::Asks> = Vec::new();
        let mut fill: HashMap<i64, bool> = HashMap::new();
        for id in ids {
            // (a stop near a player stays near until no player has been within reach of it
            // for `FAR_AFTER`, a little further out than where it became near: going far
            // takes its waiting people away and coming near puts new ones out, so a player
            // on the edge of the range, or a LAN player's place missing for a frame or two
            // between their updates, had the people of a stop taken away and put out
            // again and again, #4135)
            let (near, out_of_reach) = {
                let s = &self.stops[&id];
                let reach = if s.near {
                    STOP_RANGE + STOP_RANGE_KEEP
                } else {
                    STOP_RANGE
                };
                let within = self.anchors().any(|c| (s.pos - c).length() < reach);
                let out = if within { 0.0 } else { s.out_of_reach + dt };
                (within || (s.near && out < FAR_AFTER), out)
            };
            let changed = {
                let s = self.stops.get_mut(&id).unwrap();
                s.was_near = s.near;
                s.near = near;
                s.out_of_reach = if near { out_of_reach } else { 0.0 };
                s.was_near != s.near
            };
            if !near {
                if changed {
                    // (sub_61be80) the people waiting there go
                    let mut returned = 0usize;
                    for i in (0..self.people.len()).rev() {
                        let here = matches!(&self.people[i].state, State::Pax(p) if p.stop == Some(id) && p.inside.is_none() && matches!(p.task, Task::WaitingForBus | Task::WalkingToBusstop));
                        if here {
                            self.release(i);
                            let p = self.people.swap_remove(i);
                            self.retire(&p);
                            if self.demand.on {
                                self.demand.drop_waiter(p.id);
                                returned += 1;
                            }
                        }
                    }
                    if self.demand.on && returned > 0 {
                        let s = &self.stops[&id];
                        let mean = demand::stop_mean(s.enter_max, s.enter_min);
                        self.demand
                            .return_waiting(id, returned, demand::max_backlog(mean));
                    }
                    for t in self.stops.get_mut(&id).unwrap().taken.iter_mut() {
                        *t = false;
                    }
                }
                continue;
            }
            if changed {
                let r = self.rand_f() as f32;
                let s = self.stops.get_mut(&id).unwrap();
                let mean = (s.enter_max + s.enter_min) / 2.0;
                let k = if s.enter_max == 0.0 {
                    0.0
                } else if mean == 0.0 {
                    (s.enter_max - s.enter_min) / (s.enter_max * 2.0)
                } else {
                    (s.enter_max - s.enter_min) / (mean * 2.0)
                };
                s.factor = (r * 2.0 - 1.0) * k + 1.0;
            }
            let count = counts.get(&id).copied().unwrap_or(0);
            debug_assert_eq!(
                count,
                self.people
                    .iter()
                    .filter(|p| matches!(&p.state, State::Pax(x) if x.stop == Some(id)))
                    .count()
                    + self.handed.iter().filter(|h| h.0 == id).count()
            );
            let event_waiting = event_counts.get(&id).copied().unwrap_or(0);
            let want = {
                let s = &self.stops[&id];
                let mean = (s.enter_max + s.enter_min) / 2.0;
                // (0x61bf94: with a timetable, times the share of the trips due there - at a
                // stop no trip leaves from, nobody)
                let none_due = self
                    .due_dests
                    .as_ref()
                    .is_some_and(|d| d.get(&id).is_none_or(|set| set.is_empty()));
                // (in free drive the stops fill by their own numbers: nobody is working the
                // timetable, so nothing is "due" anywhere, #2712)
                let free = self.stops_fill_by_numbers();
                let dynamic = self.demand.on;
                let served = super::free_drive::stop_served(
                    self.stop_targets.is_some(),
                    free,
                    !s.lines.is_empty(),
                    dynamic || !none_due,
                );
                let share = match &self.due_dests {
                    Some(d) if self.stop_targets.is_some() && !free && !dynamic => d.share_of(id),
                    _ => 1.0,
                };
                let w = if dynamic {
                    let event_extra = match served > 0.0 {
                        true => self.events.crowd(s, self.time_of_day, event_waiting),
                        false => 0,
                    };
                    if served > 0.0 {
                        count + self.demand.ready(id) + event_extra
                    } else {
                        0
                    }
                } else {
                    let density = if self.players_only {
                        self.focused_density()
                    } else {
                        self.density.max(0.0)
                    };
                    let day = if self.varied_days {
                        let hour = (self.time_of_day / 3600.0) as f32;
                        self.mood.passengers(self.wet) * self.today.passengers(hour)
                    } else {
                        1.0
                    };
                    let base = (density * day * mean * s.factor * served * share)
                        .round()
                        .max(0.0) as usize;
                    match served * share > 0.0 {
                        true => base + self.events.crowd(s, self.time_of_day, event_waiting),
                        false => base,
                    }
                };
                forced.unwrap_or(w).min(s.spots.len())
            };
            let pos = self.stops[&id].pos;
            let distance = self.anchors().map(|c| (pos - c).length());
            let distance = distance.fold(f64::INFINITY, f64::min);
            asks.push(stop_share::Asks {
                id,
                distance,
                count,
                want,
            });
            let s = self.stops.get_mut(&id).unwrap();
            s.want = want;
            s.clock_ms += dt * 1000.0;
            if !changed {
                let r = self.rand_f() as f32;
                let s = &self.stops[&id];
                let ready = self.demand.on
                    && count < s.spots.len()
                    && (self.demand.ready(id) > 0 || forced.is_some());
                // (a crowd comes together)
                let more = self.events.crowd(s, self.time_of_day, 0);
                let crowd = more > 0 && more + event_waiting > 4;
                let wait = if crowd { 1000.0 } else { r * 5000.0 + 10000.0 };
                if !ready && s.clock_ms <= wait {
                    continue;
                }
            }
            fill.insert(id, changed);
        }
        if fill.is_empty() {
            return;
        }
        let shares = self.share_stops(&mut asks);
        for ask in asks {
            let id = ask.id;
            let Some(&changed) = fill.get(&id) else {
                continue;
            };
            let share = shares[&id];
            while counts.get(&id).copied().unwrap_or(0) < share {
                if !self.room_at_stop(&shares, &mut counts)
                    || self.spawn_waiting(world, id).is_none()
                {
                    break;
                }
                if self.demand.on && forced.is_none() {
                    self.demand.take_one(id);
                }
                *counts.entry(id).or_default() += 1;
                if !changed {
                    break;
                }
            }
            // (0x61bf94: the clock starts again only at exactly the stop's number - short of
            // it, the next frame adds another one)
            if counts.get(&id).copied().unwrap_or(0) == share {
                self.stops.get_mut(&id).unwrap().clock_ms = 0.0;
            }
        }
    }

    /// A destination drawn from stop `id`'s (sub_61baa8): by weight; none when the weights
    /// leave the draw over. Also the stop's line record it matched.
    pub fn draw_dest(&mut self, id: i64) -> (Option<String>, Option<usize>) {
        let mut r = self.rand_f() as f32;
        let mut dest: Option<String> = None;
        let Some(stop) = self.stops.get(&id) else {
            return (None, None);
        };
        // (of the trips due here soon, `due_dests`; their weights made a whole again)
        let free = self.stops_fill_by_numbers() || self.demand.on;
        let due = if free {
            None
        } else {
            self.due_dests.as_ref().map(|d| d.get(&id))
        };
        let dests: Vec<(&String, f32)> = match due {
            Some(set) => {
                let kept: Vec<(&String, f32)> = stop
                    .dests
                    .iter()
                    .filter(|(n, _)| set.is_some_and(|s| s.contains(n.trim())))
                    .map(|(n, w)| (n, *w))
                    .collect();
                let total: f32 = kept.iter().map(|k| k.1).sum();
                if total <= 0.0 {
                    return (None, None);
                }
                // (the share that drew no destination stays the stop's own: those people go
                // nowhere by bus, as before)
                let all: f32 = stop.dests.iter().map(|d| d.1).sum();
                kept.into_iter()
                    .map(|(n, w)| (n, w / total * all))
                    .collect()
            }
            None => stop.dests.iter().map(|(n, w)| (n, *w)).collect(),
        };
        // (before an event most ride there)
        if r < 0.6
            && let Some(to) = self.events.draws(&dests, self.time_of_day)
        {
            let line = stop.lines.iter().position(|(n, _)| n.trim() == to.trim());
            return (Some(to), line);
        }
        for (n, w) in dests {
            if r <= 0.0 {
                break;
            }
            r -= w;
            if r <= 0.0 {
                dest = Some(n.clone());
            }
        }
        let line = dest
            .as_ref()
            .and_then(|d| stop.lines.iter().position(|(n, _)| n.trim() == d.trim()));
        (dest, line)
    }

    /// A person put at a free waiting place of stop `id` (sub_626044) with a destination
    /// drawn from the stop's (sub_61baa8); they settle there as task 6 does.
    pub fn spawn_waiting(&mut self, world: &dyn World, id: i64) -> Option<usize> {
        self.spawn_waiting_as(world, id, None)
    }

    /// The same with the figure and the destination given, if they are.
    pub(super) fn spawn_waiting_as(
        &mut self,
        world: &dyn World,
        id: i64,
        given: Option<(usize, &str)>,
    ) -> Option<usize> {
        if self.stops.get(&id)?.taken.iter().all(|t| *t) || !self.pool_room() {
            return None;
        }
        let k = self.take_spot(id, Carry::None)?;
        let sp = self.stops[&id].spots[k].clone();
        let (dest, line) = match given {
            Some((_, to)) => {
                let lines = &self.stops[&id].lines;
                let line = lines.iter().position(|(n, _)| n.trim() == to.trim());
                (Some(to.to_string()), line)
            }
            None => self.draw_dest(id),
        };
        let walk = 1.1 + (self.rand_f() as f32 * 2.0 - 1.0) * 0.2;
        let mut pax = Pax::new(walk, self.rand_f());
        pax.stop = Some(id);
        pax.spot = Some(k);
        pax.pos = sp.pos;
        pax.yaw = sp.face.to_radians();
        pax.dest = dest.clone();
        pax.line = line;
        pax.st = 0;
        let state = State::Pax(Box::new(pax));
        let made = match given {
            Some((kind, _)) => {
                let dress = spawn::Dress::ForWeather(None);
                self.spawn_dressed(world, sp.pos, sp.face, state, Some(kind), dress)
            }
            None => self.spawn(world, sp.pos, sp.face, state),
        };
        let Some(i) = made else {
            self.free_spot(id, k);
            return None;
        };
        if self
            .events
            .came(&self.stops[&id], dest.as_deref(), self.time_of_day)
        {
            if let State::Pax(x) = &mut self.people[i].state {
                x.event_stop = Some(id);
            }
        }
        let dummy_b: Vec<BusNow> = Vec::new();
        let dummy_ix: HashMap<BusId, usize> = HashMap::new();
        self.wheelchair_where_served(i, id);
        self.set_task(i, Task::WalkingToBusstop, &dummy_b, &dummy_ix, world);
        if self.demand.on {
            let patience = demand::PATIENCE_MIN_S
                + (self.rand_f() as f32) * (demand::PATIENCE_MAX_S - demand::PATIENCE_MIN_S);
            self.demand.track_waiter(self.people[i].id, patience);
        }
        if debug_pax() {
            let d = self.pax(i).and_then(|p| p.dest.clone());
            log::info!(
                "t={:.1} pax {} waits at stop {id} place {k}, for {:?}",
                self.time,
                self.people[i].label(),
                d
            );
        }
        Some(i)
    }

    /// Keep strollers on the pavements near the player, and people walking up to the stops.
    pub fn populate_on_foot(&mut self, world: &dyn World, net: &Network, dt: f32) {
        let Some(mut ped) = self.ped.take() else {
            return;
        };
        self.populate_on_foot_with(&mut ped, world, net, dt);
        self.ped = Some(ped);
    }

    pub fn populate_on_foot_with(
        &mut self,
        ped: &mut PedNet,
        world: &dyn World,
        net: &Network,
        _dt: f32,
    ) {
        let center = self.center;
        // strollers: as many as the pavement around carries
        let lanes: Vec<usize> = ped
            .ends
            .keys()
            .copied()
            .filter(|&l| {
                // A zero trafficdensity means no random traffic originates here, also
                // on pedestrian paths (e.g. map 400's traffic islands). Keep the path
                // in PedNet so passengers and people already walking can still use it.
                net.lanes[l].density > 0.0
                    && (net.lanes[l].start() - center).truncate().length() < STROLL_RADIUS * 0.9
                    && net.lanes[l].length() > 4.0
            })
            .collect();
        let crowd = (lanes.len() as f32 / 120.0).clamp(0.6, 3.0);
        let target = (self.pedestrians as f32 * crowd * self.focused_density()).round() as usize;
        // (0x62463c: walking the pavements only while fewer than half the pool do; around each
        // player, when a LAN host keeps people around several)
        let target = target.min(self.max_people / 2);
        let have = self
            .people
            .iter()
            .filter(|p| matches!(p.state, State::Strolling(_)))
            // (around this player only: the ones left behind a moving bus stay out some
            // way past this distance, and counted here they kept the street ahead empty)
            .filter(|p| (p.position - center).length() < STROLL_RADIUS)
            .count();
        // (never past the pool: `spawn` would take somebody else away for a stroller)
        let missing = target
            .saturating_sub(have)
            .min(self.max_people.saturating_sub(self.pool_used()));
        if missing > 0 && !lanes.is_empty() {
            let tries = if self.strolling { 4 } else { usize::MAX };
            for _ in 0..missing.min(tries) {
                let lane = lanes[(self.rand() as usize) % lanes.len()];
                let len = net.lanes[lane].length();
                let s = (self.rand_f() as f32 * (len - 1.0)).max(0.5);
                let (p, h) = net.lanes[lane].at(s);
                if self.stroller_noticed(p)
                    || (p - center).length() < 20.0
                    || (p - center).length() > STROLL_RADIUS * 0.9
                    || !world.has_ground(p.x, p.y)
                {
                    continue;
                }
                // (never out on a crossing or with one before them on this path: nothing
                // holds them at the kerb there)
                let first = if self.rand_f() < 0.5 { len } else { 0.0 };
                let Some(leg) = [first, len - first]
                    .map(|b| Leg { lane, a: s, b })
                    .into_iter()
                    .find(|leg| !ped.crosses_on(net, leg) && !ped.starts_on_road(net, leg))
                else {
                    continue;
                };
                let fwd = leg.b > leg.a;
                let side = 0.3 + self.rand_f() as f32 * 0.4;
                let heading = if fwd { h as f64 } else { h as f64 + 180.0 };
                if let Some(i) = self.spawn(
                    world,
                    p,
                    heading,
                    State::Strolling(PedWalk::new(vec![leg], true, side)),
                ) {
                    self.people[i].activity = Activity::Walk;
                }
            }
        }
        // (also when there was nobody to place: a later fill must not happen in full view)
        self.strolling = true;
        // OMSI_PAX_CROSS=x,y: a few pedestrians sent across the signalised crossing nearest that point
        if let Some((x, y)) = omsi_cfg::flags::OMSI_PAX_CROSS.var().and_then(|v| {
            let mut it = v.split(',').filter_map(|t| t.trim().parse::<f64>().ok());
            Some((it.next()?, it.next()?))
        }) {
            let want = DVec3::new(x, y, center.z);
            let placed = self
                .people
                .iter()
                .filter(|p| matches!(p.state, State::Strolling(ref w) if !w.roam || w.side < 0.0))
                .count();
            let lane = ped
                .ends
                .keys()
                .copied()
                .filter(|&l| net.lanes[l].traffic_light.is_some())
                .min_by(|a, b| {
                    (net.lanes[*a].start() - want)
                        .truncate()
                        .length()
                        .total_cmp(&(net.lanes[*b].start() - want).truncate().length())
                });
            if let (Some(cross), 0) = (lane, placed) {
                let (start_node, _) = ped.ends[&cross];
                let feeders: Vec<(usize, bool)> = ped.out[start_node]
                    .iter()
                    .copied()
                    .filter(|(l, _)| *l != cross)
                    .collect();
                log::info!(
                    "OMSI_PAX_CROSS: crossing path {cross} light {:?}, {} paths lead to it",
                    net.lanes[cross].traffic_light,
                    feeders.len()
                );
                for k in 0..6 {
                    let Some(&(lane, fwd)) = feeders.get(k % feeders.len().max(1)) else {
                        break;
                    };
                    let len = net.lanes[lane].length();
                    let back = (3.0 + k as f32 * 1.6).min(len);
                    let first = if fwd {
                        Leg {
                            lane,
                            a: back,
                            b: 0.0,
                        }
                    } else {
                        Leg {
                            lane,
                            a: len - back,
                            b: len,
                        }
                    };
                    let over = Leg {
                        lane: cross,
                        a: 0.0,
                        b: net.lanes[cross].length(),
                    };
                    let (p, h) = first.at(net, 0.0);
                    let mut walk = PedWalk::new(vec![first, over], true, 0.4);
                    // marked so that the knob spawns them once
                    walk.side = -0.4;
                    if let Some(i) = self.spawn(world, p, h, State::Strolling(walk)) {
                        self.people[i].activity = Activity::Walk;
                    }
                }
            }
        }
    }
}
