//! The small movements of people who stand, sit and ride: the balance against the bus, the
//! ways of sitting, the drift of a body at rest - soft, and never out of bounds.
use super::*;
use crate::human::tests::rig;

const DT: f32 = 1.0 / 60.0;

fn rides(accel: Vec2, seat: bool) -> PoseInput<'static> {
    PoseInput {
        activity: if seat { Activity::Sit } else { Activity::Stand },
        seat: seat.then_some(Vec3::new(0.0, -0.25, 0.45)),
        sway: accel,
        hold: 0.0,
        ..Default::default()
    }
}

fn after(p: &mut Pose, r: &Rig, input: &PoseInput, secs: f32) -> Posed {
    for _ in 0..(secs / DT) as usize {
        p.advance(r, input, DT);
    }
    p.bones(r)
}

/// The bus brakes: a standing rider goes forwards with it, one sitting less, and both come
/// back; in a bend to the left they go to the right.
#[test]
fn riders_go_with_the_bus() {
    let r = rig();
    // (against the same person in a bus that stands still)
    let moved = |accel: Vec2, seat: bool| {
        let (mut p, mut q) = (Pose::new(5), Pose::new(5));
        let mut off = |sway: Vec2, secs: f32| {
            let a = after(&mut p, &r, &rides(sway, seat), secs).neck;
            a - after(&mut q, &r, &rides(Vec2::ZERO, seat), secs).neck
        };
        assert!(off(Vec2::ZERO, 3.0).length() < 1e-4);
        let pushed = off(accel, 1.0);
        let back = off(Vec2::ZERO, 2.0);
        assert!(back.length() < 0.01, "back at {back:?}");
        pushed
    };
    let stands = moved(Vec2::new(0.0, -2.0), false);
    let sits = moved(Vec2::new(0.0, -2.0), true);
    assert!(stands.y > 0.04 && stands.y < 0.2, "{stands:?}");
    assert!(sits.y > 0.01 && sits.y < stands.y, "{sits:?} {stands:?}");
    let bend = moved(Vec2::new(-2.0, 0.0), false);
    assert!(bend.x > 0.04 && bend.x < 0.2, "{bend:?}");
}

/// Emergency braking, and a figure posed four times a second: nobody swings up or lets the
/// feet go.
#[test]
fn the_balance_holds_at_any_frame_rate() {
    let r = rig();
    for dt in [0.004, DT, 0.1, 0.25] {
        let mut p = Pose::new(9);
        for i in 0..(20.0 / dt) as usize {
            let brakes = (i as f32 * dt) % 6.0 < 2.0;
            let sway = Vec2::new(0.0, if brakes { -6.0 } else { 1.0 });
            p.advance(&r, &rides(sway, false), dt);
            assert!(p.lean.length() < 7.0, "dt {dt}: lean {:?}", p.lean);
            let posed = p.bones(&r);
            assert!(posed.ok);
            for side in 0..2 {
                assert!(posed.leg_miss[side] < 0.03, "dt {dt}: the foot is let go");
            }
        }
    }
}

/// Every way of sitting: finite, both hands in front of the body, over the thighs or higher,
/// on their own side, each arm within its reach.
#[test]
fn every_way_of_sitting_keeps_the_hands_in_front() {
    let r = rig();
    for way in [
        Seated::Thighs,
        Seated::Clasped,
        Seated::Crossed,
        Seated::Phone,
    ] {
        for seed in 1..12 {
            let mut p = Pose::new(seed);
            (p.seated_from, p.seated_to, p.seated_t) = (way, way, 1e9);
            let posed = after(&mut p, &r, &rides(Vec2::ZERO, true), 4.0);
            assert!(posed.ok && posed.bones.iter().all(|b| b.is_finite()));
            let hips = (posed.hip[0] + posed.hip[1]) * 0.5;
            for (side, w) in posed.wrist.iter().enumerate() {
                let at = *w - hips;
                assert!(
                    at.y > 0.08 && at.y < 0.5,
                    "{way:?} {seed}: {side} at {at:?}"
                );
                assert!(
                    at.z > 0.04 && at.z < 0.5,
                    "{way:?} {seed}: {side} at {at:?}"
                );
                // (the hand of the phone comes to the middle)
                assert!(at.x * SIDE[side] > 0.0, "{way:?} {seed}: {side} at {at:?}");
            }
        }
    }
}

/// Nothing jumps from one frame to the next, over ten minutes of standing or sitting with
/// every change of the way they do it.
#[test]
fn a_body_at_rest_moves_softly() {
    let r = rig();
    for (seed, seat) in [(1, false), (2, true), (3, false), (4, true)] {
        let mut p = Pose::new(seed);
        let input = rides(Vec2::ZERO, seat);
        let mut last = after(&mut p, &r, &input, 4.0);
        let mut far = 0.0f32;
        let start = last.neck;
        for i in 0..600 * 60 {
            p.advance(&r, &input, DT);
            let now = p.bones(&r);
            for (a, b) in [
                (last.neck, now.neck),
                (last.wrist[0], now.wrist[0]),
                (last.wrist[1], now.wrist[1]),
                (last.knee[0], now.knee[0]),
            ] {
                let v = (b - a).length() / DT;
                assert!(v < 2.0, "seed {seed}, {} s: {v} m/s", i as f32 * DT);
            }
            far = far.max((now.neck - start).length());
            last = now;
        }
        assert!(far > 0.01, "seed {seed}: stands like a post");
        assert!(far < 0.2, "seed {seed}: {far}");
    }
}

/// The same way of sitting or standing for everybody would give a crowd away.
#[test]
fn seats_are_filled_with_different_people() {
    let ways: Vec<Seated> = (1..60).map(|s| Pose::new(s).seated_to).collect();
    for way in [
        Seated::Thighs,
        Seated::Clasped,
        Seated::Crossed,
        Seated::Phone,
    ] {
        assert!(ways.contains(&way), "{way:?}");
    }
}

/// Walking upright: the hips rise and fall by a few centimetres, the knee gives a little
/// under the load and no more, and the hips are not dropped onto the landing foot.
#[test]
fn people_walk_upright() {
    let r = rig();
    for speed in [0.7, 1.0, 1.35, 1.6] {
        for seed in 1..8 {
            let mut p = Pose::new(seed);
            let mut at = DVec3::ZERO;
            let (mut low, mut high, mut load) = (f32::MAX, f32::MIN, 0.0f32);
            let (mut z, mut v, mut jolt) = (0.0, 0.0, 0.0f32);
            for i in 0..600 {
                at.y += speed * DT as f64;
                let input = PoseInput {
                    activity: Activity::Walk,
                    origin: at,
                    velocity: DVec2::new(0.0, speed),
                    ..Default::default()
                };
                p.advance(&r, &input, DT);
                let posed = p.bones(&r);
                let now = (posed.hip[0].z + posed.hip[1].z) * 0.5;
                let v_now = (now - z) / DT;
                if i > 240 {
                    (low, high) = (low.min(now), high.max(now));
                    jolt = jolt.max((v_now - v).abs());
                    if (0.03..0.25).contains(&p.phase) {
                        load = load.max(posed.knee_flex[0]);
                    }
                }
                (z, v) = (now, v_now);
            }
            let who = format!("{speed} m/s, seed {seed}");
            assert!(high - low < 0.062, "{who}: the hips go {} m", high - low);
            assert!(load < 34.0, "{who}: the knee bends {load} under the load");
            assert!(jolt < 1.1, "{who}: the hips jolt by {jolt} m/s");
        }
    }
}
