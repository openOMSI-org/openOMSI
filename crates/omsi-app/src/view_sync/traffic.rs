//! What the traffic shows: the GPU side of the AI vehicles, their drivers and the
//! traffic lamps.
//!
//! The renders live in `TrafficView` (`SimView::traffic`, apart from the `Traffic`). The
//! traffic's own calls that put a car on the road or take one off (population, timetable
//! departures, trains, the LAN mirror, its step) do not touch them: they write down
//! `TrafficEvent`s (`Traffic::events`), which [`apply_traffic`] replays in their order -
//! right after the call that made them, so that the renderer sees the same calls in the
//! same order as when those calls made the renders themselves. Everything else - parked
//! cars, lamps, drivers, the cars' transforms, materials and script textures - is brought
//! up to date by the view sync (`view_sync::sync`, `Traffic::sync`).

use crate::scene::{VehicleRender, World};
use crate::traffic::Traffic;
use hashbrown::{HashMap, HashSet};
use omsi_render::{Renderer, Scene};
use omsi_sim::VehicleType;
use omsi_sim::traffic::TrafficLightController;
use omsi_sim::view_events::{CarLooks, FrameSnapshot, LookLimits, PartFrame, TrafficEvent};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const SCRIPT_UPLOAD_BUDGET: usize = 4 << 20;

/// Within this distance (m) of the camera a timetable bus has its driver at the wheel.
pub(super) const DRIVER_NEAR: f64 = 70.0;

/// How near an articulated AI bus has to be for its bellows to be reshaped as its joint
/// turns (m): the fold of the bend is a few centimetres, which is a screen pixel or more
/// within this range - farther out it is not worth a mesh update every frame it steers.
pub(super) const SKIN_DISTANCE: f64 = 200.0;

/// What an AI car looks like on the screen: the render of its body and those of its
/// coupled parts (trailers, rear sections, the cars of a train), in their order.
pub(crate) struct CarRender {
    pub(crate) body: VehicleRender,
    pub(crate) trailers: Vec<VehicleRender>,
    /// The car's string variables as the snapshots sent them (`CarLooks::str_changes`).
    pub(crate) strs: Vec<String>,
}

/// The GPU side of the traffic, kept apart from the simulation: the cars' renders by car
/// id, and the drivers of the timetable buses.
#[derive(Default)]
pub(crate) struct TrafficView {
    cars: HashMap<u64, CarRender>,
    /// Renders of cars that have gone, given back at the next `sync`.
    released: Vec<VehicleRender>,
    /// Renders put aside while their car is made anew under its id (`TrafficEvent::Detached`).
    detached: Vec<(u64, CarRender)>,
    /// The drivers at the wheel of the timetable buses near the camera, by car id (see
    /// `driver.rs`; made within `DRIVER_NEAR` m of the camera, let go beyond twice that).
    drivers: HashMap<u64, crate::driver::DriverFigure>,
    /// Figures let go by their bus, hidden, for the next one (their GPU meshes stay).
    driver_pool: Vec<crate::driver::DriverFigure>,
    /// The bus whose driver is being read by a worker, and whether it is done.
    driver_read: Option<(u64, Arc<AtomicBool>)>,
    riders: super::riders::Riders,
    /// The player's driver just waved, from here, driving this way (#1920).
    pub(crate) waved: Option<(glam::DVec3, glam::DVec2)>,
    /// The buses near whose driver has had the player to greet (`TrafficSim::drivers_greet`).
    greeted: HashSet<u64>,
    /// The pairs of buses near whose drivers have met (the smaller id first).
    met: HashSet<(u64, u64)>,
    /// The parts of a timetable's bus are built one picture after it was put on the road,
    /// and first brought up to date one later: all in one picture was a hitch on a phone.
    pub(crate) spread: bool,
    /// The timetable did something this picture, for the next one to follow.
    pub(crate) hold: bool,
    late: bool,
    /// The cars built this picture, not shown yet.
    fresh: HashSet<u64>,
}

/// Whether the driver of bus `id` has been read; if not, `read` starts it once the last one
/// is done. A bus without a driver's seat (None) leaves the others' reading alone.
fn driver_is_read(
    reading: &mut Option<(u64, Arc<AtomicBool>)>,
    id: u64,
    read: impl FnOnce() -> Option<Arc<AtomicBool>>,
) -> bool {
    if reading
        .as_ref()
        .is_some_and(|r| !r.1.load(Ordering::Acquire))
    {
        return false;
    }
    if reading.take_if(|r| r.0 == id).is_some() {
        return true;
    }
    if let Some(done) = read() {
        *reading = Some((id, done));
    }
    false
}

/// The cars the timetable put out alone, unseen: not where a train that is on the road was
/// made anew (it would be gone for a picture).
fn put_out(events: &[TrafficEvent]) -> HashSet<u64> {
    if events
        .iter()
        .any(|e| matches!(e, TrafficEvent::Detached { .. }))
    {
        return HashSet::new();
    }
    events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::Spawned { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

/// The cars whose renders, or a coupled car's, are still to be made or made anew from
/// `events` (they wait, see `TrafficView::hold`).
fn unmade(events: &[TrafficEvent]) -> HashSet<u64> {
    events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::Spawned { id, .. }
            | TrafficEvent::Detached { id }
            | TrafficEvent::TrailerAdded { id, .. }
            | TrafficEvent::TrailersReleased { id } => Some(*id),
            _ => None,
        })
        .collect()
}

/// How far off (m) a bus driver sees the player's wave.
const WAVE_SEEN: f64 = 60.0;
/// The furthest a waving driver turns the head (degrees): the bus is still driven.
const WAVE_LOOK: f64 = 22.0;

/// Whether the driver of bus `id` greets the player now met (`met`): two drivers in three,
/// once for as long as the bus stays near.
fn greets(greeted: &mut HashSet<u64>, id: u64, met: bool) -> bool {
    met && greeted.insert(id) && id % 3 != 0
}

/// How far to the side (degrees, to the right) a driver at `from`, driving towards `way`,
/// turns the head to the bus at `to`.
fn look_at(from: glam::DVec3, way: glam::DVec2, to: glam::DVec3) -> f32 {
    let to = (to - from).truncate();
    let side = way.perp_dot(to).atan2(way.dot(to)).to_degrees();
    // (it is much further to the side by the time the hand is up)
    -(side.abs().clamp(8.0, WAVE_LOOK) * side.signum()) as f32
}

/// The drivers who raise a hand to each other now (#4651), of the buses `buses` (id, place,
/// the way it drives), and whom to: each pair once for as long as both are near, two pairs in
/// three.
fn greet_each_other(
    met: &mut HashSet<(u64, u64)>,
    buses: &[(u64, glam::DVec3, glam::DVec2)],
) -> HashMap<u64, glam::DVec3> {
    let mut waving = HashMap::new();
    for (k, a) in buses.iter().enumerate() {
        for b in &buses[k + 1..] {
            let pair = (a.0.min(b.0), a.0.max(b.0));
            if meets(a.1, a.2, b.1, b.2) && met.insert(pair) && (pair.0 ^ pair.1) % 3 != 0 {
                waving.extend([(a.0, b.1), (b.0, a.1)]);
            }
        }
    }
    waving
}

/// Whether the driver of a bus at `bus`, driving towards `way`, has somebody who waves from
/// `from`, driving towards `heading`, coming the other way: ahead of both, near by.
fn meets(from: glam::DVec3, heading: glam::DVec2, bus: glam::DVec3, way: glam::DVec2) -> bool {
    let to = (bus - from).truncate();
    to.length() < WAVE_SEEN && to.dot(heading) > 0.0 && to.dot(way) < 0.0 && heading.dot(way) < -0.5
}

impl TrafficView {
    pub(crate) fn car(&self, id: u64) -> Option<&CarRender> {
        self.cars.get(&id)
    } // car `id`'s renders
    /// The renders of the car `id` that has just been put on the road.
    pub(crate) fn insert(&mut self, id: u64, render: CarRender) {
        if let Some(old) = self.cars.insert(id, render) {
            log::warn!("traffic: two cars with id {id}; the renders of the first are let go");
            self.released.push(old.body);
            self.released.extend(old.trailers);
        }
    }

    /// Car `id` has gone: its renders go back to the world at the next sync.
    pub(crate) fn retire(&mut self, id: u64) {
        if let Some(r) = self.cars.remove(&id) {
            self.released.push(r.body);
            self.released.extend(r.trailers);
        }
    }

    /// Car `id` has gone: its renders go back to the world now.
    pub(crate) fn release_car(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        id: u64,
    ) {
        if let Some(r) = self.cars.remove(&id) {
            release_car_render(world, renderer, scene, r);
        }
    }

    /// Couple another part of type `t` to car `id`'s picture.
    pub(crate) fn add_trailer(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        id: u64,
        t: &Arc<VehicleType>,
    ) {
        if let Some(r) = self.cars.get_mut(&id) {
            r.trailers.push(world.add_vehicle_shared_lod(
                renderer,
                scene,
                t,
                None,
                Some(&r.body),
                true,
            ));
        }
    }

    /// Let the renders of car `id`'s coupled parts go now (it gets others).
    pub(crate) fn release_trailers(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        id: u64,
    ) {
        if let Some(r) = self.cars.get_mut(&id) {
            for t in r.trailers.drain(..) {
                world.release_vehicle(renderer, scene, t);
            }
        }
    }

    /// The renderer instances of the cars, by car id in its order, each car's body first
    /// (`OMSI_SCENE_DIGEST`).
    pub(crate) fn instances(&self) -> Vec<(u64, usize)> {
        let mut ids: Vec<u64> = self.cars.keys().copied().collect();
        ids.sort_unstable();
        let mut out = Vec::new();
        for id in ids {
            let r = &self.cars[&id];
            for part in std::iter::once(&r.body).chain(&r.trailers) {
                out.extend(part.instances.iter().map(|i| (id, *i)));
            }
        }
        out
    }

    /// Follow one thing the traffic did (see [`TrafficEvent`]).
    pub(crate) fn apply(
        &mut self,
        event: TrafficEvent,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        match event {
            TrafficEvent::Spawned {
                id,
                ty,
                scheme,
                trailers,
            } => {
                let body = world.add_vehicle_shared_lod(renderer, scene, &ty, scheme, None, true);
                let trailers = trailers
                    .iter()
                    .map(|(t, scheme)| {
                        world.add_vehicle_shared_lod(renderer, scene, t, *scheme, Some(&body), true)
                    })
                    .collect();
                self.insert(
                    id,
                    CarRender {
                        body,
                        trailers,
                        strs: Vec::new(),
                    },
                );
            }
            TrafficEvent::Released { id } => self.release_car(world, renderer, scene, id),
            TrafficEvent::Retired { id } => self.retire(id),
            TrafficEvent::Detached { id } => {
                if let Some(r) = self.cars.remove(&id) {
                    self.detached.push((id, r));
                }
            }
            TrafficEvent::DetachedReleased { id } => {
                if let Some(k) = self.detached.iter().position(|(d, _)| *d == id) {
                    let (_, r) = self.detached.swap_remove(k);
                    release_car_render(world, renderer, scene, r);
                }
            }
            TrafficEvent::TrailerAdded { id, ty } => {
                self.add_trailer(world, renderer, scene, id, &ty)
            }
            TrafficEvent::TrailersReleased { id } => {
                self.release_trailers(world, renderer, scene, id)
            }
            TrafficEvent::ParkedDeparted { instances } => {
                crate::scene::show_parked_instances(renderer, scene, &instances, false)
            }
            TrafficEvent::ParkedReturned { instances } => {
                crate::scene::show_parked_instances(renderer, scene, &instances, true)
            }
        }
    }
}

/// Bring the renderer up to what the traffic's calls did since the last time: replay
/// `Traffic::events` in their order (see [`TrafficEvent`]). Called right after each call
/// that can put cars on the road or take them off, where those calls used to make the
/// renderer calls themselves.
pub(crate) fn apply_traffic(
    t: &mut Traffic,
    view: &mut TrafficView,
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
) {
    if t.events.is_empty() {
        return;
    }
    for e in std::mem::take(&mut t.events) {
        view.apply(e, world, renderer, scene);
    }
}

/// Give the renders of a car back to the world, its body first.
pub(crate) fn release_car_render(
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
    r: CarRender,
) {
    for r in std::iter::once(r.body).chain(r.trailers) {
        world.release_vehicle(renderer, scene, r);
    }
}

impl Traffic {
    /// The random traffic's vehicle sets read and uploaded, a few at a time, with the texture
    /// budget kept between them (`centers`: where the player starts, none for no budget; see
    /// [`crate::memory::keep_texture_budget_while_loading`]).
    pub fn precache_random(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        centers: &[glam::DVec3],
        cut_at: &mut Option<std::time::Instant>,
    ) {
        let t0 = std::time::Instant::now();
        let sets = self.standing_sets();
        let mut shrunk = 0;
        for chunk in sets.chunks(3) {
            world.prefetch_vehicle_sets(renderer, chunk);
            for (ty, scheme) in chunk {
                world.precache_vehicle(renderer, scene, ty, *scheme);
            }
            shrunk += crate::memory::keep_texture_budget_while_loading(
                world, renderer, scene, centers, cut_at,
            );
            // (the staging copies of the uploads let go before the next sets: see
            // `Renderer::flush_uploads`)
            renderer.flush_uploads();
        }
        if shrunk > 0 {
            log::info!(
                "traffic: {shrunk} textures made smaller or sent to be read again on the way to keep the texture budget"
            );
        }
        world.forget_prefetched();
        for (ty, _) in &sets {
            self.prime_pull_out_room(ty, false);
        }
        log::info!(
            "traffic: {} vehicle/paint sets of the random traffic read and uploaded in {:.1} s",
            sets.len(),
            t0.elapsed().as_secs_f32()
        );
    }

    /// The drivers of the timetable buses near the camera: made when a bus comes within
    /// `DRIVER_NEAR`, posed every sync, let go when it is twice that far or gone. They read
    /// their buses from the snapshot (`TrafficSim::snapshot_drivers`).
    pub(super) fn sync_drivers(
        &mut self,
        view: &mut TrafficView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        self.sim
            .snapshot_drivers(&mut self.snapshot, DRIVER_NEAR * 2.0);
        let snap = &self.snapshot;
        let Some(eye) = snap.drivers_eye() else {
            return;
        };
        let dt = snap.drivers_dt().max(1.0 / 120.0);
        let mut keep: HashSet<u64> = HashSet::with_capacity(view.drivers.len());
        let waved = view.waved.take();
        let player = self.sim.player.filter(|_| self.sim.drivers_greet).map(|p| {
            let h = p.1.to_radians();
            (p.0, glam::DVec2::new(h.sin(), h.cos()))
        });
        let way_of = |bus: &omsi_sim::view_events::DriverFrame| {
            bus.rotation.y_axis.truncate().as_dvec3().truncate()
        };
        let mut waving = HashMap::new();
        if self.sim.drivers_greet {
            // (only those whose driver is drawn: a handful round the camera)
            let drawn: Vec<_> = snap
                .driver_buses()
                .iter()
                .filter(|b| view.drivers.contains_key(&b.id))
                .map(|b| (b.id, b.position, way_of(b)))
                .collect();
            waving = greet_each_other(&mut view.met, &drawn);
        }
        view.riders.sync(snap, world, renderer, scene);
        for bus in snap.driver_buses().iter().filter(|b| !b.cyclist) {
            let car = crate::driver::SnapshotBus { snap, bus };
            keep.insert(bus.id);
            if !view.drivers.contains_key(&bus.id) {
                if (bus.position - eye).length_squared() > DRIVER_NEAR * DRIVER_NEAR {
                    continue;
                }
                let figure = match view.driver_pool.pop() {
                    Some(mut f) => {
                        if f.attach(&car) {
                            Some(f)
                        } else {
                            view.driver_pool.push(f);
                            None
                        }
                    }
                    None => {
                        let read = || crate::driver::DriverFigure::read_ahead(world, &car, bus.id);
                        if view.spread && !driver_is_read(&mut view.driver_read, bus.id, read) {
                            continue;
                        }
                        crate::driver::DriverFigure::new(world, renderer, scene, &car, bus.id)
                    }
                };
                match figure {
                    Some(f) => {
                        view.drivers.insert(bus.id, f);
                    }
                    None => continue,
                }
            }
            if let (Some(f), Some(r)) = (view.drivers.get_mut(&bus.id), view.cars.get(&bus.id)) {
                let way = way_of(bus);
                let seen = |by: Option<(glam::DVec3, glam::DVec2)>| {
                    by.is_some_and(|(from, heading)| meets(from, heading, bus.position, way))
                };
                let greets_player = greets(&mut view.greeted, bus.id, seen(player));
                let to = match (waved.filter(|_| seen(waved)), player) {
                    (Some((from, _)), _) => Some(from),
                    (_, Some((from, _))) if greets_player => Some(from),
                    _ => waving.get(&bus.id).copied(),
                };
                if let Some(to) = to {
                    // (a moment to see it and wave back)
                    let delay = 0.4 + (bus.id % 5) as f32 * 0.1;
                    // (`greets` leaves out every third id)
                    let kind = (bus.id / 3) as u32;
                    f.wave(delay, kind, look_at(bus.position, way, to));
                }
                f.update(renderer, scene, &car, &r.body, dt, true, false);
            }
        }
        let gone: Vec<u64> = view
            .drivers
            .keys()
            .copied()
            .filter(|id| !keep.contains(id))
            .collect();
        for id in gone {
            if let Some(mut f) = view.drivers.remove(&id) {
                f.hide(renderer, scene);
                view.driver_pool.push(f);
            }
        }
        view.greeted.retain(|id| keep.contains(id));
        view.met
            .retain(|(a, b)| keep.contains(a) && keep.contains(b));
    }

    pub(super) fn sync(
        &mut self,
        view: &mut TrafficView,
        world: &World,
        scenery: &mut omsi_sim::scenery::SceneryState,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        self.sync_world(view, world, renderer, scene);
        self.sync_drawn(view, world, scenery, renderer, scene);
    }

    /// What every tick needs: cars that have parked (the simulation takes them off) leave
    /// their parked object in their place from now on, and the renders of cars gone go back
    /// to the world.
    pub(super) fn sync_world(
        &mut self,
        view: &mut TrafficView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        self.settle_parked(world);
        view.fresh.clear();
        if std::mem::take(&mut view.hold) {
            view.late = true;
            return;
        }
        if std::mem::take(&mut view.late) {
            view.fresh = put_out(&self.events);
        }
        apply_traffic(self, view, world, renderer, scene);
        for id in &view.fresh {
            if let Some(r) = view.cars.get_mut(id) {
                r.body.signs_may_wait();
                r.trailers
                    .iter_mut()
                    .for_each(VehicleRender::signs_may_wait);
            }
        }
        for r in std::mem::take(&mut view.released) {
            world.release_vehicle(renderer, scene, r);
        }
    }

    /// What only the picture needs, once a frame: the drivers, the lamps and the cars'
    /// transforms, materials and script textures.
    pub(super) fn sync_drawn(
        &mut self,
        view: &mut TrafficView,
        world: &World,
        scenery: &mut omsi_sim::scenery::SceneryState,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        // (drawn between the traffic's last two steps, where this frame falls: see
        // `TrafficSim::advance`; back where they stand once drawn)
        self.sim.show_between_at(self.drawn_behind);
        // where the cars and their meshes are drawn, as data (`FrameSnapshot`)
        self.sim.snapshot_into(&mut self.snapshot);
        // (a sign's text is handed over once: taken before there is something to show it on,
        // it was lost and the bus drove with a blank sign, #5465)
        let unmade = unmade(&self.events);
        for c in &mut self.snapshot.cars {
            c.shown &= !view.fresh.contains(&c.id) && view.cars.contains_key(&c.id);
            c.waits = unmade.contains(&c.id);
        }
        self.sync_drivers(view, world, renderer, scene);
        self.sync_lamps(world, scenery, renderer, scene);
        self.sync_cars(view, world, renderer, scene);
        self.sim.show_actual();
    }

    /// Where vehicle `id` is drawn this frame (its place and heading), between its last two
    /// ticks; where the simulation has it while it is out of sight.
    pub(crate) fn drawn_pose(&self, id: u64) -> Option<(glam::DVec3, f64)> {
        let frame = self.snapshot.cars.iter().find(|c| c.id == id);
        let body = frame.and_then(|c| self.snapshot.parts(c).first());
        let sim = self.sim.car_pose(id)?;
        Some(body.map_or(sim, |b| {
            let way = b.rotation.y_axis;
            (b.position, f64::from(way.x.atan2(way.y)).to_degrees())
        }))
    }

    pub(crate) fn follow_drawn(&self, view: &TrafficView, renderer: &Renderer, scene: &mut Scene) {
        let snap = &self.snapshot;
        if snap.cars.is_empty() {
            return;
        }
        let mut index: Option<HashMap<u64, usize>> = None;
        for (k, frame) in snap.cars.iter().enumerate() {
            let Some(looks) = snap.looks(frame).filter(|_| frame.shown) else {
                continue;
            };
            let Some(r) = view.cars.get(&frame.id) else {
                continue;
            };
            let i = match self.sim.cars.get(k) {
                Some(c) if c.id == frame.id => k,
                _ => match index
                    .get_or_insert_with(|| {
                        self.sim
                            .cars
                            .iter()
                            .enumerate()
                            .map(|(i, c)| (c.id, i))
                            .collect()
                    })
                    .get(&frame.id)
                {
                    Some(&i) => i,
                    None => continue,
                },
            };
            let v = &self.sim.cars[i].vehicle;
            let parts = snap.parts(frame);
            if r.body.hidden || parts.len() != 1 + v.trailers.len() {
                continue;
            }
            let now = std::iter::once((v.position, v.body_rotation()))
                .chain(v.trailers.iter().map(|t| (t.position, t.body_rotation())));
            let mut moved = false;
            for (j, ((part, (position, rot)), render)) in parts
                .iter()
                .zip(now)
                .zip(std::iter::once(&r.body).chain(&r.trailers))
                .enumerate()
            {
                let meshes = snap.meshes(part);
                if part.position == position && part.rotation == rot {
                    let already_at_pose = match (render.instances.first(), meshes.first()) {
                        (Some(&inst), Some(m)) => {
                            let s = &scene.instances[inst];
                            s.origin == position && s.transform == m.local
                        }
                        _ => render.far.first().is_none_or(|&inst| {
                            let s = &scene.instances[inst];
                            s.origin == position && s.transform == rot
                        }),
                    };
                    if already_at_pose {
                        continue;
                    }
                }
                moved = true;
                let turn = rot * part.rotation.inverse();
                for (inst, m) in render.instances.iter().zip(meshes) {
                    renderer.set_transform(scene, *inst, position, turn * m.local);
                }
                for inst in &render.far {
                    renderer.set_transform(scene, *inst, position, rot);
                }
                let lamps = snap.lamps(looks, j);
                crate::scene::sync_interior_lamps(
                    renderer,
                    scene,
                    &part.ty,
                    position,
                    rot,
                    |li| lamps.get(li).copied().unwrap_or(false),
                    render,
                );
                let local = |m: usize| {
                    meshes
                        .get(m)
                        .map_or(glam::Mat4::IDENTITY, |f| turn * f.local)
                };
                crate::view_sync::vehicle_damage::place_cracks(
                    renderer, scene, render, position, local,
                );
            }
            if moved {
                if let Some(d) = view.drivers.get(&frame.id) {
                    d.follow(renderer, scene, v.position, v.body_rotation());
                }
            }
        }
    }

    /// The traffic light lamps (see `sync`).
    fn sync_lamps(
        &mut self,
        world: &World,
        scenery: &mut omsi_sim::scenery::SceneryState,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        // (the lamps' scripts are the simulation's: it takes the lamps placed since first)
        world.scenery_sync(scenery);
        let lamps = &mut scenery.lamps;
        // traffic light lamps: the lamp's script (or the stock rules) turns the state of its
        // light into the `[visible] red|yellow|green 1` meshes and the coronas, and moves
        // what it animates (a barrier arm); it runs on the time since the last sync (an
        // offscreen run syncs only for its pictures)
        let frame_dt = std::mem::take(&mut self.sim.lamp_dt);
        let near = self.sim.viewer.map(|v| v.pos);
        let debug_lamps = omsi_cfg::flags::OMSI_DEBUG_LAMPS.is_set();
        // Far lamps take turns: each one every `LAMP_TURNS`th frame, its script run on the
        // time it was owed. All of them in 1.2 km, every frame, one after the other on the
        // frame's thread, were a good part of the traffic's frame; a lamp 300 m off that
        // changes a frame or three late shows nobody anything (a moving barrier always runs).
        self.lamp_turn = self.lamp_turn.wrapping_add(1);
        if self.lamp_owed.len() > 8192 {
            self.lamp_owed.clear();
        }
        for lamp in world.light_objects.lock().iter_mut() {
            if debug_lamps && lamp.animated {
                log::info!(
                    "moving lamp at ({:.1}, {:.1}), {:.0} m from the viewer",
                    lamp.pos.x,
                    lamp.pos.y,
                    near.map(|p| (lamp.pos - p).length()).unwrap_or(0.0)
                );
            }
            let dist_sq = near.map(|p| (lamp.pos - p).length_squared()).unwrap_or(0.0);
            if dist_sq > 1200.0 * 1200.0 {
                continue;
            }
            let key = lamp
                .script
                .map(|k| k as usize)
                .unwrap_or(lamp.parent as usize ^ lamp.index);
            if dist_sq > LAMP_NEAR * LAMP_NEAR
                && !lamp.animated
                && !lamp_turn_now(key, self.lamp_turn)
            {
                if lamp.script.is_some() {
                    *self.lamp_owed.entry(key).or_default() += frame_dt;
                }
                continue;
            }
            let dt = frame_dt + self.lamp_owed.remove(&key).unwrap_or(0.0);
            let (state, request) = match self
                .controller_of_object
                .get(&lamp.parent)
                .and_then(|&c| self.sim.lights.get(c))
            {
                Some(ctl) if lamp.any_light && ctl.lights.len() > 1 => {
                    // the most open of the crossing's lights (see `LightObject::any_light`)
                    let open = |s: i32| match s {
                        6..=8 => 3,
                        3..=5 => 2,
                        9..=11 => 1,
                        0..=2 => 0,
                        _ => -1,
                    };
                    let li = (0..ctl.lights.len())
                        .max_by_key(|&i| open(ctl.state(i)))
                        .unwrap_or(0);
                    (ctl.state(li), ctl.request.iter().any(|r| *r))
                }
                Some(ctl) => (
                    ctl.state(lamp.index),
                    ctl.request.get(lamp.index).copied().unwrap_or(false),
                ),
                // a lamp that names no crossing, or one whose crossing has no program,
                // reads the engine's dummy (see `UNLINKED_PHASE`): red, as in OMSI
                None => (omsi_sim::traffic::UNLINKED_PHASE, false),
            };
            let (r, y, g) = TrafficLightController::lamps(state);
            if let Some(s) = lamp.script.and_then(|k| lamps.get_mut(k)) {
                let vars = omsi_sim::scenery::SceneryVars {
                    nightlight: self.sim.night as i32 as f32,
                    in_use: 1.0,
                    traffic_light_phase: state as f32,
                    traffic_light_approach: request as i32 as f32,
                    switch: None,
                };
                s.update(dt, &vars);
                // `OMSI_DEBUG_LAMPS`: where the moving lamps are (barriers) and how far their
                // meshes are turned, each time the lamps are updated
                if lamp.animated && debug_lamps {
                    let turn = s
                        .mesh_transforms
                        .iter()
                        .map(|m| {
                            let (_, r, _) = m.to_scale_rotation_translation();
                            r.to_axis_angle().1.to_degrees()
                        })
                        .fold(0.0f32, f32::max);
                    log::info!(
                        "lamp at ({:.1}, {:.1}): light state {:?} (crossing {:?}, light {}{}), meshes turned up to {turn:.0} deg",
                        lamp.pos.x,
                        lamp.pos.y,
                        vars.traffic_light_phase,
                        self.sim.controller_of_object.get(&lamp.parent),
                        lamp.index,
                        if lamp.any_light { ", any" } else { "" }
                    );
                }
                if lamp.animated {
                    for (i, (inst, _)) in lamp.instances.iter().enumerate() {
                        if let Some(m) = s.mesh_transforms.get(i) {
                            renderer.set_transform(scene, *inst, lamp.pos, lamp.xf * *m);
                        }
                    }
                    // the lights go with their meshes (a barrier's lamps rise with its arm)
                    for (c, (mi, local, dir)) in lamp.coronas.iter_mut().zip(&lamp.corona_mesh) {
                        if let Some(m) = s.mesh_transforms.get(*mi) {
                            let xf = lamp.xf * *m;
                            c.0.position = lamp.pos + xf.transform_point3(*local).as_dvec3();
                            if *dir != glam::Vec3::ZERO {
                                c.0.direction = xf.transform_vector3(*dir).normalize_or_zero();
                            }
                        }
                    }
                }
            }
            if !lamp.texts.is_empty() {
                if let Some(s) = lamp.script.and_then(|k| lamps.get_mut(k)) {
                    let _ = s.take_refresh_strings();
                    for (tex, st) in lamp
                        .texts
                        .iter_mut()
                        .filter(|(_, st)| dist_sq < TEXT_NEAR * TEXT_NEAR || st.last_text.is_none())
                    {
                        let text = s.str_var(st.def.variable.trim()).to_string();
                        if st.update(&text) {
                            if let Some(rgba) = st.pending.take() {
                                let (w, h) =
                                    (st.def.width.max(1) as u32, st.def.height.max(1) as u32);
                                renderer.update_texture_mips_rebound(
                                    scene,
                                    *tex,
                                    &omsi_texture::Image {
                                        width: w,
                                        height: h,
                                        rgba,
                                        has_alpha: true,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            if !lamp.animated {
                let mut sig = 0xcbf2_9ce4_8422_2325u64;
                let mix = |h: &mut u64, x: u64| {
                    *h = (*h ^ x).wrapping_mul(0x0000_0100_0000_01b3);
                };
                mix(&mut sig, state as u64);
                mix(&mut sig, request as u64);
                if let Some(s) = lamp.script.and_then(|k| lamps.get(k)) {
                    for v in &s.state.vars {
                        mix(&mut sig, v.to_bits() as u64);
                    }
                }
                if lamp.shown == Some(sig) {
                    continue;
                }
                lamp.shown = Some(sig);
            }
            let scripted = |lamp: &crate::scene::LightObject, var: &str| -> Option<f32> {
                // Custom signals can shift phases or blink the standard channels (Numazu
                // pedestrian lamps). Use their script outputs whenever they are available.
                lamp.script.and_then(|k| lamps.get(k)).and_then(|s| {
                    // A failed/missing script can still have a varlist of zeroes. Keep
                    // stock fallback behaviour if it has no runnable frame block.
                    if s.program.frame.is_empty() {
                        None
                    } else {
                        s.var(var)
                    }
                })
            };
            let raw_value = |lamp: &crate::scene::LightObject, var: &str| -> f32 {
                crate::scene::traffic_lamp_value(
                    var,
                    scripted(lamp, var),
                    crate::scene::standard_traffic_lamp(var, r, y, g, request),
                )
            };
            // A lamp mixing a scripted channel with the phase's can show red and green at
            // once; keep the stop aspect in that case.
            let scripted_red = scripted(lamp, "red");
            let red = crate::scene::traffic_lamp_value(
                "red",
                scripted_red,
                crate::scene::standard_traffic_lamp("red", r, y, g, request),
            );
            let red_on = red_masks_green(
                scripted_red.is_some(),
                scripted(lamp, "green").is_some(),
                red,
            );
            let value = |lamp: &crate::scene::LightObject, var: &str| -> f32 {
                let green = matches!(
                    var.trim().to_ascii_lowercase().as_str(),
                    "green" | "gruen" | "grün"
                );
                let v = raw_value(lamp, var);
                if green && red_on { 0.0 } else { v }
            };
            // Traffic lamps do not enter World's ordinary scripted-object update path.
            // Switch their materials here too, so [matl_item] nightmaps light the LEDs.
            for (inst, slot, base, item, var) in &lamp.variants {
                renderer.set_material(
                    scene,
                    *inst,
                    *slot,
                    if crate::scene::change_picks_item(value(lamp, var)) {
                        *item
                    } else {
                        *base
                    },
                );
            }
            for k in 0..lamp.coronas.len() {
                let v = value(lamp, &lamp.coronas[k].1);
                lamp.lit[k] = v;
            }
            for (k, (inst, cond)) in lamp.instances.iter().enumerate() {
                let visible = match cond {
                    Some((var, want)) => (value(lamp, var) - want).abs() < 0.5,
                    None => true,
                };
                // lenses switched by their material instead (`[alphascale]` and
                // `[matl_lightmap]` on the lamp's variables, #826)
                match lamp.slots.get(k).filter(|s| !s.is_empty()) {
                    Some(slots) => {
                        let known = |v: &str| -> Option<f32> {
                            let scripted = lamp.script.and_then(|k| lamps.get(k)).and_then(|s| {
                                if s.program.frame.is_empty() {
                                    None
                                } else {
                                    s.var(v)
                                }
                            });
                            let raw =
                                scripted
                                    .or_else(|| v.trim().parse::<f32>().ok())
                                    .or_else(|| {
                                        crate::scene::standard_traffic_lamp(v, r, y, g, request)
                                    });
                            let green = matches!(
                                v.trim().to_ascii_lowercase().as_str(),
                                "green" | "gruen" | "grün"
                            );
                            raw.map(|value| if green && red_on { 0.0 } else { value })
                        };
                        let (alpha, light) = slots.values(&known);
                        renderer.set_params(scene, *inst, &alpha, visible, &[]);
                        renderer.set_slot_light(scene, *inst, &light);
                    }
                    None => renderer.set_params(scene, *inst, &[], visible, &[]),
                }
            }
        }
    }

    /// The AI vehicles' pictures: where they stand, their materials, their script
    /// textures (see `sync`). What the simulation does for them (their pages and text
    /// textures run, the uploads, cracks and dents taken, the bellows reshaped) is taken into
    /// the snapshot first (`TrafficSim::snapshot_looks`); the renderer is then given the
    /// same calls in the same order as when it was done car by car here.
    fn sync_cars(
        &mut self,
        view: &mut TrafficView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        // `Envir_Brightness`, which Omsi.exe sets for every road vehicle as for the
        // player's: the stock buses fade their windows by it at night (left at the engine's
        // default of 1, an AI bus under the street lamps kept its daytime brown glass)
        if let Some(d) = self.sim.daylight {
            for c in self.sim.cars.iter_mut().filter(|c| c.vehicle.ai_visuals) {
                let b = d.envir_brightness(world.light_map_light_at(c.vehicle.position));
                c.vehicle.set_var("Envir_Brightness", b);
            }
        }
        // A far car's script textures (its destination sign) stay as they are drawn: OMSI
        // shows them at any distance its model level has them. (They were stood in for by
        // their mean colour beyond 50 m, and every timetable bus coming up the street had
        // a blank sign until it was almost there.) What a far car's scripts redraw goes to
        // the GPU at most every half second, a slice of the cars per frame.
        let limits = LookLimits {
            displays_far: crate::scene::DISPLAYS_FAR,
            skin_distance: SKIN_DISTANCE,
            upload_budget: SCRIPT_UPLOAD_BUDGET,
        };
        self.sim
            .snapshot_looks(&mut self.snapshot, &mut self.looks, &limits);
        let snap = &self.snapshot;
        // (a train about to be made anew stays for this picture as it was drawn)
        for frame in snap.cars.iter().filter(|c| !c.waits) {
            let Some(r) = view.cars.get_mut(&frame.id) else {
                continue;
            };
            // out of sight (`tick` decided): hidden once, then left alone until it comes
            // into view again - its many per-mesh updates were a third of this stage
            let Some(looks) = snap.looks(frame).filter(|_| frame.shown) else {
                if !r.body.hidden {
                    r.body.hidden = true;
                    for inst in r.body.instances.iter().chain(&r.body.far).chain(
                        r.trailers
                            .iter()
                            .flat_map(|r| r.instances.iter().chain(&r.far)),
                    ) {
                        renderer.set_params(scene, *inst, &[], false, &[]);
                    }
                }
                continue;
            };
            r.body.hidden = false;
            show_looks(renderer, scene, snap, snap.parts(frame), looks, r);
            // where the body and its coupled parts stand and how their meshes are drawn: from
            // the snapshot (the body first, then the parts, as their renders go)
            for (part, r) in snap
                .parts(frame)
                .iter()
                .zip(std::iter::once(&r.body).chain(r.trailers.iter()))
            {
                pose_part(
                    renderer,
                    scene,
                    snap,
                    part,
                    r,
                    self.ridden == Some(frame.id),
                );
            }
        }
    }
}

/// Bring car `r`'s renders to its looks in the snapshot (`parts`: its body, then its coupled
/// parts): interior lamps, pictures, switched materials, cracks and dents, bellows - in the
/// order the view sync gave the renderer these calls when it read the car itself.
fn show_looks(
    renderer: &Renderer,
    scene: &mut Scene,
    snap: &FrameSnapshot,
    parts: &[PartFrame],
    looks: &CarLooks,
    r: &mut CarRender,
) {
    let Some(body) = parts.first() else { return };
    for (i, s) in &looks.str_changes {
        let i = *i as usize;
        if r.strs.len() <= i {
            r.strs.resize(i + 1, String::new());
        }
        r.strs[i].clone_from(s);
    }
    let vars = crate::scene::CarVars {
        ty: &looks.ty,
        index: &looks.var_index,
        vars: snap.vars(looks),
        strs: &r.strs,
    };
    let text = |renderer: &Renderer, scene: &mut Scene, render: &VehicleRender, part: u32| {
        for (_, i, width, height, rgba) in looks.text_uploads.iter().filter(|u| u.0 == part) {
            if let Some(Some(tex)) = render.text_textures.get(*i) {
                if renderer.update_display(scene, *tex, (*width, *height), rgba, true) {
                    renderer.rebind_textures(scene, &[*tex]);
                }
            }
        }
    };
    // the body: its interior lamps, its text and script textures, its materials, its damage
    let render = &mut r.body;
    let lamps = snap.lamps(looks, 0);
    crate::scene::sync_interior_lamps(
        renderer,
        scene,
        &looks.ty,
        body.position,
        body.rotation,
        |li| lamps.get(li).copied().unwrap_or(false),
        render,
    );
    text(renderer, scene, render, 0);
    let mut rebound = Vec::new();
    for u in &looks.script_uploads {
        let Some(Some(tex)) = render.script_textures.get(u.index) else {
            continue;
        };
        if renderer.update_display(scene, *tex, (u.width, u.height), &u.rgba, u.mipmaps) {
            rebound.push(*tex);
        }
    }
    renderer.rebind_textures(scene, &rebound);
    crate::scene::sync_materials(renderer, scene, &vars, render);
    crate::view_sync::vehicle_damage::sync_part_damage(
        renderer, scene, snap, looks, 0, body, render,
    );
    // a coupled part runs no scripts of its own: its plates, its displays and its
    // switched materials follow the leading vehicle's, as the player's own rear
    // sections do (without this an AI bus's rear section kept the blank textures and
    // the unswitched materials it was built with)
    for (k, (part, render)) in parts.iter().skip(1).zip(r.trailers.iter_mut()).enumerate() {
        let lamps = snap.lamps(looks, k + 1);
        crate::scene::sync_interior_lamps(
            renderer,
            scene,
            &part.ty,
            part.position,
            part.rotation,
            |li| lamps.get(li).copied().unwrap_or(false),
            render,
        );
        crate::scene::sync_materials(renderer, scene, &vars, render);
        text(renderer, scene, render, k as u32 + 1);
        crate::view_sync::vehicle_damage::sync_part_damage(
            renderer,
            scene,
            snap,
            looks,
            k + 1,
            part,
            render,
        );
    }
    // an articulated AI bus (timetable or random traffic) bends its bellows like the
    // player's while it is near enough for the fold to show (`SKIN_DISTANCE`; farther out its
    // shape just stays as it was, which nobody can tell from still following the road)
    for (part, mesh, pos, nrm) in &looks.skins {
        let render = if *part == 0 {
            Some(&r.body)
        } else {
            r.trailers.get(*part as usize - 1)
        };
        let (Some(render), Some(ty)) = (render, parts.get(*part as usize).map(|p| &p.ty)) else {
            continue;
        };
        if let Some((_, id, _)) = render.skinned.iter().find(|(i, _, _)| i == mesh) {
            renderer.update_mesh(scene, *id, pos, nrm, &ty.meshes[*mesh].data.uvs);
        }
    }
}

/// Bring one vehicle part's instances (`r`) to `part` of the snapshot: their transforms and
/// per-slot values.
fn pose_part(
    renderer: &Renderer,
    scene: &mut Scene,
    snap: &FrameSnapshot,
    part: &PartFrame,
    r: &VehicleRender,
    inside: bool,
) {
    let meshes = snap.meshes(part);
    // the lower levels of detail stand where the body does; the renderer draws them or the
    // full model by the vehicle's size on the screen
    for inst in &r.far {
        renderer.set_transform(scene, *inst, part.position, part.rotation);
        renderer.set_params(scene, *inst, &[], true, &[]);
    }
    for (inst, m) in r.instances.iter().zip(meshes) {
        renderer.set_transform(scene, *inst, part.position, m.local);
        // set_params already clamps opaque slots to 1.0, including on AI models
        // whose cockpit scripts left their alpha variables at zero.
        let (shown, mirror) = mesh_shown(m.viewpoint, inside);
        renderer.set_params(
            scene,
            *inst,
            snap.slot_alpha(m),
            m.visible && shown,
            snap.slot_uv(m),
        );
        renderer.set_mirror_only(scene, *inst, mirror);
        renderer.set_slot_light(scene, *inst, snap.slot_light(m));
        renderer.set_slot_night(scene, *inst, snap.slot_night(m));
        renderer.set_interior(scene, *inst, m.interior);
    }
}

fn mesh_shown(vp: i32, inside: bool) -> (bool, bool) {
    if vp == 0 {
        return (true, false);
    }
    if !inside {
        return (vp & 4 != 0, false);
    }
    let mirror = vp & 1 != 0 && vp & 2 == 0;
    (vp & 2 != 0 || mirror, mirror)
}

/// Lamps further than this from the viewer (m) are updated in turns (see `sync_lamps`).
const LAMP_NEAR: f64 = 300.0;
const TEXT_NEAR: f64 = 250.0;
/// A far lamp is updated every this many frames.
const LAMP_TURNS: u32 = 4;

fn red_masks_green(scripted_red: bool, scripted_green: bool, red: f32) -> bool {
    red >= 0.5 && !(scripted_red && scripted_green)
}

/// Is it the turn of the far lamp `key` in frame `turn`? (Spread by the key, so that every
/// frame updates about the same share of them.)
fn lamp_turn_now(key: usize, turn: u32) -> bool {
    let spread = (key as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 60;
    (turn.wrapping_add(spread as u32)) % LAMP_TURNS == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a bus coming the other way, ahead and near, sees the player's wave (#1920).
    #[test]
    fn a_wave_is_for_the_bus_coming_the_other_way() {
        use glam::{DVec2, DVec3};
        let sees = |bus: DVec3, way: DVec2| meets(DVec3::ZERO, DVec2::Y, bus, way);
        let ahead = DVec3::new(-3.5, 30.0, 0.0);
        assert!(sees(ahead, -DVec2::Y));
        assert!(!sees(ahead, DVec2::Y), "driving ahead the same way");
        assert!(!sees(ahead, DVec2::X), "crossing");
        assert!(!sees(-ahead, -DVec2::Y), "past already");
        assert!(!sees(ahead * 3.0, -DVec2::Y), "too far off");
    }

    /// A driver greets once when met, not again while the bus stays near (#1074).
    #[test]
    fn a_driver_greets_once_and_not_every_driver_does() {
        let mut greeted = HashSet::new();
        assert!(!greets(&mut greeted, 1, false), "not met yet");
        assert!(greets(&mut greeted, 1, true));
        assert!(!greets(&mut greeted, 1, true), "greeted already");
        let friendly = (0..300).filter(|&id| greets(&mut HashSet::new(), id, true));
        assert_eq!(friendly.count(), 200);
    }

    /// Two drivers who meet raise a hand to each other, once; one driving behind another or a
    /// bus far off gets none (#4651).
    #[test]
    fn drivers_who_meet_greet_each_other_once() {
        use glam::{DVec2, DVec3};
        let north = (1, DVec3::ZERO, DVec2::Y);
        let south = (4, DVec3::new(-3.5, 40.0, 0.0), -DVec2::Y);
        let behind = (6, DVec3::new(0.0, -20.0, 0.0), DVec2::Y);
        let mut met = HashSet::new();
        let both = HashMap::from([(1, south.1), (4, north.1)]);
        assert_eq!(greet_each_other(&mut met, &[north, south]), both);
        assert!(greet_each_other(&mut met, &[north, south]).is_empty());
        assert!(greet_each_other(&mut HashSet::new(), &[north, behind]).is_empty());
        assert!(look_at(north.1, north.2, south.1) < -4.0, "to the left");
        assert!(
            look_at(south.1, south.2, north.1) < -4.0,
            "and so does the other"
        );
        let far = (4, DVec3::new(-3.5, 90.0, 0.0), -DVec2::Y);
        assert!(greet_each_other(&mut HashSet::new(), &[north, far]).is_empty());
    }

    /// Bus 1 has no driver's seat, and comes first in every frame.
    #[test]
    fn a_bus_without_a_seat_does_not_keep_the_next_ones_driver_away() {
        let (mut reading, mut started) = (None, 0);
        let worker = Arc::new(AtomicBool::new(false));
        let mut frame = || {
            assert!(!driver_is_read(&mut reading, 1, || None));
            driver_is_read(&mut reading, 2, || {
                started += 1;
                Some(worker.clone())
            })
        };
        assert!(!frame());
        assert!(!frame(), "still being read");
        worker.store(true, Ordering::Release);
        assert!(frame());
        assert_eq!(started, 1);
    }

    #[test]
    fn a_train_made_anew_stays_in_sight() {
        let dir = std::env::temp_dir().join(format!("oo_put_out_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.bus"), "[model]\r\nmodel.cfg\r\n").unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        let ty = Arc::new(VehicleType::load_ai(&dir, &dir.join("a.bus")).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        let out = |id| TrafficEvent::Spawned {
            id,
            ty: ty.clone(),
            scheme: None,
            trailers: Vec::new(),
        };
        assert_eq!(put_out(&[out(3), out(5)]).len(), 2);
        assert!(put_out(&[TrafficEvent::Detached { id: 3 }, out(3)]).is_empty());
        // both wait for their renders, a car that has gone does not
        let events = [TrafficEvent::Released { id: 7 }, out(3), out(5)];
        assert_eq!(unmade(&events), HashSet::from([3, 5]));
        assert!(unmade(&[]).is_empty());
    }

    /// A far lamp gets its turn once in every `LAMP_TURNS` frames, and the lamps' turns are
    /// spread over those frames.
    #[test]
    fn far_lamps_take_turns() {
        let mut per_frame = [0usize; LAMP_TURNS as usize];
        for key in (0..4000usize).map(|k| 0x1000_0000 + k * 48) {
            let due: Vec<u32> = (0..LAMP_TURNS).filter(|&t| lamp_turn_now(key, t)).collect();
            assert_eq!(due.len(), 1, "{key:#x}");
            per_frame[due[0] as usize] += 1;
        }
        assert!(per_frame.iter().all(|&n| n > 700), "{per_frame:?}");
    }

    #[test]
    fn red_hides_green_only_when_the_two_come_from_different_places() {
        assert!(
            red_masks_green(true, false, 1.0),
            "scripted red, green from the phase"
        );
        assert!(
            red_masks_green(false, true, 1.0),
            "red from the phase, scripted green"
        );
        assert!(red_masks_green(false, false, 1.0));
        assert!(
            !red_masks_green(true, true, 1.0),
            "a script lighting both is shown as it says"
        );
        assert!(
            !red_masks_green(false, false, 0.0),
            "no red, nothing hidden"
        );
    }

    #[test]
    fn the_bus_ridden_in_shows_its_inside() {
        assert_eq!(mesh_shown(0, false), (true, false));
        assert_eq!(
            mesh_shown(2, false),
            (false, false),
            "a cab mesh, from outside"
        );
        assert_eq!(mesh_shown(4, false), (true, false));
        assert_eq!(
            mesh_shown(2, true),
            (true, false),
            "the mirrors and buttons inside"
        );
        assert_eq!(
            mesh_shown(1, true),
            (true, true),
            "the outside, in the mirrors only"
        );
        assert_eq!(mesh_shown(3, true), (true, false));
        assert_eq!(
            mesh_shown(4, true),
            (false, false),
            "the AI stand-in, not from inside"
        );
        assert_eq!(mesh_shown(1, false), (false, false));
        assert_eq!(
            mesh_shown(5, true),
            (true, true),
            "outside and AI: in the mirrors only"
        );
    }
}
