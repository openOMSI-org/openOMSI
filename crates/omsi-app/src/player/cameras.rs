//! The bus's cameras and its meshes put where its state says.

use super::*;
use omsi_vehicle::own_views::ViewId;

impl Player {
    /// `inside`: the camera is one of the vehicle's interior cameras. `[viewpoint]` bits:
    /// 1 = visible from outside, 2 = visible from inside, 4 = visible on AI vehicles; 0 = always.
    /// `rain_quality`: the rain's (see `rain::quality_of`), for the films on the panes.
    pub(crate) fn sync_transforms(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        inside: bool,
        rain_quality: u8,
    ) -> f64 {
        sync_vehicle_transforms(
            renderer,
            scene,
            &mut self.vehicle,
            &mut self.render,
            &mut self.trailer_renders,
            inside,
        );
        if self.render.window_wipers.is_none() {
            self.render.window_wipers = Some(crate::window_wipers::WindowWipers::new(
                renderer,
                scene,
                &self.vehicle,
                &self.render,
                rain_quality,
            ));
        }
        let wipers = self.render.window_wipers.as_mut().unwrap();
        let start = std::time::Instant::now();
        wipers.update(
            renderer,
            scene,
            &self.vehicle,
            &self.render.instances,
            rain_quality,
        );
        start.elapsed().as_secs_f64()
    }

    /// Pose and place the driver at the wheel; `show` false hides the figure (the `driver`
    /// setting off), `mirror_only` keeps it to the mirrors (the cab view).
    pub(crate) fn sync_driver(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        dt: f32,
        show: bool,
        mirror_only: bool,
    ) {
        self.sync_driver_hands(renderer, scene, dt, show, mirror_only, false, false);
    }

    /// As [`Player::sync_driver`], with the driver's hands shown in the cab view or not
    /// (Settings → "Driver's hands in the cab view").
    /// `like_omsi` sits him as OMSI 2 does, back on the seat with his hands off the wheel (Settings →
    /// "Driver sits as in OMSI 2").
    pub(crate) fn sync_driver_hands(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        dt: f32,
        show: bool,
        mirror_only: bool,
        hands: bool,
        like_omsi: bool,
    ) {
        let Some(d) = self.driver.as_mut() else {
            return;
        };
        d.show_hands_in_cab = hands;
        d.set_original_pose(like_omsi && !(mirror_only && hands));
        let cab = self.vehicle.driving_cab();
        if cab != d.cab {
            let seated = match cab {
                Some(k) => d.attach(&crate::driver::PartCar {
                    part: &self.vehicle.trailers[k],
                    main: &self.vehicle,
                }),
                None => d.attach(&self.vehicle),
            };
            if seated {
                d.cab = cab;
            }
        }
        match (d.cab, d.cab.and_then(|k| self.trailer_renders.get(k))) {
            (Some(k), Some(r)) => d.update(
                renderer,
                scene,
                &crate::driver::PartCar {
                    part: &self.vehicle.trailers[k],
                    main: &self.vehicle,
                },
                r,
                dt,
                show,
                mirror_only,
            ),
            _ => d.update(
                renderer,
                scene,
                &self.vehicle,
                &self.render,
                dt,
                show,
                mirror_only,
            ),
        }
    }

    /// The driver's chosen camera as it is fixed in the bus (before the bus's own motion), turned
    /// by the look and the steering: what a glide between two cameras mixes.
    pub(crate) fn driver_local(&self, look: (f32, f32)) -> Option<omsi_vehicle::Camera> {
        let c = match self.trailer_driver_camera() {
            Some((_, c)) => c,
            None => self.front_driver_camera()?,
        };
        Some(omsi_vehicle::Camera {
            yaw: c.yaw + look.0 + self.steer_look,
            pitch: (c.pitch + look.1).clamp(-89.0, 89.0),
            ..c
        })
    }

    /// `driver_local`'s camera in the world, with the bus's pitch and bank and the head on it
    /// (the same as `camera_look` makes of the driver's camera).
    pub(crate) fn driver_world(&self, turned: &omsi_vehicle::Camera) -> Camera {
        if let Some((t, _)) = self.trailer_driver_camera() {
            let (eye, yaw, pitch, roll) = t.camera_world_full(turned);
            return Camera {
                position: eye,
                yaw,
                pitch: pitch.clamp(-89.0, 89.0),
                roll,
                fov_deg: turned.fov,
                near: 0.1,
                far: 6000.0,
            };
        }
        let (eye, yaw, pitch, roll) = self.vehicle.camera_world_full(turned);
        // The driver's eye sits on the authored seat point matching OMSI 2 camera positioning (#4104, #4106).
        let eye = eye
            + self
                .vehicle
                .body_rotation()
                .transform_vector3(self.head_offset() + self.seat_now() + EYE_NUDGE)
                .as_dvec3();
        Camera {
            position: eye,
            yaw,
            pitch: pitch.clamp(-89.0, 89.0),
            roll,
            fov_deg: turned.fov,
            near: 0.1,
            far: 6000.0,
        }
    }

    /// Where a camera in the world (the walker's eyes) is in the bus's frame.
    pub(crate) fn local_of_world(&self, cam: &Camera) -> omsi_vehicle::Camera {
        self.local_of_part(0, cam)
    }

    /// The same in the frame of a part of the bus: 0 the front, then the coupled ones.
    pub(crate) fn local_of_part(&self, part: usize, cam: &Camera) -> omsi_vehicle::Camera {
        let coupled = part
            .checked_sub(1)
            .and_then(|k| self.vehicle.trailers.get(k));
        let (rotation, origin) = match coupled {
            Some(t) => (t.body_rotation(), t.position),
            None => (self.vehicle.body_rotation(), self.vehicle.position),
        };
        let inv = rotation.inverse();
        let pos = inv.transform_vector3((cam.position - origin).as_vec3());
        let f = inv.transform_vector3(cam.forward());
        omsi_vehicle::Camera {
            pos: pos.to_array(),
            yaw: f.x.atan2(f.y).to_degrees(),
            pitch: f.z.clamp(-1.0, 1.0).asin().to_degrees(),
            fov: cam.fov_deg,
            ..Default::default()
        }
    }

    pub(crate) fn camera(&self, view: &str, fallback: &Camera) -> Camera {
        self.camera_look(view, fallback, (0.0, 0.0), self.orbit_default())
    }

    /// How far the outside camera stands from this bus until the player zooms.
    pub(crate) fn orbit_default(&self) -> f32 {
        orbit_default(self.vehicle.orbit_reach() as f32)
    }

    /// The outside camera must not go through walls or under the road: it stands short of
    /// the first building, wall or canopy between it and the point it orbits, and above the
    /// ground (see `camera_arm`). `dt` 0 is a single picture: the arm is where it would
    /// settle, without easing. Without `objects` only the ground stops it.
    pub(crate) fn camera_clipped(
        &mut self,
        mut cam: Camera,
        world: &scene::World,
        dist: f32,
        dt: f32,
        objects: bool,
    ) -> Camera {
        let (at, heading, c) = self.vehicle.orbit_target();
        let centre = camera_arm::lift_pivot(world, orbit_pivot(at, heading, c));
        let want = dist.clamp(ORBIT_MIN, ORBIT_MAX);
        let back = -cam.forward().as_dvec3().normalize_or_zero();
        if back.length_squared() < 0.5 {
            return cam;
        }
        let raised = camera_arm::over_ground(world, centre, back, want as f64, objects);
        cam.pitch -= (raised.z.asin() - back.z.asin()).to_degrees() as f32;
        let back = raised;
        let right = cam.right().as_dvec3().normalize_or_zero();
        let up = back.cross(right).normalize_or_zero();
        let t0 = Instant::now();
        let free =
            camera_arm::free_length(world, centre, back, right, up, want as f64, objects) as f32;
        let len = if dt <= 0.0 {
            self.arm.reset();
            free
        } else {
            self.arm.update(want, free, centre, dt)
        };
        if camera_arm::debug_level() >= 2 {
            log::info!(
                "camera arm: yaw {:.1} want {want:.2} free {free:.2} arm {len:.2} ({:.3} ms)",
                cam.yaw,
                t0.elapsed().as_secs_f64() * 1000.0
            );
        }
        cam.position = centre + back * len as f64;
        cam
    }

    /// How many passenger cameras the bus has, its coupled parts' and the player's own included.
    pub(crate) fn pax_camera_count(&self) -> usize {
        self.bus_pax_cameras() + self.own_views.added_count()
    }

    /// The passenger cameras of the bus's own files.
    pub(crate) fn bus_pax_cameras(&self) -> usize {
        self.vehicle.ty.def.cameras_pax.len()
            + self
                .vehicle
                .trailers
                .iter()
                .map(|t| t.ty.def.cameras_pax.len())
                .sum::<usize>()
    }

    /// How many driver cameras the bus has, its coupled parts' included: Omsi.exe's
    /// interior-camera keys go on from the last of one part's into the next part's
    /// (0x706278 @0x7067d1, @0x706a3c).
    pub(crate) fn driver_camera_count(&self) -> usize {
        self.vehicle.ty.def.cameras_driver.len()
            + self
                .vehicle
                .trailers
                .iter()
                .map(|t| t.ty.def.cameras_driver.len())
                .sum::<usize>()
    }

    /// The seat as Settings moved it, for the driver camera chosen now: the standard one,
    /// looking ahead, alone (#1621, as AUXI's seat positioning does). The other driver
    /// cameras - the mirrors', the doors', the ticket desk's - keep the places the bus
    /// gives them: moved with the seat, a seat set right for the road left the eye too
    /// high for the left mirror.
    pub(crate) fn seat_now(&self) -> Vec3 {
        seat_of_view(self.cam_choice.0, self.seat)
    }

    /// `shown`, drawn on camera `old`, as a glide to the camera taken now starts from it: the
    /// seat `driver_world` adds differs between the two, and the eye jumped by it (#5178).
    pub(crate) fn carry_seat(&self, shown: &mut omsi_vehicle::Camera, old: usize) {
        let pos = Vec3::from_array(shown.pos) + seat_carried(old, self.cam_choice.0, self.seat);
        shown.pos = pos.to_array();
    }

    /// The chosen driver camera's place among all of the bus's (the front's from its first,
    /// then each coupled part's): the choice counts from the front's `[set_camera_std]`, and
    /// the keys only go on into the next part past the front's last camera and back from
    /// its first, as Omsi.exe's `view_interiorcam_plus/minus` do (0x706278 @0x706802 steps
    /// the vehicle's own index and crosses to the coupled one only below 0 or past its
    /// last). Counted from the standard camera over the whole bus, the key to the left of
    /// the Urbino IV's standard camera took the rear section's camera first (#2503).
    pub(crate) fn driver_camera_slot(&self) -> usize {
        driver_camera_slot(
            self.vehicle.ty.def.camera_std,
            self.vehicle.ty.def.cameras_driver.len(),
            self.cam_choice.0,
            self.driver_camera_count(),
        )
    }

    /// The choice the cab panel's left or right arrow takes, and None when the bus has only
    /// the standard view (#571).
    pub(crate) fn next_cab_camera(&self, right: bool) -> Option<usize> {
        cab_camera_choice(
            self.vehicle.ty.def.camera_std,
            self.vehicle.ty.def.cameras_driver.len(),
            self.cam_choice.0,
            self.driver_camera_count(),
            right,
        )
    }

    /// The driver camera chosen past the front's own: the coupled part it is on and the
    /// camera (None while one of the front's is chosen).
    pub(crate) fn trailer_driver_camera(
        &self,
    ) -> Option<(&omsi_sim::vehicle::TrailerPart, omsi_vehicle::Camera)> {
        let (part, k) = self.trailer_driver_seat()?;
        let t = &self.vehicle.trailers[part];
        let id = ViewId::Driver(self.driver_camera_slot());
        Some((t, self.own_views.view(id, &t.ty.def.cameras_driver[k])))
    }

    /// The front's driver camera chosen, or its first, as the player has it.
    pub(crate) fn front_driver_camera(&self) -> Option<omsi_vehicle::Camera> {
        let (cams, slot) = (
            &self.vehicle.ty.def.cameras_driver,
            self.driver_camera_slot(),
        );
        let c = cams.get(slot).or(cams.first())?;
        Some(self.own_views.view(ViewId::Driver(slot), c))
    }

    /// The passenger camera chosen, as the player has it, and the part of the bus it is fixed
    /// to: 0 the front, then the coupled ones, each with the cameras of its own `.bus`.
    pub(crate) fn pax_camera(&self) -> Option<(usize, omsi_vehicle::Camera)> {
        match self.own_view_id("pax")? {
            ViewId::Added(i) => self.own_views.added(i),
            id => {
                let parts = std::iter::once(&self.vehicle.ty)
                    .chain(self.vehicle.trailers.iter().map(|t| &t.ty));
                let (part, c) = parts
                    .enumerate()
                    .flat_map(|(part, ty)| ty.def.cameras_pax.iter().map(move |c| (part, c)))
                    .nth(self.cam_choice.1 % self.pax_camera_count())?;
                Some((part, self.own_views.view(id, c)))
            }
        }
    }

    /// Which of the bus's views `view` shows; None for the driver's standard one, which the
    /// seat and the view editor's own turn belong to, and for the views outside.
    pub(crate) fn own_view_id(&self, view: &str) -> Option<ViewId> {
        let count = self.pax_camera_count();
        match view {
            "driver" if self.cam_choice.0 != 0 => Some(ViewId::Driver(self.driver_camera_slot())),
            "pax" if count > 0 => {
                let k = self.cam_choice.1 % count;
                Some(match k.checked_sub(self.bus_pax_cameras()) {
                    Some(i) => ViewId::Added(i),
                    None => ViewId::Passenger(k),
                })
            }
            _ => None,
        }
    }

    /// The coupled part (its index) whose driver camera is chosen, and the camera's index
    /// among that part's (None while one of the front's is chosen).
    pub(crate) fn trailer_driver_seat(&self) -> Option<(usize, usize)> {
        self.vehicle.driver_camera_part(self.driver_camera_slot())
    }

    /// `look`: yaw/pitch the player has turned the head (or the orbit) by; `dist`: how far
    /// the outside camera sits from the vehicle.
    pub(crate) fn camera_look(
        &self,
        view: &str,
        fallback: &Camera,
        look: (f32, f32),
        dist: f32,
    ) -> Camera {
        self.tracked_camera_look(view, fallback, look, dist, Vec3::ZERO)
    }

    pub(crate) fn tracked_camera_look(
        &self,
        view: &str,
        fallback: &Camera,
        look: (f32, f32),
        dist: f32,
        passenger_offset: Vec3,
    ) -> Camera {
        let def = &self.vehicle.ty.def;
        // `mirror<n>`: what the n-th mirror's camera sees, as it is drawn into the mirror's
        // picture (a check of the mirrors against OMSI's own `reflexion<n>.bmp`)
        if let Some(c) = view
            .strip_prefix("mirror")
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| def.cameras_reflexion.get(n))
        {
            let k = def
                .cameras_reflexion
                .iter()
                .position(|x| std::ptr::eq(x, c))
                .unwrap_or(0);
            let aimed = crate::camera_util::mirror_view(
                &self.vehicle,
                &crate::camera_util::adjusted(
                    c,
                    self.mirror_shifts.get(k).copied().unwrap_or([0.0; 3]),
                    self.mirror_fovs.get(k).copied().unwrap_or(0.0),
                ),
                crate::camera_util::driver_eye(self),
                self.mirror_offsets.get(k).copied().unwrap_or([0.0; 2]),
            );
            let (eye, yaw, pitch, roll) = self.vehicle.camera_world_full(&aimed);
            return Camera {
                position: eye,
                yaw,
                pitch,
                roll,
                fov_deg: if c.fov > 1.0 { c.fov } else { 50.0 },
                near: 0.1,
                far: 450.0,
            };
        }
        let cam = match view {
            "driver" => {
                // (a coupled part's driver camera, on that part's body)
                if let Some((t, c)) = self.trailer_driver_camera() {
                    let turned = omsi_vehicle::Camera {
                        yaw: c.yaw + look.0 + self.steer_look,
                        pitch: (c.pitch + look.1).clamp(-89.0, 89.0),
                        ..c
                    };
                    let (eye, yaw, pitch, roll) = t.camera_world_full(&turned);
                    return Camera {
                        position: eye,
                        yaw,
                        pitch: pitch.clamp(-89.0, 89.0),
                        roll,
                        fov_deg: c.fov,
                        near: 0.1,
                        far: 6000.0,
                    };
                }
                self.front_driver_camera()
            }
            "pax" => {
                // (an articulated bus's rear section brings its own in its `.bus`)
                let mut seat = self.pax_camera();
                if let Some((_, c)) = &mut seat
                    && passenger_offset != Vec3::ZERO
                {
                    // Lean relative to the seat, before looking around. Pitch aims the
                    // view, not the seat. The owning body supplies its pitch and bank.
                    let offset =
                        glam::Quat::from_rotation_z(-c.yaw.to_radians()) * passenger_offset;
                    c.pos = (Vec3::from_array(c.pos) + offset).to_array();
                }
                match seat {
                    Some((part @ 1.., c)) if part <= self.vehicle.trailers.len() => {
                        // (on the part's body like the front's: `dist`, pitch and roll)
                        let fov_deg = c.fov;
                        let turned = omsi_vehicle::Camera {
                            yaw: c.yaw + look.0,
                            pitch: (c.pitch + look.1).clamp(-89.0, 89.0),
                            ..c
                        };
                        let part = &self.vehicle.trailers[part - 1];
                        let (eye, yaw, pitch, roll) = part.camera_world_full(&turned);
                        return Camera {
                            position: eye,
                            yaw,
                            pitch: pitch.clamp(-89.0, 89.0),
                            roll,
                            fov_deg,
                            near: 0.1,
                            far: 6000.0,
                        };
                    }
                    c => c.map(|(_, c)| c),
                }
            }
            _ => None,
        };
        match cam {
            Some(c) => {
                // inside: the head turns, the seat does not move. The camera hangs on the
                // body as Omsi.exe hangs its driver's and passengers' cameras (0x7cf82c ->
                // 0x7edfd0, the vehicle's own matrix): it pitches and rolls with the bus, the
                // look turned in the bus's frame. Kept level, the view stood still while the
                // cab rocked about it - the "boat" (the body's own motion matches Omsi's).
                let turned = omsi_vehicle::Camera {
                    yaw: c.yaw
                        + look.0
                        + if view == "driver" {
                            self.steer_look
                        } else {
                            0.0
                        },
                    pitch: (c.pitch + look.1).clamp(-89.0, 89.0),
                    ..c
                };
                let (eye, yaw, pitch, roll) = self.vehicle.camera_world_full(&turned);
                let eye = if view == "driver" {
                    eye + self
                        .vehicle
                        .body_rotation()
                        .transform_vector3(self.head_offset() + self.seat_now() + EYE_NUDGE)
                        .as_dvec3()
                } else {
                    eye
                };
                // near 0.1 as in Omsi.exe (every view, 0x6f6aa7); with the reversed float
                // depth buffer it costs no precision out at 6 km
                Camera {
                    position: eye,
                    yaw,
                    pitch: pitch.clamp(-89.0, 89.0),
                    roll,
                    fov_deg: c.fov,
                    near: 0.1,
                    far: 6000.0,
                }
            }
            None => {
                // outside view: an orbit around the vehicle
                let (at, heading, c) = self.vehicle.orbit_target();
                let center = orbit_pivot(at, heading, c);
                let mut cam = Camera {
                    position: center,
                    yaw: heading as f32 + look.0,
                    pitch: (-15.0 + look.1).clamp(-85.0, 85.0),
                    roll: 0.0,
                    fov_deg: fallback.fov_deg,
                    near: 0.1,
                    far: 6000.0,
                };
                cam.position =
                    center - (cam.forward() * dist.clamp(ORBIT_MIN, ORBIT_MAX)).as_dvec3();
                cam
            }
        }
    }
}

/// Outside-camera pivot: the `.bus` centre rotated by heading alone. Body pitch
/// and bank (suspension bounce, cornering roll) would swing the camera if they
/// reached the pivot; the view only ever yaws with the bus.
pub(crate) fn orbit_pivot(position: DVec3, heading_deg: f64, center: [f32; 3]) -> DVec3 {
    position
        + glam::Mat4::from_rotation_z((-(heading_deg as f32)).to_radians())
            .transform_point3(Vec3::new(center[0], center[1], center[2]))
            .as_dvec3()
}

/// Driver eye forward offset, matching OMSI 2 camera positioning (#4104, #4106): a small
/// forward nudge keeps the turning head from clipping inside the seat mesh while placing
/// the eye on the authored seat point.
pub(crate) const EYE_NUDGE: Vec3 = Vec3::new(0.0, 0.05, 0.0);

/// Put a vehicle's meshes where its state says (animations, visibility, lights, the
/// matrix textures) - the player's bus, and the launcher's showroom bus.
pub(crate) fn sync_vehicle_transforms(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut scene::VehicleRender,
    trailer_renders: &mut [scene::VehicleRender],
    inside: bool,
) {
    scene::sync_vehicle_materials(renderer, scene, vehicle, render);
    scene::sync_skinned(renderer, scene, vehicle, render, trailer_renders);
    let mut alpha = Vec::new();
    let mut show = |scene: &mut Scene, inst: usize, p: &omsi_sim::vehicle::MeshProps, vp: i32| {
        let vp_ok = vp == 0 || (inside && vp & 2 != 0) || (!inside && vp & 1 != 0);
        // the outside of the bus seen from the cab: not in the picture, but in the mirrors,
        // which look at the bus from outside (its flanks were missing from them)
        let mirror = inside && vp & 1 != 0 && vp & 2 == 0;
        alpha.clear();
        alpha.extend_from_slice(&p.slot_alpha);
        for (a, mat) in alpha.iter_mut().zip(&scene.instances[inst].materials) {
            let mat = scene.materials.get(*mat);
            if mat.is_some_and(|m| m.alpha == omsi_render::AlphaMode::Opaque) {
                *a = 1.0;
            }
        }
        // (a shadow blob is left out by the renderer while it draws the sun's shadows)
        renderer.set_params(
            scene,
            inst,
            &alpha,
            p.visible && (vp_ok || mirror),
            &p.slot_uv,
        );
        renderer.set_mirror_only(scene, inst, mirror);
        renderer.set_slot_light(scene, inst, &p.slot_light);
        renderer.set_slot_night(scene, inst, &p.slot_night);
        renderer.set_interior(scene, inst, p.interior);
    };
    for (i, inst) in render.instances.iter().enumerate() {
        let at = vehicle.position;
        renderer.set_transform(scene, *inst, at, vehicle.mesh_local_transform(i));
        let vp = vehicle.ty.model.meshes[vehicle.ty.meshes[i].def_index].viewpoint;
        show(scene, *inst, &vehicle.mesh_props[i], vp);
    }
    for (t, r) in vehicle.trailers.iter().zip(trailer_renders.iter()) {
        for (i, inst) in r.instances.iter().enumerate() {
            renderer.set_transform(scene, *inst, t.position, t.mesh_local_transform(i));
            let vp = t.ty.model.meshes[t.ty.meshes[i].def_index].viewpoint;
            show(scene, *inst, &t.mesh_props[i], vp);
        }
    }
    let mut budget = usize::MAX;
    scene::sync_vehicle_textures(renderer, scene, vehicle, render, &mut budget);
    let mut trailers = std::mem::take(&mut vehicle.trailers);
    for (t, r) in trailers.iter_mut().zip(trailer_renders.iter_mut()) {
        scene::sync_vehicle_part(renderer, scene, &vehicle, t, r, &mut budget);
    }
    vehicle.trailers = trailers;
}

/// The place among all `total` driver cameras of the bus (the front's `front` first) of the
/// choice `choice` counted from the front's standard camera `std` (see
/// [`Player::driver_camera_slot`]).
/// The seat's offset for driver camera `choice` (counted from the standard camera).
fn seat_of_view(choice: usize, seat: Vec3) -> Vec3 {
    if choice == 0 { seat } else { Vec3::ZERO }
}

fn seat_carried(old: usize, new: usize, seat: Vec3) -> Vec3 {
    seat_of_view(old, seat) - seat_of_view(new, seat)
}

fn driver_camera_slot(std: usize, front: usize, choice: usize, total: usize) -> usize {
    (std % front.max(1) + choice) % total.max(1)
}

/// The choice the cab panel's left and right arrows take (#571): camera 2 to the left (or the
/// next one when that is the standard view), the front part's last camera to the right, and
/// back to the standard view when the same arrow is pressed again. Both stay among the front
/// part's own cameras, never a coupled part's: a front with only the standard view has nowhere
/// to go.
fn cab_camera_choice(
    std: usize,
    front: usize,
    current: usize,
    count: usize,
    right: bool,
) -> Option<usize> {
    let front = front.min(count);
    let std_slot = std % front.max(1);
    let mut sides = (0..front).filter(|&slot| slot != std_slot);
    let slot = if right {
        sides.next_back()
    } else {
        // camera 2 or the one after it, else the first (the standard view is camera 2)
        let after = sides.clone().find(|&slot| slot >= 1);
        after.or_else(|| sides.next())
    }?;
    let target = (slot + count - std_slot) % count;
    Some(if current == target { 0 } else { target })
}

#[cfg(test)]
mod tests {
    use super::{cab_camera_choice, driver_camera_slot};

    /// An articulated bus with eleven cameras in front, the standard one the second, and one
    /// in the rear section (as the Urbino IV's). The key to the left of the standard camera takes the front's
    /// first; only the one after that goes back round into the rear section's (#2503).
    #[test]
    fn the_rear_sections_camera_comes_after_the_fronts_first() {
        let slot = |choice| driver_camera_slot(1, 11, choice, 12);
        assert_eq!(slot(0), 1);
        assert_eq!(slot(11), 0, "one to the left");
        assert_eq!(slot(10), 11, "two to the left: the rear section's");
        assert_eq!(slot(1), 2, "one to the right");
        // a bus on its own as before: counted round its own cameras
        assert_eq!(driver_camera_slot(3, 5, 4, 5), 2);
        assert_eq!(driver_camera_slot(0, 0, 0, 0), 0);
    }

    /// The cab panel's arrows jump to the side cameras and back, without walking through
    /// every camera in between (#571).
    #[test]
    fn the_cab_panel_arrows_toggle_the_front_and_the_side_cameras() {
        let choice = |current, count, right| cab_camera_choice(0, count, current, count, right);
        assert_eq!(choice(0, 10, false), Some(1), "left: camera 2");
        assert_eq!(choice(1, 10, false), Some(0), "left again: front");
        assert_eq!(choice(0, 10, true), Some(9), "right: camera 10");
        assert_eq!(choice(9, 10, true), Some(0), "right again: front");
        assert_eq!(choice(4, 10, false), Some(1), "from another camera");
        assert_eq!(choice(0, 1, true), None, "a single camera has no side view");
    }

    #[test]
    fn cab_camera_choice_accounts_for_nonzero_camera_std() {
        // Bus with camera_std = 1 and five front cameras: the standard view is slot 1,
        // the front's last is slot 4 (choice 3), and the next camera to the left is slot 2.
        let right_choice = cab_camera_choice(1, 5, 0, 5, true).unwrap();
        assert_eq!(driver_camera_slot(1, 5, right_choice, 5), 4);
        assert_eq!(cab_camera_choice(1, 5, right_choice, 5, true), Some(0));

        let left_choice = cab_camera_choice(1, 5, 2, 5, false).unwrap();
        assert_eq!(
            driver_camera_slot(1, 5, left_choice, 5),
            2,
            "past the standard camera, not the standard camera itself"
        );
        assert_eq!(cab_camera_choice(1, 5, left_choice, 5, false), Some(0));

        // An articulated bus: the rear section's camera is not the right arrow's target.
        let articulated_right = cab_camera_choice(1, 11, 0, 12, true).unwrap();
        assert_eq!(driver_camera_slot(1, 11, articulated_right, 12), 10);
        assert_eq!(
            cab_camera_choice(1, 11, 0, 12, false),
            Some(1),
            "left steps past the standard camera"
        );
    }

    /// Two front cameras, the standard one the second, and one on the trailer: both arrows
    /// take the front's first camera, neither the trailer's nor the standard view.
    #[test]
    fn cab_panel_arrows_stay_on_the_front_with_two_front_cameras() {
        for right in [false, true] {
            let choice = cab_camera_choice(1, 2, 0, 3, right).unwrap();
            assert_eq!(driver_camera_slot(1, 2, choice, 3), 0, "right: {right}");
            assert_eq!(cab_camera_choice(1, 2, choice, 3, right), Some(0));
        }
        // only the standard view in front: the trailer's camera is not a side view
        assert_eq!(cab_camera_choice(0, 1, 0, 2, false), None);
        assert_eq!(cab_camera_choice(0, 1, 0, 2, true), None);
        assert_eq!(cab_camera_choice(0, 0, 0, 0, true), None);
    }

    /// (#1621) The seat moves the view ahead alone: the mirrors' and the other driver
    /// cameras stay where the bus has them.
    #[test]
    fn the_seat_moves_the_view_ahead_alone() {
        let seat = glam::Vec3::new(0.05, -0.1, 0.08);
        assert_eq!(super::seat_of_view(0, seat), seat);
        assert_eq!(super::seat_of_view(1, seat), glam::Vec3::ZERO);
        assert_eq!(super::seat_of_view(10, seat), glam::Vec3::ZERO);
    }

    #[test]
    fn a_glide_starts_where_the_eye_was() {
        let seat = glam::Vec3::new(0.05, -0.3, 0.08);
        for (old, new) in [(0, 1), (1, 0), (1, 2), (0, 0)] {
            let start = super::seat_carried(old, new, seat) + super::seat_of_view(new, seat);
            assert_eq!(start, super::seat_of_view(old, seat), "{old} to {new}");
        }
    }
}

#[cfg(test)]
mod passenger_tracking_tests;
