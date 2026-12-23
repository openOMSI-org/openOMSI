//! The joint between an articulated bus's front section and its rear section when the rear
//! section is a body of its own. OMSI 2 runs the rear section as a vehicle of its own, with its
//! own pass over its own axles, and holds it at the front's coupling; here both bodies take
//! their substep and the joint acts on both of them in between, as impulses on their
//! velocities (a ball joint, the roll held to the front's, stops at the joint's limits), and
//! moves them back together where they came apart without touching those velocities (the
//! split of speed and position that rigid-body solvers such as Box2D's and PhysX's TGS make,
//! so that a joint standing under load stands closed).

use super::*;

/// Passes over the joint's conditions per substep, for the velocities and for closing it
/// (each one adjusts the bodies for the ones before it): a setting of the solver (sequential
/// impulses), not a property of the bus.
const PASSES: usize = 4;

/// The joint: where it sits on each body and what it allows.
#[derive(Clone, Copy, Debug)]
pub struct Joint {
    /// The joint on the front body, from its model origin (m, its body frame).
    pub front_point: Vec3,
    /// The joint on the rear body, from its model origin (m, its body frame).
    pub rear_point: Vec3,
    /// `[coupling_front_character]`: max alpha, min beta, max beta (degrees) and the type
    /// (0 a lorry's coupling, free about every axis; otherwise a bus joint, its roll the
    /// front's and its angles within the limits). A part without the keyword couples as
    /// type 0, as in Omsi.exe, whose objects start zeroed (`Joint::bus_joint`).
    pub character: Option<[f32; 4]>,
    /// The joint's damping of the sections' turning against each other (N·m·s/rad), in both
    /// models. OMSI 2's joint has none, so 0 unless the vehicle's script sets
    /// `articulation_<n>_damping`.
    pub yaw_damping: f32,
}

/// What the rear body is driven and braked with in a frame.
pub struct RearInputs<'a> {
    /// N m at its driven wheels.
    pub drive_torque: f32,
    /// N per wheel.
    pub brake: &'a [f32],
    /// The curvature (1/m, positive to the right) its turning line runs on, from the front's
    /// and the joint's angle (`trailer::coupled_curvature`): its axles point at the centre of
    /// that turn, as Omsi.exe points a coupled part's (0x7e303d).
    pub curvature: f32,
}

/// The largest force (N, each world component) OMSI 2's coupling hands the front.
const COUPLING_FORCE_CAP: f32 = 1e5;

/// What OMSI 2's coupling hands the front for its next frame (see [`Joint::couple_as_omsi`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CouplingHandover {
    /// The coupling's force (N, world), taken at the coupling point.
    pub force: Vec3,
    /// The rear section's roll moment of the frame (N·m, about its long axis): its roll is the
    /// front's, so what would roll it rolls the front (Omsi.exe hands it over as the
    /// coupling's torsion).
    pub twist: f32,
    /// The rear section's stand inputs from the frame's last substep, for the front's first
    /// substep of the next (`PartnerPush::rear_stand`).
    pub(crate) rear_stand: Option<super::StandInputs>,
}

/// The front and the rear body through one step of `dt`, the joint holding them together.
/// The front takes its inputs as [`RigidBody::step_sided`] does. Returns the force (N, world)
/// the joint put on the front over the step, on average.
#[allow(clippy::too_many_arguments)]
pub fn step_train(
    front: &mut RigidBody,
    rear: &mut RigidBody,
    joint: &Joint,
    dt: f32,
    front_drive_torque: f32,
    front_brake: &[f32],
    steer: f32,
    rear_inputs: &RearInputs,
    probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
    ground: Option<&dyn Ground>,
    handover: &mut CouplingHandover,
) -> Vec3 {
    let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
    let rear_drive = finite(rear_inputs.drive_torque);
    let rear_brake: Vec<f32> = rear_inputs.brake.iter().map(|&b| finite(b)).collect();
    let before = (rear.position, rear.orientation, rear.velocity, rear.omega);
    rear.steer_to_curvature(finite(rear_inputs.curvature));
    if omsi_suspension() && !rear.realistic {
        rear.side_rays(&|segment_start, segment_end| {
            ground.and_then(|ground| ground.side_face(segment_start, segment_end))
        });
    }
    rear.wheel_impacts.clear();
    let mut accel_sum = Vec3::ZERO;
    let mut substeps = 0u32;
    let mut on_front = Vec3::ZERO;
    let mut roll_moment_sum = 0.0f32;
    // OMSI 2: the force and the roll moment the coupling handed over at the end of the frame
    // before, in the front's own step with its own forces, as Omsi.exe's front takes them
    // into its force sum: its stand sees the rear section's push
    front.partner_push = (!rear.realistic).then(|| super::PartnerPush {
        force: handover.force,
        at: joint.front_point - front.cog,
        twist: handover.twist,
        rear_stand: handover.rear_stand,
    });
    front.step_with_partner(
        dt,
        front_drive_torque,
        front_brake,
        steer,
        probe,
        ground,
        &mut |front: &mut RigidBody, substep: f32| {
            // where the substep before left the two bodies (both have moved by now), the joint
            // closed again before the rear section's forces are taken there
            if rear.realistic {
                joint.close(front, rear);
            }
            let roll_rate_before = rear.omega.y;
            // OMSI 2: the front's stand test decides for the train, on the rear section's
            // inputs from its slice before; the rear section stands as it decided
            // (`RigidBody::front_stands`) and hands its inputs to the front's next slice
            if !rear.realistic {
                rear.front_stands = Some(front.stood);
            }
            let pending = rear.step_slice(substep, rear_drive, &rear_brake, probe, ground);
            if let Some(push) = front.partner_push.as_mut() {
                push.rear_stand = rear.stand_inputs.take();
            }
            if !rear.realistic && substep > 0.0 && joint.bus_joint() {
                // OMSI 2: a bus joint's rear section's roll is the front's; the moment that
                // would roll it goes to the front (`CouplingHandover::twist`)
                roll_moment_sum += (rear.omega.y - roll_rate_before) * rear.inertia.y / substep;
                rear.omega.y = roll_rate_before;
            }
            accel_sum += pending.accel_body;
            substeps += 1;
            let before = rear.velocity;
            if rear.realistic {
                on_front += joint.solve(front, rear);
            } else {
                // OMSI 2: the front took the coupling's force of the frame before at the
                // coupling point, and the rear section's roll moment about its own long axis,
                // in its own step (`RigidBody::partner_push`, see `Joint::couple_as_omsi`)
                on_front += handover.force * substep;
            }
            joint.damp(front, rear, substep);
            // the joint's pull or push is force on the rear section too
            let by_joint = rear.velocity - before;
            if by_joint != Vec3::ZERO {
                accel_sum += rear.orientation.inverse().mul_vec3(by_joint / substep);
            }
            let pitch_roll_left = body_damping(rear.body_freq, substep);
            rear.omega.x *= pitch_roll_left;
            rear.omega.y *= pitch_roll_left;
            rear.move_by(pending, substep);
        },
    );
    // and where the last substep left them: the frame ends with the joint closed
    if rear.realistic {
        joint.close(front, rear);
    }
    handover.rear_stand = front.partner_push.and_then(|push| push.rear_stand);
    front.partner_push = None;
    rear.front_stands = None;
    rear.accel_body = accel_sum / substeps.max(1) as f32;
    rear.keep_upright();
    // OMSI 2: the rear section is set at the coupling after both sections met what stands in
    // their way (`couple_after_contacts`)
    if !rear.realistic {
        handover.twist = roll_moment_sum / substeps.max(1) as f32;
    }
    if !(rear.position.is_finite()
        && rear.orientation.is_finite()
        && rear.velocity.is_finite()
        && rear.omega.is_finite())
    {
        (rear.position, rear.orientation, rear.velocity, rear.omega) = before;
        rear.velocity = Vec3::ZERO;
        rear.omega = Vec3::ZERO;
    }
    if dt > 0.0 { on_front / dt } else { Vec3::ZERO }
}

/// OMSI 2's model, after both sections met what stands in their way: the rear section set at
/// the coupling and its speed there made the front's ([`Joint::couple_as_omsi`]), as Omsi.exe
/// sets its coupled part after its contacts. Set before them, a post that pushed the rear
/// section out left it off the joint as it was drawn. At the stop of the angle across both
/// sections slide for the frame: they turn on their moments rather than following their
/// wheels.
pub fn couple_after_contacts(
    front: &mut RigidBody,
    rear: &mut RigidBody,
    joint: &Joint,
    dt: f32,
    handover: &mut CouplingHandover,
) {
    if rear.realistic {
        return;
    }
    let at_stop;
    (handover.force, at_stop) = joint.couple_as_omsi(front, rear, dt, handover.force);
    if at_stop {
        front.holding = false;
        rear.holding = false;
    }
}

impl Joint {
    /// A bus joint (`[coupling_front_character]` of a type other than 0): the rear section's
    /// roll the front's and its angles within the limits. Type 0, and a part without the
    /// keyword (Omsi.exe's objects start zeroed, so the type reads 0), is a lorry's coupling,
    /// free about every axis.
    pub fn bus_joint(&self) -> bool {
        self.character.is_some_and(|character| character[3] != 0.0)
    }

    /// Act on both bodies' velocities in a substep of `substep` seconds, after their forces have
    /// set them and before they move: the joint's two points moving together, the rear
    /// section's roll turning with the front's and its angles not opening past the joint's
    /// limits (a bus joint). Where the joint has come apart is [`Joint::close`]'s, which moves
    /// the bodies back without touching their speeds. Returns the impulse (N·s, world) the
    /// joint's two points put on the front.
    pub fn solve(&self, front: &mut RigidBody, rear: &mut RigidBody) -> Vec3 {
        let mut on_front = Vec3::ZERO;
        // The impulses change only the bodies' velocities: where the joint's points are,
        // how the bodies stand and how easily they give are the same in every pass.
        let (front_arm, _) = arm(front, self.front_point);
        let (rear_arm, _) = arm(rear, self.rear_point);
        let (front_turn, rear_turn) = (front.orientation.inverse(), rear.orientation.inverse());
        let (front_arm_body, rear_arm_body) =
            (front_turn.mul_vec3(front_arm), rear_turn.mul_vec3(rear_arm));
        let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| {
            let give = front.inv_mass_at(front_arm, axis) + rear.inv_mass_at(rear_arm, axis);
            (axis, give)
        });
        let holds = self.angle_holds(front, rear);
        for _ in 0..PASSES {
            // the two points together, along each world axis in turn
            for (axis, give) in axes {
                let closing =
                    (point_velocity(rear, rear_arm) - point_velocity(front, front_arm)).dot(axis);
                let impulse = -closing / give;
                rear.apply_impulse_turned(rear_turn, rear_arm_body, axis * impulse);
                front.apply_impulse_turned(front_turn, front_arm_body, -axis * impulse);
                on_front -= axis * impulse;
            }
            for hold in holds.iter().flatten() {
                hold.apply((front, front_turn), (rear, rear_turn));
            }
        }
        on_front
    }

    /// Where the joint has come apart, moved back together: the two bodies shifted and turned
    /// as an impulse at the joint would move them, their speeds left as they are (so the
    /// joint's own error neither feeds their speeds nor adds energy, and a joint that stands
    /// under load stands closed). The two points, the roll and the stops of a bus joint, a
    /// pass at a time as [`Joint::solve`]'s, each pass from where the last one left them.
    pub fn close(&self, front: &mut RigidBody, rear: &mut RigidBody) {
        for _ in 0..PASSES {
            // the angles first, the two points last: a turn about the centres of gravity opens
            // the points again, and what the pass leaves should be a joint that holds together
            for hold in self.angle_holds(front, rear).iter().flatten() {
                hold.close(front, rear);
            }
            let (front_arm, front_at) = arm(front, self.front_point);
            let (rear_arm, rear_at) = arm(rear, self.rear_point);
            let apart = (rear_at - front_at).as_vec3();
            let push = -(front.point_response(front_arm) + rear.point_response(rear_arm))
                .inverse()
                .mul_vec3(apart);
            if !push.is_finite() {
                return;
            }
            shift(rear, rear_arm, push);
            shift(front, front_arm, -push);
        }
    }

    /// [`Joint::close`] with the rear body held where it is (an obstacle just pushed it out):
    /// the front alone moved, its speeds untouched, to bring the joint's points together.
    pub fn close_onto_rear(&self, front: &mut RigidBody, rear: &RigidBody) {
        close_one_onto(front, self.front_point, rear, self.rear_point);
    }

    /// [`Joint::close`] with the front body held where it is (an obstacle just pushed it out):
    /// the rear alone moved.
    pub fn close_onto_front(&self, front: &RigidBody, rear: &mut RigidBody) {
        close_one_onto(rear, self.rear_point, front, self.front_point);
    }

    /// A bus joint's angles as the two bodies stand: the roll held to the front's, the angle
    /// across (alpha) at its stop and the one up and down (beta: the front's pitch less the
    /// rear section's) within the joint's window, those two only past their limits (the
    /// maximum tested first, as OMSI 2 does). None for a lorry's coupling.
    fn angle_holds(&self, front: &RigidBody, rear: &RigidBody) -> [Option<AngleHold>; 3] {
        if !self.bus_joint() {
            return [None, None, None];
        }
        let rear_right = rear.orientation.mul_vec3(Vec3::X);
        let rear_forward = rear.orientation.mul_vec3(Vec3::Y);
        let front_up = front.orientation.mul_vec3(Vec3::Z);
        let front_forward = front.orientation.mul_vec3(Vec3::Y);
        // the roll the front's: the rear section's right side level in the front's frame
        let roll = -rear_right.dot(front_up).clamp(-1.0, 1.0).asin();
        let roll_hold = AngleHold::new(front, rear, rear_forward, roll, |impulse| impulse);
        let (mut alpha_stop, mut beta_stop) = (None, None);
        if let Some([alpha_max, beta_min, beta_max, _]) = self.character {
            let across = front_forward
                .cross(rear_forward)
                .dot(front_up)
                .atan2(front_forward.dot(rear_forward));
            let alpha_max = alpha_max.abs().to_radians();
            if across > alpha_max {
                alpha_stop = Some(AngleHold::new(
                    front,
                    rear,
                    front_up,
                    across - alpha_max,
                    |impulse| impulse.min(0.0),
                ));
            } else if across < -alpha_max {
                alpha_stop = Some(AngleHold::new(
                    front,
                    rear,
                    front_up,
                    across + alpha_max,
                    |impulse| impulse.max(0.0),
                ));
            }
            let rear_up_against_front = front_forward
                .cross(rear_forward)
                .dot(rear_right)
                .atan2(front_forward.dot(rear_forward));
            let beta = -rear_up_against_front;
            let (beta_min, beta_max) = (beta_min.to_radians(), beta_max.to_radians());
            if beta > beta_max {
                beta_stop = Some(AngleHold::new(
                    front,
                    rear,
                    rear_right,
                    rear_up_against_front + beta_max,
                    |impulse| impulse.max(0.0),
                ));
            } else if beta < beta_min {
                beta_stop = Some(AngleHold::new(
                    front,
                    rear,
                    rear_right,
                    rear_up_against_front + beta_min,
                    |impulse| impulse.min(0.0),
                ));
            }
        }
        [Some(roll_hold), alpha_stop, beta_stop]
    }

    /// The joint's damping over a substep of `substep` seconds: a moment against the sections'
    /// turning against each other about the front's vertical, on both alike, at most as much
    /// as stops that turning.
    pub fn damp(&self, front: &mut RigidBody, rear: &mut RigidBody, substep: f32) {
        if !self.yaw_damping.is_finite() || self.yaw_damping <= 0.0 {
            return;
        }
        let up = front.orientation.mul_vec3(Vec3::Z);
        let turning = (omega_world(rear) - omega_world(front)).dot(up);
        let give = inv_inertia_along(front, up) + inv_inertia_along(rear, up);
        let impulse = -turning * (self.yaw_damping * substep).min(1.0 / give);
        angular_impulse(rear, up * impulse);
        angular_impulse(front, -up * impulse);
    }
}

impl Joint {
    /// OMSI 2's coupling, as OMSI 2 couples its rear section after that section's own pass:
    /// the rear section is set at the front's coupling point, its angle across and up and down
    /// within the joint's limits and its roll the front's; then its speed at the coupling is
    /// made the front's by an impulse on it alone, and that impulse over the frame, each
    /// component held within ±1e5 N and averaged with the frame before's, is the force the
    /// front takes at the coupling in its next step. Returns that force, and whether the
    /// angle across stood at its stop.
    pub fn couple_as_omsi(
        &self,
        front: &RigidBody,
        rear: &mut RigidBody,
        dt: f32,
        last_force: Vec3,
    ) -> (Vec3, bool) {
        let front_up = front.orientation.mul_vec3(Vec3::Z);
        let front_forward = front.orientation.mul_vec3(Vec3::Y);
        let rear_forward = rear.orientation.mul_vec3(Vec3::Y);
        let rear_right = rear.orientation.mul_vec3(Vec3::X);
        let mut across = front_forward
            .cross(rear_forward)
            .dot(front_up)
            .atan2(front_forward.dot(rear_forward));
        let mut rear_up_against_front = front_forward
            .cross(rear_forward)
            .dot(rear_right)
            .atan2(front_forward.dot(rear_forward));
        let mut at_stop = false;
        if let Some([alpha_max, beta_min, beta_max, kind]) = self.character
            && kind != 0.0
        {
            let alpha_max = alpha_max.abs().to_radians();
            at_stop = across.abs() > alpha_max;
            // (Omsi.exe also holds the angle's change in a frame off the stop to v sin|alpha| / L,
            // L the coupling's distance from the turning line: a trailer's own turning, but
            // taken with the frame time in milliseconds and times 1000, 10^6 times that. It
            // never binds, so it is left out.)
            across = across.clamp(-alpha_max, alpha_max);
            let beta = -rear_up_against_front;
            if beta > beta_max.to_radians() {
                rear_up_against_front = -beta_max.to_radians();
            } else if beta < beta_min.to_radians() {
                rear_up_against_front = -beta_min.to_radians();
            }
        }
        // (a bus joint holds the rear section's roll to the front's; a lorry's coupling, type
        // 0, leaves it its own)
        let own_roll = if self.bus_joint() {
            0.0
        } else {
            -rear_right.dot(front_up).clamp(-1.0, 1.0).asin()
        };
        rear.orientation = (front.orientation
            * Quat::from_rotation_z(across)
            * Quat::from_rotation_x(rear_up_against_front)
            * Quat::from_rotation_y(own_roll))
        .normalize();
        let (_, coupling) = arm(front, self.front_point);
        let rear_arm = rear.orientation.mul_vec3(self.rear_point - rear.cog);
        rear.position = coupling - rear_arm.as_dvec3();
        // the speeds at the coupling made one, on the rear section alone; its roll rate is
        // left as it was: Omsi.exe's coupling never sets it, and the rear section never turns
        // it in its own step (its roll acceleration is nothing). One set here was read by its
        // dampers in every step after, and their moment, handed to the front, rolled it on
        // in its own sense: a bus standing still rocked until a wheel lifted
        let (front_arm, _) = arm(front, self.front_point);
        let roll_rate = rear.omega.y;
        // all three components at once, as Omsi.exe does: the impulse that makes the speed at
        // the coupling the front's through the point's whole response (its mass and its
        // inertia), not one axis after the other, each of which disturbed the ones before
        let gap = point_velocity(front, front_arm) - point_velocity(rear, rear_arm);
        // (OMSI 2 leaves the riders' weight out here, though the section's own step has it, and
        // so loses part of the drive of a full bus with its engine in the rear section. This
        // weighs them in, as that step does: what the rear section loses, the front gets)
        let impulse = rear.point_response(rear_arm).inverse().mul_vec3(gap);
        let impulse = if impulse.is_finite() {
            impulse
        } else {
            Vec3::ZERO
        };
        rear.apply_impulse(rear_arm, impulse);
        rear.omega.y = roll_rate;
        if dt <= 0.0 {
            return (last_force, at_stop);
        }
        let held = (-impulse / dt).clamp(
            Vec3::splat(-COUPLING_FORCE_CAP),
            Vec3::splat(COUPLING_FORCE_CAP),
        );
        let handed_over = ((last_force + held) * 0.5).clamp(
            Vec3::splat(-COUPLING_FORCE_CAP),
            Vec3::splat(COUPLING_FORCE_CAP),
        );
        (handed_over, at_stop)
    }
}

/// Bringing the rear body's angle against the front about `axis` (world) towards 0 from
/// `angle` (rad), an angular impulse on both in each pass, `limit` keeping only the part a
/// one-sided stop may give. What stays the same over a substep's passes is worked out once:
/// the axis, the angle and how easily the two bodies turn about it.
struct AngleHold {
    axis: Vec3,
    angle: f32,
    give: f32,
    limit: fn(f32) -> f32,
}

impl AngleHold {
    fn new(
        front: &RigidBody,
        rear: &RigidBody,
        axis: Vec3,
        angle: f32,
        limit: fn(f32) -> f32,
    ) -> Self {
        let give = inv_inertia_along(front, axis) + inv_inertia_along(rear, axis);
        AngleHold {
            axis,
            angle,
            give,
            limit,
        }
    }

    /// The turning against each other about the axis stopped (a stop: only the part that
    /// would open it further).
    fn apply(
        &self,
        (front, front_turn): (&mut RigidBody, Quat),
        (rear, rear_turn): (&mut RigidBody, Quat),
    ) {
        let turning = (omega_world(rear) - omega_world(front)).dot(self.axis);
        let impulse = (self.limit)(-turning / self.give);
        rear.omega += rear_turn.mul_vec3(self.axis * impulse) / rear.inertia;
        front.omega += front_turn.mul_vec3(-self.axis * impulse) / front.inertia;
    }

    /// The angle brought back to 0, both bodies turned as an angular impulse would turn them,
    /// their speeds left as they are ([`Joint::close`]).
    fn close(&self, front: &mut RigidBody, rear: &mut RigidBody) {
        let push = (self.limit)(-self.angle / self.give);
        turn(rear, self.axis * push);
        turn(front, -self.axis * push);
    }
}

/// The world offset of a point (given from the model origin in the body frame) from the
/// body's centre of gravity, and the point in the world.
fn arm(body: &RigidBody, point: Vec3) -> (Vec3, DVec3) {
    let offset = body.orientation.mul_vec3(point - body.cog);
    (offset, body.position + offset.as_dvec3())
}

fn omega_world(body: &RigidBody) -> Vec3 {
    body.orientation.mul_vec3(body.omega)
}

fn point_velocity(body: &RigidBody, offset: Vec3) -> Vec3 {
    body.velocity + omega_world(body).cross(offset)
}

/// How easily the body turns about the world `axis`: the inverse of its inertia about it.
fn inv_inertia_along(body: &RigidBody, axis: Vec3) -> f32 {
    let along = body.orientation.inverse().mul_vec3(axis);
    (along * along / body.inertia).element_sum()
}

fn angular_impulse(body: &mut RigidBody, impulse: Vec3) {
    body.omega += body.orientation.inverse().mul_vec3(impulse) / body.inertia;
}

/// `moving`'s joint point (`moving_point`, from its model origin) brought to `held`'s
/// (`held_point`), `moving` alone shifted and turned, its speeds untouched.
fn close_one_onto(moving: &mut RigidBody, moving_point: Vec3, held: &RigidBody, held_point: Vec3) {
    for _ in 0..PASSES {
        let (moving_arm, moving_at) = arm(moving, moving_point);
        let (_, held_at) = arm(held, held_point);
        let apart = (held_at - moving_at).as_vec3();
        let push = moving.point_response(moving_arm).inverse().mul_vec3(apart);
        if !push.is_finite() {
            return;
        }
        shift(moving, moving_arm, push);
    }
}

/// The body moved as a world impulse `push` at world offset `arm` from its centre of gravity
/// would move it over a second, its speeds untouched: shifted by `push / mass` and turned by
/// its inertia's share ([`Joint::close`]).
fn shift(body: &mut RigidBody, arm: Vec3, push: Vec3) {
    body.position += (push / body.mass).as_dvec3();
    turn(body, arm.cross(push));
}

/// The body turned as a world angular impulse `push` would turn it over a second, its speeds
/// untouched.
fn turn(body: &mut RigidBody, push: Vec3) {
    let by = body.orientation.inverse().mul_vec3(push) / body.inertia;
    if by.is_finite() {
        body.orientation = (body.orientation * Quat::from_scaled_axis(by)).normalize();
    }
}
