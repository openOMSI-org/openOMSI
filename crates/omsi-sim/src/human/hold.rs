//! Hands on something held (a pram's bar, a rollator's grips, a suitcase's handle, the
//! push rims of a wheelchair), on top of whichever pose the body has: the arm is bent onto
//! the point by two-bone IK, each bone turned the least from where the pose had it, so the
//! pose's own roll of the arm and the hand is kept.

use super::*;

/// Where the wrist of `side` (0 left, 1 right) is in this pose (model frame).
pub fn wrist_at(rig: &Rig, bones: &[Affine3A; SLOTS], side: usize) -> Vec3 {
    bones[HAND[side]].transform_point3(rig.wrist[side])
}

/// Where the shoulder of `side` is in this pose (model frame).
pub fn shoulder_at(rig: &Rig, bones: &[Affine3A; SLOTS], side: usize) -> Vec3 {
    bones[UPPER[side]].transform_point3(rig.shoulder[side])
}

/// The middle of the hips in this pose (model frame).
pub fn hips_at(rig: &Rig, bones: &[Affine3A; SLOTS]) -> Vec3 {
    (bones[THIGH[0]].transform_point3(rig.hip[0]) + bones[THIGH[1]].transform_point3(rig.hip[1]))
        * 0.5
}

/// The torso's bone (the spine up to the neck).
pub fn torso(bones: &[Affine3A; SLOTS]) -> Affine3A {
    bones[MAIN]
}

/// The whole body moved up by `dz` (m).
pub fn lift(bones: &mut [Affine3A; SLOTS], dz: f32) {
    shift(bones, Vec3::Z * dz);
}

/// The whole body moved by `by` (m, model frame).
pub fn shift(bones: &mut [Affine3A; SLOTS], by: Vec3) {
    let by = Affine3A::from_translation(by);
    for b in bones.iter_mut() {
        *b = by * *b;
    }
}

/// The way the hips face, over the floor.
pub fn hips_forward(bones: &[Affine3A; SLOTS]) -> Vec3 {
    let f = bones[HIP].transform_vector3(Vec3::Y);
    Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y)
}

/// The body above the hips bent forward by `by` (radians) from how it leans and turns now, or
/// from upright and square to the hips (`upright`: 0 … 1); the head is kept nearly level and
/// looks where it did.
pub fn bow(rig: &Rig, bones: &mut [Affine3A; SLOTS], by: f32, upright: f32) {
    if !by.is_finite() || !upright.is_finite() {
        return;
    }
    let fwd = hips_forward(bones);
    let right = fwd.cross(Vec3::Z);
    let rot = |b: &Affine3A| Quat::from_mat3a(&b.matrix3).normalize();
    let (leans, looks) = (rot(&bones[MAIN]), rot(&bones[HEAD]));
    let square = Quat::from_mat3(&glam::Mat3::from_cols(right, fwd, Vec3::Z));
    let to = Quat::from_axis_angle(right, -by) * leans.slerp(square, upright.clamp(0.0, 1.0));
    let turn = (to * leans.conjugate()).normalize();
    let at = bones[MAIN].transform_point3(rig.waist);
    let bend = about(at, turn);
    for b in [
        MAIN, HEAD, UPPER[0], UPPER[1], FORE[0], FORE[1], HAND[0], HAND[1],
    ] {
        bones[b] = bend * bones[b];
    }
    let neck = bones[HEAD].transform_point3(rig.head_pivot);
    let looks = Quat::from_axis_angle(right, -by * 0.25) * looks;
    let level = (looks * rot(&bones[HEAD]).conjugate()).normalize();
    bones[HEAD] = about(neck, level) * bones[HEAD];
}

/// Put the wrist of `side` on `target` (model frame): `amount` 0 leaves the pose, 1 holds.
pub fn hold_hand(rig: &Rig, bones: &mut [Affine3A; SLOTS], side: usize, target: Vec3, amount: f32) {
    let amount = if amount.is_finite() {
        amount.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if amount <= 1e-4 || !target.is_finite() || rig.upper_arm <= 0.0 || rig.forearm <= 0.0 {
        return;
    }
    let side = side.min(1);
    let sh = bones[UPPER[side]].transform_point3(rig.shoulder[side]);
    let old_el = bones[FORE[side]].transform_point3(rig.elbow[side]);
    let old_wr = bones[HAND[side]].transform_point3(rig.wrist[side]);
    let forward = {
        let f = bones[MAIN].transform_vector3(Vec3::Y);
        Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y)
    };
    let outward = forward.cross(Vec3::Z) * SIDE[side];
    // (elbows down, a little out and back, as anybody pushing or carrying holds them)
    let pole = (-Vec3::Z + outward * 0.5 - forward * 0.3).normalize();
    let goal = old_wr.lerp(target, amount);
    let (el, wr, _) = two_bone(sh, rig.upper_arm, rig.forearm, goal, pole);
    let rot = |b: &Affine3A| Quat::from_mat3a(&b.matrix3).normalize();
    let (old_upper, old_fore, old_hand) = (
        rot(&bones[UPPER[side]]),
        rot(&bones[FORE[side]]),
        rot(&bones[HAND[side]]),
    );
    let turn = |from: Vec3, to: Vec3| {
        Quat::from_rotation_arc(from.normalize_or(-Vec3::Z), to.normalize_or(-Vec3::Z))
    };
    let upper = (turn(old_el - sh, el - sh) * old_upper).normalize();
    let fore = (turn(old_wr - old_el, wr - el) * old_fore).normalize();
    let hand = (fore * old_fore.conjugate() * old_hand).normalize();
    let (upper, fore, hand) = (
        Mat3A::from_quat(upper),
        Mat3A::from_quat(fore),
        Mat3A::from_quat(hand),
    );
    if ![upper, fore, hand].iter().all(|m| m.is_finite()) {
        return;
    }
    bones[UPPER[side]] = joint_xf(rig.shoulder[side], sh, upper);
    bones[FORE[side]] = joint_xf(rig.elbow[side], el, fore);
    bones[HAND[side]] = joint_xf(rig.wrist[side], wr, hand);
}

/// The hand of `side` turned about its wrist: its fingers along `fingers`, its palm facing
/// `palm` as near as that leaves it.
pub fn turn_hand(rig: &Rig, bones: &mut [Affine3A; SLOTS], side: usize, fingers: Vec3, palm: Vec3) {
    let frame = |fingers: Vec3, palm: Vec3| {
        let y = fingers.try_normalize()?;
        let z = (palm - y * y.dot(palm)).try_normalize()?;
        Some(glam::Mat3::from_cols(y.cross(z), y, z))
    };
    let hand = bones[HAND[side]];
    // (the rest hand goes on from the forearm, its palm down)
    let now = frame(
        hand.transform_vector3(rig.wrist[side] - rig.elbow[side]),
        hand.transform_vector3(-Vec3::Z),
    );
    let (Some(now), Some(to)) = (now, frame(fingers, palm)) else {
        return;
    };
    let turn = Quat::from_mat3(&(to * now.transpose())).normalize();
    if turn.is_finite() {
        bones[HAND[side]] = about(wrist_at(rig, bones, side), turn) * hand;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> Rig {
        let def = Human {
            height: 1.77,
            seat_height: 0.82,
            links: vec![
                0.09, 0., 0.92, 0.09, -0.03, 0.53, 0.02, 1.17, 0.18, -0.05, 1.43, 0.44, -0.04,
                1.41, -0.02, 1.55, 0.69, -0.03, 1.43, 0.9, -0.03, 1.43,
            ],
            walk_param: [1.4, 80., 1., 1., 0.],
            ..Default::default()
        };
        Rig::measure(&def, &Joints::from_links(&def.links), &[])
    }

    #[test]
    fn the_hand_reaches_the_bar_and_the_arm_keeps_its_length() {
        let r = rig();
        for heading in [0f32, 40.0, -120.0] {
            let q = Quat::from_rotation_z(heading.to_radians());
            for side in 0..2 {
                let mut bones = [Affine3A::from_quat(q); SLOTS];
                // (within the arm's reach in front of its shoulder)
                let sh = bones[UPPER[side]].transform_point3(r.shoulder[side]);
                let x = if side == 0 { -0.2 } else { 0.2 };
                let reach = (r.upper_arm + r.forearm) * 0.9;
                let down = reach * 0.75;
                let target = q * Vec3::new(
                    x,
                    (reach * reach - down * down - (x - (q.inverse() * sh).x).powi(2))
                        .max(0.0)
                        .sqrt(),
                    (q.inverse() * sh).z - down,
                );
                hold_hand(&r, &mut bones, side, target, 1.0);
                let sh = bones[UPPER[side]].transform_point3(r.shoulder[side]);
                let el = bones[FORE[side]].transform_point3(r.elbow[side]);
                let wr = wrist_at(&r, &bones, side);
                assert!(
                    wr.distance(target) < 0.01,
                    "{heading} {side}: {wr} vs {target}"
                );
                assert!((sh.distance(el) - r.upper_arm).abs() < 1e-3);
                assert!((el.distance(wr) - r.forearm).abs() < 1e-3);
                // (the elbow below the shoulder and the hand, not up in the air)
                assert!(el.z < sh.z);
            }
        }
    }

    #[test]
    fn a_hand_turns_about_its_wrist() {
        let r = rig();
        for side in 0..2 {
            let mut bones = [Affine3A::from_rotation_z(0.7); SLOTS];
            let wrist = wrist_at(&r, &bones, side);
            let (fingers, palm) = (Vec3::new(0.3, 0.9, 0.1).normalize(), Vec3::X);
            turn_hand(&r, &mut bones, side, fingers, palm);
            assert!(wrist_at(&r, &bones, side).distance(wrist) < 1e-4);
            let hand = bones[HAND[side]];
            let along = hand.transform_vector3(r.wrist[side] - r.elbow[side]);
            assert!(along.normalize().dot(fingers) > 0.999);
            assert!(hand.transform_vector3(-Vec3::Z).dot(palm) > 0.9);
        }
    }

    #[test]
    fn nothing_held_leaves_the_pose() {
        let r = rig();
        let mut bones = [Affine3A::IDENTITY; SLOTS];
        hold_hand(&r, &mut bones, 1, Vec3::new(0.2, 0.4, 1.0), 0.0);
        hold_hand(&r, &mut bones, 1, Vec3::NAN, 1.0);
        assert!(bones.iter().all(|b| *b == Affine3A::IDENTITY));
    }

    #[test]
    fn lifting_moves_the_hips() {
        let r = rig();
        let mut bones = [Affine3A::IDENTITY; SLOTS];
        let before = hips_at(&r, &bones);
        lift(&mut bones, 0.1);
        assert!((hips_at(&r, &bones).z - before.z - 0.1).abs() < 1e-5);
    }
}
