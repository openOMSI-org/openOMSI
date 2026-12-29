//! Fast roads of several lanes (#4972): which lanes make one up, and how the cars drive
//! there. The maps do not say what a motorway is, so it is told by its lanes: side by side,
//! each with a high limit. On one the cars keep further apart, pass a slower one early, move
//! over for somebody joining, take a lane beside for theirs only if it runs on along with
//! the road (not an exit), and most of them appear in the lane on their own side.

use super::tick::ByLane;
use super::*;

/// A lane counts as part of a fast road from this limit on (km/h): below it, two lanes side
/// by side are a town's street, with turns to be in lane for.
const FAST_KMH: f32 = 70.0;
/// ... beside one whose limit is at most this much off (km/h).
const ALIKE_KMH: f32 = 40.0;
/// The time gap kept there, times the driver's own.
pub const FAST_HEADWAY: f32 = 1.3;
/// A car ahead slower than this share of the speed a driver would like is passed (in town
/// only a much slower one, see `discretionary_wish`). At 0.9 the passing took so long that
/// the overtaking lane filled up, and most cars came to the roundabout behind it in that lane.
pub const FAST_WORTH_PASSING: f32 = 0.75;
/// The share of a lane's random traffic that appears in it when it is one for overtaking.
const OVERTAKING_SHARE: f32 = 0.35;
/// How far along the road a lane beside must be seen to run on with it (m).
const RUNS_ON: f32 = 200.0;
/// ... unless the fast road is over less than this far on (m): before a roundabout each lane
/// goes its own way, and none of them is an exit.
const ROAD_ENDS: f32 = 100.0;
/// A lane that runs into the one beside it within this far (m) is a slip road.
const SLIP_ROAD: f32 = 400.0;
/// A fast car counts as coming to a joint this long before (s): the longest gap a driver
/// waits for there.
const SEEN_COMING: f32 = 8.0;
/// How far behind and ahead a driver looks before moving over there (m).
pub(super) const FAST_LOOK_BACK: f32 = 180.0;
pub(super) const FAST_LOOK_AHEAD: f32 = 60.0;
/// How long before a joint a driver looks out for somebody joining (s), and how close in
/// time the two must get there (s).
const JOINERS_LOOK: f32 = 8.0;
const JOINERS_CLOSE: f32 = 3.0;
/// Back to its own side: the gap a car wants there to one ahead that is no slower (s, and m
/// on top), and for how long it must not want to pass a slower one (s).
const BACK_GAP: (f32, f32) = (1.5, 5.0);
const BACK_FOR: f32 = 8.0;
/// The lane for overtaking gains a car something when who is ahead in it is at least this much
/// faster than who it would pass (m/s): before a roundabout both lanes have their queue.
const GAINS: f32 = 1.0;
/// The least time between a change of lanes and one the other way there (in town
/// `NO_SWING_BACK`, 340 m alone in the overtaking lane at 82 km/h).
pub const FAST_SWING_BACK: f32 = 8.0;
/// At most this many lanes are followed on from the end of a car's plan (a ring has no end).
const FOLLOWED_ON: usize = 16;

/// The lane beside `l` on the side for overtaking.
fn pass_side(net: &Network, l: usize) -> Option<usize> {
    let lane = net.lanes.get(l)?;
    if net.left_hand { lane.right } else { lane.left }
}

/// The lane beside `l` on the side the traffic keeps to.
fn keep_side(net: &Network, l: usize) -> Option<usize> {
    let lane = net.lanes.get(l)?;
    if net.left_hand { lane.left } else { lane.right }
}

fn fast_pair(net: &Network, a: usize, b: usize) -> bool {
    let (a, b) = (&net.lanes[a], &net.lanes[b]);
    let kmh = (a.speed_limit_kmh, b.speed_limit_kmh);
    a.kind == LaneKind::Street
        && b.kind == LaneKind::Street
        && kmh.0.min(kmh.1) >= FAST_KMH
        && (kmh.0 - kmh.1).abs() <= ALIKE_KMH
}

/// Is lane `l` one of several of a fast road?
pub fn on_fast_road(net: &Network, l: usize) -> bool {
    net.lanes.get(l).is_some_and(|lane| {
        let beside = [lane.left, lane.right];
        beside.into_iter().flatten().any(|b| fast_pair(net, l, b))
    })
}

/// Is lane `l` one for overtaking: a fast road's, with a lane open to cars on the side the
/// traffic keeps to?
pub fn overtaking_lane(net: &Network, l: usize) -> bool {
    keep_side(net, l).is_some_and(|b| {
        let lane = &net.lanes[b];
        fast_pair(net, l, b) && !lane.no_cars && lane.density > 0.0
    })
}

impl TrafficSim {
    /// Fewer random cars appear in lane `l` if it is one for overtaking: the lanes of a fast
    /// road are one road, which each of them filled as if it were a road of its own.
    pub(super) fn thin_overtaking_lane(&mut self, l: usize) {
        if overtaking_lane(&self.net, l) {
            self.net.lanes[l].density *= OVERTAKING_SHARE;
        }
    }

    /// Car `i`'s pace on the lane it is on: in one for overtaking nobody dawdles below the
    /// limit (`AiState::pace`), and on a fast road it keeps further back (the factor of its
    /// time gap, returned).
    pub(super) fn motorway_pace(&mut self, i: usize) -> f32 {
        let lane = self.cars[i].state.lane;
        let overtaking = overtaking_lane(&self.net, lane);
        self.cars[i].state.pace = if overtaking { 1.0 } else { 0.0 };
        if overtaking || on_fast_road(&self.net, lane) {
            FAST_HEADWAY
        } else {
            1.0
        }
    }

    /// The lane after `l` where only one leads on (of several, only one open to the traffic).
    pub(super) fn only_next(&self, l: usize) -> Option<usize> {
        let next = &self.net.lanes[l].next;
        if let [next] = next[..] {
            return Some(next);
        }
        let mut open = next.iter().filter(|&&n| self.net.lanes[n].density > 0.0);
        open.next().copied().filter(|_| open.next().is_none())
    }

    /// The lanes ahead of a car: those it has planned, and on from there as long as only one
    /// leads on. (A plan reaches 90 m, three seconds at a motorway's speed.)
    pub(super) fn way_ahead(&self, st: &AiState) -> impl Iterator<Item = usize> {
        let last = st.upcoming().last().unwrap_or(st.lane);
        let on = std::iter::successors(self.only_next(last), |&l| self.only_next(l));
        st.upcoming().chain(on.take(FOLLOWED_ON))
    }

    /// The way of a fast car on from `way` (`way_lanes`, which ends about 100 m ahead), as far
    /// as it gets in `SEEN_COMING`: whoever waits to join there from a standstill has to see it.
    pub(super) fn seen_coming(&self, st: &AiState, way: &mut Vec<(usize, f32)>) {
        let reach = st.speed * SEEN_COMING;
        if st.speed * 3.6 < FAST_KMH {
            return;
        }
        for _ in 0..FOLLOWED_ON {
            let Some(&(l, d)) = way.last() else { return };
            let d = d + self.net.lanes[l].length();
            let Some(next) = self.only_next(l).filter(|_| d < reach) else {
                return;
            };
            way.push((next, d));
        }
    }

    /// Does a solid line (`[rule] overtaking_prohib`) keep the car in its lane somewhere on the
    /// next `within` metres?
    pub(super) fn solid_line(&self, st: &AiState, beside: usize, within: f32) -> bool {
        let lanes = &self.net.lanes;
        let mut d = lanes[st.lane].length() - st.s;
        let ahead = self.way_ahead(st).take_while(|&l| {
            let near = d < within;
            d += lanes[l].length();
            near
        });
        let mut all = [beside, st.lane].into_iter().chain(ahead);
        all.any(|l| lanes[l].no_overtaking)
    }

    /// Does `beside`, the lane next to car `i`'s on its own side, run on along the way the
    /// car takes, as far as that is known? An exit leaves the road, or ends beside it; where the
    /// road itself is over (a roundabout) either lane will do.
    pub(super) fn runs_on_beside(&self, st: &AiState, beside: usize) -> bool {
        let mut at = beside;
        let mut d = self.net.lanes[st.lane].length() - st.s;
        let mut way = self.way_ahead(st);
        while let Some(l) = way.next() {
            if d > RUNS_ON {
                break;
            }
            match keep_side(&self.net, l).filter(|n| self.net.lanes[at].next.contains(n)) {
                Some(n) => at = n,
                None => return self.fast_road_over(std::iter::once(l).chain(way)),
            }
            d += self.net.lanes[l].length();
        }
        true
    }

    /// Is `slip` a slip road beside lane `road`, which it runs into further on? Its drivers
    /// move over as soon as there is room, not at the very end, and nobody moves back onto it
    /// (#5545). Seen from `s` on it: a lane that only ends far ahead is one of the road's own.
    pub(super) fn slip_road(&self, slip: usize, road: usize, s: f32) -> bool {
        let on =
            |l: usize| std::iter::successors(Some(l), |&l| self.only_next(l)).take(FOLLOWED_ON);
        let road: Vec<usize> = on(road).collect();
        let mut from = slip;
        let mut left = SLIP_ROAD + s;
        for l in on(slip).skip(1) {
            left -= self.net.lanes[from].length();
            if left < 0.0 {
                return false;
            }
            if let Some(k) = road.iter().position(|&r| r == l).filter(|&k| k > 0) {
                let joint = &self.net.lanes[l];
                let h = (joint.start_heading() as f64).to_radians();
                // (the one that comes in from the side is the slip road)
                let bends = |p: usize| {
                    let p = &self.net.lanes[p];
                    let d = joint.start() - p.at((p.length() - 30.0).max(0.0)).0;
                    (d.x * h.cos() - d.y * h.sin()).abs()
                };
                return joint.speed_limit_kmh >= FAST_KMH && bends(from) > bends(road[k - 1]) + 0.5;
            }
            from = l;
        }
        false
    }

    /// Is the fast road over within `ROAD_ENDS` along `way`: a slower lane comes, or none at all?
    /// Where the way only ends in the unknown (a fork the car has not planned yet) it goes on.
    fn fast_road_over(&self, way: impl Iterator<Item = usize>) -> bool {
        let mut d = 0.0;
        for lane in way.map(|l| &self.net.lanes[l]) {
            if lane.speed_limit_kmh < FAST_KMH {
                return true;
            }
            d += lane.length();
            if d >= ROAD_ENDS {
                return false;
            }
            if lane.next.is_empty() {
                return true;
            }
        }
        false
    }

    /// Does car `i`, behind one that drives `v` (m/s), get on faster in `side`, the lane for
    /// overtaking? Not where the next one there, up to `look` m on, is as slow.
    pub(super) fn faster_beside(
        &self,
        i: usize,
        (side, s): (usize, f32),
        (v, look): (f32, f32),
        by_lane: &ByLane,
    ) -> bool {
        let way = self.way_ahead(&self.cars[i].state);
        let way: Vec<usize> = way.map_while(|l| pass_side(&self.net, l)).collect();
        self.obstacle_from(i, side, s, Some(&way), look, by_lane)
            .is_none_or(|(d, beside, _)| d > look || beside > v + GAINS)
    }

    /// Is there room for car `i` in `side`, the lane it would go back to: nobody beside it or
    /// close behind, and nobody ahead (on the pieces of road after it too) whom it would soon
    /// pass again? It passes who drives slower than `slow` (m/s) from `look` m on; the others
    /// need no more than the usual gap.
    pub(super) fn room_to_go_back(
        &self,
        i: usize,
        (side, s): (usize, f32),
        (slow, look): (f32, f32),
        by_lane: &ByLane,
    ) -> bool {
        let st = &self.cars[i].state;
        let gap = st.speed * BACK_GAP.0 + BACK_GAP.1;
        // (nor does it pass one that drives off faster than itself, `discretionary_wish`)
        let slow = slow.min(st.speed + 1.0);
        if !self.lane_clear(i, side, s, 20.0, gap.min(30.0), by_lane) {
            return false;
        }
        let way: Vec<usize> = self
            .way_ahead(st)
            .map_while(|l| keep_side(&self.net, l))
            .collect();
        let far = look + BACK_FOR * st.speed;
        self.obstacle_from(i, side, s, Some(&way), far, by_lane)
            .is_none_or(|(d, v, _)| {
                d - st.front > gap && (v >= slow || d > look + BACK_FOR * (st.speed - v))
            })
    }

    /// Is somebody about to join the lane of car `i` close to it: on a lane that runs into
    /// its own ahead at about the same time (the player's bus too), or waiting beside it to
    /// move over?
    pub(super) fn somebody_joins(&self, i: usize, by_lane: &ByLane) -> bool {
        let st = &self.cars[i].state;
        let speed = st.speed.max(1.0);
        if let Some(side) = keep_side(&self.net, st.lane) {
            let waits = by_lane.get(&side).into_iter().flatten().any(|&(j, s, ..)| {
                let ahead = self.net.beside_s(side, st.lane, s) - st.s;
                (-10.0..60.0).contains(&ahead)
                    && self.cars[j]
                        .sideways
                        .waiting
                        .is_some_and(|(to, at)| to == st.lane && self.time - at < 0.5)
            });
            if waits {
                return true;
            }
        }
        self.runs_in((st.lane, st.s, speed), self.way_ahead(st), by_lane)
    }

    /// The same for `side`, the lane beside car `i`'s that it would move back to and that runs
    /// on along its way: whoever comes into it there would find the car in the way.
    pub(super) fn somebody_joins_beside(&self, i: usize, side: usize, by_lane: &ByLane) -> bool {
        let st = &self.cars[i].state;
        let s = self.net.beside_s(st.lane, side, st.s);
        let way = self.way_ahead(st).map_while(|l| keep_side(&self.net, l));
        self.runs_in((side, s, st.speed.max(1.0)), way, by_lane)
    }

    /// Does somebody come to a joint of `way` from another lane at about the time a car `s` m
    /// along `lane` at `speed` gets there?
    fn runs_in(
        &self,
        (lane, s, speed): (usize, f32, f32),
        way: impl Iterator<Item = usize>,
        by_lane: &ByLane,
    ) -> bool {
        let mut from = lane;
        let mut before = self.net.lanes[from].length() - s;
        for next in way {
            let mine = before / speed;
            if mine > JOINERS_LOOK {
                break;
            }
            let close = |left: f32, v: f32| v > 3.0 && (left / v - mine).abs() < JOINERS_CLOSE;
            for &f in self.net.prev.get(next).into_iter().flatten() {
                if f == from {
                    continue;
                }
                let len = self.net.lanes[f].length();
                let cars = by_lane.get(&f).into_iter().flatten();
                let joins = cars.filter(|e| !e.3).any(|&(j, s, ..)| {
                    let o = &self.cars[j].state;
                    let goes = o.planned_next.or_else(|| self.only_next(f));
                    goes == Some(next) && close(len - s, o.speed)
                }) || self.way_users.iter().any(|u| {
                    u.lanes
                        .iter()
                        .any(|&(l, d)| l == f && close(d + len, u.speed))
                });
                if joins {
                    return true;
                }
            }
            before += self.net.lanes[next].length();
            from = next;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::lateral_tests::{net_of, street};
    use super::super::scenario_tests::{Fixture, add_car, traffic};
    use super::*;
    use crate::traffic::LaneBuilder;

    /// Two lanes north at 100 km/h: 0 left and 1 right, going on as 2 and 3 after `len` m
    /// (3 beside 2 unless it is an `exit`), and a slip road (4) that runs into 3.
    fn motorway(len: f64, exit: bool) -> Network {
        let mut lanes = vec![
            street(-3.5, 0.0, 0.0, len),
            street(0.0, 0.0, 0.0, len),
            street(-3.5, len, 0.0, 900.0),
            street(0.0, len, if exit { 15.0 } else { 0.0 }, 900.0),
            street(26.05, len - 147.72, -10.0, 150.0),
        ];
        for l in &mut lanes {
            l.speed_limit_kmh = 100.0;
        }
        let beside: &[(usize, usize)] = if exit { &[(0, 1)] } else { &[(0, 1), (2, 3)] };
        net_of(lanes, beside)
    }

    #[test]
    fn only_fast_lanes_side_by_side_make_a_fast_road() {
        let mut net = motorway(200.0, false);
        assert!(on_fast_road(&net, 0) && on_fast_road(&net, 1));
        assert!(!on_fast_road(&net, 4));
        assert!(overtaking_lane(&net, 0) && !overtaking_lane(&net, 1));
        // a bus lane on the outside leaves the other one the cars' own lane
        net.lanes[1].no_cars = true;
        assert!(!overtaking_lane(&net, 0));
        net.lanes[1].no_cars = false;
        net.lanes[1].speed_limit_kmh = 50.0;
        assert!(!on_fast_road(&net, 0));
    }

    #[test]
    fn fewer_cars_appear_in_the_overtaking_lane() {
        let f = Fixture::new();
        let t = traffic(&f, motorway(200.0, false));
        assert!(t.net.lanes[0].density < t.net.lanes[1].density * 0.5);
        assert!(t.net.lanes[0].density > 0.0);
    }

    /// Two lanes north at 100 km/h in `n` pieces of 25 m: 0 left and 1 right, then 2 and 3, ...
    fn short_pieces(n: usize) -> Network {
        let mut lanes: Vec<_> = (0..n)
            .flat_map(|i| [-3.5, 0.0].map(|x| street(x, i as f64 * 25.0, 0.0, 25.0)))
            .collect();
        for l in &mut lanes {
            l.speed_limit_kmh = 100.0;
        }
        let beside: Vec<(usize, usize)> = (0..n).map(|i| (2 * i, 2 * i + 1)).collect();
        net_of(lanes, &beside)
    }

    #[test]
    fn a_car_goes_back_to_its_side_on_short_pieces() {
        let f = Fixture::new();
        let mut t = traffic(&f, short_pieces(60));
        let me = add_car(&mut t, &f, 0, 5.0, 0x31, Some(27.0));
        for _ in 0..300 {
            t.tick(0.05, None);
        }
        let c = t.cars.iter().find(|c| c.id == me).unwrap();
        assert_eq!(c.state.lane % 2, 1, "in the outer lane");
    }

    /// A slow car ahead in the outer lane: one behind it passes, but not where the next car in the
    /// overtaking lane is as slow (the queues before a roundabout).
    #[test]
    fn a_car_does_not_pass_where_the_lane_beside_is_as_slow() {
        let f = Fixture::new();
        for beside_kmh in [None, Some(40.0), Some(75.0)] {
            let mut t = traffic(&f, short_pieces(60));
            // (85 m on in its lane, and 75 m on beside it)
            let me = add_car(&mut t, &f, 1, 5.0, 0x31, Some(22.0));
            add_car(&mut t, &f, 7, 15.0, 0x32, Some(40.0 / 3.6));
            if let Some(kmh) = beside_kmh {
                add_car(&mut t, &f, 6, 5.0, 0x33, Some(kmh / 3.6));
            }
            for c in &mut t.cars {
                c.state.change_cooldown = 0.0;
                c.state.max_speed_kmh = if c.id == me {
                    82.0
                } else {
                    c.state.speed * 3.6
                };
            }
            let mut over = false;
            for _ in 0..160 {
                t.tick(0.05, None);
                let c = t.cars.iter().find(|c| c.id == me).unwrap();
                over |= c.state.lane % 2 == 0 || c.state.change.is_some();
            }
            assert_eq!(over, beside_kmh != Some(40.0), "beside: {beside_kmh:?}");
        }
    }

    /// A car in the overtaking lane of a road of 25 m pieces, beside a gap of 115 m in the outer
    /// lane: it goes back between two that drive about as fast, not behind a slower one.
    #[test]
    fn a_car_goes_back_into_a_gap_but_not_behind_a_slower_one() {
        let f = Fixture::new();
        for (ahead_kmh, back) in [(80.0, true), (50.0, false)] {
            let mut t = traffic(&f, short_pieces(100));
            // (the pieces' outer lanes are the odd ones)
            let me = add_car(&mut t, &f, 16, 10.0, 0x31, Some(23.0));
            let ahead = add_car(&mut t, &f, 23, 10.0, 0x32, Some(ahead_kmh / 3.6));
            let behind = add_car(&mut t, &f, 13, 20.0, 0x33, Some(22.0));
            for c in &mut t.cars {
                c.state.change_cooldown = 0.0;
                c.state.max_speed_kmh = if c.id == ahead { ahead_kmh } else { 82.0 };
                c.state.speed = c.state.max_speed_kmh / 3.6;
            }
            let mut over = false;
            for _ in 0..140 {
                t.tick(0.05, None);
                let c = t.cars.iter().find(|c| c.id == me).unwrap();
                over |= c.state.lane % 2 == 1;
            }
            assert_eq!(over, back, "behind one at {ahead_kmh} km/h");
            assert!(t.cars.iter().any(|c| c.id == behind));
        }
    }

    #[test]
    fn an_exit_is_no_lane_to_keep_to() {
        let f = Fixture::new();
        // (180 m before the exit the car has planned nothing yet)
        for (exit, s) in [(false, 150.0), (true, 150.0), (false, 20.0), (true, 20.0)] {
            let mut t = traffic(&f, motorway(200.0, exit));
            let me = add_car(&mut t, &f, 0, s, 0x31, Some(20.0));
            t.tick(0.05, None);
            let c = t.cars.iter().find(|c| c.id == me).unwrap();
            assert_eq!(t.runs_on_beside(&c.state, 1), !exit, "from {s} m");
        }
    }

    #[test]
    fn before_a_roundabout_either_lane_will_do() {
        let f = Fixture::new();
        // the lanes part after 200 m, and the road goes on for `on` m before it is a slow one
        for (on, runs_on) in [(30.0, true), (300.0, false)] {
            let mut lanes = vec![
                street(-3.5, 0.0, 0.0, 200.0),
                street(0.0, 0.0, 0.0, 200.0),
                street(-3.5, 200.0, 0.0, on),
                street(0.0, 200.0, 15.0, 60.0),
                street(-3.5, 200.0 + on, 0.0, 60.0),
            ];
            for l in &mut lanes[..3] {
                l.speed_limit_kmh = 100.0;
            }
            let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
            let me = add_car(&mut t, &f, 0, 100.0, 0x31, Some(20.0));
            t.tick(0.05, None);
            let c = t.cars.iter().find(|c| c.id == me).unwrap();
            assert_eq!(t.runs_on_beside(&c.state, 1), runs_on, "{on} m on");
        }
    }

    /// An exit after 200 m, and 60 m after it the road forks (or ends): what comes after a fork
    /// is not known yet, so the road is not over there and the exit is no lane to go back to.
    #[test]
    fn a_fork_soon_after_an_exit_is_not_the_end_of_the_road() {
        let f = Fixture::new();
        for fork in [true, false] {
            let mut lanes = vec![
                street(-3.5, 0.0, 0.0, 200.0),
                street(0.0, 0.0, 0.0, 200.0),
                street(-3.5, 200.0, 0.0, 60.0),
                street(0.0, 200.0, 15.0, 60.0),
            ];
            if fork {
                lanes.push(street(-3.5, 260.0, 0.0, 300.0));
                lanes.push(street(-3.5, 260.0, -15.0, 300.0));
            }
            for l in &mut lanes {
                l.speed_limit_kmh = 100.0;
            }
            let mut t = traffic(&f, net_of(lanes, &[(0, 1)]));
            assert_eq!(t.net.lanes[2].next.len(), if fork { 2 } else { 0 });
            let me = add_car(&mut t, &f, 0, 80.0, 0x31, Some(20.0));
            t.tick(0.05, None);
            let c = t.cars.iter().find(|c| c.id == me).unwrap();
            assert_eq!(t.runs_on_beside(&c.state, 1), !fork, "fork: {fork}");
        }
    }

    /// A map that drives on the left: three lanes north (0 at the kerb, 1, 2), going on as 3, 4
    /// and 5 (3 not beside 4 where it is an `exit`), and a slip road (6) that runs into 3.
    fn left_hand_motorway(exit: bool) -> Network {
        let out = if exit { -15.0 } else { 0.0 };
        let mut lanes = vec![
            street(0.0, 0.0, 0.0, 400.0),
            street(3.5, 0.0, 0.0, 400.0),
            street(7.0, 0.0, 0.0, 400.0),
            street(0.0, 400.0, out, 900.0),
            street(3.5, 400.0, 0.0, 900.0),
            street(7.0, 400.0, 0.0, 900.0),
            street(-26.05, 252.28, 10.0, 150.0),
        ];
        for l in &mut lanes {
            l.speed_limit_kmh = 100.0;
        }
        let beside: &[(usize, usize)] = if exit {
            &[(0, 1), (1, 2), (4, 5)]
        } else {
            &[(0, 1), (1, 2), (3, 4), (4, 5)]
        };
        let mut net = net_of(lanes, beside);
        net.left_hand = true;
        net
    }

    #[test]
    fn three_lanes_on_the_left_keep_to_the_left() {
        let net = left_hand_motorway(false);
        assert_eq!(
            [0, 1, 2].map(|l| keep_side(&net, l)),
            [None, Some(0), Some(1)]
        );
        assert_eq!(
            [0, 1, 2].map(|l| overtaking_lane(&net, l)),
            [false, true, true]
        );
        let f = Fixture::new();
        for exit in [false, true] {
            let mut t = traffic(&f, left_hand_motorway(exit));
            let (middle, inner) = (
                add_car(&mut t, &f, 1, 330.0, 0x31, Some(20.0)),
                add_car(&mut t, &f, 2, 330.0, 0x32, Some(20.0)),
            );
            t.tick(0.05, None);
            let st = |id: u64| &t.cars.iter().find(|c| c.id == id).unwrap().state;
            assert_eq!(t.runs_on_beside(st(middle), 0), !exit, "the kerb lane");
            assert!(t.runs_on_beside(st(inner), 1), "the middle lane runs on");
        }
    }

    /// The car in the middle lane, 130 m before the slip road's end, and who comes along the
    /// slip road beside it: nobody, an AI car, the player's bus or another player's.
    #[test]
    fn a_car_does_not_move_back_in_front_of_one_that_joins() {
        let f = Fixture::new();
        for joins in ["nobody", "a car", "the player", "another player"] {
            let mut t = traffic(&f, left_hand_motorway(false));
            add_car(&mut t, &f, 1, 270.0, 0x31, Some(18.0));
            if joins == "a car" {
                add_car(&mut t, &f, 6, 22.0, 0x32, Some(18.0));
            }
            // (22 m along the slip road)
            let bus = (DVec3::new(-22.23, 273.95, 0.0), 10.0, 6.0, 1.25, 18.0);
            if joins == "another player" {
                t.others = vec![(7, bus)];
            }
            t.tick(0.05, (joins == "the player").then_some(bus));
            let mut by_lane = ByLane::default();
            for (j, c) in t.cars.iter().enumerate() {
                let on = by_lane.entry(c.state.lane).or_default();
                on.push((j, c.state.s, c.state.speed, false));
            }
            let me = t.cars.iter().position(|c| c.state.lane == 1).unwrap();
            assert_eq!(
                t.somebody_joins_beside(me, 0, &by_lane),
                joins != "nobody",
                "{joins}"
            );
        }
    }

    /// A lane (0, going on as 1) with a slip road beside it (2, then 3 over into 1).
    fn with_slip_road() -> Network {
        let over = LaneBuilder::polyline(
            vec![DVec3::new(3.6, 560.0, 0.0), DVec3::new(0.0, 600.0, 0.0)],
            LaneKind::Street,
            3.0,
        );
        let mut lanes = vec![
            street(0.0, 0.0, 0.0, 600.0),
            street(0.0, 600.0, 0.0, 600.0),
            street(3.6, 0.0, 0.0, 560.0),
            over,
        ];
        lanes.iter_mut().for_each(|l| l.speed_limit_kmh = 100.0);
        net_of(lanes, &[(0, 2)])
    }

    #[test]
    fn a_fast_car_several_short_pieces_behind_is_seen() {
        let f = Fixture::new();
        let mut lanes = vec![
            street(0.0, 0.0, 0.0, 40.0),
            street(0.0, 40.0, 0.0, 40.0),
            street(0.0, 80.0, 0.0, 600.0),
            street(3.6, 80.0, 0.0, 600.0),
        ];
        lanes.iter_mut().for_each(|l| l.speed_limit_kmh = 100.0);
        let mut t = traffic(&f, net_of(lanes, &[(2, 3)]));
        add_car(&mut t, &f, 3, 10.0, 0x31, Some(8.0));
        add_car(&mut t, &f, 0, 30.0, 0x32, None);
        t.cars[1].state.speed = 25.0;
        let by_lane = ByLane::from_iter([(0, vec![(1, 30.0, 0.0, false)])]);
        assert!(!t.can_merge(0, 2, 10.0, &by_lane), "it cuts in");
        t.cars[1].state.speed = 9.0;
        assert!(t.can_merge(0, 2, 10.0, &by_lane));
    }

    #[test]
    fn a_car_does_not_leave_a_slip_road_over_a_solid_line() {
        let f = Fixture::new();
        let mut net = with_slip_road();
        net.lanes[2].no_overtaking = true;
        let mut t = traffic(&f, net);
        let me = add_car(&mut t, &f, 2, 170.0, 0x31, Some(20.0));
        for _ in 0..300 {
            t.tick(0.05, None);
            let c = t.cars.iter().find(|c| c.id == me).unwrap();
            assert!(c.state.change.is_none(), "it crossed the line");
        }
    }

    #[test]
    fn a_fast_car_is_seen_coming_from_far() {
        let f = Fixture::new();
        let mut lanes: Vec<_> = (0..10)
            .map(|k| street(0.0, 30.0 * k as f64, 0.0, 30.0))
            .collect();
        lanes.iter_mut().for_each(|l| l.speed_limit_kmh = 100.0);
        let mut t = traffic(&f, net_of(lanes, &[]));
        add_car(&mut t, &f, 0, 5.0, 0x31, None);
        t.cars[0].state.speed = 25.0;
        let reach = |t: &TrafficSim| {
            let mut way = t.way_lanes(&t.cars[0].state, LOOK_AHEAD + 30.0);
            t.seen_coming(&t.cars[0].state, &mut way);
            way.last().unwrap().1
        };
        assert!(reach(&t) > 170.0, "{}", reach(&t));
        t.cars[0].state.speed = 12.0;
        assert!(reach(&t) < 110.0, "{}", reach(&t));
    }

    #[test]
    fn a_car_stays_on_a_slip_road_behind_a_queue() {
        let f = Fixture::new();
        let mut t = traffic(&f, with_slip_road());
        let queue = add_car(&mut t, &f, 2, 300.0, 0x31, Some(0.0));
        let me = add_car(&mut t, &f, 2, 265.0, 0x32, Some(8.0));
        for c in &mut t.cars {
            c.state.change_cooldown = 0.0;
            if c.id == queue {
                c.state.max_speed_kmh = 1.0;
            }
        }
        for _ in 0..200 {
            t.tick(0.05, None);
            let c = t.cars.iter().find(|c| c.id == me).unwrap();
            assert!(
                c.state.lane == 2 && c.state.change.is_none(),
                "it moved over"
            );
        }
    }

    #[test]
    fn a_car_leaves_a_slip_road_before_its_end() {
        let f = Fixture::new();
        let mut t = traffic(&f, with_slip_road());
        assert!(t.slip_road(2, 0, 210.0) && !t.slip_road(2, 0, 100.0));
        let joins = add_car(&mut t, &f, 2, 170.0, 0x31, Some(20.0));
        let stays = add_car(&mut t, &f, 0, 310.0, 0x32, Some(20.0));
        let at = |t: &TrafficSim, id: u64| {
            let c = t.cars.iter().find(|c| c.id == id).unwrap();
            (c.state.lane, c.state.s)
        };
        for _ in 0..300 {
            t.tick(0.05, None);
            assert!(at(&t, stays).0 < 2, "it moved onto the slip road");
            if at(&t, joins).0 == 0 {
                return;
            }
        }
        panic!("still on the slip road: {:?}", at(&t, joins));
    }

    #[test]
    fn a_car_moves_over_for_one_that_joins() {
        let f = Fixture::new();
        for joining in [false, true] {
            let mut t = traffic(&f, motorway(400.0, false));
            let me = add_car(&mut t, &f, 1, 250.0, 0x31, Some(18.0));
            if joining {
                add_car(&mut t, &f, 4, 2.0, 0x32, Some(18.0));
            }
            for c in &mut t.cars {
                c.state.change_cooldown = 0.0;
                c.state.max_speed_kmh = 65.0;
            }
            let mut over = false;
            for _ in 0..200 {
                t.tick(0.05, None);
                let c = t.cars.iter().find(|c| c.id == me).unwrap();
                over |= matches!(c.state.lane, 0 | 2);
            }
            assert_eq!(over, joining, "somebody joining: {joining}");
        }
    }
}
