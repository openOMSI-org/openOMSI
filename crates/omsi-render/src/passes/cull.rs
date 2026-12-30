//! What the camera sees: frustum, fog, size and LOD culling of the instances.

use super::*;

/// The view's frustum and the fog's reach, for the culling.
#[derive(Clone, Copy)]
struct Frustum {
    view: Mat4,
    tan_x: f32,
    tan_y: f32,
    sec_x: f32,
    sec_y: f32,
    fog_far: f32,
}

impl Frustum {
    fn new(f: &FrameCtx) -> Frustum {
        let (camera, lighting, aspect) = (f.camera, f.lighting, f.aspect);
        // Frustum culling by bounding sphere in view space. OpenXR projections
        // are asymmetric; the desktop field of view must not clip an eye's
        // wider side as the head turns.
        let view = Mat4::look_to_rh(f.cam_rel, camera.forward(), camera.up());
        let (tan_x, tan_y) = if let Some(p) = f.projection {
            (
                ((p.z_axis.x - 1.0) / p.x_axis.x)
                    .abs()
                    .max(((p.z_axis.x + 1.0) / p.x_axis.x).abs()),
                ((p.z_axis.y - 1.0) / p.y_axis.y)
                    .abs()
                    .max(((p.z_axis.y + 1.0) / p.y_axis.y).abs()),
            )
        } else {
            let tan_y = (camera.fov_deg.to_radians() * 0.5).tan();
            (tan_y * aspect, tan_y)
        };
        let sec_y = (1.0 + tan_y * tan_y).sqrt();
        let sec_x = (1.0 + tan_x * tan_x).sqrt();
        // nothing behind the fog is drawn: where the fog has swallowed 99 % of a thing
        // there is nothing left to see of it (a storm's 700 m of sight cuts the draws
        // of a city map by two thirds)
        //
        // The enhanced picture's fog is another one: none at all below the weather's
        // 1e-4 (the clear air there is the sky model's, kilometres deep), and above it a
        // layer that thins out with height (`layer_depth` in enhanced_common.wgsl, 300 m
        // scale height over the fog's base). Culled by the vanilla density, whatever stood
        // in thin fog went missing in plain sight - most of all seen from above, with the
        // camera zoomed out.
        let fog_far = if f.enhanced_frame {
            if lighting.fog_density > 1e-4 {
                let base = lighting
                    .fog_base
                    .or(lighting.inside.map(|v| v.0.z))
                    .unwrap_or(camera.position.z - 2.0);
                let kh = ((camera.position.z - base).max(0.0) / 300.0) as f32;
                // a point on the ground seen from the camera's height: the thinnest fog a
                // line of sight down to the scenery passes through
                let thin = if kh < 1e-3 {
                    1.0
                } else {
                    (1.0 - (-kh).exp()) / kh
                };
                (4.6 / (lighting.fog_density * thin)).min(camera.far)
            } else {
                camera.far
            }
        } else if lighting.fog_density > 1e-7 {
            (4.6 / lighting.fog_density).min(camera.far)
        } else {
            camera.far
        };
        Frustum {
            view,
            tan_x,
            tan_y,
            sec_x,
            sec_y,
            fog_far,
        }
    }
}

/// How far a mirror draws the objects smaller than a terrain tile (m).
const MIRROR_REACH: f32 = 600.0;

/// A mirror leaves out what is small past its reach: the Enhanced picture keeps every
/// road piece and mark, and they were four fifths of a city street's mirror.
/// (`r`: bounding radius, `z`: distance along the view direction)
fn mirror_leaves_out(main_view: bool, inside: bool, r: f32, z: f32) -> bool {
    !inside && !main_view && r <= 100.0 && z - r > MIRROR_REACH
}

/// The screen size an object with this `[detail_factor]` is left out below (see
/// `object_screen_size`): `least` is the setting's, `picture` what a small picture asks for.
/// What fills a good part of a picture is never too small for it, whatever its factor: a bus
/// with a high one went missing from its own mirrors once their pictures shrank (#5141).
fn smallest_drawn(least: f32, picture: f32, detail: f32) -> f32 {
    const NEVER_SMALL: f32 = 0.25;
    (least * detail).max((picture * detail).min(NEVER_SMALL))
}

type FrustumView = (Mat4, f32, f32, f32, f32, f32, f32);

fn frustum_views(origin: DVec3, cameras: &[Camera], aspect: f32) -> Vec<FrustumView> {
    cameras
        .iter()
        .map(|cam| {
            let cam_rel = (cam.position - origin).as_vec3();
            let view = Mat4::look_to_rh(cam_rel, cam.forward(), cam.up());
            let tan_y = (cam.fov_deg.to_radians() * 0.5).tan();
            let tan_x = tan_y * aspect;
            (
                view,
                tan_x,
                tan_y,
                (1.0 + tan_x * tan_x).sqrt(),
                (1.0 + tan_y * tan_y).sqrt(),
                cam.near,
                cam.depth_far(),
            )
        })
        .collect()
}

fn sphere_seen(views: &[FrustumView], c: Vec3, r: f32) -> bool {
    let r2 = r * r;
    views
        .iter()
        .any(|&(view, tan_x, tan_y, sec_x, sec_y, near, far)| {
            let v = view.transform_point3(c);
            let z = -v.z;
            (r >= 0.0 && v.length_squared() <= r2)
                || (z + r >= near
                    && z - r <= far
                    && v.x.abs() <= z * tan_x + r * sec_x
                    && v.y.abs() <= z * tan_y + r * sec_y)
        })
}

impl Renderer {
    /// The instances the camera sees: (instance, distance along the view direction, the
    /// camera is inside its bounds).
    pub(crate) fn cull_view(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        clock: &mut StageClock,
    ) -> Vec<(usize, f32, bool)> {
        let (camera, lighting, with_overlays, enhanced_frame) =
            (f.camera, f.lighting, f.with_overlays, f.enhanced_frame);
        let debug_cull = f.env.debug_cull;
        let fr = Frustum::new(f);
        let Frustum {
            view,
            tan_x,
            tan_y,
            sec_x,
            sec_y,
            fog_far,
        } = fr;
        self.debug_cull_dump(scene, f, &fr);
        let fov_y = camera.fov_deg.to_radians().max(1e-3);
        let max_obj_dist = self.options.max_obj_dist;
        let (least, picture) = (self.options.min_obj_size, lighting.min_obj_size);
        // (a copy: the culling closures run on the worker pool, the renderer is not shared)
        let shadow_blobs = self.shadow_blobs;
        // (instance, distance along the view direction, the camera is inside its bounds)
        // One thread: a few nanoseconds an instance. Spread over the worker pool the
        // hand-over cost more than the work (5 ms a frame for 8 500 instances while the
        // traffic's scripts kept the workers busy).
        // (the main view's last picture, for the hysteresis; the headset's eyes are main
        // views too: without their previous draw list small meshes and LODs blinked at
        // their thresholds while the head turned)
        let main_view = with_overlays || f.xr_view;
        let mut drawn_before = if main_view {
            std::mem::take(&mut *self.history.cull_drawn.borrow_mut())
        } else {
            Vec::new()
        };
        let was_drawn = |i: usize| {
            drawn_before
                .get(i / 64)
                .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
        };
        let (mut sizes_before, mut sizes_now) = if main_view {
            let sizes_before = std::mem::take(&mut *self.history.object_sizes.borrow_mut());
            let mut sizes_now =
                std::mem::take(&mut *self.history.object_sizes_scratch.borrow_mut());
            sizes_now.clear();
            (sizes_before, sizes_now)
        } else {
            Default::default()
        };
        let cull_one = |i: usize, sizes: &mut Vec<([u64; 4], f32)>| -> Option<(usize, f32, bool)> {
            let inst = &scene.instances[i];
            let (c, r) = if scene.cache_bounds {
                scene.view_spheres[i]
            } else {
                Self::bounding_sphere(scene, inst)
            };
            let v = view.transform_point3(c);
            let z = -v.z; // distance along the view direction
            // camera inside the sphere: drawn whatever the frustum says, but the
            // object's LOD still chooses (all levels of a building stood in at once)
            let dist_sq = v.length_squared();
            let inside = r >= 0.0 && dist_sq <= r * r;
            if !inside && z + r < camera.near {
                return None;
            }
            if mirror_leaves_out(main_view, inside, r, z) {
                return None;
            }
            if !inside && (v.x.abs() > z * tan_x + r * sec_x || v.y.abs() > z * tan_y + r * sec_y) {
                return None;
            }
            // (the enhanced sky is not the fog's colour below the horizon: ground
            // left out for the fog let it show through, road-shaped holes in the
            // terrain seen from above, so the ground is always drawn there)
            if !inside && z - r > fog_far && !(enhanced_frame && (inst.surface || r > 100.0)) {
                return None;
            }
            let m = &scene.meshes[inst.mesh];
            let elsewhere = if main_view {
                inst.mirror_only
            } else {
                inst.window_only
            };
            if m.ranges.is_empty() || !inst.visible || elsewhere {
                return None;
            }
            if let Some([x0, y0, x1, y1]) = inst.near_only {
                let c = camera.position;
                if c.x < x0 || c.x > x1 || c.y < y0 || c.y > y1 {
                    return None;
                }
            }
            // OMSI's `[isshadow]` shadow blobs, switched off (see `RenderOptions::shadow_blobs`)
            if inst.blob && !shadow_blobs {
                return None;
            }
            // The screen size: the diameter over the distance to the camera (not the
            // depth along the view: that is largest in the middle of the picture, so
            // a pole looked at straight on shrank below the limit and vanished while
            // it stayed at the edge), as a share of the vertical field of view -
            // of the whole object when the mesh belongs to one (see
            // `set_object_culling`), else of the mesh alone. Surfaces and terrain
            // are never dropped for it. A camera inside the object's sphere gets no
            // size of its own either (OMSI has none, `object_screen_size`): taken as
            // endless there, it held the top level of a backdrop whose picture
            // stands a kilometre from its origin - ProjektKameniste's hills, a flat
            // photograph meant for afar, stood blurred across the road as one drove
            // up to it instead of giving way to the map's own hills.
            let size = if inst.object_radius > 0.0 {
                let scale = Self::instance_scale(scene, inst);
                let radius = inst.object_radius * scale;
                let key = [
                    inst.origin.x.to_bits(),
                    inst.origin.y.to_bits(),
                    inst.origin.z.to_bits(),
                    radius.to_bits() as u64,
                ];
                let ov = view.transform_point3((inst.origin - scene.render_origin).as_vec3());
                let (od, oz) = (ov.length(), -ov.z);
                // performance_maxObjDist, by the distance and by the depth
                let reach = if was_drawn(i) {
                    max_obj_dist * 1.05
                } else {
                    max_obj_dist
                };
                if !inst.any_distance
                    && max_obj_dist > 0.0
                    && (od > radius + reach || oz - radius > reach)
                {
                    return None;
                }
                // one size for the whole object, held while it moves less than
                // 6 % (the view's jitter); every mesh and level of it computes
                // the same key and the same size, so they decide alike
                match sizes.last() {
                    // (an object's meshes follow each other)
                    Some(&(k, size)) if k == key => size,
                    _ => {
                        let fresh = object_screen_size(radius, od, fov_y);
                        let size = match sizes_before.get(&key) {
                            Some(&last) if fresh > last * 0.94 && fresh < last * 1.06 => last,
                            _ => fresh,
                        };
                        if main_view {
                            sizes.push((key, size));
                        }
                        size
                    }
                }
            } else if m.bounds_radius > 0.0 {
                object_screen_size(r, dist_sq.sqrt(), fov_y)
            } else {
                f32::MAX
            };
            // `OMSI_DEBUG_CULL`: what near and in the picture is left out, and why
            let near_dbg =
                debug_cull && with_overlays && (inst.origin - camera.position).length() < 150.0;
            // (an object's size is held already; a lone mesh's is not)
            let keep = if was_drawn(i) && inst.object_radius <= 0.0 {
                0.85
            } else {
                1.0
            };
            let limit = smallest_drawn(least, picture, inst.detail);
            if !inst.surface && size < limit * keep {
                if near_dbg {
                    log::info!(
                        "cull: instance {i} mesh {} at {:.0} m: size {size:.4} < {:.4} (radius {:.1}, detail {})",
                        inst.mesh,
                        (inst.origin - camera.position).length(),
                        limit,
                        inst.object_radius,
                        inst.detail
                    );
                }
                return None;
            }
            // (the top level runs to f32::MAX: `>=` against it left out both levels of
            // every object one stood next to - the parked cars, lamps and houses that
            // vanished close by)
            if (inst.lod.0 > 0.0 || inst.lod.1 < f32::MAX)
                && (size < inst.lod.0 || (inst.lod.1 < f32::MAX && size >= inst.lod.1))
            {
                if near_dbg && size < inst.lod.0 {
                    log::info!(
                        "cull: instance {i} mesh {} at {:.0} m: lod {:.4}..{:.4}, size {size:.4}",
                        inst.mesh,
                        (inst.origin - camera.position).length(),
                        inst.lod.0,
                        inst.lod.1
                    );
                }
                return None;
            }
            Some((i, z, inside))
        };
        let n = scene.instances.len();
        if let Some(cands) = &f.cull_candidates {
            // A mirror batch already tested every instance against the union of its
            // cameras (`mirror_candidates`): only the per-view tests (fog, size, LOD)
            // remain, over the candidates alone.
            let mut sizes = Vec::new();
            let mut visible: Vec<(usize, f32, bool)> = cands
                .iter()
                .filter_map(|&i| cull_one(i, &mut sizes))
                .collect();
            clock.stage(self, "cull", "mirror.cull");
            if f.env.only_surfaces {
                visible.retain(|(i, _, _)| scene.instances[*i].surface);
            }
            return visible;
        }
        let parts = if f.secondary() {
            1
        } else {
            instance_parts(f.pool(self.encoding_pool.as_deref()), n)
        };
        let chunk = n.div_ceil(parts).div_ceil(CULL_BLOCK) * CULL_BLOCK;
        let blocks = Self::cull_blocks(scene);
        let block_seen = |b: usize| {
            let Some(bl) = blocks.as_ref() else {
                return true;
            };
            let (c, r) = bl[b];
            let v = view.transform_point3(c);
            let z = -v.z;
            if r >= 0.0 && v.length_squared() <= r * r {
                return true;
            }
            !(z + r < camera.near
                || (!enhanced_frame && z - r > fog_far)
                || v.x.abs() > z * tan_x + r * sec_x
                || v.y.abs() > z * tan_y + r * sec_y)
        };
        let mut visible = Vec::with_capacity(n / 6);
        for (v, sizes) in run_parts(f.pool(self.encoding_pool.as_deref()), parts, |p| {
            let mut sizes = Vec::with_capacity(sizes_before.len() / parts);
            let mut v = Vec::with_capacity(chunk / 6);
            let end = ((p + 1) * chunk).min(n);
            let mut b = p * chunk;
            while b < end {
                let next = (b + CULL_BLOCK).min(end);
                if block_seen(b / CULL_BLOCK) {
                    v.extend((b..next).filter_map(|i| cull_one(i, &mut sizes)));
                }
                b = next;
            }
            (v, sizes)
        }) {
            visible.extend(v);
            if main_view {
                sizes_now.extend(sizes);
            }
        }
        if main_view {
            *self.history.object_sizes.borrow_mut() = sizes_now;
            sizes_before.clear();
            *self.history.object_sizes_scratch.borrow_mut() = sizes_before;
        }
        if main_view {
            drawn_before.resize(scene.instances.len().div_ceil(64), 0);
            drawn_before.fill(0);
            for &(i, _, _) in &visible {
                drawn_before[i / 64] |= 1u64 << (i % 64);
            }
            *self.history.cull_drawn.borrow_mut() = drawn_before;
        }
        self.debug_flicker(scene, f, &fr, &visible);
        clock.stage(self, "cull", "mirror.cull");
        let only_surfaces = f.env.only_surfaces;
        let visible: Vec<(usize, f32, bool)> = if only_surfaces {
            visible
                .into_iter()
                .filter(|(i, _, _)| scene.instances[*i].surface)
                .collect()
        } else {
            visible
        };
        if f.env.debug_draws {
            let surf = scene.instances.iter().filter(|i| i.surface).count();
            let vis_surf = visible
                .iter()
                .filter(|(i, _, _)| scene.instances[*i].surface)
                .count();
            log::info!(
                "draw: {} instances ({} surface), {} visible ({} surface)",
                scene.instances.len(),
                surf,
                visible.len(),
                vis_surf
            );
        }
        visible
    }

    /// Every instance any of `cameras` could see, by bounding sphere against the union
    /// of their frustums (block-prefiltered). A conservative superset of each view's
    /// `cull_view`: near/far/frustum only - fog, size and LOD stay per view, so no
    /// mirror loses an object the old per-mirror cull kept. The far end is each
    /// camera's `depth_far`, not its `far`: an enhanced view's per-view cull keeps
    /// surfaces (and large instances) past the fog far, and its projection reaches
    /// to `depth_far`, so a plain `far` here would drop backdrop the mirror shows.
    pub(crate) fn mirror_candidates(
        &self,
        scene: &Scene,
        cameras: &[Camera],
        aspect: f32,
    ) -> Vec<usize> {
        let views = frustum_views(scene.render_origin, cameras, aspect);
        let seen = |c: Vec3, r: f32| sphere_seen(&views, c, r);
        let blocks = Self::cull_blocks(scene);
        let mut out = Vec::new();
        for (block, instances) in scene.instances.chunks(CULL_BLOCK).enumerate() {
            if let Some(bl) = &blocks {
                let (c, r) = bl[block];
                if !seen(c, r) {
                    continue;
                }
            }
            for (offset, inst) in instances.iter().enumerate() {
                let i = block * CULL_BLOCK + offset;
                let (c, r) = if scene.cache_bounds {
                    scene.view_spheres[i]
                } else {
                    Self::bounding_sphere(scene, inst)
                };
                if seen(c, r) && inst.visible && !scene.meshes[inst.mesh].ranges.is_empty() {
                    out.push(i);
                }
            }
        }
        out
    }

    /// `OMSI_DEBUG_CULL=x,y,radius`: the instances there, with what the culling sees of them
    fn debug_cull_dump(&self, scene: &Scene, f: &FrameCtx, fr: &Frustum) {
        let Frustum {
            view,
            tan_x,
            tan_y,
            fog_far,
            ..
        } = *fr;
        if let Some(p) = f.env.debug_cull_at.and_then(|v| {
            let f: Vec<f64> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (f.len() == 3).then(|| (DVec3::new(f[0], f[1], 0.0), f[2]))
        }) {
            for (i, inst) in scene.instances.iter().enumerate() {
                if (inst.origin.truncate() - p.0.truncate()).length() > p.1 || !f.with_overlays {
                    continue;
                }
                let m = &scene.meshes[inst.mesh];
                let (c, _) = Self::bounding_sphere(scene, inst);
                let v = view.transform_point3(c);
                log::info!(
                    "cull {i}: mesh {} r {:.2} centre {:?} origin {:?} view {:?} visible {} lod {:?} tan ({tan_x:.2}, {tan_y:.2}) fog {fog_far:.0} surface {} decal {} casts {} phase {:?} source {:?}",
                    inst.mesh,
                    m.bounds_radius,
                    m.bounds_center,
                    inst.origin,
                    v,
                    inst.visible,
                    inst.lod,
                    inst.surface,
                    inst.decal,
                    inst.casts_shadow,
                    inst.render_phase,
                    m.source
                );
            }
        }
    }

    // OMSI_DEBUG_FLICKER: a near instance in view in two frames running that is drawn in
    // one and not in the other - the objects blinking in and out as the view moves
    fn debug_flicker(
        &self,
        scene: &Scene,
        f: &FrameCtx,
        fr: &Frustum,
        visible: &[(usize, f32, bool)],
    ) {
        let Frustum {
            view,
            tan_x,
            tan_y,
            sec_x,
            sec_y,
            ..
        } = *fr;
        let camera = f.camera;
        if f.with_overlays && f.env.debug_flicker {
            let drawn: std::collections::HashSet<usize> = visible.iter().map(|v| v.0).collect();
            let mut prev = self.history.flicker.borrow_mut();
            let mut now: HashMap<usize, bool> = HashMap::new();
            for (i, inst) in scene.instances.iter().enumerate() {
                let m = &scene.meshes[inst.mesh];
                if m.ranges.is_empty() || !inst.visible || inst.surface {
                    continue;
                }
                let (c, r) = Self::bounding_sphere(scene, inst);
                let v = view.transform_point3(c);
                let z = -v.z;
                if v.length() > 150.0
                    || z + r < camera.near
                    || v.x.abs() > z * tan_x + r * sec_x
                    || v.y.abs() > z * tan_y + r * sec_y
                {
                    continue;
                }
                let d = drawn.contains(&i);
                if let Some(&was) = prev.get(&i) {
                    if was != d {
                        let od = (inst.origin - camera.position).length();
                        log::info!(
                            "flicker: instance {i} mesh {} {} at {od:.1} m (view z {z:.1}, r {r:.2}, object r {:.2}, detail {}, lod {:.3}..{:.3})",
                            inst.mesh,
                            if d { "appears" } else { "vanishes" },
                            inst.object_radius,
                            inst.detail,
                            inst.lod.0,
                            inst.lod.1
                        );
                    }
                }
                now.insert(i, d);
            }
            *prev = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_union_broadphase_keeps_what_any_single_view_keeps() {
        let cam = |yaw: f32| Camera {
            position: DVec3::ZERO,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 450.0,
        };
        let (a, b) = (cam(0.0), cam(90.0));
        let both = frustum_views(DVec3::ZERO, &[a, b], 1.6);
        let only =
            |c: &Camera, aspect: f32| frustum_views(DVec3::ZERO, std::slice::from_ref(c), aspect);
        // (point, radius): front of A, front of B only, A's wide-aspect edge,
        // past far but within depth_far, past depth_far, behind both
        let pts = [
            (Vec3::new(0.0, 10.0, 0.0), 0.5),
            (Vec3::new(10.0, 0.0, 0.0), 0.5),
            (Vec3::new(8.5, 10.0, 0.0), 0.1),
            (Vec3::new(0.0, 5000.0, 0.0), 1.0),
            (Vec3::new(0.0, 26000.0, 0.0), 1.0),
            (Vec3::new(0.0, -10.0, 0.0), 0.5),
        ];
        for (p, r) in pts {
            assert_eq!(
                sphere_seen(&both, p, r),
                sphere_seen(&only(&a, 1.6), p, r) || sphere_seen(&only(&b, 1.6), p, r),
                "{p:?}"
            );
        }
        // the wide edge point is kept at the mirrors' aspect, dropped at 1.0
        assert!(sphere_seen(&only(&a, 1.6), pts[2].0, pts[2].1));
        assert!(!sphere_seen(&only(&a, 1.0), pts[2].0, pts[2].1));
        // past `far` (450) but within `depth_far`: kept; past depth_far: dropped
        assert!(sphere_seen(&both, pts[3].0, pts[3].1));
        assert!(!sphere_seen(&both, pts[4].0, pts[4].1));
    }

    /// A bus with a high `[detail_factor]` stays in its own mirrors at every size of their
    /// pictures (#5141): 0.03 for a picture of 512 pixels and up, 0.09 for one of 128.
    #[test]
    fn a_small_mirror_picture_keeps_the_bus_it_is_on() {
        // the bus from its mirror, and a rear section from the front one's
        let bus = crate::scene::object_screen_size(6.5, 6.0, 1.0);
        let rear = crate::scene::object_screen_size(5.0, 14.0, 1.0);
        for detail in [1.0, 10.0, 30.0, 50.0] {
            for picture in [0.03, 0.09] {
                assert!(bus >= smallest_drawn(0.013, picture, detail));
                assert!(rear >= smallest_drawn(0.013, picture, detail));
            }
        }
        // what is small in the mirror still goes, sooner with a higher factor
        assert!(smallest_drawn(0.013, 0.09, 1.0) == 0.09);
        assert!(smallest_drawn(0.013, 0.09, 2.0) == 0.18);
        assert!(smallest_drawn(0.013, 0.09, 0.5) == 0.045);
        // and the window's own picture goes by the setting alone, as in OMSI
        assert!(smallest_drawn(0.013, 0.0, 30.0) == 0.013 * 30.0);
    }

    #[test]
    fn mirrors_leave_out_only_small_far_objects() {
        // a mirror: a road piece past its reach goes, one within it stays
        assert!(mirror_leaves_out(false, false, 10.0, 700.0));
        assert!(!mirror_leaves_out(false, false, 10.0, 600.0));
        assert!(!mirror_leaves_out(false, false, 10.0, 50.0));
        // the boundary is the sphere's near side, not its centre
        assert!(!mirror_leaves_out(false, false, 100.0, 699.0));
        assert!(mirror_leaves_out(false, false, 100.0, 701.0));
        // terrain-sized instances stay at any distance
        assert!(!mirror_leaves_out(false, false, 100.5, 5000.0));
        // the camera inside the bounds keeps it
        assert!(!mirror_leaves_out(false, true, 10.0, 700.0));
        // the window and the headset's eyes (main views) keep every distant surface
        assert!(!mirror_leaves_out(true, false, 10.0, 5000.0));
        assert!(!mirror_leaves_out(true, false, 1.0, 1e6));
    }
}
