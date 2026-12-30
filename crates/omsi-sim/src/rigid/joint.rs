//! The joint between an articulated bus's front section and its rear section when the rear
//! section is a body of its own. OMSI 2 runs the rear section as a vehicle of its own, with its
//! own pass over its own axles, and holds it at the front's coupling; here both bodies take
//! their substep and the joint acts on both of them in between, as impulses on their
//! velocities (a ball joint, the roll held to the front's, stops at the joint's limits), and
//! moves them back together where they came apart without touching those velocities (the
//! split of speed and position that rigid-body solvers such as Box2D's and PhysX's TGS make,
//! so that a joint standing under load stands closed).
//!
//! The same in both models. OMSI 2 makes the rear section's speed at the coupling the front's
//! by an impulse on the rear section alone and hands the front that force for its next frame:
//! the front answers a step late, which shook the bus under full braking and, the shorter the
//! step, rocked it up standing still. Here what one section gets, the other gives, at once.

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
    /// models: what the vehicle's script sets in `articulation_<n>_damping`. Where no script
    /// declares that, OMSI 2's joint has none, and in the realistic model a bus pushed by its
    /// rear section has its hydraulic cylinders' ([`hydraulic_damping`]).
    pub yaw_damping: f32,
}

/// The damping (N·m·s/rad) of the hydraulic cylinders in the joint of a bus pushed by its rear
/// section, at `speed` (m/s, either way): 25 kN·m·s/rad at a standstill, in a straight line to
/// 75 at 100 km/h and no more above. One law for every such bus; no file says what its joint has.
///
/// DERIVED from a maker's simulated damper, not measured. Sjö Jerling 2013 (Scania; Luleå
/// University of Technology) describes the articulation control in series: a damping that is
/// always there and rises with the speed (p. 8), and draws the joint's moment and turning rate
/// over time at 100 km/h (Figs. 5.17 to 5.19, p. 49 and 50). Moment over rate, by those curves,
/// changes between about 46 and 104 kN·m·s/rad every quarter of a second; 75 is the mean. The
/// least that is always present (p. 34) was read twice from them, as 20 to 28 and as 24 to 33;
/// 25 lies where both agree.
/// The rest is chosen: the straight line, the least as the value at a standstill, the mean, and
/// no more above 100 km/h.
///
/// Left out by choice: the control's stage against a sway, some 300 kN·m·s/rad in the same
/// curves, and more damping near the joint's end stop, since it is not published when they come
/// in (a real joint then swings less than this one); and any change with the joint's angle, which
/// the published designs give in both directions.
pub fn hydraulic_damping(speed: f32) -> f32 {
    const STANDING: f32 = 25_000.0;
    const FAST: f32 = 75_000.0;
    const FAST_FROM: f32 = 100.0 / 3.6;
    STANDING + (FAST - STANDING) * (speed.abs() / FAST_FROM).min(1.0)
}

/// What the rear body is driven and braked with in a frame.
pub struct RearInputs<'a> {
    /// N m at its driven wheels.
    pub drive_torque: f32,
    /// N per wheel.
    pub brake: &'a [f32],
    /// The curvature (1/m, positive to the right) its turning line runs on, from the front's
    /// and the joint's angle (`trailer::coupled_curvature`): its axles point at the centre of
    /// that turn, as Omsi.exe points a coupled part's.
    pub curvature: f32,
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
) -> Vec3 {
    let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
    let rear_drive = finite(rear_inputs.drive_torque);
    let rear_brake: Vec<f32> = rear_inputs.brake.iter().map(|&b| finite(b)).collect();
    let before = (rear.position, rear.orientation, rear.velocity, rear.omega);
    rear.steer_to_curvature(finite(rear_inputs.curvature));
    rear.kerb_touches.clear();
    if omsi_suspension() && !rear.realistic {
        rear.side_rays(&|segment_start, segment_end| {
            ground.and_then(|ground| ground.side_face(segment_start, segment_end))
        });
    }
    rear.wheel_impacts.clear();
    let mut accel_sum = Vec3::ZERO;
    let mut substeps = 0u32;
    let mut on_front = Vec3::ZERO;
    let mut past_stop = false;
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
            past_stop |= joint.past_alpha_stop(front, rear);
            joint.close(front, rear);
            // OMSI 2: the front's stand test decides for the train, on the rear section's
            // inputs from its slice before; the rear section stands as it decided just now
            // (`RigidBody::front_stands`) and hands its inputs to the front's next slice
            if !rear.realistic {
                rear.front_stands = Some(front.stood);
            }
            let pending = rear.step_slice(substep, rear_drive, &rear_brake, probe, ground);
            front.rear_stand = rear.stand_inputs.take();
            rear.stood = pending.stands;
            accel_sum += pending.accel_body;
            substeps += 1;
            let before = rear.velocity;
            on_front += joint.solve(front, rear);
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
    past_stop |= joint.past_alpha_stop(front, rear);
    joint.close(front, rear);
    // OMSI 2: pressed against the stop of the angle across, both sections slide for the frame:
    // they turn on their moments rather than following their wheels (as Omsi.exe drops the
    // contact state of both)
    if past_stop && !rear.realistic {
        front.holding = false;
        rear.holding = false;
    }
    rear.front_stands = None;
    rear.accel_body = accel_sum / substeps.max(1) as f32;
    rear.keep_upright();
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
    ///
    /// A train that stands (`RigidBody::stood`, OMSI 2's model) is held along and across by the
    /// road, each section on its own, and after this: there the joint acts along the front's
    /// vertical and on the angles alone. Its pull along, taken back from the speeds by the stand
    /// but not from the pitch, had the sections tugging at each other with 70 kN.
    pub fn solve(&self, front: &mut RigidBody, rear: &mut RigidBody) -> Vec3 {
        let mut on_front = Vec3::ZERO;
        // The impulses change only the bodies' velocities: where the joint's points are,
        // how the bodies stand and how easily they give are the same in every pass.
        let (front_arm, _) = arm(front, self.front_point);
        let (rear_arm, _) = arm(rear, self.rear_point);
        let (front_turn, rear_turn) = (front.orientation.inverse(), rear.orientation.inverse());
        let (front_arm_body, rear_arm_body) =
            (front_turn.mul_vec3(front_arm), rear_turn.mul_vec3(rear_arm));
        let standing = front.stood && rear.stood;
        let up = if standing {
            front.orientation.mul_vec3(Vec3::Z)
        } else {
            Vec3::Z
        };
        let axes = [Vec3::X, Vec3::Y, up].map(|axis| {
            let give = front.inv_mass_at(front_arm, axis) + rear.inv_mass_at(rear_arm, axis);
            (axis, give)
        });
        let axes = if standing { &axes[2..] } else { &axes[..] };
        let holds = self.angle_holds(front, rear);
        for _ in 0..PASSES {
            // the two points together, along each axis in turn
            for &(axis, give) in axes {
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
    ///
    /// A standing train stands where its front stands: the rear section alone is shifted, as
    /// Omsi.exe sets it onto the front's coupling. (Shifting both walked the front up a slope
    /// by millimetres an hour: speeds too small to turn an f32 orientation still open the gap.)
    pub fn close(&self, front: &mut RigidBody, rear: &mut RigidBody) {
        let standing = front.stood && rear.stood;
        for _ in 0..PASSES {
            // the angles first, the two points last: a turn about the centres of gravity opens
            // the points again, and what the pass leaves should be a joint that holds together
            for hold in self.angle_holds(front, rear).iter().flatten() {
                hold.close(front, rear);
            }
            let (front_arm, front_at) = arm(front, self.front_point);
            let (rear_arm, rear_at) = arm(rear, self.rear_point);
            let apart = (rear_at - front_at).as_vec3();
            let mut response = rear.point_response(rear_arm);
            if !standing {
                response += front.point_response(front_arm);
            }
            let push = -response.inverse().mul_vec3(apart);
            if !push.is_finite() {
                return;
            }
            shift(rear, rear_arm, push);
            if !standing {
                shift(front, front_arm, -push);
            }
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
            let across = angle_across(front, rear);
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

    /// Whether a bus joint's angle across went past its stop, where [`Joint::close`] turns the
    /// bodies back to it.
    fn past_alpha_stop(&self, front: &RigidBody, rear: &RigidBody) -> bool {
        self.bus_joint()
            && self.character.is_some_and(|[alpha_max, ..]| {
                angle_across(front, rear).abs() > alpha_max.abs().to_radians()
            })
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
pub(super) fn arm(body: &RigidBody, point: Vec3) -> (Vec3, DVec3) {
    let offset = body.orientation.mul_vec3(point - body.cog);
    (offset, body.position + offset.as_dvec3())
}

/// The rear body's angle against the front across the road (alpha, rad), about the front's
/// vertical.
fn angle_across(front: &RigidBody, rear: &RigidBody) -> f32 {
    let front_forward = front.orientation.mul_vec3(Vec3::Y);
    let rear_forward = rear.orientation.mul_vec3(Vec3::Y);
    front_forward
        .cross(rear_forward)
        .dot(front.orientation.mul_vec3(Vec3::Z))
        .atan2(front_forward.dot(rear_forward))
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
