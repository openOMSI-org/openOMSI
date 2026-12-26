use super::*;
use crate::human::tests::rig;

const DT: f32 = 1.0 / 60.0;

fn stand() -> PoseInput<'static> {
    PoseInput::default()
}

fn walk(at: &mut DVec3, speed: f64) -> PoseInput<'static> {
    at.y += speed * DT as f64;
    PoseInput {
        activity: Activity::Walk,
        origin: *at,
        velocity: DVec2::new(0.0, speed),
        phone_walking: true,
        ..Default::default()
    }
}

fn in_way(w: Idle, input: &PoseInput) -> Posed {
    let r = rig();
    let mut p = Pose::new(3);
    (p.idle_from, p.idle_to, p.idle_t) = (w, w, 1e9);
    for _ in 0..120 {
        p.advance(&r, input, DT);
    }
    p.bones(&r)
}

/// The phone at the ear, the hand at the chin and in the hair, both hands at the straps.
#[test]
fn the_new_ways_put_the_hands_where_they_should_be() {
    let r = rig();
    let head = |p: &Posed| p.bones[HEAD].transform_point3(r.head_pivot + Vec3::Z * 0.1);
    let hand = |p: &Posed, side: usize| {
        let b = &p.bones[HAND[side]];
        let on = r.wrist[side] + (r.wrist[side] - r.elbow[side]).normalize() * 0.1;
        b.transform_point3(on)
    };
    for (way, far) in [(Idle::Call, 0.2), (Idle::Chin, 0.24), (Idle::Hair, 0.2)] {
        let p = in_way(way, &stand());
        let d = hand(&p, 1).distance(head(&p));
        assert!((0.05..far).contains(&d), "{way:?}: {d} m from the head");
    }
    let p = in_way(Idle::Straps, &stand());
    for (side, s) in SIDE.into_iter().enumerate() {
        let w = p.wrist[side];
        assert!(
            w.x * s > 0.05 && w.y > 0.08 && w.z > r.hip[0].z + 0.15,
            "{w}"
        );
    }
}

/// With something in the right hand it is not at the ear, on a phone or behind the back;
/// with both full, the arms hang.
#[test]
fn full_hands_do_nothing_else() {
    let r = rig();
    for (busy, seated) in [
        ([false, true], false),
        ([true; 2], false),
        ([false, true], true),
    ] {
        for seed in 0..12 {
            let mut p = Pose::new(seed);
            let input = PoseInput {
                busy,
                activity: if seated {
                    Activity::Sit
                } else {
                    Activity::Stand
                },
                seat: seated.then_some(Vec3::new(0.0, -0.25, 0.45)),
                ..stand()
            };
            for i in 0..60 * 120 {
                p.advance(&r, &input, DT);
                if i > 60 * 6 {
                    assert!(p.phone()[0].max(p.phone()[1]) < 1e-3, "seed {seed}");
                    assert!(seated || p.stands_so(p.idle_to, busy), "{:?}", p.idle_to);
                    assert!(
                        !seated || Pose::sits_so(p.seated_to, busy),
                        "{:?}",
                        p.seated_to
                    );
                }
            }
        }
    }
}

/// Some look at their phone as they walk, most let the arms swing; nobody does it running,
/// and no player's figure at all.
#[test]
fn a_few_walk_with_their_phone() {
    let r = rig();
    let share = |speed: f64, phone_walking: bool| {
        let mut with = 0;
        for seed in 0..60 {
            let (mut p, mut at) = (Pose::new(seed), DVec3::ZERO);
            (p.idle_from, p.idle_to) = (Idle::Hang, Idle::Hang);
            p.idle_t = 1.0;
            for _ in 0..60 * 8 {
                let input = PoseInput {
                    phone_walking,
                    ..walk(&mut at, speed)
                };
                p.advance(&r, &input, DT);
            }
            with += (p.phone()[0].max(p.phone()[1]) > 0.9) as u32;
        }
        with
    };
    let walking = share(1.3, true);
    assert!((4..22).contains(&walking), "{walking} of 60");
    assert_eq!(share(3.2, true), 0);
    assert_eq!(share(1.3, false), 0);
}

/// The hand stays on the seat's back while the bus throws its rider about, and lets go.
#[test]
fn a_standing_rider_holds_on() {
    let r = rig();
    let handle = Vec3::new(0.3, 0.25, 1.15);
    let rail = rail_for(&r, [false; 2], [handle].into_iter());
    assert_eq!(rail.map(|x| x.0), Some(1));
    assert_eq!(rail_for(&r, [false, true], [handle].into_iter()), None);
    for far in [Vec3::new(0.3, 1.1, 1.1), Vec3::new(0.1, -0.6, 1.1)] {
        assert_eq!(rail_for(&r, [false; 2], [far].into_iter()), None);
    }
    let mut p = Pose::new(3);
    let mut input = PoseInput {
        hold: 1.0,
        rail,
        ..stand()
    };
    for i in 0..60 * 20 {
        let t = i as f32 * DT;
        input.sway = Vec2::new(1.5 * (t * 1.7).sin(), 2.0 * (t * 0.9).cos());
        p.advance(&r, &input, DT);
        let off = p.bones(&r).wrist[1].distance(handle);
        assert!(t < 2.0 || off < 0.03, "{off} m off at {t} s");
    }
    (input.rail, input.hold) = (None, 0.0);
    for _ in 0..120 {
        p.advance(&r, &input, DT);
    }
    assert!(p.rail_target(1).is_none());
}

/// Whatever comes - a bag taken up, setting off, sitting down, holding on - the hands move
/// there, they do not jump.
#[test]
fn the_hands_never_jump() {
    let r = rig();
    for seed in 0..24u32 {
        let (mut p, mut at) = (Pose::new(seed), DVec3::ZERO);
        let mut last: Option<[Vec3; 2]> = None;
        for i in 0..60 * 90 {
            let part = (i / 200 + seed as usize) % 9;
            let mut input = match part {
                0 | 1 | 4 => walk(&mut at, 1.3),
                3 => PoseInput {
                    activity: Activity::Sit,
                    seat: Some(Vec3::new(0.0, -0.25, 0.45)),
                    origin: at,
                    ..stand()
                },
                6 => PoseInput {
                    origin: at,
                    hold: 1.0,
                    rail: Some((
                        seed as usize % 2,
                        Vec3::new(SIDE[seed as usize % 2] * 0.3, 0.25, 1.15),
                    )),
                    ..stand()
                },
                _ => PoseInput {
                    origin: at,
                    ..stand()
                },
            };
            input.busy = [[false; 2], [true, false], [false, true]][(i / 330) % 3];
            input.pack = [Pack::None, Pack::Back][(i / 700) % 2];
            p.advance(&r, &input, DT);
            let posed = p.bones(&r);
            assert!(posed.ok);
            // (seen from the shoulders: the whole body moves as well)
            let now = [0, 1]
                .map(|s| posed.wrist[s] - posed.bones[UPPER[s]].transform_point3(r.shoulder[s]));
            if let Some(before) = last {
                for s in 0..2 {
                    let step = now[s].distance(before[s]);
                    assert!(
                        step < 0.075,
                        "seed {seed}, {i}: hand {s} {step} m in a frame, {:?} to {:?}, part {part}",
                        p.idle_from,
                        p.idle_to
                    );
                }
            }
            last = Some(now);
        }
    }
}
