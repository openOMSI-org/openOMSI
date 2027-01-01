//! Speed limits of the pieces of road a map left without one.

use super::detour::not_detours_over;
use super::{LaneKind, Network};
use hashbrown::HashMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The longest stretch without a limit that takes over the limits at its ends (m).
const GAP: f32 = 300.0;
/// A stretch between limits up to this one is left to the town's limit: maps set very low ones
/// on short pieces to make the traffic slow down there (km/h).
const TOWN: f32 = 50.0;
/// A lay-by or a service road is followed over this many lanes to where it joins the road again.
const BESIDE: usize = 20;

/// A whole number of centimetres, to order the open ends by.
fn cm(m: f32) -> u32 {
    (m * 100.0) as u32
}

impl Network {
    /// A short stretch of road without a limit between two pieces that have one keeps the lower
    /// of the two. With the limit of a town there, the traffic of a fast road braked for every
    /// piece the map's author forgot (#5777). Looks at what the lanes `new` can have changed.
    pub(super) fn carry_limits(&mut self, new: impl Iterator<Item = usize>) {
        let near = self.unmarked_near(new, 2.0 * GAP);
        let before = self.nearest_limits(&near, true);
        let after = self.nearest_limits(&near, false);
        for (&l, _) in near.iter().filter(|(_, d)| **d <= GAP) {
            let ends = before.get(&l).zip(after.get(&l));
            let limit = ends
                .filter(|(b, a)| b.0 + a.0 + self.lanes[l].length() <= GAP)
                .map(|(b, a)| b.1.min(a.1))
                .filter(|&v| v > TOWN);
            let lane = &mut self.lanes[l];
            (lane.speed_limit_kmh, lane.limit_carried) = (limit, limit.is_some());
        }
    }

    fn marked_limit(&self, l: usize) -> Option<f32> {
        let lane = &self.lanes[l];
        lane.speed_limit_kmh.filter(|_| !lane.limit_carried)
    }

    /// (not over a turn: a side street has no part in the limit of the road it leaves)
    fn unmarked(&self, l: usize) -> bool {
        let lane = &self.lanes[l];
        lane.kind == LaneKind::Street && lane.turn == 0 && self.marked_limit(l).is_none()
    }

    /// Is lane `l` after `from` the longer way to where the road goes on, a lay-by's?
    fn lay_by(&self, from: usize, l: usize) -> bool {
        let ways = &self.lanes[from].next;
        ways.len() > 1 && !not_detours_over(self, ways.clone(), -1, BESIDE).contains(&l)
    }

    /// The street lanes without a limit up to `most` metres from the lanes `from`, over others
    /// like them, and how far off each is.
    fn unmarked_near(&self, from: impl Iterator<Item = usize>, most: f32) -> HashMap<usize, f32> {
        let mut open: BinaryHeap<_> = from.map(|l| Reverse((0, l))).collect();
        let mut seen: HashMap<usize, f32> = open.iter().map(|o| (o.0.1, 0.0)).collect();
        while let Some(Reverse((d, l))) = open.pop() {
            let there = seen[&l];
            if d > cm(there) {
                continue;
            }
            let through = if there > 0.0 {
                self.lanes[l].length()
            } else {
                0.0
            };
            let to = there + through.max(0.01);
            for &n in self.lanes[l].next.iter().chain(&self.prev[l]) {
                if to <= most && self.unmarked(n) && seen.get(&n).is_none_or(|&s| to < s) {
                    seen.insert(n, to);
                    open.push(Reverse((cm(to), n)));
                }
            }
        }
        seen.retain(|&l, _| self.unmarked(l));
        seen
    }

    /// For the lanes `among`, how far off the nearest limit before (or after) each lies and what
    /// it is; of two equally near the higher, which is the road's and not the side street's.
    fn nearest_limits(
        &self,
        among: &HashMap<usize, f32>,
        before: bool,
    ) -> HashMap<usize, (f32, f32)> {
        let back = |l: usize| {
            if before {
                &self.prev[l]
            } else {
                &self.lanes[l].next
            }
        };
        let on = |l: usize| {
            if before {
                &self.lanes[l].next
            } else {
                &self.prev[l]
            }
        };
        let lay_by = |from: usize, l: usize, v: f32| before && v > TOWN && self.lay_by(from, l);
        let mut open = BinaryHeap::new();
        for &l in among.keys() {
            let limits = (back(l).iter())
                .filter_map(|&b| self.marked_limit(b).filter(|&v| !lay_by(b, l, v)));
            if let Some(v) = limits.reduce(f32::max) {
                open.push(Reverse((0, Reverse(cm(v)), l)));
            }
        }
        let mut found: HashMap<usize, (f32, f32)> = HashMap::new();
        while let Some(Reverse((d, Reverse(v), l))) = open.pop() {
            if found.contains_key(&l) {
                continue;
            }
            found.insert(l, (d as f32 / 100.0, v as f32 / 100.0));
            let d = d + cm(self.lanes[l].length());
            if d > cm(GAP) {
                continue;
            }
            for &n in on(l) {
                if among.contains_key(&n)
                    && !found.contains_key(&n)
                    && !lay_by(l, n, v as f32 / 100.0)
                {
                    open.push(Reverse((d, Reverse(v), n)));
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traffic::{Lane, LaneBuilder};
    use glam::DVec3;

    fn road(y: f64, length: f64, limit: Option<f32>) -> Lane {
        let at = DVec3::new(0.0, y, 0.0);
        let mut l = LaneBuilder::arc(at, 0.0, length, 0.0, 0.0, LaneKind::Street, 3.0);
        l.speed_limit_kmh = limit;
        l
    }

    fn limits(net: &Network) -> Vec<Option<f32>> {
        net.lanes.iter().map(|l| l.speed_limit_kmh).collect()
    }

    #[test]
    fn a_piece_without_a_limit_keeps_the_lower_one_beside_it() {
        let mut net = Network {
            lanes: vec![
                road(0.0, 100.0, Some(100.0)),
                road(100.0, 60.0, None),
                road(160.0, 60.0, None),
                road(220.0, 100.0, Some(80.0)),
            ],
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(limits(&net), [100.0, 80.0, 80.0, 80.0].map(Some));
    }

    #[test]
    fn a_slow_piece_slows_nothing_but_itself() {
        let mut net = Network {
            lanes: vec![
                road(0.0, 100.0, Some(100.0)),
                road(100.0, 60.0, None),
                road(160.0, 10.0, Some(5.0)),
            ],
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(limits(&net), [Some(100.0), None, Some(5.0)]);
    }

    #[test]
    fn a_village_and_a_road_that_ends_keep_the_towns_limit() {
        let mut net = Network {
            lanes: vec![
                road(0.0, 100.0, Some(100.0)),
                road(100.0, 400.0, None),
                road(500.0, 100.0, Some(100.0)),
                road(600.0, 50.0, None),
            ],
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(limits(&net), [Some(100.0), None, Some(100.0), None]);
    }

    #[test]
    fn a_side_street_does_not_take_the_limit_of_the_road_it_leaves() {
        let mut lanes = vec![
            road(0.0, 100.0, Some(70.0)),
            road(100.0, 20.0, None),
            road(120.0, 100.0, None),
            road(220.0, 100.0, Some(70.0)),
        ];
        lanes[1].turn = 2;
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(limits(&net), [Some(70.0), None, None, Some(70.0)]);
    }

    #[test]
    fn a_lay_by_does_not_take_the_limit_of_the_road_it_leaves() {
        for marked in [Some(70.0), None] {
            let side = |a: (f64, f64), b: (f64, f64)| {
                let (a, b) = (DVec3::new(a.0, a.1, 0.0), DVec3::new(b.0, b.1, 0.0));
                LaneBuilder::polyline(vec![a, b], LaneKind::Street, 3.0)
            };
            let mut lanes = vec![
                road(0.0, 100.0, Some(70.0)),
                road(100.0, 200.0, marked),
                road(300.0, 100.0, Some(70.0)),
                side((0.0, 100.0), (8.0, 115.0)),
            ];
            lanes.extend((0..8).map(|k| {
                let y = 115.0 + 21.25 * k as f64;
                side((8.0, y), (8.0, y + 21.25))
            }));
            lanes.push(side((8.0, 285.0), (0.0, 300.0)));
            let mut net = Network {
                lanes,
                ..Default::default()
            };
            net.link(1.5);
            assert_eq!(net.lanes[0].next, [1, 3]);
            assert_eq!(net.lanes[12].next, [2]);
            let limits = limits(&net);
            assert_eq!(limits[..3], [Some(70.0); 3]);
            assert!(limits[3..].iter().all(|l| l.is_none()), "{limits:?}");
        }
    }

    #[test]
    fn the_limit_comes_with_the_tile_the_road_goes_on_in() {
        let mut net = Network::default();
        net.extend(
            vec![road(0.0, 100.0, Some(70.0)), road(100.0, 60.0, None)],
            1.5,
        );
        assert_eq!(limits(&net), [Some(70.0), None]);
        net.extend(vec![road(160.0, 60.0, None)], 1.5);
        assert_eq!(limits(&net), [Some(70.0), None, None]);
        net.extend(vec![road(220.0, 100.0, Some(60.0))], 1.5);
        assert_eq!(limits(&net), [70.0, 60.0, 60.0, 60.0].map(Some));
    }
}
