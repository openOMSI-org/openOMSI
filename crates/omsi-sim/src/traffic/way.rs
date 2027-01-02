//! The quickest way through the network from where a vehicle is: back onto a route still to
//! drive, or onto any of a set of lanes (the navigator's way back, a duty's way to its first
//! stop). Times, not lengths: each lane at about its speed, turns and turning round cost.

use super::{LaneKind, Network};
use crate::crowd::angle_diff;
use glam::{DVec2, DVec3};
use hashbrown::HashMap;

/// How much dearer a second off the line is than one on it, for the way back to it.
const OFF_LINE: f32 = 1.5;

/// Seconds to drive a lane at about the speed its limit allows in a town (a bus never reaches
/// more than 60 or so, and does not crawl either).
pub fn lane_time(l: &super::Lane) -> f32 {
    let v = (l.speed_limit_kmh.unwrap_or(50.0).clamp(15.0, 60.0) / 3.6) * 0.85;
    l.length().max(0.5) / v
}

/// What a turn from lane `a` into lane `b` costs (s): straight on nothing, a turn a few
/// seconds (a left turn across the oncoming traffic a little more), turning round a lot.
fn turn_cost(net: &Network, a: &super::Lane, b: &super::Lane) -> f32 {
    let d = super::wrap_deg(b.start_heading() - a.end_heading())
        + super::wrap_deg(b.end_heading() - b.start_heading());
    if d.abs() > 150.0 {
        60.0
    } else if d.abs() > 35.0 {
        // (across the oncoming traffic: left on the right-hand side of the road)
        if (d < 0.0) != net.left_hand { 9.0 } else { 6.0 }
    } else {
        0.0
    }
}

/// A way from where the bus is onto `ahead` (the route still to drive): the lanes to drive up
/// to the route, and the index in `ahead` of the route lane it reaches (the route goes on from
/// there). It is the quickest way to the end of `ahead`, not to the nearest bit of the route,
/// with the time off the route counted half as much again so that it keeps to the line:
/// every route lane reached is weighed with the route still to drive from it, so the way back
/// never leads to a place behind on the route only to drive it all again, and never skips
/// ahead past part of it either. Times, not lengths: each lane at its speed, turns and turning
/// round cost, a change to the next lane of the same road (`left`/`right`) is allowed.
/// `max_cost` is in metres (as far as the search goes, at about 8 m/s).
pub fn way_back(
    net: &Network,
    bus: DVec3,
    heading: f64,
    ahead: &[usize],
    max_cost: f32,
) -> Option<(Vec<usize>, usize)> {
    way_search(net, bus, heading, ahead, max_cost, true)
}

/// The quickest way onto any of `targets` (lanes in no order: the lanes at a stop).
pub fn way_to_any(
    net: &Network,
    bus: DVec3,
    heading: f64,
    targets: &[usize],
    max_cost: f32,
) -> Option<(Vec<usize>, usize)> {
    way_search(net, bus, heading, targets, max_cost, false)
}

fn way_search(
    net: &Network,
    bus: DVec3,
    heading: f64,
    ahead: &[usize],
    max_cost: f32,
    along: bool,
) -> Option<(Vec<usize>, usize)> {
    use std::cmp::Ordering;
    use std::collections::BinaryHeap;
    let start = start_lane(net, bus, heading);
    if omsi_cfg::flags::OMSI_DEBUG_NAV.is_set() {
        log::info!(
            "navigator: way search from {:?} to {} route lanes",
            start.map(|s| s.0),
            ahead.len()
        );
    }
    let (start, s0) = start?;
    let window = &ahead[..ahead.len().min(400)];
    // the route still to drive from each lane of it (s)
    let mut to_go = vec![0.0f32; window.len() + 1];
    for k in (0..window.len()).rev().filter(|_| along) {
        to_go[k] = to_go[k + 1]
            + net
                .lanes
                .get(window[k])
                .map(|x| lane_time(x))
                .unwrap_or(0.0);
    }
    let mut targets: HashMap<usize, usize> = HashMap::new();
    for (k, &l) in window.iter().enumerate() {
        targets.entry(l).or_insert(k);
    }
    #[derive(PartialEq)]
    struct Node(f32, usize);
    impl Eq for Node {}
    impl Ord for Node {
        fn cmp(&self, o: &Self) -> Ordering {
            o.0.total_cmp(&self.0)
        }
    }
    impl PartialOrd for Node {
        fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
            Some(self.cmp(o))
        }
    }
    // cost to reach the start of a lane (s); a lane changed into is entered half way
    let mut dist: HashMap<usize, f32> = HashMap::new();
    let mut parent: HashMap<usize, usize> = HashMap::new();
    let mut lateral: hashbrown::HashSet<usize> = hashbrown::HashSet::new();
    let mut heap = BinaryHeap::new();
    let limit = max_cost / 8.0 * if along { OFF_LINE } else { 1.0 };
    let drive = |lane: usize| {
        let off_line = along && !targets.contains_key(&lane);
        lane_time(&net.lanes[lane]) * if off_line { OFF_LINE } else { 1.0 }
    };
    dist.insert(start, 0.0);
    heap.push(Node(0.0, start));
    let mut best: Option<(f32, usize, usize)> = None;
    while let Some(Node(cost, lane)) = heap.pop() {
        if cost > dist.get(&lane).copied().unwrap_or(f32::INFINITY) {
            continue;
        }
        // (nothing reached later can beat what was found: everything left costs more)
        if best.is_some_and(|b| cost >= b.0) || cost > limit {
            break;
        }
        let Some(l) = net.lanes.get(lane) else {
            continue;
        };
        if let Some(&k) = targets.get(&lane) {
            // (the start lane is on the route only ahead of the bus: its remaining part)
            let total = cost + to_go[k]
                - if lane == start && along {
                    s0 / l.length().max(0.5) * lane_time(l)
                } else {
                    0.0
                };
            if best.map(|b| total < b.0).unwrap_or(true) {
                best = Some((total, lane, k));
            }
        }
        let through = if lane == start {
            (l.length() - s0).max(0.0) / l.length().max(0.5) * drive(lane)
        } else if lateral.contains(&lane) {
            drive(lane) * 0.5
        } else {
            drive(lane)
        };
        for &n in &l.next {
            let Some(nl) = net.lanes.get(n) else { continue };
            if nl.kind != LaneKind::Street || nl.closed {
                continue;
            }
            let c = cost + through + turn_cost(net, l, nl);
            if c < dist.get(&n).copied().unwrap_or(f32::INFINITY) {
                dist.insert(n, c);
                parent.insert(n, lane);
                lateral.remove(&n);
                heap.push(Node(c, n));
            }
        }
        // the next lane of the same road, the same way: changed into on the way
        for n in [l.left, l.right].into_iter().flatten() {
            let Some(nl) = net.lanes.get(n) else { continue };
            if nl.kind != LaneKind::Street
                || nl.closed
                || angle_diff(nl.start_heading() as f64, l.start_heading() as f64).abs() > 30.0
            {
                continue;
            }
            let c = cost + through * 0.5 + 4.0;
            if c < dist.get(&n).copied().unwrap_or(f32::INFINITY) {
                dist.insert(n, c);
                parent.insert(n, lane);
                lateral.insert(n);
                heap.push(Node(c, n));
            }
        }
    }
    let (_, reached, k) = best?;
    let mut path = vec![reached];
    let mut c = reached;
    let mut seen = hashbrown::HashSet::new();
    seen.insert(c);
    while let Some(&p) = parent.get(&c) {
        if !seen.insert(p) {
            return None;
        }
        path.push(p);
        c = p;
    }
    path.reverse();
    // (the route lane reached is where the route goes on)
    path.pop();
    // a lane left for the one beside it is not driven: the one beside it is
    let mut out: Vec<usize> = Vec::with_capacity(path.len());
    for (i, &l) in path.iter().enumerate() {
        let next = path.get(i + 1).copied().unwrap_or(reached);
        let beside = net
            .lanes
            .get(l)
            .map(|x| x.left == Some(next) || x.right == Some(next))
            .unwrap_or(false);
        if !beside {
            out.push(l);
        }
    }
    Some((out, k))
}

/// Distance to the stop along the road, including the rest of the route after joining it.
pub fn duty_entry_distance(
    net: &Network,
    from: DVec3,
    heading: f64,
    route: &[usize],
    stop_s: f32,
) -> Option<f64> {
    use std::{cmp::Ordering, collections::BinaryHeap};

    let (&last, route_before_stop) = route.split_last()?;
    // A lane can occur repeatedly. Keep its shortest valid suffix before the final
    // occurrence separately: the final stop itself may be behind the point of entry.
    let mut suffix = HashMap::new();
    let mut metres = f64::from(stop_s);
    for &lane in route_before_stop.iter().rev() {
        metres += f64::from(net.lanes[lane].length());
        suffix.entry(lane).or_insert(metres);
    }
    let remaining = |id, s: f32| {
        if id == last && s <= stop_s + 1.0 {
            Some(f64::from((stop_s - s).max(0.0)))
        } else {
            suffix.get(&id).map(|total| total - f64::from(s))
        }
    };

    let mut aligned = None;
    let mut nearest = None;
    for id in lanes_near(net, from.truncate(), 6.0) {
        let lane = &net.lanes[id];
        if lane.kind != LaneKind::Street {
            continue;
        }
        let Some((s, distance)) = lane.nearest_point(from) else {
            continue;
        };
        if distance >= 6.0 {
            continue;
        }
        if angle_diff(heading, f64::from(lane.at(s).1)).abs() < 70.0
            && aligned.is_none_or(|(d, _, _)| distance < d)
        {
            aligned = Some((distance, id, s));
        }
        if nearest.is_none_or(|(d, _, _)| distance < d) {
            nearest = Some((distance, id, s));
        }
    }
    // A nearby aligned lane wins. Without one, trust the nearest lane's
    // geometry even if the map's entry object points across the road.
    let nearby = aligned.or(nearest).map(|(_, id, s)| (id, s));
    if let Some(distance) = nearby.and_then(|(id, s)| remaining(id, s)) {
        return Some(distance);
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Arrival {
        Entry,
        Beginning,
        Beside,
    }

    #[derive(PartialEq)]
    struct Node(f64, usize, Arrival);
    impl Eq for Node {}
    impl Ord for Node {
        fn cmp(&self, other: &Self) -> Ordering {
            other.0.total_cmp(&self.0)
        }
    }
    impl PartialOrd for Node {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    let (start, start_s) = nearby.or_else(|| start_lane(net, from, heading))?;
    let mut heap = BinaryHeap::from([Node(0.0, start, Arrival::Entry)]);
    let mut dist: HashMap<_, _> = HashMap::from([((start, Arrival::Entry), 0.0)]);
    let mut best = f64::INFINITY;
    while let Some(Node(cost, id, arrival)) = heap.pop() {
        if cost >= best || cost > 40_000.0 {
            break;
        }
        if cost > dist[&(id, arrival)] {
            continue;
        }
        let lane = &net.lanes[id];
        let s = match arrival {
            Arrival::Entry => start_s,
            Arrival::Beginning => 0.0,
            Arrival::Beside => lane.length() * 0.5,
        };
        if let Some(rest) = remaining(id, s) {
            best = best.min(cost + rest);
        }

        let through = f64::from((lane.length() - s).max(0.0));
        let mut visit = |next, arrival, cost| {
            let old = dist.entry((next, arrival)).or_insert(f64::INFINITY);
            if cost < *old {
                *old = cost;
                heap.push(Node(cost, next, arrival));
            }
        };
        for &next in &lane.next {
            if net.lanes[next].kind == LaneKind::Street {
                visit(next, Arrival::Beginning, cost + through);
            }
        }
        for next in [lane.left, lane.right].into_iter().flatten() {
            let next_lane = &net.lanes[next];
            if next_lane.kind == LaneKind::Street
                && angle_diff(
                    f64::from(next_lane.start_heading()),
                    f64::from(lane.start_heading()),
                )
                .abs()
                    <= 30.0
            {
                // Approximate the lane change halfway through the remaining lane.
                visit(next, Arrival::Beside, cost + through * 0.5);
            }
        }
    }
    best.is_finite().then_some(best)
}

fn start_lane(net: &Network, bus: DVec3, heading: f64) -> Option<(usize, f32)> {
    // the lane under the bus going its way; else (a depot, a car park, the grass) the
    // nearest street lane that does not point back at the bus, else any near
    let cands: Vec<(usize, f64, f64, f32)> = lanes_near(net, bus.truncate(), 90.0)
        .into_iter()
        .filter_map(|i| {
            let l = net.lanes.get(i)?;
            if l.kind != LaneKind::Street {
                return None;
            }
            let (s, d) = l.nearest_point(bus)?;
            let (_, h) = l.at(s);
            Some((i, d, angle_diff(heading, h as f64).abs(), s))
        })
        .collect();
    let pick = |max_d: f64, max_a: f64| {
        cands
            .iter()
            .filter(|c| c.1 < max_d && c.2 < max_a)
            .min_by(|a, b| (a.1 + a.2 * 0.1).total_cmp(&(b.1 + b.2 * 0.1)))
            .copied()
    };
    let start = pick(14.0, 70.0)
        .or_else(|| pick(80.0, 100.0))
        .or_else(|| pick(80.0, 181.0))
        .map(|(id, _, _, s)| (id, s));
    start
}

/// Lanes with a point within `radius` of `c` (by the network's 50 m grid).
pub fn lanes_near(net: &Network, c: DVec2, radius: f64) -> Vec<usize> {
    let mut seen = hashbrown::HashSet::new();
    let (cx, cy) = Network::grid_cell(c.extend(0.0));
    let r = (radius / 50.0).ceil() as i32;
    if net.grid.is_empty() {
        return (0..net.lanes.len())
            .filter(|&i| {
                net.lanes[i]
                    .points
                    .iter()
                    .any(|q| (q.truncate() - c).length() < radius)
            })
            .collect();
    }
    for gx in cx - r..=cx + r {
        for gy in cy - r..=cy + r {
            if let Some(v) = net.grid.get(&(gx, gy)) {
                seen.extend(v.iter().copied());
            }
        }
    }
    let mut v: Vec<usize> = seen.into_iter().collect();
    v.sort_unstable();
    v
}
