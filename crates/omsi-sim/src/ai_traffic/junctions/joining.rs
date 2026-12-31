//! Running into a road from a slip road or a side road that gives way to it (#4975), or
//! into a roundabout (#4976): the two ways do not cross, they become one. The driver on the
//! road only has to be able to follow the one who joins without braking for it, so what
//! counts is the room left behind it once it is in and how much slower it still is then -
//! not a fixed number of seconds, which kept a car rolling at the road's own speed waiting
//! for a bus far off.

use super::super::planning::pass_time;
use super::*;

/// Only a vehicle rolling at this speed or more (m/s) is followed in: behind one that stands
/// or creeps at the joint the next one waits short of it, out of its way.
pub(super) const JOIN_SPEED: f32 = 2.0;
/// A joining car is counted on to be at most this much faster at the joint than now (m/s):
/// its way there may bend.
const JOIN_GAIN: f32 = 3.0;
/// Metres a driver who has joined pulls away briskly for, to get up to the road's speed.
pub const JOIN_BRISK: f32 = 120.0;
/// A vehicle on the road is counted on to come at this speed at least (m/s): one of a queue
/// just moving off is about to be faster, and gets no car put in front of it for being slow.
const ROAD_SPEED: f32 = 7.0;
/// A driver slowing down by more than this (m/s²) is braking.
const BRAKES: f32 = -0.3;

/// What a driver wants left behind the first of two at a joint: a time gap (s), and the
/// braking (m/s²) the second may need to come down to the first one's speed, with `rest` m
/// left between the two then.
#[derive(Debug, Clone, Copy)]
pub struct Spare {
    headway: f32,
    brake: f32,
    rest: f32,
}

/// The one who gives way and joins ahead of a vehicle on the road: comfortable for that one.
pub const JOINING: Spare = Spare {
    headway: 0.9,
    brake: 1.5,
    rest: 2.0,
};
/// The one that follows the other in. Less than `JOINING`: nobody stops for a car which
/// went in on the edge of that.
pub const FOLLOWING: Spare = Spare {
    headway: 0.5,
    brake: 2.5,
    rest: 2.0,
};

/// The one that comes up behind another which is where the two ways meet already: that one is
/// ahead and drives on, so it is a car to follow, however close - stopping short of the
/// joint for it took an emergency brake. Only the room to come down to its speed.
pub const BEHIND: Spare = Spare {
    headway: 0.0,
    brake: 4.0,
    rest: 2.0,
};

/// Seconds a car stands at a joint where two lanes become one before it takes its turn.
const ZIP_WAIT: f32 = 1.5;
/// How far (m) a car that has set off in its turn keeps it: to where it is in the other's way.
const TURN_KEPT: f32 = 6.0;
/// A slow car is taken to speed up to this (m/s) on its way to a joint.
const JOINT_SPEED: f32 = 6.0;

impl AiCar {
    /// It has stood for `dt` s more.
    pub(in crate::ai_traffic) fn stand(&mut self, dt: f32) {
        self.stopped += dt;
        if self.stopped > ZIP_WAIT {
            self.turn_from = self.state.odometer;
        }
    }
}

/// Has car `c`, its front `dist` metres short of a joint, stood there for its turn, or set off
/// in it? `clear`: where it waits for the other lane's cars (`merge_clearance`).
fn has_turn(c: &AiCar, dist: f32, clear: f32) -> bool {
    dist < clear + c.state.min_gap + 2.5 && c.state.odometer - c.turn_from < TURN_KEPT
}

/// How long a car has waited for its turn; one that has set off comes before any that stands.
fn turn_wait(c: &AiCar, dist: f32) -> f32 {
    if c.stopped > 0.0 {
        c.stopped
    } else {
        1.0e4 - dist
    }
}

/// Seconds until a car `dist` metres short of a joint is there.
fn joint_time(st: &AiState, dist: f32) -> f32 {
    pass_time(dist, 0.0, st, st.speed.max(JOINT_SPEED))
}

/// How far before the joint where lane `b` runs into the lane `a` runs into a car on `b`
/// (half width `hb`) keeps its front to be out of the way of a car on `a` (half width
/// `ha`): where `b` has come within the two half widths and a margin of `a` (m, at least
/// one). Waiting a metre short of the joint, a car at a merge of 45 degrees still stood
/// with its nose in the other lane: the car it let go first could not get past it, and
/// the two lanes took turns at a car every quarter of a minute.
fn merge_clearance(net: &Network, b: usize, a: usize, ha: f32, hb: f32) -> f32 {
    let (lb, la) = (&net.lanes[b], &net.lanes[a]);
    let need = (ha + hb + 0.3) as f64;
    let mut x = 1.0f32;
    while x < 12.0 && x < lb.length() {
        let (p, _) = lb.at(lb.length() - x);
        if la.nearest_point(p).is_none_or(|(_, d)| d > need) {
            return x;
        }
        x += 0.5;
    }
    x.min(12.0)
}

/// The first of two on their way to a joint: metres from its front to where the two ways
/// meet (negative once in there), speed, acceleration, seconds until it moves off, length.
#[derive(Debug, Clone, Copy)]
pub struct First {
    pub room: f32,
    pub speed: f32,
    pub accel: f32,
    pub wait: f32,
    pub len: f32,
}

impl First {
    /// One that brakes is not counted on to pull away before the joint: it may be about to
    /// stop short of it.
    fn new(c: &AiCar, room: f32) -> First {
        let st = &c.state;
        let brakes = st.speed > 0.5 && st.acc < BRAKES;
        First {
            room,
            speed: st.speed,
            accel: if brakes { 0.0 } else { st.accel },
            wait: if st.speed < 0.1 { st.reaction } else { 0.0 },
            len: st.front + c.tail,
        }
    }

    /// With the second one `room` metres before the joint at `speed` m/s: is there the room
    /// `spare` asks for between the two when the first gets there?
    pub fn leaves_room(&self, (room, speed): (f32, f32), spare: Spare) -> bool {
        let t = time_to(self.room, self.speed, self.accel) + self.wait;
        let at_joint = (self.speed.powi(2) + 2.0 * self.accel * self.room.max(0.0))
            .sqrt()
            .min(self.speed + JOIN_GAIN);
        let gap = room - speed * t - self.room.min(0.0) - self.len;
        let closing = (speed - at_joint).max(0.0);
        gap > spare.rest + spare.headway * speed + closing * closing / (2.0 * spare.brake)
    }
}

impl TrafficSim {
    /// Car `i` on lane `from` and car `j` on lane `f`, each so many metres short of the joint
    /// where the two become one: does car `j` go in first? Also where car `i` waits for it.
    pub(in crate::ai_traffic) fn goes_in_first(
        &self,
        (i, from, my_dist): (usize, usize, f32),
        (j, f, dist_them): (usize, usize, f32),
        fast: bool,
    ) -> (bool, f32) {
        let (car, other) = (&self.cars[i], &self.cars[j]);
        let (me, them) = (&car.state, &other.state);
        let (mine, theirs) = (car.half_width, other.half_width);
        let my_clear = merge_clearance(&self.net, from, f, theirs, mine);
        let their_clear = merge_clearance(&self.net, f, from, mine, theirs);
        if !fast {
            // A line beyond the taper still takes both cars through the same gap.
            let stops_before = |line: Option<f32>| {
                line.is_none_or(|d| {
                    d - crate::traffic::STOP_LINE_GAP <= dist_them + them.front - their_clear
                })
            };
            if (other.light_hold && stops_before(other.light_at))
                || (other.yielding && stops_before(other.wait_at))
            {
                return (false, my_clear);
            }
            // A queue can stop inside the taper. Once a whole car is ahead,
            // a longer wait behind it cannot reverse the order.
            if my_dist < my_clear && my_dist + me.front + car.tail.max(me.rear) < dist_them {
                return (false, my_clear);
            }
            if dist_them < their_clear
                && dist_them + them.front + other.tail.max(them.rear) < my_dist
            {
                return (true, my_clear);
            }
        }
        let held = fast && (other.yielding || other.light_hold);
        let t_me = joint_time(me, my_dist);
        let t_them = if held {
            f32::MAX
        } else {
            joint_time(them, dist_them)
        };
        let can_stop =
            |st: &AiState, d: f32| d > st.speed * st.speed / (2.0 * st.decel.max(1.0)) + 0.5;
        // (short of where it would be in the other's way, without braking hard at the last metre)
        let stops_short = |st: &AiState, d: f32| can_stop(st, d - 0.7 * st.min_gap);
        let i_stop = stops_short(me, my_dist - my_clear);
        let they_stop = held || stops_short(them, dist_them - their_clear);
        // Taking turns (the zip): a car that has stood at the joint for a few seconds goes
        // next, unless the other can no longer stop gently. By arrival alone the one standing
        // there never came first while the other lane's queue kept rolling, and stood for
        // minutes, the lanes behind it and the junctions they come out of filling up.
        let my_turn = has_turn(car, my_dist, my_clear);
        let their_turn = has_turn(other, dist_them, their_clear) && !held;
        let first = if my_turn && their_turn {
            let more = turn_wait(other, dist_them) - turn_wait(car, my_dist);
            more > 0.1 || (more.abs() <= 0.1 && other.id < car.id)
        } else if i_stop != they_stop {
            i_stop
        } else if i_stop && my_turn != their_turn {
            their_turn
        } else {
            // (who can still brake for the other once that one is at the joint)
            let i_brake = can_stop(me, my_dist - me.speed * t_them);
            let they_brake = can_stop(them, dist_them - them.speed * t_me);
            if fast && i_brake != they_brake {
                i_brake
            } else {
                // who reaches the joint first goes first; a near tie goes to the one already
                // let in (the order is kept, it does not flip frame by frame)
                let kept = car.merge_after == Some(other.id);
                t_them < t_me - 0.4
                    || (kept && t_them < t_me + 1.0)
                    || ((t_them - t_me).abs() <= 0.4
                        && !kept
                        && other.merge_after != Some(car.id)
                        && other.id < car.id)
            }
        };
        (first, my_clear)
    }

    /// Does one of the lanes `a` and `b`, which run into one, give way to the other?
    fn joins(&self, a: usize, b: usize) -> bool {
        self.net.must_yield(a, b) != self.net.must_yield(b, a)
    }

    /// Car `i`, `room` m before the joint on lane `l`, gives way to car `j` (`theirs` m
    /// before it on lane `m`): may it go in ahead of it all the same, leaving `spare`? Also
    /// where the map says of neither lane that it gives way, as at the entries of some
    /// motorways: there whoever claimed the joint first held the other, however far off.
    pub(super) fn joins_ahead(
        &self,
        mine: (usize, usize, f32),
        (j, m, theirs): (usize, usize, f32),
        spare: Spare,
    ) -> bool {
        self.joins_ahead_of(mine, (m, theirs, self.cars[j].state.speed), spare)
    }

    /// The same for any vehicle at `speed`, `theirs` m before the joint on lane `m`: the
    /// player's bus and the other players' get the room an AI car gets.
    pub(super) fn joins_ahead_of(
        &self,
        (i, l, room): (usize, usize, f32),
        (m, theirs, speed): (usize, f32, f32),
        spare: Spare,
    ) -> bool {
        speed > JOIN_SPEED
            && !self.net.must_yield(m, l)
            && First::new(&self.cars[i], room).leaves_room((theirs, speed.max(ROAD_SPEED)), spare)
    }

    /// Car `i`, `room` m before the joint on lane `l`, gives way to lane `m` and can still
    /// stop: does it get there about when a vehicle at `speed` on that lane does, or before
    /// it? That one arrives in `t_j` s, the car is through in `t_clear` s. (Behind one that
    /// is there well before it, it just goes on: `merging_lead`.)
    pub(super) fn runs_in_front(
        &self,
        (i, l, room): (usize, usize, f32),
        m: usize,
        (speed, t_j, t_clear): (f32, f32, f32),
    ) -> bool {
        let st = &self.cars[i].state;
        self.joins(l, m)
            && self.net.must_yield(l, m)
            && stops_before(st.speed, room)
            && t_j > time_to(room, st.speed, st.accel) - 1.0
            && (speed > JOIN_SPEED || t_j < t_clear + 1.0)
    }

    /// Car `i`, `room` m before the joint on lane `l`: does car `j` (`theirs` m before it on
    /// lane `m`), which has decided to go, go in so far ahead that this one simply follows?
    /// One that is in there already is followed closer than one still on its way (`BEHIND`).
    pub(super) fn follows_in(
        &self,
        (i, l, room): (usize, usize, f32),
        (j, m, theirs): (usize, usize, f32),
    ) -> bool {
        let (car, o) = (&self.cars[i], &self.cars[j]);
        // (one that gives way and can still stop has not decided yet)
        let decided = !self.net.must_yield(m, l) || !stops_before(o.state.speed, theirs);
        let spare = if car.joined == Some(o.id) {
            // (it goes on as long as it need not brake harder than drivers usually do)
            Spare {
                headway: 0.0,
                brake: car.state.ordinary_brake,
                rest: 0.5,
            }
        } else if theirs <= 0.3 {
            BEHIND
        } else {
            FOLLOWING
        };
        decided
            && o.state.speed > JOIN_SPEED
            && !o.yielding
            && !o.light_hold
            && First::new(o, theirs).leaves_room((room, car.state.speed), spare)
    }

    /// Does car `j` stand in a lane of its own, short of where that lane runs into the way of
    /// another car (its lanes ahead, `way`) without having the right of way there? However close the two lanes
    /// lie there, it is not in the way: the traffic it waits for does not slow down for it.
    pub(in crate::ai_traffic) fn waits_to_join(&self, j: usize, way: &[(usize, f32)]) -> bool {
        let st = &self.cars[j].state;
        st.speed < 0.5
            && st.change.is_none()
            && !self.cars[j].body.is_loose()
            && st.upcoming().take(2).any(|m| {
                self.net.crossings[m].iter().any(|c| {
                    c.merge
                        && way.iter().any(|w| w.0 == c.other)
                        && !self.net.must_yield(c.other, m)
                })
            })
    }

    /// `lead`, or nearer, the car on a lane that runs into car `i`'s which this one follows
    /// in (`follows_in`): it keeps behind it as if that one were in its own lane already.
    pub(in crate::ai_traffic) fn joining_lead(
        &self,
        i: usize,
        lead: LeadOf,
        by_lane: &ByLane,
    ) -> LeadOf {
        let st = &self.cars[i].state;
        if st.change.is_some() || self.cars[i].is_rail() {
            return lead;
        }
        let mut best = lead;
        let mut from = st.lane;
        let mut before = self.net.lanes[from].length() - st.s;
        for next in st.upcoming().take(2) {
            if before > LOOK_AHEAD {
                break;
            }
            let joints = self.net.crossings[from].iter().filter(|c| c.joins);
            for c in joints {
                for &(j, s, _, foreign) in by_lane.get(&c.other).into_iter().flatten() {
                    let o = &self.cars[j];
                    if j == i || foreign {
                        continue;
                    }
                    // (over the other pieces of its way in, if there are several)
                    let left = self.net.lanes[c.other].length() - s;
                    let mut theirs = left;
                    let comes = (o.state.upcoming().take(if c.merge { 1 } else { 4 })).any(|l| {
                        l == next || {
                            theirs += self.net.lanes[l].length();
                            false
                        }
                    });
                    if !comes {
                        continue;
                    }
                    let gap = before - theirs - o.tail - st.front;
                    if gap < 0.0 || best.is_some_and(|(l, _)| l.gap <= gap) {
                        continue;
                    }
                    // (each one's room up to where the two come together)
                    let len = |l: usize| self.net.lanes[l].length();
                    let a = len(from) - c.at + c.before;
                    let b = len(c.other) - c.other_at + c.other_before;
                    let mine = (i, from, before - st.front - a);
                    if o.reserved.contains(&c.other)
                        && self.follows_in(mine, (j, c.other, left - o.state.front - b))
                    {
                        let (speed, acc) = (o.state.speed, o.state.acc);
                        best = Some((Lead { gap, speed, acc }, Some(j)));
                    }
                }
            }
            before += self.net.lanes[next].length();
            from = next;
        }
        best
    }

    /// Car `i` goes into junction `jn`: where its way runs into one it gives way to, it
    /// pulls away briskly until it is some way down that road (`AiState::brisk_until`).
    pub(super) fn joins_briskly(&mut self, i: usize, jn: &Junction) {
        let joint = jn.lanes.iter().find(|&&(l, _)| {
            self.net.crossings[l]
                .iter()
                .any(|c| c.merge && self.joins(l, c.other) && self.net.must_yield(l, c.other))
        });
        if let Some(&(l, d)) = joint {
            let st = &mut self.cars[i].state;
            st.brisk_until = st.odometer + d + self.net.lanes[l].length() + JOIN_BRISK;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_traffic::scenario_tests::{Fixture, add_car, street, traffic};
    use crate::traffic::{LaneBuilder, LaneKey};

    /// A main road north (lanes 0, the junction's 1, 2) and a slip road beside it (3), which
    /// runs into it over 40 m (4), `[rule]` priorities as the stock maps set them.
    fn slip_road() -> Network {
        slip_road_beside(5.0, 170.0, 64.0)
    }

    /// The same with the slip road `x` m beside the main road, its last piece from `y` on
    /// with this priority (the main road's is 192).
    fn slip_road_beside(x: f64, y: f64, priority: f32) -> Network {
        let object = |mut lane: crate::traffic::Lane, path: u16, priority: f32| {
            lane.source = 2;
            lane.priority = priority;
            lane.key = Some(LaneKey {
                tile: (0, 0),
                id: 3,
                path,
            });
            lane
        };
        let slip = vec![DVec3::new(x, y, 0.0), DVec3::new(0.0, 210.0, 0.0)];
        let slip = LaneBuilder::polyline(slip, LaneKind::Street, 3.0);
        let mut net = Network {
            lanes: vec![
                street(DVec3::ZERO, 0.0, 170.0),
                object(street(DVec3::new(0.0, 170.0, 0.0), 0.0, 40.0), 0, 192.0),
                street(DVec3::new(0.0, 210.0, 0.0), 0.0, 300.0),
                street(DVec3::new(x, 70.0, 0.0), 0.0, y - 70.0),
                object(slip, 1, priority),
            ],
            ..Default::default()
        };
        net.link(1.5);
        net
    }

    /// A car on the slip road and one on the main road `behind` m behind it, both at the
    /// road's speed: (did the slip road's go in first, its slowest speed on the way, the
    /// main road's hardest braking).
    fn joining(behind: f32, priority: f32) -> (bool, f32, f32) {
        let f = Fixture::new();
        let mut t = traffic(&f, slip_road_beside(5.0, 170.0, priority));
        assert!(t.net.crossings[4].iter().any(|c| c.other == 1 && c.merge));
        let side = add_car(&mut t, &f, 3, 60.0, 0x61, Some(12.0));
        let main = add_car(&mut t, &f, 0, 130.0 - behind, 0x62, Some(12.0));
        let (mut first, mut slowest, mut hardest) = (None, f32::MAX, 0.0f32);
        for _ in 0..400 {
            t.tick(0.05, None);
            for c in &t.cars {
                if c.state.lane == 2 && first.is_none() {
                    first = Some(c.id);
                }
                if c.id == side && c.state.lane != 2 {
                    slowest = slowest.min(c.state.speed);
                } else if c.id == main {
                    hardest = hardest.min(c.state.acc);
                }
            }
        }
        (first == Some(side), slowest, hardest)
    }

    /// From a standstill it takes its time to get in: whoever comes at 90 km/h counts from
    /// further away than the 100 m all others look.
    #[test]
    fn a_car_standing_at_the_joint_waits_for_a_fast_one_far_off() {
        let f = Fixture::new();
        let mut net = slip_road();
        net.lanes[0] = street(DVec3::new(0.0, -100.0, 0.0), 0.0, 270.0);
        net.lanes.iter_mut().for_each(|l| l.next.clear());
        net.link(1.5);
        for lane in &mut net.lanes {
            lane.speed_limit_kmh = Some(100.0);
        }
        let mut t = traffic(&f, net);
        let side = add_car(&mut t, &f, 3, 96.0, 0x61, Some(0.0));
        let road = add_car(&mut t, &f, 0, 50.0, 0x62, None);
        t.cars[1].state.speed = 25.0;
        let (mut first, mut hardest) = (None, 0.0f32);
        for _ in 0..500 {
            t.tick(0.05, None);
            first = first.or(t.cars.iter().find(|c| c.state.lane == 2).map(|c| c.id));
            if let Some(c) = t.cars.iter().find(|c| c.id == road) {
                hardest = hardest.min(c.state.acc);
            }
        }
        assert_eq!(first, Some(road), "car {side} pulled out in front of it");
        assert!(hardest > -2.0, "it braked at {hardest:.1} m/s²");
    }

    #[test]
    fn a_car_at_speed_joins_ahead_of_one_with_room_behind_it() {
        // (the second: the map gives neither the right of way)
        for priority in [64.0, 192.0] {
            let (first, slowest, hardest) = joining(45.0, priority);
            assert!(first, "the slip road's car waited for one 45 m behind it");
            assert!(slowest > 7.0, "it slowed down to {slowest:.1} m/s");
            assert!(hardest > -2.5, "the road's car braked at {hardest:.1} m/s²");
        }
    }

    /// The A100's entries on X10 Berlin: the slip road's lane close beside the road's, and the
    /// map gives neither the right of way. A car joins about 30 m ahead of one at 58 km/h,
    /// both driven step by step: that one braked at 5 m/s² for the line of the joint.
    #[test]
    fn a_car_on_the_road_drives_on_behind_one_that_joins_without_a_right_of_way() {
        const ROAD: f32 = 16.0;
        let f = Fixture::new();
        for joins_at in [13.0, 16.0] {
            for behind in [30.0, 33.0] {
                let mut net = slip_road_beside(2.1, 174.0, 192.0);
                for lane in &mut net.lanes {
                    lane.speed_limit_kmh = Some(80.0);
                }
                let mut t = traffic(&f, net);
                let side = add_car(&mut t, &f, 3, 60.0, 0x61, Some(9.0));
                let main = add_car(&mut t, &f, 0, 130.0 - behind, 0x62, Some(9.0));
                for c in &mut t.cars {
                    let v = if c.id == side { joins_at } else { ROAD };
                    c.state.speed = v;
                    c.state.max_speed_kmh = v * 3.6;
                    c.state.desire = 1.0;
                }
                let (mut first, mut hardest) = (None, 0.0f32);
                for _ in 0..300 {
                    t.tick(0.05, None);
                    let on_road = t.cars.iter().find(|c| c.state.lane == 2);
                    first = first.or(on_road.map(|c| c.id));
                    if let Some(c) = t.cars.iter().find(|c| c.id == main) {
                        hardest = hardest.min(c.state.acc);
                    }
                }
                assert_eq!(first, Some(side), "{behind} m behind: who went first");
                assert!(
                    hardest > -3.0,
                    "{behind} m behind one at {joins_at} m/s: braked at {hardest:.1} m/s²"
                );
            }
        }
    }

    #[test]
    fn a_car_in_the_joint_already_is_followed_not_stopped_for() {
        let f = Fixture::new();
        for priority in [64.0, 192.0] {
            let mut t = traffic(&f, slip_road_beside(5.0, 170.0, priority));
            add_car(&mut t, &f, 4, 10.0, 0x61, Some(9.0));
            add_car(&mut t, &f, 1, 0.0, 0x62, Some(9.0));
            // the slip road's car at 49 km/h, its front `into` m in the joint; the road's at
            // `v` m/s, `room` m before it
            let mut follows = |into: f32, (room, v): (f32, f32)| {
                (t.cars[0].state.speed, t.cars[1].state.speed) = (13.5, v);
                t.follows_in((1, 1, room), (0, 4, -into))
            };
            // (seen at the A100 on X10 Berlin: both braked at 8 m/s²)
            assert!(follows(2.0, (12.5, 15.9)), "57 km/h, 10 m behind it");
            assert!(follows(2.0, (17.0, 19.3)), "69 km/h, 14 m behind it");
            // no room to come down to its speed, and side by side
            assert!(!follows(2.0, (8.0, 22.0)));
            assert!(!follows(2.0, (2.0, 13.5)));
        }
    }

    #[test]
    fn a_car_followed_in_already_is_not_stopped_for_a_metre_later() {
        let f = Fixture::new();
        let mut t = traffic(&f, slip_road());
        let first = add_car(&mut t, &f, 4, 10.0, 0x61, Some(9.0));
        add_car(&mut t, &f, 1, 0.0, 0x62, Some(9.0));
        (t.cars[0].state.speed, t.cars[1].state.speed) = (13.5, 15.9);
        let follows = |t: &TrafficSim, room: f32| t.follows_in((1, 1, room), (0, 4, -2.0));
        let edge = (0..200).map(|d| d as f32 * 0.1).find(|&r| follows(&t, r));
        let nearer = edge.expect("20 m are enough") - 1.0;
        assert!(!follows(&t, nearer));
        t.cars[1].lead_car = Some(first);
        assert!(!follows(&t, nearer), "ahead of it, but not followed in");
        t.cars[1].joined = Some(first);
        assert!(follows(&t, nearer), "it stopped for the car it followed");
        assert!(!follows(&t, 0.0), "side by side there is no room");
    }

    #[test]
    fn a_car_keeps_following_the_one_it_joined_behind_until_another_is_ahead() {
        let f = Fixture::new();
        let mut t = traffic(&f, slip_road());
        let first = add_car(&mut t, &f, 4, 10.0, 0x61, Some(9.0));
        add_car(&mut t, &f, 1, 0.0, 0x62, Some(9.0));
        let mut meets = t.net.crossings[1].iter();
        let c = meets.find(|c| c.other == 4 && c.merge).unwrap();
        let (meet, len) = (c.at - c.before, t.net.lanes[4].length());
        let st = &mut t.cars[0].state;
        (st.speed, st.s) = (13.5, len - 8.0 - st.front);
        let by_lane = ByLane::from([(4, vec![(0, st.s, 0.0, false)])]);
        t.cars[0].reserved = vec![4];
        // (`room` m before the two lanes come together)
        let follows = |t: &mut TrafficSim, room: f32| {
            let st = &mut t.cars[1].state;
            (st.speed, st.s) = (15.9, meet - room - st.front);
            t.courtesy_lead(1, None, &by_lane).is_some()
        };
        let rooms = (-80..80).map(|d| d as f32 * 0.1);
        let edge = rooms.into_iter().find(|&r| follows(&mut t, r));
        let edge = edge.expect("8 m are enough");
        assert!(edge < 3.0, "only with {edge:.1} m of room");
        assert!(
            follows(&mut t, edge - 1.0),
            "it let go of the one it followed"
        );
        assert_eq!(t.cars[1].joined, Some(first));
        let (gap, speed, acc) = (0.1, 9.0, 0.0);
        let mut joined_with = |lead: Option<usize>| {
            t.courtesy_lead(1, Some((Lead { gap, speed, acc }, lead)), &by_lane);
            t.cars[1].joined
        };
        assert_eq!(joined_with(Some(0)), Some(first), "in its own lane by now");
        assert_eq!(joined_with(None), None);
        assert_eq!(joined_with(Some(0)), None, "ahead, but not joined behind");
        assert!(!follows(&mut t, edge - 1.0));
    }

    // (one that just stands there: `a_car_slows_down_to_squeeze_past_what_stands_close_beside_it`)
    #[test]
    fn the_road_does_not_slow_down_for_a_car_that_waits_to_join() {
        let f = Fixture::new();
        for priority in [64.0, 192.0] {
            // (2.1 m from lane to lane: 0.3 m between the bodies)
            let mut t = traffic(&f, slip_road_beside(2.1, 174.0, priority));
            assert!(t.net.crossings[4].iter().any(|c| c.other == 1 && c.merge));
            let side = add_car(&mut t, &f, 3, 90.0, 0x61, Some(0.0));
            let main = add_car(&mut t, &f, 0, 20.0, 0x62, Some(13.0));
            let mut slowest = f32::MAX;
            for _ in 0..400 {
                let waits = t.cars.iter_mut().find(|c| c.id == side).unwrap();
                (waits.state.speed, waits.state.max_speed_kmh) = (0.0, 0.0);
                t.tick(0.05, None);
                let c = t.cars.iter().find(|c| c.id == main).unwrap();
                if c.state.lane == 0 && c.state.s > 140.0 {
                    slowest = slowest.min(c.state.speed);
                }
            }
            assert!(
                slowest > 10.0,
                "it slowed to {slowest:.1} m/s for one that waits ({priority})"
            );
        }
    }

    #[test]
    fn a_car_does_not_join_beside_one_on_the_road() {
        let (first, _, hardest) = joining(0.0, 64.0);
        assert!(!first, "the slip road's car went in beside the road's");
        assert!(hardest > -2.5, "the road's car braked at {hardest:.1} m/s²");
    }

    /// A bus at 80 km/h on the main road, `behind` m behind a car on the slip road and driven
    /// by the player or by another one: the room in front of the bus when the car comes into
    /// its lane, and how much faster the bus is then; None if the bus went first.
    fn ahead_of_a_bus(behind: f64, remote: bool) -> Option<(f32, f32)> {
        const BUS: f32 = 22.2;
        let f = Fixture::new();
        let mut t = traffic(&f, slip_road());
        let side = add_car(&mut t, &f, 3, 60.0, 0x61, Some(12.0));
        let mut y = 130.0 - behind;
        for _ in 0..600 {
            y += BUS as f64 * 0.05;
            let bus = (DVec3::new(0.0, y, 0.0), 0.0, 6.0, 1.25, BUS);
            if remote {
                t.others = vec![(7, bus)];
                t.tick(0.05, None);
            } else {
                t.tick(0.05, Some(bus));
            }
            let c = t.cars.iter().find(|c| c.id == side)?;
            if c.state.lane == 2 {
                let room = (c.vehicle.position.y - y) as f32 - 6.0;
                return (room > 0.0).then_some((room, BUS - c.state.speed));
            }
        }
        None
    }

    #[test]
    fn a_fast_bus_is_given_room_whoever_drives_it() {
        for remote in [false, true] {
            for behind in (0..=200).step_by(20) {
                if let Some((room, closing)) = ahead_of_a_bus(behind as f64, remote) {
                    let brake = closing.max(0.0).powi(2) / (2.0 * room);
                    assert!(
                        brake < 3.5,
                        "{behind} m behind (remote: {remote}): {room:.0} m left, {closing:.1} m/s faster"
                    );
                }
            }
            for behind in [200.0, 400.0] {
                assert!(
                    ahead_of_a_bus(behind, remote).is_some(),
                    "a bus {behind} m behind holds nobody up (remote: {remote})"
                );
            }
        }
    }

    #[test]
    fn a_car_that_starts_or_brakes_needs_more_room() {
        let f = Fixture::new();
        let mut t = traffic(&f, slip_road());
        add_car(&mut t, &f, 3, 60.0, 0x61, Some(12.0));
        let mut goes = |speed: f32, acc: f32, room: f32, bus: (f32, f32)| {
            let st = &mut t.cars[0].state;
            (st.speed, st.acc, st.accel, st.reaction) = (speed, acc, 1.5, 0.8);
            t.joins_ahead_of((0, 4, room), (1, bus.0, bus.1), JOINING)
        };
        // from a standstill in front of a bus at 80 km/h: three seconds are not enough
        assert!(!goes(0.0, 0.0, 3.0, (70.0, 22.2)));
        assert!(goes(0.0, 0.0, 3.0, (400.0, 22.2)));
        // rolling up to the joint, and the same while braking for it
        assert!(goes(5.0, 0.0, 10.0, (48.0, 12.0)));
        assert!(!goes(5.0, -2.0, 10.0, (48.0, 12.0)));
    }

    fn rolling(room: f32, speed: f32) -> First {
        First {
            room,
            speed,
            accel: 1.5,
            wait: if speed < 0.1 { 0.8 } else { 0.0 },
            len: 4.5,
        }
    }

    #[test]
    fn a_car_at_the_roads_speed_needs_little_room() {
        // 20 m before the joint at 45 km/h, the road's car 50 m before it at 50 km/h
        assert!(rolling(20.0, 12.5).leaves_room((50.0, 14.0), JOINING));
        // side by side there is none
        assert!(!rolling(20.0, 12.5).leaves_room((22.0, 14.0), JOINING));
    }

    #[test]
    fn a_car_from_a_standstill_waits_for_a_fast_one_but_not_for_one_far_off() {
        assert!(!rolling(3.0, 0.0).leaves_room((50.0, 14.0), JOINING));
        assert!(rolling(3.0, 0.0).leaves_room((130.0, 14.0), JOINING));
    }

    #[test]
    fn a_car_rolling_up_to_a_roundabout_takes_a_short_gap_and_no_shorter() {
        // 10 m before the ring at 18 km/h, the ring's car at 6 m/s
        assert!(rolling(10.0, 5.0).leaves_room((24.0, 6.0), JOINING));
        assert!(!rolling(10.0, 5.0).leaves_room((18.0, 6.0), JOINING));
        // (the next one of the queue, a car's length behind it, has none left)
        assert!(!rolling(16.5, 5.0).leaves_room((24.0, 6.0), JOINING));
    }

    #[test]
    fn whoever_let_one_in_goes_on_following_it() {
        // whatever room the joining driver takes is enough for the one behind
        for v in [0.0, 5.0, 12.0] {
            for theirs in 5..150 {
                let second = (theirs as f32, 13.0);
                let first = rolling(10.0, v);
                assert!(
                    !first.leaves_room(second, JOINING) || first.leaves_room(second, FOLLOWING)
                );
            }
        }
    }
}
