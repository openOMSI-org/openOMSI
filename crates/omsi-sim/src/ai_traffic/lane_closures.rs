//! Short-lived road restrictions. Stable map keys survive tile streaming.
//! No changes to the shared network, vehicle identities or timetable data.
use super::{TrafficSim, planning::lane_open_to};
use crate::traffic::{Lane, LaneKey, LaneKind};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct LaneClosures {
    owners: HashMap<u64, (f32, HashSet<LaneKey>)>,
    pub(super) active: HashSet<LaneKey>,
    incidents: HashSet<LaneKey>,
    pub(super) incident_gen: u64,
}

impl LaneClosures {
    fn rebuild(&mut self) {
        self.active.clear();
        for (_, keys) in self.owners.values() {
            self.active.extend(keys.iter().copied());
        }
    }

    pub(super) fn set_incidents(
        &mut self,
        keys: impl IntoIterator<Item = LaneKey>,
        generation: u64,
    ) {
        self.incidents.clear();
        self.incidents.extend(keys);
        self.incident_gen = generation;
    }

    pub(super) fn plugin_closed(&self, key: &LaneKey) -> bool {
        self.active.contains(key)
    }

    fn closed(&self, lane: &Lane) -> bool {
        lane.kind == LaneKind::Street
            && lane
                .key
                .is_some_and(|k| self.active.contains(&k) || self.incidents.contains(&k))
    }
}

impl TrafficSim {
    /// Replace this plugin's restrictions. Stop renewing to release them after five
    /// simulation seconds, including when a plugin is disabled or fails.
    pub fn set_lane_closures(&mut self, owner: u64, keys: impl IntoIterator<Item = LaneKey>) {
        let c = &mut self.lane_closures;
        let keys: HashSet<_> = keys.into_iter().collect();
        if keys.is_empty() {
            if c.owners.remove(&owner).is_none() {
                return;
            }
        } else {
            let lease = c.owners.entry(owner).or_default();
            lease.0 = self.time + 5.0;
            if lease.1 == keys {
                return;
            }
            lease.1 = keys;
        }
        c.rebuild();
    }

    pub fn lane_closed(&self, index: usize) -> bool {
        (!self.lane_closures.active.is_empty() || !self.lane_closures.incidents.is_empty())
            && self
                .net
                .lanes
                .get(index)
                .is_some_and(|l| self.lane_closures.closed(l))
    }

    // Only the first step of a continuous lateral path to an open lane.
    // Re-evaluate the next step after normal signalling and gap checks.
    pub(super) fn escape_lane(&self, i: usize) -> Option<(usize, i32)> {
        let start = self.cars[i].state.lane;
        if !self.lane_closed(start) {
            return None;
        }
        let mut sides = [(Some(start), 1, None), (Some(start), 2, None)];
        if !self.net.left_hand {
            sides.reverse();
        }
        for _ in 0..8 {
            for (at, dir, first) in &mut sides {
                let Some(idx) = *at else { continue };
                let l = &self.net.lanes[idx];
                *at = (if *dir == 1 { l.left } else { l.right })
                    .filter(|&k| k != start && self.open_to(i, k));
                if let Some(k) = *at {
                    let step = *first.get_or_insert(k);
                    if !self.lane_closed(k) {
                        return Some((step, *dir));
                    }
                }
            }
        }
        None
    }

    pub(super) fn update_lane_closures(&mut self) {
        let closures = &mut self.lane_closures;
        if closures.owners.is_empty() && closures.incidents.is_empty() {
            return;
        }
        if !closures.owners.is_empty() {
            let n = closures.owners.len();
            closures.owners.retain(|_, (until, _)| *until > self.time);
            if n != closures.owners.len() {
                closures.rebuild();
            }
        }
        if closures.active.is_empty() && closures.incidents.is_empty() {
            return;
        }
        let net = &self.net;
        for car in &mut self.cars {
            let st = &mut car.state;
            if st.route.is_empty() || st.change.is_some() || !closures.closed(&net.lanes[st.lane]) {
                continue;
            }
            let at = st.route_index;
            if st.route.get(at) != Some(&st.lane) {
                continue;
            }
            let mut end = at + 1;
            while end < st.route.len() && closures.closed(&net.lanes[st.route[end]]) {
                end += 1;
            }
            if end >= st.route.len()
                || car
                    .bus
                    .iter()
                    .any(|b| b.stops.iter().any(|s| (at..=end).contains(&s.ri)))
            {
                continue;
            }
            // Advance a planned merge from the exit to the entrance. Only replace
            // consecutive longitudinal edges and rejoin at the exact same index.
            // Never cut out a stop or introduce a disconnected route.
            for left in [true, false] {
                let beside = |idx: usize| {
                    let l = &net.lanes[idx];
                    if left { l.left } else { l.right }
                };
                if st.route.get(end + 1).copied() != beside(st.route[end])
                    || end + 1 >= st.route.len()
                {
                    continue;
                }
                let Some(path): Option<Vec<_>> = st.route[at..end]
                    .iter()
                    .map(|&idx| {
                        beside(idx).filter(|&k| {
                            !closures.closed(&net.lanes[k]) && lane_open_to(&net.lanes[k], st)
                        })
                    })
                    .collect()
                else {
                    continue;
                };
                if path
                    .iter()
                    .copied()
                    .zip(path.iter().copied().skip(1).chain([st.route[end + 1]]))
                    .any(|(a, b)| !net.lanes[a].next.contains(&b) || closures.closed(&net.lanes[b]))
                {
                    continue;
                }
                st.route[at + 1..=end].copy_from_slice(&path);
                st.plan_next(net);
                break;
            }
        }
    }
}
