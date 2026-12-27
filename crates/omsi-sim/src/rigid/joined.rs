//! A rigid body that strikes something with another hung on it by the joint (`joint`): the
//! section of an articulated bus that is hit, and the other behind the blow. The joint's two
//! points move together within the blow already, so the obstacle stops the whole bus at once.
//! (Answered by the struck section alone, the other pushed it back in through the joint in
//! the next step: one wall was hit three times.)

use super::joint::arm;
use super::towed::Struck;
use super::*;

/// The section that is hit and the other one, each with the joint's point on it (from its
/// model origin, its body frame).
pub struct Joined<'a> {
    pub struck: &'a mut RigidBody,
    pub struck_point: Vec3,
    pub other: &'a mut RigidBody,
    pub other_point: Vec3,
    /// Pushed out of an obstacle, the struck section turns about the joint (a rear section);
    /// else it is moved aside, as a bus without one is.
    pub swings: bool,
}

impl Joined<'_> {
    /// [`RigidBody::collide`] with the other section behind the blow.
    pub fn collide(
        &mut self,
        bounding_box: [f32; 6],
        obstacles: &[Obb],
        skip: &dyn Fn(usize) -> bool,
        dt: f32,
    ) -> Vec<Impact> {
        let motion =
            |body: &RigidBody| (body.position, body.orientation, body.velocity, body.omega);
        let before = (motion(self.struck), motion(self.other));
        let mut spawned_inside = self.struck.spawned_inside.take();
        let mut impacts =
            RigidBody::answer(self, bounding_box, &mut spawned_inside, obstacles, skip, dt);
        self.struck.spawned_inside = spawned_inside;
        let finite = |body: &RigidBody| {
            body.position.is_finite()
                && body.orientation.is_finite()
                && body.velocity.is_finite()
                && body.omega.is_finite()
        };
        if !(finite(self.struck) && finite(self.other)) {
            let put_back = |body: &mut RigidBody, (position, orientation, velocity, omega)| {
                (body.position, body.orientation) = (position, orientation);
                (body.velocity, body.omega) = (velocity, omega);
            };
            put_back(self.struck, before.0);
            put_back(self.other, before.1);
            impacts.clear();
        }
        // a blow the tyres have to catch: they slide until the bodies are back on their wheels
        if impacts.iter().any(|hit| hit.speed >= CRASH_SPEED) {
            self.struck.holding = false;
            self.other.holding = false;
        }
        impacts
    }

    /// Struck by another vehicle, see [`super::towed::throw`].
    pub fn thrown(&mut self, at: DVec3, along: Vec3, leaves: impl Fn(f32) -> f32) {
        super::towed::throw(self, at, along, leaves);
        self.struck.holding = false;
        self.other.holding = false;
    }

    /// The impulse the joint gives the struck section when it takes `impulse` at `offset` from
    /// its centre of gravity (the other takes its opposite), and the joint's offsets on both.
    fn through_the_joint(&self, offset: Vec3, impulse: Vec3) -> (Vec3, Vec3, Vec3) {
        let (struck_arm, _) = arm(self.struck, self.struck_point);
        let (other_arm, _) = arm(self.other, self.other_point);
        let both = self.struck.point_response(struck_arm) + self.other.point_response(other_arm);
        let pulled = -(both.inverse() * change_at(self.struck, offset, impulse, struck_arm));
        (pulled, struck_arm, other_arm)
    }

    /// The struck section moved as the two give way to a blow at `offset` along `along`, on
    /// the level: turned about the joint, and moved with it as far as the other section gives.
    /// The place that was hit moves by `out`. (Its centre of gravity moved by that, the
    /// section came out of a wall beside its tail by half as much again as it stood in it.)
    /// False: it gives no way there.
    fn swing_out(&mut self, offset: Vec3, along: Vec3, out: f32) -> bool {
        let (pulled, joint_arm, _) = self.through_the_joint(offset, along);
        let gives_at = |seen_at: Vec3| {
            change_at(self.struck, offset, along, seen_at)
                + change_at(self.struck, joint_arm, pulled, seen_at)
        };
        // (two points a metre apart on the level: the difference is the turning)
        let mut joint_gives = gives_at(joint_arm);
        let turning = (gives_at(joint_arm + Vec3::X) - joint_gives).y;
        joint_gives.z = 0.0;
        let gives = (joint_gives + (Vec3::Z * turning).cross(offset - joint_arm)).dot(along);
        let share = out / gives;
        if !(gives > 0.0 && share.is_finite()) {
            return false;
        }
        let turn = Quat::from_rotation_z(turning * share);
        let moved = joint_gives * share + joint_arm - turn.mul_vec3(joint_arm);
        self.struck.position += moved.as_dvec3();
        self.struck.orientation = (turn * self.struck.orientation).normalize();
        true
    }
}

/// How `impulse` at `offset` changes the velocity of the body's point at `seen_at` (world
/// offsets from its centre of gravity).
fn change_at(body: &RigidBody, offset: Vec3, impulse: Vec3, seen_at: Vec3) -> Vec3 {
    let inverse = body.orientation.inverse();
    let turn = inverse.mul_vec3(offset).cross(inverse.mul_vec3(impulse)) / body.inertia;
    impulse / body.mass + body.orientation.mul_vec3(turn).cross(seen_at)
}

impl Struck for Joined<'_> {
    fn footprint(&self, bounding_box: [f32; 6]) -> Obb {
        self.struck.footprint(bounding_box)
    }
    fn centre(&self) -> DVec3 {
        self.struck.centre()
    }
    fn velocity_at(&self, offset: Vec3) -> Vec3 {
        self.struck.velocity_at(offset)
    }
    fn turning(&self) -> f32 {
        self.struck.turning()
    }
    fn inv_mass_at(&self, offset: Vec3, along: Vec3) -> f32 {
        let (pulled, struck_arm, _) = self.through_the_joint(offset, along);
        let by_the_joint = change_at(self.struck, struck_arm, pulled, offset);
        RigidBody::inv_mass_at(self.struck, offset, along) + by_the_joint.dot(along)
    }
    fn apply_impulse(&mut self, offset: Vec3, impulse: Vec3) {
        let (pulled, struck_arm, other_arm) = self.through_the_joint(offset, impulse);
        RigidBody::apply_impulse(self.struck, offset, impulse);
        RigidBody::apply_impulse(self.struck, struck_arm, pulled);
        RigidBody::apply_impulse(self.other, other_arm, -pulled);
    }
    fn shift(&mut self, offset: Vec3, along: Vec3, out: f32) {
        if !(self.swings && self.swing_out(offset, along, out)) {
            self.struck.shift(offset, along, out);
        }
    }
    fn kinetic_energy(&self) -> f32 {
        RigidBody::kinetic_energy(self.struck) + RigidBody::kinetic_energy(self.other)
    }
    fn own_frame(&self, place: DVec3) -> Vec3 {
        self.struck.own_frame(place)
    }
}
