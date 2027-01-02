//! Stepping the body through a frame: the frame cut into slices of at most 50 ms, each slice
//! into substeps of about 4 ms ([`RigidBody::step_slice`] and [`RigidBody::move_by`]).

use super::*;

impl RigidBody {
    /// One step. `drive_torque` (N m at the driven wheels, from `M_Wheel`), `brake` per
    /// wheel (N), `steer` −1..1, `probe(x, y, z_top)` the ground at a point.
    pub fn step(
        &mut self,
        dt: f32,
        drive_torque: f32,
        brake: &[f32],
        steer: f32,
        probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
    ) {
        self.step_sided(dt, drive_torque, brake, steer, probe, None);
    }

    /// [`RigidBody::step`] with the faces of the `ground` OMSI 2's model reads as Omsi.exe does
    /// (`Ground::face_normal`, `Ground::side_face`; see `ground_omsi`).
    pub fn step_sided(
        &mut self,
        dt: f32,
        drive_torque: f32,
        brake: &[f32],
        steer: f32,
        probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
        ground: Option<&dyn Ground>,
    ) {
        self.rear_stand = None;
        self.step_with_partner(
            dt,
            drive_torque,
            brake,
            steer,
            probe,
            ground,
            &mut |_, _| {},
        );
    }

    /// [`RigidBody::step_sided`] with `partner(body, h)` called in every substep of `h`
    /// seconds, after the body's forces have set its velocities and before it moves by them:
    /// an articulated bus's rear section, a body of its own, takes its own substep there and
    /// the joint acts on both (see `joint`).
    #[allow(clippy::too_many_arguments)]
    pub fn step_with_partner(
        &mut self,
        dt: f32,
        drive_torque: f32,
        brake: &[f32],
        steer: f32,
        probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
        ground: Option<&dyn Ground>,
        partner: &mut dyn FnMut(&mut RigidBody, f32),
    ) {
        // a long frame (below 20 fps) is stepped in slices of at most 50 ms, so that the
        // body covers the whole frame the clock, the odometer and the scripts count (it was
        // cut to 50 ms: at 10 fps the bus went half as far as the time went on)
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        // A script's value that is no number - a bus's `M_Wheel` or a brake force of 0/0 or
        // 1/0 - put the whole body at NaN within a step: the bus vanished and the steering's
        // clamp stopped the game a frame later ("min > max, or either was NaN", #1045).
        // Such an input counts as none; and should the body still come out of the step at NaN
        // (a value of the file's), it stays where it stood before, at rest.
        let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
        let (drive_torque, steer) = (finite(drive_torque), finite(steer));
        let sane: Vec<f32>;
        let brake = if brake.iter().all(|b| b.is_finite()) {
            brake
        } else {
            sane = brake.iter().map(|&b| finite(b)).collect();
            &sane
        };
        let before = (self.position, self.orientation, self.steer_deg);
        let wheels_before: Vec<(f32, Option<f32>)> = self
            .wheels
            .iter()
            .map(|w| (w.compression, w.touch))
            .collect();
        let slices = (dt / 0.05).ceil().max(1.0) as usize;
        let mut impacts = Vec::new();
        self.kerb_touches.clear();
        for _ in 0..slices {
            // (Omsi.exe's side rays before its suspension, `ground_omsi`: once a frame there,
            // here once a slice - one slice a frame at 20 fps and above)
            if omsi_suspension() && !self.realistic {
                self.steer_axles(steer);
                self.side_rays(&|segment_start, segment_end| {
                    ground.and_then(|ground| ground.side_face(segment_start, segment_end))
                });
            }
            self.step_frame_slice(
                dt / slices as f32,
                drive_torque,
                brake,
                steer,
                probe,
                ground,
                partner,
            );
            // OMSI damps the body's pitch and roll - never its yaw - by sin(x)/x each frame,
            // x = 1.5 x sqrt(springs / mass) x frame. Its frames are OMSI's (its options.cfg caps
            // them at 30 a second): taken per frame of this game, a machine drawing 150 frames a
            // second damped the body a fifth as much, and the bus rocked on its springs like a
            // boat. The same damping a second as OMSI's at 30 frames, however many are drawn:
            let k = body_damping(self.body_freq, dt / slices as f32);
            self.omega.x *= k;
            self.omega.y *= k;
            // (one impact per obstacle a frame, as a single slice gives)
            for m in self.wheel_impacts.drain(..) {
                match impacts
                    .iter_mut()
                    .find(|x: &&mut Impact| x.obstacle == m.obstacle)
                {
                    Some(x) if x.energy >= m.energy => {}
                    Some(x) => *x = m,
                    None => impacts.push(m),
                }
            }
        }
        self.wheel_impacts = impacts;
        if !(self.position.is_finite()
            && self.orientation.is_finite()
            && self.velocity.is_finite()
            && self.omega.is_finite())
        {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| log::warn!("vehicle physics: the body's state became no number; it stays where it was, at rest"));
            (self.position, self.orientation, self.steer_deg) = before;
            self.velocity = Vec3::ZERO;
            self.omega = Vec3::ZERO;
            self.accel_body = Vec3::ZERO;
            for (w, (c, t)) in self.wheels.iter_mut().zip(wheels_before) {
                (w.compression, w.touch) = (c, t);
                w.compression_rate = 0.0;
                w.spin = 0.0;
                w.step = Default::default();
            }
            self.wheel_impacts.clear();
            self.kerb_touches.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_frame_slice(
        &mut self,
        dt: f32,
        drive_torque: f32,
        brake: &[f32],
        steer: f32,
        probe: &dyn Fn(f64, f64, f64) -> GroundProbe,
        ground: Option<&dyn Ground>,
        partner: &mut dyn FnMut(&mut RigidBody, f32),
    ) {
        self.steer_axles(steer);
        // (substeps of at most ~4 ms whatever the frame: a frame held up by loading - 50 ms -
        // made 12 ms substeps, too long for the stiff tyres, and the body hopped on its
        // springs for no reason the driver could see. As many as the frame's time needs and
        // no more: at least four a frame made the physics cost grow with the frame rate - a
        // thousand substeps a second at 240 frames, four times those at 60 - for substeps
        // of a millisecond the tyres do not need)
        let substeps = ((dt / 0.0042).ceil() as usize).clamp(1, 16);
        let h = dt / substeps as f32;
        let mut accel_sum = Vec3::ZERO;
        self.wheel_impacts.clear();
        for _ in 0..substeps {
            let mut pending = self.step_slice(h, drive_torque, brake, probe, ground);
            accel_sum += pending.accel_body;
            // what a partner (the joint to a rear section) does to the speed is force on the
            // body too: a pusher's rear section pushes the front
            let before = self.velocity;
            // (a partner stands when the body does, in the same substep)
            self.stood = pending.stands;
            partner(self, h);
            // (closing the joint turned the body as well as shifting it)
            pending.rotation = self.orientation;
            let by_partner = self.velocity - before;
            if by_partner != Vec3::ZERO {
                accel_sum += self.orientation.inverse().mul_vec3(by_partner / h);
            }
            self.move_by(pending, h);
        }
        self.accel_body = accel_sum / substeps as f32;
        self.keep_upright();
    }
}
