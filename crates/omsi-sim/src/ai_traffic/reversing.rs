//! A short reverse maneuver for a road vehicle that cannot move past a stationary lead.

use super::*;

pub const STUCK_WAIT: f32 = 8.0;
pub const REVERSE_DISTANCE: f32 = 4.0;
pub const REVERSE_SPEED: f32 = 1.2;
const REVERSE_STOPPING_ROOM: f32 = 1.5;
const MAX_ATTEMPTS: u8 = 2;
/// Seconds after its stop in which the player's bus is still taken to be about to pull out: the
/// doors are shut, the driver waits for a gap.
const PULLS_OUT_WITHIN: f32 = 20.0;
const RESET_PROGRESS: f32 = 8.0;
/// How many vehicles of a queue are looked at for its head (`in_a_queue`).
const QUEUE_LOOK: usize = 32;

#[derive(Debug, Default)]
pub struct Recovery {
    pub active: bool,
    /// Just released from an AI crash, until the car makes forward progress.
    pub leaving_crash: bool,
    pub attempts: u8,
    pub origin_odometer: f32,
}

impl Recovery {
    pub fn begin(&mut self, odometer: f32) {
        self.active = true;
        self.attempts = self.attempts.saturating_add(1);
        self.origin_odometer = odometer;
    }
}

/// The reversing target speed and the distance it may still cover this tick: no
/// faster than the verified clearance lets the car brake to a stop within, and no
/// further than that clearance (the smaller of what is left of the maneuver and
/// what is clear behind). No clearance at all, as when something enters the space
/// the maneuver freed mid-way, is a stop on the spot, not a braking roll into it.
fn reverse_speed_for(remaining: f32, clear: f32, brake: f32) -> (f32, f32) {
    let usable = clear.min(remaining).max(0.0);
    if remaining <= 0.0 {
        return (0.0, usable);
    }
    (REVERSE_SPEED.min((2.0 * brake * usable).sqrt()), usable)
}

pub(super) fn maybe_begin_reverse(car: &mut AiCar, start_reverse: bool) {
    if start_reverse && (car.why.0 == "lead" || car.why.0 == "player") {
        car.recovery.begin(car.state.odometer);
        car.state.reverse_target = Some(REVERSE_SPEED);
    }
}

pub(super) fn ease_fresh_car(
    net: &Network,
    car: &mut AiCar,
    dt: f32,
    lead_now: Option<Lead>,
    stop_at: Option<f32>,
) {
    if car.fresh <= 0.0 {
        return;
    }
    car.fresh -= dt;
    // placed moving before a queue or a red light: arrive slower rather than
    // start with an emergency stop
    for _ in 0..16 {
        if car.state.speed < 0.5
            || car.state.desired_accel(net, lead_now, stop_at) >= -car.state.decel
        {
            break;
        }
        car.state.speed *= 0.8;
    }
    if car.state.speed < 0.5 {
        car.state.speed = 0.0;
    }
}

impl TrafficSim {
    pub(super) fn may_start_reverse(
        &mut self,
        i: usize,
        ts: &TickScene,
        lead: LeadOf,
        stop_at: Option<f32>,
        why: (&'static str, f32),
    ) -> bool {
        let progress = {
            let car = &self.cars[i];
            !car.recovery.active
                && car.recovery.origin_odometer + RESET_PROGRESS <= car.state.odometer
        };
        if progress {
            // A successful forward drive earns another recovery attempt.
            let odometer = self.cars[i].state.odometer;
            let recovery = &mut self.cars[i].recovery;
            recovery.attempts = 0;
            recovery.leaving_crash = false;
            recovery.origin_odometer = odometer;
        }
        let car = &self.cars[i];
        let state = &car.state;
        if car.recovery.active || car.recovery.attempts >= MAX_ATTEMPTS {
            return false;
        }
        let blocked_by_stopped_lead =
            lead.is_some_and(|(lead, _)| lead.speed < 0.1 && lead.gap <= 12.0);
        // Two drivers sent on after a crash may still face each other's bumpers.
        // Only one backs out. The other must still wait for the way to clear.
        let parting = car.recovery.leaving_crash
            && lead.and_then(|l| l.1).is_some_and(|j| {
                let Some(other) = self.cars.get(j) else {
                    return false;
                };
                other.recovery.leaving_crash
                    && car.id < other.id
                    && car.geo_block == Some(other.id)
                    && self.geo_prev.get(j).copied().flatten() == Some(car.id)
            });
        let can_try = state.reverse_target.is_none()
            && state.speed < 0.05
            && (parting || (!car.gone && car.stopped + ts.dt >= STUCK_WAIT))
            && blocked_by_stopped_lead
            && (stop_at.is_none() || why.0 == "keep_back")
            && (why.0.is_empty() || why.0 == "keep_back")
            && !car.light_hold
            && !car.yielding
            && car.reserved.is_empty()
            && car.wait_at.is_none()
            && car.sign_halted.is_none()
            && car.passing.is_none()
            && car.park.is_none()
            && car.double_park.is_none()
            && !car.at_stop()
            && !car.is_rail()
            // (a coupled part - an articulated bus's rear, a trailer - is pulled, never pushed:
            // backing up, the train would fold)
            && car.vehicle.trailers.is_empty()
            && !state.priority_drive
            && state.change.is_none()
            && state.lateral.abs() < 0.3
            && state.lateral_target.abs() < 0.3
            && car.guard.recover <= 0.0
            && !car.guard.rejected
            && self
                .net
                .lanes
                .get(state.lane)
                .is_some_and(|l| l.kind == LaneKind::Street);
        can_try
            && !self.behind_player_at_stop(car)
            && (parting || !self.in_a_queue(lead))
            && self.reverse_clear(i, ts, REVERSE_DISTANCE + REVERSE_STOPPING_ROOM)
    }

    /// Whether the vehicle ahead stands in a queue that goes on by itself: the one at its
    /// head moves off, or waits for a light or a gap in the traffic. (At every light that
    /// turned green the last car of the queue backed up, #4075.)
    fn in_a_queue(&self, lead: LeadOf) -> bool {
        let mut ahead = lead.and_then(|l| l.1).and_then(|j| self.cars.get(j));
        for _ in 0..QUEUE_LOOK {
            let Some(c) = ahead else {
                return false;
            };
            let st = &c.state;
            let sets_off = !st.held || st.start_timer < st.reaction;
            // (`why` is the last step's: the light that has just let it go)
            // (nor has it moved since it stood at red behind the player's bus)
            let at_light = c.light_hold || c.since_player_at_light < c.stopped;
            if sets_off
                || at_light
                || c.why.0 == "light"
                || c.yielding
                || self.behind_player_at_stop(c)
            {
                return true;
            }
            ahead = c.lead_car.and_then(|id| self.car_by_id(id));
        }
        false
    }

    /// Whether `car` stands behind the player's bus while that serves a stop: the bus goes on
    /// by itself too. (A car that had come close up to it rolled back four metres after eight
    /// seconds, at every stop - or, in free drive, as soon as the doors were shut.)
    fn behind_player_at_stop(&self, car: &AiCar) -> bool {
        self.since_player_at_stop < PULLS_OUT_WITHIN
            && car.horn.behind_player
            && car.lead_car.is_none()
    }

    /// How far behind car `i` is verified clear, up to `distance` m: the scan stops
    /// at the first blocked step, so what comes back is clear to drive over, never
    /// a guess past an obstacle that has just appeared there.
    fn reverse_clearance(&self, i: usize, ts: &TickScene, distance: f32) -> f32 {
        let car = &self.cars[i];
        let state = &car.state;
        let rear = car.tail.max(state.rear);
        let distance = distance.min((state.s - rear - 0.5).max(0.0));
        if distance <= 0.0 {
            return 0.0;
        }
        // Use the same fallback as the collision check for an unsized car
        // leaving a crash. A bus-sized box can cover the entire crossing.
        let fallback = if car.recovery.leaving_crash {
            super::control::CAR_BOX
        } else {
            DEFAULT_BOX
        };
        let def = car.vehicle.ty.def.bounding_box.unwrap_or(fallback);
        let box_def = [
            (2.0 * car.half_width).max(def[0]),
            (state.front + rear).max(def[1]),
            def[2],
            def[3],
            (state.front - rear) * 0.5,
            def[5],
        ];
        let others = self.reverse_obstacles(i, ts, distance + state.length + 5.0);
        let steps = (distance / 0.5).ceil() as usize;
        let mut clear = 0.0;
        for step in 1..=steps {
            let d = (step as f32 * 0.5).min(distance);
            let at = state.way_point(&self.net, -d);
            let tangent = (state.way_point(&self.net, -d + 0.25)
                - state.way_point(&self.net, -d - 0.25))
            .truncate()
            .normalize_or_zero();
            if tangent.length_squared() < 0.5 {
                return clear;
            }
            let heading = tangent.x.atan2(tangent.y).to_degrees();
            // (vehicles and people are checked over the car's full height, down to its
            // wheels, so one lower on a slope behind it still counts)
            let vehicle = Obb::from_box(box_def, at, heading);
            // (scenery from just above the road up, as `Shape::main_box` stands for the
            // forward scenery checks: a deck or road surface at the wheels' own height is
            // what the car stands on, not something behind it)
            let mut candidate = vehicle;
            candidate.z0 = candidate.z0.max(at.z + super::scenery::ROAD_CLEAR);
            let footprint = Footprint::from_obb(i, &vehicle, 0.0);
            let z0 = vehicle.z0 - 0.5;
            let z1 = candidate.z1 + 0.5;
            for other in ts.feet.near(at.truncate(), state.length as f64 + 2.0) {
                if other.car != i
                    // A footprint stores the vehicle origin, not its roof. Use
                    // the same road-level check as the forward sweep.
                    && (other.z - at.z).abs() <= BODY_LEVEL
                    && footprint.overlaps(other, 0.2)
                {
                    return clear;
                }
            }
            if car.guard.near.iter().any(|o| {
                candidate.z0 <= o.z1 && o.z0 <= candidate.z1 && candidate.separation(o) < 0.2
            }) || others
                .iter()
                .any(|o| vehicle.z0 <= o.z1 && o.z0 <= vehicle.z1 && vehicle.separation(o) < 0.3)
                || self.occluders.as_ref().is_some_and(|world| {
                    let mut chunk = candidate;
                    chunk.z0 = z0;
                    chunk.z1 = z1;
                    world.obstacles_near(&chunk).iter().any(|o| {
                        candidate.z0 <= o.z1
                            && o.z0 <= candidate.z1
                            && candidate.separation(o) < 0.2
                    })
                })
            {
                return clear;
            }
            clear = d;
        }
        clear
    }

    fn reverse_clear(&self, i: usize, ts: &TickScene, distance: f32) -> bool {
        self.reverse_clearance(i, ts, distance) >= distance - 1e-4
    }

    /// What else may stand behind car `i` within `radius` m: the player's vehicle, the other
    /// players' vehicles, parked cars and pedestrians (`ts.feet` and the scenery cache hold
    /// only AI vehicles and the scenery). Each keeps its height (`z0`..`z1`), so one on a
    /// bridge above or a road below is no obstacle.
    fn reverse_obstacles(&self, i: usize, ts: &TickScene, radius: f32) -> Vec<Obb> {
        let at = self.cars[i].vehicle.position.truncate();
        let near = |p: DVec2| p.distance(at) <= radius as f64;
        let mut out = Vec::new();
        // (standing on the ground at `z`, up to `height` m tall)
        let level = |mut o: Obb, z: f64, height: f64| {
            o.z0 = z - 0.5;
            o.z1 = z + height;
            o
        };
        for &(c, h, half_len, half_w, _) in ts.player.iter().chain(ts.others.iter().map(|o| &o.1)) {
            if near(c.truncate()) {
                let (l, w) = (half_len as f64, half_w as f64);
                out.push(level(Obb::vehicle(c.truncate(), h, l, l, w), c.z, 4.5));
            }
        }
        // (only the lanes passing near: the network's grid holds every cell a lane crosses,
        // so the parked spaces and walkers of the rest of the map are not looked at; a
        // parked car stands a few metres off its lane, hence the margin)
        let lanes: hashbrown::HashSet<usize> =
            crate::traffic::way::lanes_near(&self.net, at, radius as f64 + 10.0)
                .into_iter()
                .collect();
        for &l in &lanes {
            let (Some(lane), Some(spots)) = (self.net.lanes.get(l), self.parked.get(&l)) else {
                continue;
            };
            for &(s, lat) in spots {
                let (q, h) = lane.at(s);
                let hr = (h as f64).to_radians();
                let centre = q.truncate() + DVec2::new(hr.cos(), -hr.sin()) * lat as f64;
                if near(centre) {
                    out.push(level(
                        Obb::vehicle(centre, h as f64, 2.3, 2.3, 0.9),
                        q.z,
                        2.0,
                    ));
                }
            }
        }
        for &(l, s) in self.walkers.iter().filter(|w| lanes.contains(&w.0)) {
            if let Some(lane) = self.net.lanes.get(l) {
                let q = lane.at(s).0;
                if near(q.truncate()) {
                    out.push(level(
                        Obb::vehicle(q.truncate(), 0.0, 0.4, 0.4, 0.4),
                        q.z,
                        2.0,
                    ));
                }
            }
        }
        out
    }

    pub(super) fn reverse_car(&mut self, i: usize, ts: &TickScene) -> Option<AiFrame> {
        let (remaining, clear) = {
            let car = &self.cars[i];
            let moved = (car.recovery.origin_odometer - car.state.odometer).max(0.0);
            let remaining = (REVERSE_DISTANCE - moved).max(0.0);
            // (the clearance is measured, not asked again as a yes: what is clear
            // behind now caps both the speed and the ground this tick may cover)
            let clear = if car.guard.rejected {
                0.0
            } else {
                self.reverse_clearance(i, ts, remaining + REVERSE_STOPPING_ROOM)
            };
            (remaining, clear)
        };
        // slow down in time to stop within the clear space: no faster than it lets
        // the car brake (`drive_reverse` brakes at `decel.max(1.0)`)
        let brake = self.cars[i].state.decel.max(1.0);
        let (target, usable) = reverse_speed_for(remaining, clear, brake);
        let (day_time, night) = (self.day_time, self.night);
        let kept = self.kept(i);
        let car = &mut self.cars[i];
        car.state.reverse_target = Some(target);
        car.state.reverse_limit = usable;
        if !car.state.drive(&self.net, ts.dt, None, None) && !kept {
            return None;
        }
        car.stopped = 0.0;
        car.progress = (car.state.odometer, 0.0);
        car.why = ("reverse", 0.0);
        if target == 0.0 && car.state.speed < 0.05 {
            car.recovery.active = false;
            car.state.reverse_target = None;
        }
        car.vehicle.set_controls(crate::Controls {
            throttle: (car.state.cmd / car.state.accel.max(0.1)).clamp(0.0, 1.0),
            brake: (-car.state.cmd / car.state.decel.max(0.5)).clamp(0.0, 1.0),
            ..Default::default()
        });
        Some(AiFrame {
            speed: car.state.signed_speed(),
            odometer: car.state.odometer,
            steer_deg: 0.0,
            blinker: car.state.blinker,
            brake: car.state.braking,
            lights: night,
            high_beam: false,
            at_station: 0,
            at_station_side: 0.0,
            priority_warning: false,
            engine_off: car
                .bus
                .as_ref()
                .is_some_and(|b| !b.engine_running(day_time)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ai_traffic::laws::TrafficLaws, traffic::LaneBuilder};

    const LAWS: TrafficLaws = TrafficLaws {
        let_bus_out: false,
        turn_on_red: false,
        all_way_stop: false,
        default_speed_limit_kmh: 50.0,
        speeding_tolerance_kmh: 0.0,
        speeding_tolerance_percentage: 0.0,
        uncapped: true,
    };

    #[test]
    fn reverse_drive_moves_back_slowly_and_brakes_to_a_stop() {
        let mut net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        net.link(1.5);
        let mut state = AiState::new(0, 100.0, 1, &LAWS);
        state.reverse_target = Some(REVERSE_SPEED);
        for _ in 0..20 {
            assert!(state.drive(&net, 0.1, None, None));
        }
        assert!(state.s < 100.0);
        assert!(state.odometer < 0.0);
        assert_eq!(state.lane, 0);
        assert!(state.signed_speed() < 0.0);
        assert!(state.speed <= REVERSE_SPEED);
        state.reverse_target = Some(0.0);
        for _ in 0..20 {
            state.drive(&net, 0.1, None, None);
        }
        assert!(state.speed < 0.05);
    }

    /// Something entering the freed space mid-maneuver stops the car: the target
    /// speed follows the verified clearance, and with none left the drive covers
    /// no ground at all, from whatever speed it was doing.
    #[test]
    fn losing_the_clearance_stops_the_reverse_at_once() {
        assert_eq!(reverse_speed_for(3.0, 0.0, 2.0), (0.0, 0.0));
        assert_eq!(reverse_speed_for(3.0, 1.0, 2.0), (REVERSE_SPEED, 1.0));
        let (target, usable) = reverse_speed_for(3.0, 0.25, 1.0);
        assert!((target - 0.5f32.sqrt()).abs() < 1e-6, "{target}");
        assert_eq!(usable, 0.25);
        assert_eq!(reverse_speed_for(3.0, 99.0, 2.0), (REVERSE_SPEED, 3.0));
        assert_eq!(reverse_speed_for(0.0, 99.0, 2.0), (0.0, 0.0));

        let mut net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        net.link(1.5);
        let mut state = AiState::new(0, 100.0, 1, &LAWS);
        state.speed = REVERSE_SPEED;
        state.reverse_target = Some(0.0);
        state.reverse_limit = 0.0;
        assert!(state.drive(&net, 0.1, None, None));
        assert_eq!(state.s, 100.0, "it rolled into the obstacle");
        assert_eq!(state.speed, 0.0);

        let mut state = AiState::new(0, 100.0, 1, &LAWS);
        state.speed = REVERSE_SPEED;
        state.reverse_target = Some(0.0);
        state.reverse_limit = 0.05;
        assert!(state.drive(&net, 0.1, None, None));
        assert!(100.0 - state.s <= 0.05 + 1e-4, "moved {}", 100.0 - state.s);
        assert_eq!(state.speed, 0.0);
    }

    #[test]
    fn body_moves_backwards_without_turning_around() {
        let way = |d: f32| DVec3::new(0.0, d as f64, 0.0);
        let mut body = AiBody::new(&omsi_vehicle::Vehicle::default(), MotionKind::Road);
        body.place(&way, None, None, 0.0);
        body.step(1.0, -1.0, &way, None, None);
        assert!(body.position.y < -0.5);
        assert!(crate::traffic::wrap_deg(body.heading as f32).abs() < 1.0);
    }

    /// An obstacle placed into the real reverse path during an active maneuver makes
    /// `reverse_clearance` report zero, so the car stops instead of backing into it.
    #[test]
    fn obstacle_in_reverse_path_blocks_clearance() {
        use super::super::body_tests::{Fixture, add_car, traffic};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let car_id = add_car(&mut sim, &f, 0, 100.0, 42, Some(0.0));
        let car_index = sim
            .cars
            .iter()
            .position(|c| c.id == car_id)
            .expect("car placed");

        let ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };

        // No obstacle behind: clearance should be positive
        let clear = sim.reverse_clearance(car_index, &ts, 10.0);
        assert!(
            clear > 0.0,
            "clear should be positive with no obstacles, got {clear}"
        );

        // Parked car directly behind on the same lane blocks the reverse path
        sim.parked.insert(0, vec![(99.0, 0.0)]);

        let clear_blocked = sim.reverse_clearance(car_index, &ts, 10.0);
        assert_eq!(
            clear_blocked, 0.0,
            "clearance should be 0 with obstacle in reverse path"
        );
    }

    /// The same case end to end: a car backing up through `reverse_car` has a parked car
    /// put into its path mid-maneuver. It covers no more ground than was clear when the
    /// obstacle appeared, comes to a stop and never reaches the obstacle.
    #[test]
    fn an_obstacle_appearing_mid_reverse_stops_the_car_short_of_it() {
        use super::super::body_tests::{Fixture, add_car, traffic};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let id = add_car(&mut sim, &f, 0, 100.0, 42, Some(0.0));
        let i = sim
            .cars
            .iter()
            .position(|c| c.id == id)
            .expect("car placed");
        let ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };
        let odometer = sim.cars[i].state.odometer;
        sim.cars[i].recovery.begin(odometer);
        sim.cars[i].state.reverse_target = Some(REVERSE_SPEED);
        for _ in 0..30 {
            assert!(sim.reverse_car(i, &ts).is_some());
        }
        let start = sim.cars[i].state.s;
        assert!(start < 100.0, "the clear reverse did not move: {start}");
        assert!(sim.cars[i].recovery.active, "the reverse ended early");
        assert!(sim.cars[i].state.speed > 0.1, "it is not backing up");

        // a parked car (2.3 m half length) appears 0.6 m behind the moving car's tail
        let rear = sim.cars[i].tail.max(sim.cars[i].state.rear);
        let parked_front = start - rear - 0.6;
        sim.parked.insert(0, vec![(parked_front - 2.3, 0.0)]);
        let clear = sim.reverse_clearance(i, &ts, 10.0);
        assert!(clear < 0.6, "the obstacle was not seen: {clear} m clear");

        for _ in 0..200 {
            assert!(sim.reverse_car(i, &ts).is_some());
            let c = &sim.cars[i];
            assert!(
                start - c.state.s <= clear + 1e-3,
                "it backed {} m with {clear} m clear",
                start - c.state.s
            );
            assert!(
                c.state.s - rear > parked_front,
                "its tail reached the parked car: {} m",
                c.state.s - rear
            );
        }
        let c = &sim.cars[i];
        assert!(
            c.state.speed < 0.05,
            "it did not stop: {} m/s",
            c.state.speed
        );
        assert!(!c.recovery.active, "the reverse is still on");
    }

    /// A road deck at the wheels' own height (a bridge the car stands on) is not an
    /// obstacle behind it: only scenery from just above the road up counts.
    #[test]
    fn the_road_surface_under_the_car_does_not_block_the_reverse() {
        use super::super::body_tests::{Fixture, add_car, traffic, with_scenery};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let id = add_car(&mut sim, &f, 0, 100.0, 42, Some(0.0));
        let i = sim
            .cars
            .iter()
            .position(|c| c.id == id)
            .expect("car placed");
        let ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };
        let deck = |z1: f64| Obb {
            center: DVec2::new(0.0, 90.0),
            half: DVec2::new(6.0, 30.0),
            heading: 0.0,
            z0: z1 - 0.5,
            z1,
            ..Obb::point(DVec3::ZERO, 0.0)
        };
        with_scenery(&mut sim, &[deck(0.0)]);
        let clear = sim.reverse_clearance(i, &ts, 6.0);
        assert!(
            clear >= 6.0 - 1e-4,
            "the deck it stands on blocked it: {clear}"
        );
        // (a box standing up from the road behind still does)
        with_scenery(&mut sim, &[deck(1.0)]);
        assert_eq!(sim.reverse_clearance(i, &ts, 6.0), 0.0);
    }

    /// Other vehicles are checked down to the wheels: a bus behind, lower on a slope, still
    /// blocks the reverse.
    #[test]
    fn a_bus_lower_on_a_slope_behind_still_blocks_the_reverse() {
        use super::super::body_tests::{Fixture, add_car, traffic};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let id = add_car(&mut sim, &f, 0, 100.0, 42, Some(0.0));
        let i = sim
            .cars
            .iter()
            .position(|c| c.id == id)
            .expect("car placed");
        // (a bus 7 m behind on a 6 % grade: its origin 0.42 m below the car's, its body
        // across the path; the raised floor of the scenery check must not skip it)
        let bus = Obb {
            center: DVec2::new(0.0, 88.0),
            half: DVec2::new(1.25, 6.0),
            heading: 0.0,
            z0: -0.42,
            z1: 2.6,
            ..Obb::point(DVec3::ZERO, 0.0)
        };
        let mut ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };
        for (z, blocked) in [(-0.42, true), (-0.65, true), (-4.5, false)] {
            let mut behind = Footprint::from_obb(i + 1, &bus, 0.0);
            behind.z = z;
            ts.feet = Feet::new(vec![behind]);
            let clear = sim.reverse_clearance(i, &ts, 6.0);
            assert_eq!(clear < 6.0, blocked, "origin {z}, clearance {clear}");
        }
    }

    /// A car stuck behind a standing one may back up; the same car with a trailer coupled
    /// behind it - an articulated bus, a car and caravan - stays where it is.
    #[test]
    fn a_car_with_a_trailer_does_not_back_up() {
        use super::super::body_tests::{Fixture, add_car, traffic};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let id = add_car(&mut sim, &f, 0, 100.0, 42, Some(0.0));
        let i = sim
            .cars
            .iter()
            .position(|c| c.id == id)
            .expect("car placed");
        sim.cars[i].stopped = STUCK_WAIT;
        let ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };
        let lead = Some((
            Lead {
                gap: 5.0,
                speed: 0.0,
                acc: 0.0,
            },
            None,
        ));
        assert!(
            sim.may_start_reverse(i, &ts, lead, None, ("", 0.0)),
            "a stuck car alone backs up"
        );
        sim.cars[i].vehicle.attach_trailer(f.ty.clone());
        assert!(
            !sim.may_start_reverse(i, &ts, lead, None, ("", 0.0)),
            "a car with a trailer does not"
        );
    }

    /// Behind a car that gives way, or behind one that stands behind it, a car waits its turn;
    /// behind one that is stuck it backs up.
    #[test]
    fn a_car_in_a_queue_does_not_back_up() {
        use super::super::body_tests::{Fixture, add_car, traffic};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let net = Network {
            lanes: vec![LaneBuilder::arc(
                DVec3::ZERO,
                0.0,
                300.0,
                0.0,
                0.0,
                LaneKind::Street,
                3.0,
            )],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let ids = [140.0, 120.0, 100.0].map(|s| add_car(&mut sim, &f, 0, s, 42, Some(0.0)));
        for (k, c) in sim.cars.iter_mut().enumerate() {
            assert_eq!(c.id, ids[k]);
            c.stopped = STUCK_WAIT;
            c.state.held = true;
            c.state.start_timer = c.state.reaction;
            c.lead_car = k.checked_sub(1).map(|j| ids[j]);
            c.why = ("lead", 5.0);
        }
        let ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };
        let gap = Lead {
            gap: 5.0,
            speed: 0.0,
            acc: 0.0,
        };
        let mut backs_up = |yielding: bool| {
            sim.cars[0].yielding = yielding;
            sim.may_start_reverse(2, &ts, Some((gap, Some(1))), None, ("", 0.0))
        };
        assert!(backs_up(false), "the one at the head is stuck");
        assert!(!backs_up(true), "the one at the head gives way");
    }

    /// The obstacles are looked for only on the lanes passing near the car: a parked car
    /// and a walker behind it count, the ones on a lane 2 km away are not even looked at.
    #[test]
    fn only_the_lanes_near_the_car_are_scanned_for_obstacles() {
        use super::super::body_tests::{Fixture, add_car, traffic};
        use super::super::foot_grid::Feet;
        use hashbrown::HashMap;

        let f = Fixture::new();
        let lane = |at: DVec3| LaneBuilder::arc(at, 0.0, 300.0, 0.0, 0.0, LaneKind::Street, 3.0);
        let net = Network {
            lanes: vec![lane(DVec3::ZERO), lane(DVec3::new(0.0, 2000.0, 0.0))],
            ..Default::default()
        };
        let mut sim = traffic(&f, net);
        let car_id = add_car(&mut sim, &f, 0, 100.0, 42, Some(0.0));
        let car = sim
            .cars
            .iter()
            .position(|c| c.id == car_id)
            .expect("car placed");
        let ts = TickScene {
            dt: 0.02,
            debug: false,
            player: None,
            player_standing: 0.0,
            others: vec![],
            feet: Feet::new(vec![]),
            by_lane: HashMap::new(),
            coming: HashMap::new(),
            walkers: HashMap::new(),
        };
        sim.parked.insert(0, vec![(92.0, 0.0)]);
        sim.parked.insert(1, vec![(92.0, 0.0), (150.0, 0.0)]);
        sim.walkers = vec![(0, 95.0), (1, 95.0)];
        let found = sim.reverse_obstacles(car, &ts, 30.0);
        assert_eq!(
            found.len(),
            2,
            "the parked car and the walker behind: {found:?}"
        );
    }
}
