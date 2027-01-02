//! Placing, swapping, reloading and switching the vehicles in the world.

use super::*;
use omsi_sim::traffic::{LaneKind, Network};

impl App {
    /// The driven vehicle's content-relative `.bus` path, active paint scheme name, and
    /// depot `.hof` file name.
    fn driven_vehicle_spec(&self) -> Option<(String, Option<String>, Option<String>)> {
        let p = self.player.as_ref()?;
        // (the file under its content root, as the vehicle lists name it: a whole path was
        // taken for one under the game's folder)
        let file = &p.vehicle.ty.def.path;
        let bus = omsi_cfg::content_roots()
            .iter()
            .chain(std::iter::once(&self.args.root))
            .find_map(|r| file.strip_prefix(r).ok())
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        let paint = p
            .vehicle
            .host
            .paint_scheme
            .flatten()
            .and_then(|i| p.vehicle.ty.paint_schemes.get(i))
            .map(|s| s.name.clone());
        // (the depot file by its file name, as `find_hof` looks for it)
        let hof = p
            .vehicle
            .host
            .hof
            .as_deref()
            .map(omsi_vehicle::hof::Hof::depot_name);
        Some((bus, paint, hof))
    }

    /// Put the vehicle file `bus` down beside the camera or the bus driven, in `paint` (a
    /// scheme's name; None: at random) with the depot file `hof` (None: the map's).
    /// The driven vehicle read again from its files and put where it stands (#728).
    pub(crate) fn reload_driven_vehicle(&mut self) {
        let Some((bus, paint, hof)) = self.driven_vehicle_spec() else {
            self.service_msg = Some(("There is no vehicle to reload: you are on foot".into(), 3.0));
            return;
        };
        let identity = {
            let p = self.player.as_ref().unwrap();
            (p.vehicle.number(), p.vehicle.ident())
        };
        let idle = self.menus.pending_placement.is_none();
        self.menus.swap_pending = true;
        self.place_vehicle(&bus, paint, hof);
        // (said when it is in place, see `placement`)
        if let Some(p) = self.menus.pending_placement.as_mut().filter(|_| idle) {
            p.args.number = Some(identity.0);
            p.args.plate = Some(identity.1);
            p.args.depot = self.args.depot.clone();
            p.reload = true;
            if let Some(sw) = self.session.depot_prev.as_mut() {
                sw.next = self.args.depot.clone().map(|id| (id, bus));
                sw.record = None;
            }
        }
    }

    /// Put a fresh bus of the driven model in the driven vehicle's place without inheriting
    /// or overwriting its depot record.
    pub(crate) fn replace_with_fresh_bus(&mut self) {
        let Some((bus, paint, hof)) = self.driven_vehicle_spec() else {
            return;
        };
        self.menus.swap_pending = true;
        self.place_vehicle(&bus, paint, hof);
    }

    pub(crate) fn settle_depot_switch(&mut self, quitting: bool) {
        if quitting {
            self.menus.pending_placement = None;
        }
        let Some(sw) = &self.session.depot_prev else {
            return;
        };
        let swapped_in = self.menus.swapped.uid;
        let now = (self.player.as_ref()).map(|p| (p.uid, swapped_in == Some(p.uid)));
        let Some(landed) = crate::depot_bus::switch_landed(
            self.menus.pending_placement.is_some(),
            Some(sw.old_uid),
            now,
        ) else {
            return;
        };
        let Some(sw) = self.session.depot_prev.take().filter(|_| landed) else {
            return;
        };
        let (career, base) = (&self.session.career, &self.session.depot_base);
        if let Some(old) = sw.record {
            let outing = crate::depot_bus::outing_since(career, &self.args, base);
            let wear = std::mem::take(&mut self.menus.swapped.out);
            self.session.depot_ids.kept();
            crate::depot_bus::record_wear(&old, &outing, wear);
        }
        let (id, bus) = sw.next.unzip();
        // (the same bus read again goes on with its outing)
        if id != self.args.depot {
            self.session.depot_base = crate::depot_bus::base_now(career);
        }
        self.session.depot_ids.driven = swapped_in;
        self.args.depot = id;
        self.args.bus = bus.or(self.args.bus.take());
    }

    /// A vehicle is about to be loaded, in the place of the one driven or not (`swap`).
    pub(crate) fn begin_depot_switch(&mut self, swap: bool) {
        self.settle_depot_switch(false);
        self.follow_depot_bus();
        self.menus.swapped.uid = None;
        let Some(p) = self.player.as_ref().filter(|_| swap) else {
            return;
        };
        let record = self.args.depot.clone().filter(|id| {
            crate::depot_bus::drives(
                &p.vehicle.ty.def.path.to_string_lossy(),
                crate::depot_bus::bus_of(id).as_deref(),
            )
        });
        self.session.depot_prev = Some(crate::depot_bus::DepotSwitch {
            next: None,
            old_uid: p.uid,
            record,
        });
    }

    /// Another bus is driven than at the last call: the one left standing is written into the
    /// depot under its own id, and the new one's is taken up. Two buses of one model are told
    /// apart by nothing else.
    pub(crate) fn follow_depot_bus(&mut self) {
        let now = self.player.as_ref().map(|p| p.uid);
        // (a bus that was removed, or an AI's that drove off the map, is in the depot again)
        let (placed, traffic) = (&self.session.placed, self.session.traffic.as_ref());
        let ids = &mut self.session.depot_ids;
        ids.standing
            .retain(|s| Some(s.0) == now || placed.iter().any(|q| q.uid == s.0));
        ids.given
            .retain(|g| traffic.is_some_and(|t| t.cars.iter().any(|c| c.id == g.0)));
        if self.menus.pending_placement.is_none()
            && let (Some(id), Some(uid)) = (ids.parking.take(), self.menus.swapped.uid)
            && (Some(uid) == now || placed.iter().any(|q| q.uid == uid))
        {
            ids.standing.push((uid, id));
        }
        if now == ids.driven {
            return;
        }
        let before = std::mem::replace(&mut ids.driven, now);
        // (its id goes with the bus left, also when that one is gone from the world)
        let id = before.and_then(|_| self.args.depot.take());
        let left = placed.iter().find(|q| Some(q.uid) == before);
        if let (Some(q), Some(id)) = (left, id) {
            let (career, base) = (&self.session.career, &self.session.depot_base);
            let outing = crate::depot_bus::outing_since(career, &self.args, base);
            self.session.depot_ids.kept();
            crate::depot_bus::record(&q.vehicle, &id, &outing);
            self.session.depot_ids.standing.push((q.uid, id));
        }
        let standing = &mut self.session.depot_ids.standing;
        if let Some(k) = standing.iter().position(|s| Some(s.0) == now) {
            self.args.depot = Some(standing.swap_remove(k).1);
            self.session.depot_base = crate::depot_bus::base_now(&self.session.career);
        }
    }

    /// The depot bus driven, written into the depot as it is now; its next outing counts from
    /// here.
    pub(crate) fn record_depot_bus(&mut self) {
        self.session.depot_ids.kept();
        self.follow_depot_bus();
        if let (Some(id), Some(p)) = (self.args.depot.as_deref(), self.player.as_ref()) {
            let (career, base) = (&self.session.career, &self.session.depot_base);
            let outing = crate::depot_bus::outing_since(career, &self.args, base);
            if outing.seconds > 0.0 {
                crate::depot_bus::record(&p.vehicle, id, &outing);
            }
        }
        self.session.depot_base = crate::depot_bus::base_now(&self.session.career);
    }

    pub(crate) fn repaint_driven(&mut self, scheme: Option<usize>) {
        if self.net.lan.is_some() {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill(
                    "In a LAN session the livery is chosen before the bus is placed",
                    &[],
                ),
                3.0,
            ));
            return;
        }
        let (Some(p), Some(w), Some(r), Some(scene)) = (
            self.player.as_mut(),
            self.world.clone(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) else {
            return;
        };
        let ty = p.vehicle.ty.clone();
        let scheme = scheme.filter(|i| *i < ty.paint_schemes.len());
        if p.vehicle.host.paint_scheme.flatten() == scheme {
            return;
        }
        let render = w.add_vehicle(r, scene, &ty, scheme);
        let own = p.vehicle.trailers.len().saturating_sub(p.hand_coupled);
        let mut trailers: Vec<_> = p
            .vehicle
            .trailers
            .iter()
            .enumerate()
            .map(|(k, t)| {
                w.add_vehicle_part(
                    r,
                    scene,
                    &t.ty,
                    scheme.filter(|i| k < own && *i < t.ty.paint_schemes.len()),
                    &render,
                    p.vehicle.mirror_base(k),
                )
            })
            .collect();
        let mut old = std::mem::replace(&mut p.render, render);
        crate::view_sync::vehicle_damage::carry_damage(r, scene, &mut old, &mut p.render);
        w.release_vehicle(r, scene, old);
        for (old, new) in p.trailer_renders.iter_mut().zip(&mut trailers) {
            crate::view_sync::vehicle_damage::carry_damage(r, scene, old, new);
        }
        for t in std::mem::replace(&mut p.trailer_renders, trailers) {
            w.release_vehicle(r, scene, t);
        }
        p.vehicle
            .text_textures
            .iter_mut()
            .for_each(|t| t.last_text = None);
        p.vehicle
            .trailers
            .iter_mut()
            .flat_map(|t| t.text_textures.iter_mut())
            .for_each(|t| t.last_text = None);
        p.vehicle
            .host
            .script_textures
            .iter_mut()
            .for_each(|t| t.dirty = true);
        p.vehicle.repaint(scheme);
        self.args.paint = scheme.map(|i| i.to_string());
        let name = scheme.map_or_else(
            || omsi_ui::tr("Default paint").into_owned(),
            |i| ty.paint_schemes[i].name.clone(),
        );
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill("Livery: {name}", &[("{name}", &name)]),
            3.0,
        ));
    }

    /// Depot bus `id` into the world, in the driven one's place (`swap`) or beside it.
    pub(crate) fn take_depot_bus(&mut self, id: &str, swap: bool) {
        let Some(b) = crate::depot_bus::listed().into_iter().find(|b| b.id == id) else {
            self.service_msg = Some(("That bus is no longer in the depot".into(), 3.0));
            return;
        };
        let idle = self.menus.pending_placement.is_none();
        self.menus.swap_pending = swap && self.player.is_some();
        self.place_vehicle(
            &b.bus,
            Some(b.paint.clone()).filter(|p| !p.trim().is_empty()),
            None,
        );
        let Some(pending) = self.menus.pending_placement.as_mut().filter(|_| idle) else {
            return;
        };
        pending.args.number = Some(b.number.clone()).filter(|n| !n.trim().is_empty());
        pending.args.plate = Some(b.plate.clone()).filter(|n| !n.trim().is_empty());
        pending.args.depot = Some(b.id.clone());
        match self.session.depot_prev.as_mut() {
            Some(sw) => sw.next = Some((b.id, b.bus)),
            None => self.session.depot_ids.parking = Some(b.id),
        }
    }

    /// The vehicle is read and its meshes and textures made on a worker thread; the next
    /// frames go on and `placement` puts it into the world when it is ready.
    pub(crate) fn place_vehicle(&mut self, bus: &str, paint: Option<String>, hof: Option<String>) {
        if self.menus.pending_placement.is_some() {
            self.menus.swap_pending = false;
            self.service_msg = Some(("A vehicle is still loading".into(), 4.0));
            return;
        }
        // (in the driven vehicle's place, see `swap_pending`)
        let swap = std::mem::take(&mut self.menus.swap_pending) && self.player.is_some();
        let name = self
            .menus
            .vehicle_list
            .iter()
            .find(|v| v.1 == bus)
            .map(|v| v.0.clone())
            .unwrap_or_else(|| bus.to_string());
        // (a server's own buses only - its `vehicles` list, #1183 - whoever asks: the lists,
        // a plugin, the input script)
        if crate::lan::server_offers().is_some_and(|o| !crate::lan::offers(&o, bus)) {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill("The server does not offer {name}", &[("{name}", &name)]),
                4.0,
            ));
            return;
        }
        if self
            .net
            .lan
            .as_ref()
            .is_some_and(|lan| lan.role == omsi_net::Role::Host)
        {
            let list = self
                .net
                .session_buses
                .get_or_insert_with(|| self.args.session_bus_list());
            if !omsi_lan::server_cfg::allows(list, bus) {
                let names: Vec<_> = list
                    .iter()
                    .map(|v| v.rsplit('/').next().unwrap_or(v))
                    .collect();
                let reason = omsi_ui::i18n::tr_fill(
                    "only these buses can be driven here ({list})",
                    &[("{list}", &names.join(", "))],
                );
                self.service_msg = Some((reason, 4.0));
                return;
            }
        }
        let bus = bus.to_string();
        let (Some(w), Some(r), Some(cam)) = (
            self.world.clone(),
            self.renderer.as_ref(),
            self.camera.as_ref(),
        ) else {
            return;
        };
        let (x, y, heading) = match (self.view.as_str(), self.player.as_ref()) {
            (_, Some(p)) if swap => (
                p.vehicle.position.x,
                p.vehicle.position.y,
                p.vehicle.heading,
            ),
            ("free", _) | (_, None) => {
                let f = cam.forward();
                let flat = glam::DVec2::new(f.x as f64, f.y as f64).normalize_or_zero();
                let at = cam.position.truncate() + flat * 15.0;
                (at.x, at.y, cam.yaw as f64)
            }
            (_, Some(p)) => {
                let h = p.vehicle.heading.to_radians();
                let right = glam::DVec2::new(h.cos(), -h.sin());
                let at = p.vehicle.position.truncate() + right * 5.0;
                (at.x, at.y, p.vehicle.heading)
            }
        };
        let one = placement_args(
            &self.args,
            bus.clone(),
            format!("{x},{y},{heading}"),
            paint,
            hof,
        );
        let prefetch = w.placement_prefetch(r);
        let worker_args = one.clone();
        let (tx, receiver) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("vehicle-placement".into())
            .spawn(move || {
                let start = Instant::now();
                let result =
                    crate::spawn::PreparedPlayer::load(&worker_args).map(|mut prepared| {
                        prepared.prefetch(prefetch, worker_args.paint.as_deref());
                        prepared
                    });
                log::info!(
                    "vehicle placement: read in {:.3} s",
                    start.elapsed().as_secs_f64()
                );
                let _ = tx.send(result);
            });
        match worker {
            Ok(_) => {
                log::info!(
                    "placing {bus} at ({x:.1}, {y:.1}){}",
                    if swap {
                        " in the driven vehicle's place"
                    } else {
                        ""
                    }
                );
                self.begin_depot_switch(swap);
                self.menus.pending_placement = Some(crate::spawn::PendingPlacement {
                    receiver,
                    world: w,
                    args: one,
                    name,
                    replace: self.player.as_ref().filter(|_| swap).map(|p| p.uid),
                    reload: false,
                    change_over: false,
                    heading,
                    taken: None,
                    bays: Vec::new(),
                });
                self.service_msg = Some(("Loading vehicle...".into(), 4.0));
            }
            Err(e) => self.service_msg = Some((format!("Could not place {name} ({e})"), 5.0)),
        }
    }

    /// Drive another of the vehicles standing in the world (see [`switch_vehicle`]).
    pub(crate) fn switch_vehicle(&mut self) {
        SwitchCx::of(&mut self.parts()).switch_vehicle();
    }

    /// Take the wheel of the `k`-th placed vehicle (`game_lists::ListKind::SwitchTo`): the
    /// others keep their turn after it.
    pub(crate) fn switch_vehicle_to(&mut self, k: usize) {
        if k < self.session.placed.len() {
            self.session.placed.rotate_left(k);
        }
        self.switch_vehicle();
    }

    pub(crate) fn walk_to(&mut self, at: glam::DVec2) {
        if self
            .net
            .lan
            .as_ref()
            .is_some_and(|l| l.role == omsi_net::Role::Client)
        {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill("In a LAN session the city map does not move you", &[]),
                3.0,
            ));
            return;
        }
        let top = glam::DVec3::new(at.x, at.y, 3000.0);
        let street_height = || {
            let nets = [
                self.session.traffic.as_ref().map(|t| &t.net),
                self.menus.navigator.as_ref().and_then(|n| n.map_net()),
            ];
            lane_near(nets.into_iter().flatten(), LaneKind::Street, at, None)
                .map(|(net, l, s)| net.lanes[l].at(s).0.z)
        };
        let ground = self
            .world
            .clone()
            .and_then(|w| crate::placing::ground_hit(&w, top, glam::DVec3::NEG_Z, 6000.0))
            .or_else(|| street_height().map(|z| glam::DVec3::new(at.x, at.y, z)));
        let Some(g) = ground else {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill("No ground to stand on there", &[]),
                3.0,
            ));
            return;
        };
        if self.session.on_foot.is_none() && self.player.is_none() {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill("There is no bus of your own to get up from", &[]),
                3.0,
            ));
            return;
        }
        if self.session.on_foot.is_none() {
            self.get_up();
        }
        let Some(f) = self.session.on_foot.as_mut() else {
            return;
        };
        f.pos = g;
        f.vel = glam::DVec2::ZERO;
        (f.lift, f.vz) = (0.0, 0.0);
        (f.seat, f.inside, f.transit, f.arrive) = (None, None, None, None);
        (f.footing, f.bus_turn) = (None, None);
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill("You are on foot where the map was clicked", &[]),
            3.0,
        ));
    }

    /// Put the bus on the street nearest the world point `at` (the city map's Ctrl+click),
    /// facing along it.
    pub(crate) fn place_bus_at(&mut self, at: glam::DVec2) {
        self.place_bus_facing(at, None);
    }

    pub(crate) fn place_bus_facing(&mut self, at: glam::DVec2, facing: Option<f64>) {
        // (the traffic's lanes are those of the tiles loaded around the bus, the navigator's
        // those of the whole map, #235)
        let nets = [
            self.session.traffic.as_ref().map(|t| &t.net),
            self.menus.navigator.as_ref().and_then(|n| n.map_net()),
        ];
        let rail = self.player.as_ref().is_some_and(|p| p.rail_bound);
        let kind = if rail {
            LaneKind::Rail
        } else {
            LaneKind::Street
        };
        let Some((net, lane, s)) = lane_near(nets.into_iter().flatten(), kind, at, facing) else {
            let none = if rail {
                "No track near that point"
            } else {
                "No street near that point"
            };
            self.service_msg = Some((none.into(), 3.0));
            return;
        };
        let l = &net.lanes[lane];
        let (pos, heading) = l.at(s);
        let heading = heading as f64;
        if crate::admin::request_teleport(self, pos, heading) {
            self.service_msg = Some((
                omsi_ui::i18n::tr_fill("The bus stands where the map was clicked", &[]),
                3.0,
            ));
            self.service_event("teleport", "player", None);
        }
    }
}

/// The lane of `kind` within 300 m of the map point `at`, nearest by the ground plan: one
/// beside it that runs the way `facing` if there is one, else whichever is nearest.
fn lane_near<'a>(
    nets: impl Iterator<Item = &'a Network>,
    kind: LaneKind,
    at: glam::DVec2,
    facing: Option<f64>,
) -> Option<(&'a Network, usize, f32)> {
    let lanes = nets.flat_map(|net| net.lanes.iter().enumerate().map(move |l| (net, l)));
    lanes
        .filter(|(_, (_, l))| l.kind == kind)
        .filter_map(|(net, (i, l))| {
            let (s, _) = l.nearest_point(at.extend(l.points.first()?.z))?;
            let (pos, heading) = l.at(s);
            let d = (pos.truncate() - at).length();
            let turn = |h: f64| (heading as f64 - h + 540.0).rem_euclid(360.0) - 180.0;
            let along = d <= 25.0 && facing.is_some_and(|h| turn(h).abs() <= 75.0);
            (d <= 300.0).then_some((!along, d, (net, i, s)))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, _, found)| found)
}

crate::app::stage_ctx!(
    /// The placement stage's part of the game: a vehicle read on a worker put into the world.
    PlacementCx {
        reads: [world, sound],
        writes: [menus, player, people, view, ui, gfx]
    }
);

crate::app::stage_ctx!(
    /// Driving the next placed vehicle: its part of the game.
    SwitchCx {
        reads: [sound],
        writes: [player, people, view, ui]
    }
);

impl SwitchCx<'_, '_> {
    fn switch_vehicle(self) {
        switch_vehicle(
            self.player,
            self.people,
            self.view,
            self.ui,
            self.sound,
            self.common.settings,
        );
    }
}

/// `q` (just spawned where the driven vehicle stands) becomes the one driven, and the
/// one driven until now goes, with whoever rode in it (#728).
fn replace_driven_vehicle(q: Player, change_over: bool, cx: &mut PlacementCx) {
    let uid = q.uid;
    cx.player.placed.insert(0, q);
    switch_vehicle(
        cx.player,
        cx.people,
        cx.view,
        cx.ui,
        cx.sound,
        cx.common.settings,
    );
    if !cx.player.player.as_ref().is_some_and(|p| p.uid == uid) {
        return;
    }
    let Some(mut old) = cx.player.placed.pop() else {
        return;
    };
    // (sent for one that broke down: its passengers go over to it)
    if change_over && let Some(h) = cx.people.humans.as_mut() {
        h.riders_change_over(old.uid);
    }
    cx.menus.menus.swapped.out = crate::depot_bus::wear(&old.vehicle);
    if let (Some(a), Some(mut ss)) = (cx.sound.audio.as_ref(), old.sounds.take()) {
        ss.stop_all(a);
    }
    if let (Some(w), Some(r), Some(scene)) = (
        cx.world.world.clone(),
        cx.gfx.renderer.as_ref(),
        cx.gfx.scene.as_mut(),
    ) {
        if let Some(h) = cx.people.humans.as_mut() {
            h.evict(
                crate::humans::BusId::Ai(crate::humans::placed_bus_id(old.uid)),
                &w,
            );
        }
        if let Some(d) = old.driver.take() {
            d.release(r, scene);
        }
        if let Some(mut tv) = old.trolley_view.take() {
            tv.release(r, scene);
        }
        w.release_vehicle(r, scene, old.render);
        for t in old.trailer_renders {
            w.release_vehicle(r, scene, t);
        }
    }
}

/// The vehicle `place_vehicle` reads, put into the world once it is ready (each frame,
/// paused or not; nothing here waits for the worker). It is dropped when another map was
/// loaded meanwhile or the vehicle it was to replace is no longer driven; a worker that
/// failed leaves everything as it was.
pub(crate) fn placement(mut cx: PlacementCx) {
    use std::sync::mpsc::TryRecvError;
    let Some(mut pending) = cx.menus.menus.pending_placement.take() else {
        return;
    };
    let prepared = match pending.receiver.try_recv() {
        Err(TryRecvError::Empty) => {
            cx.menus.menus.pending_placement = Some(pending);
            return;
        }
        Err(TryRecvError::Disconnected) => {
            log::warn!("placing {}: the loading stopped", pending.name);
            *cx.ui.service_msg = Some(("Vehicle loading stopped unexpectedly".into(), 5.0));
            return;
        }
        Ok(Err(e)) => {
            log::warn!("placing {}: {e:#}", pending.name);
            *cx.ui.service_msg = Some((format!("Could not place {} ({e:#})", pending.name), 5.0));
            return;
        }
        Ok(Ok(prepared)) => prepared,
    };
    if cx
        .world
        .world
        .as_ref()
        .is_none_or(|w| !Arc::ptr_eq(w, &pending.world))
    {
        return;
    }
    if let Some(uid) = pending.replace {
        let Some(p) = cx.player.player.as_ref().filter(|p| p.uid == uid) else {
            return;
        };
        // (where the bus driven stands now: it may have moved while the other was read)
        if pending.taken.is_none() {
            pending.args.spawn = Some(format!(
                "{},{},{}",
                p.vehicle.position.x, p.vehicle.position.y, p.vehicle.heading
            ));
        }
    }
    let (Some(r), Some(scene)) = (cx.gfx.renderer.as_ref(), cx.gfx.scene.as_mut()) else {
        return;
    };
    if let Some(b) = omsi_map::bays::bay_for(&pending.bays, prepared.length()) {
        pending.args.spawn = Some(format!(
            "{},{},{},{}",
            b.pos[0], b.pos[1], b.heading, b.pos[2]
        ));
    }
    let start = Instant::now();
    let result =
        crate::spawn::spawn_player_prepared(&pending.args, &pending.world, r, scene, prepared);
    log::info!(
        "vehicle placement: put into the world in {:.3} s",
        start.elapsed().as_secs_f64()
    );
    match result {
        Ok(Some(q)) if pending.replace.is_some() => {
            let name = format!(
                "{} {}",
                q.vehicle.ty.def.manufacturer, q.vehicle.ty.def.type_name
            );
            cx.menus.menus.swapped.uid = Some(q.uid);
            replace_driven_vehicle(q, pending.change_over, &mut cx);
            if let Some(id) = pending.taken {
                cx.menus
                    .menus
                    .parked_transfer
                    .iter_mut()
                    .for_each(|t| t.took(id));
                crate::on_foot::sit_at_the_wheel(cx.people, cx.view, cx.ui, cx.player);
            }
            *cx.ui.service_msg = Some(if pending.reload {
                (format!("Reloaded {} from its files", name.trim()), 4.0)
            } else {
                ("Vehicle loaded".into(), 4.0)
            });
        }
        Ok(Some(q)) => {
            let uid = q.uid;
            cx.menus.menus.swapped.uid = Some(uid);
            cx.player.placed.push(q);
            if let Some(id) = pending.taken {
                cx.menus
                    .menus
                    .parked_transfer
                    .iter_mut()
                    .for_each(|t| t.took(id));
                return crate::on_foot::take_placed(
                    cx.player.placed.len() - 1,
                    cx.player,
                    cx.people,
                    cx.view,
                    cx.ui,
                    cx.sound,
                    cx.common.settings,
                );
            }
            if !pending.bays.is_empty() {
                return;
            }
            // (then put down with the mouse, where the player wants it)
            crate::placing::begin_placing(cx.menus.menus, cx.ui.service_msg, uid, pending.heading);
            *cx.ui.service_msg = Some(("Vehicle loaded".into(), 4.0));
        }
        Ok(None) => {}
        Err(e) => {
            *cx.ui.service_msg = Some((format!("Could not place {} ({e:#})", pending.name), 5.0))
        }
    }
}

/// Drive another of the vehicles standing in the world (a situation's): the one driven
/// now stays where it is with everything as it was, and its sounds go to the next one.
fn switch_vehicle(
    player: &mut crate::app::PlayerPart,
    people: &mut crate::app::PeoplePart,
    view: &mut crate::app::ViewPart,
    ui: &mut crate::app::UiPart,
    sound: &SoundState,
    settings: &settings::Settings,
) {
    if player.placed.is_empty() {
        *ui.service_msg = Some(("There is no other vehicle to drive".into(), 3.0));
        return;
    }
    let Some(mut now) = player.player.take() else {
        // on foot without a bus: the first placed one's wheel
        crate::on_foot::take_placed(0, player, people, view, ui, sound, settings);
        return;
    };
    if let (Some(a), Some(mut ss)) = (sound.audio.as_ref(), now.sounds.take()) {
        ss.stop_all(a);
    }
    let mut next = player.placed.remove(0);
    if let Some(a) = sound.audio.as_ref() {
        next.load_sounds(a);
    }
    // the riders stay in the bus left; the people know the new one's cabin
    if let Some(h) = people.humans.as_mut() {
        h.player_bus_swapped(now.uid, next.uid, &mut next.vehicle);
    }
    next.vehicle.host.auto_clutch = if settings.auto_clutch { 1.0 } else { 0.0 };
    player.placed.push(now);
    let name = format!(
        "{} {}",
        next.vehicle.ty.def.manufacturer, next.vehicle.ty.def.type_name
    );
    if let Some(cam) = view.camera.as_ref() {
        *view.camera = Some(next.camera(view.view, cam));
    }
    *player.player = Some(next);
    view.cam.look = (0.0, 0.0);
    *ui.service_msg = Some((
        omsi_ui::i18n::tr_fill("Now driving: {name}", &[("{name}", &name.trim())]),
        4.0,
    ));
}

pub(crate) fn placement_args(
    args: &Args,
    bus: String,
    spawn: String,
    paint: Option<String>,
    hof: Option<String>,
) -> Args {
    Args {
        bus: Some(bus),
        spawn: Some(spawn),
        number: None,
        plate: None,
        depot: None,
        // a bus placed now is a new one, also in a session started from a situation
        // (a full tank if wanted, none of the situation's script pictures)
        situation: None,
        situation_vars: Vec::new(),
        situation_strvars: Vec::new(),
        situation_cars: Vec::new(),
        situation_odometer_km: None,
        situation_others: Vec::new(),
        dirt: args.dirt.filter(|_| !args.same_bus),
        road_dirt: None,
        line: None,
        tour: None,
        trip: None,
        autostart: false,
        paint,
        hof: hof.or(args.hof.clone()),
        ..args.clone()
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn fresh_placement_does_not_inherit_previous_vehicle_identity() {
        let mut args = Args::parse_from([
            "openomsi",
            "--bus",
            "Vehicles/old.bus",
            "--number",
            "4711",
            "--plate",
            "OLD 123",
            "--depot",
            "old-depot",
        ]);
        args.situation = Some("saved.osn".into());
        args.situation_strvars = vec![
            ("number".into(), "9999".into()),
            ("ident".into(), "SAVED 123".into()),
        ];
        args.situation_vars = vec![("engine".into(), 1.0)];
        args.situation_odometer_km = Some(1234.0);
        args.road_dirt = Some(Box::default());
        for bus in ["Vehicles/new.bus", "Vehicles/old.bus"] {
            let placed = placement_args(
                &args,
                bus.into(),
                "1,2,90".into(),
                Some("new-paint".into()),
                Some("new-hof".into()),
            );
            assert_eq!(
                placed.number, None,
                "a new instance uses its own fleet list"
            );
            assert_eq!(
                placed.plate, None,
                "a new instance uses its own registration rules"
            );
            assert_eq!(
                placed.depot, None,
                "the depot bus driven keeps its wear to itself"
            );
            assert!(!placed.is_resuming());
            assert!(placed.situation_strvars.is_empty());
            assert!(placed.situation_vars.is_empty());
            assert_eq!(placed.situation_odometer_km, None);
            assert_eq!(placed.road_dirt, None);
            assert_eq!(placed.bus.as_deref(), Some(bus));
            assert_eq!(placed.spawn.as_deref(), Some("1,2,90"));
            assert_eq!(placed.paint.as_deref(), Some("new-paint"));
            assert_eq!(placed.hof.as_deref(), Some("new-hof"));
        }
        assert_eq!(args.number.as_deref(), Some("4711"));
        assert_eq!(args.plate.as_deref(), Some("OLD 123"));
        assert_eq!(args.depot.as_deref(), Some("old-depot"));
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    fn street(x: f64, z: f64) -> Network {
        let pts = vec![glam::DVec3::new(x, 0.0, z), glam::DVec3::new(x, 200.0, z)];
        let lane = omsi_sim::traffic::LaneBuilder::polyline(pts, LaneKind::Street, 3.0);
        Network {
            lanes: vec![lane],
            prev: vec![vec![]],
            ..Default::default()
        }
    }

    fn x_of(nets: &[&Network], x: f64) -> Option<f64> {
        let at = glam::DVec2::new(x, 100.0);
        let found = lane_near(nets.iter().copied(), LaneKind::Street, at, None);
        found.map(|(net, i, s)| net.lanes[i].at(s).0.x)
    }

    /// A bus put by hand near the edge of the loaded tiles goes to the street beside the
    /// point, not to the nearest of those loaded.
    #[test]
    fn a_street_beside_the_point_wins_over_a_loaded_one_further_off() {
        let (loaded, whole_map) = (street(0.0, 30.0), street(250.0, 30.0));
        assert_eq!(x_of(&[&loaded, &whole_map], 240.0), Some(250.0));
    }

    /// The point has no height: a street high above the sea is as near as any other.
    #[test]
    fn the_height_of_the_street_does_not_count() {
        assert_eq!(x_of(&[&street(0.0, 450.0)], 10.0), Some(0.0));
    }
}
