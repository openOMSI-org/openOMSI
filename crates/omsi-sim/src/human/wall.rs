//! A seated person's arms kept on their side of the bus's wall.

use super::*;

/// Turn an arm that reaches past a wall back inside: the upper arm at the shoulder, until its
/// elbow is in front of the wall, and the forearm at the elbow, back to where the hand was.
/// `out` is the unit direction to the wall and `room` how far along it the arm's joints may
/// lie, both in the person's model frame. The original seated pose spreads the elbows; beside
/// a window they came out through the bodywork (#4979).
pub fn hold_arms_inside(bones: &mut [Affine3A; SLOTS], rig: &Rig, out: Vec3, room: f32) {
    let about = |at: Vec3, turn: Quat| {
        Affine3A::from_translation(at) * Affine3A::from_quat(turn) * Affine3A::from_translation(-at)
    };
    for side in 0..2 {
        let shoulder = bones[UPPER[side]].transform_point3(rig.shoulder[side]);
        let elbow = bones[UPPER[side]].transform_point3(rig.elbow[side]);
        let wrist = bones[FORE[side]].transform_point3(rig.wrist[side]);
        let (upper, fore) = (elbow - shoulder, wrist - elbow);
        if elbow.dot(out).max(wrist.dot(out)) <= room
            || upper.length_squared() < 1e-6
            || fore.length_squared() < 1e-6
        {
            continue;
        }
        // (a shoulder in the wall itself: the arm hangs a little inwards, not across the body)
        let len = upper.length();
        let along = upper
            .dot(out)
            .min((room - shoulder.dot(out)).max(-0.3 * len));
        let down = (upper - out * upper.dot(out)).normalize_or(-Vec3::Z);
        let bent = out * along + down * (len * len - along * along).max(0.0).sqrt();
        let hand = wrist - out * (wrist.dot(out) - room).max(0.0);
        let at = shoulder + bent;
        let turn = Quat::from_rotation_arc(upper / len, bent.normalize_or(down));
        let back =
            Quat::from_rotation_arc(fore.normalize(), (hand - at).normalize_or(fore.normalize()));
        bones[UPPER[side]] = about(shoulder, turn) * bones[UPPER[side]];
        bones[FORE[side]] =
            Affine3A::from_translation(at - elbow) * about(elbow, back) * bones[FORE[side]];
        let moved = bones[FORE[side]].transform_point3(rig.wrist[side]) - wrist;
        bones[HAND[side]] = Affine3A::from_translation(moved) * bones[HAND[side]];
    }
}
