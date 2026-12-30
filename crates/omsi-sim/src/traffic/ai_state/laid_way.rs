//! The way a car lays out over its lanes, as one smooth curve, and the points of it.

use super::*;
use std::cell::Cell;

/// A short sequence of lanes the way runs along, with the lane the car is on at `cur`.
pub(super) struct LaneSeq {
    pub(super) lanes: [usize; PLAN_LANES + 2],
    pub(super) n: usize,
    pub(super) cur: usize,
    /// The segment the last point lay on (see `Lane::at_ext`).
    segment: Cell<usize>,
}

impl LaneSeq {
    /// Gap from the end of `lanes[i]` to the start of `lanes[i + 1]`, if they are linked
    /// (a gap of a few metres means they are not one road, and nothing is bent).
    fn gap(&self, net: &Network, i: usize) -> Option<DVec3> {
        let (a, b) = (&net.lanes[self.lanes[i]], &net.lanes[self.lanes[i + 1]]);
        let g = b.start() - a.end();
        (g.length() < 3.0).then_some(g)
    }

    /// Point and heading `u` metres into `lanes[i]` (beyond the ends of the first and last
    /// lane: straight on), with the joints on both sides smoothed.
    fn at(&self, net: &Network, i: usize, u: f32) -> (DVec3, f32) {
        let l = &net.lanes[self.lanes[i]];
        let (mut p, h) = l.at_ext(u, &self.segment);
        let w = |x: f32| 1.0 - smooth01(x / JOINT_BLEND);
        let (from_start, to_end) = (u.max(0.0), (l.length() - u).max(0.0));
        if i > 0 && from_start < JOINT_BLEND {
            if let Some(g) = self.gap(net, i - 1) {
                p -= g * (0.5 * w(from_start)) as f64;
            }
        }
        if i + 1 < self.n && to_end < JOINT_BLEND {
            if let Some(g) = self.gap(net, i) {
                p += g * (0.5 * w(to_end)) as f64;
            }
        }
        (p, h)
    }

    /// Lane index in `lanes` and distance along it, `d` metres from distance `s` of the
    /// current lane.
    pub(super) fn locate(&self, net: &Network, s: f32, d: f32) -> (usize, f32) {
        let mut i = self.cur;
        let mut u = s + d;
        while u < 0.0 && i > 0 {
            i -= 1;
            u += net.lanes[self.lanes[i]].length();
        }
        while i + 1 < self.n && u > net.lanes[self.lanes[i]].length() {
            u -= net.lanes[self.lanes[i]].length();
            i += 1;
        }
        (i, u)
    }

    /// Point and heading `d` metres from distance `s` of the current lane.
    fn point(&self, net: &Network, s: f32, d: f32) -> (DVec3, f32) {
        let (i, u) = self.locate(net, s, d);
        self.at(net, i, u)
    }

    pub(super) fn heading(&self, net: &Network, s: f32, d: f32) -> f32 {
        let (i, u) = self.locate(net, s, d);
        net.lanes[self.lanes[i]].heading_ext(u)
    }
}

/// The way of a car as it lies now, laid out once for many points of it (see
/// [`AiState::way_point`]).
pub struct Way<'a> {
    state: &'a AiState,
    net: &'a Network,
    seq: LaneSeq,
    change: Option<(LaneChange, LaneSeq)>,
}

impl Way<'_> {
    /// The point of the way `d` metres ahead of the car (see [`AiState::way_point`]).
    pub fn point(&self, d: f32) -> DVec3 {
        let (st, net) = (self.state, self.net);
        let (mut p, mut h) = self.seq.point(net, st.s, d);
        if let Some((c, seq)) = &self.change {
            let (pt, ht) = seq.point(net, c.s_to, d);
            // how far the change will have got by the time the car is `d` metres on
            let tau = (d - c.wait * st.speed.max(2.0)) / c.length;
            let k = smooth01(c.t + tau);
            p = p.lerp(pt, k as f64);
            h += wrap_deg(ht - h) * k;
        }
        let lat = st.lateral_at(st.odometer + d) + st.nudge_at(st.odometer + d);
        if lat.abs() > 1e-3 {
            let hr = (h as f64).to_radians();
            p += DVec3::new(hr.cos(), -hr.sin(), 0.0) * lat as f64;
        }
        p
    }
}

impl AiState {
    /// The lane sequence the car is driving along: where it came from, where it is, the plan.
    pub(super) fn seq(&self) -> LaneSeq {
        let mut q = LaneSeq {
            lanes: [0; PLAN_LANES + 2],
            n: 0,
            cur: 0,
            segment: Cell::new(0),
        };
        if let Some(p) = self.prev_lane {
            q.lanes[0] = p;
            q.n = 1;
        }
        q.cur = q.n;
        q.lanes[q.n] = self.lane;
        q.n += 1;
        for l in self.upcoming() {
            if q.n == q.lanes.len() {
                break;
            }
            q.lanes[q.n] = l;
            q.n += 1;
        }
        q
    }

    /// The lane sequence of the lane the car is changing to, with the way on it chose.
    pub(super) fn change_seq(&self, to: usize) -> LaneSeq {
        let mut q = LaneSeq {
            lanes: [0; PLAN_LANES + 2],
            n: 1,
            cur: 0,
            segment: Cell::new(0),
        };
        q.lanes[0] = to;
        for &l in &self.change_plan {
            if q.n == q.lanes.len() {
                break;
            }
            q.lanes[q.n] = l;
            q.n += 1;
        }
        q
    }

    /// The point of the car's way `d` metres ahead of it (behind for negative `d`): along
    /// its lanes with the joints smoothed, over to the new lane during a lane change, and
    /// out to the side where it pulls into a bay or round a parked car. The steering
    /// follows this curve; it has no steps, so neither does the car.
    pub fn way_point(&self, net: &Network, d: f32) -> DVec3 {
        self.way(net).point(d)
    }

    /// The rail lane `d` metres ahead of a rail vehicle's origin (behind it for negative `d`)
    /// and how far along it: by its plan ahead, behind it the lanes it came over, and before
    /// those the track that leads up to them. None past the end of the track.
    pub fn rail_at(&self, net: &Network, d: f32) -> Option<(usize, f32)> {
        let mut u = self.s + d;
        if u >= 0.0 {
            let seq = self.seq();
            let (i, u) = seq.locate(net, self.s, d);
            return Some((seq.lanes[i], u));
        }
        let (mut lane, mut came) = (self.lane, self.driven.iter().rev());
        // (a bounded number of lanes: a loop of lanes without length would never end)
        for _ in 0..256 {
            lane = match came.next() {
                Some(&l) => l,
                None => net.rail_before(lane)?,
            };
            u += net.lanes[lane].length();
            if u >= 0.0 {
                return Some((lane, u));
            }
        }
        None
    }

    /// The car's way, for asking many points of it (see [`AiState::way_point`]).
    pub fn way<'a>(&'a self, net: &'a Network) -> Way<'a> {
        Way {
            state: self,
            net,
            seq: self.seq(),
            change: self
                .change
                .filter(|c| c.to < net.lanes.len())
                .map(|c| (c, self.change_seq(c.to))),
        }
    }
}

impl Network {
    /// The rail lane before `lane` that runs on into it most nearly straight.
    pub fn rail_before(&self, lane: usize) -> Option<usize> {
        let start = self.lanes[lane].headings.first().copied().unwrap_or(0.0);
        let turn = |p: usize| {
            let end = self.lanes[p].headings.last().copied().unwrap_or(start);
            wrap_deg(start - end).abs()
        };
        (self.prev.get(lane)?.iter().copied())
            .filter(|&p| self.lanes[p].kind == LaneKind::Rail)
            .min_by(|&a, &b| turn(a).total_cmp(&turn(b)))
    }
}
