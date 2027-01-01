//! One pane of glass over a step: the water on it, the blades over it, and what is drawn.
use super::*;

/// One step of a pane: how long, in what weather, and the wind and gravity in its frame.
pub(super) struct PaneStep {
    pub(super) dt: f32,
    pub(super) liquid: bool,
    pub(super) visible: bool,
    pub(super) washer: f32,
    /// From the vehicle's frame to the pane's.
    pub(super) inverse: glam::Mat4,
    /// Gravity follows the pane's actual inclination. Relative airflow can carry mobile
    /// water sideways/upwards; small pinned beads stay put.
    pub(super) air: Vec3,
    pub(super) gravity: Vec3,
}

impl Film {
    /// True when a liquid pane is dry, unwiped, has no drops, and receives no rain or washer.
    pub(super) fn is_dry_idle(&self, liquid: bool, falling: f32, washer: f32) -> bool {
        liquid
            && falling <= 0.0
            && washer <= 0.0
            && !self.local
            && self.unwiped <= 0.0
            && self.drops.is_idle()
    }

    /// Rain, snow, the washer and the air on the pane over the step: how wet it gets, the
    /// water running down it and its drops. Returns what pulls at the water.
    pub(super) fn soak(
        &mut self,
        vehicle: &VehicleInstance,
        step: &PaneStep,
        mobile: &mut Vec<(usize, f32)>,
    ) -> Vec3 {
        let PaneStep {
            dt,
            liquid,
            visible,
            gravity,
            mut air,
            ..
        } = *step;
        let washer = if self.swept { step.washer } else { 0.0 };
        let normal_air = pane_depth(air, self.bounds).abs();
        let falling = vehicle.host.falling_precip();
        let rain = falling * (1.0 + normal_air * 0.035).min(2.0);
        let rate = if !liquid && rain > 0.0 {
            rain * (0.09 + falling * 0.10) * SNOW_SETTLING
        } else if rain > 0.0 || (liquid && washer > 0.0) {
            rain * (0.09 + falling * 0.10) + washer * 0.8
        } else if !liquid {
            0.0 // settled snow neither runs off nor dries in the frost
        } else {
            -0.025
        };
        let previous_wetness = self.unwiped;
        self.unwiped = (self.unwiped + rate * dt).clamp(0.0, 1.0);
        // An untouched pane has uniform wetness. Once it is saturated,
        // only its moving drops need updates, not every mask pixel.
        if self.local {
            // Only finite cells are ever read back (every reader guards on
            // finiteness), so the rest of the grid keeps its stale values here:
            // the uniform fill below rewrites them if the pane re-uniformizes.
            for si in 0..self.spans.len() {
                let (y, x0, x1) = self.spans[si];
                let a = y as usize * SIZE + x0 as usize;
                let b = y as usize * SIZE + x1 as usize;
                for wet in &mut self.wet[a..b] {
                    *wet = advance_wetness(*wet, rate, dt);
                }
            }
        } else if previous_wetness != self.unwiped {
            self.wet.fill(self.unwiped);
        }
        air.z += normal_air * 0.6;
        let tangent = pane_project(air, self.bounds[2] < 0.0);
        let air_force = tangent.normalize_or_zero() * (tangent.length_squared() / 130.0).min(9.0);
        let force = gravity + air.normalize_or_zero() * (air.length_squared() / 130.0).min(3.0);
        if liquid && visible {
            if self.local {
                drain_water(
                    &mut self.wet,
                    &self.points,
                    self.bounds,
                    force * 0.12,
                    dt,
                    mobile,
                );
            }
            let wet = &self.wet;
            let points = &self.points;
            let bounds = self.bounds;
            self.drops.advance(
                dt,
                rain + washer,
                pane_project(gravity, bounds[2] < 0.0),
                air_force,
                if bounds[2] > 0.0 {
                    (normal_air * normal_air / 260.0).min(3.0)
                } else {
                    0.0
                },
                |p| {
                    let i = drop_pixel(p, bounds);
                    if points[i].is_finite() {
                        wet[i]
                    } else {
                        f32::NAN
                    }
                },
            );
        }
        force
    }

    /// The blades' sweep over the pane since the last step.
    pub(super) fn wipe_by(&mut self, blades: &[Blade], vehicle: &VehicleInstance, step: &PaneStep) {
        let PaneStep {
            liquid,
            visible,
            washer,
            inverse,
            ..
        } = *step;
        // (a dry pane with no drop on it has nothing to wipe: a blade sweeping it in
        // the sun cost a quarter of a millisecond a frame)
        let dry = !self.local && self.unwiped <= 0.004;
        let drops = liquid && !self.drops.drops.is_empty();
        for blade in blades {
            let current = blade.current.map(|p| inverse.transform_point3(p));
            // (a dry pane is not wiped, so whether the blade reaches it at all is
            // looked at here, while the washer runs)
            if !self.swept
                && washer > 0.0
                && vehicle.mesh_props[blade.mesh].visible
                && blade_reaches(&self.points, self.bounds, self.depth_range, current)
            {
                self.swept = true;
            }
            if !vehicle.mesh_props[blade.mesh].visible || !visible || (dry && !drops) {
                continue;
            }
            let previous = blade.previous.map(|p| inverse.transform_point3(p));
            // A blade that moved far since the last update (a hitch, or a render that
            // runs only now and then) is swept in short steps: one long step pushed
            // its whole load to where the blade happened to stand and left a bank of
            // snow there in the middle of the sweep.
            let travel = previous[0]
                .distance(current[0])
                .max(previous[1].distance(current[1]));
            if travel < 1e-5 {
                continue;
            }
            // (steps narrower than the blade, so the water it pushes up at its ends
            // stays one ridge and does not settle as a comb of separate blobs; but
            // no narrower than a cell of this pane's grid — a finer step cannot be
            // told apart in the mask, yet the washer's fast blade used to pay up to
            // 96 of them per pane per frame)
            let cell = (1.0 / (SIZE as f32 * self.bounds[2].abs()))
                .hypot(1.0 / (SIZE as f32 * self.bounds[3].abs()))
                .max(0.015);
            let steps = (travel / cell).ceil().clamp(1.0, 96.0) as usize;
            let at = |k: usize| {
                let t = k as f32 / steps as f32;
                [
                    previous[0].lerp(current[0], t),
                    previous[1].lerp(current[1], t),
                ]
            };
            if steps <= 4 {
                // One full-frame sweep quad instead of `steps` substeps: the quad is
                // the union of the substep wedges, so the same trajectory is covered
                // and the collected water is pushed to the final leading edge in a
                // single `push_water`. A short step's intermediate ridges would be
                // re-wiped by the next substep anyway; only the long travel below
                // needs them along the path (the bank-of-snow hitch above).
                if !dry {
                    let wiped = wipe(
                        &mut self.wet,
                        &self.points,
                        self.bounds,
                        previous,
                        current,
                        liquid,
                    );
                    self.local |= wiped;
                    self.swept |= wiped;
                }
                if drops {
                    wipe_drops(self, previous, current);
                }
            } else if !sweep_misses(previous, current, self.bounds) {
                // Every substep lies inside the frame's sweep, so a miss for the
                // whole frame is a miss for each substep: test once here instead
                // of paying the projection test per substep on a hitch.
                for k in 0..steps {
                    let (from, to) = (at(k), at(k + 1));
                    if !dry {
                        let wiped =
                            wipe(&mut self.wet, &self.points, self.bounds, from, to, liquid);
                        self.local |= wiped;
                        self.swept |= wiped;
                    }
                    if drops {
                        wipe_drops(self, from, to);
                    }
                }
            }
        }
    }

    pub(super) fn let_runner_go(&mut self, step: &PaneStep, force: Vec3) {
        let PaneStep {
            dt,
            liquid,
            visible,
            ..
        } = *step;
        // The ridge lets a runner go now and then, at uneven times: at a fixed
        // interval a moving blade left its runners' trails evenly spaced, a fence.
        self.runoff_time -= dt;
        if liquid && visible && self.local && self.runoff_time <= 0.0 {
            self.runoff_time = 0.08 + self.drops.random() * 0.3;
            release_runoff(
                &mut self.wet,
                &self.points,
                self.bounds,
                &mut self.drops,
                pane_project(force * 0.12, self.bounds[2] < 0.0),
            );
        }
    }

    /// Put the pane's wetness in its texture when it changed.
    pub(super) fn encode(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        (visible, dt): (bool, f32),
        previous_wetness: f32,
    ) {
        let mut rect = None;
        // A uniform pane encodes to the same byte everywhere, so while its
        // `(unwiped, encoded)` key is unchanged the image already holds it:
        // neither the 16384-pixel loop nor the upload runs. The key mismatch is
        // part of the trigger, not just of the skip below: a pane hidden while
        // its wetness advanced has a stale key on re-show, and may then sit at a
        // constant wetness for the rest of the drive — `previous_wetness` alone
        // would never re-encode it.
        // The mask is encoded and uploaded 30 times a second, not every frame: at 230 fps
        // the 16384-pixel encode of each wiped pane was most of what the wipers cost.
        // (at every rain quality: at 15 the clean glass trailed the blade by centimetres)
        // Skipped frames lose nothing: `local` stays set and a stale key stays
        // different, so the next due frame writes all that changed since.
        let turn = repaint_due(&mut self.mask_phase, dt, MASK_EVERY);
        let due = take_mask_turn(&mut self.mask_due, turn, visible);
        let uniform_key = (!self.local).then_some((
            (self.unwiped * 255.0).round() as u8,
            encode_wetness(self.unwiped),
        ));
        if due && (self.local || previous_wetness != self.unwiped || self.enc_key != uniform_key) {
            let key = if self.local { None } else { uniform_key };
            if !(key.is_some() && self.enc_key == key) {
                let was_local = self.local;
                rect = update_wetness_pixels(
                    &mut self.image.rgba,
                    &self.spans,
                    &self.wet,
                    self.unwiped,
                    &mut self.local,
                );
                self.enc_key = if was_local { None } else { key };
            }
        }
        // (only the rows that changed go up)
        if let Some(rect) = rect {
            if rect[3] == SIZE as u32 {
                renderer.update_texture(scene, self.texture, &self.image);
            } else {
                renderer.update_texture_rect(scene, self.texture, &self.image, rect);
            }
        }
        if !visible {
            // The encode above was skipped: drop the key so the re-show trigger
            // (the `enc_key` mismatch) re-encodes the advanced uniform wetness
            // even if it has stopped changing by then.
            if previous_wetness != self.unwiped {
                self.enc_key = None;
            }
        }
    }

    /// The film's material and its alpha on the drawn pane.
    pub(super) fn show(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        vehicle: &VehicleInstance,
        inst: usize,
        liquid: bool,
    ) {
        let wanted_material = if liquid {
            self.material
        } else {
            self.snow_material
        };
        if scene.instances[inst].materials.get(self.slot) != Some(&wanted_material) {
            renderer.set_material(scene, inst, self.slot, wanted_material);
        }
        // the mask owns wetness; scripts still own visibility. A pane that shows nothing
        // (dry, no drop on it, nothing wiped) keeps its alpha at 0, as its script had it on
        // a dry day: the frame leaves such a layer out (`passes/batch.rs`), drawn it ran
        // the rain shader over the whole windscreen for nothing.
        let shows = (self.local || self.unwiped > 0.0 || !self.drops.drops.is_empty())
            && (liquid || !self.under);
        // (a slot the drawn mesh has no triangles of has no alpha of its own: the
        // instance's list ends at the last slot it draws, while the film's slot comes from
        // the model's materials - indexing past it ended the game on Android)
        // Skip the call when the slot already carries the alpha this film would set (after
        // `set_params`' own clamping for the slot's material): the call would only re-clamp
        // the same values into place, at a clone of the whole alpha list per film per frame.
        let visible = scene.instances[inst].visible;
        let slot_uv = &vehicle.mesh_props[self.mesh].slot_uv;
        let unchanged = {
            let i = &scene.instances[inst];
            // Verify every slot, not just this film's: `set_params` re-clamps all
            // of them, and after a material swap another slot's clamped alpha may
            // no longer match its stored one — the unconditional call used to
            // repair that as a side effect this skip must not lose.
            let clamped = |k: usize, a: f32| {
                i.materials
                    .get(k)
                    .and_then(|id| scene.materials.get(*id))
                    .map_or(a, |m| {
                        Renderer::clamp_slot_alpha(a, m.alpha, m.transmap_declared())
                    })
            };
            i.slot_alpha.iter().enumerate().all(|(k, &a)| {
                let requested = if k == self.slot {
                    if shows { 1.0 } else { 0.0 }
                } else {
                    a
                };
                a == clamped(k, requested)
            }) && i
                .slot_uv
                .iter()
                .enumerate()
                .all(|(k, &u)| u == slot_uv.get(k).copied().unwrap_or([0.0; 2]))
        };
        if !unchanged {
            let mut alpha = scene.instances[inst].slot_alpha.clone();
            if let Some(a) = alpha.get_mut(self.slot) {
                *a = if shows { 1.0 } else { 0.0 };
            }
            renderer.set_params(scene, inst, &alpha, visible, slot_uv);
        }
    }
}
