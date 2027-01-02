//! Trains put out at random on a small net with signals: no two meet, and all of them get through.

use super::*;
use crate::ai_traffic::rail_feel_tests::{put, rail_vehicle};
use crate::ai_traffic::scenario_tests::{Fixture, traffic};
use crate::traffic::{LaneBuilder, LaneKey};

/// A station of two tracks, a single track, a passing loop, a single track, a station: the map
/// ids of both tracks' pieces from the south to the north.
const LINE: [[i64; 2]; 11] = [
    [10, 12],
    [11, 13],
    [3, 3],
    [4, 4],
    [5, 5],
    [21, 24],
    [22, 23],
    [7, 7],
    [8, 8],
    [31, 32],
    [33, 34],
];
/// Another line across the piece 4.
const ACROSS: [i64; 3] = [40, 4, 41];

/// The pieces a train drives over, and which of them have a signal before them.
struct Line {
    pieces: Vec<i64>,
    lanes: Vec<usize>,
    signals: Vec<usize>,
}

impl Line {
    /// What lies between the signals around piece `k`.
    fn section(&self, k: usize) -> std::ops::Range<usize> {
        let from = self.signals.iter().rfind(|&&s| s <= k).unwrap_or(&0);
        let to = self.signals.iter().find(|&&s| s > k);
        *from..*to.unwrap_or(&self.pieces.len())
    }
}

fn railway(f: &Fixture) -> (TrafficSim, Vec<Line>) {
    let mut net = Network::default();
    let mut index: HashMap<(i64, u8), usize> = HashMap::new();
    let mut lines = Vec::new();
    let mut lay = |net: &mut Network, id: i64, way: u8, at: [f64; 2], heading: f64, length: f64| {
        *index.entry((id, way)).or_insert_with(|| {
            let at = DVec3::new(at[0], at[1], 0.0);
            let mut lane = LaneBuilder::arc(at, heading, length, 0.0, 0.0, LaneKind::Rail, 1.435);
            lane.key = Some(LaneKey {
                tile: (0, 0),
                id,
                path: 0,
            });
            net.lanes.push(lane);
            net.lanes.len() - 1
        })
    };
    for (south, north) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        for back in [false, true] {
            let mut pieces = Vec::new();
            let mut lanes = Vec::new();
            for (k, ids) in LINE.iter().enumerate() {
                let track = match k {
                    0 | 1 => south,
                    5 | 6 => usize::from(back),
                    _ => north,
                };
                let x = if ids[0] == ids[1] { 0 } else { 4 * track };
                let at = [x as f64, 80.0 * (k + usize::from(back)) as f64];
                let heading = if back { 180.0 } else { 0.0 };
                pieces.push(ids[track]);
                lanes.push(lay(&mut net, ids[track], u8::from(back), at, heading, 80.0));
            }
            if back {
                pieces.reverse();
                lanes.reverse();
            }
            let signals = if back { vec![2, 6] } else { vec![2, 7] };
            lines.push(Line {
                pieces,
                lanes,
                signals,
            });
        }
    }
    let across = [(-90.0, 80.0), (-10.0, 20.0), (10.0, 80.0)];
    let lanes = (ACROSS.iter().zip(across))
        .map(|(&id, (x, length))| lay(&mut net, id, 2, [x, 280.0], 90.0, length))
        .collect();
    lines.push(Line {
        pieces: ACROSS.to_vec(),
        lanes,
        signals: vec![1],
    });
    net.link(1.5);
    for w in lines.iter().flat_map(|l| l.lanes.windows(2)) {
        if !net.lanes[w[0]].next.contains(&w[1]) {
            net.lanes[w[0]].next.push(w[1]);
            net.prev[w[1]].push(w[0]);
        }
    }
    let mut routes: Vec<SignalRoute> = Vec::new();
    for l in &lines {
        for &s in &l.signals {
            let pieces = &l.pieces[l.section(s)];
            let entries: Vec<[i64; 4]> = pieces.iter().map(|&p| [p, 0, 0, 0]).collect();
            if routes.iter().all(|r| r.entries != entries) {
                routes.push(SignalRoute {
                    signal: (900 + pieces[0], 0),
                    entries,
                    ..Default::default()
                });
            }
        }
    }
    let mut t = traffic(f, net);
    t.signal_routes = SignalRoutes::new(&routes);
    // (20 m before the points, so that who waits there is out of the way)
    let along = [(903, 140.0), (907, 540.0), (908, 740.0), (905, 420.0)];
    let places = along.map(|(signal, y)| (signal, DVec3::new(2.0, y, 0.0)));
    let across = (904, DVec3::new(-30.0, 277.0, 0.0));
    (t.signal_routes).set_places(1, places.into_iter().chain([across]));
    (t, lines)
}

/// Whether a train can be put out on `pieces`: none is there, and none that comes is too near
/// its signal to stop.
fn is_free(t: &TrafficSim, pieces: &[i64]) -> bool {
    let inside = |p: &Path| pieces.contains(&p.0);
    let comes = |r: &Route| {
        let Some(grant) = r.holder(t.time) else {
            return false;
        };
        let needed = (r.paths.iter()).any(|p| p.1 >= grant.from && inside(&p.0));
        let Some(c) = t.cars.iter().find(|c| c.id == grant.train) else {
            return false;
        };
        let st = &c.state;
        let ahead = t.signal_ahead(grant.train, &t.signal_way(st, st.front + LOOK), st.front);
        let stops = ahead.is_some_and(|(_, at)| at > ask_reach(st) - ASK_BEFORE + 20.0);
        needed && (grant.past || !stops)
    };
    !(t.cars.iter()).any(|c| t.train_paths(c).iter().any(inside))
        && !t.signal_routes.routes.iter().any(comes)
}

#[test]
fn trains_put_out_at_random_never_meet_and_all_get_through() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut put_out = 0;
    for seed in 1..=8u64 {
        let (mut t, lines) = railway(&f);
        let mut state = seed;
        let mut dice = |n: usize| {
            state = (state.wrapping_mul(6364136223846793005)).wrapping_add(1442695040888963407);
            (state >> 33) as usize % n
        };
        for step in 0..20_000 {
            if step > 10_000 && t.cars.is_empty() {
                break;
            }
            // (four trains can fill all tracks of the line for good)
            if step % 40 == 0 && step < 10_000 && t.cars.len() < 3 && dice(2) == 0 {
                let line = &lines[dice(lines.len())];
                let k = dice(line.pieces.len());
                let s = (10 + dice(50)) as f32;
                let (lane, routed) = (line.lanes[k], dice(2) == 0);
                let room = s < t.net.lanes[lane].length();
                // (without a route it chooses between the ways itself)
                let free = lines.iter().all(|l| {
                    let at = l.lanes.iter().position(|&x| x == lane);
                    at.is_none_or(|at| {
                        routed && !std::ptr::eq(l, line) || is_free(&t, &l.pieces[l.section(at)])
                    })
                });
                if room && free {
                    let i = put(&mut t, &ty, lane, s, 0.0);
                    if routed {
                        let way = line.lanes[k..].to_vec();
                        t.cars[i].state.set_route(&t.net, way, s);
                    }
                    put_out += 1;
                }
            }
            t.tick(0.1, None);
            let mut on: HashMap<Path, u64> = HashMap::new();
            for c in &t.cars {
                let behind = c.state.prev_lane.filter(|_| c.state.s < c.state.rear);
                for path in [Some(c.state.lane), behind].into_iter().flatten() {
                    let path = t.path(path).unwrap();
                    let other = on.insert(path, c.id).filter(|&o| o != c.id);
                    assert_eq!(other, None, "seed {seed}, step {step}: on piece {path:?}");
                }
                assert!(!t.signal_routes.jammed(c.id, t.time), "seed {seed}");
            }
        }
        let left: Vec<_> = (t.cars.iter())
            .map(|c| (c.id, t.path(c.state.lane), c.state.s, c.state.speed))
            .collect();
        assert!(left.is_empty(), "seed {seed}: {left:?} do not get through");
    }
    assert!(put_out > 100, "{put_out} trains");
}
