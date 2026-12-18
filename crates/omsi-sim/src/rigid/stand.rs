//! OMSI 2's model: a braked body that stands is held still as a whole.
//!
//! Omsi.exe has a standing state of the whole vehicle, not of its tyres: while in it, every
//! frame it sets the body's speed along and across (0x7e3cca) and its yaw rate (0x7e50bd) to
//! nothing, checks none of the tyres, and leaves the roll, the pitch and the speed up and down
//! to the springs. It leaves the state when the brakes no longer bear what pushes the body
//! along it. So it neither creeps nor turns, whatever its wheels are turned to and whichever
//! of its brakes hold.
//!
//! The same here, with two differences. What is held still is the ground under the centre of
//! gravity as the body carries it, not the centre of gravity: that, high over the road, swings
//! with the roll and the pitch, and holding it took the sway's own motion away (the body leant
//! stiffly and crept back over seconds). And the road's grip bounds it as the brakes do: a bus
//! whose tyres do not grip enough slides on ice, where Omsi.exe's would stand as long as its
//! brakes held. The tyres hold nothing along or across meanwhile (holding as well, against the
//! state, they set the body swaying for good).
//!
//! The realistic model has no such state: its tyres stick to the road on their own (`anchor`).

use super::*;

impl RigidBody {
    /// Whether OMSI 2's model holds the body standing this substep: all its wheels on the
    /// ground, everything it stands on standing (`standing`: the contacts that stand and do
    /// not slip, its coupled parts' among them) and none moving across either (Omsi.exe
    /// enters its standing state only from the gripping one, 0x7e3dec and 0x7e3e56 in the
    /// branch of 0x7e3d3d; a body sliding sideways first grips again, 0x7e4041: one still
    /// sliding is slowed by its tyres, not stopped dead), a brake on, and what pushes the body
    /// (`outer`, world) along it within what the brakes bear, across it within what the tyres
    /// grip, and both together within the grip of all. It also lets go of any tyre's point of
    /// the road: none sticks in this model (one switched over from the realistic model would
    /// otherwise pull the bus back to where it stood if switched back).
    pub(super) fn stands(
        &mut self,
        contacts: &[Contact],
        standing: &[usize],
        outer: Vec3,
        rot: Quat,
        mass_per_step: f32,
    ) -> bool {
        if self.realistic {
            return false;
        }
        self.wheels.iter_mut().for_each(|w| w.anchor = None);
        let mut inputs = StandInputs {
            push: outer,
            ..Default::default()
        };
        for c in contacts {
            let mu_n = c.mu * c.grip;
            inputs.brakes += if c.braked { c.brake.min(mu_n) } else { 0.0 };
            inputs.across += if c.lateral { mu_n } else { 0.0 };
            inputs.grip += mu_n;
        }
        // the rule every wheel of the train is held to: on the ground, and none rolling,
        // slipping or moving across
        let omega = rot.mul_vec3(self.omega);
        let across = |c: &Contact| (self.velocity + omega.cross(c.r)).dot(c.right).abs();
        inputs.wheels_stand = !self.wheels.is_empty()
            && self.wheels.iter().all(|w| w.on_ground)
            && standing.len() == contacts.len()
            && !contacts.iter().any(|c| c.lateral && across(c) > STANDING);
        inputs.braked = contacts.iter().any(|c| c.braked);
        // a rear section stands with the front and never on its own; what it pushes with and
        // what it bears go to the front's stand test in every substep, standing or not: that
        // test decides for the train, so that it stands and starts as one
        if let Some(front) = self.front_stands {
            self.stand_inputs = Some(inputs);
            return front && !self.wheels.is_empty();
        }
        let rear = self
            .partner_push
            .and_then(|push| push.rear_stand.map(|rear| (push.force, rear)));
        // the train stands only when all its wheels stand, the rear section's as the front's
        // (one still rolling has its brake already in the push), and one of them is braked
        if !inputs.wheels_stand
            || rear.is_some_and(|(_, rear)| !rear.wheels_stand)
            || !(inputs.braked || rear.is_some_and(|(_, rear)| rear.braked))
        {
            return false;
        }
        // with a rear section, the whole train's push and wheels; the coupling's force is the
        // train's own and drops out (OMSI 2's model; Omsi.exe's front sees the rear section
        // only through the coupling's force, which is nothing while both stand, so it held a
        // pusher until its own brakes gave)
        if let Some((coupling, rear)) = rear {
            inputs.push += rear.push - coupling;
            inputs.brakes += rear.brakes;
            inputs.across += rear.across;
            inputs.grip += rear.grip;
        }
        let push = Vec2::new(
            inputs.push.dot(rot.mul_vec3(Vec3::Y)),
            inputs.push.dot(rot.mul_vec3(Vec3::X)),
        );
        // STANDING lets a tyre use static friction while it is still rolling at up to
        // 0.54 km/h. Enter the whole-body hold only when the brakes can also take up
        // the remaining momentum this substep. Until then hold_long limits the force.
        // Once held, the centre of gravity can swing with the pitch over stationary tyres.
        if !self.stood {
            let stop = push.x + self.forward_speed() * mass_per_step;
            if stop.abs() > inputs.brakes || Vec2::new(stop, push.y).length() > inputs.grip {
                return false;
            }
        }
        push.x.abs() <= inputs.brakes
            && push.y.abs() <= inputs.across
            && push.length() <= inputs.grip
    }

    /// Turn the body over the substep `h` from `rot`, after its speeds are integrated and
    /// before its place is; one that stands (`stands`) does not yaw, and is held still.
    pub(super) fn turn(&mut self, rot: Quat, h: f32, stands: bool) {
        // (for the side ray of the next frame: Omsi.exe bounces nothing while it stands)
        self.stood = stands;
        if stands {
            self.omega.z = 0.0;
        }
        let dq = Quat::from_scaled_axis(rot.mul_vec3(self.omega) * h);
        self.orientation = (dq * rot).normalize();
        if stands {
            self.hold_standing(rot, h);
        }
    }

    /// Hold it still this substep: the ground under it moves neither along nor across. `rot`
    /// is its orientation before the substep's turn, which is taken as the body really made it
    /// (in f64: a sway of a millionth of a radian a second turns an f32 orientation by nothing
    /// in a substep, and holding the ground against a turn the body did not make walked it a
    /// millimetre an hour).
    fn hold_standing(&mut self, rot: Quat, h: f32) {
        let depth = self
            .wheels
            .iter()
            .map(|w| w.attach.z + w.compression - w.radius)
            .sum::<f32>()
            / self.wheels.len() as f32
            - self.cog.z;
        let down = DVec3::new(0.0, 0.0, depth as f64);
        let turned = self.orientation.as_dquat() * down - rot.as_dquat() * down;
        let moves = rot
            .inverse()
            .mul_vec3((self.velocity.as_dvec3() * h as f64 + turned).as_vec3());
        self.velocity -= rot.mul_vec3(Vec3::new(moves.x, moves.y, 0.0)) / h;
    }
}
