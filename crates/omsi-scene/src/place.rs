//! Placing a staged tile: crossings warped onto the ground, final ground, objects.
use super::*;
use omsi_render::{LayerObject, ObjectFlats};
use omsi_sim::world_data::TrafficArrival;

impl World {
    /// The crossings of `st` warped onto the ground: object index → its own meshes.
    ///
    /// A junction plate is one flat object covering a couple of hundred metres, and the
    /// roads running into it do not all lie at its height. `[crossing_heightdeformation]`
    /// names a coarse height field in the plate's own frame: every vertex of the plate is
    /// raised by it, so the plate keeps its kerbs and camber and its arms meet their roads.
    pub(super) fn warp_crossings(
        &self,
        st: &StagedTile,
        src: &HashMap<(i32, i32), Arc<StagedTile>>,
    ) -> HashMap<usize, Arc<Vec<MeshData>>> {
        let mut out: HashMap<usize, Arc<Vec<MeshData>>> = HashMap::new();
        for (i, o) in st.objects.iter().enumerate() {
            if Self::provisional_pose(st, o, src).is_none() {
                continue;
            }
            if let Some(meshes) = o.ot.deformed_meshes() {
                out.insert(i, meshes);
            }
        }
        out
    }

    /// The ground of tile `key`: the tile's `.terrain` as Omsi.exe loads it, which the objects
    /// stand on. The editor's "align the terrain to this spline" (`[spline_terrain_align]`)
    /// and a crossing's `[crossing_heightdeformation]` were applied when the map was made;
    /// `OMSI_TERRAIN_ALIGN=1` and `OMSI_CROSSING_DEFORM=1` apply them again (A/B runs).
    /// Returns the ground, the ground points aligned, the biggest move (with where it was)
    /// and whether a crossing deformed it.
    pub(super) fn final_ground(
        &self,
        key: (i32, i32),
        src: &HashMap<(i32, i32), Arc<StagedTile>>,
    ) -> (Terrain, usize, Option<(f32, f64, f64)>, bool) {
        let mut t = src[&key].base_terrain.clone();
        let (x0, y0) = (key.0 as f64 * tile_size(), key.1 as f64 * tile_size());
        let (x1, y1) = (x0 + tile_size(), y0 + tile_size());
        let n = t.samples();
        let cell = tile_size() as f32 / t.cells.max(1) as f32;
        let (mut aligned_points, mut biggest) = (0usize, None);
        // one order whatever the hash map's (the rasters keep the highest surface, but a
        // tie should not depend on it either)
        let mut order: Vec<&Arc<StagedTile>> = src.values().collect();
        order.sort_by_key(|q| (q.tx, q.ty));
        // (Omsi.exe does not move the ground at all when it loads a map: the editor's "align
        // the terrain to the spline" wrote the heights into the tile's `.terrain`, and the
        // flag left in the map describes the spline's terrain profile. The render mesh
        // fits its solid backing separately in `cut_tile`. Pulled onto the road again
        // here, every coarse vertex under it took
        // the height of whatever lay over it, and between those five-metre points the
        // ground's triangles cut through the camber and past the kerbs: a piece of road
        // gone under the grass, while beside it the ground stood lifted over the verge.
        // `OMSI_TERRAIN_ALIGN=1` still does it.)
        if omsi_cfg::flags::OMSI_TERRAIN_ALIGN.is_set() {
            let mut ts = TileSurface::new(SURFACE_RASTER);
            let mut reach = 0.0f32;
            let mut any = false;
            for q in &order {
                for (i, r) in &q.align {
                    let Some(sp) = q.splines.get(*i) else {
                        continue;
                    };
                    let b = &sp.bounds;
                    if b[2] < x0 - 20.0 || b[0] > x1 + 20.0 || b[3] < y0 - 20.0 || b[1] > y1 + 20.0
                    {
                        continue;
                    }
                    ts.rasterize(&sp.shape, &Mat4::IDENTITY, q.origin, key.0, key.1);
                    reach = reach.max(*r);
                    any = true;
                }
            }
            if any {
                // a terrain vertex takes the road's height where the road is under it, and
                // half of the difference one cell further out, so the ground runs into the
                // verge instead of stepping
                let ring = (reach / cell).ceil().clamp(1.0, 3.0) as i32;
                let mut heights: Vec<Option<f32>> = vec![None; n * n];
                for iy in 0..n {
                    for ix in 0..n {
                        if let Some(h) = ts.sample(ix as f32 * cell, iy as f32 * cell) {
                            heights[iy * n + ix] = Some(h);
                        }
                    }
                }
                let mut out = t.heights.clone();
                for iy in 0..n {
                    for ix in 0..n {
                        let k = iy * n + ix;
                        if let Some(h) = heights[k] {
                            let d = (h - t.heights[k]).abs();
                            if biggest.map(|(b, _, _)| d > b).unwrap_or(true) {
                                biggest = Some((
                                    d,
                                    x0 + (ix as f32 * cell) as f64,
                                    y0 + (iy as f32 * cell) as f64,
                                ));
                            }
                            out[k] = h;
                            aligned_points += 1;
                            continue;
                        }
                        // the skirt: blend towards the nearest aligned vertex
                        let mut best: Option<(i32, f32)> = None;
                        for dy in -ring..=ring {
                            for dx in -ring..=ring {
                                let (jx, jy) = (ix as i32 + dx, iy as i32 + dy);
                                if jx < 0 || jy < 0 || jx >= n as i32 || jy >= n as i32 {
                                    continue;
                                }
                                if let Some(h) = heights[jy as usize * n + jx as usize] {
                                    let d = dx.abs().max(dy.abs());
                                    if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                                        best = Some((d, h));
                                    }
                                }
                            }
                        }
                        if let Some((d, h)) = best {
                            let w = 1.0 - d as f32 / (ring as f32 + 1.0);
                            let v = t.heights[k] + (h - t.heights[k]) * w;
                            if (v - t.heights[k]).abs() > 0.01 {
                                aligned_points += 1;
                            }
                            out[k] = v;
                        }
                    }
                }
                t.heights = out;
            }
        }
        // (Nor does it press the ground into a crossing's `[crossing_heightdeformation]` mesh:
        // Omsi.exe reads that mesh only to warp the plate and to give its paths their heights
        // (0x7ba818, "Path deform"); the editor's terrain tools left the ground as the
        // `.terrain` has it. Pressed in here, the ground stood up to 2.3 m over a Spandau
        // pavement in front of the houses beside a junction, and everything standing on the
        // ground - every pole, sign and tree there - floated over the pavement with it (#860).
        // `OMSI_CROSSING_DEFORM=1` still does it.)
        let mut deformed = false;
        if omsi_cfg::flags::OMSI_CROSSING_DEFORM.is_set() {
            let mut ds = TileSurface::new(SURFACE_RASTER);
            let mut any = false;
            for q in &order {
                for o in &q.objects {
                    let Some(d) = &o.ot.deform else { continue };
                    let Some(pose) = Self::provisional_pose(q, o, src) else {
                        continue;
                    };
                    let b = mesh_bounds(d, &pose.rot, pose.pos);
                    if b[2] < x0 || b[0] > x1 || b[3] < y0 || b[1] > y1 {
                        continue;
                    }
                    ds.rasterize(d, &pose.rot, pose.pos, key.0, key.1);
                    any = true;
                }
            }
            if any {
                for iy in 0..n {
                    for ix in 0..n {
                        if let Some(h) = ds.sample(ix as f32 * cell, iy as f32 * cell) {
                            let k = iy * n + ix;
                            deformed |= (t.heights[k] - h).abs() > 0.01;
                            t.heights[k] = h;
                        }
                    }
                }
            }
        }
        (t, aligned_points, biggest, deformed)
    }

    /// Stand the objects of a staged tile on its final ground, hang the attached ones on
    /// their parents, and register what the traffic, the passengers, the collisions and the
    /// lights need from them.
    pub(super) fn place_tile(
        &self,
        key: (i32, i32),
        staged: &HashMap<(i32, i32), Arc<StagedTile>>,
        layout: &TileLayout,
        stats: &Mutex<LoadStats>,
    ) -> Option<Prepared> {
        let src = Self::sources(layout, staged, key);
        let st = src.get(&key)?.clone();
        let res = self.resolve(key, &src)?;
        let (tx, ty) = key;
        let first_load = self.seeded.lock().insert(key);
        let terrain: &Terrain = &res.terrain;
        self.data.update(|d| {
            Arc::make_mut(&mut d.ground)
                .terrains
                .insert(key, res.terrain.clone())
        });
        let ground_at = |x: f64, y: f64| -> f64 {
            let lx = (x - st.origin.x).clamp(0.0, tile_size()) as f32;
            let ly = (y - st.origin.y).clamp(0.0, tile_size()) as f32;
            terrain.sample(lx, ly) as f64
        };
        let mut state = TileState::default();
        let mut lanes: Vec<Lane> = if first_load {
            std::mem::take(&mut *st.lanes.lock())
        } else {
            Vec::new()
        };
        // (the options' cap as a chance per space, as Omsi.exe fills its spaces: see
        // `parked_share`)
        let parked_chance =
            self.parked_chance(st.objects.iter().filter(|o| o.parked).count(), first_load);
        let mut objects: Vec<PlacedObject> = Vec::new();
        let mut trees = Vec::new();
        let debug_objects = omsi_cfg::flags::OMSI_DEBUG_OBJECTS.is_set();
        let check_objects = omsi_cfg::flags::OMSI_CHECK_OBJECTS.is_set();
        let debug_float = omsi_cfg::flags::OMSI_DEBUG_FLOAT.is_set();
        let index = self.index();
        // where the tile's objects stand, published with the tile's (`WorldData::objects`)
        let mut placed_at: Vec<(i64, omsi_sim::world_data::Place)> = Vec::new();
        // the tile's stop signs (#1941, `omsi_sim::traffic::mark_stop_signs`)
        let mut stop_signs: Vec<(DVec3, f64)> = Vec::new();
        for (oi, (o, fp)) in st.objects.iter().zip(res.poses.iter()).enumerate() {
            let Some(Pose { pos, rot: xf }) = *fp else {
                continue;
            };
            if o.parked && !crate::parked_share::space_taken(o.key, parked_chance) {
                continue;
            }
            // (chosen while the cap is full: placed hidden, it comes out as tiles go; the
            // slot is taken in one step, since tiles are placed in parallel)
            let held = o.parked && !self.reserve_parked();
            if held {
                self.parked_held.lock().hold(o.key, key);
            }
            if let (true, Placement::Ground { x, y, .. }) = (debug_float, &o.place) {
                // how far the object stood off the ground when it was placed before the
                // roads and crossings had pulled the ground about
                let (lx, ly) = (
                    (x - st.origin.x).clamp(0.0, tile_size()) as f32,
                    (y - st.origin.y).clamp(0.0, tile_size()) as f32,
                );
                let moved = terrain.sample(lx, ly) - st.base_terrain.sample(lx, ly);
                if moved.abs() > 0.3 {
                    log::info!(
                        "float: {} id {} at ({:.1}, {:.1}): the ground under it moved {:+.2} m (it stood {:.2} m {} before)",
                        o.ot.sco.path.display(),
                        o.id,
                        x,
                        y,
                        moved,
                        moved.abs(),
                        if moved < 0.0 {
                            "in the air"
                        } else {
                            "in the ground"
                        }
                    );
                }
            }
            let ot = o.ot.clone();
            let heading = Pose { pos, rot: xf }.heading();
            // (a spline attachment row's first object stands for the row: an entry point or a
            // stop put on a road is found by its id)
            if o.map_object || o.instance == 0 {
                placed_at.push((o.id, (pos, [heading, 0.0, 0.0])));
            }
            if first_load && omsi_sim::traffic::is_stop_sign(&ot.sco.path.to_string_lossy()) {
                stop_signs.push((pos, heading));
            }
            if o.parked && !held {
                state.parked_count += 1;
            }
            if o.parked {
                // on the ground: the lane match of the traffic is by distance in 3D
                state.parked_cars.push((o.key, pos, heading));
            }
            if ot.sco.is_bus_stop {
                state.bus_stops.push((
                    o.id,
                    pos,
                    heading,
                    o.extra.first().cloned().unwrap_or_default(),
                ));
            }
            if let Some(rel) = &ot.sco.passenger_cabin {
                // waiting places: an object's `[passpos]` in its own frame (the editor-only
                // markers have no mesh, so this comes before that test)
                let dir = ot
                    .sco
                    .path
                    .parent()
                    .map(|d| d.to_path_buf())
                    .unwrap_or_default();
                if let Some(cabin) = self.waiting_cabin(&omsi_cfg::resolve_path(&dir, rel)) {
                    state
                        .waiting_places
                        .extend(waiting_places(&cabin, o.id, pos, xf, heading));
                }
            }
            if crate::complexity::left_out(o, self.settings.object_complexity()) {
                continue;
            }
            if let Some(mut tree) = tree_of(&ot, o, pos, heading) {
                // (a season's phase: this tree's own look)
                tree.1 = self.tree_look_texture(&ot, &tree.1, o.key, pos);
                trees.push(tree);
                continue;
            }
            // Stock junctions carry a light program even where the map places no signals.
            // Use the map-wide index so lamps on an unloaded neighbouring tile still count.
            let controller = self.object_controller(&ot, o, pos, &index);
            // (a `[helparrow]` object goes on: it is put up hidden, and drawn while the route
            // arrows are on - see `World::show_help_arrows`)
            // A meshless `[surface]` object with a `[collision_mesh]` still gives the wheels
            // a road even though there is nothing to draw: X10's `StrSchaden3.sco` is such
            // a road-damage plate. Keep only those meshless surfaces in the placed set so the
            // terrain cut can raster their collision mesh; an editor-only object that still
            // has a render mesh must stay hidden, as it was before.
            let drive_only = ot.sco.surface && ot.collision.is_some() && ot.meshes.is_empty();
            if (ot.sco.only_editor || ot.meshes.is_empty()) && !drive_only {
                // invisible sound sources (ambient sound objects) and children of a
                // crossing naming one of its lights still run their script
                if let (Some(program), Some(light_parent)) = (
                    &ot.program,
                    hidden_script(&ot, o, &index.traffic_light_parents),
                ) {
                    let inst = omsi_sim::scenery::SceneryInstance::new(
                        program.clone(),
                        &ot.mesh_defs(),
                        self.script_clock(),
                        &o.extra,
                    );
                    self.scripted.lock().push(ScriptedObject {
                        ty: ot.clone(),
                        pos,
                        xf,
                        instances: Vec::new(),
                        inst,
                        controller: None,
                        light_index: 0,
                        light_parent,
                        map_id: o.id,
                        variants: Vec::new(),
                        sounds: None,
                        tile: key,
                        var_parent: o.lamp_parent,
                        texts: Vec::new(),
                        arrivals: false,
                        htmls: Vec::new(),
                        alpha_slots: Vec::new(),
                        alpha_last: Vec::new(),
                        script_lamps: Vec::new(),
                    });
                }
                // An editor-only object still lays its paths out: OMSI's invisible
                // crossings (Novi Sad's junctions are 52-path `[onlyeditor]` objects, their
                // light program driving the lamps placed round them) are where its traffic
                // and its timetable buses turn - skipped, the junctions were holes in the
                // road network and every bus route through one jumped across it.
                if first_load && !ot.sco.paths.is_empty() {
                    lanes.extend(object_lanes(
                        &ot.sco,
                        pos,
                        [heading, 0.0, 0.0],
                        controller,
                        key,
                        o.id,
                        &o.rules,
                    ));
                }
                continue;
            }
            let is_surface = ot.sco.render_type.is_ground_layer() || ot.sco.surface;
            if check_objects && is_surface {
                let over = pos.z - ground_at(pos.x, pos.y);
                if !(-1.0..=3.0).contains(&over) {
                    log::info!(
                        "surface object {:+.1} m from the ground at ({:.0}, {:.0}): {} (stored as {})",
                        over,
                        pos.x,
                        pos.y,
                        ot.sco.path.display(),
                        match o.place {
                            Placement::Ground { .. } => "height above the terrain",
                            Placement::Pose(_) => "absolute height",
                            Placement::Attached { .. } => "attachment",
                        }
                    );
                }
            }
            if first_load {
                lanes.extend(placed_object_lanes(
                    &ot, o, pos, xf, heading, controller, key,
                ));
            }
            self.object_collision(&mut state, &st, &ot, o, (pos, xf, heading), is_surface);
            if !ot.model.smokes.is_empty() || !ot.model.particle_emitters.is_empty() {
                let set = omsi_sim::particles::ParticleSet::new(
                    ot.model.particle_systems(),
                    (o.id as u64) ^ 0x51ed_2701,
                );
                self.particle_objects
                    .lock()
                    .entry(key)
                    .or_default()
                    .push(ParticleObject::new(o.id, pos, xf, set));
                // (its emitters read the variables of the scripted object of the same id)
                self.scripted
                    .lock()
                    .inbox
                    .push(omsi_sim::scenery::SceneryChange::Watch(o.id));
            }
            for tb in &ot.sco.trigger_boxes {
                if let Some((time, fade)) = tb.reverb {
                    let bb = [
                        tb.size[0],
                        tb.size[1],
                        tb.size[2],
                        tb.center[0],
                        tb.center[1],
                        tb.center[2],
                    ];
                    state.reverb_zones.push((
                        omsi_sim::collision::Obb::from_box(bb, pos, heading),
                        time,
                        fade,
                    ));
                }
            }
            // (Omsi.exe sets one flag for `[petrolstation]` and `[depot]` alike, 0x7b504b, and
            // the pump looks for that flag (0x7d4d64): a depot building is a filling station
            // too - Hamburg's Alsterdorf yard has no `[petrolstation]` object, #1847)
            if ot.sco.is_petrol_station || ot.sco.is_depot {
                if let Some(bb) = ot.sco.bounding_box.or_else(|| ot.local_box()) {
                    state
                        .petrol_stations
                        .push(omsi_sim::collision::Obb::from_box(bb, pos, heading));
                }
            }
            // what the outside camera cannot pass through: houses, walls, shelters, canopies
            // (surface objects too - a petrol station is a drivable [surface] with a roof)
            if let Some(shape) = ot.camera_shape() {
                state.blockers.push(crate::camera_arm::Blocker {
                    ty: Arc::downgrade(&ot),
                    pos,
                    xf,
                    radius: shape.radius(),
                });
            }
            let lamp = object_lamp(&ot, o, pos, &index);
            // lights of the placed object
            object_lights(
                &mut state,
                &ot,
                pos,
                xf,
                lamp,
                o.key,
                &self.publisher_texture_dirs,
            );
            if debug_objects {
                let kind = match (&o.place, o.map_object) {
                    (Placement::Attached { .. }, _) => "attachObj",
                    (_, true) => "object",
                    (Placement::Pose(_), false) => "spline row",
                    (Placement::Ground { .. }, false) => "object",
                };
                log::info!(
                    "object {} id {} at ({:.1}, {:.1}, {:.1}) rot {:.1} tile ({tx}, {ty}) {kind}",
                    ot.sco.path.display(),
                    o.id,
                    pos.x,
                    pos.y,
                    pos.z,
                    heading
                );
            }
            objects.push(PlacedObject {
                ot,
                pos,
                xf,
                lamp,
                map_id: o.id,
                key: o.key,
                controller,
                strings: o.extra.clone(),
                warped: res.warped.get(&oi).cloned(),
                var_parent: o.lamp_parent,
                parked: o.parked,
                editable: o.map_object && matches!(o.place, Placement::Ground { .. }),
                script: None,
                layer: Default::default(),
            });
        }
        set_object_layers(&mut objects, st.origin);
        self.data
            .update(|d| Arc::make_mut(&mut d.objects).place(key, placed_at));
        let parked = self.parked_standing(&state);
        if first_load {
            omsi_sim::traffic::mark_stop_signs(&mut lanes, &stop_signs);
            // (together: see `TrafficArrival::Tile`)
            self.traffic_inbox.push(TrafficArrival::Tile {
                tile: key,
                lanes,
                parked,
            });
        } else if self.parked_max > 0 {
            self.traffic_inbox
                .push(TrafficArrival::Parked { tile: key, parked });
        }
        note_place_stats(stats, &st, &res, objects.len());
        self.tile_state.lock().insert(key, state);
        let light_map = self.tile_light_map(key, &st, layout, staged);
        let (splines, ground_splines) = self.tile_splines(&st, &objects, staged, layout);
        Some(Prepared {
            tx,
            ty,
            // (`cut_tile` makes the ground: fitted to the aligned splines, or the saved mesh)
            terrain: None,
            steep: None,
            paint_masks: self.load_ground_paint(&st.path),
            paint: Vec::new(),
            water: st.water,
            splines,
            ground_splines,
            objects,
            trees,
            origin: st.origin,
            light_map: light_map.map(|i| tile_texture(i, false)),
            cut: None,
            images: Arc::new(HashMap::new()),
        })
    }

    /// The light program of a crossing object (its index in `traffic_lights`), made the
    /// first time the object comes up.
    fn object_controller(
        &self,
        ot: &Arc<ObjectType>,
        o: &StagedObject,
        pos: DVec3,
        index: &MapIndex,
    ) -> Option<usize> {
        if !traffic_light_program_enabled(&ot.sco, index.traffic_light_parents.contains(&o.id)) {
            None
        } else {
            let mut numbers = self.controller_of_object.lock();
            let known = numbers.get(&o.id).copied();
            Some(known.unwrap_or_else(|| {
                let program = ot.sco.traffic_lights.iter().map(|l| (l.phases.iter().map(|p| (p.state, p.duration)).collect(), l.approach_dist)).collect();
                let mut c = TrafficLightController::from_program(program, ot.sco.traffic_lights_group, &ot.sco.traffic_light_stop, &ot.sco.traffic_light_jump);
                c.set_askers(ot.sco.traffic_lights.iter().map(|l| l.askers).collect());
                // The other times of day (`[traffic_light_time]`, openOMSI's own line): the
                // object runs each of these programs in its window, the file's own otherwise.
                if !ot.sco.traffic_light_times.is_empty() {
                    let times = ot.sco.traffic_light_times.iter().map(|t| {
                        let program = t.lights.iter().map(|l| (l.phases.iter().map(|p| (p.state, p.duration)).collect(), l.approach_dist)).collect();
                        let mut program = omsi_sim::traffic::LightProgram::from_parts(program, t.group, &t.stop, &t.jump);
                        program.askers = t.lights.iter().map(|l| l.askers).collect();
                        omsi_sim::traffic::TimedProgram { from: f64::from(t.from), to: f64::from(t.to), program }
                    }).collect();
                    c.set_time_programs(times);
                }
                // (one program per owning object: the next number is the count so far; handed
                // over under the lock, so the programs arrive in the order of their numbers)
                let idx = numbers.len();
                numbers.insert(o.id, idx);
                self.traffic_inbox.push(TrafficArrival::Light { index: idx, object: o.id, controller: c });
                if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
                    log::info!("traffic light program {idx}: object {} {} at ({:.1}, {:.1}) cycle {:?} lights {}", o.id, ot.sco.path.display(), pos.x, pos.y, ot.sco.traffic_lights_group, ot.sco.traffic_lights.len());
                }
                idx
            }))
        }
    }

    /// What vehicles hit of a placed object: its collision mesh or its bounding box.
    fn object_collision(
        &self,
        state: &mut TileState,
        st: &StagedTile,
        ot: &Arc<ObjectType>,
        o: &StagedObject,
        (pos, xf, heading): (DVec3, Mat4, f64),
        is_surface: bool,
    ) {
        // What vehicles hit, as OMSI gives it to ODE: the `[collision_mesh]` as a
        // triangle mesh when there is one (it wins over a `[boundingbox]`), else the
        // `[boundingbox]` as a box. A visual mesh without either declaration is not a
        // collision shape, and neither are the extents of a collision mesh: one box
        // around a housing estate's mesh or the Heerstraße bridge stood as an invisible
        // wall across the roads through and under it.
        // Only a `[fixed]` object (or a `[crashmode_pole]`) is solid for the vehicles, as
        // Omsi.exe sets it up (0x7af0a4: the shape is made for those only; any other is a
        // loose body the bus is not stopped by). We made every object with a shape solid:
        // the line plates and name signs hanging off bus stop poles, and any bridge or
        // gantry of a mod map not marked `[fixed]` - an invisible wall under it.
        // (a parked car is a vehicle: it is hit as the traffic is)
        let solid = ot.sco.fixed || ot.sco.crash_mode_pole.is_some() || o.parked;
        // (Not a `[surface]` object, although Omsi.exe makes it `[fixed]` and puts its
        // collision mesh into the tile's static ODE space like any other (0x7af0a4, the
        // vehicle collides with that space in 0x6ff5b8): the Spandau depot's
        // `Betr_S_Bauten` has fence rails 1.9 m up across its yard's drive paths, which
        // the original's buses pass through - something drops those contacts that is not
        // found yet, and made solid here they walled in the whole yard.)
        let mesh_shape = ot
            .collision
            .as_ref()
            .filter(|_| solid && !ot.sco.no_collision && !is_surface && !ot.meshes.is_empty());
        if let Some(c) = mesh_shape {
            let tris = |m: &dyn Fn(glam::Vec3) -> glam::DVec3| -> Vec<[glam::DVec3; 3]> {
                c.indices
                    .chunks_exact(3)
                    .map(|t| {
                        [
                            m(c.positions[t[0] as usize]),
                            m(c.positions[t[1] as usize]),
                            m(c.positions[t[2] as usize]),
                        ]
                    })
                    .collect()
            };
            // the shape is the type's, in its own frame; an object tilted on a slope
            // (rare) gets one of its own, turned by all but its heading
            let yaw = omsi_geometry::object_rotation([heading, 0.0, 0.0]);
            let tilt = yaw.inverse() * xf;
            let upright = (tilt.x_axis.truncate() - glam::Vec3::X).length() < 1e-3
                && (tilt.y_axis.truncate() - glam::Vec3::Y).length() < 1e-3;
            let shape = if upright {
                ot.collision_shape
                    .get_or_init(|| {
                        Arc::new(omsi_sim::collision::MeshShape::from_triangles(
                            tris(&|p| p.as_dvec3()).into_iter(),
                            LOW_OBJECT as f64,
                        ))
                    })
                    .clone()
            } else {
                Arc::new(omsi_sim::collision::MeshShape::from_triangles(
                    tris(&|p| tilt.transform_vector3(p).as_dvec3()).into_iter(),
                    LOW_OBJECT as f64,
                ))
            };
            if !shape.parts.is_empty() {
                if omsi_cfg::flags::OMSI_DEBUG_COLLISION.is_set() {
                    log::info!(
                        "obstacle {} key {} at ({:.1}, {:.1}) z {:.1} rot {:.0}: collision mesh of {} triangles as {} parts{}",
                        ot.sco.path.display(),
                        o.key,
                        pos.x,
                        pos.y,
                        pos.z,
                        heading,
                        c.indices.len() / 3,
                        shape.parts.len(),
                        if upright { "" } else { " (tilted)" }
                    );
                }
                state
                    .mesh_obstacles
                    .push(omsi_sim::collision::MeshObstacle::new(
                        shape, pos, heading, o.key,
                    ));
            }
        } else if solid && !ot.sco.no_collision && !is_surface && !ot.meshes.is_empty() {
            if let Some((bb, declared)) = ot.crash_box().zip(ot.sco.bounding_box) {
                // Ignore flat decals and oversized helpers - and anything whose top stays
                // under a bus floor: a manhole cover's half-metre box centred on the road
                // (ViewApp's Kanaldeckel) stands 25 cm proud of the asphalt, and a
                // pitching bus ran into it as into a wall.
                let top = bb[5] + bb[2] * 0.5;
                // a road that runs through the box (under a bridge, a gantry, an arch,
                // a station hall) says it is no wall there: a mod map's big objects give
                // their whole extent as the `[boundingbox]`, and the bus met an invisible
                // wall across the street (Grand Paris Moulon, Saint Servant)
                let probe = omsi_sim::collision::Obb::from_box(declared, pos, heading);
                let road_through = !o.parked && (declared[0] > 3.0 || declared[1] > 3.0) && {
                    let [r, f] = probe.axes();
                    // a street lane through its footprint, at a height a vehicle on it
                    // would be inside the box (not a road on its roof or far below)
                    st.street_points.iter().any(|w| {
                        let d = w.truncate() - probe.center;
                        d.dot(r).abs() <= probe.half.x
                            && d.dot(f).abs() <= probe.half.y
                            && w.z >= probe.z0 - 1.0
                            && w.z <= probe.z1 - 0.5
                    })
                };
                if road_through && omsi_cfg::flags::OMSI_DEBUG_COLLISION.is_set() {
                    log::info!(
                        "no wall: {} key {} - a road runs through its [boundingbox]",
                        ot.sco.path.display(),
                        o.key
                    );
                }
                if bb[2] > 0.4 && top > LOW_OBJECT && !road_through {
                    let mut obb = omsi_sim::collision::Obb::from_box(bb, pos, heading);
                    obb.pole = ot.sco.crash_mode_pole;
                    obb.id = o.key;
                    // (a car that has driven off leaves its space free)
                    let gone = o.parked && self.departed.lock().contains(&o.key);
                    if o.parked && !gone && self.parked_held.lock().is_held(o.key) {
                        // (held back by the cap: its box comes with it, see `ParkedHold`)
                        self.parked_held.lock().add_box(o.key, obb);
                    } else if !gone {
                        state.obstacles.push(obb);
                        if o.parked {
                            state.parked_boxes.push(obb);
                        }
                    }
                    if omsi_cfg::flags::OMSI_DEBUG_COLLISION.is_set() {
                        log::info!(
                            "obstacle {} key {} at ({:.1}, {:.1}) z {:.1}..{:.1} size {:.1}x{:.1}x{:.1} centre offset ({:.1}, {:.1}) rot {:.0}{}{}",
                            ot.sco.path.display(),
                            o.key,
                            pos.x,
                            pos.y,
                            obb.z0,
                            obb.z1,
                            bb[0],
                            bb[1],
                            bb[2],
                            bb[3],
                            bb[4],
                            heading,
                            if obb.pole.is_some() { " pole" } else { "" },
                            " [boundingbox]"
                        );
                    }
                }
            }
        }
    }

    /// The tile's night light map: baked from the lamps round it, or read from the map.
    fn tile_light_map(
        &self,
        key: (i32, i32),
        st: &StagedTile,
        layout: &TileLayout,
        staged: &HashMap<(i32, i32), Arc<StagedTile>>,
    ) -> Option<omsi_texture::Image> {
        let (tx, ty) = key;
        // the tile's night light map (lamp light pools on the ground). Omsi.exe bakes a
        // `[variable_terrainlightmap]` tile's own from the lamps of the tiles round it once
        // those are loaded (0x780694, unless `[no_generateTerrLightMaps]`) and writes it over
        // the `.map.LM.bmp`: the file is only what the map's last OMSI run left there, if
        // anything. (Novi Sad's light maps are older than its tiles: read from them, a road
        // lay dark under the lamps put up along it since, #951.)
        let file_light_map = || {
            self.global
                .tiles
                .iter()
                .find(|t| t.x == tx && t.y == ty)
                .and_then(|t| {
                    let p = omsi_cfg::resolve_path(&self.map_dir, &format!("{}.LM.bmp", t.file));
                    if omsi_cfg::vfs::is_file(&p) {
                        omsi_texture::decode_file(&p).ok()
                    } else {
                        None
                    }
                })
        };
        let light_map = if st.bakes_light_map {
            Some(bake_light_map(
                &self.light_map_lamps(key, layout, staged),
                st.origin,
            ))
        } else {
            file_light_map()
        };
        let light_map = light_map.map(|img| own_tile_of_light_map(&img));
        // kept for the light map atlas of the splines and [LightMapMapping] objects
        match &light_map {
            Some(img) => {
                self.light_maps.lock().insert(key, Arc::new(img.clone()));
            }
            None => {
                self.light_maps.lock().remove(&key);
            }
        }
        // The lamps' light takes the colour the map's light map gives the ground there: OMSI
        // lights the ground from that map only, and a map's author paints the sodium lamps'
        // orange into it, while the lamp objects' own [maplight] is often a generic white.
        // Lit by that white, the roads and houses under an orange pool of light turned white.
        if let Some(img) = light_map.as_ref() {
            if let Some(state) = self.tile_state.lock().get_mut(&key) {
                tint_lights_from_light_map(&mut state.lights, img, st.origin);
            }
        }
        light_map
    }

    /// The tile's spline meshes for the GPU: their `[terrainmapping]` faces pooled apart,
    /// the rest batched.
    #[allow(clippy::type_complexity)]
    fn tile_splines(
        &self,
        st: &StagedTile,
        objects: &[PlacedObject],
        staged: &HashMap<(i32, i32), Arc<StagedTile>>,
        layout: &TileLayout,
    ) -> (
        Vec<(
            Arc<MeshData>,
            Arc<SplineType>,
            bool,
            DVec3,
            crate::spline_layers::SplineLayer,
        )>,
        Vec<Arc<MeshData>>,
    ) {
        // the whole spline meshes go to the GPU from here (a later load reads the tile again)
        let meshes = st.meshes.lock().take().unwrap_or_default();
        // (in the tile's order, before anything is split off or batched: a spline laid on an
        // earlier one at its height, or on a `[surface]` object, is drawn over it, as in
        // Omsi.exe)
        let levels = if omsi_cfg::flags::OMSI_NO_DRAW_ORDER_DEPTH.is_set() {
            vec![Default::default(); meshes.len()]
        } else {
            // the `[surface]` objects of this tile, and those of the tiles around it that
            // reach into it (a lane near the edge lies on the next tile's junction)
            let size = tile_size() as f32;
            let mut ground: Vec<[glam::Vec3; 3]> = Vec::new();
            let mut add = |ot: &ObjectType,
                           pos: DVec3,
                           xf: &Mat4,
                           warped: Option<&Vec<MeshData>>,
                           edge_only: bool| {
                if !ot.sco.surface {
                    return;
                }
                let at = (pos - st.origin).as_vec3();
                let meshes: Vec<&MeshData> = match warped {
                    Some(w) => w.iter().collect(),
                    None => ot.meshes.iter().map(|(m, _, _)| m).collect(),
                };
                for m in meshes {
                    let placed: Vec<glam::Vec3> = m
                        .positions
                        .iter()
                        .map(|v| at + xf.transform_point3(*v))
                        .collect();
                    if edge_only {
                        let (lo, hi) = placed.iter().fold(
                            (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN)),
                            |(lo, hi), p| (lo.min(*p), hi.max(*p)),
                        );
                        if hi.x < -1.0 || hi.y < -1.0 || lo.x > size + 1.0 || lo.y > size + 1.0 {
                            continue;
                        }
                    }
                    ground.extend(m.indices.chunks_exact(3).filter_map(|t| {
                        let p = |i: u32| placed.get(i as usize).copied();
                        Some([p(t[0])?, p(t[1])?, p(t[2])?])
                    }));
                }
            };
            for o in objects {
                add(&o.ot, o.pos, &o.xf, o.warped.as_deref(), false);
            }
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if (dx, dy) == (0, 0) {
                        continue;
                    }
                    let nk = (st.tx + dx, st.ty + dy);
                    let Some(n) = staged.get(&nk) else { continue };
                    // (resolved now if it is not yet, as the terrain cut does: taken only when
                    // ready, a lane came out right or not by the order the tiles loaded in)
                    let Some(res) = self.resolve(nk, &Self::sources(layout, staged, nk)) else {
                        continue;
                    };
                    for (oi, (o, pose)) in n.objects.iter().zip(res.poses.iter()).enumerate() {
                        let Some(Pose { pos, rot }) = *pose else {
                            continue;
                        };
                        add(
                            &o.ot,
                            pos,
                            &rot,
                            res.warped.get(&oi).map(|w| w.as_ref()),
                            true,
                        );
                    }
                }
            }
            crate::spline_layers::spline_layers(
                &meshes.iter().map(|m| m.as_ref()).collect::<Vec<_>>(),
                &ground,
            )
        };
        let splines: Vec<_> = meshes
            .into_iter()
            .zip(st.splines.iter())
            .zip(levels)
            .map(|((m, sp), level)| (m, sp.ty.clone(), sp.casts_shadow, sp.sort_origin, level))
            .collect();
        let (splines, ground_splines) = if omsi_cfg::flags::OMSI_NO_GROUND_SPLINE_BATCHING.is_set()
            || omsi_cfg::flags::OMSI_NO_SPLINE_BATCHING.is_set()
        {
            (splines, Vec::new())
        } else {
            let mut slots_by_type = HashMap::new();
            let mut rest = Vec::new();
            let mut ground = Vec::new();
            for (mesh, ty, casts, sort_origin, level) in splines {
                let slots: &Vec<usize> = slots_by_type
                    .entry(Arc::as_ptr(&ty) as usize)
                    .or_insert_with(|| {
                        let dirs = self.texture_dirs(&self.root, &ty.dir);
                        let dirs: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
                        ty.def
                            .textures
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| self.textures.cfg(&t.file, &dirs).terrain_mapping)
                            .map(|(i, _)| i)
                            .collect()
                    });
                if slots.is_empty() {
                    rest.push((mesh, ty, casts, sort_origin, level));
                    continue;
                }
                let faces = terrain_ground(&mesh, slots, st.origin, Mat4::IDENTITY, st.origin);
                if !faces.is_empty() {
                    ground.push(Arc::new(faces));
                }
                let mesh = terrain_rest(&mesh, slots);
                if !mesh.ranges.is_empty() {
                    rest.push((Arc::new(mesh), ty, casts, sort_origin, level));
                }
            }
            (rest, batch_ground_splines(ground))
        };
        let splines = batch_static_splines(splines);
        (splines, ground_splines)
    }
}

/// The waiting places of an object's cabin file (`[passpos]`, in the object's own frame) on the map.
fn waiting_places(
    cabin: &omsi_vehicle::PassengerCabin,
    object: i64,
    origin: DVec3,
    xf: Mat4,
    heading: f64,
) -> Vec<omsi_sim::world_data::WaitingPlace> {
    let on_map = |p| origin + xf.transform_vector3(glam::Vec3::from(p)).as_dvec3();
    cabin
        .pass_positions
        .iter()
        .map(|pp| omsi_sim::world_data::WaitingPlace {
            object,
            origin,
            pos: on_map(pp.pos),
            face: heading + pp.rot as f64,
            height: pp.height,
        })
        .collect()
}

/// Of two objects of a tile in one plane the one placed later is seen (`object_layers`).
fn set_object_layers(objects: &mut [PlacedObject], origin: DVec3) {
    if omsi_cfg::flags::OMSI_NO_DRAW_ORDER_DEPTH.is_set() {
        return;
    }
    let warped: Vec<Option<ObjectFlats>> = objects
        .iter()
        .map(|o| o.warped.as_ref().map(|w| ObjectFlats::of(w.iter())))
        .collect();
    let list: Vec<LayerObject> = objects
        .iter()
        .zip(&warped)
        .map(|(o, warped)| LayerObject {
            flats: warped.as_ref().unwrap_or_else(|| {
                o.ot.flats
                    .get_or_init(|| ObjectFlats::of(o.ot.meshes.iter().map(|m| &m.0)))
            }),
            transform: Mat4::from_translation((o.pos - origin).as_vec3()) * o.xf,
            phase: scenery_render_phase(o.ot.sco.render_type),
            surface: o.ot.sco.render_type.is_ground_layer() || o.ot.sco.surface,
            paint: o.ot.paint,
        })
        .collect();
    let layers = omsi_render::object_layers(&list);
    for (o, layer) in objects.iter_mut().zip(layers) {
        o.layer = layer;
    }
}

/// A tree billboard of a placed object: (type, texture, position, height, width, heading).
fn tree_of(
    ot: &Arc<ObjectType>,
    o: &StagedObject,
    pos: DVec3,
    heading: f64,
) -> Option<(Arc<ObjectType>, String, DVec3, f64, f64, f64)> {
    let (tex, min_h, max_h, min_r, max_r) = ot.sco.tree.as_ref()?;
    // Trees are billboards: the map stores texture, height and the ratio of the
    // width to the height chosen by the editor; a row of trees along a spline
    // takes the middle of the type's ranges. OMSI scales its tree by (height x
    // ratio, height, height x ratio) (Omsi.exe 0x77e6b0 fills the record,
    // 0x774444 builds the matrix): the ratio multiplies. Divided by it, as here
    // before, a slim tree (0.4 on Spandau) came out six times too wide and its
    // crown stood metres away from its trunk's place.
    let texture = o
        .extra
        .first()
        .cloned()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| tex.clone());
    let mid_h = ((min_h + max_h) * 0.5) as f64;
    let mid_r = ((min_r + max_r) * 0.5) as f64;
    let height = o
        .extra
        .get(1)
        .map(|s| omsi_cfg::parse_f64(s))
        .filter(|h| *h > 0.0)
        .unwrap_or(if mid_h > 0.0 { mid_h } else { 10.0 });
    let ratio = o
        .extra
        .get(2)
        .map(|s| omsi_cfg::parse_f64(s))
        .filter(|r| *r > 0.0)
        .unwrap_or(if mid_r > 0.0 { mid_r } else { 1.0 });
    Some((ot.clone(), texture, pos, height, height * ratio, heading))
}

/// The paths of a placed object, tilted and deformed with it.
fn placed_object_lanes(
    ot: &ObjectType,
    o: &StagedObject,
    pos: DVec3,
    xf: Mat4,
    heading: f64,
    controller: Option<usize>,
    key: (i32, i32),
) -> Vec<Lane> {
    let mut own = object_lanes(
        &ot.sco,
        pos,
        [heading, 0.0, 0.0],
        controller,
        key,
        o.id,
        &o.rules,
    );
    // An object tilted on a slope (the map's pitch and bank) tilts its paths with
    // it, as the whole object matrix places them in Omsi.exe: laid out by the
    // heading alone, a junction on a hill had flat lanes through a sloping plate
    // and its traffic drove into the road on one side and over it on the other.
    let yaw = omsi_geometry::object_rotation([heading, 0.0, 0.0]);
    let tilt = xf * yaw.inverse();
    if !tilt.abs_diff_eq(Mat4::IDENTITY, 1e-5) {
        for l in own.iter_mut() {
            for q in l.points.iter_mut() {
                *q = pos + tilt.transform_point3((*q - pos).as_vec3()).as_dvec3();
            }
            l.refresh();
        }
    }
    // Paths sample the field independently of the visual mesh: a coarse
    // mesh can have no covered vertices while lane points lie inside it.
    if let Some(field) = ot.deform.as_ref() {
        let inv = xf.inverse();
        for l in own.iter_mut() {
            for q in l.points.iter_mut() {
                let local = inv.transform_point3((*q - pos).as_vec3());
                if let Some(d) = field_height(field, local.x, local.y) {
                    q.z += d as f64;
                }
            }
        }
    }
    own
}

/// Whether a placed object is a traffic lamp: (crossing, light index, lit by any light).
/// Whether an editor-only (or meshless) object runs its script, and if so the crossing
/// light it reads (`ScriptedObject::light_parent`). A sound source does, and so does a
/// child of a crossing that names one of its lights: it reads that light's phase as a
/// visible lamp does. Gerolstein's "BU Gong" (light 4 of the station crossing) read phase
/// 0, red, without it, and rang every two seconds day and night.
fn hidden_script(
    ot: &ObjectType,
    o: &StagedObject,
    crossings: &hashbrown::HashSet<i64>,
) -> Option<Option<(i64, usize)>> {
    let light = light_child_of(crossings, o.lamp_parent, &o.extra);
    (ot.sco.sound.is_some() || light.is_some()).then_some(light)
}

fn object_lamp(
    ot: &ObjectType,
    o: &StagedObject,
    pos: DVec3,
    index: &MapIndex,
) -> Option<(i64, usize, bool)> {
    // (OMSI hands `TrafficLightPhase` to any child of a crossing whose first string
    // names one of its lights, `[trafficlight]` or not - see `names_traffic_light`;
    // a mod lamp without the keyword sat at its "off" picture, blinking yellow.
    // Objects with textures of their own to choose stay ordinary objects.)
    let has_switch = ot.sco.path_switch_dir.iter().any(|d| d.is_some());
    let child_lamp = !has_switch
        && o.lamp_parent
            .is_some_and(|p| index.traffic_light_parents.contains(&p))
        && omsi_world::map_index::names_traffic_light(&o.extra)
        && ot.dynamic_textures.is_empty()
        && !ot
            .meshes
            .iter()
            .any(|(_, _, ov)| ov.iter().any(|m| !m.item && m.freetex.is_some()));
    if ot.sco.is_traffic_light || child_lamp {
        let named = o.extra.first().map(|s| s.trim()).filter(|s| !s.is_empty());
        let index = named.map(|s| omsi_cfg::parse_f64(s) as usize).unwrap_or(0);
        if omsi_cfg::flags::OMSI_DEBUG_LAMPS.is_set() {
            match o.lamp_parent {
                None => log::info!(
                    "traffic light {} (id {}) names no crossing ([varparent]); extra {:?}",
                    ot.sco.path.display(),
                    o.id,
                    o.extra
                ),
                Some(p) => log::info!(
                    "traffic light {} (id {}) at ({:.0}, {:.0}): crossing {p}, light {:?}",
                    ot.sco.path.display(),
                    o.id,
                    pos.x,
                    pos.y,
                    o.extra
                ),
            }
        }
        // (a signal that names no crossing - Korean maps fix pedestrian heads to a
        // road spline without a [varparent] - is a lamp all the same: its lenses
        // follow [visible]/[alphascale] on the dummy phase every unlinked object
        // reads, see `UNLINKED_PHASE`; drawn as plain scenery, the red and the green
        // man were both lit all the time, #988)
        Some((o.lamp_parent.unwrap_or(NO_CROSSING), index, named.is_none()))
    } else {
        None
    }
}

/// How far a virtual `[maplight]` can sit from its emitting mesh and still belong to it.
/// Real pole fixtures put the source within a metre of the emitter; a light metres away is
/// another source that must still see the fixture's shadow.
const POLE_LAMP_SOURCE_REACH: f32 = 1.5;

/// Whether a ray from a source further away from its emitter meets the fixture. A source
/// just outside a lamp head looks into open air; one in a cavity inside the fixture meets
/// the cavity wall on its way out.
fn outward_ray_is_clear(mesh: &MeshData, from: glam::Vec3, dir: glam::Vec3) -> bool {
    !mesh.indices.chunks_exact(3).any(|t| {
        let a = mesh.positions[t[0] as usize];
        let e1 = mesh.positions[t[1] as usize] - a;
        let e2 = mesh.positions[t[2] as usize] - a;
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-6 {
            return false;
        }
        let inv_det = 1.0 / det;
        let tv = from - a;
        let u = tv.dot(p) * inv_det;
        if !(0.0..=1.0).contains(&u) {
            return false;
        }
        let q = tv.cross(e1);
        let v = dir.dot(q) * inv_det;
        if v < 0.0 || u + v > 1.0 {
            return false;
        }
        e2.dot(q) * inv_det > 1e-4
    })
}

/// Legacy pole fixtures can put the virtual `[maplight]` behind the emitting mesh
/// (Spandau's Ufo Big puts it above the pole cap, inside the head; Thüringer Wald's
/// concrete-mast lamps put it just outside a head that encloses its emitter). The source
/// was authored for an unoccluded light map, not as a bulb hidden behind opaque geometry.
/// Require a pole. A directional effect must face away from the source, with that mesh
/// standing between the two: the source may be inside it, or the emitter may be inside
/// it and within reach of a source in open air behind the head. An omnidirectional effect at
/// the source's exact position is the lamp's own bulb wherever the fixture lies
/// (St-Servan's Eclatec Index has it above its head). An unrelated effect elsewhere on
/// the same fixture does not qualify the source.
fn embedded_pole_light(ot: &ObjectType, source: glam::Vec3) -> bool {
    ot.sco.crash_mode_pole.is_some()
        && ot
            .meshes
            .iter()
            .zip(&ot.mesh_def_index)
            .any(|(mesh, &def)| {
                let md = &ot.model.meshes[def];
                md.light_enh_2.iter().any(|effect| {
                    if effect.omni {
                        source == glam::Vec3::from(effect.pos)
                    } else {
                        let emitter = glam::Vec3::from(effect.pos);
                        let to_source = source - emitter;
                        to_source.dot(glam::Vec3::from(effect.dir)) < 0.0
                            && (mesh_encloses_light(&mesh.0, source)
                                || (to_source.length() <= POLE_LAMP_SOURCE_REACH
                                    && outward_ray_is_clear(
                                        &mesh.0,
                                        source,
                                        to_source.normalize(),
                                    )
                                    && mesh_encloses_light(&mesh.0, emitter)))
                    }
                })
            })
}

/// The most a street lamp measures across: a bus shelter, whose roof and walls do shadow the
/// lamp in it, is wider (the slimmest installed one 1.4 m).
const SLIM_FIXTURE_ACROSS: f32 = 0.9;
/// The longest arm of a street lamp; a wall or a fence with a light goes on for longer.
const SLIM_FIXTURE_LENGTH: f32 = 6.0;

/// Whether a slim fixture - a street lamp, a bollard, a light strip - stands between its own
/// `[maplight]` and the ground beneath it. Many lamps write the source into their opaque head or
/// just above it without a `[crashmode_pole]` or a matching effect (Thüringer Wald's
/// Str_Lampe_04, the gas lights and the GDR lamps of Spandau): their own shadow was a black disc
/// round the foot, or all of the light (#5511). A post that only draws its line on the ground
/// keeps its shadow.
fn slim_fixture_shades_its_foot(ot: &ObjectType, source: glam::Vec3) -> bool {
    let points = || ot.meshes.iter().flat_map(|m| &m.0.positions);
    let low = points().fold(glam::Vec3::MAX, |a, p| a.min(*p));
    let high = points().fold(glam::Vec3::MIN, |a, p| a.max(*p));
    let size = high - low;
    if size.x.min(size.y) > SLIM_FIXTURE_ACROSS || size.x.max(size.y) > SLIM_FIXTURE_LENGTH {
        return false;
    }
    // Rings on the ground round the foot (a head to hang up has its foot at its own height). A
    // post's line takes up to 5 of 48 directions in the installed lamps, a head beside the
    // source from 9.
    const RAYS: usize = 48;
    let height = source.z.max(2.0);
    [1.0, 2.0, 3.0].iter().any(|ring| {
        let shaded = (0..RAYS)
            .filter(|&k| {
                let (y, x) = (k as f32 * std::f32::consts::TAU / RAYS as f32).sin_cos();
                let ray = glam::Vec3::new(x * ring, y * ring, -height).normalize();
                ot.meshes
                    .iter()
                    .any(|m| !outward_ray_is_clear(&m.0, source, ray))
            })
            .count();
        shaded * 8 >= RAYS
    })
}

/// Per `[maplight]`: whether its own fixture is left out of its shadow map (the same for every
/// placement of the type: its meshes are walked once).
pub(crate) fn own_lights(ot: &ObjectType) -> &[bool] {
    ot.embedded_lights.get_or_init(|| {
        ot.sco
            .map_lights
            .iter()
            .map(|ml| {
                let source = glam::Vec3::from(ml.pos);
                // (a petrol station's lamp is written into its canopy, which kept it off the ground)
                ot.sco.is_petrol_station
                    || embedded_pole_light(ot, source)
                    || slim_fixture_shades_its_foot(ot, source)
            })
            .collect()
    })
}

/// Generalized winding number: an enclosed point subtends a full sphere. This works
/// with either winding and duplicated seams, unlike a bounding-box containment test.
fn mesh_encloses_light(mesh: &MeshData, source: glam::Vec3) -> bool {
    let source = source.as_dvec3();
    let angle: f64 = mesh
        .indices
        .chunks_exact(3)
        .map(|t| {
            let [a, b, c] =
                [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize].as_dvec3() - source);
            2.0 * a.dot(b.cross(c)).atan2(
                a.length() * b.length() * c.length()
                    + a.dot(b) * c.length()
                    + b.dot(c) * a.length()
                    + c.dot(a) * b.length(),
            )
        })
        .sum();
    angle.abs() > 2.0 * std::f64::consts::PI
}

/// The sprites and `[maplight]`s of a placed object.
fn object_lights(
    state: &mut TileState,
    ot: &ObjectType,
    pos: DVec3,
    xf: Mat4,
    lamp: Option<(i64, usize, bool)>,
    key: i64,
    publisher_texture_dirs: &[PathBuf],
) {
    let switches: Mutex<Vec<LightSwitch>> = Mutex::new(Vec::new());
    // (a light gives several sprites: each takes its own light's switch)
    let coronas = model_lights_owned_with_texture_dirs(
        &ot.model,
        &|_| xf,
        pos,
        &|var| {
            switches.lock().push(LightSwitch::parse(var));
            1.0
        },
        &[],
        publisher_texture_dirs,
    );
    let switches = switches.into_inner();
    for (c, sw) in coronas
        .into_iter()
        .filter_map(|(c, k)| switches.get(k).cloned().map(|sw| (c, sw)))
    {
        // a traffic lamp's red, yellow and green glow with its state
        // (`LightObject::coronas`), not all at once by night
        if lamp.is_some() && matches!(sw, LightSwitch::Variable(_)) {
            continue;
        }
        // (and a lamp the object's own script switches follows its script, by day and by
        // night: see `lamps_switched_by_script`)
        if lamp.is_none() && script_switched(ot, &sw) {
            continue;
        }
        state.coronas.push(StaticCorona {
            corona: c,
            switch: sw,
        });
    }
    let own = own_lights(ot);
    for (k, ml) in ot.sco.map_lights.iter().enumerate() {
        if ot.sco.map_lights[..k]
            .iter()
            .any(|o| o.pos == ml.pos && o.color == ml.color && o.radius == ml.radius)
        {
            continue;
        }
        let p = xf.transform_point3(glam::Vec3::from(ml.pos)).as_dvec3() + pos;
        // `[maplight] … radius` is the core the light fills at full colour; it
        // fades inverse-square beyond and is cut off at six times that. The
        // colour is the brightness, so the intensity stays at one: an Esso sign
        // declared as 0.1 red is a glow by its pumps, not a red wash over the
        // whole street.
        // (A building's window glow is declared with a core of 60 or 120 m: filled at full colour that
        // far round, the ground of the whole street glowed with it, evenly, from windows that light
        // a few metres of their facade. The core is held to 15 m - a street lamp's is 12 - and the
        // light falls off with the square of the distance beyond it. The baked light maps of the vanilla
        // picture keep the authored radius.)
        // (And a building's light is not a street lamp's: a lit room lights the ground outside a
        // fifth as much - a courtyard ringed by lit windows came out as bright as the street under
        // a lamp, as every window added a lamp's full colour.)
        // (A source of 6 to 25 m - a floodlight mast's core is 20, a petrol station's canopy 10 and
        // 20 - is held so for the plain picture, Vanilla and Vanilla+, as before. The Enhanced
        // picture lights its ground by the lamps alone, not by the baked pools as well, and takes it
        // as declared, at its own full colour: see `LightMode`.)
        let window_glow = lamp.is_none() && ml.radius > 6.0;
        let held = ml.radius.max(0.5).min(15.0);
        let glow = if window_glow { 0.2 } else { 1.0 };
        let owner = own.get(k).copied().unwrap_or(false).then_some(key);
        let light = |core: f32, glow: f32, mode: omsi_render::LightMode| omsi_render::PointLight {
            position: p,
            radius: core * 6.0,
            color: [ml.color[0] * glow, ml.color[1] * glow, ml.color[2] * glow],
            intensity: 1.0,
            core,
            housed: true,
            shadow_owner: owner,
            mode,
            ..Default::default()
        };
        if ot.sco.crash_mode_pole.is_some() {
            // A pole's baked maplight radius is often just 2 m, smaller than the
            // height of the head. Give its Enhanced pool room to reach the street.
            let street_core = held.max(0.7 * ml.pos[2].max(0.0)).min(15.0);
            state
                .lights
                .push(light(held, glow, omsi_render::LightMode::Vanilla));
            state
                .lights
                .push(light(street_core, 1.0, omsi_render::LightMode::Enhanced));
        } else if window_glow && ml.radius <= 25.0 {
            state
                .lights
                .push(light(held, glow, omsi_render::LightMode::Vanilla));
            state
                .lights
                .push(light(ml.radius, 1.0, omsi_render::LightMode::Enhanced));
        } else {
            state
                .lights
                .push(light(held, glow, omsi_render::LightMode::Both));
        }
    }
}

/// A lamp of a scenery object whose brightness is a variable of the object's own script.
fn script_switched(ot: &ObjectType, sw: &LightSwitch) -> bool {
    matches!(sw, LightSwitch::Variable(v) if ot.program.as_ref().is_some_and(|p| p.has_script_var(v)))
}

/// The lamps of a scenery object (not a traffic light: its lamps glow with its phase) that
/// its own script switches, with the variable that does: they follow that variable by day
/// and by night, as in OMSI. Kept with the static lamps, which glow whenever it is dark,
/// Gerolstein's departure boards showed their orange "due" and green "departing" lamps all
/// night.
pub(super) fn lamps_switched_by_script(
    ot: &ObjectType,
    pos: DVec3,
    xf: Mat4,
    publisher_texture_dirs: &[PathBuf],
) -> Vec<crate::staging::ScriptLamp> {
    if ot.program.is_none() {
        return Vec::new();
    }
    // (the model's lamps, each with its switch, in the order they are made)
    let named: Mutex<Vec<LightSwitch>> = Mutex::new(Vec::new());
    let glows = model_lights_owned_with_texture_dirs(
        &ot.model,
        &|_| xf,
        pos,
        &|var| {
            named.lock().push(LightSwitch::parse(var));
            1.0
        },
        &[],
        publisher_texture_dirs,
    );
    let named = named.into_inner();
    let mut out = Vec::new();
    for (glow, k) in glows {
        let Some(switch) = named.get(k) else { continue };
        if let LightSwitch::Variable(variable) = switch {
            if script_switched(ot, switch) {
                out.push(crate::staging::ScriptLamp {
                    glow,
                    variable: variable.clone(),
                    level: 0.0,
                });
            }
        }
    }
    out
}

/// Add what placing a tile counted to the load statistics.
fn note_place_stats(stats: &Mutex<LoadStats>, st: &StagedTile, res: &Resolved, placed: usize) {
    let mut s = stats.lock();
    s.failed_objects += st.counts.failed_objects;
    s.empty_spaces += st.counts.empty_spaces;
    s.rows += st.counts.rows;
    s.attached += st.counts.attached;
    s.unattached += res.unattached;
    s.objects_placed += placed;
    s.ground_aligned += res.aligned_points;
    s.ground_aligned_tiles += (res.aligned_points > 0) as usize;
    s.ground_deformed_tiles += res.deformed as usize;
    s.crossings_warped += res.warped.len();
    if let Some(b) = res.biggest {
        if s.ground_moved_most.map(|m| b.0 > m.0).unwrap_or(true) {
            s.ground_moved_most = Some(b);
        }
    }
}

/// The height of a `[crossing_heightdeformation]` field at (x, y) of its object's frame.
pub(super) fn field_height(m: &MeshData, x: f32, y: f32) -> Option<f32> {
    let mut best: Option<f32> = None;
    for t in m.indices.chunks_exact(3) {
        let (a, b, c) = (
            m.positions[t[0] as usize],
            m.positions[t[1] as usize],
            m.positions[t[2] as usize],
        );
        let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if det.abs() < 1e-9 {
            continue;
        }
        let l1 = ((b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)) / det;
        let l2 = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (y - a.y)) / det;
        let l0 = 1.0 - l1 - l2;
        if l0 >= -1e-4 && l1 >= -1e-4 && l2 >= -1e-4 {
            let h = l0 * a.z + l2 * b.z + l1 * c.z;
            best = Some(best.map_or(h, |o: f32| o.max(h)));
        }
    }
    best
}

#[cfg(test)]
mod embedded_light_tests {
    use super::*;

    fn add_cube(mesh: &mut MeshData, size: f32, reverse: bool) {
        let base = mesh.positions.len() as u32;
        mesh.positions.extend([
            glam::Vec3::new(-size, -size, -size),
            glam::Vec3::new(size, -size, -size),
            glam::Vec3::new(size, size, -size),
            glam::Vec3::new(-size, size, -size),
            glam::Vec3::new(-size, -size, size),
            glam::Vec3::new(size, -size, size),
            glam::Vec3::new(size, size, size),
            glam::Vec3::new(-size, size, size),
        ]);
        for mut t in [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ] {
            if reverse {
                t.swap(1, 2);
            }
            mesh.indices.extend(t.map(|i| base + i));
        }
    }

    fn add_cube_at(mesh: &mut MeshData, size: f32, reverse: bool, centre: glam::Vec3) {
        let first = mesh.positions.len();
        add_cube(mesh, size, reverse);
        for p in &mut mesh.positions[first..] {
            *p += centre;
        }
    }

    fn pole_fixture() -> ObjectType {
        let mut mesh = MeshData::default();
        add_cube(&mut mesh, 1.0, false);
        let emitter = omsi_model::LightEnh2 {
            pos: [0.0, 0.0, -0.5],
            dir: [0.0, 0.0, -1.0],
            color: [255.0; 3],
            size: 0.5,
            factor: 1.0,
            ..Default::default()
        };
        ObjectType {
            sco: SceneryObject {
                crash_mode_pole: Some((0.02, 0.7)),
                map_lights: vec![omsi_scenery::sco::MapLight {
                    pos: [0.0; 3],
                    color: [0.4, 0.7, 0.9],
                    radius: 1.5,
                }],
                ..Default::default()
            },
            model: Model {
                // A skipped definition before the loaded mesh exercises def-index mapping.
                meshes: vec![
                    MeshDef::default(),
                    MeshDef {
                        light_enh_2: vec![emitter],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            meshes: vec![(mesh, Vec::new(), Vec::new())],
            mesh_def_index: vec![1],
            sound_path: Default::default(),
            model_dir: Default::default(),
            mesh_visible: vec![None],
            mesh_pivots: vec![Mat4::IDENTITY],
            mesh_shadow: vec![false],
            mesh_casts: vec![true],
            has_mouse_events: false,
            program: None,
            lower_lods: Vec::new(),
            lod0_min: 0.0,
            paint_scheme_count: 0,
            flats: Default::default(),
            dynamic_textures: Vec::new(),
            holes: Vec::new(),
            deform: None,
            collision: None,
            collision_materials: Vec::new(),
            paint: false,
            camera: Default::default(),
            collision_shape: Default::default(),
            embedded_lights: Default::default(),
            mesh_spheres: Default::default(),
            crash_box: Default::default(),
            crossing_meshes: Default::default(),
        }
    }

    #[test]
    fn a_fence_of_one_plane_stays_an_obstacle() {
        let fence = |size: f32| {
            let mut ot = pole_fixture();
            ot.sco.bounding_box = Some([4.0, size, 1.5, 0.0, 0.0, 0.75]);
            ot.model.lods = vec![omsi_model::Lod {
                min_size: 0.0,
                first_mesh: 1,
            }];
            let corners = [[-2.0, 0.0], [2.0, 0.0], [2.0, 1.5], [-2.0, 1.5]];
            ot.meshes[0].0 = MeshData {
                positions: corners.map(|[x, z]| glam::Vec3::new(x, 0.0, z)).to_vec(),
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Default::default()
            };
            ot.crash_box()
        };
        let bb = fence(0.3).expect("still solid");
        assert!(
            (bb[0] - 4.0).abs() < 1e-4 && (bb[1] - 0.04).abs() < 1e-4,
            "{bb:?}"
        );
        assert_eq!(fence(0.01), None);
    }

    #[test]
    fn enclosing_geometry_is_not_a_bounding_box_test() {
        let mut mesh = MeshData::default();
        add_cube(&mut mesh, 2.0, false);
        add_cube(&mut mesh, 1.0, true); // A hollow enclosure: its room is air.
        assert!(!mesh_encloses_light(&mesh, glam::Vec3::ZERO));
        assert!(mesh_encloses_light(&mesh, glam::Vec3::new(1.5, 0.0, 0.0)));
        assert!(!mesh_encloses_light(&mesh, glam::Vec3::new(3.0, 0.0, 0.0)));
        for t in mesh.indices.chunks_exact_mut(3) {
            t.swap(1, 2);
        }
        assert!(mesh_encloses_light(&mesh, glam::Vec3::new(1.5, 0.0, 0.0)));
        assert!(!mesh_encloses_light(&mesh, glam::Vec3::ZERO));
    }

    #[test]
    fn only_enclosed_sources_behind_a_directional_pole_emitter_are_selected() {
        let mut fixture = pole_fixture();
        assert!(embedded_pole_light(&fixture, glam::Vec3::ZERO));
        for no_map_lighting in [false, true] {
            fixture.sco.no_map_lighting = no_map_lighting;
            assert!(
                embedded_pole_light(&fixture, glam::Vec3::ZERO),
                "nomaplighting is not a shadow exemption"
            );
        }
        for source in [
            glam::Vec3::new(0.0, 0.0, -0.75), // Inside, in front of emitter.
            glam::Vec3::new(0.0, 0.0, -0.5),  // Coincident with emitter.
            glam::Vec3::new(0.0, 0.0, 2.0),
        ] {
            // Behind emitter, outside geometry.
            assert!(!embedded_pole_light(&fixture, source), "source {source:?}");
        }
        fixture.sco.crash_mode_pole = None;
        assert!(!embedded_pole_light(&fixture, glam::Vec3::ZERO));
        fixture = pole_fixture();
        fixture.model.meshes[1].light_enh_2[0].omni = true;
        assert!(!embedded_pole_light(&fixture, glam::Vec3::ZERO));
        fixture = pole_fixture();
        fixture.model.meshes[1].light_enh_2[0].dir = [0.0; 3];
        assert!(!embedded_pole_light(&fixture, glam::Vec3::ZERO));
        fixture = pole_fixture();
        fixture.model.meshes[1].light_enh_2.clear();
        assert!(!embedded_pole_light(&fixture, glam::Vec3::ZERO));
        fixture = pole_fixture();
        fixture.mesh_def_index[0] = 0;
        assert!(
            !embedded_pole_light(&fixture, glam::Vec3::ZERO),
            "an emitter on another mesh does not qualify this mesh"
        );
        fixture = pole_fixture();
        fixture.meshes[0].0.indices.clear();
        assert!(!embedded_pole_light(&fixture, glam::Vec3::ZERO));
        fixture = pole_fixture();
        add_cube(&mut fixture.meshes[0].0, 0.25, true);
        assert!(
            !embedded_pole_light(&fixture, glam::Vec3::ZERO),
            "a source in enclosed air does not qualify"
        );
    }

    #[test]
    fn an_enclosed_emitter_behind_a_near_source_is_a_pole_lamp() {
        let mut fixture = pole_fixture();
        // The head holds its emitter, and the maplight is just above it: the head itself
        // would shadow the street below it (Thüringer Wald's concrete-mast lamps).
        fixture.model.meshes[1].light_enh_2[0].pos = [0.0, 0.0, 0.25];
        let source = glam::Vec3::new(0.0, 0.0, 1.5);
        assert!(embedded_pole_light(&fixture, source));
        // A mast grows past the source, so the mesh's bounds still contain it: that must
        // not turn the open air beside the head back into a shadowed cavity.
        add_cube_at(
            &mut fixture.meshes[0].0,
            0.1,
            false,
            glam::Vec3::new(2.0, 0.0, 1.75),
        );
        assert!(embedded_pole_light(&fixture, source));
        // A source the head shines towards is not shaded by it.
        fixture.model.meshes[1].light_enh_2[0].dir = [0.0, 0.0, 1.0];
        assert!(!embedded_pole_light(&fixture, source));
        // A separate light metres above the head still casts the fixture's shadow.
        fixture.model.meshes[1].light_enh_2[0].dir = [0.0, 0.0, -1.0];
        assert!(!embedded_pole_light(
            &fixture,
            glam::Vec3::new(0.0, 0.0, 2.0)
        ));
        // An emitter outside the mesh does not make a source behind it the fixture's own.
        fixture.model.meshes[1].light_enh_2[0].pos = [0.0, 0.0, 2.0];
        assert!(!embedded_pole_light(
            &fixture,
            glam::Vec3::new(0.0, 0.0, 3.0)
        ));
    }

    #[test]
    fn a_slim_lamps_own_head_does_not_shade_its_foot() {
        // no pole, no effect: only the shape tells it is a street lamp
        let mut fixture = pole_fixture();
        fixture.sco.crash_mode_pole = None;
        fixture.model.meshes[1].light_enh_2.clear();
        let lamp = |parts: &[(f32, [f32; 3])]| {
            let mut mesh = MeshData::default();
            for &(size, at) in parts {
                add_cube_at(&mut mesh, size, false, at.into());
            }
            mesh
        };
        let source = glam::Vec3::new(0.0, 0.0, 5.8);
        // the head hangs beside the source (Str_Lampe_04), or holds it (the gas lights)
        for head in [[0.3, 0.0, 4.9], [0.0, 0.0, 5.8]] {
            fixture.meshes[0].0 = lamp(&[(0.25, head)]);
            assert!(slim_fixture_shades_its_foot(&fixture, source), "{head:?}");
        }
        // a thin post beside the source draws its line on the ground, as before
        let post: Vec<_> = (0..50)
            .map(|k| (0.05, [0.4, 0.0, 0.1 * k as f32]))
            .collect();
        fixture.meshes[0].0 = lamp(&post);
        assert!(!slim_fixture_shades_its_foot(&fixture, source));
        // a shelter's roof is wider than a lamp, a wall longer: they shadow their light
        fixture.meshes[0].0 = lamp(&[(0.7, [0.0, 0.0, 4.9])]);
        assert!(!slim_fixture_shades_its_foot(&fixture, source));
        fixture.meshes[0].0 = lamp(&[(0.25, [0.0, 0.0, 4.9]), (0.25, [8.0, 0.0, 4.9])]);
        assert!(!slim_fixture_shades_its_foot(&fixture, source));

        // and the light and the placed fixture share one answer
        fixture.meshes[0].0 = lamp(&[(0.25, [0.3, 0.0, 4.9])]);
        fixture.sco.map_lights[0].pos = source.into();
        assert_eq!(own_lights(&fixture), [true]);
        let mut state = TileState::default();
        let at = (DVec3::ZERO, Mat4::IDENTITY);
        object_lights(&mut state, &fixture, at.0, at.1, None, 456, &[]);
        assert!(!state.lights.is_empty());
        assert!(state.lights.iter().all(|l| l.shadow_owner == Some(456)));
    }

    #[test]
    fn a_petrol_stations_canopy_does_not_shade_its_own_lamp() {
        let mut fixture = pole_fixture();
        fixture.sco.crash_mode_pole = None;
        for (station, owner) in [(false, None), (true, Some(456))] {
            fixture.sco.is_petrol_station = station;
            fixture.embedded_lights = Default::default();
            let mut state = TileState::default();
            let at = (DVec3::ZERO, Mat4::IDENTITY);
            object_lights(&mut state, &fixture, at.0, at.1, None, 456, &[]);
            assert!(state.lights.iter().all(|l| l.shadow_owner == owner));
            assert!(!state.lights.is_empty());
        }
    }

    #[test]
    fn omni_pole_sources_require_a_coincident_effect() {
        let mut fixture = pole_fixture();
        let effect = &mut fixture.model.meshes[1].light_enh_2[0];
        effect.omni = true;
        effect.pos = [0.0; 3];
        effect.dir = [0.0; 3]; // Direction is irrelevant for an omnidirectional effect.
        assert!(embedded_pole_light(&fixture, glam::Vec3::ZERO));
        let mut state = TileState::default();
        object_lights(
            &mut state,
            &fixture,
            DVec3::ZERO,
            Mat4::IDENTITY,
            None,
            456,
            &[],
        );
        assert_eq!(state.lights[0].shadow_owner, Some(456));

        fixture.model.meshes[1].light_enh_2[0].pos[0] = 0.01;
        assert!(
            !embedded_pole_light(&fixture, glam::Vec3::ZERO),
            "even a nearby but distinct omni effect does not qualify"
        );
        fixture.model.meshes[1].light_enh_2[0].pos = [0.0, 0.0, 2.0];
        assert!(
            embedded_pole_light(&fixture, glam::Vec3::new(0.0, 0.0, 2.0)),
            "a bulb above its fixture's head is not shadowed by it"
        );
        fixture.model.meshes[1].light_enh_2[0].pos = [0.0; 3];
        add_cube(&mut fixture.meshes[0].0, 0.25, true);
        assert!(
            embedded_pole_light(&fixture, glam::Vec3::ZERO),
            "a bulb in a lantern's glass box is not shadowed by it"
        );
        fixture = pole_fixture();
        fixture.model.meshes[1].light_enh_2[0].omni = true;
        fixture.model.meshes[1].light_enh_2[0].pos = [0.0; 3];
        fixture.sco.crash_mode_pole = None;
        assert!(
            !embedded_pole_light(&fixture, glam::Vec3::ZERO),
            "an embedded light in a building is not a pole fixture"
        );
    }

    #[test]
    fn placing_embedded_and_exterior_sources_preserves_light_parameters() {
        let mut fixture = pole_fixture();
        let mut outside = fixture.sco.map_lights[0].clone();
        outside.pos = [0.0, 0.0, 2.0];
        fixture.sco.map_lights.push(outside);
        let mut state = TileState::default();
        let position = DVec3::new(10.0, 20.0, 30.0);
        let transform = Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        object_lights(&mut state, &fixture, position, transform, None, 123, &[]);
        // (a pole's source is two lights: the plain picture's, and the Enhanced one whose core
        // reaches the street from the head's height)
        assert_eq!(state.lights.len(), 4);
        for (pair, (source, owner)) in state
            .lights
            .chunks(2)
            .zip(fixture.sco.map_lights.iter().zip([Some(123), None]))
        {
            let held = source.radius.max(0.5).min(15.0);
            let street = held.max(0.7 * source.pos[2].max(0.0)).min(15.0);
            for (placed, (core, mode)) in pair.iter().zip([
                (held, omsi_render::LightMode::Vanilla),
                (street, omsi_render::LightMode::Enhanced),
            ]) {
                assert_eq!(placed.shadow_owner, owner);
                assert_eq!(
                    placed.position,
                    position
                        + transform
                            .transform_point3(glam::Vec3::from(source.pos))
                            .as_dvec3()
                );
                assert_eq!(placed.mode, mode);
                assert_eq!(placed.core, core);
                assert_eq!(placed.radius, core * 6.0);
                assert_eq!(placed.color, source.color);
                assert_eq!(placed.intensity, 1.0);
            }
        }
    }

    /// A floodlight mast's core (20 m) and a petrol station's canopy are held, as before, for the
    /// plain picture and as declared for the Enhanced one; a building's window glow, declared with
    /// a core past 25 m, is held to 15 m and a fifth in both.
    #[test]
    fn floodlights_are_as_declared_in_enhanced_and_held_in_the_plain_picture() {
        use omsi_render::LightMode;
        let mut fixture = pole_fixture();
        fixture.sco.crash_mode_pole = None;
        fixture.sco.map_lights = vec![
            omsi_scenery::sco::MapLight {
                pos: [0.0; 3],
                color: [1.0, 0.776, 0.46],
                radius: 20.0,
            },
            omsi_scenery::sco::MapLight {
                pos: [8.0, 0.0, 0.0],
                color: [1.0; 3],
                radius: 60.0,
            },
        ];
        let mut state = TileState::default();
        object_lights(
            &mut state,
            &fixture,
            DVec3::ZERO,
            Mat4::IDENTITY,
            None,
            7,
            &[],
        );
        assert_eq!(state.lights.len(), 3);
        let [plain, enhanced, glow] = [&state.lights[0], &state.lights[1], &state.lights[2]];
        assert_eq!(
            (plain.mode, plain.core, plain.radius),
            (LightMode::Vanilla, 15.0, 90.0)
        );
        assert!((plain.color[0] - 0.2).abs() < 1e-6 && (plain.color[1] - 0.1552).abs() < 1e-4);
        assert_eq!(
            (enhanced.mode, enhanced.core, enhanced.radius),
            (LightMode::Enhanced, 20.0, 120.0)
        );
        assert_eq!(enhanced.color, [1.0, 0.776, 0.46]);
        assert_eq!(
            (glow.mode, glow.core, glow.radius),
            (LightMode::Both, 15.0, 90.0)
        );
        assert!((glow.color[0] - 0.2).abs() < 1e-6);
        // a street lamp's source (a `lamp`) is a lamp's full colour, one light for both
        let mut state = TileState::default();
        object_lights(
            &mut state,
            &fixture,
            DVec3::ZERO,
            Mat4::IDENTITY,
            Some((3, 0, true)),
            7,
            &[],
        );
        assert!(
            state
                .lights
                .iter()
                .all(|l| l.mode == LightMode::Both && l.color[0] == 1.0)
        );
    }
}

#[cfg(test)]
mod hidden_script_tests {
    use super::*;

    fn editor_only(sound: bool) -> Arc<ObjectType> {
        Arc::new(ObjectType {
            sco: SceneryObject {
                only_editor: true,
                sound: sound.then(|| "bell.cfg".to_string()),
                ..Default::default()
            },
            model: Model::default(),
            meshes: Vec::new(),
            mesh_def_index: Vec::new(),
            sound_path: Default::default(),
            model_dir: Default::default(),
            mesh_visible: Vec::new(),
            mesh_pivots: Vec::new(),
            mesh_shadow: Vec::new(),
            mesh_casts: Vec::new(),
            has_mouse_events: false,
            program: None,
            lower_lods: Vec::new(),
            lod0_min: 0.0,
            paint_scheme_count: 0,
            flats: Default::default(),
            dynamic_textures: Vec::new(),
            holes: Vec::new(),
            deform: None,
            collision: None,
            collision_materials: Vec::new(),
            paint: false,
            camera: Default::default(),
            collision_shape: Default::default(),
            embedded_lights: Default::default(),
            mesh_spheres: Default::default(),
            crash_box: Default::default(),
            crossing_meshes: Default::default(),
        })
    }

    fn child(ot: &Arc<ObjectType>, parent: Option<i64>, extra: &[&str]) -> StagedObject {
        StagedObject {
            ot: ot.clone(),
            id: 11,
            place: Placement::Ground {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                rot: [0.0; 3],
            },
            rules: Vec::new(),
            extra: extra.iter().map(|s| s.to_string()).collect(),
            lamp_parent: parent,
            parked: false,
            map_object: true,
            detail: 0,
            instance: 0,
            key: 11,
        }
    }

    /// An editor-only bell on a level crossing that names the crossing's light 3 runs its
    /// script reading that light, as a visible lamp does; one naming no light (or of a
    /// crossing without lights) is a plain sound source; a silent one naming no light runs
    /// nothing.
    #[test]
    fn an_editor_only_crossing_child_reads_its_light() {
        let crossings: hashbrown::HashSet<i64> = [500].into_iter().collect();
        let bell = editor_only(true);
        assert_eq!(
            hidden_script(&bell, &child(&bell, Some(500), &["3"]), &crossings),
            Some(Some((500, 3)))
        );
        assert_eq!(
            hidden_script(&bell, &child(&bell, Some(500), &["Platform"]), &crossings),
            Some(None)
        );
        assert_eq!(
            hidden_script(&bell, &child(&bell, Some(501), &["3"]), &crossings),
            Some(None)
        );
        let mute = editor_only(false);
        assert_eq!(
            hidden_script(&mute, &child(&mute, Some(500), &["3"]), &crossings),
            Some(Some((500, 3)))
        );
        assert_eq!(
            hidden_script(&mute, &child(&mute, None, &["3"]), &crossings),
            None
        );
    }
}

#[cfg(test)]
mod script_lamp_tests {
    use super::*;

    /// A level crossing sign: its warning lamp "warn_blink" is a variable of its script
    /// ({init} sets 0.4), its street lamp "street_lamp" is not.
    fn crossing_sign() -> ObjectType {
        let mut prog = omsi_script::Program::default();
        let blink = prog.declare_script_var("warn_blink");
        let init = omsi_script::compile::Block {
            ops: vec![omsi_script::Op::Push(0.4), omsi_script::Op::Store(blink)],
            ..Default::default()
        };
        prog.blocks.push(init);
        prog.init.push(0);
        let lamp = |variable: &str, z: f32| omsi_model::LightEnh2 {
            pos: [0.0, 0.3, z],
            omni: false,
            color: [255.0, 40.0, 0.0],
            size: 0.12,
            factor: 1.0,
            variable: variable.to_string(),
            ..Default::default()
        };
        let mesh = MeshDef {
            light_enh_2: vec![lamp("street_lamp", 5.5), lamp("warn_blink", 2.1)],
            ..Default::default()
        };
        ObjectType {
            sco: SceneryObject::default(),
            model: Model {
                meshes: vec![mesh],
                ..Default::default()
            },
            meshes: Vec::new(),
            mesh_def_index: Vec::new(),
            sound_path: Default::default(),
            model_dir: Default::default(),
            mesh_visible: Vec::new(),
            mesh_pivots: Vec::new(),
            mesh_shadow: Vec::new(),
            mesh_casts: Vec::new(),
            has_mouse_events: false,
            program: Some(Arc::new(prog)),
            lower_lods: Vec::new(),
            lod0_min: 0.0,
            paint_scheme_count: 0,
            flats: Default::default(),
            dynamic_textures: Vec::new(),
            holes: Vec::new(),
            deform: None,
            collision: None,
            collision_materials: Vec::new(),
            paint: false,
            camera: Default::default(),
            collision_shape: Default::default(),
            embedded_lights: Default::default(),
            mesh_spheres: Default::default(),
            crash_box: Default::default(),
            crossing_meshes: Default::default(),
        }
    }

    fn placed(
        ot: &Arc<ObjectType>,
        at: DVec3,
        script_lamps: Vec<crate::staging::ScriptLamp>,
    ) -> ScriptedObject {
        ScriptedObject {
            ty: ot.clone(),
            pos: at,
            xf: Mat4::IDENTITY,
            instances: Vec::new(),
            inst: omsi_sim::scenery::SceneryInstance::new(
                ot.program.clone().unwrap(),
                &[],
                omsi_sim::SimClock::default(),
                &[],
            ),
            controller: None,
            light_index: 0,
            light_parent: None,
            map_id: 11,
            variants: Vec::new(),
            sounds: None,
            tile: (2, -1),
            var_parent: None,
            texts: Vec::new(),
            arrivals: false,
            htmls: Vec::new(),
            alpha_slots: Vec::new(),
            alpha_last: Vec::new(),
            script_lamps,
        }
    }

    /// The warning lamp goes with the script (40 % bright after its {init}, dark when the
    /// script sets 0, left out beyond the range); the street lamp stays a static lamp; on
    /// a traffic light neither is static.
    #[test]
    fn script_lamps_glow_as_their_variable_says() {
        let ot = Arc::new(crossing_sign());
        let at = DVec3::new(-300.0, 45.0, 12.0);
        let mut statics = TileState::default();
        object_lights(&mut statics, &ot, at, Mat4::IDENTITY, None, 1, &[]);
        let static_switches: Vec<_> = statics.coronas.iter().map(|c| c.switch.clone()).collect();
        assert!(!static_switches.is_empty());
        assert!(
            static_switches
                .iter()
                .all(|s| *s == LightSwitch::Variable("street_lamp".into())),
            "{static_switches:?}"
        );
        let lamps = lamps_switched_by_script(&ot, at, Mat4::IDENTITY, &[]);
        assert!(!lamps.is_empty() && lamps.iter().all(|l| l.variable == "warn_blink"));
        let mut signal = TileState::default();
        object_lights(
            &mut signal,
            &ot,
            at,
            Mat4::IDENTITY,
            Some((2, 1, false)),
            1,
            &[],
        );
        assert_eq!(signal.coronas.len(), 0);

        let mut set = ScriptedSet::default();
        set.push(placed(&ot, at, lamps));
        let glows = |set: &ScriptedSet, camera: DVec3| {
            let mut out = Vec::new();
            crate::scripted::push_script_lamp_glows(&set.views, camera, 400.0, &mut out);
            out.iter().map(|g| g.brightness).collect::<Vec<f32>>()
        };
        let near = at + DVec3::new(50.0, 0.0, 0.0);
        assert!(
            glows(&set, near).iter().all(|b| (b - 0.4).abs() < 1e-5),
            "{:?}",
            glows(&set, near)
        );
        assert!(!glows(&set, near).is_empty());
        assert!(
            glows(&set, at + DVec3::new(0.0, 450.0, 0.0)).is_empty(),
            "450 m off, beyond the range"
        );
        set.views[0]
            .script_lamps
            .iter_mut()
            .for_each(|l| l.level = 0.0);
        assert!(glows(&set, near).is_empty());
    }
}
