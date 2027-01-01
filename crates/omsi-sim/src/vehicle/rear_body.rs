//! The player's articulated bus with its rear section a body of its own (see `rigid::joint`):
//! starting it, stepping it with the front, its collisions, and its pose and wheels for the
//! scripts.

use super::part_hits::{Crash, Struck};
use super::trailer::TrailerPart;
use super::*;

impl VehicleInstance {
    /// The rear section, when it runs as a body of its own, and the train's number of its
    /// first axle (the `<n>` of its axles' script variables): for the scene, which tells
    /// each of its tyres what it rolls on, as it does the front's.
    pub fn rear_section_body_mut(&mut self) -> Option<(&mut crate::rigid::RigidBody, usize)> {
        let part = self.trailers.first_mut()?;
        let first_axle = part.first_axle;
        part.body.as_mut().map(|body| (body, first_axle))
    }

    /// The player's articulated bus: its one rear section becomes a body of its own once it
    /// stands behind the front (see `rigid::joint`), moving as the front does. It starts only
    /// from a place it has followed to since it was last put down (`TrailerPart::drop_body`),
    /// never from the one it stood at before.
    pub(super) fn start_rear_body(&mut self, front: &crate::rigid::RigidBody) {
        if !self.rear_section_body || self.trailers.len() != 1 || self.ty.def.is_rail() {
            // (a vehicle coupled on behind by hand: the rear section follows again, from
            // where its body stands, and the boxes that body was put down in go with it)
            for part in &mut self.trailers {
                if let Some(body) = part.body.take() {
                    part.set_pose(part.position, part.heading);
                    part.spawned_inside = body.spawned_inside;
                }
            }
            return;
        }
        let part = &mut self.trailers[0];
        if part.virtual_coupled && part.ty.def.axles.is_empty() {
            return;
        }
        let followed = part.pivot.is_some() && part.axle_z.is_some();
        if part.body.is_some() || part.remote || part.track.is_some() || !followed {
            return;
        }
        let hub_base = if part.virtual_coupled {
            0
        } else {
            part.first_axle
        };
        // (its model's wheels by the train's axle numbers, as the follower finds them: its
        // first axle is the train's `first_axle`, not 0)
        let mut body =
            crate::rigid::RigidBody::from_definition(&part.ty.def, &part.ty.hub_heights(hub_base));
        // (`from_definition` takes the front-most axle of its own `.bus` for the steer axle:
        // the steering wheel turns the front's alone, and kerb hits here are no steering kick)
        for wheel in &mut body.wheels {
            wheel.steered = false;
            if part.virtual_coupled {
                wheel.driven = false;
            }
        }
        // (the same for its tyres, which the realistic model corners on)
        body.shoe_for_train(&part.ty.def);
        // (its turning line the follower's: `[rot_pnt_long]`, or its axle where the file gives
        // none - its axles steer about it, `body_curvature`)
        body.rot_pnt_long = part.axle_long;
        body.pivot_long = part.axle_long;
        body.realistic = front.realistic;
        body.place(part.position, part.heading);
        // on the joint from the start, at the follower's angles: placed where the follower
        // stood, its joint point lay some centimetres from the front's, and the realistic
        // model's joint drew it there over the first frames
        let joint_point = |body: &crate::rigid::RigidBody, point: Vec3| {
            body.position + body.orientation.mul_vec3(point - body.cog).as_dvec3()
        };
        body.position +=
            joint_point(front, part.coupling_back) - joint_point(&body, part.coupling_front);
        body.velocity = front.velocity;
        // (what it was put down in while it followed; everything it touches else counts on:
        // a wall it is pressed against holds it as before)
        body.spawned_inside = part.spawned_inside.take();
        part.wheels_shown = body.wheels.iter().map(|wheel| wheel.turned).collect();
        part.body = Some(body);
    }

    /// The front and the rear section through one step, the joint holding them together:
    /// the rear's inputs from the scripts (its brakes, its share of the drive, its springs,
    /// the joint's damping), then [`crate::rigid::joint::step_train`]. Returns the rear body
    /// and what the joint pushed the front with across (as the follower's `joint_side` was).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_with_rear_body(
        &self,
        front: &mut crate::rigid::RigidBody,
        mut rear: crate::rigid::RigidBody,
        dt: f32,
        m_wheel: f32,
        brakes: &[f32],
        steer: f32,
        probe: &dyn Fn(f64, f64, f64) -> crate::rigid::GroundProbe,
    ) -> (crate::rigid::RigidBody, Vec3) {
        let part = &self.trailers[0];
        let rear_brake: Vec<f32> = if part.virtual_coupled {
            vec![0.0; rear.wheels.len()]
        } else {
            part.v_brakes
                .iter()
                .map(|var| var.map_or(0.0, |id| self.state.vars[id as usize]))
                .collect()
        };
        let front_driven = front.wheels.iter().filter(|wheel| wheel.driven).count() as f32;
        let rear_driven = rear.wheels.iter().filter(|wheel| wheel.driven).count() as f32;
        let all_driven = (front_driven + rear_driven).max(1.0);
        rear.friction = front.friction;
        // (and the weather its tyres roll in, for OMSI 2's grip under each of them)
        rear.ground = front.ground;
        rear.wetness = front.wetness;
        rear.air_density = front.air_density;
        rear.wind = front.wind;
        rear.wheel_walls = front.wheel_walls;
        if !part.virtual_coupled {
            // its springs as the scripts set them: the front program's
            // `Axle_Springfactor_<n>_L/R` of each of its axles, each side's for its wheel
            let axles = rear.wheel_axle.clone();
            for (wheel_index, wheel) in rear.wheels.iter_mut().enumerate() {
                // what the tyre rolls on: the front program's `Axle_SurfaceID_<n>_L/R` of its
                // axle, which the scene sets each frame as it does the front's
                let side = usize::from(wheel.attach.x >= 0.0);
                let axle = axles.get(wheel_index).copied().unwrap_or(wheel_index / 2);
                if let Some(value) = part
                    .axle_ids
                    .surface
                    .get(axle)
                    .and_then(|ids| ids[side])
                    .and_then(|id| self.state.vars.get(id as usize))
                {
                    wheel.surface = value.clamp(0.0, 255.0) as u8;
                }
                wheel.spring_factor = part
                    .axle_ids
                    .spring_factor
                    .get(axle)
                    .and_then(|ids| ids[side])
                    .and_then(|id| self.state.vars.get(id as usize))
                    .copied()
                    .unwrap_or(1.0);
            }
        }
        // its riders where they are, as the front's body carries its own (OMSI 2's model takes
        // their weight alone); a weight set without them sits at the centre of gravity
        if part.riders.is_empty() {
            let riders_at = part.ty.def.cog.map_or(rear.cog, Vec3::from);
            rear.set_load(&[(part.load_kg, riders_at)]);
        } else {
            rear.set_load(&part.riders);
        }
        let mut joint = self.rear_joint();
        // the joint of a bus pushed by its rear section is damped by hydraulic cylinders; one
        // pulled by its front section can do without (ATG 2011, "Articulation control systems",
        // p. 1). A script that declares the damping has the word on it, 0 included
        let pushed = rear_driven > 0.0;
        if front.realistic && joint.bus_joint() && pushed && part.v_damping.is_none() {
            joint.yaw_damping = crate::rigid::joint::hydraulic_damping(front.forward_speed());
        }
        // (the rear section's turning line, from the front's steering and the joint's angle as
        // they stand, as the follower took it)
        let curvature = part.body_curvature(
            (
                steer.clamp(-1.0, 1.0) * front.inv_min_turn_radius,
                front.pivot_long,
            ),
            front.heading_pitch_bank().0,
            rear.heading_pitch_bank().0,
        );
        let on_front = crate::rigid::joint::step_train(
            front,
            &mut rear,
            &joint,
            dt,
            m_wheel * front_driven / all_driven,
            brakes,
            steer,
            &crate::rigid::joint::RearInputs {
                drive_torque: m_wheel * rear_driven / all_driven,
                brake: &rear_brake,
                curvature,
            },
            probe,
            self.contact.as_deref(),
        );
        (rear, Vec3::new(on_front.x, on_front.y, 0.0))
    }

    /// The joint between the front and the rear section body: its two points, its limits and
    /// the damping the scripts set (read once a frame, as they set it in theirs).
    pub(super) fn rear_joint(&self) -> crate::rigid::joint::Joint {
        let part = &self.trailers[0];
        crate::rigid::joint::Joint {
            front_point: part.coupling_back,
            rear_point: part.coupling_front,
            character: if part.virtual_coupled {
                None
            } else {
                part.ty.def.coupling_front_character
            },
            yaw_damping: if part.virtual_coupled {
                0.0
            } else {
                part.v_damping
                    .and_then(|id| self.state.vars.get(id as usize))
                    .copied()
                    .filter(|damping| damping.is_finite())
                    .map_or(0.0, |damping| damping.max(0.0))
            },
        }
    }

    /// Read, the rear section body's brake forces (`Axle_Brakeforce_<n>_L/R` of its axles) go
    /// back to 0 as the front's do: a script sets them each frame it brakes.
    pub(super) fn reset_rear_brake_forces(&mut self) {
        let Some(part) = self.trailers.first().filter(|part| part.body.is_some()) else {
            return;
        };
        for id in part.v_brakes.iter().flatten() {
            self.state.vars[*id as usize] = 0.0;
        }
    }

    /// The front meets the obstacles, a rear section body behind it.
    pub(super) fn collide_front(
        &mut self,
        front: &mut crate::rigid::RigidBody,
        dt: f32,
        crash: &mut Crash,
    ) {
        let Some(bounding_box) = self.ty.def.crash_box() else {
            return;
        };
        let stood = (front.position, front.orientation);
        let mut rear = self.trailers.first_mut().and_then(|part| part.body.take());
        let hung_on = rear.as_mut().map(|rear| {
            let joint = self.rear_joint();
            (rear, [joint.front_point, joint.rear_point], false)
        });
        let (impacts, obstacles) = self.meet_obstacles(front, hung_on, bounding_box, dt);
        if rear.is_some() {
            self.trailers[0].body = rear;
        }
        let struck = Struck::body(front, self.physics.mass_kg, Vec3::ZERO);
        self.take_impacts(struck, None, &impacts, &obstacles, crash);
        self.follow_front_off_an_obstacle(front, stood);
    }

    /// A blow at `at` along `along` on the rear section (`on_rear`) or the front, the other
    /// one behind it. False: the rear section is no body of its own.
    pub(super) fn throw_sections(
        &mut self,
        on_rear: bool,
        at: DVec3,
        along: Vec3,
        leaves: impl Fn(f32) -> f32,
    ) -> bool {
        let Some(mut rear) = self.trailers.first_mut().and_then(|part| part.body.take()) else {
            return false;
        };
        let joint = self.rear_joint();
        if let Some(front) = self.rigid.as_mut() {
            let (front, rear) = ((front, joint.front_point), (&mut rear, joint.rear_point));
            let (struck, other) = if on_rear {
                (rear, front)
            } else {
                (front, rear)
            };
            crate::rigid::joined::Joined {
                struck: struck.0,
                struck_point: struck.1,
                other: other.0,
                other_point: other.1,
                swings: on_rear,
            }
            .thrown(at, along, leaves);
        }
        self.trailers[0].body = Some(rear);
        true
    }

    /// The front pushed out of an obstacle (it stood at `stood` before): the joint closed again
    /// by the rear section alone, so what holds the front out pulls the rear section along
    /// through the joint.
    pub(super) fn follow_front_off_an_obstacle(
        &mut self,
        front: &crate::rigid::RigidBody,
        stood: (DVec3, glam::Quat),
    ) {
        if (front.position, front.orientation) == stood
            || self.trailers.first().is_none_or(|part| part.body.is_none())
        {
            return;
        }
        let joint = self.rear_joint();
        if let Some(rear) = self.trailers[0].body.as_mut() {
            joint.close_onto_front(front, rear);
        }
    }

    /// The rear section, a body of its own, meets the same obstacles with its own box (the
    /// front's box is not among them: the sections do not run into each other at the joint).
    /// Returns its crashes, its wheels' among them.
    pub(super) fn collide_rear_body(
        &mut self,
        front: &mut crate::rigid::RigidBody,
        dt: f32,
    ) -> Crash {
        let mut crash = Crash::default();
        let Some(mut rear) = self.trailers.first_mut().and_then(|part| part.body.take()) else {
            return crash;
        };
        let behind = self.trailers[0].behind_the_front();
        crash.add_wheels(&rear.wheel_impacts, behind);
        if let Some(bounding_box) = self.trailers[0].ty.def.crash_box() {
            let (pushed_from, turned_from) = (rear.position, rear.orientation);
            let joint = self.rear_joint();
            let hung_on = Some((&mut *front, [joint.rear_point, joint.front_point], true));
            let (impacts, obstacles) = self.meet_obstacles(&mut rear, hung_on, bounding_box, dt);
            let struck = Struck::body(&rear, rear.mass, behind);
            let mut parts = std::mem::take(&mut self.trailers);
            self.take_impacts(struck, parts.first_mut(), &impacts, &obstacles, &mut crash);
            self.trailers = parts;
            // the joint closed again by the front alone: what holds the rear section out of the
            // obstacle (pushed or turned) pushes the front through the joint (the speeds
            // of both have answered the obstacle together already, `rigid::joined`)
            if rear.position != pushed_from || rear.orientation != turned_from {
                self.rear_joint().close_onto_rear(front, &rear);
            }
        }
        self.trailers[0].body = Some(rear);
        crash
    }
}

impl TrailerPart {
    /// The part is put down somewhere else, or its place is another source's: its body goes,
    /// with all that body's last step left on the part. A body kept would stand at the old
    /// place, and the joint would pull the front back to it. `axle_z` is known again once the
    /// part has followed a step from where it stands now; only then does a new body start.
    pub(super) fn drop_body(&mut self) {
        self.body = None;
        self.crash = None;
        self.wheels_shown.clear();
        self.joint_side = Vec3::ZERO;
        self.swing = None;
        self.axle_z = None;
        self.axle_vz = 0.0;
        self.spawned_inside = None;
    }

    /// From this first part's frame to the front's, the two taken as straight.
    pub(super) fn behind_the_front(&self) -> Vec3 {
        self.coupling_back - self.coupling_front
    }

    /// The curvature (1/m) a rear section body's turning line runs on: the part in front's
    /// turn (its curvature and turning line, `lead`) carried through the joint at its angle,
    /// the two headings in degrees ([`super::trailer::coupled_curvature`], as the follower).
    pub(super) fn body_curvature(&self, lead: (f32, f32), lead_heading: f64, heading: f64) -> f32 {
        let alpha =
            (((lead_heading - heading + 540.0).rem_euclid(360.0) - 180.0) as f32).to_radians();
        super::trailer::coupled_curvature(
            lead.0,
            self.coupling_back.y - lead.1,
            alpha,
            self.coupling_front.y - self.axle_long,
        )
    }

    /// A body of its own: it stands where its step and the joint put it (see
    /// `rigid::joint`), and its wheels turn and spring as its own wheels do.
    pub(super) fn update_as_body(
        &mut self,
        main: &mut VehicleInstance,
        dt: f32,
        lead: Option<(DVec3, Mat4, f64)>,
    ) {
        let Some(body) = &self.body else {
            return;
        };
        self.position = body.origin();
        let (heading, pitch, bank) = body.heading_pitch_bank();
        (self.heading, self.pitch, self.bank) = (heading, pitch, bank);
        // its axles' steering for the scripts (`Axle_Steering_<n>_L/R`, `axle_steer`), the
        // turn its step steered them on
        let lead_heading = lead.map_or(main.heading, |l| l.2);
        self.kappa = self.body_curvature(self.lead_turn, lead_heading, heading);
        self.pivot = Some(self.position);
        self.odometer += body.forward_speed() * dt;
        // how far its origin stands above the ground its wheels stand on (its shadow
        // and spray)
        let (ground_sum, grounded) = body
            .wheels
            .iter()
            .filter(|wheel| wheel.ground_seen)
            .fold((0.0, 0u32), |(ground_sum, grounded), wheel| {
                (ground_sum + wheel.ground_z, grounded + 1)
            });
        if grounded > 0 {
            self.ground_lift = (self.position.z - ground_sum / f64::from(grounded)) as f32;
        }
        self.tell_own_scripts(main);
        self.update_visuals_only(main, dt, lead);
    }

    /// The rear section body's wheels for the scripts, each side its own: how far it turned
    /// since it was last shown and how fast it turns (spinning or locked as it is on the
    /// road), its travel against the body as the front's (`Axle_Suspension_*`: minus the
    /// spring's compression, never below its rest), and its axle's steering.
    pub(super) fn show_body_wheels(&mut self, main: &mut VehicleInstance) {
        if self.virtual_coupled {
            return;
        }
        let Some(body) = &self.body else {
            return;
        };
        let (def, axle_long, kappa, reversed) =
            (&self.ty.def, self.axle_long, self.kappa, self.reversed);
        super::virtual_coupler::write_body_wheels(
            body,
            &mut self.wheels_shown,
            &self.axle_ids,
            &mut main.state.vars,
            |axle| super::virtual_coupler::wheel_steer(def, axle_long, kappa, reversed, axle),
        );
    }
}
