//! A braked body standing still: what is taken from it after each step so that it stands
//! truly still, what is left to it, and the safety net against lying on its side.

use super::*;

/// The rate of roll or pitch (rad/s, 0.03 degrees a second) above which a body is swaying on
/// its springs. A sway is motion of the body's own; a drift of the tyres is not. A threshold
/// above the numerical noise of a body at rest, not a fitted value: a standing bus given a
/// jolt swings back alike for any value from 0.0003 to 0.003; at 0.01 the settling catches
/// the swing at its turning point and holds it there.
pub(super) const SWAYING: f32 = 0.0005;

impl RigidBody {
    /// After the substeps: a braked body stands truly still and never lies on its side.
    pub(super) fn settle(&mut self, drive_torque: f32, brake: &[f32]) {
        // Asleep: with the brakes holding and no drive, the last few millimetres per
        // second of horizontal drift are noise from the tyre model, not motion. Take them
        // away so the bus stands truly still (the vertical velocity stays: the suspension
        // may still be settling). Omsi.exe's standing state takes the horizontal speed and
        // the yaw rate as well and leaves the pitch and the roll alone (0x7e3cca, 0x7e50bd),
        // but it lets go of the tyres meanwhile; here the tyres keep holding, so the drift
        // taken is that of the ground under the body, and a body swaying on its springs is
        // left alone: a roll or a pitch carries the centre of gravity, high above the road,
        // sideways or along with it, and taking that away too held the roll stiffly at the
        // tyres and let it creep back over seconds.
        let braked: f32 = brake.iter().sum();
        let swaying = self.omega.x.abs().max(self.omega.y.abs()) > SWAYING;
        if drive_torque.abs() >= 1.0 || braked <= 0.02 * self.mass * 9.81 || swaying {
            return self.keep_upright();
        }
        let drift = self.ground_drift();
        if Vec3::new(drift.x, drift.y, 0.0).length() < 0.03 {
            self.velocity.x -= drift.x;
            self.velocity.y -= drift.y;
            self.omega.z = 0.0;
        }
        self.keep_upright();
    }

    /// The rotation keeps the body from tipping over completely (safety net for bad ground).
    fn keep_upright(&mut self) {
        let up = self.orientation.mul_vec3(Vec3::Z);
        if up.z < 0.3 {
            let (heading, _, _) = self.heading_pitch_bank();
            self.orientation = Quat::from_rotation_z((-heading).to_radians() as f32);
            self.omega = Vec3::ZERO;
        }
    }

    /// The speed (world, m/s) of the ground under the centre of gravity as the body carries
    /// it: the centre of gravity's own, less what its roll and pitch add to it at the mean
    /// height of the tyres' patches (v + omega x r).
    pub(super) fn ground_drift(&self) -> Vec3 {
        if self.wheels.is_empty() {
            return self.velocity;
        }
        let ground = self
            .wheels
            .iter()
            .map(|w| w.attach.z + w.compression - w.radius)
            .sum::<f32>()
            / self.wheels.len() as f32;
        let down = Vec3::Z * (ground - self.cog.z);
        self.velocity + self.orientation.mul_vec3(self.omega.cross(down))
    }
}
