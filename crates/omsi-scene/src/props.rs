//! Parked cars and props, the object editor, the texture budget and summaries.
use super::*;

#[path = "texture_budget.rs"]
mod texture_budget;
pub(super) use texture_budget::BudgetMemo;
pub use texture_budget::card_strain;
use texture_budget::*;

#[cfg(test)]
#[path = "texture_budget_tests.rs"]
mod texture_budget_tests;

impl World {
    /// Lay the `[crashmode_pole]` post `key` on the ground from its foot, fallen the way it
    /// was pushed (`push`), and remember that for when its tile comes back.
    pub fn lay_down_pole(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        key: i64,
        push: DVec3,
    ) -> Option<DVec3> {
        self.fallen_poles.lock().insert(key, push);
        let (pos, xf, instances) = self.poles.lock().get(&key).cloned()?;
        let fallen = fallen_pole(xf, push);
        for inst in instances {
            renderer.set_transform(scene, inst, pos, fallen);
        }
        Some(pos)
    }

    /// Whether the map shows a stop helper of its own at `at` (metres across only: it hangs
    /// over the stop).
    pub fn map_marks_stop(&self, at: DVec3) -> bool {
        self.help_arrows_shown
            .load(std::sync::atomic::Ordering::Relaxed)
            && (self.help_stops.lock().values().flatten())
                .any(|p| (*p - at).truncate().length() < 15.0)
    }

    /// Show or hide route arrows placed by the map author. Tiles placed later follow it.
    pub fn show_help_arrows(&self, renderer: &Renderer, scene: &mut Scene, on: bool) {
        if self
            .help_arrows_shown
            .swap(on, std::sync::atomic::Ordering::Relaxed)
            == on
        {
            return;
        }
        for inst in self.help_arrows.lock().values().flatten() {
            let Some(i) = scene.instances.get(*inst) else {
                continue;
            };
            let (alpha, uv) = (i.slot_alpha.clone(), i.slot_uv.clone());
            renderer.set_params(scene, *inst, &alpha, on, &uv);
        }
    }

    /// Parked car `key` drives off: it is hidden, its box leaves the obstacles, and its space
    /// stays empty for the rest of the run. What it was, for the car that takes its place.
    pub fn depart_parked(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        key: i64,
    ) -> Option<ParkedObject> {
        let p = self.take_departing_parked(key)?;
        show_parked_instances(renderer, scene, &p.instances, false);
        Some(p)
    }

    /// The world's side of [`World::depart_parked`] (its box and space), without the
    /// renderer: the simulation's, which hands the hiding of `instances` on to the view
    /// (`show_parked_instances`).
    pub fn take_departing_parked(&self, key: i64) -> Option<ParkedObject> {
        let p = self.parked_objects.lock().remove(&key)?;
        self.departed.lock().insert(key);
        let (mut obst, mut boxes) = (Vec::new(), Vec::new());
        if let Some(st) = self.tile_state.lock().get_mut(&p.tile) {
            obst = st
                .obstacles
                .iter()
                .filter(|b| b.id == key)
                .cloned()
                .collect();
            boxes = st
                .parked_boxes
                .iter()
                .filter(|b| b.id == key)
                .cloned()
                .collect();
            st.obstacles.retain(|b| b.id != key);
            st.parked_boxes.retain(|b| b.id != key);
        }
        self.departed_objects
            .lock()
            .insert(key, (p.clone(), obst, boxes));
        self.refresh_tile_lists();
        Some(p)
    }

    /// The parking spaces whose cars have driven off (LAN host: the clients take the same
    /// cars away).
    pub fn departed_keys(&self) -> Vec<i64> {
        let mut k: Vec<i64> = self.departed.lock().iter().copied().collect();
        k.sort_unstable();
        k
    }

    /// LAN client: the parked cars as the host has them - the spaces it lists empty, and
    /// (when the list is `complete`) every other one taken again. A space on a tile not
    /// loaded here yet is remembered: the tile comes up with it empty.
    pub fn mirror_departed(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        keys: &[i64],
        complete: bool,
    ) {
        let before = self.departed.lock().len();
        for &k in keys {
            if !self.departed.lock().contains(&k)
                && self.depart_parked(renderer, scene, k).is_none()
            {
                self.departed.lock().insert(k);
            }
        }
        if complete {
            let back: Vec<i64> = self
                .departed
                .lock()
                .iter()
                .copied()
                .filter(|k| !keys.contains(k))
                .collect();
            for k in back {
                if !self.return_parked(renderer, scene, k) {
                    self.departed.lock().remove(&k);
                }
            }
        }
        let after = self.departed.lock().len();
        if after != before {
            log::info!(
                "LAN: parked cars as the host has them: {after} spaces empty (were {before})"
            );
        }
    }

    /// Parked cars standing where `b` is (the player's bus just put down at a depot's entry
    /// point, over a parked bus): they go, as parked cars that drive off do.
    pub fn clear_parked_under(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        b: &omsi_sim::collision::Obb,
    ) -> usize {
        let keys: Vec<i64> = self
            .tile_state
            .lock()
            .values()
            .flat_map(|st| {
                st.parked_boxes
                    .iter()
                    .filter(|p| p.overlaps_plan(b))
                    .map(|p| p.id)
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut n = 0;
        let mut tiles = hashbrown::HashSet::new();
        for k in keys {
            if let Some(p) = self.depart_parked(renderer, scene, k) {
                n += 1;
                tiles.insert(p.tile);
            }
        }
        self.tell_parked(&tiles);
        n
    }

    /// Scenery the bus is put down inside (a mod map's static buses standing in its depot
    /// where the entry point is): objects no taller than a vehicle whose collision boxes lie
    /// for a third or more inside the bus's footprint are taken away, as the object editor
    /// takes one away. A shelter or a sign at the kerb that the bus only touches stays.
    pub fn clear_props_under(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        b: &omsi_sim::collision::Obb,
    ) -> usize {
        let [ax, ay] = b.axes();
        let inside = |p: glam::DVec2| {
            let d = p - b.center;
            d.dot(ax).abs() <= b.half.x && d.dot(ay).abs() <= b.half.y
        };
        let mut keys: Vec<i64> = Vec::new();
        for st in self.tile_state.lock().values() {
            for o in st.obstacles.iter() {
                if o.id < 0
                    || o.mass > 0.0
                    || o.z1 - o.z0 > 5.0
                    || o.z1 < b.z0
                    || o.z0 > b.z1
                    || !o.overlaps_plan(b)
                    || keys.contains(&o.id)
                {
                    continue;
                }
                let [ox, oy] = o.axes();
                let mut n = 0;
                for i in 0..5 {
                    for j in 0..5 {
                        let p = o.center
                            + ox * o.half.x * (i as f64 / 2.0 - 1.0)
                            + oy * o.half.y * (j as f64 / 2.0 - 1.0);
                        if inside(p) {
                            n += 1;
                        }
                    }
                }
                if n >= 9 {
                    keys.push(o.id);
                }
            }
        }
        // (a prop without a collision box - most static vehicles of mod maps have none: its
        // drawn meshes, a third of their points inside the bus's footprint)
        let types: Vec<Arc<ObjectType>> = self
            .object_types
            .lock()
            .values()
            .flatten()
            .cloned()
            .collect();
        let mut by_mesh: Vec<i64> = Vec::new();
        for (id, eo) in self.edit_objects.lock().iter() {
            if keys.contains(&eo.key) || (eo.pos.truncate() - b.center).length() > 25.0 {
                continue;
            }
            let Some(ot) = types.iter().find(|t| t.sco.path == eo.sco) else {
                continue;
            };
            if ot.sco.surface || ot.sco.render_type.is_ground_layer() {
                continue;
            }
            let (mut n, mut inn, mut z0, mut z1) = (0usize, 0usize, f32::MAX, f32::MIN);
            for (m, _, _) in ot.meshes.iter() {
                for p in m.positions.iter().step_by(4) {
                    let w = eo.xf.transform_point3(*p);
                    n += 1;
                    z0 = z0.min(w.z);
                    z1 = z1.max(w.z);
                    if inside(eo.pos.truncate() + glam::DVec2::new(w.x as f64, w.y as f64)) {
                        inn += 1;
                    }
                }
            }
            if n >= 8 && z1 - z0 <= 5.0 && inn * 3 >= n {
                by_mesh.push(*id);
            }
        }
        if keys.is_empty() && by_mesh.is_empty() {
            return 0;
        }
        let ids: Vec<(i64, std::path::PathBuf)> = self
            .edit_objects
            .lock()
            .iter()
            .filter(|(id, eo)| keys.contains(&eo.key) || by_mesh.contains(id))
            .map(|(id, eo)| (*id, eo.sco.clone()))
            .collect();
        for (id, sco) in &ids {
            log::info!(
                "spawn: scenery object {id} ({}) stood where the bus is put: taken away",
                sco.display()
            );
            self.apply_object_edit(
                renderer,
                scene,
                *id,
                ObjectEdit {
                    deleted: true,
                    ..Default::default()
                },
            );
        }
        ids.len()
    }

    /// The spaces parked cars left (key, the object that stood there), whose tile is still
    /// loaded.
    pub fn free_parking(&self) -> Vec<(i64, ParkedObject)> {
        let states = self.tile_state.lock();
        self.departed_objects
            .lock()
            .iter()
            .filter(|(_, (p, _, _))| states.contains_key(&p.tile))
            .map(|(k, (p, _, _))| (*k, p.clone()))
            .collect()
    }

    /// An AI car has parked in the space of departed parked car `key`: the parked object is
    /// there again (shown, an obstacle, a parked car the traffic keeps clear of).
    pub fn return_parked(&self, renderer: &Renderer, scene: &mut Scene, key: i64) -> bool {
        match self.take_returning_parked(key) {
            Some(instances) => {
                show_parked_instances(renderer, scene, &instances, true);
                true
            }
            None => false,
        }
    }

    /// The world's side of [`World::return_parked`] (the box and the space back), without
    /// the renderer: the instances to show again (`show_parked_instances`), None when the
    /// object is not there to come back.
    pub fn take_returning_parked(&self, key: i64) -> Option<Vec<usize>> {
        let (p, obst, boxes) = self.departed_objects.lock().remove(&key)?;
        let mut states = self.tile_state.lock();
        let st = states.get_mut(&p.tile)?;
        st.obstacles.extend(obst);
        st.parked_boxes.extend(boxes);
        drop(states);
        let instances = p.instances.clone();
        self.departed.lock().remove(&key);
        self.parked_objects.lock().insert(key, p);
        self.refresh_tile_lists();
        Some(instances)
    }

    /// The object editor changed map object `id` (the whole edit so far, from where the
    /// tile put it): its instances and its collision boxes follow.
    pub fn apply_object_edit(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        id: i64,
        edit: ObjectEdit,
    ) {
        let before = self
            .object_edits
            .lock()
            .insert(id, edit)
            .unwrap_or_default();
        let Some(eo) = self.edit_objects.lock().get(&id).cloned() else {
            return;
        };
        show_edit(renderer, scene, &eo, edit);
        // the boxes: from the previous edit to this one, turned about the object's place
        if let Some(st) = self.tile_state.lock().get_mut(&eo.tile) {
            let from = eo.pos + before.moved;
            let to = eo.pos + edit.moved;
            let turn = (edit.turned - before.turned).to_radians();
            let (sin, cos) = turn.sin_cos();
            let spin = |c: glam::DVec2| {
                let d = c - from.truncate();
                // clockwise, as headings go
                to.truncate() + glam::DVec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos)
            };
            // (a deleted object's boxes go under the ground with it)
            let sunk = |e: &ObjectEdit| e.moved.z - if e.deleted { 10_000.0 } else { 0.0 };
            let dz = sunk(&edit) - sunk(&before);
            for b in st.obstacles.iter_mut().filter(|b| b.id == eo.key) {
                b.center = spin(b.center);
                b.heading += turn;
                b.z0 += dz;
                b.z1 += dz;
            }
            for m in st.mesh_obstacles.iter_mut().filter(|m| m.id == eo.key) {
                let c = spin(m.pos.truncate());
                m.pos = DVec3::new(c.x, c.y, m.pos.z + dz);
                m.heading += turn;
                m.bounds.center = spin(m.bounds.center);
                m.bounds.heading += turn;
                m.bounds.z0 += dz;
                m.bounds.z1 += dz;
            }
        }
        self.refresh_tile_lists();
    }

    /// The file tile (tx, ty) is read from, and the map folder's place relative to `root`.
    pub fn tile_source(&self, tx: i32, ty: i32) -> Option<PathBuf> {
        let t = self.global.tiles.iter().find(|t| t.x == tx && t.y == ty)?;
        Some(omsi_cfg::resolve_path(&self.map_dir, &t.file))
    }

    /// Take a tile off the GPU and out of the world's lists (its lanes, traffic light
    /// programs and parked cars stay: the traffic holds on to them by index).
    ///
    /// True when object types went with it: [`World::trim_object_types`] then lets their
    /// meshes go on the CPU side too (once after a batch of tiles, not per tile).
    pub fn unload_tile(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        key: (i32, i32),
        audio: Option<&omsi_audio::AudioEngine>,
    ) -> bool {
        let state = self.tile_state.lock().remove(&key);
        self.drop_scripted(key, audio);
        let Some(state) = state else {
            return false;
        };
        self.forget_records(key, &state);
        let freed = self.gpu.lock().release_tile(renderer, scene, state.gpu);
        self.drop_ground(key);
        freed > 0
    }

    fn drop_ground(&self, key: (i32, i32)) {
        let with_tile = self.data.snapshot();
        self.data.update(|d| {
            let g = Arc::make_mut(&mut d.ground);
            g.terrains.remove(&key);
            g.surfaces.remove(&key);
        });
        crate::threads::drop_later(with_tile);
    }

    fn forget_records(&self, key: (i32, i32), state: &TileState) {
        let _ = self.parked_live.try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |n| Some(n.saturating_sub(state.parked_count)),
        );
        self.help_arrows.lock().remove(&key);
        self.help_stops.lock().remove(&key);
        self.parked_objects.lock().retain(|_, p| p.tile != key);
        self.parked_held.lock().drop_tile(key);
        self.departed_objects
            .lock()
            .retain(|_, (p, _, _)| p.tile != key);
        self.edit_objects.lock().retain(|_, o| o.tile != key);
        // the posts' instances go back to the pool with the tile
        let mut poles = self.poles.lock();
        for k in &state.poles {
            poles.remove(k);
        }
    }

    /// Tile `key` is about to be read again: what is drawn of it, its lamps, stops and
    /// obstacles stay as they are until [`World::release_leaving`].
    pub(super) fn retire_tile(&self, key: (i32, i32), audio: Option<&omsi_audio::AudioEngine>) {
        let Some(state) = self.tile_state.lock().remove(&key) else {
            return;
        };
        self.particle_objects.lock().remove(&key);
        self.scripted.lock().drop_tile(key, audio);
        self.forget_records(key, &state);
        self.leaving.lock().insert(key, state);
    }

    /// The old self of tile `key` goes, if it has one: `Some(true)` when object types went
    /// with it.
    pub(super) fn release_leaving(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        key: (i32, i32),
    ) -> Option<bool> {
        let state = self.leaving.lock().remove(&key)?;
        let freed = self.gpu.lock().release_tile(renderer, scene, state.gpu);
        if !self.tile_state.lock().contains_key(&key) {
            self.light_maps.lock().remove(&key);
            self.drop_ground(key);
        }
        Some(freed > 0)
    }

    /// Read every type again when it is next asked for: the GPU side is kept by type, and the
    /// loaded tiles' types keep the textures of the season they were made in.
    pub(super) fn forget_types(&self) {
        let gone = (
            std::mem::take(&mut *self.object_types.lock()),
            std::mem::take(&mut *self.spline_types.lock()),
        );
        crate::threads::drop_later(gone);
    }

    /// Put scenery object `rel` (a `.sco`) at `pos` turned to `heading` (degrees), outside
    /// any tile, its `[texttexture]` strings taken from `strings` - the game's own helpers,
    /// as OMSI puts the dynamic route arrows. Taken away again with
    /// `remove_helper_object`.
    pub fn add_helper_object(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        rel: &str,
        pos: DVec3,
        heading: f64,
        strings: &[String],
    ) -> Option<TileGpu> {
        let ot = self.object_type(rel)?;
        let mut guard = self.gpu.lock();
        let gpu = &mut *guard;
        self.ensure_ground(renderer, scene, gpu);
        let ground_mat = gpu.ground.as_ref()?.ground_mat;
        let tkey = self.type_gpu(renderer, scene, gpu, &ot, &HashMap::new(), ground_mat);
        let mut tg = TileGpu::default();
        gpu.types.get_mut(&tkey)?.users += 1;
        tg.types.push(tkey);
        let meshes = gpu.types[&tkey].meshes.clone();
        let xf = Mat4::from_rotation_z((-heading).to_radians() as f32);
        for (mi, (mesh_id, mats)) in meshes.iter().enumerate() {
            let new = renderer.add_instance(scene, *mesh_id, pos, xf, mats.clone());
            renderer.set_omsi_caster(scene, new, ot.mesh_casts.get(mi).copied().unwrap_or(false));
            // a route arrow casts no shadow (only [shadow] meshes do in Omsi.exe)
            if ot.sco.is_help_arrow {
                renderer.set_casts_shadow(scene, new, false);
            }
            let inst = gpu.instance(renderer, scene, new);
            tg.instances.push(inst);
            let Some((_, o3d_mats, overrides)) = ot.meshes.get(mi) else {
                continue;
            };
            for o in overrides.iter().filter(|o| o.use_text_texture.is_some()) {
                let (Some(slot), Some(tt)) = (
                    omsi_sim::vehicle::override_slot(o3d_mats, o),
                    ot.model
                        .text_textures
                        .get(o.use_text_texture.unwrap().max(0) as usize),
                ) else {
                    continue;
                };
                let text = tt
                    .variable
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .and_then(|k| strings.get(k))
                    .cloned()
                    .unwrap_or_default();
                let alpha = text_alpha(o3d_mats, slot, overrides);
                let slot_ov: Vec<&MaterialDef> = overrides
                    .iter()
                    .filter(|o| {
                        !o.item && omsi_sim::vehicle::override_slot(o3d_mats, o) == Some(slot)
                    })
                    .collect();
                let key = text_material_key(
                    scenery_text_key(tt, &text, alpha),
                    &slot_ov,
                    o3d_mats.get(slot),
                );
                if let Some(e) = gpu.text_textures.get_mut(&key) {
                    e.2 += 1;
                    let mat = e.1;
                    tg.texts.push(key);
                    renderer.set_material(scene, inst, slot, mat);
                    continue;
                }
                let atlas = self.fonts.lock().get(&tt.font, &|p| {
                    omsi_texture::decode_file(p)
                        .ok()
                        .map(|i| (i.width, i.height, i.rgba))
                });
                let image = helper_text_image(tt, atlas.as_deref(), &text)
                    .unwrap_or_else(|| scenery_text_image(tt, atlas, &text));
                let tex = gpu.add_image(renderer, scene, &image, true);
                let mat = text_material(renderer, scene, tex, alpha, &slot_ov, o3d_mats.get(slot));
                let mat = gpu.material(renderer, scene, mat);
                gpu.text_textures.insert(key.clone(), (tex, mat, 1));
                tg.texts.push(key);
                renderer.set_material(scene, inst, slot, mat);
            }
        }
        Some(tg)
    }

    /// Take away an object `add_helper_object` put down.
    pub fn remove_helper_object(&self, renderer: &Renderer, scene: &mut Scene, tg: TileGpu) {
        self.gpu.lock().release_tile(renderer, scene, tg);
    }

    /// The scripted objects of tile `key` go (their sounds stop).
    pub(super) fn drop_scripted(&self, key: (i32, i32), audio: Option<&omsi_audio::AudioEngine>) {
        self.particle_objects.lock().remove(&key);
        self.light_maps.lock().remove(&key);
        self.scripted.lock().drop_tile(key, audio);
    }

    /// Object types no loaded tile uses any more leave the type cache (with their meshes on
    /// the CPU side).
    pub fn trim_object_types(&self) {
        let gone: Vec<_> = self
            .object_types
            .lock()
            .extract_if(|_, t| t.as_ref().is_some_and(|t| Arc::strong_count(t) <= 1))
            .collect();
        crate::threads::drop_later(gone);
    }

    /// The placed objects that stop the outside camera and may reach into the rectangle
    /// `lo`..`hi` of the ground plane (with their types, which are alive while a tile uses
    /// them).
    pub fn camera_blockers(
        &self,
        lo: DVec2,
        hi: DVec2,
    ) -> Vec<(Arc<ObjectType>, crate::camera_arm::Blocker)> {
        let ts = tile_size();
        // an object is kept with the tile its origin stands in, but a big one (a school, a
        // supermarket) reaches well into the next: the tiles around are looked at as well
        let (x0, x1) = (
            ((lo.x - ts) / ts).floor() as i32,
            ((hi.x + ts) / ts).floor() as i32,
        );
        let (y0, y1) = (
            ((lo.y - ts) / ts).floor() as i32,
            ((hi.y + ts) / ts).floor() as i32,
        );
        let states = self.tile_state.lock();
        let mut out = Vec::new();
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                let Some(s) = states.get(&(tx, ty)) else {
                    continue;
                };
                for b in &s.blockers {
                    let r = b.radius;
                    if b.pos.x + r < lo.x
                        || b.pos.x - r > hi.x
                        || b.pos.y + r < lo.y
                        || b.pos.y - r > hi.y
                    {
                        continue;
                    }
                    if let Some(t) = b.ty.upgrade() {
                        out.push((t, b.clone()));
                    }
                }
            }
        }
        out
    }

    /// Rebuild the world's lists (stops, obstacles, lights, lamps) from the loaded tiles.
    pub fn refresh_tile_lists(&self) {
        let t0 = std::time::Instant::now();
        let states = self.tile_state.lock();
        let leaving = self.leaving.lock();
        let coming = states.iter().filter(|(k, _)| !leaving.contains_key(*k));
        let mut tiles: Vec<_> = coming.chain(leaving.iter()).collect();
        tiles.sort_by_key(|(k, _)| **k);
        let mut stops = Vec::new();
        let mut waiting = Vec::new();
        let mut collision = omsi_sim::collision::CollisionWorld::default();
        let mut parked = Vec::new();
        let mut coronas = Vec::new();
        let mut lights = Vec::new();
        let mut lamps = Vec::new();
        let mut night = Vec::new();
        let mut modes = Vec::new();
        let mut petrol = Vec::new();
        let mut reverb = Vec::new();
        for (_, s) in tiles {
            petrol.extend(s.petrol_stations.iter().copied());
            reverb.extend(s.reverb_zones.iter().copied());
            stops.extend(s.bus_stops.iter().cloned());
            waiting.extend(s.waiting_places.iter().cloned());
            for b in &s.obstacles {
                collision.add(*b);
            }
            parked.extend(s.parked_boxes.iter().copied());
            for m in &s.mesh_obstacles {
                collision.add_mesh(m.clone());
            }
            coronas.extend(s.coronas.iter().cloned());
            lights.extend(s.lights.iter().cloned());
            lamps.extend(s.light_objects.iter().cloned());
            night.extend(s.night_slots.iter().cloned());
            modes.extend(s.night_modes.iter().cloned());
        }
        let generation = self
            .tiles_generation
            .load(std::sync::atomic::Ordering::Relaxed)
            + 1;
        self.data.update(|d| {
            d.lists = Arc::new(omsi_sim::world_data::TileLists {
                generation,
                bus_stops: stops,
                waiting_places: waiting,
                collision: Arc::new(collision),
                parked_boxes: Arc::new(parked),
                petrol_stations: petrol,
                reverb_zones: reverb,
            })
        });
        *self.static_coronas.lock() = coronas;
        *self.static_lights.lock() = lights;
        *self.light_objects.lock() = lamps;
        *self.night_slots.lock() = night;
        *self.night_modes.lock() = modes;
        self.tiles_generation
            .store(generation, std::sync::atomic::Ordering::Relaxed);
        if omsi_cfg::flags::OMSI_PROFILE.is_set() {
            log::info!(
                "tile lists: {} tiles in {:.1} ms",
                states.len(),
                t0.elapsed().as_secs_f64() * 1000.0
            );
        }
    }

    /// The passenger cabin of a waiting object (a `people_standing_*` marker, a shelter),
    /// read once per file.
    pub(super) fn waiting_cabin(&self, path: &Path) -> Option<Arc<omsi_vehicle::PassengerCabin>> {
        if let Some(c) = self.waiting_cabins.lock().get(path) {
            return c.clone();
        }
        let c = omsi_vehicle::PassengerCabin::load(path)
            .map_err(|e| log::debug!("waiting places {}: {e}", path.display()))
            .ok()
            .map(Arc::new);
        self.waiting_cabins
            .lock()
            .insert(path.to_path_buf(), c.clone());
        c
    }

    /// Whether the ground at world (x, y) is loaded.
    pub fn has_ground(&self, x: f64, y: f64) -> bool {
        let key = (
            (x / tile_size()).floor() as i32,
            (y / tile_size()).floor() as i32,
        );
        self.data.peek().ground.terrains.contains_key(&key)
    }

    /// What the loaded tiles hold, for the streaming statistics.
    pub fn gpu_summary(&self, scene: &Scene) -> String {
        let (vehicle_tex, vehicle_formats) = {
            let v = self.vehicle_textures.lock();
            let mut f: std::collections::BTreeMap<String, (usize, u64)> =
                std::collections::BTreeMap::new();
            let mut total = 0u64;
            for (t, _) in v.values() {
                let b = scene.texture_bytes_of(*t);
                total += b;
                let e = f.entry(scene.texture_format_of(*t)).or_default();
                e.0 += 1;
                e.1 += b;
            }
            (
                total,
                f.iter()
                    .map(|(k, (n, b))| format!("{n} {k} {:.0} MB", *b as f64 / 1e6))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        let (tile_tex, tile_formats) = {
            let mut f: std::collections::BTreeMap<String, (usize, u64)> =
                std::collections::BTreeMap::new();
            let mut total = 0u64;
            for t in self
                .tile_state
                .lock()
                .values()
                .flat_map(|s| s.gpu.textures.iter())
            {
                let b = scene.texture_bytes_of(*t);
                total += b;
                let e = f
                    .entry(format!(
                        "{} {}",
                        scene.texture_format_of(*t),
                        scene
                            .texture_size_of(*t)
                            .map(|s| format!("{}x{}", s.0, s.1))
                            .unwrap_or_default()
                    ))
                    .or_default();
                e.0 += 1;
                e.1 += b;
            }
            let mut v: Vec<(String, (usize, u64))> = f.into_iter().collect();
            v.sort_by(|a, b| b.1.1.cmp(&a.1.1));
            (
                total,
                v.iter()
                    .take(6)
                    .map(|(k, (n, b))| format!("{n} {k} {:.0} MB", *b as f64 / 1e6))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        let all_formats = {
            let mut f: std::collections::BTreeMap<String, (usize, u64)> =
                std::collections::BTreeMap::new();
            for t in 0..scene.textures.len() {
                let b = scene.texture_bytes_of(t);
                let e = f
                    .entry(format!(
                        "{} {}",
                        scene.texture_format_of(t),
                        scene
                            .texture_size_of(t)
                            .map(|s| format!("{}x{}", s.0, s.1))
                            .unwrap_or_default()
                    ))
                    .or_default();
                e.0 += 1;
                e.1 += b;
            }
            let mut v: Vec<(String, (usize, u64))> = f.into_iter().collect();
            v.sort_by(|a, b| b.1.1.cmp(&a.1.1));
            let total: u64 = v.iter().map(|x| x.1.1).sum();
            format!(
                "{:.0} MB in all: {}",
                total as f64 / 1e6,
                v.iter()
                    .take(30)
                    .map(|(k, (n, b))| format!("{n} {k} {:.1} MB", *b as f64 / 1e6))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        if omsi_cfg::flags::OMSI_DEBUG_TEXTURES.is_set() {
            log::info!("all textures by size: {all_formats}");
        }
        let gpu = self.gpu.lock();
        let texels: u64 = gpu.textures.values().map(|t| t.texels).sum();
        let bytes: u64 = gpu.textures.values().map(|t| t.bytes).sum();
        let mut by_format: std::collections::BTreeMap<String, (usize, u64)> =
            std::collections::BTreeMap::new();
        for t in gpu.textures.values() {
            let e = by_format.entry(format!("{:?}", t.format)).or_default();
            e.0 += 1;
            e.1 += t.bytes;
        }
        let formats: Vec<String> = by_format
            .iter()
            .map(|(k, (n, b))| format!("{n} {k} {:.0} MB", *b as f64 / 1e6))
            .collect();
        let (tex_all, mesh_all, other_all) = scene.gpu_bytes();

        let free_instances: usize = gpu.free_instances.values().map(|v| v.len()).sum();
        format!(
            "{} tiles; {} scenery textures ({:.0} MB of texels, {:.0} MB on the GPU: {}), {} object types on the GPU, {} in the type cache; scene {} meshes / {} textures / {} materials / {} instances, free {} / {} / {} / {}; GPU {:.0} MB textures ({:.0} MB vehicles': {}; {:.0} MB tiles' own: {}), {:.0} MB meshes, {:.0} MB draw data",
            self.tile_state.lock().len(),
            gpu.textures.len(),
            texels as f64 * 4.0 / 1e6,
            bytes as f64 / 1e6,
            formats.join(", "),
            gpu.types.len(),
            self.object_types.lock().len(),
            scene.meshes.len(),
            scene.textures.len(),
            scene.materials.len(),
            scene.instances.len(),
            gpu.free_meshes.len(),
            gpu.free_textures.len(),
            gpu.free_materials.len(),
            free_instances,
            tex_all as f64 / 1e6,
            vehicle_tex as f64 / 1e6,
            vehicle_formats,
            tile_tex as f64 / 1e6,
            tile_formats,
            mesh_all as f64 / 1e6,
            other_all as f64 / 1e6
        )
    }

    /// What the loaded map holds in memory on the CPU side (MB, estimated from the sizes of
    /// the big buffers), for OMSI_PROFILE.
    pub fn cpu_summary(&self) -> String {
        let mb = |b: usize| b as f64 / 1e6;
        let types: Vec<Arc<ObjectType>> = self
            .object_types
            .lock()
            .values()
            .flatten()
            .cloned()
            .collect();
        let type_bytes: usize = types.iter().map(|t| t.mesh_bytes()).sum();
        let (mut staged_n, mut staged_bytes) = (0usize, 0usize);
        for st in self.staged.lock().values() {
            staged_n += 1;
            staged_bytes += st
                .splines
                .iter()
                .map(|s| s.shape.heap_bytes())
                .sum::<usize>()
                + st.drive
                    .iter()
                    .map(|d| d.0.heap_bytes() + d.2.as_ref().map_or(0, |s| s.heap_bytes()))
                    .sum::<usize>()
                + st.base_terrain.heights.capacity() * 4;
            staged_bytes += st
                .meshes
                .lock()
                .as_ref()
                .map(|m| m.iter().map(|x| x.heap_bytes()).sum::<usize>())
                .unwrap_or(0);
            if let Some(r) = st.resolved.get() {
                staged_bytes += r
                    .warped
                    .values()
                    .flat_map(|v| v.iter())
                    .map(|m| m.heap_bytes())
                    .sum::<usize>()
                    + r.terrain.heights.capacity() * 4;
            }
        }
        let (mut rasters, mut drive, mut tris) = (0usize, 0usize, 0usize);
        let data = self.data.peek();
        let surfaces = &data.ground.surfaces;
        for sf in surfaces.values() {
            let (r, d) = sf.heap_bytes();
            rasters += r;
            drive += d;
            tris += sf.drive.tris.len();
        }
        let terrains: usize = data
            .ground
            .terrains
            .values()
            .map(|t| t.heights.capacity() * 4)
            .sum();
        let vehicle_textures = self.vehicle_textures.lock().len();
        format!(
            "CPU: {} object types {:.0} MB of meshes, {} staged tiles {:.0} MB, {} surfaces {:.0} MB rasters + {:.0} MB wheel grids ({} faces), terrains {:.0} MB, decoded textures held {:.0} MB; {} vehicle textures, {} vehicle sets on the GPU",
            types.len(),
            mb(type_bytes),
            staged_n,
            mb(staged_bytes),
            surfaces.len(),
            mb(rasters),
            mb(drive),
            tris,
            mb(terrains),
            mb(self.textures.held_bytes()),
            vehicle_textures,
            self.vehicle_gpu.lock().len()
        )
    }

    /// Swap in the textures compressed on the workers since the last call (until
    /// `deadline`), and start compressing the ones uploaded as RGBA since. Returns how many
    /// were swapped.
    pub fn apply_texture_upgrades(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        deadline: Option<std::time::Instant>,
    ) -> usize {
        let (wanted, restores) = self.take_texture_upgrade_batch();
        if !wanted.is_empty() {
            let mut pending = self.upgrades_pending.lock();
            for path in wanted {
                if !pending.insert(path.clone()) {
                    continue;
                }
                let done = self.upgrades_done.clone();
                let restore = restores.contains(&path);
                let reloads = self.freetex_reloads.clone();
                // (off the frame's pool: see `threads`)
                crate::threads::background_pool().spawn(move || {
                    let tracked = reloads.tracks(&path);
                    let before = tracked
                        .then(|| crate::freetex_reload::FileStamp::read(&path))
                        .flatten();
                    if let Some(t) = load_texture_key(&path, true).filter(|_| {
                        !tracked || crate::freetex_reload::FileStamp::read(&path) == before
                    }) {
                        // (a texture over the budget comes back whatever it is, and so
                        // does one put up at half its size meanwhile: see
                        // `omsi_texture::gpu::halved_for_now`)
                        if t.format.is_compressed()
                            || restore
                            || (t.width >= 256 && t.height >= 256)
                        {
                            done.lock().push((path, Arc::new(t), before));
                            return;
                        }
                    }
                    // nothing better to be had: it stays as it is
                    done.lock().push((
                        path,
                        Arc::new(TextureData {
                            width: 0,
                            height: 0,
                            format: omsi_texture::PixelFormat::Rgba8,
                            levels: Vec::new(),
                            has_alpha: false,
                            gpu_mips: false,
                        }),
                        before,
                    ));
                });
            }
        }
        let mut swapped: Vec<TextureId> = Vec::new();
        let mut refreshed = 0;
        let mut rebound_reload = 0;
        // One ready file at most per frame, under the existing upload deadline.
        // All cached material variants keep referring to this same texture id.
        if deadline.is_none_or(|d| std::time::Instant::now() < d) {
            if let Some(reload) = self.freetex_reloads.next() {
                let id = self.vehicle_textures.lock().get(&reload.path).map(|e| e.0);
                if id == Some(reload.id)
                    && self
                        .freetex_reloads
                        .accepts(&reload.path, Some(reload.stamp))
                {
                    self.textures.release(&reload.path);
                    self.freetex_reloads
                        .remember(reload.id, reload.data.clone());
                    if renderer.refresh_texture(scene, reload.id, &reload.data) {
                        swapped.push(reload.id);
                        rebound_reload = 1;
                    }
                    refreshed = 1;
                }
            }
        }
        let (mut usage, mut far_room) = {
            let memo = self.budget_checked.lock();
            (memo.in_use, memo.far_room)
        };
        let video_limit = self
            .video_memory_limit
            .load(std::sync::atomic::Ordering::Relaxed);
        let mut uploaded_bytes = 0u64;
        let upload_cap = upgrade_upload_cap(self.texture_budget_bytes());
        let keep_whole = self.gpu.lock().keep_whole;
        loop {
            if deadline
                .map(|d| std::time::Instant::now() >= d)
                .unwrap_or(false)
                && (!swapped.is_empty() || refreshed > 0)
            {
                break;
            }
            let ready = {
                let mut done = self.upgrades_done.lock();
                if let Some((_, data, _)) = done.last() {
                    let total = uploaded_bytes.saturating_add(data.gpu_bytes());
                    if uploaded_bytes > 0 && total > upload_cap {
                        break;
                    }
                }
                done.pop()
            };
            let Some((path, data, stamp)) = ready else {
                break;
            };
            self.upgrades_pending.lock().remove(&path);
            let card = renderer.gpu_memory(scene);
            let rooms = (
                card_restore_room(video_limit, card),
                texture_room(self.texture_budget_bytes(), usage),
            );
            if !self.freetex_reloads.accepts(&path, stamp) {
                self.defer_texture_restore(&path, RestoreMiss::Wait, rooms);
                continue;
            }
            // the texture is still up under that name (it may have gone meanwhile)
            let vid = self.vehicle_textures.lock().get(&path).map(|e| e.0);
            let Some((id, near, squeezed)) = self.restore_target(&path, vid) else {
                continue;
            };
            if data.levels.is_empty() {
                // A failed decode must not leave a known degraded texture in flight forever.
                self.defer_texture_restore(&path, RestoreMiss::Failed, rooms);
                continue;
            }
            let tracked_vehicle = {
                let mut gpu = self.gpu.lock();
                if vid.is_none() {
                    if let Some(e) = gpu.textures.get_mut(&path) {
                        // Record the full source even if admission fails: the first upload
                        // may only have contained the temporary half-sized image.
                        e.record_upload(&data, scene);
                    }
                }
                if vid.is_some()
                    && (scene.texture_bytes_of(id) == 0
                        || scene
                            .texture_size_of(id)
                            .is_some_and(|(w, h)| w < data.width || h < data.height))
                    && gpu.vehicle_restores.get(&path).is_none_or(|e| e.id != id)
                {
                    gpu.track_vehicle_restore(
                        &path,
                        id,
                        (data.width, data.height),
                        data.gpu_bytes(),
                    );
                }
                if let Some(e) = gpu.vehicle_restores.get_mut(&path).filter(|e| e.id == id) {
                    e.size = (e.size.0.min(data.width), e.size.1.min(data.height));
                    e.bytes = data.gpu_bytes();
                }
                gpu.vehicle_restores.get(&path).is_some_and(|e| e.id == id)
            };
            let before = scene.texture_bytes_of(id);
            let player_texture = vid.is_some() && self.player_textures.lock().contains(&path);
            let allowed = if keep_whole && near {
                u64::MAX
            } else if keep_whole || player_texture {
                // Player textures are exempt from the soft texture budget, not the
                // card's hard allocation bound (the old image is still resident).
                card_near_room(video_limit, card)
            } else if tracked_vehicle {
                card_restore_room(video_limit, card).min(before.saturating_add(
                    texture_restore_room(self.texture_budget_bytes(), usage, video_limit, card),
                ))
            } else if near {
                let room = card_near_room(video_limit, card);
                if squeezed {
                    // (and what the far scenery can still give: see `texture_budget_pass`)
                    room.min(before.saturating_add(
                        texture_room(self.texture_budget_bytes(), usage).saturating_add(far_room),
                    ))
                } else {
                    room
                }
            } else {
                card_near_room(video_limit, card).min(before.saturating_add(texture_restore_room(
                    self.texture_budget_bytes(),
                    usage,
                    video_limit,
                    card,
                )))
            };
            let upload = if player_texture && data.gpu_bytes() <= allowed {
                data.clone()
            } else {
                let Some(upload) = upgrade_within(&data, allowed, keep_whole).filter(|upload| {
                    (vid.is_some() && !tracked_vehicle)
                        || before == 0
                        || scene
                            .texture_size_of(id)
                            .is_none_or(|size| texture_upgrade_worthwhile(size, before, upload))
                }) else {
                    self.defer_texture_restore(&path, RestoreMiss::Wait, rooms);
                    continue;
                };
                upload
            };
            let replaced = renderer.replace_texture(scene, id, &upload);
            uploaded_bytes = uploaded_bytes.saturating_add(upload.gpu_bytes());
            if near && squeezed {
                let grew = scene.texture_bytes_of(id).saturating_sub(before);
                let own = texture_room(self.texture_budget_bytes(), usage);
                far_room = far_room.saturating_sub(grew.saturating_sub(own));
            }
            usage = (usage + scene.texture_bytes_of(id)).saturating_sub(before);
            if self.freetex_reloads.snapshot(id).is_some() {
                self.freetex_reloads.remember(id, data.clone());
            }
            {
                let mut gpu = self.gpu.lock();
                if vid.is_none() {
                    if let Some(e) = gpu.textures.get_mut(&path) {
                        e.record_upload(&data, scene);
                        let now = std::time::Instant::now();
                        if replaced {
                            e.tries.landed();
                        }
                        e.retry_after = if e.dropped == 0 {
                            None
                        } else if replaced {
                            // (a part of the detail came back: the rest when there is room)
                            Some(now + restore_backoff(1))
                        } else {
                            e.tries.missed(RestoreMiss::Failed, rooms).map(|d| now + d)
                        };
                    }
                } else if let Some(e) = gpu.vehicle_restores.get_mut(&path) {
                    // A file may have changed since the original resident image was made.
                    e.size = (e.size.0.min(data.width), e.size.1.min(data.height));
                    e.bytes = data.gpu_bytes();
                    if scene.texture_bytes_of(id) > 0
                        && scene
                            .texture_size_of(id)
                            .is_some_and(|(w, h)| w >= e.size.0 && h >= e.size.1)
                    {
                        gpu.vehicle_restores.remove(&path);
                    } else {
                        let wait = if replaced {
                            e.tries.landed();
                            Some(restore_backoff(1))
                        } else {
                            e.tries.missed(RestoreMiss::Failed, rooms)
                        };
                        // (parked: passed by until `unpark_restores`)
                        e.retry_after =
                            std::time::Instant::now() + wait.unwrap_or(restore_backoff(u8::MAX));
                    }
                }
            }
            if replaced {
                swapped.push(id);
            }
        }
        let n = swapped.len();
        // The materials are pointed at the new textures a quarter of a second after the
        // first of them came in, all together: the rebinding looks through every material of
        // the map (half a millisecond on Berlin-Spandau), and while driving a texture or two
        // came in nearly every frame. Until then they draw the texture they had (the same
        // picture: uncompressed, or with fewer levels).
        let mut memo = self.budget_checked.lock();
        memo.far_room = memo.far_room.min(far_room);
        memo.in_use = usage;
        if memo.rebind.is_empty() && n > 0 {
            memo.rebind_since = Some(std::time::Instant::now());
        }
        memo.rebind.extend_from_slice(&swapped);
        // (without a deadline - a picture - at once)
        let due = deadline.is_none()
            || memo.rebind.len() >= 64
            || memo
                .rebind_since
                .is_some_and(|t| t.elapsed().as_secs_f32() >= 0.25);
        if due && !memo.rebind.is_empty() {
            let ids = std::mem::take(&mut memo.rebind);
            drop(memo);
            let t = std::time::Instant::now();
            let rebound = renderer.rebind_textures(scene, &ids);
            if omsi_cfg::flags::OMSI_PROFILE.is_set() {
                log::info!(
                    "textures: {} compressed ones swapped in, {rebound} materials rebound in {:.1} ms",
                    ids.len(),
                    t.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
        n + refreshed - rebound_reload
    }

    /// Keep the textures within their budget, once a second (`force`: now, whatever was
    /// looked at last - the offscreen pictures): while they take
    /// more, the scenery textures only far tiles use lose their finest mip level, the
    /// farthest first, down to 64 texels a side. If that is insufficient, nearby scenery and
    /// roads also give way, down to a 256-texel longest side, and vehicle textures down to
    /// 1024. Scenery shrunk while far that is within 150 m of `centers` (the camera, the
    /// player's bus) comes back at once while the card has room; when there is room again,
    /// the rest within 400 m is read again on a worker and swapped back. Returns the textures
    /// shrunk or sent to be read again.
    ///
    /// A look that found nothing to do is not repeated while the tiles, the bytes in use
    /// and the centers (within 25 m) stay the same: once a texture had lost a level, the
    /// whole scan, its sort and the restores' search ran every second for good, standing
    /// still included. The shrinking stops after 2 ms of it and goes on next frame.
    pub fn update_texture_budget(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        centers: &[DVec3],
        force: bool,
    ) -> usize {
        self.tend_far_textures(renderer, scene, centers);
        self.texture_budget_pass(
            renderer,
            scene,
            centers,
            if force {
                BudgetPass::Now
            } else {
                BudgetPass::Timed
            },
        )
    }

    /// The texture budget after a streaming frame that changed the tiles: uploads can take
    /// the textures over their budget before the next second's look, so the far ones are
    /// made smaller at once - but only when they are over it (a tenth of a second apart at
    /// most). This was a whole look at every texture in every such frame.
    pub fn texture_budget_after_streaming(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        centers: &[DVec3],
    ) -> usize {
        self.texture_budget_pass(renderer, scene, centers, BudgetPass::AfterStreaming)
    }

    fn texture_budget_pass(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        centers: &[DVec3],
        pass: BudgetPass,
    ) -> usize {
        const RESTORE: f64 = 400.0;
        const MIN_SIDE: u32 = 64;
        // (from `NEAR` on, 256 pixels are as sharp on a house as the full picture)
        const WHOLE_MIN_SIDE: u32 = 256;
        let limit = self
            .texture_limit
            .load(std::sync::atomic::Ordering::Relaxed);
        let video_limit = self
            .video_memory_limit
            .load(std::sync::atomic::Ordering::Relaxed);
        if (limit == 0 && video_limit == 0) || centers.is_empty() {
            return 0;
        }
        // (no texture budget of their own: the card's alone bounds them)
        let limit = if limit == 0 { u64::MAX / 4 } else { limit };
        let mut memo = self.budget_checked.lock();
        if memo.near_left && self.gpu.lock().wants_restore.is_empty() {
            (memo.near_left, memo.resume) = (false, true);
        }
        {
            let since = memo
                .checked
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(f32::MAX);
            // (a pass cut short by its time goes on in the next frame; one after streaming
            // waits a tenth of a second after the last)
            let due = memo.resume
                || match pass {
                    BudgetPass::Now => true,
                    BudgetPass::AfterStreaming => since >= 0.1,
                    BudgetPass::Timed => since >= 1.0,
                };
            if !due {
                return 0;
            }
        }
        let t0 = std::time::Instant::now();
        let player = self.player_textures.lock();
        let vehicle_bytes: u64 = self
            .vehicle_textures
            .lock()
            .values()
            .map(|(t, _)| scene.texture_bytes_of(*t))
            .sum();
        let generation = self
            .tiles_generation
            .load(std::sync::atomic::Ordering::Relaxed);
        let states = self.tile_state.lock();
        let leaving = self.leaving.lock();
        let mut gpu = self.gpu.lock();
        let pending = self.upgrades_pending.lock();
        let last = memo.checked;
        let (scenery_bytes, mut any_dropped, mut retry_due, mut any_parked) =
            texture_budget_snapshot(&gpu, t0, last);
        if !gpu.vehicle_restores.is_empty() {
            let vehicles = self.vehicle_textures.lock();
            gpu.vehicle_restores.retain(|p, e| {
                vehicles.get(p).is_some_and(|(id, _)| *id == e.id)
                    && (scene.texture_bytes_of(e.id) == 0
                        || scene
                            .texture_size_of(e.id)
                            .is_some_and(|(w, h)| w < e.size.0 || h < e.size.1))
            });
        }
        {
            let upgrades = queued_upgrades(&gpu.wants_upgrade);
            for (p, e) in &gpu.vehicle_restores {
                if awaiting_upgrade(&upgrades, &pending, p) {
                    continue;
                }
                any_dropped = true;
                any_parked |= e.tries.parked();
                retry_due |= !e.tries.parked()
                    && e.retry_after <= t0
                    && last.is_none_or(|c| e.retry_after > c);
            }
        }
        // Count all scene textures, not just pictures belonging to tiles or vehicles.
        let texture_usage =
            scenery_bytes + vehicle_bytes + texture_overdraft(renderer.texture_bytes(scene));
        // Use the driver's measured total usage to enforce the video memory budget.
        let card = renderer.gpu_memory(scene);
        let card_cap = card.cap(video_limit);
        // Ignore tiny budget variations when deciding whether to shrink again.
        const STEP: u64 = 32 << 20;
        let card_over = card_soft_over(video_limit, card, STEP);
        let usage = if card_over > 0 {
            texture_usage.max(limit.saturating_add(card_over))
        } else {
            texture_usage
        };
        memo.in_use = usage;
        // Textures kept whole have no budget of their own. Only a card over its memory takes
        // from them, and only from what is far: past it the driver pages, at a third of the
        // frame rate.
        let whole = gpu.keep_whole;
        let (limit, usage, min_side) = match (whole, card_cap) {
            (false, _) => (limit, usage, MIN_SIDE),
            (true, 0) => (u64::MAX / 4, texture_usage, WHOLE_MIN_SIDE),
            (true, cap) if card_over > 0 => (cap, cap + card_over, WHOLE_MIN_SIDE),
            (true, cap) => (cap, card.total().min(cap), WHOLE_MIN_SIDE),
        };
        if pass == BudgetPass::AfterStreaming && usage <= limit && !memo.resume {
            // (the bytes are all a forced look is for: the restores wait for the second's)
            return 0;
        }
        memo.checked = Some(t0);
        if usage <= limit && !any_dropped {
            memo.resume = false;
            memo.near_retry_at = None;
            return 0;
        }
        if pass != BudgetPass::Now
            && !memo.resume
            && !retry_due
            && !memo.near_retry_at.is_some_and(|at| at <= t0)
            && memo.unchanged(
                generation,
                usage,
                limit,
                card_restore_room(video_limit, card),
                centers,
            )
        {
            return 0;
        }
        let incoming = *self.incoming_tile.lock();
        let (mut entries, spline_textures) =
            texture_budget_entries(states.iter().chain(leaving.iter()), &gpu, centers, incoming);
        drop((states, leaving));
        let mut shrunk: Vec<TextureId> = Vec::new();
        let mut restoring = 0usize;
        let mut cut_short = false;
        // (2 ms of shrinking a frame, the scan's own time not counted; a picture takes
        // what it takes)
        let urgent = card_cap > 0 && card.total() >= card_cap.saturating_sub(128 << 20);
        let max_shrinks = if urgent { 192 } else { 96 };
        let budget_end =
            std::time::Instant::now() + budget_pass_duration(pass == BudgetPass::Now, urgent);
        if unpark_restores(
            &mut gpu,
            any_parked,
            (
                card_restore_room(video_limit, card),
                texture_room(limit, texture_usage),
            ),
            t0,
        ) {
            memo.restore_scan_backoff = 0;
        }
        let reserved = if card_cap == 0 && usage > limit {
            0
        } else {
            reserved_restore_bytes(&gpu, &pending)
        };
        // A near texture squeezed while the budget was over comes back into the room under
        // 85 % of the budget and into what the far scenery can still give: the far ones are
        // made smaller only while the budget is over, so a budget they kept full had no room
        // under 85 % for good, and the roads and houses in front of the bus stayed at 256 px
        // while the far tiles kept their detail (#4002). Over the budget again, the far ones
        // give way first, as for the near textures shrunk while they were far.
        let far_room = far_reclaimable(
            renderer,
            scene,
            &gpu,
            &entries,
            &spline_textures,
            (NEAR, min_side),
        );
        memo.far_room = far_room;
        let rooms = (
            card_near_room(video_limit, card).saturating_sub(reserved),
            texture_room(limit, texture_usage)
                .saturating_add(far_room)
                .saturating_sub(reserved),
        );
        let rooms = if whole { (u64::MAX, u64::MAX) } else { rooms };
        let (near_restores, blocked) =
            queue_near_restores(&mut gpu, &pending, &entries, NEAR, rooms, t0);
        restoring += near_restores;
        // (somebody put down among houses held back until then sees them all at once)
        memo.near_left = near_restores >= NEAR_RESTORES;
        let near_vehicles = if whole && (usage > limit || !gpu.vehicle_restores.is_empty()) {
            scene.textures_within(centers, NEAR)
        } else {
            Default::default()
        };
        restoring += queue_near_vehicle_restores(&mut gpu, &pending, &near_vehicles, t0);
        let mut restore_blocked = blocked;
        memo.near_retry_at = None;
        if usage > limit {
            entries.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut over = usage - limit;
            let card_part = (usage - texture_usage.max(limit)).saturating_sub(card_hard_over(
                card,
                video_limit,
                card_over,
                STEP,
            ));
            let mut drops = renderer.begin_level_drops();
            for (d, p) in &entries {
                // (96 ordinarily, 192 near OOM: at 16 a map's first tiles stayed over budget
                // for a minute and a half)
                if over == 0 || shrunk.len() >= max_shrinks || *d < NEAR {
                    break;
                }
                if std::time::Instant::now() >= budget_end {
                    cut_short = true;
                    break;
                }
                if spline_textures.contains(p) {
                    continue;
                }
                let Some(e) = gpu.textures.get_mut(p) else {
                    continue;
                };
                let Some((w, h, levels)) = renderer.texture_levels(scene, e.id) else {
                    continue;
                };
                if w.min(h) / 2 < min_side || levels < 2 {
                    continue;
                }
                let before = e.bytes;
                let n = budget_level_drop(w.min(h), levels, min_side, before, over);
                if renderer.drop_top_levels_in(&mut drops, scene, e.id, n) {
                    e.bytes = scene.texture_bytes_of(e.id);
                    e.dropped += n;
                    over = over.saturating_sub(before - e.bytes);
                    shrunk.push(e.id);
                }
            }
            // Distant vehicles' textures can shrink after scenery textures.
            if over > 0 && shrunk.len() < max_shrinks && !cut_short {
                let mut own: Vec<(PathBuf, TextureId, u64)> = self
                    .vehicle_textures
                    .lock()
                    .iter()
                    .filter(|(p, (t, _))| !player.contains(*p) && !near_vehicles.contains(t))
                    .map(|(p, (t, _))| (p.clone(), *t, scene.texture_bytes_of(*t)))
                    .collect();
                own.sort_by(|a, b| b.2.cmp(&a.2));
                for (path, id, before) in own {
                    if over == 0 || shrunk.len() >= max_shrinks {
                        break;
                    }
                    if std::time::Instant::now() >= budget_end {
                        cut_short = true;
                        break;
                    }
                    let Some((w, h, levels)) = renderer.texture_levels(scene, id) else {
                        continue;
                    };
                    if w.min(h) / 2 < 1024 || levels < 2 {
                        continue;
                    }
                    if renderer.drop_top_levels_in(&mut drops, scene, id, 1) {
                        gpu.track_vehicle_restore(&path, id, (w, h), before);
                        over =
                            over.saturating_sub(before.saturating_sub(scene.texture_bytes_of(id)));
                        shrunk.push(id);
                    }
                }
            }
            if !whole && over > card_part && shrunk.len() < max_shrinks && !cut_short {
                let mut emergency: Vec<(TextureId, PathBuf, bool)> = entries
                    .iter()
                    .filter_map(|(_, p)| gpu.textures.get(p).map(|e| (e.id, p.clone(), true)))
                    .collect();
                emergency.extend(
                    self.vehicle_textures
                        .lock()
                        .iter()
                        .filter(|(p, _)| !player.contains(*p))
                        .map(|(p, (id, _))| (*id, p.clone(), false)),
                );
                for (id, path, scenery) in emergency {
                    if over <= card_part || shrunk.len() >= max_shrinks {
                        break;
                    }
                    if std::time::Instant::now() >= budget_end {
                        cut_short = true;
                        break;
                    }
                    let Some((w, h, levels)) = renderer.texture_levels(scene, id) else {
                        continue;
                    };
                    let before = scene.texture_bytes_of(id);
                    let floor = if scenery { 256 } else { 1024 };
                    let n = budget_level_drop(w.max(h), levels, floor, before, over - card_part);
                    if n > 0 && renderer.drop_top_levels_in(&mut drops, scene, id, n) {
                        let after = scene.texture_bytes_of(id);
                        over = over.saturating_sub(before.saturating_sub(after));
                        if scenery {
                            if let Some(e) = gpu.textures.get_mut(&path) {
                                e.bytes = after;
                                e.dropped += n;
                                e.squeezed = true;
                            }
                        } else {
                            gpu.track_vehicle_restore(&path, id, (w, h), before);
                        }
                        shrunk.push(id);
                    }
                }
            }
            renderer.finish_level_drops(drops);
        } else {
            // Restore nearby pictures only with enough headroom to avoid thrashing.
            entries.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut room =
                texture_restore_room(limit, usage, video_limit, card).saturating_sub(reserved);
            for (d, p) in &entries {
                if (*d > RESTORE && !whole) || restoring >= 16 {
                    break;
                }
                // (one held back for its distance has nothing to come back for until it is due)
                let whole_or_held =
                    |e: &TexEntry| e.dropped == 0 || matches!(e.far, FarHold::Held(_));
                if gpu.textures.get(p).is_none_or(whole_or_held)
                    || pending.contains(p)
                    || gpu.wants_restore.contains(p)
                {
                    continue;
                }
                let Some(e) = gpu.textures.get_mut(p) else {
                    continue;
                };
                if e.tries.parked() || e.retry_after.is_some_and(|t| t > t0) {
                    continue;
                }
                let needed = texture_restore_cost(e);
                if needed > room
                    || e.full_bytes > card_restore_room(video_limit, card).saturating_sub(reserved)
                {
                    restore_blocked = true;
                    continue;
                }
                e.retry_after = None;
                room -= needed;
                gpu.wants_restore.push(p.clone());
                restoring += 1;
            }
            let reserved = reserved_restore_bytes(&gpu, &pending);
            let (queued, vehicle_blocked) = queue_vehicle_restores(
                &mut gpu,
                scene,
                &pending,
                &player,
                (
                    card_restore_room(video_limit, card).saturating_sub(reserved),
                    texture_room(limit, texture_usage).saturating_sub(reserved),
                ),
                t0,
            );
            restoring += queued;
            restore_blocked |= vehicle_blocked;
        }
        if restore_blocked {
            if restoring > 0 || !shrunk.is_empty() {
                memo.restore_scan_backoff = 0;
            }
            let delay = (2u64 << memo.restore_scan_backoff.min(5)).min(60);
            memo.near_retry_at = Some(t0 + std::time::Duration::from_secs(delay));
            memo.restore_scan_backoff = memo.restore_scan_backoff.saturating_add(1);
        } else {
            memo.restore_scan_backoff = 0;
        }
        drop(pending);
        drop(gpu);
        // Nothing left to do for now: not looked at again before something changed. (A pass
        // that shrank or sent back textures changes the bytes in use, now or when they come
        // back, and looks again.)
        memo.remember(
            generation,
            usage,
            limit,
            card_restore_room(video_limit, card),
            centers,
            // (kept whole, a vehicle that came near small waits for its textures)
            shrunk.is_empty() && restoring == 0 && !(whole && !near_vehicles.is_empty()),
        );
        memo.resume = cut_short;
        // (the swapped-in textures waiting for theirs go along)
        let shrunk_n = shrunk.len();
        shrunk.append(&mut memo.rebind);
        drop(memo);
        let rebound = renderer.rebind_textures(scene, &shrunk);
        if omsi_cfg::flags::OMSI_PROFILE.is_set() {
            log::info!(
                "texture budget: {:.0} of {:.0} MB in use; on the card {:.0} of {:.0} MB (textures {:.0}, meshes {:.0}, the rest {:.0}{}); {} textures lost a level ({} materials rebound), {} coming back{}, in {:.1} ms",
                usage as f64 / 1e6,
                limit as f64 / 1e6,
                card.total() as f64 / 1e6,
                card_cap as f64 / 1e6,
                card.textures as f64 / 1e6,
                card.meshes as f64 / 1e6,
                card.other as f64 / 1e6,
                if card.measured {
                    " as the driver counts"
                } else {
                    " worked out"
                },
                shrunk_n,
                rebound,
                restoring,
                if cut_short { ", more next frame" } else { "" },
                t0.elapsed().as_secs_f64() * 1000.0
            );
        }
        shrunk_n + restoring
    }

    /// After big unloads, cut the free tail off the scene's arrays (meshes, textures,
    /// materials, instances), so that a long drive across a big map does not keep the
    /// arrays at their largest. Only when a quarter of an array or more would go (cutting
    /// instances makes the renderer rebuild its per-draw buffers once).
    pub fn compact_slots(&self, renderer: &Renderer, scene: &mut Scene) -> [usize; 4] {
        let mut gpu = self.gpu.lock();
        let worth = |len: usize, keep: usize| len - keep >= 1024 && (len - keep) * 4 >= len;
        let meshes = gpu.free_meshes.free_tail(scene.meshes.len());
        let textures = gpu.free_textures.free_tail(scene.textures.len());
        let materials = gpu.free_materials.free_tail(scene.materials.len());
        // instances are free by slot count: their tail across all counts
        let mut instances = scene.instances.len();
        // Most checks have no free slot at the end. Avoid sorting every free instance
        // after each streaming burst just to discover that the tail cannot shrink.
        if instances > 0
            && gpu
                .free_instances
                .values()
                .any(|l| l.0.iter().any(|r| r.0 == instances - 1))
        {
            let free: hashbrown::HashSet<usize> = gpu
                .free_instances
                .values()
                .flat_map(|l| l.0.iter().map(|r| r.0))
                .collect();
            while instances > 0 && free.contains(&(instances - 1)) {
                instances -= 1;
            }
        }
        let lens = [
            scene.meshes.len(),
            scene.textures.len(),
            scene.materials.len(),
            scene.instances.len(),
        ];
        let keep = [meshes, textures, materials, instances];
        let keep: Vec<usize> = lens
            .iter()
            .zip(keep)
            .map(|(l, k)| if worth(*l, k) { k } else { *l })
            .collect();
        if keep.iter().zip(lens).all(|(k, l)| *k == l) {
            return [0; 4];
        }
        let t = std::time::Instant::now();
        renderer.truncate(scene, keep[0], keep[1], keep[2], keep[3]);
        gpu.free_meshes.keep_below(keep[0]);
        gpu.free_textures.keep_below(keep[1]);
        gpu.free_materials.keep_below(keep[2]);
        for l in gpu.free_instances.values_mut() {
            l.keep_below(keep[3]);
        }
        let cut = [
            lens[0] - keep[0],
            lens[1] - keep[1],
            lens[2] - keep[2],
            lens[3] - keep[3],
        ];
        if omsi_cfg::flags::OMSI_PROFILE.is_set() {
            log::info!(
                "scene slots: cut {} meshes, {} textures, {} materials, {} instances off the end in {:.1} ms",
                cut[0],
                cut[1],
                cut[2],
                cut[3],
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
        cut
    }

    /// Wait for the textures being compressed and swap them all in (offscreen pictures).
    pub fn finish_texture_upgrades(&self, renderer: &Renderer, scene: &mut Scene) {
        loop {
            self.apply_texture_upgrades(renderer, scene, None);
            if self.upgrades_pending.lock().is_empty() && self.gpu.lock().wants_upgrade.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The tiles whose data is loaded.
    pub fn loaded_tiles(&self) -> Vec<(i32, i32)> {
        self.tile_state.lock().keys().copied().collect()
    }
}

/// The rotation of a knocked-over post: turned about its foot by 86° (it rests on its own
/// thickness) in the direction of `push`.
pub use omsi_world::map_index::tile_companion;

/// An object as the object editor has left it: moved, turned about its place, or gone.
pub(super) fn show_edit(renderer: &Renderer, scene: &mut Scene, eo: &EditObject, e: ObjectEdit) {
    // (a deleted one goes deep under the ground rather than being hidden: its instances'
    // visibility is the level-of-detail switch's, and an undone delete brings it back)
    let rot = Mat4::from_rotation_z(-(e.turned.to_radians() as f32)) * eo.xf;
    let at = eo.pos + e.moved
        - if e.deleted {
            DVec3::Z * 10_000.0
        } else {
            DVec3::ZERO
        };
    for inst in &eo.instances {
        renderer.set_transform(scene, *inst, at, rot);
    }
}

/// The renderer's side of a parked car driving off (`visible` false) or coming back (true):
/// its object's instances hidden or shown, their other parameters kept.
pub fn show_parked_instances(
    renderer: &Renderer,
    scene: &mut Scene,
    instances: &[usize],
    visible: bool,
) {
    for &inst in instances {
        if let Some(i) = scene.instances.get(inst) {
            let (alpha, uv) = (i.slot_alpha.clone(), i.slot_uv.clone());
            renderer.set_params(scene, inst, &alpha, visible, &uv);
        }
    }
}

/// Stop drawing an instance, keeping its other parameters.
pub(super) fn hide_instance(renderer: &Renderer, scene: &mut Scene, inst: usize) {
    let Some(i) = scene.instances.get(inst) else {
        return;
    };
    let (alpha, uv) = (i.slot_alpha.clone(), i.slot_uv.clone());
    renderer.set_params(scene, inst, &alpha, false, &uv);
}

pub(super) fn fallen_pole(xf: Mat4, push: DVec3) -> Mat4 {
    let dir = glam::Vec3::new(push.x as f32, push.y as f32, 0.0).normalize_or(glam::Vec3::Y);
    let axis = glam::Vec3::Z.cross(dir).normalize_or(glam::Vec3::X);
    Mat4::from_axis_angle(axis, 86f32.to_radians()) * xf
}

/// How many tiles OMSI keeps loaded around the camera's own: its `[performance_tiledistmax]`,
/// 1 in the shipped options.cfg and in the presets maps ask for (Chicago Downtown's manual:
/// "Set neighbor tiles count to 1 or max. 2").
pub(super) const OMSI_TILE_DIST: i32 = 1;

/// Where the camera has to stand for a stand-in for far tiles to be drawn: the ground of
/// the tiles OMSI loads with the one it is on. None for every other object.
///
/// OMSI has a tile's objects only while the camera is at most `OMSI_TILE_DIST` tiles away
/// from it, and maps build on that: Chicago Downtown puts a model of the whole city at Navy
/// Pier (`LOD_247.sco`, 5.5 km across, its parks and the lake as flat faces 2 m above the
/// streets) to fill the view beyond the tiles loaded there, with a hole where they are.
/// openOMSI keeps the tiles of its whole view distance, so the model was there from
/// Columbus Drive on as well, its grass over the streets, the lower level and the vehicles
/// on it (#650). A stand-in is told apart by its size: more than twice as wide as all the
/// tiles OMSI has loaded with it (Chicago's are 3.6 to 8 km, its largest real objects -
/// Navy Pier, the Merchandise Mart, the road grids of whole tiles - at most 1.25 km), so
/// the far view keeps every ordinary object. A large model whose entire geometry is far
/// from its origin is also a stand-in: TH_Wald's forest cards sit over a kilometre from
/// their placement, crossing local roads when their distant owner tile is loaded here.
/// So is a large mesh drawn only as a backdrop, every material `[matl_noZwrite]` or
/// `[matl_noZcheck]`: HafenCity's `3_BG_niederbaum` is a 1.6 km strip of the far bank of
/// the Elbe that starts at its placement by the Niederbaumbruecke, and it stood across
/// the road at the Landungsbruecken.
pub(super) fn stand_in_area(
    ot: &ObjectType,
    xf: &Mat4,
    pos: DVec3,
    tile: (i32, i32),
) -> Option<[f64; 4]> {
    let ts = tile_size();
    let loaded = (2 * OMSI_TILE_DIST + 1) as f64 * ts;
    // The footprint belongs to the whole object, regardless of how the exporter
    // splits it into meshes. Separate parts can each fit below the cutoff while
    // their combined extent is a distant scenery backdrop.
    let bounds = ot
        .meshes
        .iter()
        .filter(|(m, _, _)| !m.positions.is_empty())
        .map(|(m, _, _)| mesh_bounds(m, xf, pos))
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        });
    let wide = bounds.is_some_and(|b| (b[2] - b[0]).max(b[3] - b[1]) > 2.0 * loaded)
        || ot
            .meshes
            .iter()
            .any(|(m, _, defs)| stand_in_mesh(m, defs, xf, pos, loaded));
    if !wide {
        return None;
    }
    log::debug!(
        "{} on tile {tile:?} stands in for far tiles: drawn only from the tiles around it",
        ot.sco.path.display()
    );
    Some([
        (tile.0 - OMSI_TILE_DIST) as f64 * ts,
        (tile.1 - OMSI_TILE_DIST) as f64 * ts,
        (tile.0 + OMSI_TILE_DIST + 1) as f64 * ts,
        (tile.1 + OMSI_TILE_DIST + 1) as f64 * ts,
    ])
}

pub(super) fn stand_in_mesh(
    m: &MeshData,
    defs: &[MaterialDef],
    xf: &Mat4,
    pos: DVec3,
    loaded: f64,
) -> bool {
    let b = mesh_bounds(m, xf, pos);
    let width = (b[2] - b[0]).max(b[3] - b[1]);
    if width > 2.0 * loaded {
        return true;
    }
    if width <= FAR_BACKDROP_MIN || m.positions.is_empty() {
        return false;
    }
    // a picture that never hides what is drawn after it, wherever it starts: a backdrop
    let never_hides = !defs.is_empty() && defs.iter().all(|d| d.no_z_write || d.no_z_check);
    if never_hides && width > loaded {
        return true;
    }
    // A mesh modelled wholly beyond the tiles OMSI loads with its object is seen in OMSI
    // only from those tiles, whatever its size past a few streets': London's Walworth Road
    // junction carries a copy of the Elephant & Castle buildings some 1.2 km north of it,
    // a backdrop for the view from there, and drawn from everywhere it stood across London
    // Road at the line 45 terminus. A small part far off is no backdrop and keeps its
    // object in the far view.
    // Measure the offset in the model's own frame, before heading rotates its bounds:
    // the world AABB of a diagonal card can include its origin although the card is
    // wholly far away. Small offset parts and ordinary long models keep the far view.
    let local = mesh_bounds(m, &Mat4::IDENTITY, DVec3::ZERO);
    let nearest = glam::Vec3::new(
        0.0f64.clamp(local[0], local[2]) as f32,
        0.0f64.clamp(local[1], local[3]) as f32,
        0.0,
    );
    xf.transform_vector3(nearest).length() as f64 > loaded
}

/// The width (m) from which a mesh wholly beyond the tiles loaded with its object is a
/// backdrop for them (`stand_in_mesh`): a block of a few streets, not a house or a sign.
const FAR_BACKDROP_MIN: f64 = 150.0;

/// World bounds (min x, min y, max x, max y) of a mesh placed with `xf` at `origin`.
pub(super) fn mesh_bounds(m: &MeshData, xf: &Mat4, origin: DVec3) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in &m.positions {
        let w = xf.transform_point3(*p).as_dvec3() + origin;
        b[0] = b[0].min(w.x);
        b[1] = b[1].min(w.y);
        b[2] = b[2].max(w.x);
        b[3] = b[3].max(w.y);
    }
    b
}

/// Which look at the texture budget (see [`World::update_texture_budget`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum BudgetPass {
    /// The one a second.
    Timed,
    /// Now, the whole of it.
    Now,
    /// After a streaming frame: only when over the budget.
    AfterStreaming,
}
