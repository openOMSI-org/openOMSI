//! A foot on a bicycle's pedal.

use super::*;

/// How far the heel is lifted with the pedal at its highest and at its lowest (degrees).
const HEEL: (f32, f32) = (4.0, 22.0);

/// Where the ankle goes, how the foot lies and where the knee points, with the ball of the
/// foot on the pedal at `ball`.
pub(super) fn foot(rig: &Rig, side: usize, ball: Vec3, hip: Vec3) -> (Vec3, Mat3A, Vec3) {
    let leg = rig.thigh + rig.shin;
    let straight = smoothstep(0.6, 0.98, (hip.z - ball.z) / leg.max(0.1));
    let pitch = -(HEEL.0 + (HEEL.1 - HEEL.0) * straight);
    let rot = Mat3A::from_rotation_x(pitch.to_radians());
    let under_ball = rig.ball_joint(side) - rig.ankle[side] - Vec3::Z * rig.ball_h;
    let ankle = ball - Vec3::from(rot * Vec3A::from(under_ball));
    (ankle, rot, Vec3::new(SIDE[side] * 0.08, 1.0, 0.6))
}
