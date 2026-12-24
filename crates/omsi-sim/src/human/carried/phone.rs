//! The phone somebody looks at or talks into, in the right hand of the *Natural* pose
//! (`Pose::phone`).

use super::super::{HAND, Pose as Body};
use super::{HumanType, SLOTS, hold};
use glam::{Affine3A, Mat4, Quat, Vec3};
use omsi_geometry::MeshData;

/// Half the phone's width, length and thickness (m).
const HALF: Vec3 = Vec3::new(0.036, 0.075, 0.0045);

/// Where the phone in the hand of `body` is, in the person's model frame: None while no
/// phone is out.
pub fn place(ty: &HumanType, body: &Body, bones: &[Affine3A; SLOTS]) -> Option<Mat4> {
    let [looks, calls] = body.phone();
    if looks.max(calls) < 0.3 {
        return None;
    }
    let rig = &ty.rig;
    let turn = bones[HAND[1]];
    // (the rest hand goes on from the forearm, its palm down)
    let along = turn
        .transform_vector3(rig.wrist[1] - rig.elbow[1])
        .try_normalize()?;
    let palm = turn.transform_vector3(-Vec3::Z);
    let palm = (palm - along * along.dot(palm)).try_normalize()?;
    let at = hold::wrist_at(rig, bones, 1) + (along * 0.105 + palm * 0.026) * rig.scale;
    let m = Mat4::from_cols(
        along.cross(palm).extend(0.0),
        along.extend(0.0),
        palm.extend(0.0),
        at.extend(1.0),
    );
    m.is_finite().then_some(m)
}

/// The phone, its length along y, the screen up (material slots: 0 the case, 1 the screen).
pub fn mesh() -> MeshData {
    let mut s = super::mesh::Shape::default();
    s.cuboid(0, Vec3::ZERO, HALF, Quat::IDENTITY);
    let screen = Vec3::new(HALF.x - 0.003, HALF.y - 0.005, 0.0006);
    s.cuboid(1, Vec3::Z * (HALF.z + 0.0002), screen, Quat::IDENTITY);
    s.finish()
}
