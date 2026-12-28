//! A person losing their balance, going down to the floor and getting up again, over
//! whichever pose they had: key poses joined smoothly, the limbs by two-bone IK.

use super::*;

/// How far through a fall somebody is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tumble {
    /// 0 … 1 going down, … 2 on the floor, … 3 getting up.
    pub at: f32,
    /// How far the body turns meanwhile (degrees, clockwise).
    pub turn: f32,
    /// Onto the back rather than onto the hands and knees.
    pub back: bool,
    /// The left foot takes the step that does not save them.
    pub left: bool,
}

/// Lengths are those of a body whose hips are this high (m).
const HIPS: f32 = 0.92;
/// Half as thick as a knee is (m).
const KNEE: f32 = 0.055;
const N: usize = 17;
/// Hips y, z; pitch of hips, trunk and head (degrees, forward); the leading and the other
/// ankle's y, z and foot pitch (toes up); the leading and the other wrist's x (outwards), y, z.
type Key = (f32, [f32; N]);

#[rustfmt::skip]
const FORWARD: [Key; 11] = [
    (0.00, [ 0.00, 0.91,  0.,  3.,  0.,  0.00, 0.08,    0.,  0.00, 0.08,    0., 0.28, 0.05, 0.93, 0.28, 0.05, 0.93]),
    (0.18, [ 0.10, 0.87,  8., 24., 10.,  0.22, 0.16,    5.,  0.00, 0.09,  -20., 0.40, 0.42, 1.15, 0.50, 0.15, 1.20]),
    (0.38, [ 0.28, 0.72, 20., 42., 15.,  0.40, 0.08,    0., -0.02, 0.13,  -45., 0.28, 0.88, 0.88, 0.32, 0.80, 0.95]),
    (0.60, [ 0.28, 0.46, 32., 58., 25., -0.10, 0.10, -100., -0.16, 0.10, -110., 0.26, 0.96, 0.33, 0.28, 0.92, 0.36]),
    (0.82, [ 0.28, 0.20, 74., 80., 48., -0.52, 0.10, -160., -0.44, 0.32, -165., 0.30, 0.98, 0.05, 0.34, 0.92, 0.05]),
    (1.00, [ 0.28, 0.14, 84., 85., 66., -0.55, 0.08, -168., -0.52, 0.10, -168., 0.30, 0.96, 0.04, 0.34, 0.90, 0.04]),
    (1.70, [ 0.28, 0.14, 84., 82., 50., -0.55, 0.08, -168., -0.52, 0.09, -168., 0.29, 0.80, 0.04, 0.32, 0.76, 0.04]),
    (2.00, [ 0.26, 0.15, 82., 76., 38., -0.55, 0.08, -165., -0.52, 0.08, -165., 0.27, 0.64, 0.04, 0.29, 0.62, 0.04]),
    (2.32, [-0.10, 0.44, 70., 80., 45., -0.50, 0.09, -120., -0.55, 0.09, -165., 0.22, 0.50, 0.05, 0.23, 0.50, 0.05]),
    (2.60, [-0.15, 0.50, 20., 40., 15.,  0.06, 0.08,    0., -0.54, 0.16,  -75., 0.12, 0.17, 0.56, 0.28, 0.25, 0.60]),
    (2.84, [-0.03, 0.80, 14., 24.,  8.,  0.03, 0.08,    0., -0.16, 0.16,  -35., 0.22, 0.13, 0.80, 0.28, 0.12, 0.86]),
];
#[rustfmt::skip]
const BACKWARD: [Key; 11] = [
    (0.00, [ 0.00, 0.91,  0.,   3.,  0.,  0.00, 0.08,  0.,  0.00, 0.08,  0., 0.28,  0.05, 0.93, 0.28,  0.05, 0.93]),
    (0.18, [-0.10, 0.87, -5., -14.,  5., -0.24, 0.15, -8.,  0.02, 0.08, 14., 0.38,  0.30, 1.30, 0.52,  0.12, 1.25]),
    (0.38, [-0.28, 0.66, -8.,   6., 12., -0.30, 0.08,  0.,  0.08, 0.08, 16., 0.42,  0.08, 1.02, 0.46, -0.05, 0.98]),
    (0.60, [-0.45, 0.15,-25., -40.,  2., -0.02, 0.10,  8.,  0.20, 0.16, 28., 0.28, -0.90, 0.08, 0.32, -0.86, 0.08]),
    (0.80, [-0.46, 0.13,-45., -72.,-30.,  0.10, 0.13, 20.,  0.30, 0.20, 35., 0.27, -0.74, 0.05, 0.31, -0.72, 0.05]),
    (1.00, [-0.46, 0.13,-42., -66.,-28.,  0.06, 0.08,  0.,  0.30, 0.08, 25., 0.27, -0.72, 0.05, 0.31, -0.70, 0.05]),
    (1.70, [-0.46, 0.13,-40., -60.,-10.,  0.06, 0.08,  0.,  0.28, 0.08, 22., 0.27, -0.72, 0.05, 0.31, -0.70, 0.05]),
    (2.00, [-0.46, 0.13,-34., -46.,  0.,  0.04, 0.08,  0.,  0.20, 0.08, 14., 0.27, -0.84, 0.05, 0.31, -0.82, 0.05]),
    (2.34, [-0.40, 0.15,  0.,  22., 10.,  0.00, 0.08,  0.,  0.05, 0.08,  0., 0.20,  0.00, 0.50, 0.22,  0.00, 0.50]),
    (2.62, [-0.20, 0.42, 32.,  52., 18.,  0.00, 0.08,  0.,  0.02, 0.08,  0., 0.17,  0.27, 0.50, 0.19,  0.27, 0.50]),
    (2.85, [-0.06, 0.76, 18.,  30.,  8.,  0.00, 0.08,  0.,  0.00, 0.08,  0., 0.20,  0.16, 0.74, 0.22,  0.16, 0.74]),
];

/// The keys at `at`: a cubic through them that never swings past one.
fn sample(keys: &[Key], at: f32) -> [f32; N] {
    let last = (3.0, keys[0].1);
    let key = |i: usize| if i < keys.len() { keys[i] } else { last };
    let i = (0..keys.len()).rfind(|&i| keys[i].0 <= at).unwrap_or(0);
    let (a, b) = (key(i), key(i + 1));
    let (before, after) = (key(i.saturating_sub(1)), key(i + 2));
    let h = b.0 - a.0;
    let u = ((at - a.0) / h).clamp(0.0, 1.0);
    std::array::from_fn(|c| {
        let slope = |p: &Key, q: &Key| (q.1[c] - p.1[c]) / (q.0 - p.0).max(1e-3);
        let tangent = |s: f32, t: f32| {
            if s * t <= 0.0 {
                0.0
            } else {
                2.0 * s * t / (s + t)
            }
        };
        let s = slope(&a, &b);
        let (m0, m1) = (
            tangent(slope(&before, &a), s),
            tangent(s, slope(&b, &after)),
        );
        let (u2, u3) = (u * u, u * u * u);
        a.1[c] * (2.0 * u3 - 3.0 * u2 + 1.0)
            + m0 * h * (u3 - 2.0 * u2 + u)
            + b.1[c] * (3.0 * u2 - 2.0 * u3)
            + m1 * h * (u3 - u2)
    })
}

/// `bones` as somebody in the middle of the fall `f` has them.
pub fn tumble(rig: &Rig, bones: &mut [Affine3A; SLOTS], f: &Tumble) {
    let weight = smoothstep(0.0, 0.14, f.at) * (1.0 - smoothstep(2.72, 3.0, f.at));
    if weight.is_nan() || weight <= 0.0 {
        return;
    }
    let fallen = fallen_bones(rig, f);
    if !fallen.iter().all(|b| b.is_finite()) {
        return;
    }
    let mut rest = [Vec3::ZERO; SLOTS];
    (rest[HIP], rest[MAIN], rest[HEAD]) = (rig.pelvis, rig.waist, rig.head_pivot);
    for side in 0..2 {
        rest[THIGH[side]] = rig.hip[side];
        rest[SHIN[side]] = rig.knee[side];
        rest[FOOT[side]] = rig.ankle[side];
        rest[TOE[side]] = rig.ball_joint(side);
        rest[UPPER[side]] = rig.shoulder[side];
        rest[FORE[side]] = rig.elbow[side];
        rest[HAND[side]] = rig.wrist[side];
    }
    for ((bone, to), rest) in bones.iter_mut().zip(&fallen).zip(rest) {
        let rot = |b: &Affine3A| Quat::from_mat3a(&b.matrix3).normalize();
        let at = bone
            .transform_point3(rest)
            .lerp(to.transform_point3(rest), weight);
        *bone = joint_xf(rest, at, Mat3A::from_quat(rot(bone).slerp(rot(to), weight)));
    }
}

fn fallen_bones(rig: &Rig, f: &Tumble) -> [Affine3A; SLOTS] {
    let k = sample(if f.back { &BACKWARD } else { &FORWARD }, f.at);
    let size = rig.pelvis.z / HIPS;
    let turned = smoothstep(0.0, 0.5, f.at) * (1.0 - smoothstep(2.4, 2.9, f.at));
    let yaw = yaw_quat(f.turn * turned);
    let pitch = |deg: f32| yaw * Quat::from_rotation_x(-deg.to_radians());
    let place = |x: f32, y: f32, z: f32| yaw * (Vec3::new(x, y, z) * size);

    let mut out = [Affine3A::IDENTITY; SLOTS];
    let (hips, trunk) = (pitch(k[2]), pitch(k[3]));
    let legs = [0, 1].map(|side| {
        let leg = &k[if (side == 0) != f.left { 8 } else { 5 }..][..3];
        let foot = yaw * Quat::from_rotation_x(leg[2].to_radians());
        // (on the ball of the foot the toes stay flat; stretched out behind, they do not)
        let bend = (-leg[2]).clamp(0.0, 55.0) * (1.0 - smoothstep(80.0, 115.0, -leg[2]));
        let mut ankle = place(0.0, leg[0], leg[1]) + yaw * Vec3::X * rig.hip[side].x;
        let tip = if bend > 1.0 { rig.ball } else { rig.toe };
        let lowest = [rig.heel, tip]
            .map(|y| (foot * Vec3::new(0.0, y, -rig.ankle_h)).z)
            .into_iter()
            .fold(-0.06 * size, f32::min);
        ankle.z = ankle.z.max(-lowest);
        (ankle, foot, bend)
    });
    let bent =
        |hip: Vec3, side: usize| two_bone(hip, rig.thigh, rig.shin, legs[side].0, hips * Vec3::Y);
    let mut at = place(0.0, k[0], k[1]);
    // (the hips no lower than the knees under them allow)
    for _ in 0..3 {
        let low = [0, 1].map(|side| bent(at + hips * (rig.hip[side] - rig.pelvis), side).0.z);
        at.z += (KNEE * size - low[0].min(low[1])).max(0.0);
    }
    out[HIP] = joint_xf(rig.pelvis, at, Mat3A::from_quat(hips));
    let waist = out[HIP].transform_point3(rig.waist);
    out[MAIN] = joint_xf(rig.waist, waist, Mat3A::from_quat(trunk));
    let neck = out[MAIN].transform_point3(rig.head_pivot);
    out[HEAD] = joint_xf(rig.head_pivot, neck, Mat3A::from_quat(pitch(k[4])));

    for side in 0..2 {
        let (s, other) = (SIDE[side], (side == 0) != f.left);
        let (_, foot, bend) = legs[side];
        let hip = out[HIP].transform_point3(rig.hip[side]);
        let (knee, ankle, hinge) = bent(hip, side);
        let turn = |from: Vec3, to: Vec3| bone_rot(from, Vec3::X, to, hinge);
        let thigh = turn(rig.knee[side] - rig.hip[side], knee - hip);
        let shin = turn(rig.ankle[side] - rig.knee[side], ankle - knee);
        out[THIGH[side]] = joint_xf(rig.hip[side], hip, thigh);
        out[SHIN[side]] = joint_xf(rig.knee[side], knee, shin);
        out[FOOT[side]] = joint_xf(rig.ankle[side], ankle, Mat3A::from_quat(foot));
        let ball = out[FOOT[side]].transform_point3(rig.ball_joint(side));
        let toes = Mat3A::from_quat(foot * Quat::from_rotation_x(bend.to_radians()));
        out[TOE[side]] = joint_xf(rig.ball_joint(side), ball, toes);

        let arm = &k[if other { 14 } else { 11 }..][..3];
        let shoulder = out[MAIN].transform_point3(rig.shoulder[side]);
        let pole = trunk * Vec3::new(s * 0.7, -0.6, -0.2);
        let (elbow, wrist, _) = two_bone(
            shoulder,
            rig.upper_arm,
            rig.forearm,
            place(s * arm[0], arm[1], arm[2]),
            pole,
        );
        let (a0, c0) = (
            rig.elbow[side] - rig.shoulder[side],
            rig.wrist[side] - rig.elbow[side],
        );
        let (a1, c1) = (elbow - shoulder, wrist - elbow);
        let (front, front_fore) =
            bones::elbow_fronts(a1.normalize_or(-Vec3::Z), c1.normalize_or(-Vec3::Z), pole);
        let fore = bone_rot(c0, Vec3::Y, c1, front_fore);
        // (the palm flat on the floor it leans on)
        let ahead = c1.with_z(0.0).normalize_or(yaw * Vec3::Y);
        let flat = bone_rot(c0, -Vec3::Z, ahead, -Vec3::Z);
        let leans = 1.0 - smoothstep(0.08, 0.25, wrist.z / size);
        let hand = Quat::from_mat3a(&fore).slerp(Quat::from_mat3a(&flat), leans);
        out[UPPER[side]] = joint_xf(
            rig.shoulder[side],
            shoulder,
            bone_rot(a0, Vec3::Y, a1, front),
        );
        out[FORE[side]] = joint_xf(rig.elbow[side], elbow, fore);
        out[HAND[side]] = joint_xf(rig.wrist[side], wrist, Mat3A::from_quat(hand));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::rig;
    use super::*;

    fn every(mut check: impl FnMut(&Tumble, &[Affine3A; SLOTS])) {
        let r = rig();
        for (back, left, turn) in [
            (false, false, 0.0),
            (false, true, 60.0),
            (true, false, -40.0),
        ] {
            for i in 0..=300 {
                let f = Tumble {
                    at: i as f32 * 0.01,
                    turn,
                    back,
                    left,
                };
                let mut bones = Pose::of(3, Manner::default()).bones(&r).bones;
                tumble(&r, &mut bones, &f);
                check(&f, &bones);
            }
        }
    }

    #[test]
    fn nothing_goes_through_the_floor_and_nothing_jumps() {
        let r = rig();
        let mut last: Option<[Vec3; 9]> = None;
        let mut wrong = Vec::new();
        every(|f, b| {
            let at = |slot: usize, rest: Vec3| b[slot].transform_point3(rest);
            let joints = [
                at(HEAD, r.head_pivot),
                at(SHIN[0], r.knee[0]),
                at(SHIN[1], r.knee[1]),
                at(FOOT[0], r.ankle[0]),
                at(FOOT[1], r.ankle[1]),
                at(FORE[0], r.elbow[0]),
                at(FORE[1], r.elbow[1]),
                at(HAND[0], r.wrist[0]),
                at(HAND[1], r.wrist[1]),
            ];
            for (i, j) in joints.iter().enumerate() {
                if j.z < 0.025 {
                    wrong.push(format!("joint {i} at {j} in {f:?}"));
                }
            }
            if let Some(last) = last.filter(|_| f.at > 0.0) {
                for (i, (a, b)) in last.iter().zip(&joints).enumerate() {
                    if a.distance(*b) > 0.09 {
                        wrong.push(format!("joint {i}: {a} to {b} in {f:?}"));
                    }
                }
            }
            last = Some(joints);
        });
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn they_end_on_the_floor_and_then_as_they_stood() {
        let r = rig();
        every(|f, b| {
            let head = b[HEAD].transform_point3(r.head_pivot).z;
            if (1.0..1.7).contains(&f.at) {
                assert!(head < 0.5, "{head} in {f:?}");
            }
            if f.at == 0.0 || f.at == 3.0 {
                let stood = Pose::of(3, Manner::default()).bones(&r).bones;
                assert_eq!(*b, stood);
            }
        });
    }
}
