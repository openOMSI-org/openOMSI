//! Cars that stop in the road with their hazards on (#2372): a driver who pops into a shop
//! or drops somebody off stops in the kerb lane, where the player has to go round or wait.
//!
//! Now and then (`TrafficSim::double_parking`, the share the player sets) a car driving
//! along the kerb lane of a street picks a spot a braking distance ahead and stops there
//! with its hazards on. On a road with another lane its way it stands half a minute to two
//! minutes - the traffic goes round it in the other lane; on a single lane half a minute at
//! most. A honk from the player's bus behind it gets an answer three to ten seconds later:
//! the driver drives off, or moves up a few metres only and stops again, so that the player
//! may have to honk more than once.

use super::*;
use crate::horn_events::HornPress;

/// The chance per second of driving along the kerb lane that a car stops there, at
/// `double_parking` 100 %: at 100 % a car stops once in about ten minutes of driving.
const RATE_AT_FULL: f32 = 1.0 / 600.0;
/// How long a car stands where the road has another lane its way, and on a single lane (s).
const STAND_MULTI: (f32, f32) = (30.0, 120.0);
const STAND_SINGLE: (f32, f32) = (12.0, 30.0);
/// The honk's answer comes this long after it (s).
const REPLY: (f32, f32) = (3.0, 10.0);
/// The chance that the answer is moving up a little rather than driving off, and how far (m).
const CREEP_CHANCE: f32 = 0.4;
const CREEP: (f32, f32) = (4.0, 8.0);
/// A honk is for a double-parked car this far ahead of the player's bus at most (m).
const HONK_REACH: f64 = 40.0;
/// A car stops only on a lane at least this long, this far from either end (m), and only
/// driving at a speed between these (m/s).
const LANE_MIN: f32 = 60.0;
const END_ROOM: f32 = 20.0;
const SPEED: (f32, f32) = (3.0, 17.0);

/// A car stopped (or stopping) in the road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DoublePark {
    /// The lane and the place on it where the car's origin stops.
    pub lane: usize,
    pub at: f32,
    /// Seconds until it drives on, counted from when it chose to stop: held up short of the
    /// spot (a queue, a car pulling in) the time runs all the same, and it gives up.
    pub left: f32,
    /// The answer to a honk under way: seconds until it comes.
    pub reply: Option<f32>,
    /// A police car at an accident: it stays whoever honks.
    pub police: bool,
}

impl TrafficSim {
    /// Car `i`'s double parking for this tick: maybe start it, count it down, answer the
    /// player's honk; where the car stops, folded into `stop_at` and `why` as `stop_points`
    /// does.
    pub(super) fn double_park_stop(
        &mut self,
        i: usize,
        ts: &TickScene,
        (stop_at, why): (Option<f32>, (&'static str, f32)),
    ) -> (Option<f32>, (&'static str, f32)) {
        // (the option off, nothing for a car that is not double-parked: no roll either)
        if self.cars[i].double_park.is_none() {
            let rate = self.double_parking.clamp(0.0, 1.0) * RATE_AT_FULL;
            if rate > 0.0 && park_roll(self.cars[i].id, self.time) < rate * ts.dt {
                let (net, time) = (&self.net, self.time);
                let car = &mut self.cars[i];
                if may_stop(car, net) {
                    car.double_park = start(car, net, park_roll(car.id ^ 0x5EED, time));
                }
            }
            return (stop_at, why);
        }
        let honked = self.honks_now.iter().any(|p| self.honked_at(i, p));
        let net = &self.net;
        let car = &mut self.cars[i];
        let Some(mut dp) = car.double_park else {
            return (stop_at, why);
        };
        // (pushed off its lane - a lane change round something, the end of the lane - it
        // gives up and drives on)
        // (or called to an emergency: it drives on at once)
        if car.state.lane != dp.lane
            || car.state.s > dp.at + 1.0
            || (super::emergency::active(car) && !dp.police)
        {
            car.double_park = None;
            car.state.hazards = false;
            return (stop_at, why);
        }
        car.state.hazards = true;
        let there = dp.at - car.state.s < 1.5 && car.state.speed < 0.3;
        dp.left -= ts.dt;
        if honked && dp.reply.is_none() && !dp.police {
            let r = park_roll(car.id ^ 0x40C, self.time);
            dp.reply = Some(REPLY.0 + (REPLY.1 - REPLY.0) * r);
        }
        if let Some(r) = dp.reply.as_mut() {
            *r -= ts.dt;
            if *r <= 0.0 {
                dp.reply = None;
                let r = park_roll(car.id ^ 0xC2EE9, self.time);
                if r < CREEP_CHANCE && there {
                    let room = net.lanes[dp.lane].length() - END_ROOM;
                    let up = CREEP.0 + (CREEP.1 - CREEP.0) * (r / CREEP_CHANCE);
                    dp.at = (dp.at + up).min(room);
                    if dp.at <= car.state.s + 0.5 {
                        dp.left = 0.0;
                    }
                } else {
                    dp.left = 0.0;
                }
            }
        }
        if dp.left <= 0.0 {
            car.double_park = None;
            car.state.hazards = false;
            return (stop_at, why);
        }
        car.double_park = Some(dp);
        // (the origin halts at the spot: a stop line is kept `STOP_LINE_GAP` short of)
        let at = (dp.at - car.state.s).max(0.0) + car.state.front + crate::traffic::STOP_LINE_GAP;
        let stop_at = Some(stop_at.map_or(at, |x| x.min(at)));
        let why = if at < why.1 {
            ("double parked", at)
        } else {
            why
        };
        (stop_at, why)
    }

    /// The horns pressed since the last traffic step, for the cars of the next one to hear
    /// (`honks_now`). The traffic steps at 50 Hz and the game at 60: a press in a frame
    /// with no step waits for the next.
    pub(super) fn hear_horns(&mut self) {
        self.honks_now = self.horns.since(self.horn_heard).map(|(_, p)| *p).collect();
        self.horn_heard = self.horns.last();
    }

    /// Whether a honk (the player's or a LAN player's) is for car `i`: double-parked ahead of
    /// the bus, on its way and facing its way, within `HONK_REACH`.
    fn honked_at(&self, i: usize, press: &HornPress) -> bool {
        let car = &self.cars[i];
        let h = press.heading.to_radians();
        let fwd = DVec2::new(h.sin(), h.cos());
        let rel = (car.vehicle.position - press.centre()).truncate();
        let along = rel.dot(fwd);
        let half_len = press.half().0;
        let dir = (car.state.way_point(&self.net, 3.0) - car.state.way_point(&self.net, 0.0))
            .truncate()
            .normalize_or_zero();
        along > half_len as f64
            && along < half_len as f64 + HONK_REACH
            && rel.perp_dot(fwd).abs() < 4.0
            && dir.dot(fwd) > 0.7
    }
}

/// Whether `car` may stop in the road now: an ordinary car, taxi or lorry (no bus, no
/// rail vehicle, none on an emergency or parking or changing lane), at an easy speed on the
/// kerb lane of a street long enough for it to stand away from the junctions.
fn may_stop(car: &AiCar, net: &Network) -> bool {
    let st = &car.state;
    let lane = &net.lanes[st.lane];
    let kerb = if net.left_hand {
        lane.left.is_none()
    } else {
        lane.right.is_none()
    };
    !car.is_bus()
        && !car.is_rail()
        && car.bus.is_none()
        && car.park.is_none()
        && car.make_way.is_none()
        && !super::emergency::active(car)
        && st.change.is_none()
        && matches!(st.veh_type, 0 | 1 | 3)
        && (SPEED.0..SPEED.1).contains(&st.speed)
        && lane.kind == LaneKind::Street
        && !lane.invisible
        && !lane.ring
        && kerb
        && lane.length() >= LANE_MIN
}

/// Where and for how long `car` stops: a comfortable braking distance ahead (and some),
/// standing longer where the road has another lane its way. None if the spot would be too
/// near the lane's end.
fn start(car: &AiCar, net: &Network, roll: f32) -> Option<DoublePark> {
    let st = &car.state;
    let lane = &net.lanes[st.lane];
    let brake = st.speed * st.speed / (2.0 * st.decel.max(1.0));
    let at = st.s + brake + 5.0;
    if at > lane.length() - END_ROOM || at < END_ROOM {
        return None;
    }
    let beside = if net.left_hand { lane.right } else { lane.left };
    let (lo, hi) = if beside.is_some() {
        STAND_MULTI
    } else {
        STAND_SINGLE
    };
    Some(DoublePark {
        lane: st.lane,
        at,
        left: lo + (hi - lo) * roll,
        reply: None,
        police: false,
    })
}

/// A number in [0, 1) from the car and the time, the same for the same car at the same time.
fn park_roll(id: u64, time: f32) -> f32 {
    let mut h = (id.rotate_left(17) ^ time.to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::super::scenario_tests::{Fixture, add_car, street, traffic};
    use super::*;
    use crate::horn_events::HornEvents;

    const DT: f32 = 0.05;

    /// A press of the horn of a bus standing at `y` facing north: the player's (its `n`-th),
    /// or with `n` None a LAN player's horn starting.
    fn honk(t: &mut TrafficSim, y: f64, n: Option<u32>) {
        let press = |key| HornPress {
            key,
            position: DVec3::new(0.0, y, 0.0),
            heading: 0.0,
            bounding_box: HornPress::outline(None),
        };
        match n {
            Some(n) => {
                t.horns.note_count(n - 1, press(1));
                t.horns.note_count(n, press(1));
            }
            None => {
                let key = HornEvents::remote_key(3);
                t.horns.note_sounding(false, press(key));
                t.horns.note_sounding(true, press(key));
            }
        }
    }

    /// One long street north, a car driving along it at 10 m/s, told to stop at 150 m.
    fn stopping(stand: f32) -> (Fixture, TrafficSim, u64) {
        let f = Fixture::new();
        let mut net = Network {
            lanes: vec![street(DVec3::ZERO, 0.0, 800.0)],
            ..Default::default()
        };
        net.link(1.5);
        let mut t = traffic(&f, net);
        let id = add_car(&mut t, &f, 0, 60.0, 0x2372, Some(10.0));
        let car = t.cars.iter_mut().find(|c| c.id == id).unwrap();
        car.double_park = Some(DoublePark {
            lane: 0,
            at: 150.0,
            left: stand,
            reply: None,
            police: false,
        });
        (f, t, id)
    }

    fn car(t: &TrafficSim, id: u64) -> &AiCar {
        t.cars.iter().find(|c| c.id == id).unwrap()
    }

    fn run(t: &mut TrafficSim, secs: f32, player: Option<PlayerBox>) {
        for _ in 0..(secs / DT).round() as usize {
            t.hear_horns();
            t.tick(DT, player);
        }
    }

    #[test]
    fn a_double_parked_car_stops_with_its_hazards_on_and_drives_on_after() {
        let (_f, mut t, id) = stopping(20.0);
        run(&mut t, 18.0, None);
        let c = car(&t, id);
        assert!(
            c.state.speed < 0.1,
            "it stands: {} at {}",
            c.state.speed,
            c.state.s
        );
        assert!(
            (c.state.s - 150.0).abs() < 3.0,
            "at its spot: {}",
            c.state.s
        );
        assert_eq!(c.state.blinker, 3, "with its hazards on");
        run(&mut t, 30.0, None);
        let c = car(&t, id);
        assert!(
            c.double_park.is_none() && c.state.s > 160.0,
            "gone on: {}",
            c.state.s
        );
        assert_ne!(c.state.blinker, 3, "the hazards off");
    }

    #[test]
    fn a_honk_from_the_bus_behind_moves_it_on_within_ten_seconds() {
        let (_f, mut t, id) = stopping(1000.0);
        run(&mut t, 18.0, None);
        assert!(car(&t, id).state.speed < 0.1);
        // (the cars behind see it as standing for long, and go round it as round a bus)
        assert!(car(&t, id).standing_for(t.day_time) > 100.0);
        let s0 = car(&t, id).state.s;
        // the bus stands 20 m behind it, facing the same way
        let bus: PlayerBox = (DVec3::new(0.0, s0 as f64 - 20.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        run(&mut t, 2.0, Some(bus));
        honk(&mut t, s0 as f64 - 20.0, Some(1));
        run(&mut t, REPLY.1 + 4.0, Some(bus));
        let c = car(&t, id);
        assert!(c.state.s > s0 + 2.0, "it moved: {} from {s0}", c.state.s);
    }

    /// A LAN player's bus behind it honks: it moves on as for the player's.
    #[test]
    fn a_lan_players_honk_moves_it_on_too() {
        let (_f, mut t, id) = stopping(1000.0);
        run(&mut t, 20.0, None);
        let s0 = car(&t, id).state.s;
        honk(&mut t, s0 as f64 - 20.0, None);
        run(&mut t, REPLY.1 + 4.0, None);
        let c = car(&t, id);
        assert!(c.state.s > s0 + 2.0, "it moved: {} from {s0}", c.state.s);
    }

    /// The traffic steps at 50 Hz and the game at 60: a honk noted on a game step with no
    /// traffic step waits for the next one instead of being lost.
    #[test]
    fn a_honk_waits_for_the_next_traffic_step() {
        let (_f, mut t, _) = stopping(1000.0);
        honk(&mut t, 0.0, Some(1));
        assert_eq!(t.advance(0.001, None), 0);
        assert_eq!(t.horn_heard, 0, "kept with no step");
        assert!(t.advance(0.1, None) > 0);
        assert_eq!(t.horn_heard, 1, "heard by the step");
    }

    /// Held up in a queue short of its spot, it gives up when its time is out instead of
    /// keeping its hazards on behind the queue for good.
    #[test]
    fn held_up_short_of_its_spot_it_gives_up() {
        let (f, mut t, id) = stopping(20.0);
        // a car ahead stands at 100 m for good, short of this one's spot at 150 m
        let ahead = add_car(&mut t, &f, 0, 90.0, 0x2373, Some(10.0));
        let a = t.cars.iter_mut().find(|c| c.id == ahead).unwrap();
        a.double_park = Some(DoublePark {
            lane: 0,
            at: 100.0,
            left: 1.0e6,
            reply: None,
            police: false,
        });
        run(&mut t, 15.0, None);
        let c = car(&t, id);
        assert!(
            c.double_park.is_some() && c.state.s < 100.0,
            "queued: {}",
            c.state.s
        );
        run(&mut t, 10.0, None);
        let c = car(&t, id);
        assert!(c.double_park.is_none(), "gave up");
        assert_ne!(c.state.blinker, 3, "the hazards off");
    }

    #[test]
    fn a_honk_from_ahead_of_it_is_not_for_it() {
        let (_f, mut t, id) = stopping(1000.0);
        run(&mut t, 15.0, None);
        let s0 = car(&t, id).state.s;
        let bus: PlayerBox = (DVec3::new(0.0, s0 as f64 + 30.0, 0.0), 0.0, 6.0, 1.25, 0.0);
        honk(&mut t, s0 as f64 + 30.0, Some(1));
        run(&mut t, REPLY.1 + 4.0, Some(bus));
        assert!((car(&t, id).state.s - s0).abs() < 0.5);
    }

    #[test]
    fn with_the_option_off_nobody_stops() {
        let f = Fixture::new();
        let mut net = Network {
            lanes: vec![street(DVec3::ZERO, 0.0, 800.0)],
            ..Default::default()
        };
        net.link(1.5);
        let mut t = traffic(&f, net);
        let id = add_car(&mut t, &f, 0, 60.0, 0x2372, Some(10.0));
        run(&mut t, 20.0, None);
        assert!(car(&t, id).double_park.is_none() && car(&t, id).state.speed > 5.0);
        // and at the most, cars on this lane do stop now and then
        t.double_parking = 1.0;
        let c = t.cars.iter().find(|c| c.id == id).unwrap();
        assert!(may_stop(c, &t.net));
    }
}
