//! The railway signals of the map (`signalroutes.cfg`): an AI train waits at one until the track
//! of its route is free. Two trains came at each other on a single track before (#5839).

use super::*;
use hashbrown::HashMap;
use omsi_map::ailists::SignalRoute;

#[cfg(test)]
mod tests;

/// How far past its braking distance (m) a train asks for the track, and how far it looks.
const ASK_BEFORE: f32 = 60.0;
const LOOK: f32 = 1000.0;
/// A signal stands at most this far from its track (m), else the route's start is the place.
const BESIDE: f64 = 12.0;
/// A grant its train has not asked for again lasts this long (s), until it is past the signal.
const KEPT: f32 = 20.0;
/// After this long (s) at a signal a train goes on though another one, which stands as well,
/// was granted the track.
const PATIENCE: f32 = 300.0;
/// After this long (s) in a ring of trains that wait for each other one may be taken off.
const RING: f32 = 60.0;

/// The player's train among the grants.
const PLAYER: u64 = u64::MAX;

/// A track piece's map id and the index of one of its paths: a piece can carry a second track
/// that is not the route's.
type Path = (i64, u16);

#[derive(Debug, Clone)]
struct Route {
    signal: i64,
    /// Its track pieces' map ids, in the direction of travel.
    pieces: Vec<i64>,
    /// Their paths, each with the place of its piece in `pieces`.
    paths: Vec<(Path, usize)>,
    /// The routes that use a path of it, itself included.
    shares: Vec<usize>,
    held: Option<Grant>,
}

#[derive(Debug, Clone, Copy)]
struct Grant {
    train: u64,
    seen: f32,
    /// The train is past the signal: nobody takes the track from it any more.
    past: bool,
    /// It has been on the track: the grant ends when its last car has left.
    entered: bool,
    /// The first piece it still needs: those behind its last car are free for others.
    from: usize,
}

#[derive(Debug, Clone, Copy)]
struct Wait {
    since: f32,
    /// The train it waits for (`None`: the player's).
    behind: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct SignalRoutes {
    routes: Vec<Route>,
    /// The routes over each path.
    over: HashMap<Path, Vec<usize>>,
    /// Where the signals stand, and the scenery's generation that was read at.
    places: (Option<u64>, HashMap<i64, DVec3>),
    waiting: HashMap<u64, Wait>,
}

impl SignalRoutes {
    pub fn new(routes: &[SignalRoute]) -> Self {
        let mut routes: Vec<Route> = routes
            .iter()
            .map(|r| {
                let (mut pieces, mut paths) = (Vec::new(), Vec::new());
                for e in &r.entries {
                    if pieces.last() != Some(&e[0]) {
                        pieces.push(e[0]);
                    }
                    if let Ok(path) = u16::try_from(e[1]) {
                        paths.push(((e[0], path), pieces.len() - 1));
                    }
                }
                Route {
                    signal: r.signal.0,
                    pieces,
                    paths,
                    shares: Vec::new(),
                    held: None,
                }
            })
            // (the direction is read off two pieces at least)
            .filter(|r| r.pieces.len() > 1)
            .collect();
        let mut over: HashMap<Path, Vec<usize>> = HashMap::new();
        for (k, r) in routes.iter().enumerate() {
            for &(path, _) in &r.paths {
                let on = over.entry(path).or_default();
                if on.last() != Some(&k) {
                    on.push(k);
                }
            }
        }
        for r in &mut routes {
            r.shares = (r.paths.iter())
                .flat_map(|(path, _)| over[path].iter().copied())
                .collect();
            r.shares.sort_unstable();
            r.shares.dedup();
        }
        Self {
            routes,
            over,
            ..Default::default()
        }
    }

    pub fn count(&self) -> usize {
        self.routes.len()
    }

    pub fn set_places(&mut self, generation: u64, places: impl Iterator<Item = (i64, DVec3)>) {
        if !self.routes.is_empty() && self.places.0 != Some(generation) {
            let ours = |id: &i64| self.routes.iter().any(|r| r.signal == *id);
            self.places = (Some(generation), places.filter(|p| ours(&p.0)).collect());
        }
    }

    /// The signals that show stop because another train was granted their track. The player's
    /// own grant does not close the routes `onward` it is coming to.
    pub(super) fn closed(&self, now: f32, onward: &[usize]) -> hashbrown::HashSet<i64> {
        if self.routes.iter().all(|r| r.holder(now).is_none()) {
            return Default::default();
        }
        let free = (0..self.routes.len()).filter(|&r| {
            let own = self.routes[r].holder(now).map(|g| g.train);
            let own = own.or(onward.contains(&r).then_some(PLAYER));
            self.others(r, own, now).next().is_none()
        });
        let open: hashbrown::HashSet<i64> = free.map(|r| self.routes[r].signal).collect();
        let signals = self.routes.iter().map(|r| r.signal);
        signals.filter(|s| !open.contains(s)).collect()
    }

    /// The grants of trains but `own` that still need a path of route `r`.
    fn others(&self, r: usize, own: Option<u64>, now: f32) -> impl Iterator<Item = Grant> + '_ {
        let route = &self.routes[r];
        (route.shares.iter()).filter_map(move |&k| {
            let grant = (self.routes[k].holder(now)).filter(|g| Some(g.train) != own)?;
            let mut needed = (self.routes[k].paths.iter()).filter(|p| p.1 >= grant.from);
            needed
                .any(|p| route.paths.iter().any(|q| q.0 == p.0))
                .then_some(grant)
        })
    }

    /// Whether train `id` is the one to go (the lowest id) of a ring of trains that wait for each
    /// other.
    pub(super) fn jammed(&self, id: u64, now: f32) -> bool {
        let Some(wait) = self.waiting.get(&id) else {
            return false;
        };
        let mut next = wait.behind;
        for _ in 0..self.waiting.len() {
            match next {
                Some(n) if n == id => return now - wait.since > RING,
                Some(n) if n > id => next = self.waiting.get(&n).and_then(|w| w.behind),
                _ => return false,
            }
        }
        false
    }
}

/// How far from its origin (m) a train asks for the track of a signal.
fn ask_reach(st: &AiState) -> f32 {
    st.front + st.speed * st.speed / (2.0 * st.decel.max(0.3)) + ASK_BEFORE
}

impl Route {
    fn holder(&self, now: f32) -> Option<Grant> {
        self.held.filter(|g| g.past || now - g.seen < KEPT)
    }

    /// How many pieces a way of `ids` shares with the route from its piece `at` on, if it goes
    /// along it as far as both reach: two at least, which tell the direction.
    fn matches(&self, at: usize, ids: &[(i64, f32)]) -> Option<usize> {
        let rest = &self.pieces[at..];
        let same = ids.iter().zip(rest).take_while(|(a, b)| a.0 == **b).count();
        (same >= 2 && same == rest.len().min(ids.len())).then_some(same)
    }

    /// The first of the route's pieces that one of `paths` lies on.
    fn first_under(&self, paths: &[Path]) -> Option<usize> {
        let under = self.paths.iter().filter(|p| paths.contains(&p.0));
        under.map(|p| p.1).min()
    }
}

impl TrafficSim {
    /// What the trains on the signal routes still need of them, once a step.
    pub(super) fn step_signal_routes(&mut self) {
        if self.signal_routes.routes.is_empty() {
            return;
        }
        let now = self.time;
        for i in 0..self.cars.len() {
            self.set_points(i);
        }
        for r in 0..self.signal_routes.routes.len() {
            if let Some(grant) = self.signal_routes.routes[r].holder(now) {
                self.signal_routes.routes[r].held = self.still_needed(r, grant);
            }
        }
        for (r, grant) in self.player_routes() {
            self.signal_routes.routes[r].held = Some(grant);
        }
        for i in 0..self.cars.len() {
            if let Some((r, grant)) = self.found_on_route(i) {
                self.signal_routes.routes[r].held = Some(grant);
            }
        }
        let index = &self.index_of;
        (self.signal_routes.waiting).retain(|id, _| index.contains_key(id));
    }

    /// A train without a route chooses its way as far as it looks for signals, along the track it
    /// was granted.
    fn set_points(&mut self, i: usize) {
        let c = &self.cars[i];
        if !c.is_train() || !c.state.route.is_empty() {
            return;
        }
        let (id, now, net) = (c.id, self.time, &self.net);
        let mut routes = self.signal_routes.routes.iter();
        let held = routes.find(|r| r.holder(now).is_some_and(|g| g.train == id));
        let on = |lane: usize| {
            held.zip(net.lanes[lane].key)
                .is_some_and(|(r, k)| r.paths.iter().any(|p| p.0 == (k.id, k.path)))
        };
        let st = &mut self.cars[i].state;
        st.plan_far(net, ask_reach(st) + LOOK, on);
    }

    /// The way of a train as far as it is decided.
    fn signal_way(&self, st: &AiState, reach: f32) -> Vec<(usize, f32)> {
        if st.route.is_empty() {
            self.way_lanes(st, reach)
        } else {
            self.train_way(st, reach)
        }
    }

    /// The lanes behind lane `l` the way the player's train goes.
    fn player_ahead(&self, p: &PlayerRail, l: usize) -> &[usize] {
        match p.along {
            true => &self.net.lanes[l].next,
            false => self.net.prev.get(l).map_or(&[], |v| v),
        }
    }

    /// The player's train, the lane its nose is on and how far along it (m), the way it goes.
    fn player_nose(&self) -> Option<(PlayerRail, usize, f32)> {
        let lanes = &self.net.lanes;
        let p = (self.player_rail).filter(|p| p.train && p.lane < lanes.len())?;
        let length = lanes[p.lane].length();
        let s = if p.along { p.s } else { length - p.s };
        let (mut lane, mut nose) = (p.lane, s + p.front);
        for _ in 0..4 {
            match self.player_ahead(&p, lane) {
                &[next] if nose > lanes[lane].length() => {
                    nose -= lanes[lane].length();
                    lane = next;
                }
                _ => break,
            }
        }
        Some((p, lane, nose))
    }

    /// The lanes from the nose of the player's train along the track it holds, and the routes
    /// that begin there and go on the same way.
    pub(super) fn player_onward(&self) -> (Vec<usize>, Vec<usize>) {
        let (mut way, mut onward) = (Vec::new(), Vec::new());
        let Some((p, lane, _)) = self.player_nose() else {
            return (way, onward);
        };
        way.push(lane);
        let sys = &self.signal_routes;
        let mut k = 0;
        while let Some(&lane) = way.get(k) {
            k += 1;
            let ahead = self.player_ahead(&p, lane);
            let here = self.path(lane).and_then(|h| Some((h, sys.over.get(&h)?)));
            let Some((here, over)) = here else {
                continue;
            };
            let begins = |&&r: &&usize| {
                let paths = &sys.routes[r].paths;
                let mut next = ahead.iter().filter_map(|&l| self.path(l));
                paths.contains(&(here, 0)) && next.any(|n| paths.contains(&(n, 1)))
            };
            onward.extend(over.iter().filter(begins));
            let holder = |r: usize| sys.routes[r].holder(self.time);
            if over
                .iter()
                .any(|&r| holder(r).is_some_and(|g| g.train == PLAYER))
            {
                let new: Vec<usize> = ahead.iter().filter(|l| !way.contains(l)).copied().collect();
                way.extend(new);
            }
        }
        (way, onward)
    }

    /// Whether a train that comes to route `r` is before the player's, which follows it.
    fn before_the_player(&self, st: &AiState, r: usize) -> bool {
        let Some((p, lane, nose)) = self.player_nose() else {
            return false;
        };
        let (way, onward) = self.player_onward();
        let length = self.net.lanes[st.lane].length();
        let s = if p.along { st.s } else { length - st.s };
        onward.contains(&r) && way.contains(&st.lane) && (st.lane != lane || s > nose)
    }

    /// The routes past whose signal the nose of the player's train is: all that it can still
    /// take, as nobody knows how it sets the points.
    fn player_routes(&self) -> Vec<(usize, Grant)> {
        let (sys, lanes) = (&self.signal_routes, &self.net.lanes);
        let Some((p, lane, nose)) = self.player_nose() else {
            return Vec::new();
        };
        let under = self.player_rail_lanes().into_iter();
        let under: Vec<Path> = under.filter_map(|l| self.path(l)).collect();
        let Some(here) = self.path(lane) else {
            return Vec::new();
        };
        let grant = |&r: &usize| {
            let route = &sys.routes[r];
            let at = route.paths.iter().find(|q| q.0 == here)?.1;
            let onward = self.player_ahead(&p, lane).iter();
            let onward = onward.filter_map(|&l| self.path(l));
            let goes = onward
                .into_iter()
                .any(|n| route.paths.contains(&(n, at + 1)));
            let signal = sys.places.1.get(&route.signal);
            let signal = signal.and_then(|&q| lanes[lane].nearest_point(q));
            let way_in = |s: f32| if p.along { s } else { lanes[lane].length() - s };
            let signal = signal.filter(|x| x.1 < BESIDE).map(|x| way_in(x.0));
            let passed = at > 0 || signal.is_none_or(|s| s < nose);
            let free = route.holder(self.time).is_none_or(|g| !g.past)
                && sys.others(r, Some(PLAYER), self.time).all(|g| !g.past);
            let from = route.first_under(&under).unwrap_or(at).min(at);
            (goes && passed && free).then_some((
                r,
                Grant {
                    train: PLAYER,
                    seen: self.time,
                    past: true,
                    entered: true,
                    from,
                },
            ))
        };
        let over = sys.over.get(&here).into_iter().flatten();
        over.filter_map(grant).collect()
    }

    /// The grant of route `r` as its train stands now, `None` once it is through or gone.
    fn still_needed(&self, r: usize, mut grant: Grant) -> Option<Grant> {
        let route = &self.signal_routes.routes[r];
        let c = &self.cars[*self.index_of.get(&grant.train)?];
        let (lanes, all) = self.train_track(c);
        let paths: Vec<Path> = lanes.into_iter().filter_map(|l| self.path(l)).collect();
        let under = route.first_under(&paths);
        let way = self.signal_way(&c.state, c.state.front + LOOK);
        let first = (way.iter()).find(|w| self.path(w.0).is_some_and(|p| p.0 == route.pieces[0]));
        // (the signal can stand on the route's first piece)
        let signal = first.map(|w| self.signal_place(route.signal, &way, w.1).unwrap_or(w.1));
        let nose = way.iter().rev().find(|w| w.1 <= c.state.front);
        let nose = nose.and_then(|w| route.first_under(&[self.path(w.0)?]));
        // (behind a turning loop the route's first piece lies ahead again)
        let passed = nose.is_some_and(|piece| piece > 0)
            || signal.map_or(under.is_some(), |at| at - c.state.front < -0.5);
        grant.past |= passed;
        match under {
            // (over points just behind it the track under the last cars is not known)
            _ if grant.entered && !all => Some(grant),
            Some(piece) if grant.past => {
                grant.entered = true;
                if all {
                    grant.from = piece;
                }
                Some(grant)
            }
            None if grant.entered || (grant.past && first.is_none()) => None,
            _ => Some(grant),
        }
    }

    /// The route train `i` stands on without a grant, as one put out or loaded there does.
    fn found_on_route(&self, i: usize) -> Option<(usize, Grant)> {
        let c = &self.cars[i];
        if !c.is_train() {
            return None;
        }
        let (sys, now) = (&self.signal_routes, self.time);
        let over = sys.over.get(&self.path(c.state.lane)?)?;
        let holder = |r: usize| sys.routes[r].holder(now);
        let holds = |r: &usize| holder(*r).is_some_and(|g| g.train == c.id);
        if over.iter().any(holds) {
            return None;
        }
        let way = self.signal_way(&c.state, c.state.front + LOOK);
        let ids = self.piece_ids(&way);
        let &(here, start) = ids.first()?;
        let matched = |&r: &usize| {
            let route = &sys.routes[r];
            let at = route.pieces.iter().position(|&p| p == here)?;
            let same = route.matches(at, &ids)?;
            let place = |start| {
                self.signal_place(route.signal, &way, start)
                    .unwrap_or(start)
            };
            let asks = at == 0 && place(start) - c.state.front >= -0.5;
            // (one still before its signal can stop there)
            let free = || {
                holder(r).is_none_or(|g| !g.past) && sys.others(r, Some(c.id), now).all(|g| !g.past)
            };
            (!asks && free()).then_some((same, r))
        };
        let (_, r) = over.iter().filter_map(matched).max()?;
        let under = sys.routes[r].first_under(&self.train_paths(c));
        let grant = Grant {
            train: c.id,
            seen: now,
            past: true,
            entered: true,
            from: under.unwrap_or(0),
        };
        Some((r, grant))
    }

    /// Where train `i` has to stop (distance from its origin) at a signal whose track is not
    /// free, or `None`. A train that gets the track keeps what it still needs of it.
    pub(super) fn signal_stop(&mut self, i: usize) -> Option<f32> {
        let c = &self.cars[i];
        if self.signal_routes.routes.is_empty() || !c.is_train() {
            return None;
        }
        let (st, id, now) = (&c.state, c.id, self.time);
        // (nobody waits for a train that boards or has time left before it departs)
        let resting = c.at_station() || c.bus.as_ref().is_some_and(|b| b.rests());
        let ask = ask_reach(st);
        let standing = st.speed < 0.5;
        let next = (!resting)
            .then(|| self.signal_ahead(id, &self.signal_way(st, ask + LOOK), st.front))
            .flatten();
        let Some((r, at)) = next.filter(|n| n.1 <= ask) else {
            self.signal_routes.waiting.remove(&id);
            return None;
        };
        let since = (self.signal_routes.waiting.get(&id)).map_or(now, |w| w.since);
        let patient = !(standing && now - since > PATIENCE);
        let stands = |g: &Grant| {
            let other = self.index_of.get(&g.train).map(|&j| &self.cars[j]);
            other.is_none_or(|o| o.state.speed < 0.5)
        };
        let led = self.before_the_player(st, r);
        let granted = self.signal_routes.others(r, Some(id), now);
        let granted = granted.filter(|g| !led || g.train != PLAYER);
        let behind = self.on_route(r, i, !led).or_else(|| {
            let mut kept = granted.filter(|g| patient || g.past || !stands(g));
            kept.next().map(|g| Some(g.train))
        });
        let sys = &mut self.signal_routes;
        // (the points were set for another way out of the signal before)
        let signal = sys.routes[r].signal;
        for o in sys.routes.iter_mut().filter(|o| o.signal == signal) {
            o.held = o.held.filter(|g| g.train != id || g.past);
        }
        if let Some(behind) = behind {
            sys.waiting.insert(id, Wait { since, behind });
            return Some(at);
        }
        sys.waiting.remove(&id);
        sys.routes[r].held = Some(Grant {
            train: id,
            seen: now,
            past: false,
            entered: false,
            from: 0,
        });
        None
    }

    fn path(&self, lane: usize) -> Option<Path> {
        let key = self.net.lanes.get(lane)?.key?;
        Some((key.id, key.path))
    }

    fn train_paths(&self, c: &AiCar) -> Vec<Path> {
        let lanes = self.train_lanes(c);
        lanes.into_iter().filter_map(|l| self.path(l)).collect()
    }

    /// The map pieces on a train's `way` and where each begins.
    fn piece_ids(&self, way: &[(usize, f32)]) -> Vec<(i64, f32)> {
        let piece = |&(l, d): &(usize, f32)| self.path(l).map(|p| (p.0, d));
        let mut ids: Vec<(i64, f32)> = way.iter().filter_map(piece).collect();
        ids.dedup_by_key(|x| x.0);
        ids
    }

    /// The next signal on the `way` of train `id` that its nose is not past: the route of it the
    /// train takes, and its place. One put out between a signal and its points waits where it is.
    fn signal_ahead(&self, id: u64, way: &[(usize, f32)], nose: f32) -> Option<(usize, f32)> {
        let past = |signal: i64| {
            let mut grants = (self.signal_routes.routes.iter())
                .filter(|r| r.signal == signal)
                .filter_map(|r| r.holder(self.time));
            grants.any(|g| g.train == id && g.past)
        };
        let ids = self.piece_ids(way);
        let mut best: Option<(usize, f32, usize)> = None;
        for (k, r) in self.signal_routes.routes.iter().enumerate() {
            let Some(first) = ids.iter().position(|x| x.0 == r.pieces[0]) else {
                continue;
            };
            let Some(same) = r.matches(0, &ids[first..]) else {
                continue;
            };
            let start = ids[first].1;
            let mut at = self.signal_place(r.signal, way, start).unwrap_or(start);
            if at - nose < -0.5 {
                if start - nose < -0.5 || past(r.signal) {
                    continue;
                }
                at = nose;
            }
            if best.is_none_or(|b| at < b.1 - 0.5 || (at < b.1 + 0.5 && same > b.2)) {
                best = Some((k, at, same));
            }
        }
        best.map(|b| (b.0, b.1))
    }

    fn signal_place(&self, signal: i64, way: &[(usize, f32)], start: f32) -> Option<f32> {
        let p = *self.signal_routes.places.1.get(&signal)?;
        way.iter()
            .filter(|(_, d)| *d <= start + 0.1)
            .filter_map(|&(l, d)| {
                let (s, off) = self.net.lanes[l].nearest_point(p)?;
                (off < BESIDE).then_some((d + s, off))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0)
    }

    /// The train but `i` that is on route `r` (`Some(None)`: the player's, if that counts). One
    /// that gave up counts until it is taken off.
    fn on_route(&self, r: usize, i: usize, player: bool) -> Option<Option<u64>> {
        let on = |paths: &[Path]| self.signal_routes.routes[r].first_under(paths).is_some();
        let player = player && self.player_rail.is_some_and(|p| p.train);
        let player = player.then(|| {
            let lanes = self.player_rail_lanes().into_iter();
            lanes.filter_map(|l| self.path(l)).collect::<Vec<_>>()
        });
        if player.is_some_and(|paths| on(&paths)) {
            return Some(None);
        }
        let mut trains = (self.cars.iter().enumerate())
            .filter(|(j, c)| *j != i && c.is_train() && on(&self.train_paths(c)));
        trains.next().map(|(_, c)| Some(c.id))
    }
}
