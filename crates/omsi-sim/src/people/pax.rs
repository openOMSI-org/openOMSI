//! Passengers, as Omsi.exe runs them.
//!
//! A passenger is one of the original's `THumanBeingInst`s with a *task* (+0x6c5, named by
//! sub_62465c) and a *movement state* (+0x6c4). Every frame the human's tick (sub_62a6a0)
//! first moves the person by the state - straight at a target (1), along the vehicle's
//! `paths.cfg` network from point to point (5), standing (0, 3, 7) or turning on the spot
//! (9) - and then lets the task look at the world and switch the state or the task
//! (sub_62e42c sets up a new task):
//!
//! * `WaitingForBus` (1): at a waiting place of the stop. A bus of theirs listed at the stop
//!   - within 60 m, facing the stop's way (sub_61f238) - that still rolls faster than 2 m/s,
//!   or stands in the stop's box, sends them to the stop's gather point (task 2).
//! * task 2 (no name): walking to the gather point, 0.7 m short of it - here they stay where
//!   they wait (`set_task_bus_comes`). When the bus stands (under 3 m/s, here 0.5) in the
//!   box, a free place in it is reserved (sub_7e910c: a random free `[passpos]`, seat or
//!   standing place - no free place, nobody gets on), the ticket is decided (sub_5ce4e0)
//!   and they walk to the bus (3).
//! * `WalkingToBus` (3): to the nearest entry that is open or has a button (and sells
//!   tickets when they buy one), 0.5 m outside the bus side until they are level with it;
//!   a shut door is asked for (`PAX_Entry<n>_Req`) and waited at 0.7 m. In the doorway
//!   they greet the driver or complain (the player's bus only) and board (4).
//! * `WalkingInBusToPlace` (4): along the paths to the validator (stamping for a second,
//!   `ev_Stamper`) or the cash desk (the ticket sale with the player) and on to the place
//!   reserved. In any bus but the player's they are at their place at once.
//! * `SittingInBus` (7): requests their next stop at a random point between departure
//!   and the approach, independently of the 60 m boarding range. Otherwise, until
//!   it passed their alternative stop and drove on a random part of the way, or - with
//!   no destination - it drove 1..20 km; a bus at its terminus empties.
//! * `WalkingInBusToExit` (5): stop request (`int_haltewunsch`), to the nearest exit, 0.7
//!   m short of it while it is shut (`PAX_Exit<n>_Req`), out when it is open and the bus
//!   stands at a stop - and on along the pavement as a pedestrian.
//! * `WalkingToBusstop` (6): back to a waiting place of the stop, then waiting again.
//!
//! People do not avoid each other: somebody within 0.6 m in front stops them (sub_626860),
//! a person facing them makes them turn aside once, and that is all.

use super::*;

/// Omsi.exe's tasks (+0x6c5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Nothing,
    WaitingForBus,
    /// Task 2: the bus comes, to the stop's gather point.
    ToBus,
    WalkingToBus,
    InBusToPlace,
    InBusToExit,
    WalkingToBusstop,
    SittingInBus,
}

impl Task {
    pub fn name(self) -> &'static str {
        match self {
            Task::Nothing => "DoNothing",
            Task::WaitingForBus => "WaitingForBus",
            Task::ToBus => "BusComing",
            Task::WalkingToBus => "WalkingToBus",
            Task::InBusToPlace => "WalkingInBusToPlace",
            Task::InBusToExit => "WalkingInBusToExit",
            Task::WalkingToBusstop => "WalkingToBusstop",
            Task::SittingInBus => "SittingInBus",
        }
    }
}

/// Seconds a person stands at a shut door of the bus they want before going back to wait
/// at the stop (`Pax::door_since`).
pub const DOOR_GIVE_UP: f64 = 25.0;

/// Seconds they stand at a shut door while another one of the bus is open, with
/// `rear_door_boarding`: time enough for a door that opens on request.
pub const OTHER_DOOR_AFTER: f64 = 6.0;

/// Metres before their stop at which the last riders ask for it.
pub const LATEST_REQUEST: f64 = 100.0;

/// One continuous wait at a shut entry: when it began and whether it is past `DOOR_GIVE_UP`.
/// An open door ends it, so a later closure starts a fresh wait.
pub fn shut_door_wait(previous: Option<f64>, now: f64, at_shut_door: bool) -> (Option<f64>, bool) {
    let since = if at_shut_door {
        Some(previous.unwrap_or(now))
    } else {
        None
    };
    let expired = since.is_some_and(|start| now - start > DOOR_GIVE_UP);
    (since, expired)
}

/// The ticket a passenger has (+0x61c): nothing to do, a ticket to stamp, one to buy.
pub const TICKET_NONE: u8 = 0;
pub const TICKET_STAMP: u8 = 2;
pub const TICKET_BUY: u8 = 3;

/// One passenger's state: the fields of the original's human the tasks use.
#[derive(Debug, Clone)]
pub struct Pax {
    pub task: Task,
    /// Movement state +0x6c4: 0 stand, 1 to the target, 2 0.7 m short of it, 3 there, 5
    /// along the paths, 6 0.7 m short of the path's end, 7 at the path's end, 9 turning on
    /// the spot.
    pub st: u8,
    /// Inside a bus (+0x5ef clear): `pos` and `yaw` are in its frame.
    pub inside: Option<BusId>,
    /// Where the feet are (the world, or the bus frame), and the heading (radians, 0 =
    /// forward, clockwise from above: Direct3D's yaw).
    pub pos: DVec3,
    pub yaw: f64,
    /// The bus dealt with (+0x6b4), the stop (+0x6bc), the waiting place there (+0x618).
    pub bus: Option<BusId>,
    pub stop: Option<i64>,
    pub spot: Option<usize>,
    /// What state 1 walks to (+0x5bd) and whether it is a point of the bus (`bus`) or of
    /// the world; the heading to turn to there (+0x5d4).
    pub target: DVec3,
    pub target_bus: bool,
    pub target_yaw: f64,
    /// The path point walked from / to (+0x5e4) and the one at the end (+0x5e0).
    pub pt: Option<usize>,
    pub pt_target: Option<usize>,
    /// Stop 0.7 m short of the target (+0x5ec).
    pub short: bool,
    /// Since when (`time`) the person has stood at the shut door of the bus they want
    /// (`DOOR_GIVE_UP`), and the bus they then left standing: not walked to again before it
    /// opens a door.
    pub door_since: Option<f64>,
    pub shunned: Option<BusId>,
    /// It stood with a door open then and no ramp: its ramp out calls them back, not the door.
    pub shunned_open: bool,
    /// Prevent immediate re-boarding of the vehicle just left.
    pub transfer_from: Option<BusId>,
    /// Bound connections for the lifetime of this passenger.
    pub transfer_count: u8,
    /// Walking to a door from outside (+0x5d0): keep 0.5 m off the bus side
    /// (`clamp_x`, +0x5cc) unless the door is open (+0x5d1) and they are level with it;
    /// a door on the left (+0x5d2).
    pub clamp: bool,
    pub clamp_open: bool,
    pub clamp_left: bool,
    pub clamp_x: f64,
    /// Destination (+0x5f4), the stop's line record it matched (+0x5f8), the stop the line
    /// leaves the known route at (+0x5fc) and whether it was passed (+0x600), the way on
    /// from there (+0x604, m), the distance to ride (+0x5f0, km) and the odometer at boarding
    /// (+0x60c, km).
    pub dest: Option<String>,
    pub line: Option<usize>,
    pub alt: Option<String>,
    pub alt_seen: bool,
    pub alt_m: f32,
    pub ride_km: f32,
    pub km_start: f64,
    /// What the bus had driven (km) when they got in here; none for riders put aboard.
    pub boarded_km: Option<f64>,
    /// Drawn once per passenger: where between departure and the approach they ask
    /// to get off. The stop and its request distance are settled when that leg begins.
    pub stop_request_random: f64,
    pub stop_request_at: Option<(i64, f64)>,
    /// Put aboard without a destination by a saved game (`seed_riders`): one is drawn from
    /// the stops left on the player's trip once there is a duty (`restored_dest`). Riding
    /// 1..20 km instead, they stayed aboard where everybody gets off (#4406).
    pub restored: bool,
    /// The player's next trip, which they stay aboard for at the last stop (`ride_back`).
    pub rides_back: Option<Arc<DutyTrip>>,
    /// The place reserved in the bus (+0x610).
    pub seat: Option<usize>,
    /// They stand because they would rather (`seat_change`).
    pub stands: bool,
    /// +0x61c, the ticket (1-based, +0x61d) and its price (+0x620), what was paid (+0x624),
    /// the change was wrong (+0x628), the cash desk was free (+0x629), the ticket sale
    /// step (+0x6c6).
    pub ticket: u8,
    pub ticket_id: u8,
    pub price: f32,
    pub paid: f32,
    pub bad_change: bool,
    pub sub: u8,
    pub taking_ticket: Option<usize>,
    /// A plugin's say in the ticket (`ticket_hook`), boxed: most passengers have none, and a
    /// `Pax` is cloned several times a frame.
    pub plugin: Option<Box<super::ticket_hook::PluginTicket>>,
    /// A generic passenger temporarily used to represent a ticket inspector.
    pub is_inspector: bool,
    /// On the way to or from school (`school`): has a pass.
    pub pupil: bool,
    /// Since when (`time`) the plugins have been told about this passenger's ticket and not
    /// yet had their frame: they wait for it in the doorway and at the desk (`TICKET_HOLD`).
    pub ticket_hold: Option<f64>,
    /// The entry or exit asked for (+0x640).
    pub door: Option<usize>,
    /// The validator they stamp at (an index into the cabin's: a bus may have several).
    pub stamper: Option<usize>,
    /// How often the validator has rejected their ticket on this boarding (#1435).
    pub scan_fails: u8,
    /// Stepped back from the kerb for the player's horn (#3440).
    pub kerb_room: Option<super::make_room::Room>,
    /// Stepped aside in the aisle for somebody getting off (#4987).
    pub aside: Option<super::aisle_room::Aside>,
    /// Thrown to the floor by the driving (see `fall`).
    pub fall: Option<super::fall::Fall>,
    /// `HeightOfSeat` (+0x648) and `PAX_State` (+0x64c: 0 stand, 1 walk, 2 sit).
    pub seat_h: f32,
    pub pax_state: f32,
    /// A countdown in seconds (+0x650) and one in metres walked (+0x654).
    pub timer: f32,
    pub dist_timer: f32,
    /// The angles ease (+0x660); talking to the driver (+0x662); the right hand reaches
    /// (+0x665) for `reach_at` (+0x67c, bus frame); the head turns to the driver (+0x666).
    pub smooth: bool,
    pub talking: bool,
    pub reach: bool,
    pub look_driver: bool,
    pub reach_at: Vec3,
    /// The room height of the link walked (+0x668), its step sounds (+0x694), the link
    /// (+0x698).
    pub room: f32,
    pub step_pack: Option<usize>,
    pub link: Option<usize>,
    /// Speed wanted (+0x6a0), speed (+0x6a4), walking pace (+0x6ac).
    pub speed_des: f32,
    pub speed: f32,
    pub walk_speed: f32,
    /// Somebody in the way (+0x6c7: 1 behind, 2 in front facing them, 3 in front going
    /// the same way or busy) and on which sides there is room (+0x6c8, +0x6c9).
    pub block: u8,
    /// Seconds held up by somebody in front inside a bus, and seconds left passing them
    /// (see `pax_move`).
    pub jam: f32,
    pub squeeze: f32,
    pub free_r: bool,
    pub free_l: bool,
    /// How badly the ride has gone (+0x62c, 0..1; see `ride_comfort`), the complaint said
    /// so far (+0x630: 1 TooBad_A, 2 TooBad_B, 3 TooBad_C - and off at the next stop) and
    /// where each one comes (+0x634, +0x638, +0x63c; drawn once, 0 not yet).
    pub discomfort: f32,
    pub complaint: u8,
    pub bad_at: [f32; 3],
    /// Distance moved this frame (+0x644, `LastMovedDist`).
    pub moved: f32,
    /// Late for a bus pulling in to the stop: walking up to it, then hurrying for it (see
    /// `runners`).
    pub late: Option<Late>,
    /// When they last pressed the pram button (`PeopleSim::press_pram_button`).
    pub pram_pressed: f64,
    /// The wheelchair boarding/alighting state (`access`): waiting for the ramp,
    /// crossing on it, riding in the bay.
    pub access_phase: AccessPhase,
    /// Since when (`time`) they have waited for the ramp at a stop; none while the
    /// bus is still coming in, so the wait only counts where it could be answered.
    pub access_since: Option<f64>,
    /// They stand before the door with the ramp or lift out: it is their turn, and whoever
    /// is farther from it waits (`boarding_order`).
    pub access_turn: bool,
    /// The door crossed by: an entry index while boarding, an exit index while
    /// getting off (the entry index again where that door is no exit).
    pub access_door: Option<usize>,
    /// The path point of the door they boarded by, kept for the whole
    /// ride: where they came in is where they get out, by the same system
    /// and the same door in reverse, whatever other door opens or other
    /// system stands ready during the trip.
    pub access_door_point: Option<usize>,
    /// The `[wheelchair_path]` points still to walk, in order (the bay's path boarding,
    /// reversed getting off); empty on the ordinary path network.
    pub access_path: Vec<usize>,
    /// How many of the path's points have been walked to (the lift platform carries
    /// them over the first two, `access`).
    pub access_step: usize,
    /// Where on the lift platform they stand, in the platform mesh's frame, taken as
    /// they step onto it; the platform then carries them (`access`).
    pub access_anchor: Option<Vec3>,
    /// The spots still to walk over the ramp or lift, in the cabin's frame: from outside
    /// into the saloon before the path points, or out after them (`crossing`).
    pub access_via: Vec<DVec3>,
    /// When they last asked for the ramp (`PeopleSim::press_ramp_button`).
    pub ramp_pressed: f64,
    /// The stop whose leaving event spawned them (`events::Event`), if any.
    pub event_stop: Option<i64>,
    /// They gave up waiting for the ramp to get off here: no new attempt until the
    /// bus has driven on and stopped again.
    pub access_hold: bool,
}

impl Pax {
    pub fn new(walk_speed: f32, stop_request_random: f64) -> Pax {
        Pax {
            task: Task::Nothing,
            st: 0,
            inside: None,
            pos: DVec3::ZERO,
            yaw: 0.0,
            bus: None,
            stop: None,
            spot: None,
            target: DVec3::ZERO,
            target_bus: false,
            target_yaw: 0.0,
            pt: None,
            pt_target: None,
            short: false,
            door_since: None,
            shunned: None,
            shunned_open: false,
            transfer_from: None,
            transfer_count: 0,
            clamp: false,
            clamp_open: false,
            clamp_left: false,
            clamp_x: -1e9,
            dest: None,
            line: None,
            alt: None,
            alt_seen: false,
            alt_m: 0.0,
            ride_km: 0.0,
            km_start: 0.0,
            boarded_km: None,
            stop_request_random,
            stop_request_at: None,
            restored: false,
            rides_back: None,
            seat: None,
            stands: false,
            ticket: TICKET_NONE,
            ticket_id: 0,
            price: 0.0,
            paid: 0.0,
            bad_change: false,
            sub: 0,
            taking_ticket: None,
            plugin: None,
            is_inspector: false,
            pupil: false,
            ticket_hold: None,
            door: None,
            stamper: None,
            scan_fails: 0,
            kerb_room: None,
            aside: None,
            fall: None,
            seat_h: 0.0,
            pax_state: 0.0,
            timer: 0.0,
            dist_timer: 0.0,
            smooth: false,
            talking: false,
            reach: false,
            look_driver: false,
            reach_at: Vec3::ZERO,
            room: OUTSIDE_ROOM,
            step_pack: None,
            link: None,
            speed_des: 0.0,
            speed: 0.0,
            walk_speed,
            block: 0,
            jam: 0.0,
            squeeze: 0.0,
            free_r: true,
            free_l: true,
            discomfort: 0.0,
            complaint: 0,
            bad_at: [0.0; 3],
            moved: 0.0,
            late: None,
            pram_pressed: f64::NEG_INFINITY,
            access_phase: AccessPhase::Idle,
            access_since: None,
            access_turn: false,
            access_door: None,
            access_door_point: None,
            access_path: Vec::new(),
            access_step: 0,
            access_anchor: None,
            access_via: Vec::new(),
            ramp_pressed: f64::NEG_INFINITY,
            event_stop: None,
            access_hold: false,
        }
    }

    /// `pax_state` as drawn: 0 stand (or lie, fallen), 1 walk, 2 sit.
    pub(super) fn posture(&self) -> u8 {
        match self.fall {
            Some(_) => 0,
            None => self.pax_state.round().clamp(0.0, 2.0) as u8,
        }
    }

    /// Still where they got in, the bus standing or only just moving off: nobody gets out
    /// again there.
    pub(super) fn just_boarded(&self, km: f64) -> bool {
        self.boarded_km.is_some_and(|at| km - at < 0.03)
    }

    /// Whether they ask for `stop` now, the bus at `bus_pos`: from a point drawn once, as the
    /// bus leaves the stop before (`departing`); in the first half of the way with `early`.
    pub fn wants_stop_at(
        &mut self,
        stop: &RequestStop,
        bus_pos: DVec3,
        departing: bool,
        early: bool,
    ) -> bool {
        if !self.dest.as_ref().is_some_and(|dest| stop.is_named(dest)) {
            return false;
        }
        let distance = (bus_pos - stop.pos).length();
        // (another object of their stop - its other platform, which the bus without a
        // timetable takes for the next stop once it is the nearer one - keeps the point
        // chosen: drawn again from there, it came a few metres before the stop, #2346)
        if let Some((_, m)) = self.stop_request_at.filter(|(id, _)| *id != stop.id) {
            self.stop_request_at = Some((stop.id, m));
        }
        if self.stop_request_at.is_none() {
            if !departing {
                return false;
            }
            // Keep a nonzero random interval even when the stops are close together.
            let half = distance * 0.5;
            let late = if early {
                half
            } else {
                half.min(LATEST_REQUEST)
            };
            let request_m = late + (distance - late) * self.stop_request_random;
            self.stop_request_at = Some((stop.id, request_m));
        }
        distance <= self.stop_request_at.unwrap().1
    }
}

/// The next stop of the route, independently of the local boarding range. A planned
/// stop can be known before its tile and its waiting passengers have been loaded.
#[derive(Debug, Clone)]
pub struct RequestStop {
    pub id: i64,
    pub name: String,
    pub alias: String,
    pub pos: DVec3,
}

impl RequestStop {
    /// (a destination is the object's id where `Busstops.cfg` does not list the stop, #5040)
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.trim();
        name == self.name.trim()
            || (!self.alias.is_empty() && name == self.alias.trim())
            || name.parse() == Ok(self.id)
    }
}

/// The room height outside a vehicle (+0x668 = 50).
pub const OUTSIDE_ROOM: f32 = 50.0;

/// A waiting place of a stop (a `[passpos]` of an object near it, sub_620c0c).
#[derive(Debug, Clone)]
pub struct WaitSpot {
    /// The `[passpos]` point (world): the feet, or a seated person's hip.
    pub pos: DVec3,
    /// Heading (degrees, the world's).
    pub face: f64,
    /// Seat height (+0x20); a seat when not 0.
    pub height: f32,
}

/// The floor under waiting place `sp` of a stop at height `stop_z`: a standing place's
/// own height; for a seat its hip less the seat's height, kept above the stop (0x62e5d1).
pub fn place_floor(sp: &WaitSpot, stop_z: f64) -> f64 {
    match sp.height {
        h if h == 0.0 => sp.pos.z,
        h => (sp.pos.z - f64::from(h)).max(stop_z).min(sp.pos.z),
    }
}

/// What Omsi.exe keeps of a bus stop for the people (the station record, sub_620058).
pub struct PaxStop {
    pub name: String,
    /// Its name in the timetable (empty without one), where the passengers' destinations
    /// come from: the object's label is the stop's name to Omsi.exe, but a map whose
    /// labels and `Busstops.cfg` disagree - a stop renamed, or the two files written in
    /// different code pages - had riders whose stop never came, and who rode on for good.
    pub alias: String,
    pub pos: DVec3,
    /// The object's heading (degrees).
    pub heading: f64,
    /// Boarding side relative to traffic: 0 = kerb, 1 = opposite, 2 = both.
    pub side: u8,
    /// Where people gather when a bus comes (+0x48): a metre to the side and a metre
    /// along the stop.
    pub gather: DVec3,
    pub spots: Vec<WaitSpot>,
    /// Which places are taken (+0xa8).
    pub taken: Vec<bool>,
    /// pass_enter_max / _min (+0x70, +0x74) and the length (+0x7c, 30 by default).
    pub enter_max: f32,
    pub enter_min: f32,
    pub length: f32,
    /// The pavement next to it (where those getting off walk on).
    pub lane: Option<(usize, f32)>,
    /// In range of the player last time and now (+0x24, +0x25), the refill clock (+0x28,
    /// ms), people wanted and there (+0x30, +0x34), the stop's factor (+0x38), first fill
    /// done (+0xa5 clear).
    pub was_near: bool,
    pub near: bool,
    /// How long (s) no player has been within reach of it while it is still near
    /// (`stops_tick`, #4135).
    pub out_of_reach: f32,
    pub clock_ms: f32,
    pub want: usize,
    pub factor: f32,
    /// The buses listed here this frame (+0x80): (bus, standing in the stop's box).
    pub buses: Vec<(BusId, bool)>,
    /// The destinations (+0xb0): stop name, weight; and the line records (+0xac): the
    /// stop name and the termini of the buses that go there.
    pub dests: Vec<(String, f32)>,
    pub lines: Vec<(String, HashSet<String>)>,
}

impl PaxStop {
    /// Whether a destination or a terminus `name` is this stop: its label, or its name in
    /// the timetable.
    pub fn is_named(&self, name: &str) -> bool {
        let name = name.trim();
        name == self.name.trim() || (!self.alias.is_empty() && name == self.alias.trim())
    }
}

/// How the player's bus is driven, as Omsi.exe watches it for the riders (0x7d5124,
/// 0x7d65d4 - 0x7d6b7f): the longitudinal acceleration eased over a tenth of a second, the
/// lateral one over a second (both weighed down below 1 m/s), and the swings of the first
/// between +0.2 and -0.2 m/s² (a jerky right foot).
#[derive(Debug, Clone, Default)]
pub struct RideComfort {
    /// +0x780 and +0x784 (m/s²).
    pub fast_long: f32,
    pub slow_lat: f32,
    /// The last swing went up (+0x79c), when (+0x794, ms) and how many came in a row (+0x798).
    pub up: bool,
    pub swing_ms: f64,
    pub swings: u32,
    /// The last hard bend or braking (+0x790, ms).
    pub hard_ms: f64,
}

impl RideComfort {
    /// One frame of the bus (`speed` forward and the body's acceleration `lat` to the right
    /// and `long` forward, m/s and m/s²): how much this frame upsets the riders - 0, 0.05
    /// for the fifth and every further swing of the throttle and brake less than 4 s apart,
    /// 0.1 for a bend taken at over 3 m/s² or braking or pulling away at over 5 m/s² (once
    /// a second at most).
    pub fn step(&mut self, dt: f32, now_ms: f64, speed: f32, lat: f32, long: f32) -> f32 {
        let w = speed.abs().min(1.0);
        let kf = (10.0 * dt).min(0.5);
        let ks = dt.min(0.5);
        self.fast_long = w * long * kf + (1.0 - kf) * self.fast_long;
        self.slow_lat = w * lat * ks + (1.0 - ks) * self.slow_lat;
        let mut k = 0.0;
        if self.fast_long > 0.2 && !self.up {
            if now_ms < self.swing_ms + 4000.0 {
                self.swings += 1;
                if self.swings > 4 {
                    k = 0.05;
                }
            } else {
                self.swings = 0;
            }
            self.swing_ms = now_ms;
            self.up = true;
        } else if self.fast_long < -0.2 && self.up {
            // (back within half a second: no swing, the count starts again)
            if now_ms < self.swing_ms + 4000.0 && now_ms > self.swing_ms + 500.0 {
                self.swings += 1;
                if self.swings > 4 {
                    k = 0.05;
                }
            } else {
                self.swings = 0;
            }
            self.swing_ms = now_ms;
            self.up = false;
        }
        if self.slow_lat.abs() > 3.0 || self.fast_long.abs() > 5.0 {
            if self.hard_ms + 1000.0 < now_ms {
                k = 0.1;
            }
            self.hard_ms = now_ms;
        }
        k
    }
}

/// Where a rider's complaints about the driving come (the human's constructor, 0x625a3f):
/// the first below 0.1, the second from 0.2 to 0.4, the third (and off at the next stop)
/// from 0.5 to 0.8, for `r` three draws from 0..1.
pub fn bad_ride_thresholds(r: [f32; 3]) -> [f32; 3] {
    let a = 0.1 * r[0];
    [a, 0.1 + a.max(0.1) + 0.2 * r[1], 0.5 + 0.3 * r[2]]
}

/// The complaint a rider says as the ride's toll `x` reaches their next threshold
/// (0x7d6a22 - 0x7d6b7f; the worst first, each only once): 1, 2, 3 or none.
pub fn bad_ride_complaint(x: f32, said: u8, at: [f32; 3]) -> Option<u8> {
    if at[2] <= x && said < 3 {
        Some(3)
    } else if at[1] <= x && said < 2 {
        Some(2)
    } else if at[0] <= x && said < 1 {
        Some(1)
    } else {
        None
    }
}

/// What the stops say about a bus this frame (sub_61f238): the stop ahead it is pulling
/// in to (+0x7a0), the stops within 60 m (+0x7a4), and whether it empties (+0x7c5).
#[derive(Debug, Clone, Default)]
pub struct BusAtStops {
    pub next: Option<i64>,
    pub request_next: Option<RequestStop>,
    pub near: Vec<i64>,
    pub all_exit: bool,
}

/// The trip the player's duty has the bus on, as the people at the stops see it.
#[derive(Debug, Clone, PartialEq)]
pub struct DutyTrip {
    /// Which trip it is (its name and departure), to notice the next one.
    pub name: String,
    pub departure: f64,
    /// Its terminus as the timetable has it: what the stops' line records list.
    pub terminus: String,
    /// It has a line: not a works trip to or from the depot (whose stations it passes).
    pub public: bool,
    /// Its stops in order: the object, its timetable name (what the destinations of the
    /// people waiting are made of) and whether the bus stops there.
    pub stops: Vec<(i64, String, bool)>,
    /// The terminus of the duty's trip before it (with a line): what the destination display
    /// still shows at the terminus until the driver, or the IBIS, sets the new one.
    pub previous_terminus: Option<String>,
    /// The stop that trip ended at (its last stop, the object and its name), where the bus
    /// may stand before it moves on to this trip's first: its arrival stand.
    pub previous_end: Option<(i64, String)>,
    /// The duty's trip after it, where the bus soon goes on in service: for those who ride
    /// back (`ride_back`).
    pub next_trip: Option<Arc<DutyTrip>>,
}

impl DutyTrip {
    /// Duty trip `trip` (omsi-app's `schedule::PlannedTrip`), its stops named as `names`
    /// (`Schedule::stop_names`) has them: by the object's id where it does not know the
    /// object, as the stops' targets are.
    pub fn of(trip: &TripPlan, names: Option<&HashMap<i64, String>>) -> DutyTrip {
        let name = |s: &StopPlan| match names {
            Some(n) => n
                .get(&s.object_id)
                .cloned()
                .unwrap_or_else(|| s.object_id.to_string()),
            None => s.name.trim().to_string(),
        };
        DutyTrip {
            name: trip.name.clone(),
            departure: trip.departure,
            terminus: trip.terminus.trim().to_string(),
            public: !trip.line.trim().is_empty(),
            stops: trip
                .stops
                .iter()
                .map(|s| (s.object_id, name(s), s.stops))
                .collect(),
            previous_terminus: None,
            previous_end: None,
            next_trip: None,
        }
    }
}

/// A trip of the timetable as the passengers need it (omsi-app's `schedule::PlannedTrip`).
#[derive(Debug, Clone)]
pub struct TripPlan {
    pub name: String,
    pub line: String,
    pub terminus: String,
    pub departure: f64,
    pub stops: Vec<StopPlan>,
}

/// A stop of a trip as the passengers need it (omsi-app's `schedule::PlannedStop`).
#[derive(Debug, Clone)]
pub struct StopPlan {
    /// The stop object.
    pub object_id: i64,
    /// Its name in the timetable.
    pub name: String,
    /// The trip stops there (not a station it passes).
    pub stops: bool,
}

/// Whom a bus takes on at the stops (see `at_stop` and `fit`).
#[derive(Debug, Clone)]
pub enum Takes {
    /// Those whose line record lists its terminus, as in Omsi.exe: a timetable bus.
    Terminus,
    /// Duty fallback unless the stop identifies the sign as another service.
    /// `next` is the stop due at; `done` means the trip reached its last stop.
    Duty {
        trip: Arc<DutyTrip>,
        next: usize,
        done: bool,
    },
    /// Nobody waiting: another player's bus (their game boards it), a bus the player left
    /// standing (its riders get off as ever).
    Nobody,
}

/// The IBIS route a bus is set to (`IBIS_RouteIndex`, a trip of its depot file), as the
/// people at the stops see it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetRoute {
    /// Where everybody gets off whatever the destination shown: the last stop of the route's
    /// `[infosystem_busstop_list]` (Caxias City's route to `016HOSPITALDUQUE`, which is no
    /// stop's name, ends at `016 hospital duque final`). None on a loop while the bus is at
    /// its first stop, which is the last one too.
    pub last_stop: Option<String>,
    /// Destinations of the depot file's routes of the same line and line code that end at
    /// the same stop: whoever waits for one of them gets on. (Bowdenham's circular shows
    /// `B2 Apsley Circular` while its people wait for `B2 Apsley Bus Station`, where it ends
    /// all the same.)
    pub same_service: Vec<String>,
}

/// A stop of an `[infosystem_busstop_list]` by its ident (some depot files add `#` and a
/// note).
fn list_ident(entry: &str) -> &str {
    entry.split('#').next().unwrap_or("").trim()
}

impl SetRoute {
    /// Route `route` of depot file `hof`, its IBIS at stop `at` of the list (`IBIS_busstop`,
    /// None when not known). None for a route that is not there or has no stops.
    pub fn from_depot(
        hof: &omsi_vehicle::Hof,
        route: usize,
        at: Option<usize>,
    ) -> Option<SetRoute> {
        let final_ident = |r: usize| -> Option<&str> {
            let ident = list_ident(hof.info_busstop_lists.get(r)?.last()?);
            (!ident.is_empty()).then_some(ident)
        };
        let stops = hof.info_busstop_lists.get(route)?;
        let last = final_ident(route)?;
        let own = hof.info_trips.get(route)?;
        let line_of = |t: &omsi_vehicle::hof::InfoTrip| {
            (
                t.line.trim().to_string(),
                omsi_cfg::parse_i32(&t.code) / 100,
            )
        };
        let mut same_service = Vec::new();
        for (r, trip) in hof.info_trips.iter().enumerate() {
            if line_of(trip) != line_of(own)
                || !final_ident(r).is_some_and(|e| e.eq_ignore_ascii_case(last))
            {
                continue;
            }
            let Some(dest) = hof.terminus_by_code(omsi_cfg::parse_i32(&trip.route)) else {
                continue;
            };
            let shown = dest.texture_id.trim();
            if !dest.all_exit && !shown.is_empty() {
                same_service.push(shown.to_string());
            }
        }
        let is_loop = stops.len() > 1
            && stops
                .first()
                .is_some_and(|s| list_ident(s).eq_ignore_ascii_case(last));
        let past_start = at.is_some_and(|k| k > 0);
        let last_stop = if is_loop && !past_start {
            None
        } else {
            Some(last.to_string())
        };
        Some(SetRoute {
            last_stop,
            same_service,
        })
    }

    /// Whether somebody waiting for one of `termini` (their line record's) gets on for
    /// another route of this one's service.
    pub fn takes_waiting_for(&self, termini: &HashSet<String>) -> Option<Fit> {
        let waited_for = |t: &String| {
            termini.contains(t) || without_route(t).is_some_and(|bare| termini.contains(bare))
        };
        self.same_service
            .iter()
            .any(waited_for)
            .then_some(Fit::Terminus)
    }

    /// Whether the route ends at `stop` (everybody gets off).
    pub fn is_last_stop(&self, stop: &PaxStop) -> bool {
        match &self.last_stop {
            Some(name) => stop.is_named(name),
            None => false,
        }
    }
}

/// What a bus near a stop does there (sub_61f238 from 0x61f3e3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtStop {
    /// Everybody gets off and nobody on: the bus shows no destination (it is not in
    /// service), or it is at its terminus.
    Empties,
    /// It is listed at the stop: the people waiting there may take it.
    Serves,
    /// Only its riders get off there: the people waiting leave it alone.
    Passes,
}

/// What a bus showing `terminus` (None: no destination, or one of `[addterminus_allexit]`)
/// and taking `takes` does at stop `id`.
pub fn at_stop(id: i64, stop: &PaxStop, terminus: Option<&str>, takes: &Takes) -> AtStop {
    let Some(t) = terminus else {
        return AtStop::Empties;
    };
    if stop.is_named(t) || without_route(t).is_some_and(|t| stop.is_named(t)) {
        return AtStop::Empties;
    }
    match takes {
        Takes::Nobody => AtStop::Passes,
        // the trip's last stop is its terminus, whatever the depot file calls it
        Takes::Duty {
            trip, done: true, ..
        } if !sign_is_other_service(stop, trip, t)
            && trip
                .stops
                .iter()
                .rev()
                .find(|s| s.2)
                .is_some_and(|(k, n, _)| *k == id || stop.is_named(n)) =>
        {
            AtStop::Empties
        }
        _ => AtStop::Serves,
    }
}

/// A depot file's destination without the route in front of it: many British depot files
/// name a row `402 Apsley Station` or `B2 Apsley Bus Station` where the timetable says
/// `Apsley Station`. The first word is taken for a route when it is letters and digits
/// with a digit among them. (Omsi.exe compares the whole name, and nobody got on such a
/// bus driven without a duty.)
fn without_route(terminus: &str) -> Option<&str> {
    let (first, rest) = terminus.trim().split_once(char::is_whitespace)?;
    let route = first.chars().all(|c| c.is_ascii_alphanumeric())
        && first.chars().any(|c| c.is_ascii_digit());
    Some(rest.trim()).filter(|r| route && !r.is_empty())
}

/// Whether the bus still shows its last trip's terminus, not this trip's (#4407): at the
/// terminus the duty goes on to the next trip as soon as the bus has served it, but the
/// people waiting there take it only once its display says where it goes now - in OMSI 2
/// they board by the display alone. Spelled as the depot file likes (`Scunthorpe` for the
/// timetable's `Scunthorpe Bus Station`, a route in front); a sign that could be either
/// trip's is taken for the new one.
fn shows_last_trip(trip: &DutyTrip, terminus: &str) -> bool {
    let Some(last) = trip.previous_terminus.as_deref() else {
        return false;
    };
    let alike = |sign: &str, name: &str| {
        let sign = without_route(sign).unwrap_or(sign).trim().to_lowercase();
        let full = name.trim().to_lowercase();
        let bare = without_route(name).unwrap_or(name).trim().to_lowercase();
        [full, bare].iter().any(|n| {
            !n.is_empty()
                && !sign.is_empty()
                && (sign.contains(n.as_str()) || n.contains(sign.as_str()))
        })
    };
    alike(terminus, last) && !alike(terminus, &trip.terminus)
}

/// Whether the bus stands at the terminus its last trip ended at, the new trip's first stop
/// not yet left behind (`next` still at it): at the stop the last trip ended at (its
/// arrival stand, where one is apart from the departure stand) or at the new trip's first.
/// Only there the last trip's sign keeps the people off; once the bus has gone on, a sign
/// left unchanged no longer does.
fn waits_at_terminus(trip: &DutyTrip, next: usize, id: i64, stop: &PaxStop) -> bool {
    let at = |(sid, name): (i64, &str)| sid == id || stop.is_named(name);
    next == 0
        && (trip
            .stops
            .first()
            .is_some_and(|(sid, name, _)| at((*sid, name)))
            || trip
                .previous_end
                .as_ref()
                .is_some_and(|(sid, name)| at((*sid, name))))
}

/// Only known, disjoint stop records contradict the duty; unknown spellings still work.
fn sign_is_other_service(stop: &PaxStop, trip: &DutyTrip, terminus: &str) -> bool {
    if terminus.trim() == trip.terminus.trim()
        || without_route(terminus).is_some_and(|t| t == trip.terminus.trim())
    {
        return false;
    }
    let mut known = false;
    for (dest, termini) in &stop.lines {
        if !termini.contains(terminus.trim())
            && !without_route(terminus).is_some_and(|t| termini.contains(t))
        {
            continue;
        }
        // A shared destination or terminus is ambiguous, not proof of another service.
        if termini.contains(trip.terminus.trim())
            || trip
                .stops
                .iter()
                .any(|(_, name, calls)| *calls && name.trim() == dest.trim())
        {
            return false;
        }
        known = true;
    }
    known
}

/// Why somebody waiting takes a bus (`fit`); the better first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// Its terminus is on their line record (sub_61c33c: Omsi.exe's only test).
    Terminus,
    /// The player's duty takes them where they are going: its trip's terminus is on the
    /// record, or their destination is a later stop of the trip than theirs.
    Duty,
    /// They have no line record: the first bus listed (sub_61c33c).
    Any,
}

/// Of the buses somebody waiting may take (bus, why, how far away), the one with the better
/// reason (`Fit`), of those the nearest.
pub fn best_bus(buses: impl Iterator<Item = (BusId, Fit, f64)>) -> Option<(BusId, Fit)> {
    buses
        .min_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|b| (b.0, b.1))
}

/// Whether a bus showing `terminus` and taking `takes` is the bus of somebody waiting at stop
/// `id` for `dest`, whose line record there lists `termini`; why.
///
/// Keep the duty fallback for HOF spelling differences unless the stop's records
/// positively identify the sign as another service.
pub fn fit(
    id: i64,
    stop: &PaxStop,
    dest: Option<&str>,
    termini: &HashSet<String>,
    terminus: &str,
    takes: &Takes,
) -> Option<Fit> {
    if termini.contains(terminus.trim())
        || without_route(terminus).is_some_and(|t| termini.contains(t))
    {
        return Some(Fit::Terminus);
    }
    let Takes::Duty {
        trip,
        next,
        done: false,
    } = takes
    else {
        return None;
    };
    if !trip.public
        || sign_is_other_service(stop, trip, terminus)
        || (waits_at_terminus(trip, *next, id, stop) && shows_last_trip(trip, terminus))
    {
        return None;
    }
    if termini.contains(&trip.terminus) {
        return Some(Fit::Duty);
    }
    let dest = dest?.trim();
    // this stop where the trip still calls at it (from the one before the stop the duty is
    // due at: it counts a stop served 35 m on), and their destination after it
    let here = (next.saturating_sub(1)..trip.stops.len()).find(|k| {
        let (sid, name, stops) = &trip.stops[*k];
        *stops && (*sid == id || stop.is_named(name))
    })?;
    trip.stops[here + 1..]
        .iter()
        .any(|(_, name, stops)| *stops && name.trim() == dest)
        .then_some(Fit::Duty)
}

/// A point of the cabin's path network with its links in the file's order: the point at
/// the other end, the points reached through it (sub_72410c), the link's index, its room
/// height and step sounds.
#[derive(Debug, Clone)]
pub struct RouteLink {
    pub to: usize,
    pub reach: Vec<usize>,
    pub link: usize,
    pub walk_back: bool,
}

/// The routing tables of a path network as sub_72410c builds them after loading: from
/// every point a depth-first walk, each point reached noting every point visited so far as
/// reached through its link back to where it came from. A one-way link a -> b is walked
/// back only from b.
pub fn build_routes(n: usize, links: &[(i32, i32, bool)]) -> Vec<Vec<RouteLink>> {
    let mut adj: Vec<Vec<RouteLink>> = vec![Vec::new(); n];
    for (k, &(a, b, oneway)) in links.iter().enumerate() {
        if a < 0 || b < 0 || a as usize >= n || b as usize >= n {
            continue;
        }
        let (a, b) = (a as usize, b as usize);
        adj[a].push(RouteLink {
            to: b,
            reach: vec![b],
            link: k,
            walk_back: !oneway,
        });
        adj[b].push(RouteLink {
            to: a,
            reach: vec![a],
            link: k,
            walk_back: true,
        });
    }
    pub fn visit(
        adj: &mut Vec<Vec<RouteLink>>,
        p: usize,
        from: Option<usize>,
        stack: &mut Vec<usize>,
    ) {
        if let Some(q) = from {
            if let Some(k) = adj[p].iter().position(|l| l.to == q) {
                for &s in stack.iter() {
                    if !adj[p][k].reach.contains(&s) {
                        adj[p][k].reach.push(s);
                    }
                }
            }
        }
        if !stack.contains(&p) {
            stack.push(p);
        }
        let n = adj[p].len();
        for k in 0..n {
            let to = adj[p][k].to;
            if !stack.contains(&to) && adj[p][k].walk_back {
                visit(adj, to, Some(p), stack);
            }
        }
    }
    for root in 0..n {
        let mut stack = Vec::new();
        visit(&mut adj, root, None, &mut stack);
    }
    adj
}

/// Whether passenger `x` keeps timetable bus `bus` at its stop (Omsi.exe 0x7d9e8b): on the
/// way out of it (`Some(None)`, at whatever stop), or walking up to its doors from stop `s`
/// (`Some(Some(s))`: only while the bus serves that stop). Anybody else, not - but for
/// somebody hurrying up to it from along the street (`Late::holds`), for a few seconds.
pub fn holds_bus(x: &Pax, bus: BusId) -> Option<Option<i64>> {
    if x.bus != Some(bus) {
        return None;
    }
    match x.task {
        Task::InBusToExit if x.inside == Some(bus) => Some(None),
        // a wheelchair user crossing the ramp or lift into the bus: it waits for them
        // as it does for somebody on the way out
        Task::InBusToPlace
            if x.inside == Some(bus) && x.access_phase == AccessPhase::CrossingBoard =>
        {
            Some(None)
        }
        // (somebody late who has hurried for longer than a bus waits: not any more)
        Task::WalkingToBus => x.late.is_none_or(|l| l.holds()).then_some(x.stop),
        Task::ToBus | Task::WalkingToBusstop
            if x.inside.is_none() && x.late.is_some_and(|l| l.holds()) =>
        {
            Some(x.stop)
        }
        _ => None,
    }
}

/// sub_7f3a24: the distance with the height difference weighed by `w` (5 everywhere).
pub fn weighted_dist(a: Vec3, b: Vec3, w: f32) -> f32 {
    let d = a - b;
    Vec3::new(d.x, d.y, d.z * w).length()
}

impl Cabin {
    /// sub_72506c: the point of `list` nearest `p` (height weighed by 5). `level`: only
    /// points at most 2 m below `p` and not above it. `open`/`flags` (entries): a shut
    /// door (`PAX_Entry<i>_Open` below 0.5, 0x725161) counts only with a button
    /// (`{withbutton}`, 0x7251f5) - whether or not another door is open, as Omsi.exe: the
    /// people nearest a shut button door wait there and ask for it; `avoid`: a passenger
    /// buying a ticket skips `{noticketsale}` doors (0x7251c4). Nothing found: the first of
    /// the list, or the search again without `avoid` (0x725227), the doors' states still
    /// counting - a ticket buyer whose selling doors are all shut walks to the nearest open
    /// door that sells none.
    pub fn omsi_nearest(
        &self,
        p: Vec3,
        list: &[Option<usize>],
        avoid: bool,
        level: bool,
        flags: Option<&[(bool, bool)]>,
        open: Option<&[bool]>,
    ) -> Option<usize> {
        let pts = &self.graph.points;
        let mut best = 1e12f32;
        let mut found: Option<usize> = None;
        for (k, pt) in list.iter().enumerate() {
            let Some(pt) = *pt else { continue };
            let Some(q) = pts.get(pt) else { continue };
            if level && !(q.z <= p.z && p.z <= q.z + 2.0) {
                continue;
            }
            let d = weighted_dist(p, *q, 5.0);
            let shut_ok = match open {
                Some(o) if o.len() >= list.len() && !o[k] => {
                    flags.is_some_and(|f| f.get(k).is_some_and(|f| f.1))
                }
                _ => true,
            };
            if !shut_ok {
                continue;
            }
            if avoid && flags.is_some_and(|f| f.len() >= list.len() && f[k].0) {
                continue;
            }
            if d < best {
                best = d;
                found = Some(pt);
            }
        }
        if found.is_none() {
            if !(avoid && flags.is_some()) {
                // (a list narrowed to the sections somebody is in, #718: the first door of
                // theirs, not the first of the list - another section's, left out)
                if self.groups > 1 {
                    return list.iter().flatten().next().copied();
                }
                return list.first().copied().flatten();
            }
            return self.omsi_nearest(p, list, false, level, flags, open);
        }
        found
    }

    /// The entry to walk to with the launcher's `rear_door_boarding` (#4055), as
    /// `choose_entry` asks it: every door of `list` is worth walking to, open or shut - the
    /// nearest one wins wherever the passenger stands, and they wait there and ask for it
    /// (`PAX_Entry<n>_Req`), as neoOMSI's rear doors work. `avoid` (a passenger who still
    /// has to buy a ticket) still keeps them at a door that sells. `fallback`: they have
    /// waited long enough at a shut door, so only the open ones (and the buttons) count.
    pub fn entry_nearest(
        &self,
        p: Vec3,
        list: &[Option<usize>],
        avoid: bool,
        flags: &[(bool, bool)],
        open: &[bool],
        fallback: bool,
    ) -> Option<usize> {
        let has_ticket_door = avoid
            && list
                .iter()
                .enumerate()
                .any(|(k, pt)| pt.is_some() && flags.get(k).is_some_and(|f| !f.0));
        let search_list: Vec<_> = if has_ticket_door {
            list.iter()
                .enumerate()
                .map(|(k, pt)| {
                    if flags.get(k).is_some_and(|f| f.0) {
                        None
                    } else {
                        *pt
                    }
                })
                .collect()
        } else {
            list.to_vec()
        };
        let first = if fallback {
            // (Omsi.exe counts a shut button door whether or not another is open; the way
            // back after the wait is to an open one, so the buttons count only while every
            // door of the list is shut)
            let any_open = search_list
                .iter()
                .enumerate()
                .any(|(k, pt)| pt.is_some() && open.get(k).copied().unwrap_or(false));
            let flags: Vec<_> = flags.iter().map(|f| (f.0, f.1 && !any_open)).collect();
            self.omsi_nearest(p, &search_list, avoid, false, Some(&flags), Some(open))
        } else {
            self.omsi_nearest(p, &search_list, avoid, false, Some(flags), None)
        };
        // A filtered list can begin with a door on the opposite side (None): with every
        // matching door still shut, `omsi_nearest`'s rigid-bus fallback returns the first
        // slot. The search again without the open mask keeps the ticket-sale filter and the
        // nearest platform-facing door.
        first.or_else(|| self.omsi_nearest(p, &search_list, avoid, false, Some(flags), None))
    }

    /// The validator nearest `p` (bus frame, the height weighed as in `omsi_nearest`): the
    /// one a passenger who came in there stamps at. The first of equally near ones; in a
    /// cabin of sections nobody walks between, one in the sections of `p`'s nearest point.
    pub fn nearest_stamper(&self, p: Vec3) -> Option<usize> {
        let at = |s: &(Option<usize>, Vec3)| {
            s.0.and_then(|k| self.graph.points.get(k).copied())
                .unwrap_or(s.1)
        };
        let d = |k: usize| weighted_dist(p, at(&self.stampers[k]), 5.0);
        let group =
            self.group_at(self.omsi_nearest(p, &self.all_points(), false, false, None, None));
        (0..self.stampers.len())
            .filter(|&k| self.groups <= 1 || self.group_at(self.stampers[k].0) == group)
            .min_by(|&a, &b| d(a).total_cmp(&d(b)))
    }

    /// The group of sections path point `p` lies in (see `groups`).
    pub fn group_at(&self, p: Option<usize>) -> Option<usize> {
        p.and_then(|q| self.point_group.get(q).copied())
    }

    /// The points of `list` in group `g`, the others left out (None): where a trailer hangs
    /// on that nobody walks into from the bus (#718), a passenger keeps to the sections they
    /// are in - the doors and devices of the others are out of reach. One group: `list`.
    pub fn in_group(&self, list: Vec<Option<usize>>, g: Option<usize>) -> Vec<Option<usize>> {
        match g {
            Some(g) if self.groups > 1 => list
                .into_iter()
                .map(|p| p.filter(|&q| self.point_group.get(q) == Some(&g)))
                .collect(),
            _ => list,
        }
    }

    /// sub_723fac: the next point from `from` towards `to` and the link taken.
    pub fn route_next(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let links = self.routes.get(from)?;
        links
            .iter()
            .find(|l| l.reach.contains(&to))
            .map(|l| (l.to, l.link))
    }

    /// The path points of the entries / exits, in order.
    pub fn entry_points(&self) -> Vec<Option<usize>> {
        self.entries.iter().map(|e| e.point).collect()
    }
    pub fn exit_points(&self) -> Vec<Option<usize>> {
        self.exits.iter().map(|e| e.point).collect()
    }
    /// ({noticketsale}, {withbutton}) of each entry.
    pub fn entry_flags(&self) -> Vec<(bool, bool)> {
        self.entries.iter().map(|e| (!e.sells, e.button)).collect()
    }
}

/// A heading difference wrapped to -pi .. pi (sub_7f3780).
pub fn wrap(a: f64) -> f64 {
    let mut a = a;
    let pi = std::f64::consts::PI;
    while a > pi {
        a -= 2.0 * pi;
    }
    while a < -pi {
        a += 2.0 * pi;
    }
    a
}

/// The heading (radians, clockwise from forward) of a direction in the plane.
pub fn yaw_of(d: DVec2) -> f64 {
    d.x.atan2(d.y)
}

#[cfg(test)]
mod tests;
