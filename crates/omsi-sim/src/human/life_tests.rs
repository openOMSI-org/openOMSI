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

/// On a rough road, the bus rocking on its springs and shaking, riders keep their necks: the
/// trunk does not nod under the head (#5399).
#[test]
fn a_rough_road_does_not_nod_the_riders() {
    let r = rig();
    for seat in [false, true] {
        let (mut p, mut still) = (Pose::new(4), Pose::new(4));
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for i in 0..20 * 60 {
            let t = i as f32 * DT;
            let rocks = 0.35 * (TAU * 1.3 * t).sin() + 0.2 * (TAU * 4.0 * t).sin();
            p.advance(&r, &rides(Vec2::new(0.3 * rocks, rocks), seat), DT);
            still.advance(&r, &rides(Vec2::ZERO, seat), DT);
            let off = p.bones(&r).neck - still.bones(&r).neck;
            if t > 2.0 {
                (lo, hi) = (lo.min(off.y), hi.max(off.y));
            }
        }
        assert!(
            hi - lo < 0.004,
            "seat {seat}: the neck goes {:.4} m",
            hi - lo
        );
    }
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

/// A child of ten's rig.
fn child_rig() -> Rig {
    let k = 1.35 / 1.77;
    let def = Human {
        height: 1.35,
        seat_height: 0.82 * k,
        links: [
            0.09, 0.0, 0.92, 0.09, -0.03, 0.53, 0.02, 1.17, 0.18, -0.05, 1.43, 0.44, -0.04, 1.41,
            -0.02, 1.55, 0.69, -0.03, 1.43, 0.9, -0.03, 1.43,
        ]
        .iter()
        .map(|v| v * k)
        .collect(),
        walk_param: [1.0, 70.0, 0.7, 0.5, 0.0],
        ..Default::default()
    };
    Rig::measure(&def, &Joints::from_links(&def.links), &[])
}

const MAN: Manner = Manner {
    female: false,
    child: false,
};
const WOMAN: Manner = Manner {
    female: true,
    child: false,
};
const CHILD: Manner = Manner {
    female: false,
    child: true,
};

/// Men sit with the knees further apart than women, whose knees stay together; both stay
/// inside a seat's width, and their shoes and shins do not go through each other.
#[test]
fn men_and_women_sit_differently() {
    let r = rig();
    let knees = |manner: Manner| {
        let (mut sum, mut most) = (0.0f32, 0.0f32);
        for seed in 1..60 {
            let mut p = Pose::of(seed, manner);
            let posed = after(&mut p, &r, &rides(Vec2::ZERO, true), 2.0);
            assert!(posed.ok);
            let apart = posed.knee[1].x - posed.knee[0].x;
            let feet = posed.ankle[1] - posed.ankle[0];
            assert!(
                apart > 0.09,
                "{manner:?} {seed}: the knees are {apart} m apart"
            );
            assert!(
                feet.truncate().length() > 0.075,
                "{manner:?} {seed}: a foot in the other, {feet:?}"
            );
            for side in 0..2 {
                assert!(posed.sole[side].abs() < 0.02, "{}", posed.sole[side]);
                assert!(posed.leg_miss[side] < 0.01);
                most = most.max(posed.knee[side].x.abs());
            }
            sum += apart / 59.0;
        }
        assert!(most < 0.24, "{manner:?}: a knee {most} m to the side");
        sum
    };
    let (man, woman) = (knees(MAN), knees(WOMAN));
    assert!(man > woman + 0.1, "men {man}, women {woman}");
}

/// The legs of a child end over the floor of a grown-up's seat, and swing at times.
#[test]
fn a_child_dangles_its_feet() {
    let r = child_rig();
    let mut swung = 0;
    for seed in 1..12 {
        let mut p = Pose::of(seed, CHILD);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for _ in 0..60 * 30 {
            p.advance(&r, &rides(Vec2::ZERO, true), DT);
            let posed = p.bones(&r);
            assert!(posed.ok && posed.sole[0] > 0.05, "{}", posed.sole[0]);
            (low, high) = (low.min(posed.ankle[0].y), high.max(posed.ankle[0].y));
        }
        swung += (high - low > 0.06) as i32;
    }
    assert!(swung > 5, "{swung} of 11");
}

/// Sitting down and getting up again, the shoes stay on the floor.
#[test]
fn the_feet_stay_down_while_sitting_down() {
    let r = rig();
    for seed in 1..12 {
        for manner in [MAN, WOMAN] {
            let mut p = Pose::of(seed, manner);
            after(&mut p, &r, &rides(Vec2::ZERO, false), 3.0);
            for i in 0..60 * 7 {
                p.advance(&r, &rides(Vec2::ZERO, i < 240), DT);
                let posed = p.bones(&r);
                for side in 0..2 {
                    assert!(
                        posed.sole[side] < 0.06 && posed.sole[side] > -0.02,
                        "{manner:?} {seed}, frame {i}: a shoe at {}",
                        posed.sole[side]
                    );
                }
            }
        }
    }
}

/// Whoever stops lets the arms hang before crossing them or taking out a phone.
#[test]
fn the_arms_come_to_rest_before_they_do_anything() {
    let r = rig();
    let mut p = Pose::new(3);
    (p.idle_from, p.idle_to, p.idle_t) = (Idle::Crossed, Idle::Crossed, 1e9);
    let mut at = DVec3::ZERO;
    for _ in 0..120 {
        at.y += 1.2 * DT as f64;
        let input = PoseInput {
            activity: Activity::Walk,
            origin: at,
            velocity: DVec2::new(0.0, 1.2),
            ..Default::default()
        };
        p.advance(&r, &input, DT);
    }
    let stands = PoseInput {
        origin: at,
        ..Default::default()
    };
    let soon = after(&mut p, &r, &stands, 0.7);
    assert!(soon.wrist[1].z < 1.0, "{:?}", soon.wrist[1]);
    let later = after(&mut p, &r, &stands, 5.0);
    assert!(later.wrist[1].z > 1.1, "{:?}", later.wrist[1]);
}

/// On the footrest of a wheelchair both feet stand level, side by side, whoever sits in it
/// and however they would put their legs on a seat; the hands reach the push rims.
#[test]
fn a_wheelchair_user_has_the_feet_on_the_footrest() {
    let mut drive = super::carried::chair::Drive::default();
    for _ in 0..240 {
        drive.roll(0.8, 0.0, DT);
    }
    for (manner, r) in [(MAN, rig()), (WOMAN, rig()), (CHILD, child_rig())] {
        for seed in 1..12 {
            let mut p = Pose::of(seed, manner);
            let mut posed = after(&mut p, &r, &in_chair(&r), 2.0);
            let rest = super::carried::footrest();
            for side in 0..2 {
                assert!(
                    (posed.sole[side] - rest.y).abs() < 0.12,
                    "{manner:?} {seed}: a sole at {}",
                    posed.sole[side]
                );
                assert!((posed.ankle[side].x - r.hip[side].x).abs() < 0.03);
            }
            assert!((posed.sole[0] - posed.sole[1]).abs() < 1e-3);
            hold::bow(&r, &mut posed.bones, drive.bow(), 1.0);
            let hips = hold::hips_at(&r, &posed.bones);
            for side in 0..2 {
                let rim = hips.with_z(0.0) + Vec3::Y * 0.1 + drive.wrist(side);
                hold::hold_hand(&r, &mut posed.bones, side, rim, 1.0);
                let off = hold::wrist_at(&r, &posed.bones, side).distance(rim);
                if !manner.child {
                    assert!(off < 0.03, "{manner:?} {seed}: a hand {off} m off its rim");
                }
            }
        }
    }
}

fn in_chair(r: &Rig) -> PoseInput<'static> {
    let seat = crate::people::belongings::WHEELCHAIR_SEAT;
    PoseInput {
        activity: Activity::Sit,
        seat: Some(Vec3::Z * seat),
        seat_pelvis: Some(Vec3::new(0.0, 0.0, seat + super::carried::CHAIR_HIPS)),
        footrest: Some(super::carried::footrest()),
        ..rides(Vec2::ZERO, r.scale > 0.0)
    }
}

/// Whoever rides, the ball of each foot is on its pedal all the way round.
#[test]
fn the_feet_stay_on_the_pedals() {
    let rig = &rig();
    let mut pose = Pose::new(3);
    for step in 0..160 {
        let a = (step as f32 * 9.0).to_radians();
        let pedals = [1.0, -1.0].map(|s: f32| {
            Vec3::new(
                -0.14 * s,
                -0.1 + 0.146 * a.sin() * s,
                0.31 + 0.146 * a.cos() * s,
            )
        });
        let input = PoseInput {
            activity: Activity::Sit,
            frame: 1,
            seat: Some(Vec3::new(0.0, -0.3, 0.96)),
            seat_pelvis: Some(Vec3::new(0.0, -0.3, 0.96)),
            pedals: Some(pedals),
            ..Default::default()
        };
        pose.advance(rig, &input, 1.0 / 30.0);
        if step < 60 {
            continue;
        }
        let posed = pose.bones(rig);
        for side in 0..2 {
            let ball = rig.ball_joint(side) - Vec3::Z * rig.ball_h;
            let at = posed.bones[FOOT[side]].transform_point3(ball);
            let off = (at - pedals[side]).length();
            assert!(off < 0.03, "{off} m off, {:.0} deg", a.to_degrees());
            assert!(posed.knee[side].z > posed.ankle[side].z);
        }
    }
}
