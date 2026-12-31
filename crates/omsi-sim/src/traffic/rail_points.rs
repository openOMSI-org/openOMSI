//! The points (switches) ahead of a place on the rails, as a tram driver sets them from
//! the cab.

use super::{LaneKind, Network, wrap_deg};

impl Network {
    /// The lanes among `rails` that are a way of their own after a lane: one that another of
    /// them leads on to is none - a short connector piece (an object's 1 m path between two
    /// splines) and the spline after it are both "next" of the lane before, and taking the spline
    /// straight skips the piece, which showed as a fork where the track runs on. `forward`: they
    /// follow the end of the lane (else its start). Kept whole when every one is led on to.
    pub fn direct_branches(&self, rails: &[usize], forward: bool) -> Vec<usize> {
        let led_on = |i: usize| {
            rails.iter().any(|&j| {
                j != i
                    && if forward {
                        self.lanes[j].next.contains(&i)
                    } else {
                        self.prev.get(j).is_some_and(|p| p.contains(&i))
                    }
            })
        };
        let direct: Vec<usize> = rails.iter().copied().filter(|&i| !led_on(i)).collect();
        if direct.is_empty() {
            rails.to_vec()
        } else {
            direct
        }
    }

    /// The switch a lane belongs to: the object and path it comes from. A spline's lane carries
    /// the id of the spline, which is no switch (and may be the id of an object as well).
    pub fn switch_key(&self, lane: usize) -> Option<super::LaneKey> {
        self.lanes
            .get(lane)
            .and_then(|l| l.key.filter(|_| l.source == 2))
    }

    /// The first points within `reach` metres from `s` on rail lane `lane`, going along the
    /// lane (`lane_fwd`) or against it: how far, and the rail branches there with how each
    /// turns over its first 15 m (degrees, positive right), sorted left to right. None where
    /// the track ends or none lies within reach. The way is kept through the lanes after: on
    /// from a lane's end into the next one's start, back from its start into the previous
    /// one's end.
    pub fn points_ahead(
        &self,
        mut lane: usize,
        mut s: f32,
        lane_fwd: bool,
        reach: f32,
    ) -> Option<(f32, Vec<(usize, f64)>)> {
        let mut walked = 0.0f32;
        for _ in 0..64 {
            let l = self.lanes.get(lane)?;
            walked += if lane_fwd { l.length() - s } else { s };
            if walked > reach {
                return None;
            }
            let next: &[usize] = if lane_fwd {
                &l.next
            } else {
                self.prev.get(lane).map_or(&[], |p| p.as_slice())
            };
            let rails: Vec<usize> = next
                .iter()
                .copied()
                .filter(|&i| self.lanes.get(i).is_some_and(|x| x.kind == LaneKind::Rail))
                .collect();
            let rails = self.direct_branches(&rails, lane_fwd);
            if rails.len() > 1 {
                let h0 = if lane_fwd {
                    l.at(l.length()).1
                } else {
                    l.at(0.0).1
                };
                let mut turns: Vec<(usize, f64)> = rails
                    .iter()
                    .map(|&i| {
                        let b = &self.lanes[i];
                        let h1 = if lane_fwd {
                            b.at(15.0f32.min(b.length())).1
                        } else {
                            b.at((b.length() - 15.0).max(0.0)).1
                        };
                        (
                            i,
                            wrap_deg(h1 - h0) as f64 * if lane_fwd { 1.0 } else { -1.0 },
                        )
                    })
                    .collect();
                turns.sort_by(|a, b| a.1.total_cmp(&b.1));
                return Some((walked, turns));
            }
            let &[n] = rails.as_slice() else { return None };
            lane = n;
            s = if lane_fwd {
                0.0
            } else {
                self.lanes[n].length()
            };
        }
        None
    }
}

/// The branch points are set to next, among `branches` (as [`Network::points_ahead`] gives
/// them) with the one set now (`set`, by its index): the one after it, left to right; points
/// not set to any branch go to the first one that is not the straightest. Its index, and
/// which way it goes from the straightest: "straight on", "to the left", "to the right".
pub fn next_branch(branches: &[(usize, f64)], set: Option<usize>) -> (usize, &'static str) {
    let straightest = branches
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.1.abs().total_cmp(&b.1.1.abs()))
        .map_or(0, |(k, _)| k);
    let next = (set.unwrap_or(straightest) + 1) % branches.len().max(1);
    let way = match branches.get(next).zip(branches.get(straightest)) {
        _ if next == straightest => "straight on",
        Some((n, s)) if n.1 < s.1 => "to the left",
        _ => "to the right",
    };
    (next, way)
}

/// The branches the points can be set to (`branches`, each with its `switch_set_to` in
/// `states`), and which of them is set. A track laid over a switch's path by another object
/// is a branch of the network but no way the points go: it has no state.
pub fn settable_branches(
    branches: &[(usize, f64)],
    states: &[Option<bool>],
) -> (Vec<(usize, f64)>, Option<usize>) {
    let (ways, set): (Vec<_>, Vec<_>) = branches
        .iter()
        .zip(states)
        .filter_map(|(b, s)| s.map(|s| (*b, s)))
        .unzip();
    let at = set.iter().position(|&s| s);
    (ways, at)
}

#[cfg(test)]
mod tests {
    use crate::traffic::{LaneBuilder, LaneKind, Network};
    use glam::DVec3;

    /// Points 30 m ahead: found within 50 m, the branches left to right; beyond reach none.
    #[test]
    fn the_points_ahead_are_found_with_their_branches_left_to_right() {
        let rail = |pts: Vec<DVec3>| LaneBuilder::polyline(pts, LaneKind::Rail, 1.435);
        let mut lanes = vec![
            rail(vec![DVec3::new(0.0, -40.0, 0.0), DVec3::new(0.0, 0.0, 0.0)]),
            rail(vec![
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(-5.0, 20.0, 0.0),
                DVec3::new(-30.0, 60.0, 0.0),
            ]),
            rail(vec![
                DVec3::new(0.0, 0.0, 0.0),
                DVec3::new(5.0, 20.0, 0.0),
                DVec3::new(30.0, 60.0, 0.0),
            ]),
        ];
        lanes[0].next = vec![2, 1];
        let net = Network {
            lanes,
            prev: vec![vec![], vec![0], vec![0]],
            ..Default::default()
        };
        let (dist, branches) = net.points_ahead(0, 10.0, true, 50.0).expect("the points");
        assert!((dist - 30.0).abs() < 1e-3, "{dist}");
        assert_eq!(
            branches.iter().map(|b| b.0).collect::<Vec<_>>(),
            vec![1, 2],
            "left first: {branches:?}"
        );
        assert!(branches[0].1 < 0.0 && branches[1].1 > 0.0, "{branches:?}");
        // (from the branch back towards them, they are no points: one way on)
        assert!(net.points_ahead(1, 30.0, false, 50.0).is_none());
        // 30 m away: beyond a reach of 20 m
        assert!(net.points_ahead(0, 10.0, true, 20.0).is_none());
        // set to neither branch: the first that is not the straightest; then on round
        let three = [(7, -20.0), (8, 1.0), (9, 25.0)];
        assert_eq!(super::next_branch(&three, None), (2, "to the right"));
        assert_eq!(super::next_branch(&three, Some(2)), (0, "to the left"));
        assert_eq!(super::next_branch(&three, Some(0)), (1, "straight on"));
    }

    /// A short connector piece and the spline after it are both "next" of the lane before:
    /// the spline is no way of its own, so these are no points.
    #[test]
    fn a_lane_another_leads_on_to_is_no_branch() {
        let rail = |pts: Vec<DVec3>| LaneBuilder::polyline(pts, LaneKind::Rail, 1.435);
        let mut lanes = vec![
            rail(vec![DVec3::new(0.0, -40.0, 0.0), DVec3::new(0.0, 0.0, 0.0)]),
            rail(vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 1.0, 0.0)]),
            rail(vec![DVec3::new(0.0, 1.0, 0.0), DVec3::new(0.0, 50.0, 0.0)]),
        ];
        lanes[0].next = vec![1, 2];
        lanes[1].next = vec![2];
        let net = Network {
            lanes,
            prev: vec![vec![], vec![0], vec![0, 1]],
            ..Default::default()
        };
        assert_eq!(net.direct_branches(&[1, 2], true), vec![1]);
        assert_eq!(net.direct_branches(&[1], true), vec![1]);
        assert!(net.points_ahead(0, 10.0, true, 50.0).is_none());
    }

    /// Points with a second straight track laid over them by another object (the triangle
    /// at Eberlinsee): J goes between the two ways of the points and skips that track.
    #[test]
    fn a_track_over_the_points_is_no_way_to_set_them() {
        let branches = [(10, -23.0), (11, 0.0), (12, 0.0)];
        let (ways, set) = super::settable_branches(&branches, &[Some(false), Some(true), None]);
        assert_eq!((ways.clone(), set), (vec![(10, -23.0), (11, 0.0)], Some(1)));
        assert_eq!(super::next_branch(&ways, set), (0, "to the left"));
        let (ways, set) = super::settable_branches(&branches, &[Some(true), Some(false), None]);
        assert_eq!(super::next_branch(&ways, set), (1, "straight on"));
        assert!(
            super::settable_branches(&branches, &[None, None, None])
                .0
                .is_empty()
        );
    }
}
