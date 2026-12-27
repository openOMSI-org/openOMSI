//! Another player's bus as it is drawn over a network that is late and loses, compared each
//! frame with where the bus really was.

use super::*;
use std::time::Duration;

/// The way from their game to ours: how long it takes at least (s), how much longer at
/// worst, the share of the states it loses and of those at which it stalls for `STALL`
/// (all that is on its way comes at once after), then their frames a second and ours.
#[derive(Clone, Copy)]
pub(super) struct Link {
    pub takes: f64,
    pub late: f64,
    pub lost: f64,
    pub stalls: f64,
    pub their_fps: f64,
    pub fps: f64,
}

const STALL: f64 = 0.15;

/// What was drawn: how far in the past on average (s), a frame's worst step beside the bus's
/// own (m, degrees of heading), the farthest off its path (m), its pace along it (1: as driven).
#[derive(Debug)]
pub(super) struct Drawn {
    pub behind: f64,
    pub jump: f64,
    pub turn: f64,
    pub off: f64,
    pub pace: [f64; 2],
}

const SENT_EVERY: f64 = 0.05;

/// The bus at `t` (s, their clock): x, y, z (m), heading (degrees) and speed (m/s). It lies
/// `AXLE` ahead of its rear axle, so in a bend it does not go where it points.
struct Road(Vec<[f64; 5]>);

const AXLE: f64 = 3.0;

impl Road {
    fn new(seconds: f64) -> Self {
        let (mut x, mut y, mut heading, mut way) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let points = (0..(seconds * 1000.0) as usize)
            .map(|ms| {
                let t = ms as f64 / 1000.0;
                let speed = 10.0 + 4.0 * (0.37 * t).sin();
                heading += 12.0 * (0.8 * t).sin() * 0.001;
                let (sin, cos) = heading.to_radians().sin_cos();
                x += sin * speed * 0.001;
                y += cos * speed * 0.001;
                way += speed * 0.001;
                let z = 0.05 * way + 0.3 * (way / 15.0).sin();
                [x + sin * AXLE, y + cos * AXLE, z, heading, speed]
            })
            .collect();
        Road(points)
    }

    fn at(&self, t: f64) -> [f64; 5] {
        let k = (t * 1000.0).clamp(0.0, (self.0.len() - 2) as f64);
        let (a, b, f) = (self.0[k as usize], self.0[k as usize + 1], k.fract());
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f)
    }

    fn place(&self, t: f64) -> [f64; 3] {
        let [x, y, z, ..] = self.at(t);
        [x, y, z]
    }
}

fn less(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn drive(link: Link, min_delay: f64) -> Drawn {
    let seconds = 40.0;
    let road = Road::new(seconds + 1.0);
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    // (when each state leaves, and when it comes: their clock runs 100 s behind ours)
    let ahead = 100.0;
    // (a game sends with the first of its frames a twentieth of a second after the last)
    let (mut waited, mut stalled) = (0.0, 0.0f64);
    let mut coming: Vec<(f64, f64)> = (1..(seconds * link.their_fps) as usize)
        .map(|frame| frame as f64 / link.their_fps)
        .filter(|_| {
            waited += 1.0 / link.their_fps;
            let due = waited + 1.0e-4 >= SENT_EVERY;
            if due {
                waited = (waited - SENT_EVERY).clamp(0.0, SENT_EVERY);
            }
            due
        })
        .filter_map(|sent| {
            let (late, lost, stall) = (random(), random(), random());
            let comes = sent + ahead + link.takes;
            if stall < link.stalls {
                stalled = comes + STALL;
            }
            (lost >= link.lost).then_some(((comes + link.late * late).max(stalled), sent))
        })
        .collect();
    coming.sort_by(|a, b| a.0.total_cmp(&b.0));
    let base = Instant::now();
    let mut track = PoseTrack {
        min_delay,
        ..Default::default()
    };
    let mut drawn = Drawn {
        behind: 0.0,
        jump: 0.0,
        turn: 0.0,
        off: 0.0,
        pace: [1.0; 2],
    };
    let (mut next, mut last, mut frames) = (0, None::<([f64; 3], f64, f64)>, 0u32);
    let frame = 1.0 / link.fps;
    let mut now = ahead;
    while now < ahead + seconds - 1.0 {
        now += frame;
        let at = base + Duration::from_secs_f64(now);
        let mut history = std::collections::VecDeque::new();
        while next < coming.len() && coming[next].0 <= now {
            let [x, y, z, heading, speed] = road.at(coming[next].1);
            history.push_back((
                at,
                Pose {
                    sent_ms: (coming[next].1 * 1000.0).round() as u32,
                    x,
                    y,
                    z,
                    heading: heading as f32,
                    speed_kmh: (speed * 3.6) as f32,
                    ..Default::default()
                },
            ));
            next += 1;
        }
        track.take_at(&history, now, at);
        let Some(pose) = track.interpolated_at(now) else {
            continue;
        };
        let place = [pose.x, pose.y, pose.z];
        // (the moment of theirs that lies nearest to what is drawn)
        let theirs = now - ahead - link.takes;
        let far = |t: f64| {
            let off = less(road.place(t), place);
            dot(off, off).sqrt()
        };
        let mut when = theirs;
        for ms in 0..700 {
            let t = theirs - ms as f64 / 1000.0;
            if far(t) < far(when) {
                when = t;
            }
        }
        // (and between two of those milliseconds: along the bus's way there)
        let way = less(road.place(when + 0.001), road.place(when));
        when += dot(less(place, road.place(when)), way) / dot(way, way) * 0.001;
        // (the first seconds settle the clocks)
        if now > ahead + 5.0 {
            if let Some((before, heading, then)) = last {
                let step = less(
                    less(place, before),
                    less(road.place(when), road.place(then)),
                );
                drawn.jump = drawn.jump.max(dot(step, step).sqrt());
                let turned = pose.heading as f64 - heading - (road.at(when)[3] - road.at(then)[3]);
                drawn.turn = drawn
                    .turn
                    .max(((turned + 540.0).rem_euclid(360.0) - 180.0).abs());
                let pace = (when - then) / frame;
                drawn.pace = [drawn.pace[0].min(pace), drawn.pace[1].max(pace)];
            }
            drawn.behind += theirs - when;
            drawn.off = drawn.off.max(far(when));
            frames += 1;
        }
        last = Some((place, pose.heading as f64, when));
    }
    drawn.behind /= frames as f64;
    drawn
}

/// The links measured: their name, then `Link`'s way without the frames.
const LINKS: [(&str, [f64; 4]); 6] = [
    ("clean", [0.02, 0.002, 0.0, 0.0]),
    ("internet", [0.04, 0.010, 0.002, 0.0]),
    ("wifi", [0.03, 0.030, 0.01, 0.0]),
    ("stalls", [0.03, 0.008, 0.002, 0.02]),
    ("mobile", [0.06, 0.080, 0.03, 0.01]),
    ("bad", [0.08, 0.150, 0.08, 0.02]),
];
/// Their frames a second and ours.
const FRAMES: [[f64; 2]; 4] = [[60.0, 144.0], [60.0, 60.0], [45.0, 60.0], [30.0, 30.0]];

fn over(way: [f64; 4], frames: [f64; 2]) -> Drawn {
    let [takes, late, lost, stalls] = way;
    let link = Link {
        takes,
        late,
        lost,
        stalls,
        their_fps: frames[0],
        fps: frames[1],
    };
    drive(link, 0.22)
}

#[test]
fn over_a_good_link_a_bus_is_drawn_less_than_a_tenth_of_a_second_back() {
    // (two states and their spare back whatever the way: 0.13 s here, 0.17 s at 30 frames)
    for (name, way) in &LINKS[..2] {
        assert!(over(*way, FRAMES[0]).behind < 0.08, "{name}");
        assert!(over(*way, FRAMES[1]).behind < 0.08, "{name}");
        assert!(over(*way, FRAMES[2]).behind < 0.10, "{name}");
        assert!(over(*way, FRAMES[3]).behind < 0.11, "{name}");
    }
}

#[test]
fn late_and_lost_states_leave_the_bus_on_its_way() {
    for (name, way) in LINKS {
        for frames in FRAMES {
            let d = over(way, frames);
            assert!(d.jump < 0.01 && d.off < 0.012, "{name} {frames:?}: {d:?}");
            assert!(d.turn < 0.1, "{name} {frames:?}: {d:?}");
            assert!(
                d.pace[0] > 0.75 && d.pace[1] < 1.2,
                "{name} {frames:?}: {d:?}"
            );
            // (the worst of them: no farther back than two states did)
            assert!(d.behind < 0.25, "{name} {frames:?}: {d:?}");
        }
    }
}

#[test]
#[ignore = "prints what is drawn over each link, for comparing"]
fn report() {
    for (name, way) in LINKS {
        for frames in FRAMES {
            let d = over(way, frames);
            println!(
                "{name:9} {:2.0} to {:3.0} fps: behind {:5.1} ms, jump {:4.1} cm, turn {:4.2} deg, \
                 off {:4.1} cm, pace {:.2} to {:.2}",
                frames[0],
                frames[1],
                d.behind * 1000.0,
                d.jump * 100.0,
                d.turn,
                d.off * 100.0,
                d.pace[0],
                d.pace[1]
            );
        }
    }
}
