//! The frame: the simulation step (`tick_inner`, no renderer; omsi-app's `Humans::tick`
//! shows the renderer what it did afterwards), and everybody's animation.

use super::*;

impl PeopleSim {
    /// What follows the step and the drawing of what it did (omsi-app's `Humans::tick`
    /// runs `tick_inner`, then the view, then this): the slow ticks logged, the checks and
    /// the statistics. `ms`: how long the whole tick took.
    pub fn tick_done(&mut self, dt: f32, world: &dyn World, ms: f64) {
        if (debug_pax() || omsi_cfg::flags::OMSI_PROFILE.is_set()) && ms > 30.0 {
            log::info!(
                "t={:.1} slow people tick: {ms:.1} ms ({} people): {}",
                self.time,
                self.people.len(),
                self.tick_stages
                    .iter()
                    .filter(|s| s.1 >= 1.0)
                    .map(|(n, t)| format!("{n} {t:.1}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if omsi_cfg::flags::OMSI_CHECK_WALLS.is_set() {
            self.check_walls();
        }
        // OMSI_CHECK_GROUND=1: people on foot with a walkable surface over their heads'
        // reach above them, every two seconds (people "in the ground")
        if omsi_cfg::flags::OMSI_CHECK_GROUND.is_set()
            && (self.time / 2.0).floor() != ((self.time - dt as f64) / 2.0).floor()
        {
            for p in &self.people {
                if !matches!(p.place, Place::Ground) || p.puppet.is_some() {
                    continue;
                }
                // the floor under the feet: the highest face up to a step (0.5 m) over them
                let floor = world.walk_height_near(p.position.x, p.position.y, p.position.z);
                if let Some(f) = floor {
                    if f - p.position.z > 0.05 {
                        let detail = match &p.state {
                            State::Pax(x) => format!(
                                " st {} pax_state {} task {:?} pos.z {:.2}",
                                x.st, x.pax_state, x.task, x.pos.z
                            ),
                            _ => String::new(),
                        };
                        log::warn!(
                            "t={:.1} person {} ({}) {:.2} m under the floor at ({:.1}, {:.1}, {:.2}), top surface {:?}{detail}",
                            self.time,
                            p.id,
                            p.state.name(),
                            f - p.position.z,
                            p.position.x,
                            p.position.y,
                            p.position.z,
                            world.walk_height(p.position.x, p.position.y)
                        );
                    }
                }
            }
        }
        if omsi_cfg::flags::OMSI_PROFILE.is_set() {
            for &(name, t) in &self.tick_stages {
                self.stage_stats.add(name, t);
            }
        }
        self.tick_stats.0 += 1;
        self.tick_stats.1 += ms;
        self.tick_stats.2 = self.tick_stats.2.max(ms);
    }

    fn update_pedestrian_network(&mut self, net: Option<&Network>) {
        // tiles brought lanes: their pavements join the network, and stops without one look again
        if let (Some(pn), Some(n)) = (self.ped.as_mut(), net) {
            if pn.built < n.lanes.len() {
                let added = pn.extend(n);
                if added > 0 {
                    let ids: Vec<(i64, DVec3)> = self
                        .stops
                        .iter()
                        .filter(|(_, s)| s.lane.is_none())
                        .map(|(k, s)| (*k, s.pos))
                        .collect();
                    for (id, pos) in ids {
                        let lane = self
                            .ped
                            .as_ref()
                            .and_then(|pn| pn.nearest(n, pos, 12.0))
                            .map(|(l, s, _)| (l, s));
                        self.stops.get_mut(&id).unwrap().lane = lane;
                    }
                }
            }
        }
        if self.ped.is_none() {
            if let Some(n) = net {
                self.ped = Some(PedNet::build(n));
                let ids: Vec<(i64, DVec3)> = self.stops.iter().map(|(k, s)| (*k, s.pos)).collect();
                for (id, pos) in ids {
                    let lane = self
                        .ped
                        .as_ref()
                        .and_then(|pn| pn.nearest(n, pos, 12.0))
                        .map(|(l, s, _)| (l, s));
                    self.stops.get_mut(&id).unwrap().lane = lane;
                }
            }
        }
    }

    /// The simulation step: what everybody decides and does this frame. It does not draw;
    /// the people it makes or takes away are shown by omsi-app's view after it.
    #[allow(unused_assignments)]
    pub fn tick_inner(
        &mut self,
        dt: f32,
        world: &dyn World,
        bus: Option<&PlayerBusView>,
        traffic: Option<&TrafficSim>,
    ) -> bool {
        // tick_done consumes the previous step's timings; start each step fresh.
        // Otherwise this vector grows indefinitely and profiling re-sums old ticks.
        self.tick_stages.clear();
        let mut mark = std::time::Instant::now();
        macro_rules! stage {
            ($name:expr) => {{
                let now = std::time::Instant::now();
                self.tick_stages
                    .push(($name, (now - mark).as_secs_f64() * 1000.0));
                mark = now;
            }};
        }
        self.use_map_humans(world);
        self.time += dt as f64;
        let net = traffic.map(|t| &t.net);
        if let Some(b) = bus {
            self.center = b.position;
        } else if let Some(e) = self.eye {
            self.center = e.pos;
        }
        let generation = world.tiles_generation();
        if generation != self.tiles_seen {
            self.tiles_seen = generation;
            self.tiles_changed(world);
        }
        stage!("tiles");
        self.update_pedestrian_network(net);
        stage!("pedestrian network");
        let defer = std::mem::take(&mut self.defer_populate);
        if let Some(n) = net {
            self.stroll_timer -= dt;
            if self.stroll_timer <= 0.0 && !defer {
                self.stroll_timer = 1.0;
                let c = self.center;
                self.populate_with(world, Some(n), c);
                if !self.mirror {
                    if !self.players_only {
                        self.populate_on_foot(world, n, 1.0);
                    }
                    self.populate_lan_centers(world, n);
                }
            }
        }
        stage!("populate");
        let mut buses = self.gather_buses(world, bus, traffic);
        for b in &buses {
            if b.entry_open.iter().chain(b.exit_open.iter()).any(|o| *o) {
                self.last_door_open.insert(b.id, self.time);
            }
        }
        // how the floor of each bus accelerates (for the drawing of its riders)
        if dt > 1e-4 {
            let mut motion = HashMap::new();
            for bn in buses.iter_mut() {
                let mut floor = match self.bus_motion.get(&bn.id) {
                    Some(f) => *f,
                    None => FloorFeel::new(bn.speed, bn.heading),
                };
                bn.accel = floor.step(bn.speed, bn.heading, dt as f64);
                motion.insert(bn.id, floor);
            }
            self.bus_motion = motion;
        }
        let buses = Arc::new(buses);
        self.last_buses = buses.clone();
        let buses: &[BusNow] = &buses;
        let bus_ix: HashMap<BusId, usize> =
            buses.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        // the stops: which buses stand at them (sub_61f93c), who waits there (sub_61bf94)
        let at_stops = self.register_buses(buses, dt);
        self.claim_waiting(buses, &bus_ix);
        self.sway_tick(dt, bus);
        self.ride_comfort(dt, bus, buses, &bus_ix, world);
        if !self.avatar_only {
            self.events_tick(world);
            self.demand_tick(dt, world);
            self.stops_tick(dt, world);
            self.school_tick(world);
            if let Some(n) = net {
                self.runners_tick(world, n, &buses, &bus_ix);
            }
        }
        stage!("stops");
        // the passengers (sub_6ffc7c)
        let mut taken_ticket = false;
        let mut remove: Vec<usize> = Vec::new();
        self.pax_frame(
            dt,
            world,
            buses,
            &bus_ix,
            &at_stops,
            bus,
            &mut taken_ticket,
            &mut remove,
        );
        stage!("passengers");
        // the pedestrians: a crowd on the pavements (the cars around every player: the people
        // around the other LAN players wait for them at the kerb too)
        // (the lists of this part are kept from frame to frame, see `scratch`)
        let cars = self.vehicles_around(world, traffic, buses, &bus_ix);
        let mut wants = std::mem::take(&mut self.scratch.wants);
        wants.clear();
        for i in 0..self.people.len() {
            self.people[i].t_state += dt;
            let w = if self.people[i].puppet.is_some()
                || matches!(self.people[i].state, State::Pax(_))
            {
                Want::stand(None, Activity::Stand)
            } else if self.people[i].remote {
                self.mirror_want(i, buses)
            } else {
                self.decide(i, dt, world, net, traffic, &cars, &mut remove)
            };
            wants.push(w);
        }
        self.scratch.cars = cars;
        // (who goes at the end of the frame, as a mask: nobody is added to `remove` from here)
        let mut gone = std::mem::take(&mut self.scratch.gone);
        gone.clear();
        gone.resize(self.people.len(), false);
        for &r in &remove {
            if let Some(g) = gone.get_mut(r) {
                *g = true;
            }
        }
        // a standing vehicle in the way: wait, then go round it
        for i in 0..self.people.len() {
            let p = &self.people[i];
            if gone[i] || p.puppet.is_some() || p.remote || !matches!(p.state, State::Strolling(_))
            {
                continue;
            }
            let want = wants[i].vel;
            let speed = want.length();
            if speed < 0.2 {
                self.people[i].car_wait = 0.0;
                continue;
            }
            let ahead = p.position.truncate() + want / speed * 0.9;
            let blocks = &self.scratch.blocks;
            let stands_in_way = |b: &Block| {
                b.vel.length() < 0.5 && b.near(ahead, BODY_OUTSIDE + 0.15) && {
                    let (q, inside) = b.closest(ahead);
                    inside || (ahead - q).length() < BODY_OUTSIDE + 0.15
                }
            };
            let obstacle = self
                .scratch
                .blocks_at(ahead)
                .iter()
                .map(|&k| &blocks[k as usize])
                .find(|b| stands_in_way(b));
            debug_assert_eq!(
                obstacle.is_some(),
                blocks.iter().any(stands_in_way),
                "the vehicle grid missed one in the way"
            );
            let p = &mut self.people[i];
            let Some(block) = obstacle else {
                p.car_wait = 0.0;
                continue;
            };
            p.car_wait += dt;
            if p.car_wait <= 8.0 {
                if p.detour <= 0.0 {
                    wants[i].vel = DVec2::ZERO;
                }
                continue;
            }
            // Releasing the path constraint alone still steers straight into the bumper.
            // Follow its edge towards the pavement and keep the same side round the corner.
            let here = p.position.truncate();
            let (q, inside) = block.closest(here);
            let normal = if inside { q - here } else { here - q }.normalize_or_zero();
            if want.dot(normal) >= 0.0 {
                continue;
            }
            let tangent = normal.perp();
            if p.detour <= 0.0 || p.detour_side == 0.0 {
                let along = want.dot(tangent);
                p.detour_side = if along.abs() > 0.05 * speed {
                    along.signum()
                } else {
                    (here - block.center).dot(tangent).signum()
                };
            }
            p.detour = 4.0;
            wants[i].vel = tangent * (speed * p.detour_side);
        }
        // the crowd of the pavements (passengers outside stand in it as they are)
        let mut walkers = std::mem::take(&mut self.scratch.walkers);
        walkers.clear();
        let mut who = std::mem::take(&mut self.scratch.who);
        who.clear();
        for (i, p) in self.people.iter().enumerate() {
            if gone[i] || p.puppet.is_some() || p.remote || p.place != Place::Ground {
                continue;
            }
            let fixed = matches!(p.state, State::Pax(_));
            let w = &wants[i];
            walkers.push(Walker {
                pos: p.position.truncate(),
                vel: p.vel,
                radius: BODY_OUTSIDE,
                want: w.vel,
                give: w.give,
                space: 0,
                fixed,
                ghost: p.ghost > 0.0,
                corridor: if p.detour > 0.0 { None } else { w.corridor },
            });
            who.push(i);
        }
        self.scratch.gone = gone;
        // the vehicles within 25 m of somebody of the crowd, in their order
        let mut near_blocks = std::mem::take(&mut self.scratch.near_blocks);
        self.scratch.blocks_near_crowd(&walkers, &mut near_blocks);
        crowd::step(
            &mut walkers,
            &near_blocks,
            &CrowdParams::default(),
            dt as f64,
        );
        self.scratch.near_blocks = near_blocks;
        let mut ground = std::mem::take(&mut self.scratch.ground);
        ground.clear();
        ground.extend(walkers.iter().copied().enumerate());
        self.scratch.walkers = walkers;
        self.keep_out_of_walls(world, &who, &mut ground);
        let mut moved = std::mem::take(&mut self.scratch.moved);
        moved.clear();
        moved.resize(self.people.len(), false);
        for &(k, w) in &ground {
            let i = who[k];
            if matches!(self.people[i].state, State::Pax(_)) {
                continue;
            }
            moved[i] = true;
            self.apply(i, &w, &wants[i], dt, world, net, buses, &bus_ix);
        }
        self.scratch.ground = ground;
        self.scratch.who = who;
        for i in 0..self.people.len() {
            if !moved[i] && !matches!(self.people[i].state, State::Pax(_)) {
                self.carry(i, dt, buses, &bus_ix, wants[i].face);
            }
        }
        self.scratch.moved = moved;
        self.scratch.wants = wants;
        self.animate(dt, world, buses, &bus_ix);
        remove.sort_unstable();
        remove.dedup();
        for i in remove.into_iter().rev() {
            self.release(i);
            let p = self.people.swap_remove(i);
            if debug_pax() {
                log::info!(
                    "t={:.1} pax {} taken away ({}){}",
                    self.time,
                    p.label(),
                    p.state.name(),
                    if self.seen(p.position) {
                        " IN SIGHT"
                    } else {
                        ""
                    }
                );
            }
            self.retire(&p);
        }
        self.give_ticket = false;
        stage!("pedestrians");
        taken_ticket
    }

    /// The cars, the trailers and the player's bus near the players, for the pedestrians:
    /// returned as (where, velocity, half length), and filed as blocks (`scratch`).
    fn vehicles_around(
        &mut self,
        world: &dyn World,
        traffic: Option<&TrafficSim>,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) -> Vec<(DVec2, DVec2, f64)> {
        let mut cars = std::mem::take(&mut self.scratch.cars);
        cars.clear();
        let mut blocks = std::mem::take(&mut self.scratch.blocks);
        blocks.clear();
        if let Some(t) = traffic {
            for c in &t.cars {
                if self.far_from_players(c.vehicle.position, 320.0) {
                    continue;
                }
                let h = c.vehicle.heading.to_radians();
                let fwd = DVec2::new(h.sin(), h.cos());
                let bb = c
                    .vehicle
                    .ty
                    .def
                    .bounding_box
                    .unwrap_or([2.0, 4.5, 1.6, 0.0, 0.0, 0.8]);
                cars.push((
                    c.vehicle.position.truncate(),
                    fwd * c.state.speed as f64,
                    bb[1] as f64 * 0.5,
                ));
                if !matches!(c.vehicle.ty.def.kind, omsi_vehicle::VehicleKind::Other(3)) {
                    let o =
                        crate::collision::Obb::from_box(bb, c.vehicle.position, c.vehicle.heading);
                    blocks.push(Block {
                        center: o.center,
                        half: o.half,
                        heading: o.heading,
                        vel: fwd * c.state.speed as f64,
                    });
                    for t in &c.vehicle.trailers {
                        let tb =
                            t.ty.def
                                .bounding_box
                                .unwrap_or([2.5, 7.0, 3.0, 0.0, 0.0, 1.5]);
                        let o = crate::collision::Obb::from_box(tb, t.position, t.heading);
                        let th = t.heading.to_radians();
                        blocks.push(Block {
                            center: o.center,
                            half: o.half,
                            heading: o.heading,
                            vel: DVec2::new(th.sin(), th.cos()) * c.state.speed as f64,
                        });
                    }
                }
            }
        }
        for o in world.parked_boxes().iter() {
            if self
                .anchors()
                .any(|c| (o.center - c.truncate()).length() < 320.0)
            {
                blocks.push(Block {
                    center: o.center,
                    half: o.half,
                    heading: o.heading,
                    vel: DVec2::ZERO,
                });
            }
        }
        if let Some(pb) = bus_ix.get(&BusId::Player).map(|&i| &buses[i]) {
            cars.push((pb.pos.truncate(), pb.fwd() * pb.speed, pb.half.y));
            for t in &pb.trailers {
                let h = t.heading.to_radians();
                cars.push((
                    t.pos.truncate(),
                    DVec2::new(h.sin(), h.cos()) * pb.speed,
                    t.half.y,
                ));
            }
            blocks.extend(pb.blocks());
        }
        // (the vehicles by where they are: a look for a vehicle at a point goes through the
        // ones of its cell, not all of them)
        self.scratch.blocks = blocks;
        self.scratch.file_blocks();
        cars
    }

    /// Everybody's animation this frame (sub_626ae8): the passengers from what their task
    /// says (`PAX_State`, speed, the room height, the seat, the hand and the head), the
    /// pedestrians from their walk.
    pub fn animate(
        &mut self,
        dt: f32,
        world: &dyn World,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) {
        let dt_ms = dt * 1000.0;
        for i in 0..self.people.len() {
            if let Some(pp) = self.people[i].puppet {
                if pp.mode == PuppetMode::Avatar {
                    self.animate_avatar(i, dt, world, buses, bus_ix);
                }
                continue;
            }
            let p = &self.people[i];
            let (input, footstep) = match &p.state {
                State::Pax(x) => {
                    let bn = x.inside.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k]));
                    // a point of the bus in the person's own frame, Direct3D's axes
                    let own = |q: Vec3| -> Vec3 {
                        let v = q.as_dvec3() - x.pos;
                        let (s, c) = x.yaw.sin_cos();
                        let local = Vec3::new(
                            (v.x * c - v.y * s) as f32,
                            (v.x * s + v.y * c) as f32,
                            v.z as f32,
                        );
                        crate::human_omsi::d3d(local)
                    };
                    let reach = (x.reach && x.inside.is_some()).then(|| own(x.reach_at));
                    let look = match (x.look_driver, bn) {
                        (true, Some(b)) => b
                            .cabin
                            .data
                            .driver_positions
                            .first()
                            .map(|d| own(Vec3::from(d.pos) + Vec3::Z * 0.65)),
                        _ => None,
                    };
                    let kind = x.posture();
                    let pack = match (x.step_pack, bn) {
                        (Some(k), Some(b)) => {
                            b.cabin.step_packs.get(k).cloned().map(|pk| (b.id, pk))
                        }
                        _ => None,
                    };
                    (
                        AnimInput {
                            kind,
                            speed: x.speed,
                            moved: x.moved,
                            room_height: x.room,
                            seat_height: x.seat_h,
                            reach,
                            look,
                            smooth: x.smooth,
                            dt_ms,
                        },
                        pack,
                    )
                }
                _ => {
                    let v = p.vel.length() as f32;
                    (
                        AnimInput {
                            kind: if v > 0.05 { 1 } else { 0 },
                            speed: v,
                            moved: v * dt,
                            room_height: pax::OUTSIDE_ROOM,
                            dt_ms,
                            ..Default::default()
                        },
                        None,
                    )
                }
            };
            let p = &mut self.people[i];
            // (a wheelchair user sits all the time, in the wheelchair unless on a seat)
            let input = if p.carry == Carry::Wheelchair && input.kind != 2 {
                AnimInput {
                    kind: 2,
                    seat_height: belongings::WHEELCHAIR_SEAT,
                    smooth: true,
                    ..input
                }
            } else {
                input
            };
            let ev = p.anim.advance(&p.ty.omsi, &input);
            // a foot down inside a vehicle: the link's step sound (outside there are none)
            if let (true, Some((bus, pack))) = (ev.step, footstep) {
                self.footfalls.push(Footfall {
                    position: p.position,
                    inside: true,
                    own_bus: bus == BusId::Player,
                    pack: Some(pack),
                });
            }
        }
    }
}
