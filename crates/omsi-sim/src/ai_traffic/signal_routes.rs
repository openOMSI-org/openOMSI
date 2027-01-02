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
/// A granted route is kept this long (s) for a train that has passed the signal and is not on
/// its first piece yet.
const KEPT: f32 = 20.0;
/// After this long (s) at a signal a train goes on, so a route nobody clears stops no line.
const PATIENCE: f32 = 300.0;

#[derive(Debug, Clone)]
struct Route {
    signal: i64,
    /// Its track pieces' map ids, in the direction of travel.
    pieces: Vec<i64>,
    /// The routes that use a piece of it, itself included.
    shares: Vec<usize>,
    /// The train it was granted to, and when that train last asked.
    held: Option<(u64, f32)>,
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
        // (the direction is read off two pieces at least)
        let lists: Vec<(i64, Vec<i64>)> = routes
            .iter()
            .map(|r| {
                let mut pieces: Vec<i64> = r.entries.iter().map(|e| e[0]).collect();
                pieces.dedup();
                (r.signal.0, pieces)
            })
            .filter(|(_, p)| p.len() > 1)
            .collect();
        let shares = |p: &[i64]| -> Vec<usize> {
            (0..lists.len())
                .filter(|&k| lists[k].1.iter().any(|x| p.contains(x)))
                .collect()
        };
        let routes = lists
            .iter()
            .map(|(signal, p)| Route {
                signal: *signal,
                pieces: p.clone(),
                shares: shares(p),
                held: None,
            })
            .collect();
        Self {
            routes,
            ..Default::default()
        }
    }

    pub fn set_places(&mut self, generation: u64, places: impl Iterator<Item = (i64, DVec3)>) {
        if !self.routes.is_empty() && self.places.0 != Some(generation) {
            self.places = (Some(generation), places.collect());
        }
    }

    /// The signals that show stop because another train was granted their track.
    pub(super) fn closed(&self, now: f32) -> hashbrown::HashSet<i64> {
        let fresh = |k: usize| self.routes[k].held.filter(|h| now - h.1 < KEPT);
        let taken = |r: &Route| {
            let own = r.held.filter(|h| now - h.1 < KEPT).map(|h| h.0);
            r.shares
                .iter()
                .any(|&k| fresh(k).is_some_and(|h| Some(h.0) != own))
        };
        let open = |s: i64| self.routes.iter().any(|r| r.signal == s && !taken(r));
        let signals = self.routes.iter().map(|r| r.signal);
        signals.filter(|&s| !open(s)).collect()
    }
}

impl TrafficSim {
    /// Where train `i` has to stop (distance from its origin) at a signal whose track is not
    /// free, or `None`. A train that gets the track keeps it until it has gone through.
    pub(super) fn signal_stop(&mut self, i: usize) -> Option<f32> {
        // (a stop on the way holds the train itself: nobody waits for one that boards)
        let c = &self.cars[i];
        if self.signal_routes.routes.is_empty() || !c.is_train() || c.at_station() {
            return None;
        }
        let (st, id, now) = (&c.state, c.id, self.time);
        let ask = st.front + st.speed * st.speed / (2.0 * st.decel.max(0.3)) + ASK_BEFORE;
        let (r, at) = self.signal_ahead(&self.train_way(st, ask + LOOK), st.front)?;
        if at > ask {
            return None;
        }
        let standing = st.speed < 0.5;
        let free = self.route_free(r, i, now);
        let sys = &mut self.signal_routes;
        let since = *sys.waiting.entry(id).or_insert(now);
        if free || (standing && now - since > PATIENCE) {
            sys.waiting.remove(&id);
            sys.routes[r].held = Some((id, now));
            return None;
        }
        Some(at)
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

    /// Whether route `r` is free for train `i`: nobody else was granted a part of it, no other
    /// train is on it.
    fn route_free(&self, r: usize, i: usize, now: f32) -> bool {
        let (routes, id) = (&self.signal_routes.routes, self.cars[i].id);
        let held = |&k: &usize| {
            let h = routes[k].held;
            h.is_some_and(|(by, seen)| by != id && now - seen < KEPT)
        };
        if routes[r].shares.iter().any(held) {
            return false;
        }
        let on = |l: &usize| {
            let key = self.net.lanes.get(*l).and_then(|l| l.key);
            key.is_some_and(|k| routes[r].pieces.contains(&k.id))
        };
        let train = |(j, c): (usize, &AiCar)| {
            j != i && !c.gone && c.is_train() && self.train_lanes(c).iter().any(on)
        };
        let player =
            self.player_rail.is_some_and(|p| p.train) && self.player_rail_lanes().iter().any(on);
        !player && !self.cars.iter().enumerate().any(train)
    }
}
