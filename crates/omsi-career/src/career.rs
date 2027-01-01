//! The driver's personnel file: what OMSI keeps about a career across duties.
//!
//! OMSI's `.odr` holds the counters its personnel dialog shows: bus stops served (and how
//! many of those too early or too late), hectometres driven, crashes, hurt pedestrians and
//! abscondings, tickets sold with the takings, and three ratings (driving, passenger
//! comfort, ticket selling). This module collects the same things over a session and
//! merges them into the file, rated as OMSI rates them (see `omsi_content::Driver`'s
//! `[rating]`): a stop is late when the bus arrived more than 180 s after its time, early
//! when it left more than 120 s before; driving is 100 (1 − P), where every jolt (when
//! passengers are aboard), pedal see-saw or crash moves P a part of the way to 1 and the
//! kilometres driven wear it down.

use crate::journey::TripSummary;
use crate::score::Tally;
use glam::DVec3;
use omsi_content::Driver;
use omsi_sim::VehicleInstance;
use omsi_sim::vehicle::Used;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Jolts: smoothed acceleration across over 3 m/s² or along over 5 m/s² weighing 0.1, at
/// most one a second; openOMSI only registers them with passengers aboard (#3898).
const HARSH_ACROSS: f32 = 3.0;
const HARSH_ALONG: f32 = 5.0;
const JOLT_WEIGHT: f64 = 0.1;
/// More than four changes between throttle and brake (either over 0.2) within four seconds.
const SEESAW_WEIGHT: f64 = 0.05;
/// Blows closer together than this (s) are one collision in a trip's report: a bus scraping
/// along a wall reports one every frame.
const SAME_COLLISION: f64 = 2.0;
/// Kilometres that wear the penalty down by one (P −= km / 30).
const PENALTY_KM: f64 = 30.0;
/// A stop's arrival later than this (s) is late, its departure earlier than minus that early.
pub const LATE_ARRIVAL: f64 = 180.0;
pub const EARLY_DEPARTURE: f64 = -120.0;

pub struct Career {
    pub driver: Option<Driver>,
    pub path: Option<PathBuf>,
    /// Metres driven this session.
    pub metres: f64,
    /// Bus stops served, of those too early, of those too late.
    pub stops: [i32; 3],
    /// Crashes, hurt pedestrians, abscondings, of those heavy.
    pub crashes: [i32; 4],
    /// Tickets sold and the takings.
    pub tickets: (i32, f64),
    /// Harsh accelerations (only registered with passengers aboard, #3898).
    pub harsh: i32,
    /// Things found in the bus and handed in, or given back to their owners.
    pub lost_found: i32,
    pub speed_cameras: i32,
    /// Seconds driven with a door open.
    pub door_seconds: f32,
    /// Passengers that reached the cash desk, and those the driver served.
    pub boarded: i32,
    pub served: i32,
    /// OMSI's rating counters this session (see `Humans`): stepped in, of those without
    /// a complaint; tickets asked for and the points for them.
    pub stepped_in: i32,
    pub content: i32,
    pub ticket_requests: i32,
    pub ticket_points: i32,
    /// What a trip's report counts beyond the above (`tally`).
    counted: Tally,
    last_blow: Option<f64>,
    /// The driving penalty P (0..1), carried on from the personnel file.
    pub penalty: f64,
    /// When the pedals changed between throttle and brake lately (seconds of the session),
    /// and which was last (1 throttle, −1 brake).
    seesaw: std::collections::VecDeque<f64>,
    pedal: i8,
    last_pos: Option<DVec3>,
    last_used: Used,
    last_v: f32,
    eco: crate::eco::Watch,
    last_heading: f64,
    /// The accelerations along and across, smoothed over a fixed time (not per frame).
    smooth: (f32, f32),
    /// Cool-down so one bad brake counts once, not once per frame.
    harsh_cool: f32,
    /// Hardest acceleration seen (m/s²), for tuning and for the run report.
    pub worst_accel: f32,
    /// Seconds of simulation this session.
    pub seconds: f64,
    /// What `save` has already put into the personnel file.
    written: Written,
    /// The jolts since the last `take_jolts`.
    jolts: Vec<Jolt>,
    /// The duty's trip being driven, rated on its own.
    trip: Option<TripRun>,
    /// Metres driven in each bus (manufacturer and type, as the personnel file's
    /// `[perbusinfo]` names it) that `save` has not put into the file yet.
    bus_metres: Vec<(String, f64)>,
    /// The trips finished, each with its run, as `write_session` writes them.
    trips: Vec<(u64, serde_json::Value)>,
    /// The session's file, chosen at its first write: a later one replaces it.
    session_file: Option<PathBuf>,
    /// A trip ended since that file was written.
    pub trip_unsaved: bool,
    /// Writing it failed: the next autosave tries again.
    unwritten: Arc<AtomicBool>,
    taken_over: TakenOver,
}

/// A jolt as it happened (Lua plugins' `jolt` event): the smoothed accelerations along and
/// across the bus (m/s², signed), its speed (km/h, forwards or backwards) and the people
/// riding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jolt {
    pub along: f32,
    pub across: f32,
    pub speed_kmh: f32,
    pub riders: usize,
}

/// The trip of the duty being rated (Lua plugins' `trip_done` event): from where its
/// ratings count, and once its end was told, from where the next trip's do.
struct TripRun {
    /// The duty's run of the trip (`PlayerDuty::trip_run`).
    run: u64,
    from: RatingStart,
    /// Its end was told (`trip_ended`): the next trip counts from then - the people boarding
    /// at its first stop before the duty goes on to it are its own. None again when a page
    /// reopens the trip.
    next: Option<RatingStart>,
}

/// Where ratings count from: a driving penalty of their own (from 0, moved as the
/// session's is) and the counters then.
#[derive(Clone, Copy)]
struct RatingStart {
    penalty: f64,
    tally: Tally,
}

/// The counters of this session already written into the personnel file: a second save
/// (F9, then the end of the run) adds only what happened since, and it starts from the file
/// as it is then, so that another game driving under the same name keeps its part.
#[derive(Default, Clone, Copy)]
struct Written {
    metres: f64,
    stops: [i32; 3],
    crashes: [i32; 4],
    tickets: (i32, f64),
    counters: [i32; 4],
    speed_cameras: i32,
}

/// What the run's counters stood at when this driver took over: the driver before has it in
/// a session of their own (`write_session`).
#[derive(Default, Clone, Copy)]
struct TakenOver {
    seconds: f64,
    tickets: (i32, f64),
    boarded: i32,
    served: i32,
    tally: Tally,
}

impl Default for Career {
    fn default() -> Self {
        Career {
            driver: None,
            path: None,
            metres: 0.0,
            stops: [0; 3],
            crashes: [0; 4],
            tickets: (0, 0.0),
            harsh: 0,
            door_seconds: 0.0,
            boarded: 0,
            served: 0,
            stepped_in: 0,
            content: 0,
            ticket_requests: 0,
            ticket_points: 0,
            lost_found: 0,
            speed_cameras: 0,
            counted: Tally::default(),
            last_blow: None,
            penalty: 0.0,
            seesaw: Default::default(),
            pedal: 0,
            last_pos: None,
            last_used: Used::default(),
            last_v: 0.0,
            eco: Default::default(),
            last_heading: 0.0,
            smooth: (0.0, 0.0),
            harsh_cool: 0.0,
            worst_accel: 0.0,
            seconds: 0.0,
            written: Written::default(),
            jolts: Vec::new(),
            trip: None,
            bus_metres: Vec::new(),
            trips: Vec::new(),
            session_file: None,
            trip_unsaved: false,
            unwritten: Default::default(),
            taken_over: TakenOver::default(),
        }
    }
}

impl Career {
    /// Load the driver whose file this is; a missing file starts a new career.
    pub fn load(root: &Path, rel: &str) -> Career {
        // an absolute path is used as it is; a relative one is written into the content
        // folder (the original installation is only read: its copy is where a driver that
        // has not played openOMSI yet starts from)
        let given = Path::new(rel);
        let (path, read) = if given.is_absolute() {
            (given.to_path_buf(), given.to_path_buf())
        } else {
            let own = omsi_cfg::content_dir()
                .map(|c| c.join(rel))
                .unwrap_or_else(|| omsi_cfg::resolve_path(root, rel));
            let read = if own.exists() {
                own.clone()
            } else {
                omsi_cfg::resolve_path(root, rel)
            };
            (own, read)
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let driver = match Driver::load(&read) {
            Ok(d) => {
                log::info!(
                    "driver {}: {} bus stops ({} early, {} late), {:.0} km, {} crashes, {:.0} tickets",
                    d.name,
                    d.bus_stops[0],
                    d.bus_stops[1],
                    d.bus_stops[2],
                    d.hektom / 10.0,
                    d.crashes[0],
                    d.tickets[0]
                );
                Some(d)
            }
            Err(e) => {
                log::info!("new personnel file {} ({e})", path.display());
                None
            }
        };
        let penalty = driver
            .as_ref()
            .map(|d| d.rating[0].clamp(0.0, 1.0))
            .unwrap_or(0.0);
        Career {
            driver,
            path: Some(path),
            penalty,
            ..Default::default()
        }
    }

    /// `metres` driven in the bus of this `[friendlyname]` (a bus without one is not counted).
    fn bus_step(&mut self, manufacturer: &str, type_name: &str, metres: f64) {
        if manufacturer.is_empty() && type_name.is_empty() {
            return;
        }
        let is = |k: &str| {
            k.len() == manufacturer.len() + 1 + type_name.len()
                && k.starts_with(manufacturer)
                && k.ends_with(type_name)
        };
        match self.bus_metres.iter_mut().find(|(k, _)| is(k)) {
            Some((_, m)) => *m += metres,
            None => self
                .bus_metres
                .push((format!("{manufacturer} {type_name}"), metres)),
        }
    }

    /// `used` is the bus's own count: a jump in it is another bus, not a consumption.
    fn count_used(&mut self, used: Used) {
        let last = std::mem::replace(&mut self.last_used, used);
        let (litres, kwh) = (used.litres - last.litres, used.kwh - last.kwh);
        if (0.0..1.0).contains(&litres) && kwh.abs() < 1.0 {
            self.counted.fuel_litres += litres;
            self.counted.energy_kwh += kwh;
        }
    }

    /// One simulation frame of the player's bus.
    pub fn tick(&mut self, dt: f32, bus: &VehicleInstance, riders: usize) {
        self.seconds += dt as f64;
        let v = bus.physics.velocity_kmh() / 3.6;
        // (a jump no driving could make - the admin's teleport, the workshop, a host moving
        // the bus off an occupied spawn - is not distance driven)
        let mut step_km = 0.0;
        if let Some(p) = self.last_pos {
            let step = (bus.position - p).length();
            if step <= (v.abs() * dt) as f64 * 2.0 + 2.0 {
                self.metres += step;
                self.counted.metres += step;
                step_km = step / 1000.0;
                if riders > 0 {
                    self.counted.ridden_metres += step;
                }
                self.bus_step(&bus.ty.def.manufacturer, &bus.ty.def.type_name, step);
            }
        }
        self.last_pos = Some(bus.position);
        self.count_used(bus.used());
        let raw_along = (v - self.last_v) / dt.max(1e-3);
        self.last_v = v;
        // lateral acceleration from how fast the bus is turning
        let mut dh = bus.heading - self.last_heading;
        self.last_heading = bus.heading;
        while dh > 180.0 {
            dh -= 360.0;
        }
        while dh < -180.0 {
            dh += 360.0;
        }
        let raw_across = v * (dh.to_radians() / dt.max(1e-3) as f64) as f32;
        // OMSI weighs the accelerations by the speed up to 1 m/s (standing, the body's
        // rocking is nothing) and smooths them (α = min(10 dt, 0.5))
        let weight = v.abs().min(1.0);
        let k = (10.0 * dt).min(0.5);
        self.smooth.0 += (raw_along * weight - self.smooth.0) * k;
        self.smooth.1 += (raw_across * weight - self.smooth.1) * k;
        let (along, across) = self.smooth;
        if v.abs() > 1.0 {
            self.worst_accel = self.worst_accel.max(along.abs()).max(across.abs());
        }
        self.harsh_cool = (self.harsh_cool - dt).max(0.0);
        if !bus.blameless() {
            self.record_jolt(along, across, v, riders);
            let engine = bus.var("engine_on").is_some_and(|x| x > 0.5)
                || bus.var("engine_n").is_some_and(|n| n > 400.0);
            let forward = if v < 0.0 { -along } else { along };
            self.eco.step(dt, v, forward, engine, &mut self.counted);
        }
        // see-sawing between throttle and brake
        let c = bus.physics.controls;
        let pedal = if c.throttle > 0.2 {
            1
        } else if c.brake > 0.2 {
            -1
        } else {
            self.pedal
        };
        if pedal != self.pedal && self.pedal != 0 {
            self.seesaw.push_back(self.seconds);
        }
        self.pedal = pedal;
        while self.seesaw.front().is_some_and(|t| self.seconds - t > 4.0) {
            self.seesaw.pop_front();
        }
        if self.seesaw.len() > 4 {
            self.seesaw.clear();
            self.penalise(SEESAW_WEIGHT);
        }
        // the kilometres wear the penalty down
        self.penalty = worn(self.penalty, step_km);
        self.trip_penalties(|p| worn(p, step_km));
        // driving with a door open is the classic way to upset your passengers
        if v.abs() > 1.0
            && (0..8).any(|i| {
                let n = format!("door_{i}");
                bus.pantograph_var()
                    .is_none_or(|p| !p.eq_ignore_ascii_case(&n))
                    && bus.var(&n).unwrap_or(0.0) > 0.05
            })
        {
            self.door_seconds += dt;
            self.counted.door_seconds += dt as f64;
        }
    }

    /// An event of weight `w` moves the driving penalty that part of the way to 1.
    fn penalise(&mut self, w: f64) {
        self.penalty = penalised(self.penalty, w);
        self.trip_penalties(|p| penalised(p, w));
    }

    /// The trip's driving penalties (its own, and the next one's once its end was told)
    /// moved as `f` moves the session's.
    fn trip_penalties(&mut self, f: impl Fn(f64) -> f64) {
        if let Some(t) = self.trip.as_mut() {
            t.from.penalty = f(t.from.penalty);
            if let Some(n) = t.next.as_mut() {
                n.penalty = f(n.penalty);
            }
        }
    }

    /// Ratings counting from now.
    fn rating_start(&self) -> RatingStart {
        RatingStart {
            penalty: 0.0,
            tally: self.tally(),
        }
    }

    fn tally(&self) -> Tally {
        Tally {
            stepped_in: self.stepped_in,
            content: self.content,
            tickets_asked: self.ticket_requests,
            ticket_points: self.ticket_points,
            ..self.counted
        }
    }

    /// The riders the driving has upset this session.
    pub fn set_upset(&mut self, riders: i32) {
        self.counted.upset = riders;
    }

    /// The jolts since the last call.
    pub fn take_jolts(&mut self) -> Vec<Jolt> {
        std::mem::take(&mut self.jolts)
    }

    /// The duty's trip run `run` (`PlayerDuty::trip_run`) is driven: another run than the one
    /// rated so far is rated from the end of that one when it was told (see `TripRun::next`),
    /// else from now.
    pub fn trip_driven(&mut self, run: u64) {
        if self.trip.as_ref().is_some_and(|t| t.run == run) {
            return;
        }
        let from = self
            .trip
            .as_ref()
            .and_then(|t| t.next)
            .unwrap_or_else(|| self.rating_start());
        self.trip = Some(TripRun {
            run,
            from,
            next: None,
        });
    }

    /// A page reopened the trip of run `run` after its end was told: it goes on being rated
    /// from its start, and its end is told again.
    pub fn trip_reopened(&mut self, run: u64) {
        if let Some(t) = self.trip.as_mut().filter(|t| t.run == run) {
            t.next = None;
        }
    }

    /// No duty is driven: no trip is rated.
    pub fn no_trip(&mut self) {
        self.trip = None;
    }

    /// This career goes on from `other`'s, under another driver: the bus's motion as it
    /// was (else the first frame takes the speed it has for a jolt), the people's counters
    /// as they are (the people's own, of the session) and the trip being rated.
    pub fn go_on_from(&mut self, other: &mut Career) {
        self.last_pos = other.last_pos;
        self.last_used = other.last_used;
        self.last_v = other.last_v;
        self.last_heading = other.last_heading;
        self.smooth = other.smooth;
        self.harsh_cool = other.harsh_cool;
        self.pedal = other.pedal;
        self.seesaw = std::mem::take(&mut other.seesaw);
        self.tickets = other.tickets;
        self.boarded = other.boarded;
        self.served = other.served;
        self.stepped_in = other.stepped_in;
        self.content = other.content;
        self.ticket_requests = other.ticket_requests;
        self.ticket_points = other.ticket_points;
        self.counted = other.counted;
        // (in the other driver's file already: not again in this one's)
        self.written.tickets = other.tickets;
        self.written.counters = [
            other.content,
            other.ticket_requests,
            other.ticket_points,
            other.stepped_in,
        ];
        self.trip = other.trip.take();
        self.taken_over = TakenOver {
            seconds: other.seconds,
            tickets: other.tickets,
            boarded: other.boarded,
            served: other.served,
            tally: other.tally(),
        };
    }

    /// The trip run `run` ended: its driving, comfort and ticket selling (per cent, as the
    /// session's are rated), once - None for a run that was not being rated (one the bus
    /// was never driven on: a duty taken at a trip's last stop) or was told already (and not
    /// reopened since, `trip_reopened`).
    pub fn trip_ended(&mut self, run: u64) -> Option<[f64; 3]> {
        let now = self.rating_start();
        let t = self
            .trip
            .as_mut()
            .filter(|t| t.run == run && t.next.is_none())?;
        t.next = Some(now);
        let f = t.from;
        let d = now.tally.since(&f.tally);
        Some([
            100.0 * (1.0 - f.penalty.clamp(0.0, 1.0)),
            comfort_percent(d.content, d.stepped_in),
            ticket_percent(d.ticket_points, d.tickets_asked),
        ])
    }

    /// What was counted on the trip run `run`, once its end was told.
    pub fn trip_tally(&self, run: u64) -> Option<Tally> {
        let t = self.trip.as_ref().filter(|t| t.run == run)?;
        Some(t.next?.tally.since(&t.from.tally))
    }

    /// Keep the marks of the trip run `run` for the session's file, once: a trip reopened and
    /// ended again replaces its first end. None is kept of a trip the bus was not driven on.
    pub fn log_trip(&mut self, run: u64, line: &str, tour: &str, bus: &str, trip: &TripSummary) {
        if trip.tally.is_none() {
            return;
        }
        let score = trip.score();
        let [punctuality, smoothness, safety, passengers, tickets] = score.parts.map(|p| p.1);
        // (one ended a second time stays the trip it was)
        let before = self.trips.iter().find(|(r, _)| *r == run);
        let time = before.and_then(|(_, t)| t["time"].as_u64());
        let v = serde_json::json!({
            "time": time.unwrap_or_else(unix_now),
            "line": line,
            "tour": tour,
            "terminus": trip.terminus,
            "number": trip.number,
            "bus": bus,
            "metres": trip.km.unwrap_or(0.0) * 1000.0,
            "served": trip.served.0,
            "stops": trip.served.1,
            "total": score.total,
            "grade": score.grade.title(),
            "parts": {
                "punctuality": punctuality,
                "smoothness": smoothness,
                "safety": safety,
                "passengers": passengers,
                "tickets": tickets,
            },
        });
        self.trips.retain(|(r, _)| *r != run);
        self.trips.push((run, v));
        self.trip_unsaved = true;
    }

    /// A timetable stop the bus arrived at `arrival` seconds after its time and left
    /// `departure` seconds after its departure (the original, both
    /// rounded to whole seconds).
    pub fn stop_served(&mut self, arrival: f64, departure: f64) {
        self.stops[0] += 1;
        if departure.round() < EARLY_DEPARTURE {
            self.stops[1] += 1;
        }
        if arrival.round() > LATE_ARRIVAL {
            self.stops[2] += 1;
        }
    }

    /// A crash of `energy` joules at `speed` m/s: it weighs min(|v| / 5, 1) on the driving.
    pub fn crashed(&mut self, energy: f32, speed: f32) {
        self.crashes[0] += 1;
        if energy > 50_000.0 {
            self.crashes[3] += 1;
        }
        let weight = (speed.abs() / 5.0).min(1.0) as f64;
        self.penalise(weight);
        if self
            .last_blow
            .is_none_or(|t| self.seconds - t > SAME_COLLISION)
        {
            self.counted.collisions += 1;
            self.counted.collision_weight += weight;
        }
        self.last_blow = Some(self.seconds);
    }

    /// Pedestrians the bus knocked down.
    pub fn knocked_down(&mut self, people: i32) {
        self.crashes[1] += people;
        self.counted.hurt += people;
    }

    pub fn caught_by_speed_camera(&mut self) {
        self.speed_cameras = self.speed_cameras.saturating_add(1);
    }

    /// Check whether an acceleration qualifies as a jolt and apply the penalty (#3898).
    fn record_jolt(&mut self, along: f32, across: f32, speed_ms: f32, riders: usize) -> bool {
        if riders > 0
            && (along.abs() > HARSH_ALONG || across.abs() > HARSH_ACROSS)
            && self.harsh_cool <= 0.0
        {
            self.harsh_cool = 1.0;
            self.harsh += 1;
            self.penalise(JOLT_WEIGHT);
            let (a, c) = (along.abs() / HARSH_ALONG, across.abs() / HARSH_ACROSS);
            self.counted.roughness += a.max(c).min(2.0) as f64;
            let kind = if c > a {
                &mut self.counted.hard_cornering
            } else if along < 0.0 {
                &mut self.counted.hard_braking
            } else {
                &mut self.counted.hard_acceleration
            };
            *kind += 1;
            self.jolts.push(Jolt {
                along,
                across,
                speed_kmh: speed_ms.abs() * 3.6,
                riders,
            });
            if omsi_cfg::flags::OMSI_DEBUG_CAREER.is_set() {
                log::info!(
                    "jolt after {:.0} m: along {along:+.1} across {across:+.1} m/s2 at {:.0} km/h",
                    self.metres,
                    speed_ms * 3.6
                );
            }
            true
        } else {
            false
        }
    }

    /// What was counted over the session.
    pub fn counted(&self) -> &Tally {
        &self.counted
    }

    /// Per cent, as the personnel dialog shows it: 100 (1 − P).
    pub fn driving_rating(&self) -> f64 {
        100.0 * (1.0 - self.penalty.clamp(0.0, 1.0))
    }

    /// Per cent of the people who stepped in without a complaint (100 before anybody).
    pub fn comfort_rating(&self) -> f64 {
        comfort_percent(self.content, self.stepped_in)
    }

    /// Ticket selling: the points over twice the tickets asked for (100 before any).
    pub fn ticket_rating(&self) -> f64 {
        ticket_percent(self.ticket_points, self.ticket_requests)
    }

    pub fn summary(&self) -> String {
        format!(
            "Driven {:.2} km, {} stops ({} early, {} late), {} tickets for {:.2}, {} crashes, {} hurt, {} jolts (worst {:.1} m/s2); driving {:.0}%, comfort {:.0}%, ticket selling {:.0}%",
            self.metres / 1000.0,
            self.stops[0],
            self.stops[1],
            self.stops[2],
            self.tickets.0,
            self.tickets.1,
            self.crashes[0],
            self.crashes[1],
            self.harsh,
            self.worst_accel,
            self.driving_rating(),
            self.comfort_rating(),
            self.ticket_rating()
        )
    }

    /// Add this session to the personnel file and write it back: the counters are added,
    /// the driving penalty is this session's (it started from the file's).
    pub fn save(&mut self) -> std::io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let mut d = Driver::load(&path)
            .ok()
            .or_else(|| self.driver.clone())
            .unwrap_or_else(|| Driver {
                name: path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Driver")
                    .to_string(),
                sex: "M".into(),
                ..Default::default()
            });
        let w = self.written;
        for i in 0..3 {
            d.bus_stops[i] += self.stops[i] - w.stops[i];
        }
        // whole hectometres only (the file keeps them as a whole number); the rest is carried
        // to the next save - rounding each save gained or lost up to 50 m every time
        let hm = ((self.metres - w.metres) / 100.0).max(0.0).floor();
        d.hektom = d.hektom.round() + hm;
        // and each bus's (Omsi.exe 0x745ce0: under "manufacturer type"), the rest carried
        let whole = |m: f64| (m / 100.0).max(0.0).floor();
        for (bus, m) in self.bus_metres.iter().filter(|(_, m)| whole(*m) > 0.0) {
            d.add_bus_hektom(bus, whole(*m) as i64);
        }
        for i in 0..4 {
            d.crashes[i] += self.crashes[i] - w.crashes[i];
        }
        d.tickets[0] += (self.tickets.0 - w.tickets.0) as f64;
        d.tickets[1] += self.tickets.1 - w.tickets.1;
        d.speed_camera_fines = d
            .speed_camera_fines
            .saturating_add(self.speed_cameras - w.speed_cameras);
        let now = [
            self.content,
            self.ticket_requests,
            self.ticket_points,
            self.stepped_in,
        ];
        d.rating[0] = self.penalty.clamp(0.0, 1.0);
        for (k, slot) in [1usize, 2, 3, 4].into_iter().enumerate() {
            d.rating[slot] += (now[k] - w.counters[k]) as f64;
        }
        d.save(&path)?;
        for (_, m) in &mut self.bus_metres {
            *m -= whole(*m) * 100.0;
        }
        self.written = Written {
            metres: w.metres + hm * 100.0,
            stops: self.stops,
            crashes: self.crashes,
            tickets: self.tickets,
            counters: now,
            speed_cameras: self.speed_cameras,
        };
        log::info!(
            "personnel file {} updated: {}",
            path.display(),
            self.summary()
        );
        self.driver = Some(d);
        Ok(())
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The driving penalty `p` after an event of weight `w`: that part of the way to 1.
fn penalised(p: f64, w: f64) -> f64 {
    p + (1.0 - p) * w.clamp(0.0, 1.0)
}

/// The driving penalty `p` after `km` kilometres driven: worn down by km / 30.
fn worn(p: f64, km: f64) -> f64 {
    (p - km / PENALTY_KM).max(0.0)
}

/// Per cent of the `stepped_in` people who stepped in without a complaint (`content`; 100
/// before anybody).
fn comfort_percent(content: i32, stepped_in: i32) -> f64 {
    if stepped_in <= 0 {
        return 100.0;
    }
    100.0 * content as f64 / stepped_in as f64
}

/// Ticket selling: the `points` over twice the tickets asked for (`requests`; 100 before any).
fn ticket_percent(points: i32, requests: i32) -> f64 {
    if requests <= 0 {
        return 100.0;
    }
    100.0 * points as f64 / (2.0 * requests as f64)
}

/// Whether the frame waits for the disk.
#[derive(Clone, Copy)]
pub enum Write {
    Now,
    Later,
}

impl Career {
    /// Write this session into `~/.openomsi/sessions/<time>-<process>.json`, where the
    /// launcher adds it up into the driver's hours, experience and level (the process id
    /// keeps two games that end in the same second apart).
    pub fn write_session(
        &mut self,
        map: &str,
        bus: &str,
        line: Option<&str>,
        tour: Option<&str>,
        when: Write,
    ) -> std::io::Result<()> {
        let dir = omsi_cfg::folders::user_dir()
            .unwrap_or_default()
            .join("sessions");
        let written = self.write_session_in(&dir, map, bus, line, tour, when);
        self.unwritten.fetch_or(written.is_err(), Relaxed);
        written
    }

    /// Whether a trip is not in the session's file yet.
    pub fn must_write(&self) -> bool {
        self.trip_unsaved || self.unwritten.load(Relaxed)
    }

    fn write_session_in(
        &mut self,
        dir: &Path,
        map: &str,
        bus: &str,
        line: Option<&str>,
        tour: Option<&str>,
        when: Write,
    ) -> std::io::Result<()> {
        // (an older copy of the file must not come after this one)
        if matches!(when, Write::Now) {
            omsi_cfg::writes_done();
        }
        std::fs::create_dir_all(dir)?;
        let now = unix_now();
        let driver = self
            .driver
            .as_ref()
            .map(|d| d.name.clone())
            .or_else(|| {
                self.path
                    .as_ref()
                    .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            })
            .unwrap_or_else(|| "Driver".into());
        let before = self.taken_over;
        let since = self.tally().since(&before.tally);
        let trips: Vec<serde_json::Value> = self
            .trips
            .iter()
            .map(|(_, t)| {
                let mut t = t.clone();
                t["map"] = map.into();
                t
            })
            .collect();
        let v = serde_json::json!({
            "time": now,
            "driver": driver,
            "driver_file": self.path.as_ref().map(|p| p.to_string_lossy().to_string()),
            "map": map,
            "bus": bus,
            "line": line,
            "tour": tour,
            "seconds": self.seconds - before.seconds,
            "metres": self.metres,
            "stops": self.stops[0],
            "early": self.stops[1],
            "late": self.stops[2],
            "tickets": self.tickets.0 - before.tickets.0,
            "cash": self.tickets.1 - before.tickets.1,
            "crashes": self.crashes[0],
            "hurt": self.crashes[1],
            "lost_property": self.lost_found,
            "speed_cameras": self.speed_cameras,
            "jolts": self.harsh,
            "boarded": self.boarded - before.boarded,
            "served": self.served - before.served,
            "driving": self.driving_rating(),
            "comfort": comfort_percent(since.content, since.stepped_in),
            "ticketing": ticket_percent(since.ticket_points, since.tickets_asked),
            "trips": trips,
        });
        let path = self.session_file.get_or_insert_with(|| {
            // (a second driver's session can begin within the second of the first one's)
            (now..)
                .map(|t| dir.join(format!("{t}-{}.json", std::process::id())))
                .find(|p| !p.exists())
                .unwrap_or_default()
        });
        let (path, failed) = (path.clone(), self.unwritten.clone());
        let write = move || -> std::io::Result<()> {
            let written = omsi_cfg::write_whole(&path, &serde_json::to_vec_pretty(&v)?);
            failed.store(written.is_err(), Relaxed);
            log::info!("session written to {}: {written:?}", path.display());
            written
        };
        match when {
            Write::Now => write()?,
            Write::Later => omsi_cfg::write_later(move || drop(write())),
        }
        self.trip_unsaved = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kilometres of a session go to the bus they were driven in too, whole hectometres
    /// at a time and the rest carried to the next save (#2475).
    #[test]
    fn the_personnel_file_keeps_each_buss_kilometres() {
        let path =
            std::env::temp_dir().join(format!("omsi_career_perbus_{}.odr", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut c = Career {
            path: Some(path.clone()),
            ..Default::default()
        };
        c.metres = 1250.0;
        c.bus_step("MAN", "SD202 - D86", 1000.0);
        c.bus_step("MAN", "NG 272", 250.0);
        c.bus_step("", "", 40.0);
        c.save().unwrap();
        let d = Driver::load(&path).unwrap();
        assert_eq!(d.hektom, 12.0);
        assert_eq!(
            d.per_bus,
            vec![
                ("MAN SD202 - D86".to_string(), 10),
                ("MAN NG 272".to_string(), 2)
            ]
        );
        c.metres += 60.0;
        c.bus_step("MAN", "NG 272", 60.0);
        c.save().unwrap();
        let d = Driver::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            d.per_bus,
            vec![
                ("MAN SD202 - D86".to_string(), 10),
                ("MAN NG 272".to_string(), 3)
            ]
        );
    }

    #[test]
    fn a_save_that_fails_keeps_the_kilometres_for_the_next() {
        let path =
            std::env::temp_dir().join(format!("omsi_career_failed_{}.odr", std::process::id()));
        std::fs::write(&path, "").unwrap();
        let mut c = Career {
            path: Some(path.join("no-folder.odr")),
            metres: 500.0,
            ..Default::default()
        };
        c.bus_step("MAN", "NG 272", 500.0);
        assert!(c.save().is_err());
        std::fs::remove_file(&path).unwrap();
        c.path = Some(path.clone());
        c.save().unwrap();
        let d = Driver::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((d.hektom, d.per_bus), (5.0, vec![("MAN NG 272".into(), 5)]));
    }

    /// A trip is rated on its own: driving from 100 at its start, comfort and ticket selling
    /// from the people's counters then; the session's driving goes on from the file's. Its
    /// end is told once, and only for the run being rated.
    #[test]
    fn a_trip_is_rated_from_its_start_and_its_end_told_once() {
        let mut c = Career {
            penalty: 0.3,
            stepped_in: 10,
            content: 8,
            ticket_requests: 2,
            ticket_points: 4,
            ..Default::default()
        };
        assert_eq!(c.trip_ended(1), None, "no trip rated yet");
        c.trip_driven(1);
        c.crashed(1000.0, 2.5);
        (c.stepped_in, c.content, c.ticket_requests, c.ticket_points) = (14, 11, 4, 6);
        assert!(
            (c.driving_rating() - 35.0).abs() < 1e-9,
            "{}",
            c.driving_rating()
        );
        // the same run goes on
        c.trip_driven(1);
        assert_eq!(c.trip_ended(2), None, "another run's end");
        assert_eq!(c.trip_tally(1), None);
        assert_eq!(c.trip_ended(1), Some([50.0, 75.0, 50.0]));
        let t = c.trip_tally(1).expect("counted");
        assert_eq!((t.stepped_in, t.tickets_asked, t.collisions), (4, 2, 1));
        assert_eq!(c.trip_tally(2), None);
        assert_eq!(c.trip_ended(1), None, "told once");
        c.trip_driven(3);
        c.no_trip();
        assert_eq!(c.trip_ended(3), None);
    }

    /// The next trip counts from the end of the one before: people boarding at its first
    /// stop before the duty goes on to it are its own; a jolt there is its own too.
    #[test]
    fn the_next_trip_counts_from_the_end_of_the_one_before() {
        let mut c = Career::default();
        c.trip_driven(1);
        assert_eq!(c.trip_ended(1), Some([100.0; 3]));
        // the layover: four people board, one complains, two tickets, one with the wrong change
        (c.stepped_in, c.content, c.ticket_requests, c.ticket_points) = (4, 3, 2, 3);
        c.crashed(1000.0, 0.5);
        c.trip_driven(2);
        let r = c.trip_ended(2).unwrap();
        // (the crash's weight comes from an f32 speed)
        assert!((r[0] - 90.0).abs() < 1e-6, "{r:?}");
        assert_eq!([r[1], r[2]], [75.0, 75.0]);
    }

    #[test]
    fn five_faultless_sales_give_a_full_tickets_mark() {
        let mut c = Career::default();
        c.trip_driven(1);
        (c.ticket_requests, c.ticket_points) = (5, 10);
        assert_eq!(c.trip_ended(1).map(|r| r[2]), Some(100.0));
        let s = crate::score::Score::of(None, c.trip_tally(1).as_ref());
        let tickets = s.parts.iter().find(|p| p.0 == crate::score::Part::Tickets);
        assert_eq!(tickets.unwrap().1, Some(100.0));
    }

    #[test]
    fn the_trip_counts_what_its_bus_used_across_a_change_of_bus() {
        let mut c = Career::default();
        let used = |litres, kwh| Used { litres, kwh };
        for u in [used(0.0, 0.0), used(0.4, 0.0), used(0.8, 0.0)] {
            c.count_used(u);
        }
        c.count_used(used(0.0, 40.0));
        c.count_used(used(0.0, 40.5));
        c.count_used(used(0.0, 40.2));
        c.counted.metres = 2000.0;
        let text = c.counted.consumption();
        assert_eq!(text[0], ("fuel used", "0.8 l (40 l/100 km)".into()));
        assert_eq!(text[1], ("energy used", "0.2 kWh (0.10 kWh/km)".into()));
        assert!(Tally::default().consumption().is_empty());
    }

    /// A trip reopened after its end was told goes on from its start, and its end is told
    /// again.
    #[test]
    fn a_reopened_trip_is_told_again_from_its_start() {
        let mut c = Career::default();
        c.trip_driven(1);
        c.crashed(1000.0, 2.5);
        assert_eq!(c.trip_ended(1).map(|r| r[0]), Some(50.0));
        c.trip_reopened(1);
        c.crashed(1000.0, 2.5);
        assert_eq!(c.trip_ended(1).map(|r| r[0]), Some(25.0));
    }

    /// Another driver takes over while the bus moves: no jolt from the speed it has, the
    /// trip goes on being rated, and what the first driver's file has is not counted again.
    #[test]
    fn a_driver_taking_over_a_moving_bus_is_no_jolt() {
        let mut c = Career {
            last_v: 10.0,
            last_pos: Some(DVec3::ZERO),
            tickets: (10, 21.0),
            ..Default::default()
        };
        c.trip_driven(5);
        c.crashed(1000.0, 2.5);
        let mut next = Career::default();
        next.go_on_from(&mut c);
        assert_eq!(next.last_v, 10.0);
        assert_eq!(next.trip_ended(5).map(|r| r[0]), Some(50.0));
        assert_eq!(next.written.tickets, (10, 21.0));
    }

    #[test]
    fn a_scrape_is_one_collision_and_a_jolt_is_told_by_its_kind() {
        let mut c = Career::default();
        c.trip_driven(1);
        for _ in 0..30 {
            c.crashed(1000.0, 2.5);
            c.seconds += 0.1;
        }
        c.seconds += 5.0;
        c.crashed(1000.0, 10.0);
        for (along, across) in [(-6.0, 0.0), (5.5, 0.0), (-5.5, 4.5), (0.0, -3.5)] {
            c.harsh_cool = 0.0;
            assert!(c.record_jolt(along, across, 10.0, 3));
        }
        c.knocked_down(1);
        c.trip_ended(1);
        let t = c.trip_tally(1).unwrap();
        assert_eq!((t.collisions, t.collision_weight, t.hurt), (2, 1.5, 1));
        assert_eq!(
            (t.hard_braking, t.hard_acceleration, t.hard_cornering),
            (1, 1, 2)
        );
        assert!(t.roughness > 4.0 && t.roughness < 8.0);
        assert_eq!(
            c.crashes[..2],
            [31, 1],
            "the personnel file's are as before"
        );
    }

    #[test]
    fn a_trip_that_could_not_be_written_later_is_still_to_be_written() {
        let dir = std::env::temp_dir().join(format!("omsi_later_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Career::default();
        // (a folder stands where the file should go)
        let file = dir.join("1.json");
        std::fs::create_dir_all(file.join("x")).unwrap();
        c.session_file = Some(file.clone());
        let mut write = |when| {
            c.trip_unsaved = true;
            let _ = c.write_session_in(&dir, "", "", None, None, when);
            omsi_cfg::writes_done();
            c.must_write()
        };
        assert!(write(Write::Later));
        std::fs::remove_dir_all(&file).unwrap();
        assert!(!write(Write::Later));
        assert!(file.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_session_file_keeps_each_finished_trip_once() {
        let dir = std::env::temp_dir().join(format!("omsi_logbook_{}", std::process::id()));
        let trip = |tally, punctuality| TripSummary {
            terminus: "Muzealna".into(),
            number: 12,
            km: Some(8.0),
            served: (10, 10),
            punctuality,
            tally,
            ..Default::default()
        };
        let driven = Some(Tally {
            ridden_metres: 8000.0,
            ..Default::default()
        });
        let mut c = Career::default();
        c.log_trip(1, "5", "1", "Vehicles/A/A.bus", &trip(driven, 20.0));
        assert!(c.trip_unsaved);
        c.write_session_in(&dir, "maps/M/global.cfg", "", None, None, Write::Now)
            .unwrap();
        assert!(!c.trip_unsaved);
        c.log_trip(1, "5", "1", "Vehicles/A/A.bus", &trip(driven, 100.0));
        c.log_trip(2, "5", "1", "Vehicles/A/A.bus", &trip(None, 100.0));
        c.log_trip(3, "7", "2", "Vehicles/B/B.bus", &trip(driven, 0.0));
        c.write_session_in(&dir, "maps/M/global.cfg", "", None, None, Write::Now)
            .unwrap();
        let files: Vec<serde_json::Value> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|f| serde_json::from_slice(&std::fs::read(f.path()).unwrap()).unwrap())
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files.len(), 1, "written twice, one file");
        let trips = files[0]["trips"].as_array().unwrap();
        assert_eq!(trips.len(), 2);
        let mut first = trips[0].clone();
        assert!(first["time"].take().as_u64().unwrap() > 0);
        assert_eq!(
            first,
            serde_json::json!({
                "time": null, "line": "5", "tour": "1", "terminus": "Muzealna", "number": 12,
                "map": "maps/M/global.cfg", "bus": "Vehicles/A/A.bus",
                "metres": 8000.0, "served": 10, "stops": 10,
                "total": 100.0, "grade": "First class",
                "parts": {
                    "punctuality": 100.0, "smoothness": 100.0, "safety": 100.0,
                    "passengers": null, "tickets": null,
                },
            })
        );
        assert_eq!(trips[1]["bus"], "Vehicles/B/B.bus");
        assert_eq!(trips[1]["grade"], "Bumpy ride");
    }

    #[test]
    fn a_change_of_driver_leaves_each_their_own_session() {
        let dir = std::env::temp_dir().join(format!("omsi_two_drivers_{}", std::process::id()));
        let trip = TripSummary {
            tally: Some(Tally::default()),
            ..Default::default()
        };
        let mut anna = Career {
            path: Some("Drivers/Anna.odr".into()),
            seconds: 600.0,
            metres: 5000.0,
            tickets: (4, 10.0),
            boarded: 6,
            served: 5,
            ..Default::default()
        };
        anna.log_trip(1, "5", "1", "", &trip);
        anna.write_session_in(&dir, "", "", None, None, Write::Now)
            .unwrap();
        let mut ben = Career {
            path: Some("Drivers/Ben.odr".into()),
            seconds: anna.seconds,
            ..Default::default()
        };
        ben.go_on_from(&mut anna);
        (ben.seconds, ben.metres, ben.tickets) = (900.0, 2000.0, (7, 16.0));
        (ben.boarded, ben.served) = (8, 7);
        ben.log_trip(2, "5", "2", "", &trip);
        ben.write_session_in(&dir, "", "", None, None, Write::Now)
            .unwrap();
        let read = |c: &Career| -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(c.session_file.as_ref().unwrap()).unwrap())
                .unwrap()
        };
        let (a, b) = (read(&anna), read(&ben));
        std::fs::remove_dir_all(&dir).unwrap();
        for (v, driver, tour, figures) in [
            (&a, "Anna", "1", [600.0, 5000.0, 4.0, 10.0, 6.0, 5.0]),
            (&b, "Ben", "2", [300.0, 2000.0, 3.0, 6.0, 2.0, 2.0]),
        ] {
            assert_eq!(v["driver"], driver);
            assert_eq!(v["trips"].as_array().unwrap().len(), 1);
            assert_eq!(v["trips"][0]["tour"], tour);
            let keys = ["seconds", "metres", "tickets", "cash", "boarded", "served"];
            assert_eq!(keys.map(|k| v[k].as_f64().unwrap()), figures, "{driver}");
        }
    }

    #[test]
    fn a_second_drivers_session_is_rated_from_the_change() {
        let dir = std::env::temp_dir().join(format!("omsi_second_driver_{}", std::process::id()));
        let mut first = Career {
            stepped_in: 10,
            content: 0,
            ticket_requests: 4,
            ticket_points: 0,
            ..Default::default()
        };
        let mut second = Career::default();
        second.go_on_from(&mut first);
        (second.stepped_in, second.content) = (14, 3);
        (second.ticket_requests, second.ticket_points) = (6, 2);
        second
            .write_session_in(&dir, "", "", None, None, Write::Now)
            .unwrap();
        let file = std::fs::read(second.session_file.as_ref().unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&file).unwrap();
        assert_eq!(
            (&v["comfort"], &v["ticketing"]),
            (&75.0.into(), &50.0.into())
        );
    }

    /// Harsh accelerations are only registered and penalised when passengers are aboard (#3898).
    #[test]
    fn harsh_acceleration_without_passengers_does_not_penalise_rating() {
        let mut c = Career::default();
        assert!(!c.record_jolt(-6.0, 0.0, 10.0, 0));
        assert_eq!(c.harsh, 0);
        assert_eq!(c.driving_rating(), 100.0);

        assert!(c.record_jolt(-6.0, 0.0, 10.0, 5));
        assert_eq!(c.harsh, 1);
        assert_eq!(c.driving_rating(), 90.0);
    }

    #[test]
    fn speed_camera_fines_save_incrementally() {
        let path =
            std::env::temp_dir().join(format!("omsi_career_cameras_{}.odr", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut c = Career {
            path: Some(path.clone()),
            ..Default::default()
        };
        c.caught_by_speed_camera();
        c.save().unwrap();
        c.caught_by_speed_camera();
        c.caught_by_speed_camera();
        c.save().unwrap();
        let d = Driver::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(d.speed_camera_fines, 3);
    }
}
