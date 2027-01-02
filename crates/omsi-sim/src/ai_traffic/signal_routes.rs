//! The railway signals of the map (`signalroutes.cfg`): an AI train waits at one until the track
//! of its route is free. Two trains came at each other on a single track before (#5839).

use super::*;
use hashbrown::HashMap;
use omsi_map::ailists::SignalRoute;

/// How far past its braking distance (m) a train asks for the track, and how far it looks.
const ASK_BEFORE: f32 = 60.0;
const LOOK: f32 = 1000.0;
/// A signal stands at most this far from its track (m), else the route's start is the place.
const BESIDE: f64 = 12.0;
/// A grant its train has not asked for again lasts this long (s).
const KEPT: f32 = 20.0;
/// After this long (s) at a signal a train goes on though another was granted the track, if
/// nobody is on it.
const PATIENCE: f32 = 300.0;

#[derive(Debug, Clone)]
struct Route {
    signal: i64,
    /// Its track pieces' map ids, in the direction of travel.
    pieces: Vec<i64>,
    /// The paths of those pieces: a piece can carry a second track that is not the route's.
    paths: Vec<(i64, i64)>,
    /// The routes that use a path of it, itself included.
    shares: Vec<usize>,
    held: Option<Grant>,
}

#[derive(Debug, Clone, Copy)]
struct Grant {
    train: u64,
    seen: f32,
    /// The train has been on the route: it ends when the last car has left.
    entered: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SignalRoutes {
    routes: Vec<Route>,
    /// Where the signals stand, and the scenery's generation that was read at.
    places: (Option<u64>, HashMap<i64, DVec3>),
    waiting: HashMap<u64, f32>,
}

impl SignalRoutes {
    pub fn new(routes: &[SignalRoute]) -> Self {
        let mut routes: Vec<Route> = routes
            .iter()
            .map(|r| {
                let mut pieces: Vec<i64> = r.entries.iter().map(|e| e[0]).collect();
                pieces.dedup();
                Route {
                    signal: r.signal.0,
                    pieces,
                    paths: r.entries.iter().map(|e| (e[0], e[1])).collect(),
                    shares: Vec::new(),
                    held: None,
                }
            })
            // (the direction is read off two pieces at least)
            .filter(|r| r.pieces.len() > 1)
            .collect();
        for k in 0..routes.len() {
            let paths: hashbrown::HashSet<_> = routes[k].paths.iter().copied().collect();
            routes[k].shares = (0..routes.len())
                .filter(|&o| routes[o].paths.iter().any(|p| paths.contains(p)))
                .collect();
        }
        Self {
            routes,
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

    /// The signals that show stop because another train was granted their track.
    pub(super) fn closed(&self, now: f32) -> hashbrown::HashSet<i64> {
        if self.routes.iter().all(|r| r.holder(now).is_none()) {
            return Default::default();
        }
        let taken = |r: &Route| {
            let own = r.holder(now);
            let mut others = r.shares.iter().filter_map(|&k| self.routes[k].holder(now));
            others.any(|t| Some(t) != own)
        };
        let free = self.routes.iter().filter(|r| !taken(r));
        let open: hashbrown::HashSet<i64> = free.map(|r| r.signal).collect();
        let signals = self.routes.iter().map(|r| r.signal);
        signals.filter(|s| !open.contains(s)).collect()
    }
}

impl Route {
    fn holder(&self, now: f32) -> Option<u64> {
        let fresh = self.held.filter(|g| now - g.seen < KEPT);
        fresh.map(|g| g.train)
    }
}

impl TrafficSim {
    /// Where train `i` has to stop (distance from its origin) at a signal whose track is not
    /// free, or `None`. A train that gets the track keeps it until its last car has left it.
    pub(super) fn signal_stop(&mut self, i: usize) -> Option<f32> {
        let c = &self.cars[i];
        if self.signal_routes.routes.is_empty() || !c.is_train() {
            return None;
        }
        // (nobody waits for a train that boards or has time left before it departs)
        let resting = c.at_station() || c.bus.as_ref().is_some_and(|b| b.rests());
        let (st, id, now) = (&c.state, c.id, self.time);
        let holds = |r: &Route| r.held.is_some_and(|g| g.train == id);
        if resting && !self.signal_routes.routes.iter().any(holds) {
            self.signal_routes.waiting.remove(&id);
            return None;
        }
        let ask = st.front + st.speed * st.speed / (2.0 * st.decel.max(0.3)) + ASK_BEFORE;
        let (nose, standing) = (st.front, st.speed < 0.5);
        let way = self.train_way(st, ask + LOOK);
        self.keep_grants(i, &way, resting);
        let next = self.signal_ahead(&way, nose);
        let Some((r, at)) = next.filter(|n| !resting && n.1 <= ask) else {
            self.signal_routes.waiting.remove(&id);
            return None;
        };
        let empty = !self.route_occupied(r, i);
        let granted = self.granted_to_another(r, id, now);
        if !self.signal_routes.waiting.contains_key(&id) {
            let cars = &self.cars;
            let waiting = &mut self.signal_routes.waiting;
            waiting.retain(|w, _| cars.iter().any(|c| c.id == *w));
            waiting.insert(id, now);
        }
        let waited = now - self.signal_routes.waiting[&id];
        let sys = &mut self.signal_routes;
        if empty && (!granted || (standing && waited > PATIENCE)) {
            sys.waiting.remove(&id);
            // (the points were set for another way out of the signal before)
            let signal = sys.routes[r].signal;
            for o in sys.routes.iter_mut().filter(|o| o.signal == signal) {
                o.held = o.held.filter(|g| g.train != id || g.entered);
            }
            sys.routes[r].held = Some(Grant {
                train: id,
                seen: now,
                entered: false,
            });
            return None;
        }
        if holds(&sys.routes[r]) {
            sys.routes[r].held = None;
        }
        Some(at)
    }

    /// Renew what train `i` was granted while it is on the track, or past the signal and on its
    /// way there; give it back once the last car has left.
    fn keep_grants(&mut self, i: usize, way: &[(usize, f32)], resting: bool) {
        let (id, nose, now) = (self.cars[i].id, self.cars[i].state.front, self.time);
        for k in 0..self.signal_routes.routes.len() {
            let r = &self.signal_routes.routes[k];
            let Some(mut grant) = r.held.filter(|g| g.train == id) else {
                continue;
            };
            let first = way.iter().find(|&&(l, _)| {
                let key = self.net.lanes[l].key;
                key.is_some_and(|k| k.id == r.pieces[0])
            });
            let signal = first.map(|&(_, d)| self.signal_place(r.signal, way, d).unwrap_or(d));
            let passed = signal.is_none_or(|at| at - nose < -0.5);
            let on = self.on_route(k, &self.train_lanes(&self.cars[i]));
            // (the signal can stand on the route's first piece)
            if on && (passed || grant.entered) {
                (grant.seen, grant.entered) = (now, true);
            } else if first.is_some() && !grant.entered && (passed || !resting) {
                grant.seen = now;
            }
            let left = grant.entered && !on;
            self.signal_routes.routes[k].held = (!left).then_some(grant);
        }
    }

    /// The next signal on a train's `way` that its nose is not past: the route of it the train
    /// takes, and its place.
    fn signal_ahead(&self, way: &[(usize, f32)], nose: f32) -> Option<(usize, f32)> {
        let key = |l: usize| self.net.lanes[l].key.map(|k| k.id);
        let mut ids: Vec<(i64, f32)> = way
            .iter()
            .filter_map(|&(l, d)| key(l).map(|id| (id, d)))
            .collect();
        ids.dedup_by_key(|x| x.0);
        let mut best: Option<(usize, f32, usize)> = None;
        for (k, r) in self.signal_routes.routes.iter().enumerate() {
            let Some(first) = ids.iter().position(|x| x.0 == r.pieces[0]) else {
                continue;
            };
            let ahead = &ids[first..];
            let same = ahead.iter().zip(&r.pieces).take_while(|(a, b)| a.0 == **b);
            let same = same.count();
            if same < 2 || same < r.pieces.len().min(ahead.len()) {
                continue;
            }
            let start = ids[first].1;
            let at = self.signal_place(r.signal, way, start).unwrap_or(start);
            if at - nose < -0.5 {
                continue;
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

    fn granted_to_another(&self, r: usize, id: u64, now: f32) -> bool {
        let routes = &self.signal_routes.routes;
        let mut holders = routes[r]
            .shares
            .iter()
            .filter_map(|&k| routes[k].holder(now));
        holders.any(|t| t != id)
    }

    fn on_route(&self, r: usize, lanes: &[usize]) -> bool {
        let paths = &self.signal_routes.routes[r].paths;
        lanes.iter().any(|&l| {
            let key = self.net.lanes.get(l).and_then(|l| l.key);
            key.is_some_and(|k| paths.contains(&(k.id, i64::from(k.path))))
        })
    }

    /// Whether a train other than `i` is on route `r`.
    fn route_occupied(&self, r: usize, i: usize) -> bool {
        let train = |(j, c): (usize, &AiCar)| {
            j != i && !c.gone && c.is_train() && self.on_route(r, &self.train_lanes(c))
        };
        let player = self.player_rail.is_some_and(|p| p.train)
            && self.on_route(r, &self.player_rail_lanes());
        player || self.cars.iter().enumerate().any(train)
    }
}
