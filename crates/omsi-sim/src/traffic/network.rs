//! Questions to the whole network and its linking: neighbouring and opposite lanes, the
//! conflicts and who yields, reach, the start grid and the shortest path.

use super::*;

impl Network {
    pub(super) fn can_link(&self, from: usize, to: usize, tol: f64) -> bool {
        let (Some(a), Some(b)) = (self.lanes.get(from), self.lanes.get(to)) else {
            return false;
        };
        if from == to || a.kind != b.kind {
            return false;
        }
        let near = |p: DVec3, q: DVec3| p.distance_squared(q) < 0.05 * 0.05;
        // A short lane's copy starts within `tol` of its end: the two would lead only round.
        if near(a.start(), b.start()) && near(a.end(), b.end()) && !near(a.start(), a.end()) {
            return false;
        }
        let (e, s) = (a.end(), b.start());
        (s - e).truncate().length() <= tol
            && wrap_deg(b.start_heading() - a.end_heading()).abs() < 40.0
            && (s.z - e.z).abs() < 3.0
    }

    /// The lanes among `candidates` that `from` leads into.
    ///
    /// A direct link is kept only when it does not skip a signalized lane that joins both
    /// ends. The skipped lane starts nearer to `from`'s end than the one after it: a
    /// signalized lane laid over `from` itself starts a whole lane back and is not skipped.
    /// (A 1 m pair of points with a light for each way is two such lanes. Each took the
    /// other for the lane it skipped, so they led only into one another, and a tram on them
    /// never got off: #5038.)
    ///
    /// Rails meet end to start (a fork's branches all start at one point): a start clearly
    /// farther off than the nearest one is another track's.
    pub(super) fn link_targets(&self, from: usize, candidates: Vec<usize>, tol: f64) -> Vec<usize> {
        let Some(lane) = self.lanes.get(from) else {
            return Vec::new();
        };
        let e = lane.end();
        let gap = |j: usize| (self.lanes[j].start() - e).truncate().length();
        let mut found: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|&to| {
                self.can_link(from, to, tol)
                    && (self.lanes[to].traffic_light.is_some()
                        || !candidates.iter().any(|&via| {
                            via != to
                                && self.lanes[via].traffic_light.is_some()
                                && gap(via) < gap(to)
                                && self.lanes[via].allows_every_vehicle_allowed_by(&self.lanes[to])
                                && self.can_link(from, via, tol)
                                && self.can_link(via, to, tol)
                        }))
            })
            .collect();
        if lane.kind == LaneKind::Rail && found.len() > 1 {
            let nearest = found.iter().map(|&j| gap(j)).fold(f64::INFINITY, f64::min);
            found.retain(|&j| gap(j) <= nearest + 0.3);
        }
        found
    }

    /// The sign of a lateral offset (positive to the right) towards the oncoming lane:
    /// -1 on the right-hand side of the road, +1 on a left-hand-traffic map.
    pub fn oncoming_sign(&self) -> f32 {
        if self.left_hand { 1.0 } else { -1.0 }
    }

    /// Lane with the given key, preferring the direction flag.
    pub fn find(&self, key: LaneKey, reversed: Option<bool>) -> Option<usize> {
        let list = self.by_key.get(&key)?;
        match reversed {
            Some(r) => list
                .iter()
                .copied()
                .find(|&i| self.lanes[i].reversed == r)
                .or_else(|| list.first().copied()),
            None => list.first().copied(),
        }
    }

    /// Does `b` run beside `a` from about where `a` starts - another lane of the same spline,
    /// or the other branch of a fork in the same junction - without `a` leading into it? A
    /// timetable track that lists two such paths one after the other changes lanes there
    /// (Spandau's line 92 moves from lane 5 to lane 6 of a six-lane Falkenseer Chaussee
    /// piece that way); driving `a` to its end first and then starting `b` sent the bus
    /// 30 m back and sideways.
    ///
    /// Or `b` runs beside a stretch of `a` without starting where it does: a bus lane or
    /// stop lane of a junction object that begins before or after the lane the route came
    /// in on (Spandau's Klosterstraße, Heerstraße and Altstädter Ring junctions: the station
    /// link reaches the stop on the through lane, the next one leaves from the stop lane
    /// beside it). Driven one after the other the bus jumped up to 58 m back.
    pub fn parallel(&self, a: usize, b: usize) -> bool {
        let (Some(la), Some(lb)) = (self.lanes.get(a), self.lanes.get(b)) else {
            return false;
        };
        if a == b || la.next.contains(&b) {
            return false;
        }
        let same = match (la.key, lb.key) {
            (Some(x), Some(y)) => x.tile == y.tile && x.id == y.id && x.path != y.path,
            _ => false,
        };
        if same
            && (lb.start() - la.start()).truncate().length() < 8.0
            && (lb.start().z - la.start().z).abs() < 1.0
            && wrap_deg(lb.start_heading() - la.start_heading()).abs() < 45.0
        {
            return true;
        }
        // (a lane of another spline beside it counts as well: mod maps lay a bus lane or a
        // second carriageway as splines of their own, and Novi Sad's tracks change onto
        // them 30 m before the lane they come in on ends)
        self.beside(la, lb)
    }

    /// A route can name two branches of the same junction as a lane change, even after
    /// the branches have parted. Only begin the manoeuvre while their centres are still
    /// beside one another at the vehicle and a little way ahead.
    pub fn route_change_locally_possible(&self, a: usize, b: usize, s: f32) -> bool {
        let (Some(la), Some(lb)) = (self.lanes.get(a), self.lanes.get(b)) else {
            return false;
        };
        let end = la.length();
        if s >= end - 3.0 {
            return false;
        }
        for along in [s, (s + 6.0).min(end)] {
            let (p, h) = la.at(along);
            let Some((sb, distance)) = lb.nearest_point(p) else {
                return false;
            };
            let (q, hb) = lb.at(sb);
            if distance > 5.5
                || (p.z - q.z).abs() > 1.0
                || wrap_deg(hb - h).abs() > 30.0
                || sb >= lb.length() - 1.0
            {
                return false;
            }
        }
        true
    }

    /// If the target lane is occupied, wait before the two lanes part so the change
    /// remains possible when a gap opens. Waiting at the end of the source lane is too
    /// late for a junction fork or a bus lane that peels away before that end.
    pub fn route_change_wait_distance(&self, a: usize, b: usize, s: f32) -> f32 {
        let end = self.lanes[a].length();
        let mut probe = s + 2.0;
        while probe < end && probe < s + 100.0 {
            if !self.route_change_locally_possible(a, b, probe) {
                return (probe - s - 8.0).max(0.0);
            }
            probe += 2.0;
        }
        (end - s - 1.0).max(0.0)
    }

    /// Does lane `b` run beside `a` (a lane's width or so to the side, the same way) along
    /// at least 8 m of it?
    fn beside(&self, la: &Lane, lb: &Lane) -> bool {
        let n = 8;
        let (mut along, step) = (0.0f32, la.length() / n as f32);
        for i in 0..=n {
            let s = la.length() * i as f32 / n as f32;
            let (p, h) = la.at(s);
            let Some((sb, d)) = lb.nearest_point(p) else {
                continue;
            };
            let inside = sb > 0.5 && sb < lb.length() - 0.5;
            // (on the same level: a track or road under a bridge lies a few metres off in 3D
            // too, and a train "changed lanes" down onto the line under its viaduct)
            let (q, hb) = lb.at(sb);
            let level = (q.z - p.z).abs() < 1.0;
            if inside && level && d > 0.8 && d < 5.5 && wrap_deg(hb - h).abs() < 30.0 {
                along += step;
            }
        }
        along >= 8.0 - 1e-3
    }

    /// Where on lane `b`, beside `a` (see `parallel`), the car at distance `s` along `a` is.
    /// Even lanes that start together can have very different lengths after a fork: mapping
    /// by their length ratio would aim a lane change far ahead on the longer branch.
    pub fn beside_s(&self, a: usize, b: usize, s: f32) -> f32 {
        let (la, lb) = (&self.lanes[a], &self.lanes[b]);
        if (lb.start() - la.start()).truncate().length() < 8.0 {
            if let Some((at, _)) = lb.nearest_point(la.at(s.clamp(0.0, la.length())).0) {
                return at;
            }
        }
        (s + self.beside_delta(a, b)).clamp(0.0, lb.length())
    }

    /// How much further along `b` than along `a` a point beside both lies (see `parallel`):
    /// 0 for lanes that start together, the distance `b` starts before `a` (positive) or
    /// after it (negative) otherwise.
    pub fn beside_delta(&self, a: usize, b: usize) -> f32 {
        let (la, lb) = (&self.lanes[a], &self.lanes[b]);
        if (lb.start() - la.start()).truncate().length() < 8.0 {
            return 0.0;
        }
        match la.nearest_point(lb.start()) {
            Some((sa, _)) if sa > 0.5 => -sa,
            _ => lb
                .nearest_point(la.start())
                .map(|(sb, _)| sb)
                .unwrap_or(0.0),
        }
    }

    /// Point on a lane sequence closest to `p`: (index into `route`, distance along that lane).
    pub fn project_on_route(&self, route: &[usize], p: DVec3) -> Option<(usize, f32)> {
        self.project_on_route_lateral(route, p)
            .map(|(ri, s, _)| (ri, s))
    }

    /// Like `project_on_route`, plus the lateral offset of `p` from the lane (m, right of
    /// the driving direction positive).
    pub fn project_on_route_lateral(&self, route: &[usize], p: DVec3) -> Option<(usize, f32, f32)> {
        let mut best: Option<(usize, f32, f64, f32)> = None;
        for (ri, &li) in route.iter().enumerate() {
            let l = &self.lanes[li];
            for k in 0..l.points.len().saturating_sub(1) {
                let a = l.points[k];
                let b = l.points[k + 1];
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                let q = a + ab * t;
                let d = (q - p).truncate().length();
                if best.map(|b| d < b.2).unwrap_or(true) {
                    let dir = ab.truncate().normalize_or_zero();
                    let rel = (p - q).truncate();
                    // right vector of (dir.x, dir.y) is (dir.y, -dir.x)
                    let lateral = (rel.x * dir.y - rel.y * dir.x) as f32;
                    best = Some((
                        ri,
                        l.dist[k] + (l.dist[k + 1] - l.dist[k]) * t as f32,
                        d,
                        lateral,
                    ));
                }
            }
        }
        best.map(|(ri, s, _, lat)| (ri, s, lat))
    }

    /// Where a bus stop at `p` lies on `route`: like [`Network::project_on_route_lateral`],
    /// but among the points within `reach` (when given) and not before route index
    /// `from`, a lane with the stop on its kerb side (right, or left with left-hand traffic)
    /// goes before a nearer one with the stop across it - a route back along the same
    /// street passes each stop twice, once from the other side, and the bus stopped at the
    /// stop across the road on its way out. Falls back to the nearest point.
    pub fn project_stop_on_route(
        &self,
        route: &[usize],
        p: DVec3,
        reach: Option<f64>,
        from: usize,
    ) -> Option<(usize, f32, f32)> {
        self.project_stop_on_route_side(route, p, reach, from, 0)
    }

    /// The same for a platform opposite the usual kerb (1), or either side (2).
    /// The side is the stop object's OMSI value, relative to the map's traffic hand.
    pub fn project_stop_on_route_side(
        &self,
        route: &[usize],
        p: DVec3,
        reach: Option<f64>,
        from: usize,
        side: u8,
    ) -> Option<(usize, f32, f32)> {
        self.project_stop(route, p, reach, (from, 0.0), side, false)
            .or_else(|| {
                (from > 0)
                    .then(|| self.project_stop(route, p, reach, (0, 0.0), side, false))
                    .flatten()
            })
    }

    /// The first serving pass at or after the previous stop, for duty starts.
    pub fn first_stop_on_route(
        &self,
        route: &[usize],
        p: DVec3,
        reach: f64,
        from: (usize, f32),
        side: u8,
    ) -> Option<(usize, f32, f32)> {
        self.project_stop(route, p, Some(reach), from, side, true)
    }

    fn project_stop(
        &self,
        route: &[usize],
        p: DVec3,
        reach: Option<f64>,
        from: (usize, f32),
        side: u8,
        ordered: bool,
    ) -> Option<(usize, f32, f32)> {
        // (index, s, distance, lateral) of the best on the platform side, and of any
        let mut kerb: Option<(usize, f32, f64, f32)> = None;
        let mut any: Option<(usize, f32, f64, f32)> = None;
        let mut first_any: Option<(usize, f32, f64, f32)> = None;
        for (ri, &li) in route.iter().enumerate().skip(from.0) {
            let mut first = None;
            let l = &self.lanes[li];
            for k in 0..l.points.len().saturating_sub(1) {
                let a = l.points[k];
                let b = l.points[k + 1];
                let ab = b - a;
                let projection = (p - a).dot(ab) / ab.length_squared().max(1e-9);
                let t = projection.clamp(0.0, 1.0);
                let q = a + ab * t;
                let d = (q - p).truncate().length();
                if reach.is_some_and(|r| d > r) {
                    continue;
                }
                let dir = ab.truncate().normalize_or_zero();
                let rel = (p - q).truncate();
                let lateral = (rel.x * dir.y - rel.y * dir.x) as f32;
                let cand = (
                    ri,
                    l.dist[k] + (l.dist[k + 1] - l.dist[k]) * t as f32,
                    d,
                    lateral,
                );
                if ri == from.0 && cand.1 < from.1 {
                    continue;
                }
                let left = self.left_hand != (side == 1);
                let kerb_side = side == 2 || if left { lateral < -0.3 } else { lateral > 0.3 };
                // A clamped endpoint can be near a stop on the following lane.
                if ordered && (0.0..=1.0).contains(&projection) {
                    if first_any.is_none_or(|b| b.0 == ri && d < b.2) {
                        first_any = Some(cand);
                    }
                    if kerb_side && first.is_none_or(|b: (usize, f32, f64, f32)| d < b.2) {
                        first = Some(cand);
                    }
                }
                if kerb_side && kerb.map(|b| d < b.2).unwrap_or(true) {
                    kerb = Some(cand);
                }
                if any.map(|b| d < b.2).unwrap_or(true) {
                    any = Some(cand);
                }
            }
            if let Some((ri, s, _, lat)) = first {
                return Some((ri, s, lat));
            }
        }
        kerb.or(first_any)
            .or(any)
            .map(|(ri, s, _, lat)| (ri, s, lat))
    }

    /// Geometric conflicts between the lanes of each crossing object (paths that intersect
    /// or end at the same point, with where they meet), and the footpaths crossing its
    /// street lanes. AI cars sort out who goes first from these (`Network::must_yield`).
    pub fn compute_conflicts(&mut self) {
        self.conflicts = vec![Vec::new(); self.lanes.len()];
        self.crossings = vec![Vec::new(); self.lanes.len()];
        self.walks = vec![Vec::new(); self.lanes.len()];
        let (n, walks) = self.conflicts_from(0);
        log::info!(
            "path network: {n} conflicting lane pairs at crossings, {walks} footpath crossings"
        );
    }

    // A crossing can start on the previous arc of the same turn. A vehicle
    // waiting on that arc still needs to leave room for cross traffic.
    fn meeting_extent(&self, lane: usize, at: f32, other: usize) -> (f32, f32) {
        let a = &self.lanes[lane];
        let b = &self.lanes[other];
        let (mut before, after) = meeting_extent(a, at, b);
        let mut current = lane;
        let mut start = at;
        while before < MEET_MAX && before > start {
            let Some([prev]) = self.prev.get(current).map(Vec::as_slice) else {
                break;
            };
            let approach = &self.lanes[*prev];
            if approach.source != 2
                || *prev == other
                || approach.length() <= 0.0
                || !approach
                    .key
                    .zip(a.key)
                    .is_some_and(|(p, q)| (p.tile, p.id) == (q.tile, q.id))
                || approach.next.as_slice() != [current]
                || (approach.end() - self.lanes[current].start()).length() > 0.1
            {
                break;
            }
            start += approach.length();
            while before < MEET_MAX && before <= start {
                let point = approach.at(start - before).0;
                if !b.nearest_point(point).is_some_and(|(_, d)| d < MEET_DIST) {
                    return (before, after);
                }
                before += 0.5;
            }
            current = *prev;
        }
        (before, after)
    }

    /// `conflicts`, `crossings` and `walks` of the junction objects whose lanes start at
    /// index `first` (all lanes of an object come with its tile, so a grown network only
    /// needs its new objects looked at). Returns the pairs and footpath crossings found.
    pub(super) fn conflicts_from(&mut self, first: usize) -> (usize, usize) {
        let len = self.lanes.len();
        self.conflicts.resize(len, Vec::new());
        self.crossings.resize(len, Vec::new());
        self.walks.resize(len, Vec::new());
        let mut by_object: HashMap<((i32, i32), i64), Vec<usize>> = HashMap::new();
        let mut walks_by_object: HashMap<((i32, i32), i64), Vec<usize>> = HashMap::new();
        for (i, l) in self.lanes.iter().enumerate().skip(first) {
            if l.source != 2 {
                continue;
            }
            let Some(k) = l.key else { continue };
            match l.kind {
                // a level crossing is a junction of a road and a railway
                LaneKind::Street | LaneKind::Rail => {
                    by_object.entry((k.tile, k.id)).or_default().push(i)
                }
                LaneKind::Sidewalk => walks_by_object.entry((k.tile, k.id)).or_default().push(i),
                LaneKind::Air => {}
            }
        }
        let mut n = 0;
        for (key, lanes) in &by_object {
            for (x, &i) in lanes.iter().enumerate() {
                for &j in &lanes[x + 1..] {
                    let (a, b) = (&self.lanes[i], &self.lanes[j]);
                    let same_path = a.key.map(|k| k.path) == b.key.map(|k| k.path);
                    if same_path || (a.kind == LaneKind::Rail && b.kind == LaneKind::Rail) {
                        continue;
                    }
                    // one runs into the other: the same end, or ends a car's width apart that
                    // lead into the same lane (two turns converging on one exit)
                    let ends = (a.end() - b.end()).truncate().length();
                    let joint = ends < 1.5
                        || (ends < MEET_DIST && a.next.iter().any(|n| b.next.contains(n)));
                    let merge = joint && (a.start() - b.start()).truncate().length() > 3.0;
                    let crossing = if merge { None } else { polyline_crossing(a, b) };
                    let weave = crossing.is_some_and(|at| weaves(a, b, at));
                    let place = if merge {
                        Some((a.length(), b.length()))
                    } else {
                        crossing.or_else(|| near_pass(a, b))
                    };
                    // (`[blockpath]` adds no meeting place: it never had an effect in Omsi.exe,
                    // see `Lane::blocks`)
                    if let Some((sa, sb)) = place {
                        // (after a joint the two are in one lane, and follow each other)
                        let (mut ab, mut aa) = if merge {
                            (self.meeting_extent(i, sa, j).0, 0.5)
                        } else {
                            self.meeting_extent(i, sa, j)
                        };
                        let (mut bb, mut ba) = if merge {
                            (self.meeting_extent(j, sb, i).0, 0.5)
                        } else {
                            self.meeting_extent(j, sb, i)
                        };
                        if a.crossing_problem || b.crossing_problem {
                            // the meeting place is the whole of both lanes: a vehicle on
                            // either holds the other until its tail has left its lane
                            (ab, aa, bb, ba) = (sa, a.length() - sa, sb, b.length() - sb);
                        }
                        self.conflicts[i].push(j);
                        self.conflicts[j].push(i);
                        self.crossings[i].push(Crossing {
                            other: j,
                            at: sa,
                            other_at: sb,
                            merge,
                            joins: merge || weave,
                            weaves: weave,
                            before: ab,
                            after: aa,
                            other_before: bb,
                            other_after: ba,
                        });
                        self.crossings[j].push(Crossing {
                            other: i,
                            at: sb,
                            other_at: sa,
                            merge,
                            joins: merge || weave,
                            weaves: weave,
                            before: bb,
                            after: ba,
                            other_before: ab,
                            other_after: aa,
                        });
                        n += 1;
                    }
                }
            }
            if let Some(walks) = walks_by_object.get(key) {
                for &i in lanes
                    .iter()
                    .filter(|&&i| self.lanes[i].kind == LaneKind::Street)
                {
                    for &w in walks {
                        if let Some((sa, sw)) = polyline_crossing(&self.lanes[i], &self.lanes[w]) {
                            self.walks[i].push((w, sa, sw));
                        }
                    }
                }
            }
        }
        for &l in by_object.values().flatten() {
            for k in 0..self.crossings[l].len() {
                self.crossings[l][k].joins |= self.becomes_one(l, self.crossings[l][k].other);
            }
        }
        self.narrows_from(first);
        let walks: usize = self.walks[first..].iter().map(|w| w.len()).sum();
        let mut rings = rings::find_rings(self, first);
        for lanes in by_object.values() {
            rings += rings::mark_round(self, lanes) as usize;
        }
        if rings > 0 {
            self.weave_no_rings();
            log::info!("path network: {rings} roundabout rings");
        }
        (n, walks)
    }

    /// On a ring nobody weaves: who goes in or out across it gives way or is given way.
    fn weave_no_rings(&mut self) {
        for l in 0..self.lanes.len() {
            for k in 0..self.crossings[l].len() {
                let c = self.crossings[l][k];
                if c.weaves && (self.lanes[l].ring || self.lanes[c.other].ring) {
                    let joins = self.becomes_one(l, c.other);
                    let c = &mut self.crossings[l][k];
                    (c.weaves, c.joins) = (false, joins);
                }
            }
        }
    }

    /// The metres of street lane within `radius` of `p`, counted by the traffic they carry
    /// (`Lane::traffic_weight`), and the ways on from one lane as one, since a car takes only
    /// one of them.
    pub fn traffic_metres(&self, p: DVec3, radius: f64) -> f32 {
        let open = |&l: &usize| !self.lanes[l].no_cars && self.lanes[l].density > 0.0;
        self.lane_spans_within(p, radius)
            .into_iter()
            .map(|(i, from, to)| {
                let l = &self.lanes[i];
                if l.kind != LaneKind::Street || l.no_cars {
                    return 0.0;
                }
                let before = self.prev.get(i).into_iter().flatten().filter(|&b| open(b));
                let on = before.map(|&b| self.lanes[b].next.iter().filter(|&n| open(n)).count());
                let ways = on.max().unwrap_or(1);
                (to - from) * l.traffic_weight() / ways.max(1) as f32
            })
            .sum()
    }

    /// The lane after `l` where only one leads on (of several, only one open to the traffic).
    pub fn only_next(&self, l: usize) -> Option<usize> {
        let next = &self.lanes[l].next;
        if let [next] = next[..] {
            return Some(next);
        }
        let mut open = next.iter().filter(|&&n| self.lanes[n].density > 0.0);
        open.next().copied().filter(|_| open.next().is_none())
    }

    /// Does lane `l` come in beside lane `m`, as a slip road does (and no turn at a junction)?
    pub fn alongside(&self, l: usize, m: usize) -> bool {
        let heading = |l: usize| self.lanes[l].start_heading();
        let turn = (heading(l) - heading(m) + 540.0).rem_euclid(360.0) - 180.0;
        turn.abs() < 30.0
    }

    /// Do lanes `l` and `m` of a junction, side by side here, run into one within a few pieces?
    /// A slip road made of several runs along the road before the last of them joins it:
    /// weighed as a way to cross, it waited there for a gap of 7 to 9 seconds.
    fn becomes_one(&self, l: usize, m: usize) -> bool {
        let on = |l: usize| std::iter::successors(Some(l), |&l| self.only_next(l)).take(4);
        let meet = |x: usize, y: usize| self.crossings[x].iter().any(|c| c.other == y && c.merge);
        self.alongside(l, m) && on(l).any(|x| on(m).any(|y| x == y || meet(x, y)))
    }

    /// Do signs decide between lanes `a` and `b` (different `[rule] priority`, or a ring
    /// and its entry), rather than who came first or who turns across whom?
    pub fn signed(&self, a: usize, b: usize) -> bool {
        let (la, lb) = (&self.lanes[a], &self.lanes[b]);
        (la.priority - lb.priority).abs() > 0.5 || la.ring != lb.ring
    }

    /// Must a vehicle on lane `a` let one on lane `b` go first where they meet? The path with
    /// the higher `[rule] priority` goes first; between equals a turn across the oncoming
    /// traffic (left, or right when driving on the left) waits for it, and otherwise nobody
    /// has to: who comes first goes first, by the claims the cars make (`junction_stop`).
    /// That is Omsi.exe's rule (FUN_00716970: TrafficPriority, then a path reserved or taken
    /// already, then `[rule] priority`, then the vehicle going straight before the one
    /// turning left - no priority to the right). A right-before-left of our own made the
    /// main road's cars stop for every car out of a side road on their right where a map
    /// sets no priorities, the player's bus included (#2058, #1452). A train always goes
    /// first.
    pub fn must_yield(&self, a: usize, b: usize) -> bool {
        let (la, lb) = (&self.lanes[a], &self.lanes[b]);
        if la.kind == LaneKind::Rail {
            return false;
        }
        if lb.kind == LaneKind::Rail {
            return true;
        }
        if (la.priority - lb.priority).abs() > 0.5 {
            return la.priority < lb.priority;
        }
        // Where the map sets no priorities on a roundabout the ring goes before the entry
        // (StVO §8(1a), and how drivers everywhere take a ring). Omsi.exe has no ring rule:
        // there it is first come, first served unless the map gives the ring a higher
        // `[rule] priority`.
        if la.ring != lb.ring {
            return lb.ring;
        }
        let rel = wrap_deg(lb.start_heading() - la.start_heading());
        // (the turn across the oncoming traffic: left, or right when driving on the left)
        let across = if self.left_hand { 2 } else { 1 };
        if rel.abs() > 135.0 {
            // oncoming
            return la.turn == across && lb.turn != across;
        }
        // side by side from the same direction: the one turning across the other waits
        rel.abs() <= 30.0 && la.turn != 0 && lb.turn == 0
    }

    /// The lane beside `lane` at `s` that carries the traffic the other way (the other half
    /// of a two-way street): (lane, distance along it at the same place, how far its middle
    /// lies over to the oncoming side - the left, or the right on a left-hand-traffic map;
    /// `oncoming_sign` turns it into a lateral offset).
    pub fn opposite(&self, lane: usize, s: f32) -> Option<(usize, f32, f32)> {
        let l = self.lanes.get(lane)?;
        let (p, h) = l.at(s);
        let hr = (h as f64).to_radians();
        let left = DVec3::new(-hr.cos(), hr.sin(), 0.0);
        let left = if self.left_hand { -left } else { left };
        let cx = (p.x / GRID_CELL).floor() as i32;
        let cy = (p.y / GRID_CELL).floor() as i32;
        let mut best: Option<(usize, f32, f32)> = None;
        let mut seen: Vec<usize> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &i in self
                    .grid
                    .get(&(cx + dx, cy + dy))
                    .map(|v| v.as_slice())
                    .unwrap_or(&[])
                {
                    if i == lane || seen.contains(&i) {
                        continue;
                    }
                    seen.push(i);
                    let o = &self.lanes[i];
                    if o.kind != LaneKind::Street || o.no_cars {
                        continue;
                    }
                    let Some((os, d)) = o.nearest_point(p) else {
                        continue;
                    };
                    if d > 7.0 || d < 1.5 {
                        continue;
                    }
                    let (q, oh) = o.at(os);
                    let side = (q - p).dot(left) as f32;
                    if side < 1.5 || wrap_deg(oh - h).abs() < 150.0 {
                        continue;
                    }
                    if best.map(|b| side < b.2).unwrap_or(true) {
                        best = Some((i, os, side));
                    }
                }
            }
        }
        best
    }

    /// The lanes traffic comes from towards distance `s` of `lane`, walked backwards over
    /// joints and through junctions for up to `within` metres: (lane, offset, the lane it
    /// leads into on the way to `lane`). A vehicle at distance `x` along such a lane is at
    /// `x + offset` in `lane`'s own distances (negative before its start); the first entry
    /// is `lane` itself with offset 0. Where several ways lead to one lane, the shortest
    /// counts. At most `max` lanes.
    pub fn upstream(
        &self,
        lane: usize,
        s: f32,
        within: f32,
        max: usize,
    ) -> Vec<(usize, f32, Option<usize>)> {
        let mut out: Vec<(usize, f32, Option<usize>)> = vec![(lane, 0.0, None)];
        if lane >= self.lanes.len() {
            return out;
        }
        // nearest first (a junction's lanes can be reached two ways)
        let mut done = vec![false];
        while let Some(k) = (0..out.len())
            .filter(|&k| !done[k])
            .max_by(|&a, &b| out[a].1.total_cmp(&out[b].1))
        {
            done[k] = true;
            let (l, off, _) = out[k];
            // this lane starts `s - off` metres before the place: nothing before it is in reach
            if s - off > within {
                continue;
            }
            for &p in self.prev.get(l).map(|v| v.as_slice()).unwrap_or(&[]) {
                if p == lane || self.lanes[p].kind != self.lanes[lane].kind {
                    continue;
                }
                let o = off - self.lanes[p].length();
                match out.iter().position(|e| e.0 == p) {
                    Some(e) => {
                        if o > out[e].1 && !done[e] {
                            out[e] = (p, o, Some(l));
                        }
                    }
                    None => {
                        if out.len() < max {
                            out.push((p, o, Some(l)));
                            done.push(false);
                        }
                    }
                }
            }
        }
        out
    }

    /// Connect lane ends to lane starts that lie within `tol` metres with a compatible heading,
    /// and find where the lanes meet and how far each leads.
    pub fn link(&mut self, tol: f64) {
        self.link_ends(tol);
        self.compute_conflicts();
        self.compute_reach();
        self.carry_limits(0..self.lanes.len());
    }

    /// `link` without what only traffic asks for (the meeting places and the reach): a map's picture.
    pub fn link_ends(&mut self, tol: f64) {
        self.by_key.clear();
        for (i, l) in self.lanes.iter().enumerate() {
            if let Some(k) = l.key {
                self.by_key.entry(k).or_default().push(i);
            }
        }
        self.build_grid();
        // neighbouring lanes: paths of one spline running the same way, next to each other
        let mut by_spline: HashMap<((i32, i32), i64, bool), Vec<usize>> = HashMap::new();
        for (i, l) in self.lanes.iter().enumerate() {
            if let Some(k) = l.key {
                if l.source == 1 && matches!(l.kind, LaneKind::Street) {
                    by_spline
                        .entry((k.tile, k.id as i64, l.reversed))
                        .or_default()
                        .push(i);
                }
            }
        }
        let mut neighbours = 0usize;
        for (_, mut list) in by_spline {
            list.sort_by(|a, b| self.lanes[*a].offset.total_cmp(&self.lanes[*b].offset));
            for w in list.windows(2) {
                let (a, b) = (w[0], w[1]);
                let gap = self.lanes[b].offset - self.lanes[a].offset;
                if gap > 1.5 && gap < 6.0 {
                    // b lies at the larger offset: to the right when driving along the spline
                    if neighbours == 0 {
                        let p = self.lanes[a].start();
                        log::info!(
                            "first neighbouring lane pair at ({:.1}, {:.1}), heading {:.0}",
                            p.x,
                            p.y,
                            self.lanes[a].start_heading()
                        );
                    }
                    neighbours += 1;
                    let reversed = self.lanes[a].reversed;
                    if reversed {
                        self.lanes[a].left = Some(b);
                        self.lanes[b].right = Some(a);
                    } else {
                        self.lanes[a].right = Some(b);
                        self.lanes[b].left = Some(a);
                    }
                }
            }
        }
        self.half_covered.clear();
        self.open_covered_lanes(0);
        log::info!(
            "lanes: {} neighbouring lane pairs (lane changes)",
            neighbours
        );
        let cell = 4.0;
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, l) in self.lanes.iter().enumerate() {
            let s = l.start();
            grid.entry(((s.x / cell).floor() as i64, (s.y / cell).floor() as i64))
                .or_default()
                .push(i);
        }
        let mut links = 0;
        for i in 0..self.lanes.len() {
            let e = self.lanes[i].end();
            let eh = self.lanes[i].end_heading();
            let kind = self.lanes[i].kind;
            let cx = (e.x / cell).floor() as i64;
            let cy = (e.y / cell).floor() as i64;
            let mut found = Vec::new();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(list) = grid.get(&(cx + dx, cy + dy)) {
                        for &j in list {
                            if self.can_link(i, j, tol) {
                                found.push(j);
                            }
                        }
                    }
                }
            }
            let has_candidates = !found.is_empty();
            found = self.link_targets(i, found, tol);
            if !has_candidates && omsi_cfg::flags::OMSI_DEBUG_UNLINKED.is_set() {
                // a lane end with a start of its kind near it that was not taken
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for &j in grid
                            .get(&(cx + dx, cy + dy))
                            .map(|v| v.as_slice())
                            .unwrap_or(&[])
                        {
                            let l = &self.lanes[j];
                            if j != i && l.kind == kind {
                                let d = (l.start() - e).truncate().length();
                                let dh = wrap_deg(l.start_heading() - eh).abs();
                                if d < 4.0 && dh < 40.0 {
                                    log::info!(
                                        "unlinked: lane {i} {:?} end ({:.2}, {:.2}, {:.2}) -> lane {j} {:?} start {:.2} m away, dz {:.2}, dh {:.1}",
                                        self.lanes[i].key,
                                        e.x,
                                        e.y,
                                        e.z,
                                        l.key,
                                        d,
                                        l.start().z - e.z,
                                        dh
                                    );
                                }
                            }
                        }
                    }
                }
            }
            links += found.len();
            self.lanes[i].next = found;
        }
        log::info!("path network: {} lanes, {} links", self.lanes.len(), links);
        self.prev = vec![Vec::new(); self.lanes.len()];
        for i in 0..self.lanes.len() {
            for &n in &self.lanes[i].next {
                if n < self.lanes.len() {
                    self.prev[n].push(i);
                }
            }
        }
    }

    /// Follow visible road ends upstream to the last fork where a driver can
    /// still choose a different way. Never close that other way or edit the
    /// road links, which scheduled buses may need when the next tile loads.
    pub fn mark_visible_ends(&mut self, visible: impl Fn(DVec3) -> bool) {
        self.visible_end.clear();
        self.visible_end.resize(self.lanes.len(), false);
        let mut todo = Vec::new();
        for (i, lane) in self.lanes.iter().enumerate() {
            if lane.kind == LaneKind::Street
                && !lane.no_cars
                && lane.next.is_empty()
                && visible(lane.end())
            {
                self.visible_end[i] = true;
                todo.push(i);
            }
        }
        while let Some(i) = todo.pop() {
            for &prev in self.prev.get(i).into_iter().flatten() {
                let lane = &self.lanes[prev];
                if !self.visible_end[prev]
                    && !lane.no_cars
                    && lane
                        .next
                        .iter()
                        .all(|&j| self.visible_end[j] || self.lanes[j].no_cars)
                {
                    self.visible_end[prev] = true;
                    todo.push(prev);
                }
            }
        }
    }

    pub fn leads_to_visible_end(&self, i: usize) -> bool {
        self.visible_end.get(i).copied().unwrap_or(false)
    }

    /// Distance still open to cars, measured from s. The cached distance
    /// starts at the lane entrance and may have hit the cap before s.
    pub(crate) fn reach_from(&self, i: usize, s: f32) -> Option<f32> {
        let reach = *self.reach.get(i)?;
        if reach < REACH_MAX {
            return Some(reach - s);
        }
        let lane = &self.lanes[i];
        let onward = lane
            .next
            .iter()
            .filter(|&&j| lane.no_cars || !self.lanes[j].no_cars)
            .filter_map(|&j| self.reach.get(j).copied())
            .fold(self.beyond(i), f32::max);
        Some((lane.length() - s + onward).min(REACH_MAX))
    }

    /// Does another street lane go on beside the end of lane `i`, for 30 m at least? One that
    /// turns off counts only where the tile ahead is loaded: elsewhere lane `i` may go on there.
    pub(crate) fn is_dropped(&self, i: usize) -> bool {
        let look = || {
            let l = &self.lanes[i];
            let (end, h) = (l.end(), l.end_heading());
            let near = self.lane_spans_within(end, 6.0);
            near.into_iter().any(|(o, _, to)| {
                o != i
                    && (self.runs_on(o, to, h, 30.0)
                        || self.runs_on(o, to, h, 1.0)
                            && self.reach_from(o, to).is_some_and(|run| run >= 30.0)
                            && self.tile_loaded(end.truncate() + heading_dir(h as f64) * 5.0))
            })
        };
        self.dropped
            .get(i)
            .map_or_else(look, |d| *d.get_or_init(look))
    }

    /// How much farther than its end lane `i` counts as leading: 0 but where it leaves the map.
    pub(super) fn beyond(&self, i: usize) -> f32 {
        let off = (self.map_tiles.as_ref()).is_some_and(|tiles| {
            (self.tile_past_end(i)).is_some_and(|ahead| !tiles.contains(&ahead))
        });
        if off { OFF_THE_MAP } else { 0.0 }
    }

    /// The tile 30 m past the end of street lane `i`, if nothing goes on there.
    fn tile_past_end(&self, i: usize) -> Option<(i32, i32)> {
        let l = &self.lanes[i];
        (l.kind == LaneKind::Street && l.next.is_empty())
            .then(|| tile_at(l.end().truncate() + heading_dir(l.end_heading() as f64) * 30.0))
    }

    /// The lanes of `tiles` are all in: one without a street counts as off the map.
    pub fn tiles_loaded(&mut self, tiles: &[(i32, i32)]) {
        let Some(known) = &mut self.map_tiles else {
            return;
        };
        let streets = self.lanes.iter().filter(|l| l.kind == LaneKind::Street);
        let used: hashbrown::HashSet<_> = streets.filter_map(|l| l.key.map(|k| k.tile)).collect();
        let empty = |t: &(i32, i32)| known.contains(t) && !used.contains(t);
        let empty: Vec<_> = tiles.iter().copied().filter(empty).collect();
        if empty.is_empty() {
            return;
        }
        std::sync::Arc::make_mut(known).retain(|t| !empty.contains(t));
        if (0..self.lanes.len()).any(|i| self.tile_past_end(i).is_some_and(|t| empty.contains(&t)))
        {
            self.update_reach();
        }
    }

    /// Are there lanes of the map tile `p` lies on?
    fn tile_loaded(&self, p: DVec2) -> bool {
        let tile = tile_at(p);
        (self.lanes.iter()).any(|l| l.key.is_some_and(|k| k.tile == tile))
    }

    /// Does a street go on from `s` on lane `i` for `run` m, within 45 degrees of `heading` there?
    fn runs_on(&self, i: usize, s: f32, heading: f32, run: f32) -> bool {
        let l = &self.lanes[i];
        let left = (l.length() - s).max(0.1);
        l.kind == LaneKind::Street
            && if left >= run {
                wrap_deg(l.at(s + run).1 - heading).abs() < 45.0
            } else {
                (l.next.iter()).any(|&n| self.runs_on(n, 0.0, heading, run - left))
            }
    }

    /// A car at the kerb can stay parked until there is a way through.
    pub fn can_pull_out(&self, i: usize, s: f32) -> bool {
        let lane = &self.lanes[i];
        !lane.no_cars
            && lane.density > 0.0
            && !self.leads_to_visible_end(i)
            && self.reach_from(i, s).is_some_and(|run| run >= DEAD_END)
    }

    /// `reach` of every lane: its length plus the best reach of the lanes after it. The lanes
    /// are settled from the dead ends backwards (a lane once all the lanes after it are); a
    /// lane that never settles has a loop ahead of it and can be driven on for ever.
    pub fn compute_reach(&mut self) {
        let dead = self.update_reach();
        log::info!("path network: {dead} street lanes lead into a dead end within {DEAD_END} m");
    }

    /// `compute_reach` without the log line; returns the street lanes that lead into a dead
    /// end.
    pub(super) fn update_reach(&mut self) -> usize {
        let n = self.lanes.len();
        // a lane closed to cars is no way on for one that is open
        let counts = |i: usize, j: usize| !self.lanes[j].no_cars || self.lanes[i].no_cars;
        let mut waiting: Vec<usize> = (0..n)
            .map(|i| self.lanes[i].next.iter().filter(|&&j| counts(i, j)).count())
            .collect();
        let mut reach = vec![REACH_MAX; n];
        let mut settled = vec![false; n];
        let mut ready: Vec<usize> = (0..n).filter(|&i| waiting[i] == 0).collect();
        while let Some(j) = ready.pop() {
            let l = &self.lanes[j];
            let best = l
                .next
                .iter()
                .filter(|&&k| counts(j, k))
                .map(|&k| reach[k])
                .fold(self.beyond(j), f32::max);
            reach[j] = (l.length() + best).min(REACH_MAX);
            settled[j] = true;
            for &p in self.prev.get(j).map(|v| v.as_slice()).unwrap_or(&[]) {
                if counts(p, j) && !settled[p] {
                    waiting[p] = waiting[p].saturating_sub(1);
                    if waiting[p] == 0 {
                        ready.push(p);
                    }
                }
            }
        }
        let dead = self
            .lanes
            .iter()
            .zip(&reach)
            .filter(|(l, r)| l.kind == LaneKind::Street && **r < DEAD_END)
            .count();
        self.reach = reach;
        self.dropped.clear();
        self.dropped.resize_with(n, Default::default);
        dead
    }

    /// Nearest street lane and distance along it to a world point.
    /// Sort the lanes into the grid (called by `link`; call again after adding lanes).
    pub fn build_grid(&mut self) {
        self.grid.clear();
        self.start_grid.clear();
        for (i, l) in self.lanes.iter().enumerate() {
            self.start_grid
                .entry(Self::grid_cell(l.start()))
                .or_default()
                .push(i);
            let mut cells: Vec<(i32, i32)> = Vec::new();
            for w in l.points.windows(2) {
                // every cell along the segment, sampled finer than a cell
                let n = ((w[1] - w[0]).truncate().length() / (GRID_CELL * 0.5))
                    .ceil()
                    .max(1.0) as usize;
                for k in 0..=n {
                    let q = w[0].lerp(w[1], k as f64 / n as f64);
                    let c = (
                        (q.x / GRID_CELL).floor() as i32,
                        (q.y / GRID_CELL).floor() as i32,
                    );
                    if !cells.contains(&c) {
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
            for c in cells {
                self.grid.entry(c).or_default().push(i);
            }
        }
    }

    /// Lane indices whose starts lie in cells intersecting a circle around `p`.
    /// Callers still apply their own exact distance and lane-kind tests. Sorting keeps
    /// their traversal (and seeded traffic selection) in map order.
    pub fn lanes_starting_near(&self, p: DVec3, radius: f64) -> Vec<usize> {
        let min_x = ((p.x - radius) / GRID_CELL).floor() as i32;
        let max_x = ((p.x + radius) / GRID_CELL).floor() as i32;
        let min_y = ((p.y - radius) / GRID_CELL).floor() as i32;
        let max_y = ((p.y + radius) / GRID_CELL).floor() as i32;
        let cells = (max_x as i64 - min_x as i64 + 1) * (max_y as i64 - min_y as i64 + 1);
        if self.start_grid.is_empty() || cells > self.start_grid.len() as i64 * 2 {
            return (0..self.lanes.len()).collect();
        }
        let mut out = Vec::new();
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                if let Some(lanes) = self.start_grid.get(&(x, y)) {
                    out.extend_from_slice(lanes);
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// The pieces of the lanes that run within `radius` of `p` (on the ground plan): (lane,
    /// from, to), in metres along the lane, in map order. A lane is in range where it runs,
    /// not where it starts: chosen by its start, a long spline that passed right by the
    /// player but began further off than `radius` never had a car put on it (no oncoming
    /// traffic on a long road, none on a side street whose spline reached beyond its tile,
    /// #3518), and one that began just inside had cars put anywhere along it, far out of
    /// range.
    pub fn lane_spans_within(&self, p: DVec3, radius: f64) -> Vec<(usize, f32, f32)> {
        let min_x = ((p.x - radius) / GRID_CELL).floor() as i32;
        let max_x = ((p.x + radius) / GRID_CELL).floor() as i32;
        let min_y = ((p.y - radius) / GRID_CELL).floor() as i32;
        let max_y = ((p.y + radius) / GRID_CELL).floor() as i32;
        let cells = (max_x as i64 - min_x as i64 + 1) * (max_y as i64 - min_y as i64 + 1);
        let mut near: Vec<usize> = if self.grid.is_empty() || cells > self.grid.len() as i64 * 2 {
            (0..self.lanes.len()).collect()
        } else {
            let mut v = Vec::new();
            for x in min_x..=max_x {
                for y in min_y..=max_y {
                    if let Some(lanes) = self.grid.get(&(x, y)) {
                        v.extend_from_slice(lanes);
                    }
                }
            }
            v
        };
        near.sort_unstable();
        near.dedup();
        let c = p.truncate();
        let r2 = radius * radius;
        let mut out: Vec<(usize, f32, f32)> = Vec::new();
        for i in near {
            let l = &self.lanes[i];
            let [first, _, ..] = l.points[..] else {
                continue;
            };
            let (off, length) = (first.truncate().distance(c), f64::from(l.length()));
            if off > radius + length {
                continue;
            } else if off + length < radius {
                out.push((i, 0.0, l.length()));
                continue;
            }
            let mut span: Option<(f32, f32)> = None;
            for k in 0..l.points.len().saturating_sub(1) {
                // the part of the segment inside the circle: |a + t d - c|² <= r²
                let (a, b) = (l.points[k].truncate(), l.points[k + 1].truncate());
                let d = b - a;
                let f = a - c;
                let qa = d.length_squared();
                let qc = f.length_squared() - r2;
                let (t0, t1) = if qa < 1e-12 {
                    if qc > 0.0 {
                        continue;
                    }
                    (0.0, 1.0)
                } else {
                    let qb = d.dot(f);
                    let disc = qb * qb - qa * qc;
                    if disc < 0.0 {
                        continue;
                    }
                    let root = disc.sqrt();
                    let (t0, t1) = (((-qb - root) / qa).max(0.0), ((-qb + root) / qa).min(1.0));
                    if t0 > t1 {
                        continue;
                    }
                    (t0, t1)
                };
                let (d0, d1) = (l.dist[k], l.dist[k + 1]);
                let s0 = d0 + (d1 - d0) * t0 as f32;
                let s1 = d0 + (d1 - d0) * t1 as f32;
                span = match span {
                    // (still inside from the segment before: the same piece goes on)
                    Some((from, to)) if s0 <= to + 1e-3 => Some((from, s1.max(to))),
                    Some(done) => {
                        out.push((i, done.0, done.1));
                        Some((s0, s1))
                    }
                    None => Some((s0, s1)),
                };
            }
            if let Some((from, to)) = span {
                out.push((i, from, to));
            }
        }
        out
    }

    /// The nearest lane of `kind` to `p`: (lane, distance along it, distance to it). With
    /// the grid built, only lanes within about a cell of `p` are considered - enough for
    /// everything that asks where a vehicle or a person stands.
    pub fn nearest_lane(&self, p: DVec3, kind: LaneKind) -> Option<(usize, f32, f64)> {
        if !self.grid.is_empty() {
            if let Some(best) = self.nearest_lane_near(p, kind) {
                return Some(best);
            }
        }
        let mut best: Option<(usize, f32, f64)> = None;
        for (i, l) in self.lanes.iter().enumerate() {
            if l.kind != kind {
                continue;
            }
            for k in 0..l.points.len().saturating_sub(1) {
                let a = l.points[k];
                let b = l.points[k + 1];
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                let q = a + ab * t;
                let d = (q - p).length();
                if best.map(|b| d < b.2).unwrap_or(true) {
                    let s = l.dist[k] + (l.dist[k + 1] - l.dist[k]) * t as f32;
                    best = Some((i, s, d));
                }
            }
        }
        best
    }

    /// Find shortest lane path from `start` to `target` using Dijkstra's algorithm.
    pub fn shortest_path(&self, start: usize, target: usize) -> Option<Vec<usize>> {
        if start >= self.lanes.len() || target >= self.lanes.len() {
            return None;
        }
        if start == target {
            return Some(vec![start]);
        }
        use std::cmp::Ordering;
        use std::collections::BinaryHeap;

        #[derive(Copy, Clone, PartialEq)]
        struct State {
            cost: f32,
            position: usize,
        }
        impl Eq for State {}
        impl Ord for State {
            fn cmp(&self, other: &Self) -> Ordering {
                other.cost.total_cmp(&self.cost)
            }
        }
        impl PartialOrd for State {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        let mut dist = vec![f32::INFINITY; self.lanes.len()];
        let mut parent = vec![None; self.lanes.len()];
        let mut heap = BinaryHeap::new();

        dist[start] = 0.0;
        heap.push(State {
            cost: 0.0,
            position: start,
        });

        while let Some(State { cost, position }) = heap.pop() {
            if position == target {
                let mut path = Vec::new();
                let mut curr = Some(target);
                while let Some(node) = curr {
                    path.push(node);
                    curr = parent[node];
                }
                path.reverse();
                return Some(path);
            }

            if cost > dist[position] {
                continue;
            }

            for &next_idx in &self.lanes[position].next {
                if next_idx >= self.lanes.len() {
                    continue;
                }
                let next_len = self.lanes[next_idx].length();
                let next_cost = cost + next_len;
                if next_cost < dist[next_idx] {
                    dist[next_idx] = next_cost;
                    parent[next_idx] = Some(position);
                    heap.push(State {
                        cost: next_cost,
                        position: next_idx,
                    });
                }
            }
        }
        None
    }
}

fn tile_at(p: DVec2) -> (i32, i32) {
    let key = |v: f64| (v / omsi_map::tile_size()).floor() as i32;
    (key(p.x), key(p.y))
}
