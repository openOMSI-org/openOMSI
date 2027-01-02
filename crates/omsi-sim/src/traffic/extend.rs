//! Growing the network as the map streams in.

use super::*;

/// Growing the network while the map streams in: the lanes of newly loaded tiles are
/// appended (existing indices stay valid for the cars and routes that hold them) and linked
/// to what is there, with the same rules as [`Network::link`].
/// How near (m) a lane's end and the next one's start must lie to be linked: what the game
/// links its road network with, and what a driving choice measures short paths against.
pub const LINK_TOLERANCE: f64 = 1.5;

/// Two lanes this near (m) are one laid on the other.
const LAID_ON: f64 = 1.0;

/// Does no random traffic use the lane?
fn closed(l: &Lane) -> bool {
    l.density <= 0.0 && l.group_density.iter().all(|g| g.1 <= 0.0)
}

impl Network {
    /// Append `new` lanes and link them. Returns the range of their indices.
    pub fn extend(&mut self, new: Vec<Lane>, tol: f64) -> std::ops::Range<usize> {
        let first = self.lanes.len();
        if new.is_empty() {
            return first..first;
        }
        if first == 0 {
            self.lanes = new;
            self.link(tol);
            return 0..self.lanes.len();
        }
        // (a list that doubles held up to twice a big town's lanes, and as much again as it
        // moved: an eighth to spare)
        if self.lanes.capacity() - first < new.len() {
            self.lanes.reserve_exact(new.len() + first / 8);
        }
        self.lanes.extend(new);
        let end = self.lanes.len();
        for i in first..end {
            if let Some(k) = self.lanes[i].key {
                self.by_key.entry(k).or_default().push(i);
            }
            self.start_grid
                .entry(Self::grid_cell(self.lanes[i].start()))
                .or_default()
                .push(i);
            for c in Self::lane_cells(&self.lanes[i]) {
                self.grid.entry(c).or_default().push(i);
            }
        }
        // neighbouring lanes of the new splines
        let mut by_spline: HashMap<((i32, i32), i64, bool), Vec<usize>> = HashMap::new();
        for i in first..end {
            let l = &self.lanes[i];
            if let (Some(k), 1, LaneKind::Street) = (l.key, l.source, l.kind) {
                by_spline
                    .entry((k.tile, k.id, l.reversed))
                    .or_default()
                    .push(i);
            }
        }
        for (_, mut list) in by_spline {
            list.sort_by(|a, b| self.lanes[*a].offset.total_cmp(&self.lanes[*b].offset));
            for w in list.windows(2) {
                let (a, b) = (w[0], w[1]);
                let gap = self.lanes[b].offset - self.lanes[a].offset;
                if gap > 1.5 && gap < 6.0 {
                    if self.lanes[a].reversed {
                        self.lanes[a].left = Some(b);
                        self.lanes[b].right = Some(a);
                    } else {
                        self.lanes[a].right = Some(b);
                        self.lanes[b].left = Some(a);
                    }
                }
            }
        }
        self.open_covered_lanes(first);
        // Find possible predecessors as well as successors so a streamed signal
        // lane can replace a direct link that was made before it was loaded.
        let near = |net: &Network, p: DVec3| -> Vec<usize> {
            let c = (
                (p.x / GRID_CELL).floor() as i32,
                (p.y / GRID_CELL).floor() as i32,
            );
            let mut out: Vec<usize> = Vec::new();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(list) = net.grid.get(&(c.0 + dx, c.1 + dy)) {
                        out.extend(list.iter().copied());
                    }
                }
            }
            out.sort_unstable();
            out.dedup();
            out
        };
        let mut sources: Vec<usize> = (first..end).collect();
        for to in first..end {
            for from in near(self, self.lanes[to].start()) {
                if from < first && self.can_link(from, to, tol) {
                    sources.push(from);
                }
            }
        }
        sources.sort_unstable();
        sources.dedup();

        self.prev.resize(end, Vec::new());
        for from in sources {
            let candidates = near(self, self.lanes[from].end());
            let next = self.link_targets(from, candidates, tol);
            let previous = std::mem::replace(&mut self.lanes[from].next, next.clone());
            for to in previous.iter().copied().filter(|to| !next.contains(to)) {
                self.prev[to].retain(|&source| source != from);
            }
            for to in next.iter().copied().filter(|to| !previous.contains(to)) {
                if !self.prev[to].contains(&from) {
                    self.prev[to].push(from);
                }
            }
        }
        // meeting places and footpath crossings inside the new junction objects, and how far
        // every lane now leads (a dead end may go on into the new tiles)
        self.conflicts_from(first);
        self.update_reach_from(first);
        let reopened = self.reopened.clone();
        self.carry_limits((first..end).chain(reopened));
        first..end
    }

    /// Some maps close lanes of a road (traffic density 0) and lay splines of their own exactly
    /// on them for the traffic (Grande Porto 2022's motorways). Nobody could change lanes
    /// there: the lane driven on had no neighbour. The road's own lanes take the traffic back,
    /// and the splines laid on them are closed instead (#5544, #5545). Looks at the lanes from
    /// `first` on, and again at those that went on into tiles not loaded then.
    pub(crate) fn open_covered_lanes(&mut self, first: usize) {
        self.reopened.clear();
        let again = std::mem::take(&mut self.half_covered);
        for i in again.into_iter().chain(first..self.lanes.len()) {
            let l = &self.lanes[i];
            let starts = if !closed(l) {
                self.same_start(i, l.start(), true)
            } else if l.left.is_some() || l.right.is_some() {
                vec![i]
            } else {
                continue;
            };
            for x in starts {
                let over = self.same_start(x, self.lanes[x].start(), false);
                let found = over.iter().find_map(|&y| self.laid_over(x, y));
                let Some((road, laid)) = found else {
                    if !over.is_empty() && !self.half_covered.contains(&x) {
                        self.half_covered.push(x);
                    }
                    continue;
                };
                self.half_covered.retain(|&h| h != x);
                let changed = road.iter().map(|r| r.0).chain(laid.iter().copied());
                self.reopened.extend(changed.filter(|&l| l < first));
                // (the groups' own rules too: without one a group takes the map's default)
                let shut = self.lanes[x].clone();
                for (x, y) in road {
                    let y = self.lanes[y].clone();
                    let x = &mut self.lanes[x];
                    x.took_over = true;
                    x.density = y.density;
                    x.group_density = y.group_density;
                    x.speed_limit_kmh = y.speed_limit_kmh;
                    x.limit_carried = y.limit_carried;
                    x.priority = y.priority;
                    x.no_cars = y.no_cars;
                    x.rule_bus = y.rule_bus;
                    x.rule_trucks = y.rule_trucks;
                    x.no_overtaking |= y.no_overtaking;
                }
                for y in laid {
                    self.lanes[y].density = shut.density;
                    self.lanes[y].group_density = shut.group_density.clone();
                }
            }
        }
    }

    /// The closed lanes of a road from `x` on, each with the lane laid on it, and all those
    /// laid there from `y` on, up to where both ways end together. None when they do not.
    fn laid_over(&self, x: usize, y: usize) -> Option<(Vec<(usize, usize)>, Vec<usize>)> {
        let (mut road, mut laid) = (vec![(x, y)], vec![y]);
        let (mut last_x, mut last_y) = (x, y);
        let (mut to_x, mut to_y) = (self.lanes[x].length(), self.lanes[y].length());
        let on = |p: DVec3, l: usize| {
            let near = self.lanes[l].nearest_point(p);
            near.is_some_and(|(_, d)| d < LAID_ON)
        };
        while road.len() + laid.len() < 32 {
            let (a, b) = (&self.lanes[last_x], &self.lanes[last_y]);
            if (a.end() - b.end()).length() < LINK_TOLERANCE {
                let both =
                    on(a.at(a.length() * 0.5).0, last_y) || on(b.at(b.length() * 0.5).0, last_x);
                return both.then_some((road, laid));
            }
            if to_x < to_y {
                if !on(a.end(), last_y) {
                    return None;
                }
                last_x = *self.same_start(last_x, a.end(), true).first()?;
                to_x += self.lanes[last_x].length();
                road.push((last_x, last_y));
            } else {
                if !on(b.end(), last_x) {
                    return None;
                }
                last_y = *self.same_start(last_y, b.end(), false).first()?;
                to_y += self.lanes[last_y].length();
                laid.push(last_y);
            }
        }
        None
    }

    /// The lanes that start at `p` the way lane `like` runs there: those of a road's closed
    /// lanes with another beside it (`shut`), or the open ones on their own.
    fn same_start(&self, like: usize, p: DVec3, shut: bool) -> Vec<usize> {
        let l = &self.lanes[like];
        if l.source != 1 || l.kind != LaneKind::Street {
            return Vec::new();
        }
        let heading = l
            .nearest_point(p)
            .map_or(l.start_heading(), |(s, _)| l.at(s).1);
        let (cx, cy) = Self::grid_cell(p);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
            .filter_map(|c| self.start_grid.get(&c))
            .flatten()
            .copied()
            .filter(|&j| {
                let o = &self.lanes[j];
                j != like
                    && o.source == 1
                    && o.kind == LaneKind::Street
                    && closed(o) == shut
                    && (o.left.is_some() || o.right.is_some()) == shut
                    && (o.start() - p).length() < LAID_ON
                    && wrap_deg(o.start_heading() - heading).abs() < 10.0
            })
            .collect()
    }

    /// Appending lanes can only change the reach of those lanes and their predecessors.
    /// An outgoing edge into the rest of the network uses its already settled reach. This
    /// avoids rewalking every loaded tile whenever the streamer adds a small batch.
    fn update_reach_from(&mut self, first: usize) {
        if self.reach.len() != first {
            self.update_reach();
            return;
        }
        let mut affected: hashbrown::HashSet<usize> = (first..self.lanes.len()).collect();
        let mut pending: Vec<usize> = affected.iter().copied().collect();
        while let Some(i) = pending.pop() {
            // The vector-based full pass is cheaper once much of the network leads
            // into this tile (for example a strongly connected city grid).
            if affected.len() > self.lanes.len() / 4 {
                self.update_reach();
                return;
            }
            for &p in &self.prev[i] {
                if affected.insert(p) {
                    pending.push(p);
                }
            }
        }
        self.reach.resize(self.lanes.len(), REACH_MAX);
        self.dropped.clear();
        self.dropped.resize_with(self.lanes.len(), Default::default);
        let counts = |i: usize, j: usize| !self.lanes[j].no_cars || self.lanes[i].no_cars;
        let mut waiting: HashMap<usize, usize> = affected
            .iter()
            .map(|&i| {
                (
                    i,
                    self.lanes[i]
                        .next
                        .iter()
                        .filter(|&&j| affected.contains(&j) && counts(i, j))
                        .count(),
                )
            })
            .collect();
        let mut ready: Vec<usize> = waiting
            .iter()
            .filter_map(|(&i, &n)| (n == 0).then_some(i))
            .collect();
        for &i in &affected {
            self.reach[i] = REACH_MAX;
        }
        while let Some(i) = ready.pop() {
            let l = &self.lanes[i];
            let best = l
                .next
                .iter()
                .filter(|&&j| counts(i, j))
                .map(|&j| self.reach[j])
                .fold(self.beyond(i), f32::max);
            self.reach[i] = (l.length() + best).min(REACH_MAX);
            for &p in &self.prev[i] {
                if counts(p, i) {
                    if let Some(n) = waiting.get_mut(&p) {
                        *n = n.saturating_sub(1);
                        if *n == 0 {
                            ready.push(p);
                        }
                    }
                }
            }
        }
    }

    /// Like [`nearest_lane`](Self::nearest_lane), but only among the lanes in the grid cells
    /// around `p` (a cell is [`GRID_CELL`]): None when there are none there, never a search
    /// of the whole network.
    pub fn nearest_lane_near(&self, p: DVec3, kind: LaneKind) -> Option<(usize, f32, f64)> {
        let (cx, cy) = Self::grid_cell(p);
        let mut best: Option<(usize, f32, f64)> = None;
        let mut seen: Vec<usize> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(list) = self.grid.get(&(cx + dx, cy + dy)) else {
                    continue;
                };
                for &i in list {
                    if seen.contains(&i) {
                        continue;
                    }
                    seen.push(i);
                    let l = &self.lanes[i];
                    if l.kind != kind {
                        continue;
                    }
                    if let Some((s, d)) = l.nearest_point(p) {
                        if best.map(|b| d < b.2).unwrap_or(true) {
                            best = Some((i, s, d));
                        }
                    }
                }
            }
        }
        best
    }

    /// The nearest lane of `kind` within `max_dist` of `p` that runs within `max_turn`
    /// degrees of `heading` there (a vehicle's own lane, not the one beside it going the
    /// other way): (lane, distance along it, distance to it).
    pub fn lane_along(
        &self,
        p: DVec3,
        heading: f64,
        kind: LaneKind,
        max_dist: f64,
        max_turn: f64,
    ) -> Option<(usize, f32, f64)> {
        let (cx, cy) = Self::grid_cell(p);
        let mut best: Option<(usize, f32, f64)> = None;
        let mut seen: Vec<usize> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(list) = self.grid.get(&(cx + dx, cy + dy)) else {
                    continue;
                };
                for &i in list {
                    let l = &self.lanes[i];
                    let reach = best.map_or(max_dist, |b| b.2.min(max_dist));
                    if l.kind != kind || !l.may_reach(p, reach) || seen.contains(&i) {
                        continue;
                    }
                    seen.push(i);
                    let Some((s, d)) = l.nearest_point(p) else {
                        continue;
                    };
                    if d > max_dist || best.map(|b| d >= b.2).unwrap_or(false) {
                        continue;
                    }
                    let turn = (l.at(s).1 as f64 - heading + 540.0).rem_euclid(360.0) - 180.0;
                    if turn.abs() <= max_turn {
                        best = Some((i, s, d));
                    }
                }
            }
        }
        best
    }

    /// The grid cell `p` lies in.
    pub fn grid_cell(p: DVec3) -> (i32, i32) {
        (
            (p.x / GRID_CELL).floor() as i32,
            (p.y / GRID_CELL).floor() as i32,
        )
    }

    /// The grid cells a lane's points touch (see [`Network::build_grid`]).
    pub fn lane_cells(l: &Lane) -> Vec<(i32, i32)> {
        let mut cells: Vec<(i32, i32)> = Vec::new();
        // (a set beside the list: GPM's TCSP8.sco has a path 968 km long, 19 613 cells searched one by one)
        let mut seen: hashbrown::HashSet<(i32, i32)> = hashbrown::HashSet::new();
        for w in l.points.windows(2) {
            let n = ((w[1] - w[0]).truncate().length() / (GRID_CELL * 0.5))
                .ceil()
                .max(1.0) as usize;
            for k in 0..=n {
                let q = w[0].lerp(w[1], k as f64 / n as f64);
                let c = (
                    (q.x / GRID_CELL).floor() as i32,
                    (q.y / GRID_CELL).floor() as i32,
                );
                if seen.insert(c) {
                    cells.push(c);
                }
            }
        }
        if l.points.len() == 1 {
            cells.push((
                (l.points[0].x / GRID_CELL).floor() as i32,
                (l.points[0].y / GRID_CELL).floor() as i32,
            ));
        }
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lane_along_a_heading_is_the_one_going_that_way() {
        let north = LaneBuilder::arc(
            DVec3::new(0.0, 0.0, 0.0),
            0.0,
            100.0,
            0.0,
            0.0,
            LaneKind::Street,
            3.0,
        );
        let south = LaneBuilder::arc(
            DVec3::new(3.5, 100.0, 0.0),
            180.0,
            100.0,
            0.0,
            0.0,
            LaneKind::Street,
            3.0,
        );
        let mut net = Network {
            lanes: vec![north, south],
            ..Default::default()
        };
        net.build_grid();
        let p = DVec3::new(3.0, 50.0, 0.0);
        assert_eq!(
            net.nearest_lane(p, LaneKind::Street).map(|f| f.0),
            Some(1),
            "the nearest is the southbound"
        );
        assert_eq!(
            net.lane_along(p, 0.0, LaneKind::Street, 25.0, 75.0)
                .map(|f| f.0),
            Some(0),
            "dragged north: the northbound"
        );
        assert_eq!(
            net.lane_along(p, 180.0, LaneKind::Street, 25.0, 75.0)
                .map(|f| f.0),
            Some(1)
        );
        assert_eq!(
            net.lane_along(p, 90.0, LaneKind::Street, 25.0, 75.0),
            None,
            "across the road: none"
        );
        assert_eq!(
            net.lane_along(
                DVec3::new(60.0, 50.0, 0.0),
                0.0,
                LaneKind::Street,
                25.0,
                75.0
            ),
            None,
            "too far"
        );
    }

    /// Passing over the lanes that lie too far off finds the lane a look at each of them does.
    #[test]
    fn the_lane_along_is_the_one_a_look_at_every_lane_finds() {
        let mut net = Network::default();
        for k in 0..60 {
            let (x, y) = ((k * 37 % 211) as f64, (k * 53 % 197) as f64);
            let mut lane = LaneBuilder::arc(
                DVec3::new(x, y, (k % 3) as f64),
                (k * 71 % 360) as f64,
                8.0 + (k * 29 % 140) as f64,
                [0.0, 25.0, -40.0][k % 3],
                0.0,
                LaneKind::Street,
                3.0,
            );
            // (as a deformed junction's: raised after it was measured)
            for (n, q) in lane.points.iter_mut().enumerate() {
                q.z += n as f64 * 0.3;
            }
            net.lanes.push(lane);
        }
        net.build_grid();
        let every_lane = |p: DVec3, heading: f64, max_dist: f64| {
            let (cx, cy) = Network::grid_cell(p);
            let mut best: Option<(usize, f32, f64)> = None;
            for cell in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy))) {
                for &i in net.grid.get(&cell).into_iter().flatten() {
                    let (s, d) = net.lanes[i].nearest_point(p).unwrap();
                    let turn = (net.lanes[i].at(s).1 as f64 - heading + 540.0).rem_euclid(360.0);
                    if d <= max_dist && best.is_none_or(|b| d < b.2) && (turn - 180.0).abs() <= 45.0
                    {
                        best = Some((i, s, d));
                    }
                }
            }
            best
        };
        let mut found = 0;
        for k in 0..4000 {
            let p = DVec3::new((k * 7 % 260) as f64, (k * 13 % 250) as f64, (k % 4) as f64);
            let (heading, reach) = ((k * 17 % 360) as f64, [2.5, 4.0, 25.0][k % 3]);
            let want = every_lane(p, heading, reach);
            found += want.is_some() as usize;
            assert_eq!(
                net.lane_along(p, heading, LaneKind::Street, reach, 45.0),
                want
            );
        }
        assert!(found > 200, "{found}");
    }
}
