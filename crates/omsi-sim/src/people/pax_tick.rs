//! Passengers, frame by frame (sub_6ffc7c, sub_62a6a0): the movement by state and what
//! stops them.

use super::pax_task::way_round;
use super::*;

/// A standing place's floor, lifted onto a pavement up to a step above it; never lowered: the road beside a kerb sank them.
fn raised_by_ground(world: &dyn World, floor: f64, x: f64, y: f64) -> f64 {
    world
        .walk_height_near(x, y, floor)
        .filter(|g| *g > floor)
        .unwrap_or(floor)
}

/// The corner of `bn` somebody before or behind it goes round to its doors.
fn corner_before_door(p: &Pax, bn: &BusNow) -> Option<DVec2> {
    let at = bn.to_local(p.pos).as_dvec3().truncate() - bn.centre;
    let past_end = at.y > bn.half.y || (at.y < -bn.half.y && bn.trailers.is_empty());
    let side = if p.clamp_left { -1.0 } else { 1.0 };
    let in_line = (p.clamp_x - bn.centre.x - at.x) * side > 0.3;
    (p.inside.is_none() && past_end && in_line)
        .then(|| DVec2::new(p.clamp_x, bn.centre.y + at.y.signum() * (bn.half.y + 0.5)))
}

/// The first place on the way of somebody changing to a stop across the road.
fn round_their_bus(p: &Pax, target: DVec3, buses: &[BusNow]) -> Option<DVec2> {
    let changing = p.st == 1 && p.inside.is_none() && p.transfer_from.is_some();
    (changing && p.task == Task::WalkingToBusstop)
        .then(|| way_round(p.pos.truncate(), target.truncate(), buses))?
}

impl PeopleSim {
    /// The world position and heading of a passenger.
    pub fn pax_world(
        &self,
        p: &Pax,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> Option<(DVec3, f64)> {
        match p.inside {
            None => Some((p.pos, p.yaw.to_degrees())),
            Some(b) => {
                let bn = bus_ix.get(&b).map(|k| &buses[*k])?;
                let l = p.pos.as_vec3();
                Some((bn.world(l), bn.heading_at(l) + p.yaw.to_degrees()))
            }
        }
    }

    /// Everybody's passenger tick of this frame, in the order of the people (sub_6ffc7c).
    #[allow(clippy::too_many_arguments)]
    pub fn pax_frame(
        &mut self,
        dt: f32,
        world: &dyn World,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        at_stops: &HashMap<BusId, BusAtStops>,
        player_bus: Option<&PlayerBusView>,
        taken_ticket: &mut bool,
        remove: &mut Vec<usize>,
    ) {
        // the requests the buses' scripts read this frame
        for r in self.entry_req.iter_mut().chain(self.exit_req.iter_mut()) {
            *r = false;
        }
        self.pax_req.retain(|id, _| bus_ix.contains_key(id));
        for bn in buses {
            let (entry, exit) = self.pax_req.entry(bn.id).or_default();
            entry.resize(bn.cabin.entries.len(), false);
            exit.resize(bn.cabin.exits.len(), false);
            entry.fill(false);
            exit.fill(false);
        }
        self.keep_tip_up_seats_folded(buses, bus_ix);
        self.seats_come_free(buses, bus_ix);
        let player = bus_ix.get(&BusId::Player).map(|k| &buses[*k]);
        let serving = player
            .filter(|b| b.speed.abs() < 1.0 && b.entry_open.iter().chain(&b.exit_open).any(|&o| o))
            .and_then(|b| at_stops.get(&b.id)?.next);
        if self.alightings.map(|(id, _)| id) != serving {
            if let Some((id, count)) = self.alightings {
                let name = self.stops.get(&id).map_or("", |s| s.name.as_str());
                log::info!("player bus at stop {id} '{name}': {count} got off");
            }
            self.alightings = serving.map(|id| (id, 0));
        }
        let near = at_stops.get(&BusId::Player).map_or(&[][..], |r| &r.near);
        self.missed_stop_complaints(player, near);
        self.lost_property_frame(player, near);
        self.loud_tick(dt, buses, bus_ix, world);
        self.check_ticket_inspection(buses, bus_ix, world, remove);
        self.make_aisle_room(dt, buses, bus_ix);
        // (`remove` as a mask, brought up to date with what was added to it before each
        // look: a search of the list per person was quadratic)
        let mut gone = std::mem::take(&mut self.scratch.gone);
        gone.clear();
        gone.resize(self.people.len(), false);
        // (everybody by where they stand, for the looks round each passenger)
        self.scratch.file_blockers(&self.people);
        let mut marked = 0;
        for i in 0..self.people.len() {
            for &r in &remove[marked..] {
                if let Some(g) = gone.get_mut(r) {
                    *g = true;
                }
            }
            marked = remove.len();
            if self.pax(i).is_none() || gone[i] {
                continue;
            }
            let was = self.people[i].position;
            self.pax_tick(
                i,
                dt,
                world,
                buses,
                bus_ix,
                at_stops,
                player_bus,
                taken_ticket,
                remove,
            );
            if let Some(p) = self.people.get(i) {
                let now = p.position;
                self.scratch.refile_blocker(i, was, now);
            }
        }
        self.finish_ticket_inspection(buses, bus_ix, world);
        self.merge_manual_door_requests(dt, buses);
        self.avatar_stop_entry_requests(buses);
        self.scratch.drop_blockers();
        self.scratch.gone = gone;
        // (where every passenger stands: in a bus's frame, or the world's - and the people
        // walking the pavement, among them a rider who has just stepped off, still on the
        // step until they are clear of the door. Not those who stand where they got off
        // with no pavement to go on along: they would hold the door open for good.)
        self.scratch
            .file_doorways(self.people.iter().filter_map(|p| match &p.state {
                State::Pax(x) => Some((x.inside, x.pos)),
                State::Strolling(_) | State::Leaving { .. } => Some((None, p.position)),
                _ => None,
            }));
        let busy: HashMap<BusId, (Vec<bool>, Vec<bool>)> = buses
            .iter()
            .map(|bn| (bn.id, self.scratch.doorways(bn)))
            .collect();
        if debug_pax() {
            for (b, (e, x)) in &busy {
                let before = self.pax_busy.get(b);
                for (kind, now, was) in [
                    ("entry", e, before.map(|o| &o.0)),
                    ("exit", x, before.map(|o| &o.1)),
                ] {
                    for (k, on) in now.iter().enumerate() {
                        if was.and_then(|w| w.get(k)).copied().unwrap_or(false) != *on {
                            log::info!(
                                "t={:.1} bus {b:?} {kind} {k}: {}",
                                self.time,
                                if *on {
                                    "somebody in the doorway"
                                } else {
                                    "the doorway is free"
                                }
                            );
                        }
                    }
                }
            }
        }
        self.pax_busy = busy;
        // the places' own occupancy variables (#721): the riders at their places, and the
        // players' figures sitting on one (a player on foot, a LAN player's)
        let sitting: HashSet<(BusId, usize)> = self
            .people
            .iter()
            .filter_map(|p| match &p.state {
                State::Pax(x) if x.task == Task::SittingInBus => Some((x.inside?, x.seat?)),
                _ => None,
            })
            .chain(self.avatar_cmds.values().filter_map(|c| c.seat))
            .collect();
        self.pax_places = buses
            .iter()
            .map(|bn| (bn.id, places_taken_in(bn, &sitting)))
            .collect();
        // the player's bus reads its requests from `entry_req` / `exit_req`
        if let Some((e, x)) = self.pax_req.get(&BusId::Player) {
            self.entry_req = e.clone();
            self.exit_req = x.clone();
        }
        if let Some((e, x)) = self.pax_busy.get(&BusId::Player) {
            self.entry_busy = e.clone();
            self.exit_busy = x.clone();
        }
        self.ai_requests.clear();
        for (b, (e, x)) in &self.pax_req {
            if let BusId::Ai(id) = b {
                let (entry_busy, exit_busy) = self.pax_busy.get(b).cloned().unwrap_or_default();
                let places = self.pax_places.get(b).cloned().unwrap_or_default();
                let ramp_req = buses
                    .iter()
                    .find(|bn| bn.id == *b)
                    .is_some_and(|bn| self.ramp_wanted(bn));
                self.ai_requests.push((
                    *id,
                    DoorWants {
                        entry_req: e.clone(),
                        exit_req: x.clone(),
                        entry_busy,
                        exit_busy,
                        places,
                        ramp_req,
                    },
                ));
            }
        }
        // timetable buses wait while people still get on or off (0x7d9e8b - 0x7d9f5e):
        // somebody of this bus walking in it to an exit, or walking up to its doors from
        // the stop the bus serves - the traffic checks the stop (`hold_boarding`). People
        // still on their way to the gather point do not hold it: they walk up to the doors
        // as soon as the bus has a place for them, and with the bus full they stood there
        // and kept it at the stop with its doors open for good (#767)
        let mut holds_by_bus: HashMap<BusId, (bool, Vec<i64>)> = HashMap::new();
        for p in &self.people {
            let State::Pax(x) = &p.state else { continue };
            let Some(bus) = x.bus else { continue };
            match holds_bus(x, bus) {
                Some(None) => holds_by_bus.entry(bus).or_default().0 = true,
                Some(Some(stop)) => {
                    let stops = &mut holds_by_bus.entry(bus).or_default().1;
                    if !stops.contains(&stop) {
                        stops.push(stop);
                    }
                }
                None => {}
            }
        }
        for bn in buses {
            let BusId::Ai(id) = bn.id else { continue };
            if bn.speed.abs() > 0.5 {
                continue;
            }
            if let Some((any_exit, stops)) = holds_by_bus.get(&bn.id) {
                if *any_exit {
                    self.holds.push((id, None, 2.5));
                }
                for &s in stops {
                    self.holds.push((id, Some(s), 2.5));
                }
            }
        }
        let mut holds = std::mem::take(&mut self.holds);
        self.avatar_door_holds(buses, &mut holds);
        self.holds = holds;
    }

    /// One person's tick (sub_62a6a0 without the street walk).
    #[allow(clippy::too_many_arguments)]
    pub fn pax_tick(
        &mut self,
        i: usize,
        dt: f32,
        world: &dyn World,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        at_stops: &HashMap<BusId, BusAtStops>,
        player_bus: Option<&PlayerBusView>,
        taken_ticket: &mut bool,
        remove: &mut Vec<usize>,
    ) {
        let dt_ms = dt * 1000.0;
        // sub_62a258: the bus is gone - nothing more to do with it
        {
            let p = self.pax_mut(i).unwrap();
            if let Some(b) = p.bus {
                if !bus_ix.contains_key(&b) {
                    p.bus = None;
                }
            }
        }
        // inside a bus that is gone (a timetable bus left the map): gone with it
        if let Some(b) = self.pax(i).unwrap().inside {
            if !bus_ix.contains_key(&b) {
                remove.push(i);
                return;
            }
        }
        {
            let p = self.pax_mut(i).unwrap();
            if p.timer > 0.0 {
                p.timer -= dt;
            }
            if p.dist_timer > 0.0 {
                p.dist_timer -= p.moved;
            }
        }
        // the toll of a bad ride eases off as the bus goes on (0x62d86c: 0.2 a kilometre)
        {
            let speed = self
                .pax(i)
                .unwrap()
                .inside
                .and_then(|b| bus_ix.get(&b))
                .map(|k| buses[*k].speed.abs() as f32);
            let p = self.pax_mut(i).unwrap();
            match speed {
                Some(v) => p.discomfort = (p.discomfort - v * dt / 5000.0).max(0.0),
                None => p.discomfort = 0.0,
            }
        }
        if !self.on_the_floor(i) {
            self.runner_step(i, dt, world, buses, bus_ix);
            self.pax_move(i, dt, dt_ms, world, buses, bus_ix);
            self.pax_task(
                i,
                dt,
                world,
                buses,
                bus_ix,
                at_stops,
                player_bus,
                taken_ticket,
                remove,
            );
        }
        // (got off: a pedestrian now)
        let Some(p) = self.pax(i).cloned() else {
            return;
        };
        // (0x62d75b) the stop they boarded at is forgotten once the bus has left it
        if matches!(
            p.task,
            Task::InBusToPlace | Task::InBusToExit | Task::SittingInBus
        ) {
            if let (Some(stop), Some(b)) = (p.stop, p.bus) {
                if !at_stops.get(&b).is_some_and(|r| r.near.contains(&stop)) {
                    let p = self.pax_mut(i).unwrap();
                    p.stop = None;
                }
            }
        }
        // where the person is drawn
        if let Some((w, h)) = self.pax_world(&p, buses, bus_ix) {
            let sway = (p.inside).map_or(Mat4::IDENTITY, |b| self.sways(i, b));
            let person = &mut self.people[i];
            person.position = w;
            person.heading = h;
            match p.inside {
                Some(b) => {
                    person.place = Place::Bus(b, p.pos.as_vec3());
                    person.lheading = p.yaw.to_degrees();
                    if let Some(bn) = bus_ix.get(&b).map(|k| &buses[*k]) {
                        person.tilt = sway * bn.tilt_at(p.pos.as_vec3());
                        person.interior = bn.interior;
                    }
                }
                None => {
                    person.place = Place::Ground;
                    person.interior = 0.0;
                }
            }
            let yaw = p.yaw;
            person.vel = if p.fall.is_none() && (p.st == 1 || p.st == 5) {
                DVec2::new(yaw.sin(), yaw.cos()) * p.speed as f64
            } else {
                DVec2::ZERO
            };
        }
    }

    /// The movement part of the tick (sub_62a6a0, 0x62ad0b - 0x62b966).
    pub fn pax_move(
        &mut self,
        i: usize,
        dt: f32,
        dt_ms: f32,
        world: &dyn World,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) {
        let p0 = self.pax(i).unwrap().clone();
        let carry_pace = self.people[i].carry.pace() as f32;
        let bn_in = p0.inside.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k]));
        let bn_t = p0.bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k]));
        // the path point walked to is the target
        let mut target = p0.target;
        let mut target_bus = p0.target_bus;
        // (kept as the target, +0x5bd: waiting short of the point, state 6, goes on facing
        // it - with the target of before kept instead, a seat or the stop's gather point in
        // another frame, the people waiting at a shut exit were lifted 40 m up in the bus
        // and stood stacked there for good, #709)
        let mut walked_to: Option<DVec3> = None;
        if p0.st == 5 {
            if let (Some(pt), Some(bn)) = (p0.pt, bn_in) {
                if let Some(q) = bn.cabin.graph.points.get(pt) {
                    target = q.as_dvec3();
                    target_bus = true;
                    walked_to = Some(target);
                }
            }
        }
        // over the ramp or lift: its own spots, not the path point at the door's leaf
        let via = (p0.st == 5).then(|| next_via(&p0)).flatten();
        if let Some(spot) = via {
            target = spot;
            target_bus = true;
            walked_to = Some(spot);
        }
        // walking to a door from outside: keep off the bus side (0x62ad81)
        let corner = bn_t
            .filter(|_| p0.clamp && target_bus)
            .and_then(|bn| corner_before_door(&p0, bn));
        let round = round_their_bus(&p0, target, buses).filter(|_| !target_bus);
        if let Some(at) = corner.or(round) {
            (target.x, target.y) = at.into();
        } else if p0.clamp && target_bus {
            if let Some(bn) = bn_t {
                let level = if p0.clamp_open && p0.inside.is_none() {
                    let l = bn.to_local(p0.pos);
                    (l.y as f64 - target.y).abs() <= 1.0
                } else {
                    false
                };
                if !level {
                    if p0.clamp_left {
                        target.x = target.x.min(p0.clamp_x);
                    } else {
                        target.x = target.x.max(p0.clamp_x);
                    }
                }
            }
        }
        // the target in the person's own frame
        let tgt = match (target_bus, p0.inside) {
            (true, Some(_)) => target,
            (true, None) => match bn_t {
                Some(bn) => bn.world(target.as_vec3()),
                None => target,
            },
            (false, Some(_)) => match bn_in {
                Some(bn) => bn.to_local(target).as_dvec3(),
                None => target,
            },
            (false, None) => target,
        };
        let mut d = tgt - p0.pos;
        let mut room = p0.room;
        let mut step_pack = p0.step_pack;
        if p0.inside.is_none() {
            d.z = 0.0;
            step_pack = None;
            room = OUTSIDE_ROOM;
        }
        let dist = d.length() as f32;
        let mut st = p0.st;
        let mut pt = p0.pt;
        let mut link = p0.link;
        // a wheelchair user on their bay's `[wheelchair_path]` walks its points in
        // order, not the routing tables': the way in the mod declared, clear of the
        // seats and the cash desk
        let mut access_step = p0.access_step;
        let mut access_path = p0.access_path.clone();
        let mut access_via = p0.access_via.clone();
        let mut on_deck = false;
        let row = self.waits_in_row(i, bn_t);
        match st {
            5 if via.is_some() => {
                if dist <= 0.1 {
                    access_via.remove(0);
                    if access_via.is_empty() && p0.access_phase == AccessPhase::CrossingAlight {
                        st = 7;
                        on_deck = true;
                    }
                }
            }
            5 => {
                if p0.pt == p0.pt_target && dist <= 0.7 && p0.short {
                    st = 6;
                } else if dist <= 0.1 {
                    if let Some((&n, rest)) = access_path.split_first() {
                        pt = Some(n);
                        link = None;
                        access_path = rest.to_vec();
                        access_step += 1;
                    } else {
                        let next = match (p0.pt, p0.pt_target, bn_in) {
                            (Some(a), Some(b), Some(bn)) => bn.cabin.route_next(a, b),
                            _ => None,
                        };
                        match next {
                            Some((n, l)) => {
                                pt = Some(n);
                                link = Some(l);
                                if let Some(bn) = bn_in {
                                    step_pack = bn.cabin.link_pack.get(l).copied().flatten();
                                    room = bn.cabin.link_room.get(l).copied().unwrap_or(2.0);
                                }
                            }
                            None => st = 7,
                        }
                    }
                }
            }
            1 if corner.is_none() && round.is_none() => {
                if dist <= row.map_or(0.7, |_| 0.15) && p0.short {
                    st = 2;
                } else if dist <= 0.1 {
                    st = 3;
                }
            }
            6 => {
                if !p0.short {
                    st = 5;
                }
            }
            2 => {
                if !p0.short {
                    st = 1;
                }
            }
            _ => {}
        }
        // the people in the way (sub_626860)
        let (mut block, free_r, free_l) = if st == 1 || st == 5 {
            self.pax_blockers(i, buses, bus_ix)
        } else {
            (0, true, true)
        };
        let waiting_height = self.waiting_height(i);
        let lift = !self.waits_seated(i);
        let floor_at = |f: f64, x: f64, y: f64| {
            if lift {
                raised_by_ground(world, f, x, y)
            } else {
                f
            }
        };
        let wheelchair = self.people[i].carry == Carry::Wheelchair;
        let p = self.pax_mut(i).unwrap();
        // (a wheelchair does not squeeze past anybody: it waits, and they make room)
        if block == PIECE_BEHIND && p.squeeze <= 0.0 {
            block = wait_behind(p, bn_in, dt);
        } else if p.inside.is_some() && !wheelchair {
            block = squeeze_past(p, block, dt);
        } else {
            p.jam = 0.0;
        }
        if let Some(t) = walked_to {
            p.target = t;
            p.target_bus = true;
        }
        p.st = st;
        p.pt = pt;
        p.link = link;
        p.access_path = access_path;
        p.access_via = access_via;
        p.access_step = access_step;
        p.room = room;
        p.step_pack = step_pack;
        p.clamp = false;
        p.clamp_open = false;
        p.clamp_left = false;
        p.clamp_x = -1e9;
        // (stepping back for a horn, or aside in the aisle, they walk in place of this:
        // `make_room`, `make_aisle_room`)
        p.moved = (p.kerb_room.map(|r| r.walked()))
            .or(p.aside.map(|a| a.walked()))
            .unwrap_or(0.0);
        p.speed_des = 0.0;
        p.block = block;
        p.free_r = free_r;
        p.free_l = free_l;
        let mut head_des = p.yaw;
        let mut slope = f64::INFINITY;
        if st == 1 || st == 5 {
            head_des = yaw_of(d.truncate());
            if p.inside.is_some() || p.pax_state == 2.0 {
                let h = d.truncate().length();
                slope = if h > 0.0 { d.z / h } else { f64::INFINITY };
            }
            p.speed_des = if block < 2 {
                p.walk_speed * carry_pace
            } else {
                0.0
            };
            // crossing the ramp or lift and the bus moved, or the door shut: stop
            // where they are until it is safe again, never teleported on
            if bn_in.is_some_and(|bn| crossing_held(p, bn)) {
                p.speed_des = 0.0;
            }
        } else if st == 3 || st == 7 {
            head_des = p.target_yaw;
        } else if st == 9 {
            head_des = yaw_of(d.truncate());
        } else if let (2, Some(to_bus)) = (st, row) {
            head_des = yaw_of(to_bus);
        }
        if st == 0 {
            // standing: still on the ground under the feet, as Omsi.exe asks for it every
            // tick in every state but turning (0x62b852 -> 0x7aec3c, not when seated); the
            // waiting people stood at the height of their [passpos]'s object - a shelter
            // on the terrain - 25-35 cm down in the platform
            // (the people waiting keep the floor of their place, or the pavement just above
            // it: see `waiting_height`)
            if p.inside.is_none() && p.pax_state != 2.0 {
                if let Some(f) = waiting_height {
                    p.pos.z = floor_at(f, p.pos.x, p.pos.y);
                } else if let Some(g) = world.walk_height_near(p.pos.x, p.pos.y, p.pos.z) {
                    p.pos.z = g;
                }
            }
            return;
        }
        let mut dh = wrap(head_des - p.yaw);
        if st == 1 && p.free_r && p.block == 2 {
            dh = -1.745;
        }
        if st != 9 {
            if dh.abs() > 1.0 {
                p.speed = 0.0;
            }
            let diff = p.speed_des - p.speed;
            p.speed += diff.signum() * diff.abs().min(5.0 * dt_ms / 1000.0);
        }
        let turn = dh.signum() * dh.abs().min(dt_ms as f64 / 150.0);
        p.yaw = wrap(p.yaw + turn);
        if st == 9 {
            return;
        }
        let mut moved = p.speed * dt_ms / 1000.0;
        let mut step = DVec3::new(d.x, d.y, 0.0);
        let len = step.length() as f32;
        if len <= moved {
            moved = len;
        } else if len > 0.0 {
            step *= (moved / len) as f64;
        }
        p.moved = moved;
        if p.inside.is_some() || p.pax_state == 2.0 {
            step.z = if slope.is_finite() {
                moved as f64 * slope
            } else {
                d.z
            };
        } else {
            let at = p.pos + step;
            step.z = match waiting_height
                .map(|f| floor_at(f, at.x, at.y))
                .or_else(|| world.walk_height_near(at.x, at.y, p.pos.z))
            {
                Some(g) => g - p.pos.z,
                None => 0.0,
            };
        }
        p.pos += step;
        follow_platform(p, bn_in);
        if let (true, Some(bn)) = (on_deck, bn_in) {
            self.capture_platform(i, bn);
        }
        let p = self.pax_mut(i).unwrap();
        if p.inside.is_none() && p.pax_state != 2.0 && waiting_height.is_none() {
            if let Some(stop) = p.stop {
                if let Some(s) = self.stops.get(&stop) {
                    let floor = s.pos.z;
                    let p = self.pax_mut(i).unwrap();
                    p.pos.z = p.pos.z.max(floor);
                }
            }
        }
        let _ = dt;
    }

    /// sub_626860: whether somebody within 0.6 m stands in the way. In the passengers'
    /// frame only the people filed near the passenger are looked at (`Scratch::
    /// file_blockers`); the answer is the same as of a look at everybody, which the debug
    /// builds check.
    pub fn pax_blockers(
        &self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> (u8, bool, bool) {
        let me = self.pax(i).unwrap();
        let Some((my_pos, _)) = self.pax_world(me, buses, bus_ix) else {
            return (0, true, true);
        };
        let mut near = Vec::new();
        if !self
            .scratch
            .blockers_near(my_pos, self.people.len(), &mut near)
        {
            return self.pax_blockers_among(i, buses, bus_ix, 0..self.people.len());
        }
        let found = self.pax_blockers_among(i, buses, bus_ix, near.iter().map(|&j| j as usize));
        debug_assert_eq!(
            found,
            self.pax_blockers_among(i, buses, bus_ix, 0..self.people.len()),
            "pax_blockers: the grid missed somebody"
        );
        found
    }

    /// `pax_blockers` over the people `among` (somebody listed twice counts once).
    fn pax_blockers_among(
        &self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        among: impl Iterator<Item = usize>,
    ) -> (u8, bool, bool) {
        let me = self.pax(i).unwrap();
        let Some((my_pos, my_head)) = self.pax_world(me, buses, bus_ix) else {
            return (0, true, true);
        };
        let fs = {
            let h = my_head.to_radians();
            DVec2::new(h.sin(), h.cos())
        };
        let my_bus = (me.task == Task::WalkingToBus)
            .then(|| me.bus.and_then(|b| bus_ix.get(&b)).map(|k| &buses[*k]))
            .flatten();
        let in_row = self.waits_in_row(i, my_bus).is_some();
        let (mut block, mut free_r, mut free_l) = (0u8, true, true);
        for j in among {
            let o = &self.people[j];
            if j == i || o.puppet.is_some() {
                continue;
            }
            // who counts: the passengers of the same bus or stop, and the people on foot
            // when this one has no bus yet
            let (o_task, o_st, o_bus, o_stop, o_sub, o_block) = match &o.state {
                State::Pax(x) => (Some(x.task), x.st, x.bus, x.stop, x.sub, x.block),
                // a pedestrian on a path: state 8 with a path, no bus, no stop
                State::Strolling(_) => (None, 8, None, None, 0, 0),
                _ => continue,
            };
            if o_st == 0 || o_st == 3 {
                continue;
            }
            if o_task == Some(Task::ToBus) && me.task == Task::WalkingToBus {
                continue;
            }
            if !(o_bus == me.bus || (o_stop.is_some() && o_stop == me.stop)) {
                continue;
            }
            let d = o.position - my_pos;
            if d.z >= 2.0 {
                continue;
            }
            let behind = self.piece_behind(i, fs, j, d.truncate());
            if d.truncate().length() >= 0.6 && !behind {
                continue;
            }
            // (each has a place of their own in the row: two that met on the way there
            // would each wait for the other)
            if in_row && o_bus == me.bus && self.waits_in_row(j, my_bus).is_some() {
                continue;
            }
            // (at a door the nearer one goes first, and waits for nobody behind)
            if my_bus.is_some_and(|bn| self.comes_after(j, i, bn)) {
                continue;
            }
            let d2 = d.truncate();
            let dist = d2.length();
            if behind && dist >= 0.6 {
                if block < 2 {
                    block = PIECE_BEHIND;
                }
                continue;
            }
            if !(dist < 0.6) {
                continue;
            }
            let dn = if dist > 0.0 { d2 / dist } else { DVec2::ZERO };
            let fo = {
                let h = o.heading.to_radians();
                DVec2::new(h.sin(), h.cos())
            };
            if fs.dot(dn) < 0.0 {
                if block == 0 {
                    block = 1;
                }
                continue;
            }
            // (D3DXVec3Cross(fs, d).y in the left-handed frame)
            let side = fs.y * dn.x - fs.x * dn.y < 0.0;
            let facing = fo.dot(fs) < 0.2 || dn.dot(fo) <= 0.0;
            if facing && o_sub == 0 {
                if o_block == 0 {
                    block = if block == 3 { 3 } else { 2 };
                    if side {
                        free_r = false;
                    } else {
                        free_l = false;
                    }
                }
                continue;
            }
            block = 3;
        }
        (block, free_r, free_l)
    }

    /// Whether what `i` pushes, facing `fs`, reaches `j` who goes the same way ahead at `d`,
    /// or what they pull behind them.
    fn piece_behind(&self, i: usize, fs: DVec2, j: usize, d: DVec2) -> bool {
        let Some((front, _, half)) = self.people[i].carry.floor_reach() else {
            return false;
        };
        let o = &self.people[j];
        let (back, o_half) = (o.carry.floor_reach()).map_or((0.15, 0.2), |r| (r.1, r.2));
        let h = o.heading.to_radians();
        let fo = DVec2::new(h.sin(), h.cos());
        let along = d.dot(fs);
        along > 0.0
            && along < (front + back) as f64
            && d.perp_dot(fs).abs() < (half + o_half) as f64
            && fs.dot(fo) > 0.2
            && d.dot(fo) > 0.0
    }
}

/// `Pax::block` of somebody who keeps the length of what they push off the one ahead.
const PIECE_BEHIND: u8 = 4;

/// Held up by the length of what they push, never for good: some whose ways cross could wait
/// for one another. A queue at the doors of a moving bus only waits.
fn wait_behind(p: &mut Pax, bus: Option<&BusNow>, dt: f32) -> u8 {
    if bus.is_none_or(|bn| bn.speed.abs() < pax_task::STANDS) {
        p.jam += dt;
    }
    if p.jam > 6.0 { 0 } else { PIECE_BEHIND }
}

/// Inside a bus, people going opposite ways along the aisle or the stairs stood face to face
/// for good (the whole upper deck of a double-decker on its way out, the people coming up
/// stopped on the stairs): held up for two seconds, they squeeze past for a second and a
/// half, as the people on the pavements do. Returns what is in their way (`block`) now.
fn squeeze_past(p: &mut Pax, block: u8, dt: f32) -> u8 {
    if p.squeeze > 0.0 {
        p.squeeze -= dt;
        return 0;
    }
    if block != 2 {
        p.jam = 0.0;
        return block;
    }
    p.jam += dt;
    if p.jam <= 2.0 {
        return block;
    }
    p.jam = 0.0;
    p.squeeze = 1.5;
    0
}

#[cfg(test)]
#[path = "waiting_floor_tests.rs"]
mod waiting_floor_tests;
