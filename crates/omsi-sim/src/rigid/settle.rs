//! A braked body standing still, and the safety net against lying on its side.
//!
//! The tyres hold a standing bus by themselves, every substep: along the body the standing
//! wheels take up everything that pushes it, and what is left of its speed, as far as their
//! brakes bear it (`step_slice`); across, OMSI 2's model takes away the tyres' sideways speed
//! (`hold_across`) and the realistic one holds each tyre on the spring of its patch
//! (`slip_across`, a patch that stays where it stands while the wheel does not roll). After
//! the substeps nothing more is taken. Omsi.exe's standing state zeroes the horizontal speed
//! and the yaw rate (0x7e3cca, 0x7e50bd) because it lets go of the tyres meanwhile; doing it
//! here on top of tyres that hold took the roll's and the pitch's own motion with it (the
//! centre of gravity, high over the road, moves along with them): the body leant stiffly and
//! crept back over seconds. Taking only the ground's drift, and only while the body did not
//! sway, switched on and off at the sway's turning points and kept a light body swaying at that
//! threshold for good.

use super::*;

impl RigidBody {
    /// The rotation keeps the body from tipping over completely (safety net for bad ground).
    pub(super) fn keep_upright(&mut self) {
        let up = self.orientation.mul_vec3(Vec3::Z);
        if up.z < 0.3 {
            let (heading, _, _) = self.heading_pitch_bank();
            self.orientation = Quat::from_rotation_z((-heading).to_radians() as f32);
            self.omega = Vec3::ZERO;
        }
    }
}
