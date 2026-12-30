//! What the navigator says aloud (#5343): the next turn early and again right before it, the
//! exit to take at a roundabout, and on which side the next stop lies. When to say what is
//! decided here; the words and the voice are the game's.

use super::*;

/// The early word comes this far ahead (m) or this long (s), whichever is more, but not when
/// it is nearer than `EARLY_LEAST`.
const EARLY: f64 = 250.0;
const EARLY_SECONDS: f64 = 14.0;
const EARLY_LEAST: f64 = 110.0;
/// The last word likewise.
const LATE: f64 = 35.0;
const LATE_SECONDS: f64 = 4.0;
/// The stop's side is said within this (m), and not when the bus is there already.
const STOP: std::ops::Range<f64> = 25.0..130.0;
/// A roundabout's ring: as long as this at most (m), and as round as this.
const RING: f32 = 330.0;
const ROUND: f64 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Direction {
    /// -1 left, 1 right, 2 round; `metres` for the early word, none for the last; `exit`: at a
    /// roundabout, the one to take.
    Turn {
        dir: i32,
        metres: Option<f64>,
        exit: Option<u32>,
    },
    Stop {
        right: bool,
    },
}

/// The turn spoken of.
#[derive(Debug, Clone, Copy, Default)]
struct Turn {
    dir: i32,
    metres: f64,
    early: bool,
    late: bool,
}

#[derive(Debug, Default)]
pub(super) struct Directions {
    turn: Turn,
    /// A lane of the roundabout the last word was about: its way out is no turn of its own.
    ring: Option<usize>,
    stop: Option<i64>,
}

/// What to say of a turn `metres` ahead at `v` m/s: the early word, the last, or nothing.
fn word(t: &mut Turn, dir: i32, metres: f64, v: f64) -> Option<Option<f64>> {
    // (it only comes nearer; anything else is the turn after it)
    if t.dir != dir || metres > t.metres + 5.0 {
        *t = Turn {
            dir,
            ..Default::default()
        };
    }
    t.metres = metres;
    if metres <= LATE.max(v * LATE_SECONDS) {
        let first = !t.late;
        (t.early, t.late) = (true, true);
        return first.then_some(None);
    }
    if !t.early && (EARLY_LEAST..=EARLY.max(v * EARLY_SECONDS)).contains(&metres) {
        t.early = true;
        return Some(Some(metres));
    }
    None
}

/// The lanes of the ring that leads from `lane` round to `lane` again, if it is a roundabout.
fn ring(net: &Network, lane: usize) -> Option<Vec<usize>> {
    let mut reached: HashMap<usize, (usize, f32)> = HashMap::new();
    let mut open = vec![(lane, 0.0f32)];
    let mut back = None;
    while let Some(k) = (0..open.len()).min_by(|a, b| open[*a].1.total_cmp(&open[*b].1)) {
        let (l, far) = open.swap_remove(k);
        let far = far + net.lanes.get(l)?.length();
        if far > RING {
            continue;
        }
        if net.lanes[l].next.contains(&lane) {
            back = Some(l);
            break;
        }
        for &n in &net.lanes[l].next {
            if reached.get(&n).is_none_or(|r| r.1 > far) {
                reached.insert(n, (l, far));
                open.push((n, far));
            }
        }
    }
    let mut lanes = vec![back?];
    while *lanes.last()? != lane {
        lanes.push(reached.get(lanes.last()?)?.0);
    }
    let points: Vec<DVec2> = lanes
        .iter()
        .flat_map(|&l| {
            let lane = &net.lanes[l];
            [0.0, 0.25, 0.5, 0.75].map(|f| lane.at(lane.length() * f).0.truncate())
        })
        .collect();
    // (the middle of its outline, wherever its lanes begin and end)
    let (lo, hi) = points
        .iter()
        .fold((points[0], points[0]), |(a, b), p| (a.min(*p), b.max(*p)));
    let (middle, r) = ((lo + hi) * 0.5, (hi - lo).max_element() * 0.5);
    let round = |p: &DVec2| (p.distance(middle) - r).abs() < ROUND * r;
    (r > 5.0 && points.iter().all(round)).then_some(lanes)
}

/// The roundabout on the route from its lane `from` on within `reach` metres: which exit the
/// route takes, and a lane of its ring to know it by.
fn exit_at(net: &Network, route: &[usize], from: usize, reach: f64) -> Option<(u32, usize)> {
    let mut far = 0.0;
    let mut k = from;
    let lanes = loop {
        let l = *route.get(k)?;
        if let Some(r) = ring(net, l) {
            break r;
        }
        far += net.lanes.get(l)?.length() as f64;
        if far > reach {
            return None;
        }
        k += 1;
    };
    let mut exits = 0;
    for w in route[k..].windows(2) {
        let out = &net.lanes[w[0]].next;
        exits += out.iter().any(|n| !lanes.contains(n)) as u32;
        if !lanes.contains(&w[1]) {
            return Some((exits.max(1), *lanes.iter().min()?));
        }
    }
    None
}

impl Navigator {
    /// What is to be said now, if anything; `kmh`: the bus's speed. To be asked every frame
    /// while `spoken` is set.
    pub fn take_direction(&mut self, traffic: Option<&Network>, kmh: f32) -> Option<Direction> {
        let v = kmh as f64 / 3.6;
        if !self.route.on_route || v < 1.0 {
            return None;
        }
        let global = self.global.clone();
        let net = global.as_deref().or(traffic)?;
        self.turn_word(net, v).or_else(|| self.stop_word(net))
    }

    fn turn_word(&mut self, net: &Network, v: f64) -> Option<Direction> {
        let (dir, _, metres, _) = self.next_turn.as_ref()?;
        let (dir, ahead) = (*dir, *metres);
        let metres = word(&mut self.directions.turn, dir, ahead, v)?;
        let r = &self.route;
        let reach = ahead + r.s as f64 + 60.0;
        let round = exit_at(net, &r.lanes, r.progress, reach);
        let known = self.directions.ring;
        self.directions.ring = round.map(|r| r.1);
        // (both words for the way in, none for the way round and out)
        let inside = (r.lanes.get(r.progress)).is_some_and(|l| ring(net, *l).is_some());
        if inside || (round.is_some() && metres.is_some() && known == round.map(|r| r.1)) {
            return None;
        }
        Some(Direction::Turn {
            dir,
            metres,
            exit: round.map(|r| r.0),
        })
    }

    fn stop_word(&mut self, net: &Network) -> Option<Direction> {
        let (at, _, _, id) = self.stop_spots.first()?;
        let (at, id) = (*at, *id);
        let metres = self.next_stop_distance_for(id)?;
        if self.directions.stop == Some(id) || !STOP.contains(&metres) {
            return None;
        }
        let r = &self.route;
        let (k, s) = stop_on_route(net, &r.lanes, r.progress, at, |_, _| true)?;
        let (road, heading) = net.lanes.get(*r.lanes.get(k)?)?.at(s);
        self.directions.stop = Some(id);
        let h = (heading as f64).to_radians();
        let aside = (at - road).truncate().dot(DVec2::new(h.cos(), -h.sin()));
        Some(Direction::Stop { right: aside > 0.0 })
    }
}

#[cfg(test)]
mod directions_tests {
    use super::*;
    use omsi_sim::traffic::{Lane, LaneBuilder};

    #[test]
    fn a_turn_is_said_twice() {
        let mut t = Turn::default();
        let mut said = Vec::new();
        for m in (0..60).rev().map(|k| k as f64 * 10.0) {
            said.extend(word(&mut t, 1, m, 10.0).map(|w| (m, w)));
        }
        assert_eq!(said, [(250.0, Some(250.0)), (40.0, None)]);
        // the next one, near already
        assert_eq!(word(&mut t, 1, 90.0, 10.0), None);
        assert_eq!(word(&mut t, 1, 30.0, 10.0), Some(None));
        assert_eq!(word(&mut t, 1, 20.0, 10.0), None);
    }

    /// A ring of four quarters (against the clock) of radius `r`, square or round, with a way
    /// out after each and a way in before the first.
    fn crossing(r: f64, square: bool) -> Network {
        let lane = |p: Vec<DVec3>| -> Lane { LaneBuilder::polyline(p, LaneKind::Street, 3.0) };
        let at = |deg: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            let k = if square {
                1.0 / s.abs().max(c.abs())
            } else {
                1.0
            };
            DVec3::new(c * r * k, s * r * k, 0.0)
        };
        let mut lanes: Vec<Lane> = (0..4)
            .map(|q| {
                lane(
                    (0..=18)
                        .map(|i| at(q as f64 * 90.0 + i as f64 * 5.0))
                        .collect(),
                )
            })
            .collect();
        lanes.extend((1..=4).map(|q| lane(vec![at(q as f64 * 90.0), at(q as f64 * 90.0) * 3.0])));
        lanes.push(lane(vec![at(0.0) * 3.0, at(0.0)]));
        for q in 0..4 {
            lanes[q].next = vec![(q + 1) % 4, 4 + q];
        }
        lanes[8].next = vec![0];
        Network {
            lanes,
            ..Default::default()
        }
    }

    #[test]
    fn the_exits_of_a_roundabout_are_counted() {
        let net = crossing(20.0, false);
        assert_eq!(exit_at(&net, &[8, 0, 4], 0, 100.0).unwrap().0, 1);
        assert_eq!(exit_at(&net, &[8, 0, 1, 2, 6], 0, 100.0).unwrap().0, 3);
        // too far off to be this turn's
        assert_eq!(exit_at(&net, &[8, 0, 4], 0, 10.0), None);
    }

    #[test]
    fn a_block_of_houses_is_no_roundabout() {
        assert!(ring(&crossing(20.0, true), 0).is_none());
        assert!(ring(&crossing(90.0, false), 0).is_none());
        assert!(ring(&crossing(20.0, false), 8).is_none());
    }
}
