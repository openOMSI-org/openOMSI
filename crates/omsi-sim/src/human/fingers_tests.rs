use super::*;
use crate::human::tests::{mesh_on, rig};

/// A right hand of boxes in `rig`'s rest pose: the palm, the fingers and a thumb.
fn hand_mesh(r: &Rig) -> HumanMesh {
    let x = (r.wrist[1] - r.elbow[1]).normalize();
    let out = (-Vec3::Z + x * x.z).normalize();
    let thumb = x.cross(out);
    let mut points = Vec::new();
    let mut point = |along: f32, off: f32, side: f32| {
        let at = r.wrist[1] + x * along + out * off + thumb * side;
        points.push(at);
    };
    for k in 0..=36 {
        for side in [-0.04, -0.015, 0.015, 0.04] {
            for off in [-0.008, 0.008] {
                point(0.18 * k as f32 / 36.0, off, side);
            }
        }
    }
    for k in 0..=10 {
        let t = k as f32 / 10.0;
        point(0.03 + 0.07 * t, 0.01, 0.03 + 0.05 * t);
    }
    mesh_on(HAND[1], points, Vec::new())
}

fn measured() -> (Rig, HumanMesh) {
    let mut r = rig();
    let m = hand_mesh(&r);
    r.hands[1] = Hand::measure(r.elbow[1], r.wrist[1], r.scale, 1, std::slice::from_ref(&m));
    assert!(r.hands[1].bends);
    (r, m)
}

/// How near the bent fingers' middle line comes to `c`.
fn nearest(hand: &Hand, bend: [f32; 3], c: Vec2) -> f32 {
    let (mut at, mut turned, mut least) = (hand.joints[0], 0.0, f32::MAX);
    for k in 0..3 {
        turned += bend[k];
        let bone = Vec2::from_angle(turned).rotate(hand.joints[k + 1] - hand.joints[k]);
        let t = ((c - at).dot(bone) / bone.length_squared()).clamp(0.0, 1.0);
        least = least.min((at + bone * t).distance(c));
        at += bone;
    }
    least
}

#[test]
fn the_fingers_lie_on_what_is_held_and_not_in_it() {
    let (r, _) = measured();
    let hand = &r.hands[1];
    for radius in [0.011, 0.02, 0.033, 0.037] {
        let hold = hand.bar(radius);
        let off = nearest(hand, hold.bend, hold.at) - radius - hand.half;
        assert!((-0.004..0.004).contains(&off), "{radius}: {off} m off");
        assert!(hold.at.y >= hand.palm + radius - 1e-4, "through the palm");
    }
    let phone = hand.slab(0.071, 0.009, None);
    assert!(phone.bend.iter().sum::<f32>() > 0.5, "round its far edge");
}

#[test]
fn a_hand_closes_and_opens_again() {
    let (r, mut m) = measured();
    split_hands(&mut m, &r);
    let on = |m: &HumanMesh, slot: usize| {
        let has = |i: &&Influence| (0..i.n as usize).any(|k| i.slot[k] as usize == slot);
        m.skin.iter().filter(has).count()
    };
    for slot in FINGERS[1].into_iter().chain([THUMB[1]]) {
        assert!(on(&m, slot) > 0, "slot {slot} has nothing of the mesh");
    }
    assert!(m.skin.iter().all(|i| is_hand(i, 1) && !is_hand(i, 0)));
    let light = |i: &Influence| i.weight[..i.n as usize].iter().any(|w| *w < 1e-3);
    assert!(!m.skin.iter().any(light), "a bone that moves nothing");
    // (all four weights, as the graphics card reads them)
    let sum = |i: &Influence| i.weight.iter().sum::<f32>();
    assert!(m.skin.iter().all(|i| (sum(i) - 1.0).abs() < 1e-4));
    assert!(
        m.skin
            .iter()
            .all(|i| i.weight[i.n as usize..].iter().all(|w| *w == 0.0))
    );
    let mut bones = [Affine3A::from_rotation_z(0.4); SLOTS];
    open_hands(&mut bones);
    let open = bones;
    close_hand(&r, &mut bones, 1, &r.hands[1].bar(0.02), 0.0);
    for (a, b) in open.iter().zip(&bones) {
        assert!(a.abs_diff_eq(*b, 1e-4), "closed by nothing");
    }
    close_hand(&r, &mut bones, 1, &r.hands[1].bar(0.02), 1.0);
    let tip = r.wrist[1] + r.hands[1].axes * r.hands[1].joints[3].extend(0.0);
    let far = |b: &[Affine3A; SLOTS]| b[FINGERS[1][2]].transform_point3(tip);
    let moved = far(&open).distance(far(&bones));
    assert!(moved > 0.05, "the tip moved {moved} m");
    assert!(bones[HAND[1]].abs_diff_eq(open[HAND[1]], 1e-6));
    assert!(bones.iter().all(|b| b.is_finite()));
}

#[test]
fn a_figure_without_hands_is_left_alone() {
    let r = rig();
    assert!(!r.hands[1].bends);
    let mut bones = [Affine3A::IDENTITY; SLOTS];
    close_hand(&r, &mut bones, 1, &r.hands[1].bar(0.02), 1.0);
    assert!(bones.iter().all(|b| *b == Affine3A::IDENTITY));
}
