//! The timetable's state at run time (`ScheduleSim`): the day's departures, which of them are
//! due, queued, waiting for their tiles or on the road, the tours' vehicles, the routes on
//! the lanes and the departure boards. It decides which trip leaves when and with which
//! vehicle, and where on its route the bus is; omsi-app's `schedule` puts the buses on the
//! road with it (their vehicles uploaded, spawned, turned round) and hands it the map
//! through [`TimetableWorld`].

mod begin;
mod boards;
mod choice;
mod dispatch;
mod due;
mod hand_over;
mod load;
mod place;
mod route;
mod take_on;
mod tours;
pub mod transit;
mod transit_job;

pub use tours::{TourPlan, TourPlanTrip};

use super::*;
use crate::VehicleType;
use crate::ai_traffic::TrafficSim;
use omsi_timetable::TimetableData;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use begin::{Begins, begins, stops_ahead};
pub use boards::AiBusRow;
pub use choice::{depot_file, pool_depot};
pub use dispatch::{TOUR_ENTRY_LANES, tour_entry};
pub use hand_over::GivenTrip;
pub use place::Placing;
pub use take_on::{TourWay, drive_up_at, tour_way};
pub use transit_job::TransitJob;

/// What the timetable needs of the loaded map: its folders, the AI lists, the tiles, the
/// date and the places of the stops. The world snapshot (`crate::world_data::WorldData`)
/// gives it.
pub trait TimetableWorld {
    /// Maps without an explicit policy keep the last line and destination.
    fn layover_service_trip(&self) -> bool {
        false
    }
    /// The game's folder.
    fn root(&self) -> &Path;
    /// The map's folder.
    fn map_dir(&self) -> &Path;
    /// The chrono folders in force on the map's date.
    fn chrono_dirs(&self) -> Vec<PathBuf>;
    /// The map's `ailists.cfg`.
    fn ailists(&self) -> &omsi_map::AiLists;
    /// The tiles of `global.cfg` in the order the timetable's tile indices count them.
    fn raw_tiles(&self) -> Vec<(i32, i32)>;
    /// The map has tile `key` (listed in global.cfg, and its file exists).
    fn has_tile(&self, key: (i32, i32)) -> bool;
    /// The map's date (yyyymmdd).
    fn date(&self) -> i32;
    /// The roads closed for works on that date.
    fn road_closures(&self) -> crate::road_closures::RoadClosures {
        Default::default()
    }
    /// World position and rotation of every loaded map object by id.
    fn object_positions(&self) -> &crate::world_data::ObjectPlaces;
    /// The side stop object `id`'s platform lies on: 0 = right, 1 = the other, 2 = both.
    fn stop_side(&self, id: i64) -> f32;
}

struct Departure {
    /// Seconds since midnight.
    time: f64,
    trip: usize,
    /// The trip's profile the tour runs it with (`[addtrip]`).
    profile: usize,
    line: String,
    ai_group: String,
    tour: String,
    /// The tour's validity mask (bits 0-6 Monday..Sunday, 7 public holiday, 8 school
    /// holidays, 9 school days): every tour's departures are kept, and which run is decided
    /// by the day (`Schedule::runs`), so a session carries on past midnight.
    mask: i32,
    spawned: bool,
    /// A plugin's one-off extra bus: once it has run it is never re-spawned on a new day
    /// or after a clock restart, and its index never joins a tour's regular departures.
    one_off: bool,
    /// A night tour's trip after 24:00 as the day after the tour began sees it: at its time
    /// less a day (24:30 = 00:30), run when yesterday's mask has the tour (`runs`). The
    /// trip's own departure (24:30) is tonight's, reached by the tour's bus before midnight.
    yesterday: bool,
}

/// What became of a departure that was due.
pub enum Placed {
    Spawned,
    /// The tour's bus stands where its trip ended until it is time to drive up to the next
    /// trip's first stop (`ScheduleSim::tour_held`).
    Early,
    /// The part of the route the bus is on now is not loaded: try again later.
    Wait,
    /// Nothing to do any more (the trip is over, or has no route or no vehicle).
    Drop,
    /// A car stands where the bus would appear: try again at the next call.
    Busy,
}

/// A scheduled bus whose route stops short of a tile that has not brought its lanes yet: the
/// route is carried on as the tiles come.
struct RunningTrip {
    car: u64,
    steps: Vec<Step>,
    /// The first step its route does not have yet.
    next: usize,
    /// The trip's stations with their departure times, and which of them the bus stops at
    /// already or has passed.
    stations: Vec<(i64, f64)>,
    served: Vec<bool>,
    /// Authored track entry of each type-1 station, retained while tiles stream in.
    station_steps: Vec<Option<usize>>,
}

/// How long before a trip is due at a stop the people for it begin to turn up there (s).
pub const PAX_SPAWN_AHEAD: f64 = 15.0 * 60.0;

/// How long after a trip was due at a stop it may still bring people there (s): Omsi.exe
/// keeps a late trip up to 40 minutes (see [`pax_share`]), unless its bus has passed the stop
/// already (0x61a068, [`TourBuses`]).
pub const PAX_LATE_WAIT: f64 = 40.0 * 60.0;

/// How much of a stop's number of waiting people a trip due there `ahead` seconds from now
/// asks for (a late trip: `ahead` < 0). Omsi.exe's station manager (0x61a068) gives each
/// trip of the stop's timetable two straight lines through 0x7f07b4 and keeps the lower,
/// in 0..1: nothing a quarter of an hour ahead, rising to all of it 4 minutes ahead, all of
/// it until 20 minutes late, nothing again 40 minutes late. 0x61bf94 then takes the stop's
/// number times the sum of its trips' shares, at most 1 - so the people turn up bit by bit
/// as the bus draws near instead of all of them the moment a trip is a quarter hour off.
pub fn pax_share(ahead: f64) -> f32 {
    let rising = (15.0 * 60.0 - ahead) / ((15.0 - 4.0) * 60.0);
    let falling = (ahead + 40.0 * 60.0) / ((40.0 - 20.0) * 60.0);
    rising.min(falling).clamp(0.0, 1.0) as f32
}

pub(crate) fn pax_turn_up_for(due: f64, tod: f64) -> bool {
    due >= tod - PAX_LATE_WAIT && pax_share(due - tod) > 0.0
}

/// The trips due at the stops about now ([`ScheduleSim::due_trips`]): per bus stop the
/// destinations of those trips and their calls there, each with its [`pax_share`]; and where
/// the tours' buses are, which takes the calls they have passed off again. Reads as the map
/// of destinations.
#[derive(Debug, Clone, Default)]
pub struct DueTrips {
    pub dests: HashMap<i64, HashSet<Arc<str>>>,
    pub visits: HashMap<i64, Vec<DueVisit>>,
    /// Kept up to date every frame (`ScheduleSim::tour_buses`); the rest once a game minute.
    pub buses: TourBuses,
}

/// A trip's call at a stop that brings people there: Omsi.exe's entry of the stop's trip list
/// (0x61a068, 0x14 bytes: line, tour, the trip's entry in the tour, the station in the trip,
/// the time).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DueVisit {
    /// The bus that drives the trip: its tour's ([`tour_key_of`]), or the player's.
    pub tour: u64,
    /// The trip's departure: a later trip of the same tour has a higher one.
    pub departure: usize,
    /// The stop's place among the trip's stations.
    pub station: usize,
    /// How much of the stop's people it asks for ([`pax_share`]).
    pub share: f32,
}

/// Where each tour's bus is (by [`DueVisit::tour`]): the departure it runs and how many of that
/// trip's stations lie behind it, that is the index of the station it is making for or stands
/// at. Omsi.exe's vehicle keeps both (+0x668 its entry in the tour, counted on at the trip's
/// last stop; +0x680 the next station, counted on once the bus has stood within 60 m of it and
/// left that again, 0x7d5124).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TourBuses(pub HashMap<u64, (usize, usize)>);

impl TourBuses {
    /// The bus of the tour has driven on from the call: it is on a later trip of its tour, or
    /// has left the station behind (0x61a068 compares the trip entry, then the station, of
    /// the vehicle +0x668/+0x680 with the call's). A tour whose bus is not on the road keeps
    /// its calls, as Omsi.exe's whose vehicle it does not find.
    pub fn passed(&self, v: &DueVisit) -> bool {
        self.0.get(&v.tour).is_some_and(|&(dep, next)| {
            dep > v.departure || (dep == v.departure && v.station < next)
        })
    }

    /// The tour's bus is on `departure` with `next` of its stations ahead: kept when another
    /// bus of the tour is further on (a bus let go at the end of its trip and the one that
    /// took the next on).
    pub fn insert(&mut self, tour: u64, departure: usize, next: usize) {
        let e = self.0.entry(tour).or_insert((departure, next));
        if (departure, next) > *e {
            *e = (departure, next);
        }
    }
}

impl DueTrips {
    /// The part of stop `id`'s number of people its trips ask for now (0..1): the sum of the
    /// shares of the calls whose bus has not passed it yet, at most all of them (0x61bf94).
    pub fn share_of(&self, id: i64) -> f32 {
        self.visits
            .get(&id)
            .map(|v| {
                v.iter()
                    .filter(|v| !self.buses.passed(v))
                    .map(|v| v.share)
                    .sum::<f32>()
            })
            .unwrap_or(0.0)
            .min(1.0)
    }
}

impl std::ops::Deref for DueTrips {
    type Target = HashMap<i64, HashSet<Arc<str>>>;
    fn deref(&self) -> &Self::Target {
        &self.dests
    }
}

impl From<HashMap<i64, HashSet<Arc<str>>>> for DueTrips {
    fn from(dests: HashMap<i64, HashSet<Arc<str>>>) -> Self {
        DueTrips {
            dests,
            ..Default::default()
        }
    }
}

/// How far from a route a bus stop may stand when the route is only a part of the trip (a
/// stop of the missing part would otherwise be put on the nearest point of this one).
const STOP_REACH: f64 = 25.0;

/// The vehicle a departure is driven with. A tour keeps its bus all day, as in OMSI: the
/// choice comes from the tour, not from the order the departures happen to spawn in, so the
/// timetable knows which vehicles its next minutes need before they are due.
pub struct Choice {
    pub ty: Arc<VehicleType>,
    pub number: Option<(String, String)>,
    pub hof: Option<Arc<omsi_vehicle::Hof>>,
    pub scheme: Option<usize>,
    /// A `.zug` train: its cars, the first one being `ty`.
    pub train: Option<Vec<(Arc<VehicleType>, bool)>>,
}

/// A train's cars: (car type, reversed), the first car leads.
pub type TrainCars = Vec<(Arc<VehicleType>, bool)>;

/// A depot's vehicle: its type, its fleet from the ailists, its depot file.
pub type DepotVehicle = (
    Arc<VehicleType>,
    Vec<omsi_map::DepotEntry>,
    Option<Arc<omsi_vehicle::Hof>>,
);

pub struct ScheduleSim {
    pub data: TimetableData,
    /// The bus the player drives, while they drive one: a depot bus of the same vehicle file
    /// never takes its fleet number, plate or paint (#3477, see [`player_entry`]).
    pub player_bus: Option<crate::livery::PlayerLivery>,
    departures: Vec<Departure>,
    /// Depot vehicles per AI group: (type, its fleet from the ailists, depot file).
    depots: HashMap<String, Vec<DepotVehicle>>,
    tile_coords: Vec<(i32, i32)>,
    /// The roads closed for works, and the stops nobody calls at (the closure's name).
    pub(super) closures: crate::road_closures::RoadClosures,
    pub(super) closed_stops: std::collections::HashMap<i64, String>,
    /// Trains per AI group: list of (car type, reversed), first car leads.
    trains: HashMap<String, Vec<TrainCars>>,
    /// Plain `[aigroup_2]` vehicle pools, loaded the first time a trip asks for one
    /// (the Tegel approaches are flown by the group's own aircraft, not by depot buses).
    pools: HashMap<String, Vec<Arc<VehicleType>>>,
    /// Per vehicle folder and depot name of the group (lower case, empty for none): the depot
    /// file a plain `[aigroup_2]` vehicle or `.zug` runs with (see [`ScheduleSim::pool_hof`]),
    /// looked up the first time such a vehicle is chosen.
    pool_hofs: HashMap<(PathBuf, String), Option<Arc<omsi_vehicle::Hof>>>,
    /// Departures that are due but not on the road yet. Putting twenty minutes of a Berlin
    /// timetable on the map at once costs several seconds in one frame, so they are spawned
    /// a few at a time.
    pending: std::collections::VecDeque<usize>,
    /// Per departure: the previous departure of the same tour (its bus is the same one).
    tour_prev: Vec<Option<usize>>,
    /// Due departures whose bus would be on a part of its route that is not loaded: tried
    /// again when tiles bring lanes and as time moves the bus on.
    waiting: Vec<usize>,
    /// Buses on the road whose route is still to be carried on.
    running: Vec<RunningTrip>,
    /// `Traffic::lanes_generation` when the waiting departures and the running routes were
    /// last looked at, and the time of day of the last retry.
    seen_generation: u64,
    last_retry: f64,
    /// The time of the last look for due departures (`queue_due`).
    last_queued: f64,
    /// The departure each timetable bus on the road runs (by car id): a bus the traffic took
    /// off with its unloaded tile goes back to `waiting` and returns with the tiles, at the
    /// place its timetable puts it then.
    car_departure: HashMap<u64, usize>,
    /// Waiting departures whose vehicle is timed to reach loaded lanes at this time of day:
    /// they are tried again then, so that a plane coming in over tiles nobody loads appears
    /// where its path enters the loaded ones, not up to half a minute later in mid-air.
    retry_at: HashMap<usize, f64>,
    /// Per trip and profile: when its bus is at its stations.
    times: Vec<Vec<TripTimes>>,
    /// Per bus stop (map object id): the trips that call there, as (trip, station index).
    visits: HashMap<i64, Vec<(usize, usize)>>,
    /// Per trip: today's departures that run it.
    trip_departures: Vec<Vec<usize>>,
    /// When the departure boards were last made (time of day).
    boards_made: f64,
    /// The tour the player drives (line, tour): the timetable does not run it as well.
    player_tour: Option<(String, String)>,
    /// With a single trip picked: the departure (s of the day) of that trip; the rest of
    /// the tour stays the AI's.
    player_departure: Option<f64>,
    player_twins: HashSet<usize>,
    /// OMSI 2's "Driving as Amplifyer": the player's bus is an extra one, and the timetable's
    /// own bus of the tour runs too ([`ScheduleSim::set_extra_bus`]).
    extra_bus: bool,
    /// The departures players drive though their tour does not run today, with no twin: they
    /// bring people to the stops as the day's own do.
    off_day_driven: HashSet<usize>,
    /// A player tour was just taken over: its buses already on the road go at the next tick.
    purge_player_tour: bool,
    /// LAN play (host): how far the other players' buses have got on their tours
    /// ([`ScheduleSim::lan_bus_left`]).
    lan_progress: TourBuses,
    /// LAN play (host): the tours the other players drive (line, tour; lower case), left to
    /// them like our own.
    lan_tours: HashSet<(String, String)>,
    /// Time of today's timetable at the last tick (s).
    last_tod: f64,
    /// The lines the date's chrono folders take off the timetable, with the folder that does
    /// it: why a duty on such a line cannot be driven.
    deactivated: Vec<(String, PathBuf)>,
    /// Departures queued while the map loads: their buses may appear in view.
    startup: std::collections::HashSet<usize>,
    /// Layover departures whose stand was taken, with when they try for it again (they
    /// come at their departure time at the latest).
    later_layover: HashMap<usize, f64>,
    /// Per departure: the next departure of the same tour (its bus takes it on).
    tour_next: Vec<Option<usize>>,
    /// Departures due while their tour's bus is still on its previous trip: that bus takes
    /// them on when it gets there, as in OMSI a tour keeps its bus from trip to trip.
    awaiting: std::collections::HashSet<usize>,
    /// Tour buses standing where they set down, by car id, with when they drive up to the
    /// first stop of their next trip.
    tour_hold: HashMap<u64, f64>,
    layover_service_trip: bool,
    /// The clock was set (`restart`): the next tick puts the buses out as a start does.
    restarted: bool,
    /// The map's holidays, for the day's tours.
    calendar: omsi_map::Calendar,
    /// The date (yyyymmdd) the departures are for, and the mask bits it selects (day,
    /// school); `set_day` moves them on at midnight.
    day: i32,
    day_bits: (i32, i32),
    /// The day bits of the day before (`yesterday_bits`): whose night tours run on today.
    yesterday_bits: (i32, i32),
    /// Per departure: for a night trip of yesterday's tour (`Departure::yesterday`), the
    /// same trip as tonight's (24:30), and the other way round.
    night_twin: Vec<Option<usize>>,
    /// Where today's midnight lies on the traffic's clock (`Traffic::day_time` counts on past
    /// 24:00): a departure leaves at `day_base + time` (`dep_time`), and the date moves on
    /// when the clock passes the next midnight.
    day_base: f64,
    /// The current date (its time of day is not used).
    date_clock: crate::SimClock,
    /// The map's `car_use/*.ocu`: which vehicles serve which line's tours.
    car_use: Vec<omsi_timetable::CarUse>,
    /// Per tour (`tour_key_of`): the depot vehicle (index in its group) and fleet number
    /// it runs with today - from `car_use`, else drawn the first time the tour is due. A
    /// number is given to one tour only (`used_numbers`), as in OMSI:
    /// hashing each tour to a number put the same fleet number on two buses at once.
    tour_vehicle: HashMap<u64, (usize, usize)>,
    used_numbers: HashSet<(String, String)>,
    /// Mixed into the draw of a tour's vehicle, so that a tour gets another of its depot's
    /// buses from session to session, as in OMSI (the session's seed; a LAN game's shared
    /// one, `set_lan_seed`). Hashing the tour alone sent the same bus out on it every time
    /// (#2250). 0 (tests, tools): always the same.
    pub vehicle_seed: u64,
    /// Trips made from transport routes whose track is not found yet (lower-case names): their
    /// departures wait for it.
    transit_unrouted: HashSet<String>,
}

/// A tour's bus waits at the end of a trip for the next one of its tour when that leaves
/// within this many seconds; for a longer break it goes (and a bus comes back for it). A
/// tour's bus missing on its layover (the map just loaded) stands at the next trip's
/// first stop as long before it (#2593).
const TOUR_LAYOVER_MAX: f64 = 30.0 * 60.0;

/// A tour's bus whose next trip begins at a stop further on drives up at this speed (m/s)
/// and comes there this long (s) before its departure.
const DRIVE_UP_SPEED: f32 = 5.0;
const DRIVE_UP_AHEAD: f64 = 60.0;

/// A layover bus whose stand was taken tries for it again after this many seconds.
const STAND_RETRY: f64 = 20.0;

/// How far ahead (s) the departure displays look.
const BOARD_AHEAD: f64 = 2.0 * 3600.0;

/// Most departures a page gets for a stop (`omsi.getDepartures`).
const MAX_PAGE_DEPARTURES: usize = 20;
