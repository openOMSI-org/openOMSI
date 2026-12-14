//! A fork whose ways meet again a little further on (a bus bay beside the road, a short
//! path round an island): a car, taxi or lorry takes the shorter way, not the bay (#4632).
//! Before, the way on was the one whose chain had the fewest cars for its density
//! (`AiState::least_filled`), and an empty bay always had the fewest: the traffic pulled
//! into every bay the map let it.

use super::*;

/// How far along each way the ways are looked at for where they meet (m), and through how
/// many lanes.
const LOOK: f32 = 300.0;
const DEPTH: usize = 6;
/// A way longer than another to where they meet by more than this (m) is a detour.
const LONGER: f32 = 1.0;

/// The lanes reachable from lane `n`'s start, with the distance to each one's start (m).
fn reach(net: &Network, n: usize) -> HashMap<usize, f32> {
    let mut seen = HashMap::new();
    let mut edge = vec![(n, 0.0f32, 0usize)];
    while let Some((l, d, depth)) = edge.pop() {
        if seen.get(&l).is_some_and(|&had| had <= d) {
            continue;
        }
        seen.insert(l, d);
        let len = net.lanes[l].length();
        if depth < DEPTH && d + len < LOOK {
            for &m in &net.lanes[l].next {
                edge.push((m, d + len, depth + 1));
            }
        }
    }
    seen
}

/// Two lanes of one road side by side (`Lane::left`/`right`): not detours of each other.
fn side_by_side(net: &Network, a: usize, b: usize) -> bool {
    let (la, lb) = (&net.lanes[a], &net.lanes[b]);
    la.left == Some(b) || la.right == Some(b) || lb.left == Some(a) || lb.right == Some(a)
}

/// Of `choices`, the ways on from one lane, those that are not a detour: where two of them
/// meet again within `LOOK`, the one with the longer way there is left out. A road's lanes
/// side by side are not detours of each other. At least one way is kept.
pub(super) fn not_detours(net: &Network, choices: Vec<usize>) -> Vec<usize> {
    if choices.len() < 2 {
        return choices;
    }
    let reached: Vec<HashMap<usize, f32>> = choices.iter().map(|&n| reach(net, n)).collect();
    let detour = |a: usize| -> bool {
        (0..choices.len()).any(|b| {
            b != a
                && !side_by_side(net, choices[a], choices[b])
                && reached[a]
                    .iter()
                    .filter(|(l, _)| **l != choices[a] && **l != choices[b])
                    .filter_map(|(l, &da)| reached[b].get(l).map(|&db| (da, db)))
                    .min_by(|x, y| (x.0 + x.1).total_cmp(&(y.0 + y.1)))
                    .is_some_and(|(da, db)| da > db + LONGER)
        })
    };
    let kept: Vec<usize> = (0..choices.len())
        .filter(|&a| !detour(a))
        .map(|a| choices[a])
        .collect();
    if kept.is_empty() { choices } else { kept }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn street(a: DVec3, heading: f64, length: f64) -> Lane {
        LaneBuilder::arc(a, heading, length, 0.0, 0.0, LaneKind::Street, 3.0)
    }

    /// A road north with a bay beside it: 0 the road up to the fork, 1 the road past the
    /// stop, 2-4 the bay (out, along, back in), 5 the road on after they meet.
    fn road_with_bay() -> Network {
        // (the bay 5.8 m out to the right: 43 m along it against 40 m on the road)
        let out = 10.0 / 30f64.to_radians().cos();
        let lanes = vec![
            street(DVec3::ZERO, 0.0, 100.0),
            street(DVec3::new(0.0, 100.0, 0.0), 0.0, 40.0),
            street(DVec3::new(0.0, 100.0, 0.0), 30.0, out),
            street(DVec3::new(5.8, 110.0, 0.0), 0.0, 20.0),
            street(DVec3::new(5.8, 130.0, 0.0), -30.0, out),
            street(DVec3::new(0.0, 140.0, 0.0), 0.0, 200.0),
        ];
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.lanes[0].next = vec![1, 2];
        net.lanes[1].next = vec![5];
        net.lanes[2].next = vec![3];
        net.lanes[3].next = vec![4];
        net.lanes[4].next = vec![5];
        net
    }

    #[test]
    fn the_bay_is_a_detour_and_the_road_is_not() {
        let net = road_with_bay();
        assert_eq!(not_detours(&net, vec![1, 2]), vec![1]);
        assert_eq!(not_detours(&net, vec![2, 1]), vec![1]);
        assert_eq!(not_detours(&net, vec![2]), vec![2]);
    }

    #[test]
    fn a_road_lane_beside_is_no_detour() {
        let mut net = road_with_bay();
        net.lanes[1].right = Some(2);
        assert_eq!(not_detours(&net, vec![1, 2]), vec![1, 2]);
    }

    #[test]
    fn ways_that_part_for_good_are_both_kept() {
        let mut net = road_with_bay();
        // the bay leads off somewhere else instead
        net.lanes[4].next = vec![];
        assert_eq!(not_detours(&net, vec![1, 2]), vec![1, 2]);
    }
}
