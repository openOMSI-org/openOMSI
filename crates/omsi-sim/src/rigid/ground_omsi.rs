//! OMSI 2's model: the ground a wheel stands on as Omsi.exe reads it.
//!
//! Omsi.exe asks the ground at one point a wheel, on the model's origin plane under it: the
//! highest face up to 3 m over that point (0x7e496a, the query at 0x7aec3c), its height and its
//! normal. The spring stands on the height. The normal splits the spring's force: the part
//! along the body's up axis lifts the body, the rest pushes it along and across, by the force
//! times the face's slope against the body - Omsi.exe stores the two parts per wheel where
//! the face's up component is above 0 (0x7e4c9e - 0x7e4d5b) and adds them to the body's forces
//! along and across at its next step, at the centre of gravity, with no moment (0x7e2b5e -
//! 0x7e2b9b; here in the same substep: Omsi.exe steps once a frame, and its frame's delay
//! would serve nothing at four substeps a frame). A flat face, however high over the road
//! beside it, pushes nothing; a sloped one (a kerb's chamfer, a ramp, the side of a speed
//! cushion) pushes the body down its slope. There is no envelope,
//! no step the tyre climbs and no limit to how high the ground may lie. Omsi.exe stops a wheel
//! at a spline's or an object's face only with a second, sideways ray (0x7e26f8,
//! `side_rays` below); a face met across the wheel's path is driven onto. The body's
//! collision with objects stays as it is.

use super::*;

/// The normal of the face at (x, y), whose height there is `z`, where the ground does not
/// give its faces' own (`Ground::face_normal`; a test's ground): from the ground a few
/// millimetres either side, along x and along y, each time on the side that lies nearer the
/// face's own height - the same face, not the one beyond an edge it lies at (a step's corner
/// read from both sides would be a slope as steep as the step over two centimetres).
pub(super) fn face_normal(
    probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
    world_x: f64,
    world_y: f64,
    face_height: f64,
    probe_ceiling: f64,
) -> Vec3 {
    const SAMPLE_OFFSET: f64 = 0.02;
    let sample_height = |offset_x: f64, offset_y: f64| {
        probe(world_x + offset_x, world_y + offset_y, probe_ceiling).below
    };
    let grade = |positive_height: Option<f64>, negative_height: Option<f64>| match (
        positive_height,
        negative_height,
    ) {
        (Some(positive_height), Some(negative_height))
            if (positive_height - face_height).abs() <= (negative_height - face_height).abs() =>
        {
            (positive_height - face_height) / SAMPLE_OFFSET
        }
        (_, Some(negative_height)) => (face_height - negative_height) / SAMPLE_OFFSET,
        (Some(positive_height), None) => (positive_height - face_height) / SAMPLE_OFFSET,
        (None, None) => 0.0,
    };
    let grade_x = grade(
        sample_height(SAMPLE_OFFSET, 0.0),
        sample_height(-SAMPLE_OFFSET, 0.0),
    );
    let grade_y = grade(
        sample_height(0.0, SAMPLE_OFFSET),
        sample_height(0.0, -SAMPLE_OFFSET),
    );
    Vec3::new(-grade_x as f32, -grade_y as f32, 1.0).normalize()
}

/// Omsi.exe's strut for one wheel (see `RigidBody::step_slice`): returns the tyre's force,
/// its static part and the strut's force.
#[allow(clippy::too_many_arguments)]
pub(super) fn omsi_strut(
    wheel: &mut RigidWheel,
    tyre_radius: f32,
    rest_hub_world: DVec3,
    body_position: DVec3,
    center_of_gravity: Vec3,
    body_center_of_gravity: Vec3,
    body_rotation: Quat,
    body_up: Vec3,
    body_velocity: Vec3,
    angular_velocity_world: Vec3,
    substep_dt: f32,
    probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
    omsi_ground: Option<Option<&dyn Ground>>,
) -> (f32, f32, f32, Vec3) {
    // Omsi.exe's suspension (0x7e47aa..0x7e4de8): the body hangs straight on
    // the ground point under each wheel. The spring pushes by how far the
    // ground lies over the wheel's unloaded place, times `Axle_Springfactor`
    // and `achse_feder`; below it the wheel is in the air, pushes nothing and
    // the tyres stop holding (0x7e4b13). Pressed, the damper takes
    // `achse_daempfer` times the body's upward speed where the strut acts
    // (the roll rate at `achse_maxwidth` / 2, 0x7e4899), and the whole never
    // passes `achse_maxforce` (0x7e4b71) - there is no wheel of its own mass,
    // no tyre and no bump stop between the road and the body. (Those, with a
    // tyre envelope smoothing the road, had the bus float over what it drove
    // on: "like a boat on the sea".)
    let spring_stiffness = wheel.spring * wheel.spring_factor.max(0.0);
    // (the realistic model: no higher than `CLIMB` radii over the hub, where the tyre's
    // envelope meets what is higher as a face; nothing under it, Omsi.exe's ground query
    // looks from 3 m over the model origin's plane, 0x7a0985 - a wheel that sank through a
    // face at a joint of two surfaces, or into a bridge deck, found nothing within reach,
    // the spring let go and the bus fell through the world. OMSI 2's model takes Omsi.exe's
    // 3 m at once, see the module's notes.)
    // The spring's point is where Omsi.exe puts it (0x7e47aa): on the model's
    // origin plane (z = 0) under the wheel, and its height over the ground is
    // measured straight up. Measured from the hub less the `.bus` file's tyre
    // radius instead, a mod whose tyre mesh is larger than that radius stood
    // with its wheels drawn sunk a few centimetres into the road.
    let wheel_origin_world = body_position
        + body_rotation
            .mul_vec3(Vec3::new(wheel.attach.x, wheel.attach.y, 0.0) - center_of_gravity)
            .as_dvec3();
    let fallback_probe_ceiling = wheel_origin_world.z + 3.0;
    let probe_ceiling = if omsi_ground.is_some() {
        fallback_probe_ceiling
    } else {
        rest_hub_world.z + (CLIMB * tyre_radius) as f64
    };
    let ground_height = probe(wheel_origin_world.x, wheel_origin_world.y, probe_ceiling)
        .below
        .or_else(|| {
            probe(
                wheel_origin_world.x,
                wheel_origin_world.y,
                fallback_probe_ceiling,
            )
            .below
        });
    // (and the face's normal, which splits the spring's force: see `face_normal`)
    let ground_normal = match (ground_height, omsi_ground) {
        (Some(surface_height), Some(ground)) => ground
            .and_then(|ground| {
                ground.face_normal(wheel_origin_world.x, wheel_origin_world.y, surface_height)
            })
            .unwrap_or_else(|| {
                face_normal(
                    probe,
                    wheel_origin_world.x,
                    wheel_origin_world.y,
                    surface_height,
                    probe_ceiling,
                )
            }),
        _ => Vec3::Z,
    };
    // (the road's own unevenness lifts the ground under the tyre; the ground itself stays
    // what it is for everything that asks where it lies)
    let ground_compression = ground_height
        .map(|surface_height| (surface_height - wheel_origin_world.z) as f32 + wheel.rough);
    if let Some(surface_height) = ground_height {
        wheel.ground_z = surface_height;
        wheel.ground_seen = true;
    }
    let strut_offset_world = body_rotation
        .mul_vec3(wheel.attach - body_center_of_gravity + Vec3::new(wheel.lever, 0.0, 0.0));
    let strut_upward_speed =
        (body_velocity + angular_velocity_world.cross(strut_offset_world)).dot(body_up);
    let mut strut_force = 0.0f32;
    if let Some(ground_compression) = ground_compression {
        // (a coil strut is this and nothing else: `Strut::spring` is
        // `spring_stiffness * ground_compression` for it)
        if wheel.strut.kind == omsi_vehicle::vehicle::SuspensionKind::Air && spring_stiffness > 1.0
        {
            wheel.strut.level(
                spring_stiffness,
                ground_compression,
                wheel.rest_load / spring_stiffness,
                substep_dt,
                wheel.rest_load.max(1.0),
            );
        }
        let spring = wheel.strut.spring(spring_stiffness, ground_compression);
        if spring >= 0.0 {
            strut_force = (spring - wheel.strut.damping(wheel.damper, strut_upward_speed))
                .min(wheel.max_force);
        }
    }
    let travel = ground_compression.unwrap_or(-DROOP);
    let max_compression = if spring_stiffness > 1.0 {
        wheel.max_force / spring_stiffness
    } else {
        BUMP
    };
    wheel.compression_rate = if wheel.touch.is_some() {
        (travel.clamp(-DROOP, max_compression) - wheel.compression) / substep_dt
    } else {
        0.0
    };
    wheel.compression = travel.clamp(-DROOP, max_compression);
    wheel.touch = ground_compression;
    let on_ground = ground_compression
        .is_some_and(|ground_compression| spring_stiffness * ground_compression >= 0.0);
    wheel.on_ground = on_ground;
    wheel.load = strut_force.max(0.0);
    (
        if on_ground { strut_force.max(0.0) } else { 0.0 },
        if on_ground { strut_force.max(0.0) } else { 0.0 },
        strut_force,
        ground_normal,
    )
}

/// Omsi.exe's split of a wheel's spring force `static_tyre_force` by the normal of the face it
/// stands on (0x7e4c9e - 0x7e4d5b): the part not along the body's `body_up` axis, added at the
/// centre of gravity with no moment (0x7e2b5e - 0x7e2b9b); none where the face does not face up.
pub(super) fn omsi_split(face_normal: Vec3, body_up: Vec3, static_tyre_force: f32) -> Vec3 {
    let normal_along_up = face_normal.dot(body_up);
    if normal_along_up > 0.0 {
        (face_normal - body_up * normal_along_up) * (static_tyre_force / normal_along_up)
    } else {
        Vec3::ZERO
    }
}

impl RigidBody {
    /// Omsi.exe's side ray of each wheel (0x7e25a4 - 0x7e29ff): from the tyre's inner face
    /// outwards over its width, 5 cm over the model's origin plane and as far over it as the
    /// spring is pressed, at the axle (0x7e2600 - 0x7e26f8). Where it meets a steep face of a
    /// spline or a surface object that the body's speed there (taken at `achse_maxwidth` / 2 on
    /// the right, for either wheel, 0x7e2705 - 0x7e27bc) closes on, and whose normal lies
    /// within 0.26 × e^(−speed / 5) rad of the wheel's sideways direction (towards the turning
    /// centre's side: `kappa` and `rot_pnt_long`; 14.9° standing, 5.5° at 18 km/h, 0x7e27bf -
    /// 0x7e2906), the body bounces off it: an impulse that turns that speed along the normal
    /// round (twice it, 0x7e29c2 - 0x7e29e0, the impulse at 0x7b02d4). Ray 0x7aeb68 turns the
    /// face's normal towards the wheel (0x7aec0a - 0x7aec27), so driving straight only a face
    /// to the right of a wheel passes the test - a stop's kerb.
    pub(super) fn side_rays(
        &mut self,
        query_side_face: &dyn Fn(DVec3, DVec3) -> Option<(f64, Vec3)>,
    ) {
        let body_rotation = self.orientation;
        let inverse_rotation = body_rotation.inverse();
        for wheel_index in 0..self.wheels.len() {
            let wheel = &self.wheels[wheel_index];
            let side_sign = wheel.attach.x.signum();
            let tyre_width = 2.0 * wheel.lever.abs();
            if wheel.attach.x == 0.0 || tyre_width <= 0.0 {
                continue;
            }
            // (the tyre's inner face: `attach` lies between `achse_minwidth` / 2 and
            // `achse_maxwidth` / 2, `lever` out to the latter)
            let inner_face_x = wheel.attach.x - wheel.lever;
            let ray_origin_body = Vec3::new(
                inner_face_x,
                wheel.attach.y,
                0.05 + wheel.compression.max(0.0),
            );
            let ray_start = self.position
                + body_rotation
                    .mul_vec3(ray_origin_body - self.cog)
                    .as_dvec3();
            let ray_end = ray_start
                + body_rotation
                    .mul_vec3(Vec3::X * side_sign * tyre_width)
                    .as_dvec3();
            let Some((hit_fraction, face_normal)) = query_side_face(ray_start, ray_end) else {
                continue;
            };
            // (met before the tyre's middle, the ray began inside the kerb: its normal points in)
            let out_of_kerb = if hit_fraction < 0.5 {
                -face_normal
            } else {
                face_normal
            };
            self.touch_kerb(wheel_index, out_of_kerb);
            let wheel = &self.wheels[wheel_index];
            let impulse_point_x = wheel.attach.x.abs() + wheel.lever.abs();
            let impulse_offset_world =
                body_rotation.mul_vec3(Vec3::new(impulse_point_x, wheel.attach.y, 0.0) - self.cog);
            let contact_velocity = self.velocity
                + body_rotation
                    .mul_vec3(self.omega)
                    .cross(impulse_offset_world);
            let closing_speed = -contact_velocity.dot(face_normal);
            let wheel_side_direction = if self.kappa == 0.0 {
                -Vec3::X
            } else {
                Vec3::new(-1.0 / self.kappa, wheel.attach.y - self.rot_pnt_long, 0.0).normalize()
            };
            let contact_angle = inverse_rotation
                .mul_vec3(face_normal)
                .dot(wheel_side_direction)
                .clamp(-1.0, 1.0)
                .acos();
            // (not while the body stands, held as a whole: Omsi.exe's state 2, 0x7e29b9)
            if closing_speed > 0.0
                && contact_angle < 0.26 * (-contact_velocity.length() / 5.0).exp()
                && !self.stood
            {
                let impulse_magnitude =
                    2.0 * closing_speed / self.inv_mass_at(impulse_offset_world, face_normal);
                self.apply_impulse(impulse_offset_world, face_normal * impulse_magnitude);
                // (and the tyres slide until they hold again, 0x7e29e7: the bounce's
                // sideways kick is not taken straight back by the holding state)
                self.holding = false;
            }
        }
    }

    /// Note that a steered wheel presses on a face (`kerb_touches`), on either side and at any
    /// angle: a kerb the bus does not bounce off still pushes the steering back.
    fn touch_kerb(&mut self, wheel_index: usize, face_normal: Vec3) {
        let wheel = &self.wheels[wheel_index];
        if !wheel.steered {
            return;
        }
        let offset = self.orientation.mul_vec3(wheel.attach - self.cog);
        let velocity = self.velocity + self.orientation.mul_vec3(self.omega).cross(offset);
        let speed = -velocity.dot(face_normal);
        if speed <= 0.0 {
            return;
        }
        let touch = Impact {
            point: wheel.attach,
            speed,
            energy: 0.0,
            obstacle: wheel_index,
            broke: false,
            push: -face_normal,
        };
        match self
            .kerb_touches
            .iter_mut()
            .find(|t| t.obstacle == wheel_index)
        {
            Some(t) if t.speed >= speed => {}
            Some(t) => *t = touch,
            None => self.kerb_touches.push(touch),
        }
    }
}
