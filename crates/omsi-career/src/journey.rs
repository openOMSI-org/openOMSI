//! The journey's timetable (#800, #1061): the stops of the duty's trips with their planned
//! and actual arrival and departure and how far off those were, as the logbooks of the
//! virtual bus companies keep them. It is written to the content folder's `Journeys` every
//! time the bus reaches or leaves a stop, so it is there however the session ends.

use crate::career::{EARLY_DEPARTURE, LATE_ARRIVAL};
use crate::eco::Eco;
use crate::score::{Part, Score, Tally, stop_mark};
use omsi_sim::timetable_run::{PlannedTrip, PlayerDuty};
use std::path::{Path, PathBuf};

/// The time to open the doors before the summary takes the mouse (s).
const SUMMARY_DELAY: f32 = 5.0;

/// One stop of a trip in the log.
struct Row {
    trip: usize,
    stop: usize,
    name: String,
    /// Planned arrival and departure, and the actual ones (s of the duty's day).
    plan: (f64, f64),
    arrived: Option<f64>,
    left: Option<f64>,
    /// The trip begins here (no arrival to tell) / ends here (no departure).
    first: bool,
    last: bool,
    /// The bus's odometer when it came to the stop (km).
    odo: Option<f64>,
    /// How much of its delay a breakdown on the way excuses (s).
    excused: f64,
}

/// `late` s without what a breakdown excuses of it; what was early stays so.
fn own_late(late: f64, excused: f64) -> f64 {
    (late - excused).max(late.min(0.0))
}

impl Row {
    fn served(&self) -> bool {
        self.arrived.is_some() || self.left.is_some()
    }

    fn status(&self) -> &'static str {
        match (self.served(), self.late_early()) {
            (false, _) => "Not served",
            (true, (true, _)) => "Delayed",
            (true, (_, true)) => "Left early",
            _ => "On time",
        }
    }

    fn late_early(&self) -> (bool, bool) {
        let late = !self.first
            && self
                .arrived
                .is_some_and(|a| own_late(a - self.plan.0, self.excused).round() > LATE_ARRIVAL);
        let early = !self.last
            && self
                .left
                .is_some_and(|l| (l - self.plan.1).round() < EARLY_DEPARTURE);
        (late, early)
    }

    /// The stop's mark in the trip's punctuality (`stop_mark`), 0 when it was not served.
    fn mark(&self) -> f64 {
        if !self.served() {
            return 0.0;
        }
        let late = self.arrived.filter(|_| !self.first);
        let early = self.left.filter(|_| !self.last);
        stop_mark(
            late.map_or(0.0, |a| own_late(a - self.plan.0, self.excused)),
            early.map_or(0.0, |l| self.plan.1 - l),
        )
    }
}

/// A trip's words: the title in the log, and its line and terminus apart.
#[derive(Clone, Default)]
struct TripName {
    title: String,
    line: String,
    terminus: String,
}

/// A trip's summary as it ended (`TripSummary::text`, the panel's table): each stop served
/// with its time planned and as driven, how far off that was and the odometer there - the
/// first stop by its departure, the others by their arrival.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TripSummary {
    /// "Trip 2  |  5 to Muzealna  |  08:20:00" and the log's head line.
    pub title: String,
    pub head: String,
    pub line: String,
    pub terminus: String,
    /// Its place in the tour, from 1.
    pub number: usize,
    /// Stop, planned, actual, difference, odometer (km); blank where it was passed by.
    pub rows: Vec<[String; 6]>,
    /// Kilometres from the first stop to the last, and the stops served of all.
    pub km: Option<f64>,
    pub served: (usize, usize),
    pub on_time: usize,
    /// The mean of the stops' marks (`Row::mark`).
    pub punctuality: f64,
    /// How late the bus came to the stops it served, on average (s; negative: early).
    pub delay: Option<f64>,
    /// The most a breakdown delayed the bus at one of the stops (s): not the driver's doing.
    pub breakdown: f64,
    pub driven: Option<f64>,
    /// What was counted on the way; none for a trip the bus was not driven on.
    pub tally: Option<Tally>,
    /// What the file is to be called (the log's own name and the trip's number).
    pub stem: String,
    pub dir: PathBuf,
}

impl TripSummary {
    /// The table as text, in columns (copied, or saved to the Journeys folder).
    pub fn text(&self) -> String {
        self.text_in(str::to_string)
    }

    pub fn text_in(&self, tr: impl Fn(&str) -> String) -> String {
        let head = ["Bus stop", "Plan", "Actual", "Diff", "Status", "Odometer"].map(&tr);
        let width = |k: usize| {
            self.rows
                .iter()
                .map(|r| {
                    if k == 4 {
                        tr(&r[k]).chars().count()
                    } else {
                        r[k].chars().count()
                    }
                })
                .chain([head[k].chars().count()])
                .max()
                .unwrap_or(0)
        };
        let w: Vec<usize> = (0..6).map(width).collect();
        let line = |cells: [&str; 6]| -> String {
            let mut out = format!("{:<w0$}", cells[0], w0 = w[0]);
            for k in 1..6 {
                out.push_str(&format!("  {:>wk$}", cells[k], wk = w[k]));
            }
            out.trim_end().to_string()
        };
        let mut out = format!(
            "{}\n{}\n\n{}\n",
            self.head,
            self.title,
            line(head.each_ref().map(String::as_str))
        );
        out.push_str(&"-".repeat(w.iter().sum::<usize>() + 10));
        out.push('\n');
        for r in &self.rows {
            let status = tr(&r[4]);
            out.push_str(&line([&r[0], &r[1], &r[2], &r[3], &status, &r[5]]));
            out.push('\n');
        }
        out.push('\n');
        out.push_str(&match self.km {
            Some(km) => tr(&format!(
                "Stops served: {} of {}, {km:.1} km",
                self.served.0, self.served.1
            )),
            None => tr(&format!(
                "Stops served: {} of {}",
                self.served.0, self.served.1
            )),
        });
        out.push('\n');
        out.push_str(&tr(&format!(
            "On time: {} of {}",
            self.on_time, self.served.0
        )));
        if let Some(d) = self.driven {
            out.push('\n');
            out.push_str(&tr("Time driven: {}").replace("{}", &hms(d)));
        }
        for (label, value) in self.tally.iter().flat_map(Tally::consumption) {
            let label = tr(label);
            let mut letters = label.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string());
            out.push_str(&format!(
                "\n{}{}: {value}",
                first.unwrap_or_default(),
                letters.as_str()
            ));
        }
        if let Some(eco) = self.tally.as_ref().and_then(Eco::of) {
            for (label, value) in eco.rows() {
                out.push_str(&format!("\n{}: {value}", tr(label)));
            }
        }
        out.push_str("\n\n");
        let score = self.score();
        for (part, mark) in score.parts {
            let mark = mark.map_or_else(|| "-".to_string(), |m| format!("{m:.0} %"));
            out.push_str(&format!("{}: {mark}", tr(part.title())));
            let note = self.note_in(part, &tr);
            if !note.is_empty() {
                out.push_str(&format!(" ({})", note.join(", ")));
            }
            out.push('\n');
        }
        out.push_str(&format!(
            "{}: {:.0} / 100",
            tr(score.grade.title()),
            score.total
        ));
        out.push('\n');
        out
    }

    pub fn score(&self) -> Score {
        let (served, all) = self.served;
        let stops = (all > 0).then(|| (self.punctuality, served as f64 / all as f64));
        Score::of(stops, self.tally.as_ref())
    }

    /// What `part`'s mark is made of: texts to translate, each with its figure (or none).
    pub fn note(&self, part: Part) -> Vec<(&'static str, String)> {
        let some = |n: i32, what| (n > 0).then(|| (what, n.to_string()));
        let (served, all) = self.served;
        let or_none = |found: Vec<Option<_>>, none| {
            let mut out: Vec<_> = found.into_iter().flatten().collect();
            if out.is_empty() {
                out.push((none, String::new()));
            }
            out
        };
        match (part, self.tally) {
            (Part::Punctuality, _) => {
                let mut out = vec![("On time", format!("{}/{all}", self.on_time))];
                out.extend(some((all - served) as i32, "Not served"));
                if self.breakdown >= 30.0 {
                    let minutes = (self.breakdown / 60.0).ceil();
                    out.push(("Delayed by a breakdown", format!("{minutes:.0} min")));
                }
                out
            }
            (Part::Smoothness, Some(t)) if t.ridden_metres > 0.0 => or_none(
                vec![
                    some(t.hard_braking, "Hard braking"),
                    some(t.hard_cornering, "Sharp bends"),
                    some(t.hard_acceleration, "Jerky starts"),
                ],
                "Not one jolt",
            ),
            (Part::Safety, Some(t)) => or_none(
                vec![
                    some(t.hurt, "Pedestrians hurt"),
                    some(t.collisions, "Collisions"),
                    (t.door_seconds >= 1.0)
                        .then(|| ("Doors open on the move", format!("{:.0} s", t.door_seconds))),
                ],
                "No incident",
            ),
            (Part::Passengers, Some(t)) if t.stepped_in > 0 => {
                let happy = format!("{}/{}", t.content, t.stepped_in);
                let mut out = vec![("Happy when boarding", happy)];
                out.extend(some(t.upset, "Upset by the driving"));
                out
            }
            (Part::Tickets, Some(t)) if t.tickets_asked > 0 => {
                vec![("Tickets asked for", t.tickets_asked.to_string())]
            }
            _ => Vec::new(),
        }
    }

    /// `note` as words, `tr` translating its texts.
    pub fn note_in(&self, part: Part, tr: impl Fn(&str) -> String) -> Vec<String> {
        self.note(part)
            .into_iter()
            .map(|(what, figure)| match figure.as_str() {
                "" => tr(what),
                n => format!("{} {n}", tr(what)),
            })
            .collect()
    }

    pub fn mood(&self) -> Option<&'static str> {
        let marks = self.score().parts;
        let of = |part| marks.iter().find(|p| p.0 == part).and_then(|p| p.1);
        let people = of(Part::Passengers)?;
        Some(match of(Part::Smoothness).unwrap_or(people).min(people) {
            m if m >= 88.0 => "Your passengers enjoyed the ride",
            m if m >= 70.0 => "Your passengers were satisfied",
            m if m >= 50.0 => "Your passengers were not very happy",
            _ => "Your passengers were unhappy",
        })
    }

    /// The summary written to the Journeys folder; the file it went to.
    pub fn save(&self) -> std::io::Result<PathBuf> {
        self.save_in(str::to_string)
    }

    pub fn save_in(&self, tr: impl Fn(&str) -> String) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let path = (1..100)
            .map(|n| {
                self.dir.join(if n == 1 {
                    format!("{}.txt", self.stem)
                } else {
                    format!("{} ({n}).txt", self.stem)
                })
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| self.dir.join(format!("{}.txt", self.stem)));
        std::fs::write(&path, self.text_in(tr))?;
        Ok(path)
    }
}

pub struct Journey {
    /// The duty it is the log of: line, tour and where its trips begin in the tour.
    key: (String, String, usize),
    /// The lines above the trips (driver, map, bus, date; line and tour).
    head: String,
    trips: Vec<TripName>,
    rows: Vec<Row>,
    dir: PathBuf,
    /// The file, chosen when there is first something to write.
    path: Option<PathBuf>,
    /// The summary of a trip that has just ended, until the game shows it, and the last.
    ready: Option<TripSummary>,
    last: Option<TripSummary>,
    still: f32,
    /// A saved game's log (`saved_text`) waiting for the duty it was saved on: the first
    /// `note` takes it up into the duty's own log (#4638).
    resume: Option<String>,
    /// Where the duty was taken up (trip, stop): the stops of that trip before it were never
    /// the driver's to serve.
    taken_at: Option<(usize, usize)>,
    /// What a breakdown has cost and the bus has not made up yet (s).
    excused: f64,
}

impl Journey {
    /// The log of the duty `key` (line, tour, where its `trips` begin in the tour), nothing
    /// driven yet; `head` comes first in it.
    fn new(
        key: (String, String, usize),
        trips_planned: &[PlannedTrip],
        head: &str,
        dir: PathBuf,
    ) -> Journey {
        let mut trips = Vec::new();
        let mut rows = Vec::new();
        for (t, trip) in trips_planned.iter().enumerate() {
            let line = trip.line.trim();
            let terminus = trip.terminus.trim();
            trips.push(TripName {
                title: format!(
                    "Trip {}  |  {}  |  {}",
                    key.2 + t + 1,
                    format!("{line} to {terminus}").trim_start(),
                    hms(trip.departure)
                ),
                line: line.to_string(),
                terminus: terminus.to_string(),
            });
            let n = trip.stops.len();
            // (the stations a depot run passes are not stops)
            for (k, s) in trip.stops.iter().enumerate().filter(|(_, s)| s.stops) {
                rows.push(Row {
                    trip: t,
                    stop: k,
                    name: s.name.trim().to_string(),
                    plan: (s.arr, s.dep),
                    arrived: None,
                    left: None,
                    first: k == 0,
                    last: k + 1 == n,
                    odo: None,
                    excused: 0.0,
                });
            }
        }
        let line = format!("Line {}, tour {}", key.0.trim(), key.1.trim());
        let head = format!("{}\n{line}", head.trim_end());
        Journey {
            key,
            head,
            trips,
            rows,
            dir,
            path: None,
            ready: None,
            last: None,
            still: 0.0,
            resume: None,
            taken_at: None,
            excused: 0.0,
        }
    }

    /// The log as a saved game keeps it beside its situation (#4638): the duty's line and
    /// tour and every stop reached, by its trip in the tour, with the times and the
    /// odometer. A game continued from a save began an empty log, and the trip's summary
    /// said "Not served" at every stop before the save.
    pub fn saved_text(&self) -> String {
        if let Some(t) = &self.resume {
            return t.clone();
        }
        let stops: Vec<serde_json::Value> = self
            .rows
            .iter()
            .filter(|r| r.served() || r.odo.is_some())
            .map(|r| {
                serde_json::json!({
                    "trip": self.key.2 + r.trip,
                    "stop": r.stop,
                    "arrived": r.arrived,
                    "left": r.left,
                    "odometer": r.odo,
                    "excused": r.excused,
                })
            })
            .collect();
        serde_json::json!({
            "line": self.key.0,
            "tour": self.key.1,
            "stops": stops,
            "excused": self.excused,
        })
        .to_string()
    }

    /// A saved game's log (`saved_text`), waiting to be taken up by the duty it was saved on.
    pub fn from_saved(text: &str) -> Option<Journey> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let line = v["line"].as_str()?.to_string();
        let tour = v["tour"].as_str()?.to_string();
        Some(Journey {
            // (no duty starts at this trip: the first `note` makes the duty's own log)
            key: (line, tour, usize::MAX),
            head: String::new(),
            trips: Vec::new(),
            rows: Vec::new(),
            dir: PathBuf::new(),
            path: None,
            ready: None,
            last: None,
            still: 0.0,
            resume: Some(text.to_string()),
            taken_at: None,
            excused: 0.0,
        })
    }

    /// Take up the stops of a saved log (`saved_text`) of the same line and tour, the ones
    /// of the trips this log has. How many.
    fn take_up(&mut self, text: &str) -> usize {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return 0;
        };
        if v["line"].as_str() != Some(self.key.0.as_str())
            || v["tour"].as_str() != Some(self.key.1.as_str())
        {
            return 0;
        }
        self.excused = v["excused"].as_f64().unwrap_or(0.0);
        let mut n = 0;
        for s in v["stops"].as_array().into_iter().flatten() {
            let (Some(trip), Some(stop)) = (s["trip"].as_u64(), s["stop"].as_u64()) else {
                continue;
            };
            // (a game continued from a save counts its trips from the one under way then)
            let Some(t) = (trip as usize).checked_sub(self.key.2) else {
                continue;
            };
            if let Some(r) = self.row((t, stop as usize)) {
                r.arrived = s["arrived"].as_f64();
                r.left = s["left"].as_f64();
                r.odo = s["odometer"].as_f64();
                r.excused = s["excused"].as_f64().unwrap_or(0.0);
                n += 1;
            }
        }
        n
    }

    /// The odometer (km) at the stop the bus has just come to or left, if it has none yet.
    fn odometer(&mut self, at: (usize, usize), km: f64) {
        if let Some(r) = self.row(at) {
            r.odo.get_or_insert(km);
        }
    }

    /// Trip `t` (its index in the duty's trips) has ended: its summary is made. `distance`
    /// writes an odometer reading (km) in the player's units; `closed` says which of its stops
    /// a diversion had closed. None for a trip none of whose stops were reached.
    pub fn trip_ended(
        &mut self,
        t: usize,
        tally: Option<Tally>,
        closed: impl Fn(usize) -> bool,
        distance: impl Fn(f64) -> String,
    ) -> Option<&TripSummary> {
        let begun = self.taken_at.filter(|a| a.0 == t).map_or(0, |a| a.1);
        let rows: Vec<&Row> = self
            .rows
            .iter()
            .filter(|r| r.trip == t)
            .filter(|r| r.served() || (r.stop >= begun && !closed(r.stop)))
            .collect();
        if rows.iter().all(|r| r.arrived.is_none() && r.left.is_none()) {
            return None;
        }
        let cells = rows
            .iter()
            .map(|r| {
                let (plan, real) = if r.first {
                    (r.plan.1, r.left)
                } else {
                    (r.plan.0, r.arrived)
                };
                let [p, a, d] = times(plan, real);
                [
                    r.name.clone(),
                    p,
                    a,
                    d,
                    r.status().to_string(),
                    r.odo.map(&distance).unwrap_or_default(),
                ]
            })
            .collect();
        let served = rows.iter().filter(|r| r.served()).count();
        let on_time = rows
            .iter()
            .filter(|r| r.served() && r.late_early() == (false, false))
            .count();
        let start = rows.iter().find_map(|r| r.left.or(r.arrived));
        let end = rows.iter().rev().find_map(|r| r.arrived.or(r.left));
        let driven = start.zip(end).map(|(a, b)| b - a).filter(|d| *d > 0.0);
        let odo: Vec<f64> = rows.iter().filter_map(|r| r.odo).collect();
        let km = (odo.len() >= 2).then(|| odo[odo.len() - 1] - odo[0]);
        let stem = match self.path.as_ref().and_then(|p| p.file_stem()) {
            Some(s) => format!("{} trip {}", s.to_string_lossy(), self.key.2 + t + 1),
            None => format!(
                "line {} tour {} trip {}",
                self.key.0.trim(),
                self.key.1.trim(),
                self.key.2 + t + 1
            ),
        };
        let punctuality = rows.iter().map(|r| r.mark()).sum::<f64>() / rows.len() as f64;
        let delays: Vec<f64> = rows
            .iter()
            .filter(|r| !r.first)
            .filter_map(|r| Some(r.arrived? - r.plan.0))
            .collect();
        let delay = (!delays.is_empty()).then(|| delays.iter().sum::<f64>() / delays.len() as f64);
        let breakdown = (rows.iter())
            .filter_map(|r| Some((r.arrived? - r.plan.0).min(r.excused)))
            .fold(0.0, f64::max);
        let name = self.trips.get(t).cloned().unwrap_or_default();
        let s = TripSummary {
            title: name.title,
            head: self.head.clone(),
            line: name.line,
            terminus: name.terminus,
            number: self.key.2 + t + 1,
            rows: cells,
            km,
            served: (served, rows.len()),
            on_time,
            punctuality,
            delay,
            breakdown,
            driven,
            tally,
            stem,
            dir: self.dir.clone(),
        };
        self.ready = Some(s.clone());
        self.last = Some(s);
        self.last.as_ref()
    }

    /// The summary of the trip that has just ended, once.
    pub fn take_summary(&mut self) -> Option<TripSummary> {
        self.ready.take()
    }

    /// Keep the automatic summary pending while driving: opening it takes the mouse
    /// away from the bus. Use the timetable's standstill threshold (0.1 m/s).
    pub fn take_summary_when_stopped(&mut self, speed_kmh: f32, dt: f32) -> Option<TripSummary> {
        self.still = if speed_kmh.abs() < 0.36 {
            self.still + dt
        } else {
            0.0
        };
        if self.still >= SUMMARY_DELAY {
            self.take_summary()
        } else {
            None
        }
    }

    /// The summary of the last trip that ended.
    pub fn last_summary(&self) -> Option<TripSummary> {
        self.last.clone()
    }

    /// The bus arrived at stop `at` (trip, stop) `late` s after its time (negative: early).
    /// True when that is news.
    fn arrived(&mut self, at: (usize, usize), late: f64) -> bool {
        let excused = self.excused;
        match self.row(at) {
            Some(r) if r.arrived.is_none() => {
                r.excused = excused;
                r.arrived = Some(r.plan.0 + late);
                true
            }
            _ => false,
        }
    }

    /// The bus left stop `at`, having arrived and left `late` s after its times.
    fn left(&mut self, at: (usize, usize), late: (f64, f64)) -> bool {
        let excused = self.excused;
        // (what the bus has made up by now excuses nothing further on)
        self.excused = excused.min(late.1.max(0.0));
        let Some(r) = self.row(at) else { return false };
        if r.arrived.is_none() {
            r.arrived = Some(r.plan.0 + late.0);
            r.excused = excused;
        }
        r.left = Some(r.plan.1 + late.1);
        true
    }

    /// The bus stood `seconds` broken down: the stops from here on are excused as much.
    pub fn broken_down(&mut self, seconds: f64) {
        self.excused += seconds.max(0.0);
    }

    /// `late` s at stop `at` (trip, stop) without what a breakdown excuses of it.
    pub fn own_lateness(&self, at: (usize, usize), late: f64) -> f64 {
        let row = (self.rows.iter()).find(|r| r.trip == at.0 && r.stop == at.1);
        let there = row.filter(|r| r.arrived.is_some());
        own_late(late, there.map_or(self.excused, |r| r.excused))
    }

    fn row(&mut self, (trip, stop): (usize, usize)) -> Option<&mut Row> {
        self.rows
            .iter_mut()
            .find(|r| r.trip == trip && r.stop == stop)
    }

    /// The log as it is written.
    fn text(&self) -> String {
        let rule = "-".repeat(108);
        let mut out = format!("openOMSI journey log\n{}\n", self.head);
        let (mut served, mut late, mut early) = (0, 0, 0);
        for (t, TripName { title, .. }) in self.trips.iter().enumerate() {
            let rows: Vec<&Row> = self.rows.iter().filter(|r| r.trip == t).collect();
            // (a trip is in it once the bus has reached one of its stops: a tour has dozens)
            if rows.iter().all(|r| r.arrived.is_none() && r.left.is_none()) {
                continue;
            }
            out.push_str(&format!("\n{title}\n{rule}\n{:<30}  {:>9} {:>9} {:>10}   {:>9} {:>9} {:>10}   Status\n{rule}\n", "Stop", "Arr. plan", "Arr. real", "Diff", "Dep. plan", "Dep. real", "Diff"));
            for (i, r) in rows.iter().enumerate() {
                let arr = if r.first {
                    [String::new(), String::new(), String::new()]
                } else {
                    times(r.plan.0, r.arrived)
                };
                let dep = if r.last {
                    [String::new(), String::new(), String::new()]
                } else {
                    times(r.plan.1, r.left)
                };
                let (is_late, is_early) = r.late_early();
                let status = if r.served() {
                    served += 1;
                    late += is_late as usize;
                    early += is_early as usize;
                    match (is_late, is_early) {
                        (true, true) => "late, left early",
                        (true, false) => "late",
                        (false, true) => "left early",
                        _ => "OK",
                    }
                } else if rows[i + 1..]
                    .iter()
                    .any(|x| x.arrived.is_some() || x.left.is_some())
                {
                    "missed"
                } else {
                    ""
                };
                let name: String = r.name.chars().take(30).collect();
                out.push_str(
                    format!(
                        "{name:<30}  {:>9} {:>9} {:>10}   {:>9} {:>9} {:>10}   {status}",
                        arr[0], arr[1], arr[2], dep[0], dep[1], dep[2]
                    )
                    .trim_end(),
                );
                out.push('\n');
            }
        }
        out.push_str(&format!(
            "{rule}\nStops served: {served}, late: {late}, left early: {early}\n"
        ));
        out
    }

    /// Write the log (its file is named by the real date and time it began, and the line and tour).
    fn write(&mut self) {
        if self.path.is_none() {
            let (y, mo, d, h, mi) = crate::real_time::now()
                .map(|n| {
                    (
                        n.year,
                        n.month,
                        n.day,
                        (n.secs / 3600.0) as i32,
                        (n.secs % 3600.0 / 60.0) as i32,
                    )
                })
                .unwrap_or((1970, 1, 1, 0, 0));
            let clean = |s: &str| {
                s.trim()
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>()
            };
            let stem = format!(
                "{y:04}-{mo:02}-{d:02} {h:02}-{mi:02} line {} tour {}",
                clean(&self.key.0),
                clean(&self.key.1)
            );
            if let Err(e) = std::fs::create_dir_all(&self.dir) {
                log::warn!("journey log: {}: {e}", self.dir.display());
                return;
            }
            // (another session begun in the same minute keeps its own)
            let path = (1..100)
                .map(|n| {
                    self.dir.join(if n == 1 {
                        format!("{stem}.txt")
                    } else {
                        format!("{stem} ({n}).txt")
                    })
                })
                .find(|p| !p.exists());
            let Some(path) = path else { return };
            log::info!("journey log: {}", path.display());
            self.path = Some(path);
        }
        if let Some(p) = self.path.as_ref() {
            if let Err(e) = std::fs::write(p, self.text()) {
                log::warn!("journey log: {}: {e}", p.display());
            }
        }
    }
}

/// Keep `slot` the log of `duty` and note in it what the duty's update did, written at once
/// when that changed it: the bus left the stop it was due at before the update, `due`,
/// `served` seconds late (arrival, departure: what `PlayerDuty::update` returned), and
/// arrived at the one it is due at now (`PlayerDuty::arrived`). `head` (driver, map, bus,
/// date) is asked for when a log begins.
pub fn note(
    slot: &mut Option<Journey>,
    duty: &PlayerDuty,
    due: (usize, usize),
    served: Option<(f64, f64)>,
    odo_km: f64,
    root: &std::path::Path,
    head: impl FnOnce() -> String,
) {
    // (every frame: the key is compared, not made)
    if slot.as_ref().is_none_or(|j| {
        (j.key.0.as_str(), j.key.1.as_str(), j.key.2)
            != (duty.line.as_str(), duty.tour.as_str(), duty.first_trip)
    }) {
        let dir = omsi_cfg::content_dir()
            .unwrap_or_else(|| root.to_path_buf())
            .join("Journeys");
        let resume = slot.take().and_then(|j| j.resume);
        let mut j = Journey::new(
            (duty.line.clone(), duty.tour.clone(), duty.first_trip),
            &duty.trips,
            &head(),
            dir,
        );
        if let Some(t) = resume {
            let n = j.take_up(&t);
            log::info!("journey log: {n} stops taken up from the saved game");
        }
        *slot = Some(j);
    }
    let Some(j) = slot.as_mut() else { return };
    if j.taken_at.is_none() && duty.placed() {
        j.taken_at = Some((duty.trip_index, duty.next_stop));
    }
    let left = served.is_some_and(|s| j.left(due, s));
    if left {
        j.odometer(due, odo_km);
    }
    let arrived = duty
        .arrived()
        .is_some_and(|late| j.arrived((duty.trip_index, duty.next_stop), late));
    if arrived {
        j.odometer((duty.trip_index, duty.next_stop), odo_km);
    }
    if left || arrived {
        j.write();
    }
}

/// The file beside a saved situation `osn` that keeps its journey's log (#4638).
pub fn saved_path(osn: &Path) -> PathBuf {
    let mut name = osn
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".journey");
    osn.with_file_name(name)
}

/// Keep a journey's log (`Journey::saved_text`) beside the situation `osn`. None: the
/// situation has no duty's log, and one an older save left there goes.
pub fn save_beside(osn: &Path, text: Option<&str>) {
    let path = saved_path(osn);
    match text {
        Some(t) => {
            if let Err(e) = std::fs::write(&path, t) {
                log::warn!("journey log: {}: {e}", path.display());
            }
        }
        None => {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The journey's log kept beside the situation `osn`, waiting for its duty.
pub fn saved_beside(osn: &Path) -> Option<Journey> {
    Journey::from_saved(&std::fs::read_to_string(saved_path(osn)).ok()?)
}

/// The log's first line: the driver, the map, the bus and the game's date.
pub fn head(
    career: &crate::career::Career,
    map: &str,
    bus: &omsi_sim::VehicleInstance,
    clock: &omsi_sim::SimClock,
) -> String {
    let driver = career.driver.as_ref().map(|d| d.name.clone()).or_else(|| {
        career
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
    });
    let (day, month) = clock.day_month();
    let bus = format!(
        "{} {}",
        bus.ty.def.manufacturer.trim(),
        bus.ty.def.type_name.trim()
    );
    let mut parts: Vec<String> = driver
        .map(|d| format!("Driver {}", d.trim()))
        .into_iter()
        .collect();
    parts.extend([
        map.trim().to_string(),
        bus.trim().to_string(),
        format!("{:04}-{month:02}-{day:02}", clock.year),
    ]);
    parts.join("  |  ")
}

/// A time of day as HH:MM:SS (a duty's times may run past midnight or before it).
pub fn hms(t: f64) -> String {
    let s = t.round().rem_euclid(86400.0) as i64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Planned, actual and the difference (+ late, − early), blank while it has not happened.
fn times(plan: f64, real: Option<f64>) -> [String; 3] {
    match real {
        Some(r) => {
            let d = (r - plan).round() as i64;
            let a = d.abs();
            [
                hms(plan),
                hms(r),
                format!(
                    "{}{:02}:{:02}:{:02}",
                    if d < 0 { "-" } else { "+" },
                    a / 3600,
                    a / 60 % 60,
                    a % 60
                ),
            ]
        }
        None => [hms(plan), String::new(), String::new()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::Grade;
    use omsi_sim::timetable_run::PlannedStop;

    /// An odometer reading as the game writes it in metric units.
    fn km(k: f64) -> String {
        format!("{k:.1} km")
    }

    fn trip(stops: &[(&str, f64)]) -> PlannedTrip {
        PlannedTrip {
            name: "5_A".into(),
            line: "5".into(),
            terminus: "Muzealna".into(),
            departure: stops[0].1,
            end: stops[stops.len() - 1].1,
            stops: stops
                .iter()
                .map(|(n, t)| PlannedStop {
                    object_id: 0,
                    name: n.to_string(),
                    arr: *t,
                    dep: *t,
                    position: None,
                    dir: Default::default(),
                    stops: true,
                    closed: None,
                })
                .collect(),
        }
    }

    #[test]
    fn automatic_summary_waits_for_standstill_and_appears_once() {
        let trips = [trip(&[("First", 0.0), ("Last", 60.0)])];
        let mut j = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
        j.arrived((0, 1), 0.0);
        j.trip_ended(0, None, |_| false, km);
        let expected = j
            .last_summary()
            .expect("the completed trip is already recorded");

        for speed in [20.0, -20.0, 1.0, -1.0, 0.36, -0.36] {
            assert!(
                j.take_summary_when_stopped(speed, 10.0).is_none(),
                "still moving at {speed} km/h"
            );
        }
        assert_eq!(
            j.take_summary_when_stopped(0.0, 10.0),
            Some(expected.clone())
        );
        assert!(
            j.take_summary_when_stopped(0.0, 10.0).is_none(),
            "closing it must not reopen it"
        );
        assert_eq!(
            j.last_summary(),
            Some(expected),
            "statistics remain available in the quick menu"
        );
    }

    #[test]
    fn automatic_summary_tolerates_standstill_physics_jitter() {
        let trips = [trip(&[("First", 0.0), ("Last", 60.0)])];
        for speed in [0.01, -0.01, 0.35, -0.35] {
            let mut j = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
            j.arrived((0, 1), 0.0);
            j.trip_ended(0, None, |_| false, km);
            assert!(
                j.take_summary_when_stopped(speed, 0.0).is_none(),
                "the doors first"
            );
            assert!(
                j.take_summary_when_stopped(speed, 5.0).is_some(),
                "stopped at {speed} km/h"
            );
        }
    }

    #[test]
    fn the_summary_rates_the_trip_and_tells_how_the_passengers_felt() {
        let trips = [trip(&[("First", 0.0), ("Last", 60.0)])];
        let mut j = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
        j.left((0, 0), (0.0, 0.0));
        j.arrived((0, 1), 0.0);
        let tally = Tally {
            ridden_metres: 1000.0,
            hard_braking: 1,
            roughness: 1.0,
            stepped_in: 12,
            content: 12,
            tickets_asked: 8,
            ticket_points: 16,
            ..Default::default()
        };
        j.trip_ended(0, Some(tally), |_| false, km);
        let s = j.take_summary().expect("a summary");
        assert_eq!((s.served, s.on_time, s.driven), ((2, 2), 2, Some(60.0)));
        assert_eq!((s.line.as_str(), s.terminus.as_str()), ("5", "Muzealna"));
        assert_eq!(s.number, j.key.2 + 1);
        assert_eq!((s.punctuality, s.delay), (100.0, Some(0.0)));
        assert_eq!(s.score().grade, Grade::OnTrack);
        assert_eq!(s.score().weakest(), Some(Part::Smoothness));
        assert_eq!(s.mood(), Some("Your passengers were not very happy"));
        let t = s.text();
        for line in [
            "Time driven: 00:01:00",
            "Punctuality: 100 % (On time 2/2)",
            "Smooth driving: 64 % (Hard braking 1)",
            "Safety: 100 % (No incident)",
            "Passengers: 100 % (Happy when boarding 12/12)",
            "Right on track: 91 / 100",
        ] {
            assert!(t.contains(line), "{line} in\n{t}");
        }
        let nobody = TripSummary {
            tally: Some(Tally::default()),
            ..s.clone()
        };
        assert_eq!(nobody.mood(), None);
        assert!(nobody.text().contains("Passengers: -\n"));
        let unrated = TripSummary { tally: None, ..s };
        assert_eq!(unrated.score().total, 100.0);
        assert!(unrated.text().contains("Safety: -\n"));
    }

    /// A stop a diversion closed is not one left out, nor are those before the one the duty
    /// was taken up at.
    #[test]
    fn only_the_stops_there_were_to_serve_count() {
        let trips = [trip(&[
            ("A", 0.0),
            ("B", 60.0),
            ("C", 120.0),
            ("D", 180.0),
            ("E", 240.0),
        ])];
        let mut j = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
        j.taken_at = Some((0, 1));
        j.left((0, 1), (0.0, 0.0));
        j.arrived((0, 4), 390.0);
        j.trip_ended(0, None, |stop| stop == 2, km);
        let s = j.take_summary().unwrap();
        let names: Vec<&str> = s.rows.iter().map(|r| r[0].as_str()).collect();
        assert_eq!(names, ["B", "D", "E"]);
        assert_eq!(s.served, (2, 3));
        assert!((s.punctuality - 50.0).abs() < 1e-9, "{}", s.punctuality);
    }

    #[test]
    fn automatic_summary_leaves_time_to_open_the_doors() {
        let trips = [trip(&[("First", 0.0), ("Last", 60.0)])];
        let mut j = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
        j.arrived((0, 1), 0.0);
        j.trip_ended(0, None, |_| false, km);
        for _ in 0..299 {
            assert!(
                j.take_summary_when_stopped(0.0, 1.0 / 60.0).is_none(),
                "the doors are still opening"
            );
        }
        assert!(
            j.take_summary_when_stopped(20.0, 1.0 / 60.0).is_none(),
            "moved off before it showed"
        );
        for _ in 0..299 {
            assert!(
                j.take_summary_when_stopped(0.0, 1.0 / 60.0).is_none(),
                "the wait starts again at the next stop"
            );
        }
        assert!(
            j.take_summary_when_stopped(0.0, 2.0 / 60.0).is_some(),
            "five seconds at a standstill"
        );
    }

    /// A trip driven stop by stop: the first stop tells its departure only, the last its
    /// arrival only, a stop driven past is missed, a late arrival says so - and the file
    /// has it all at every stop.
    #[test]
    fn the_log_has_every_stop_with_its_times() {
        let t0 = 8.0 * 3600.0;
        let trips = [
            trip(&[
                ("Metro Mlociny", t0),
                ("Zajezdnia", t0 + 300.0),
                ("Prozy", t0 + 600.0),
                ("Muzealna", t0 + 900.0),
            ]),
            trip(&[("Muzealna", t0 + 1200.0), ("Metro Mlociny", t0 + 2100.0)]),
        ];
        let dir = std::env::temp_dir().join(format!("omsi-journey-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut j = Journey::new(
            ("5".into(), "1".into(), 0),
            &trips,
            "Driver Test | Grundorf | MAN SD77 | 1989-05-30",
            dir.clone(),
        );
        assert!(j.arrived((0, 0), 20.0));
        assert!(!j.arrived((0, 0), 30.0), "the first arrival counts");
        assert!(j.left((0, 0), (20.0, 57.0)));
        j.write();
        let path = j.path.clone().expect("written");
        assert!(std::fs::read_to_string(&path).unwrap().contains("08:00:57"));
        // four minutes late at the second stop, past the third, early at the last
        assert!(j.arrived((0, 1), 240.0));
        assert!(j.left((0, 1), (240.0, 270.0)));
        assert!(j.arrived((0, 3), -30.0));
        j.write();
        let text = std::fs::read_to_string(&path).unwrap();
        let line = |name: &str| {
            text.lines()
                .find(|l| l.starts_with(name))
                .unwrap_or_else(|| panic!("no {name} in\n{text}"))
                .to_string()
        };
        assert!(
            text.contains("Line 5, tour 1")
                && text.contains("Driver Test")
                && text.contains("Trip 1  |  5 to Muzealna  |  08:00:00"),
            "{text}"
        );
        assert!(
            line("Metro Mlociny").contains("08:00:00  08:00:57  +00:00:57"),
            "{text}"
        );
        assert!(line("Metro Mlociny").ends_with("OK"), "{text}");
        assert!(
            line("Zajezdnia").contains("08:05:00  08:09:00  +00:04:00"),
            "{text}"
        );
        assert!(
            line("Zajezdnia").contains("08:05:00  08:09:30  +00:04:30"),
            "{text}"
        );
        assert!(line("Zajezdnia").ends_with("late"), "{text}");
        assert!(line("Prozy").ends_with("missed"), "{text}");
        assert!(
            line("Muzealna").contains("08:15:00  08:14:30  -00:00:30"),
            "{text}"
        );
        assert!(
            !text.contains("Trip 2"),
            "a trip not begun is not in it yet: {text}"
        );
        assert!(
            text.contains("Stops served: 3, late: 1, left early: 0"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
        // the trip's summary: every stop, by its arrival (the first by its departure), the
        // odometer where it was read
        j.odometer((0, 0), 1234.0);
        j.odometer((0, 1), 1235.25);
        j.odometer((0, 3), 1236.5);
        j.trip_ended(0, None, |_| false, km);
        let s = j.take_summary().expect("a summary");
        assert!(j.take_summary().is_none() && j.last_summary().is_some());
        assert_eq!(s.rows.len(), 4);
        assert_eq!(
            s.rows[0],
            [
                "Metro Mlociny".to_string(),
                "08:00:00".into(),
                "08:00:57".into(),
                "+00:00:57".into(),
                "On time".into(),
                "1234.0 km".into()
            ]
        );
        assert_eq!(s.rows[2][2], "", "passed by");
        assert_eq!(
            (
                s.rows[1][4].as_str(),
                s.rows[2][4].as_str(),
                s.rows[3][4].as_str()
            ),
            ("Delayed", "Not served", "On time")
        );
        assert_eq!(s.served, (3, 4));
        assert_eq!(s.on_time, 2, "late at Zajezdnia");
        assert_eq!(s.driven, Some(813.0));
        assert_eq!(s.km, Some(2.5));
        let t = s.text();
        assert!(
            t.contains("Zajezdnia")
                && t.contains("+00:04:00")
                && t.contains("1235.2 km")
                && t.contains("Stops served: 3 of 4, 2.5 km"),
            "{t}"
        );
        let saved = s.save().expect("saved");
        assert!(saved.starts_with(&dir) && std::fs::read_to_string(&saved).unwrap() == t);
        let _ = std::fs::remove_dir_all(&dir);
        // a duty taken up at its second trip: the first is not in it
        let mut j = Journey::new(("5".into(), "1".into(), 0), &trips, "Grundorf", dir.clone());
        assert!(j.arrived((1, 0), -60.0));
        let text = j.text();
        assert!(
            text.contains("Trip 2  |  5 to Muzealna  |  08:20:00") && !text.contains("Trip 1"),
            "{text}"
        );
    }

    /// #4638: a game continued from a save keeps the stops served before it. It began an
    /// empty log, and the trip's summary said "Not served" at each of them.
    #[test]
    fn a_continued_game_keeps_the_stops_served_before_the_save() {
        let trips = [
            trip(&[("Depot", 0.0), ("Market", 60.0), ("Muzealna", 120.0)]),
            trip(&[("Muzealna", 600.0), ("Market", 660.0), ("Depot", 720.0)]),
        ];
        let mut before = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
        before.left((0, 0), (0.0, 5.0));
        before.left((0, 1), (30.0, 40.0));
        before.arrived((0, 2), 50.0);
        before.left((1, 0), (0.0, 10.0));
        before.odometer((1, 0), 12.5);
        before.arrived((1, 1), 20.0);
        before.odometer((1, 1), 13.1);
        let saved = before.saved_text();

        // the game continued: its duty begins at the trip under way, the tour's second
        let mut slot = Journey::from_saved(&saved);
        assert_eq!(
            slot.as_ref().map(|j| j.saved_text()),
            Some(saved.clone()),
            "a log not yet taken up is saved again as it was"
        );
        let duty = PlayerDuty::new("5".into(), "1".into(), trips[1..].to_vec(), 0, 1, false);
        note(&mut slot, &duty, (0, 1), None, 0.0, Path::new(""), || {
            "Test".into()
        });
        let j = slot.as_mut().expect("the duty's log");
        j.arrived((0, 2), 15.0);
        j.odometer((0, 2), 13.8);
        j.trip_ended(0, None, |_| false, km);
        let s = j.take_summary().expect("the trip's summary");
        let status: Vec<&str> = s.rows.iter().map(|r| r[4].as_str()).collect();
        assert_eq!(status, ["On time", "On time", "On time"], "{s:?}");
        assert_eq!(s.served, (3, 3));
        assert_eq!(
            s.rows[0][2],
            hms(610.0),
            "departed from the first stop before the save"
        );
        assert_eq!(s.rows[1][2], hms(680.0));
        assert_eq!(s.rows[0][5], km(12.5));
        assert!(s.km.is_some_and(|k| (k - 1.3).abs() < 1e-9), "{:?}", s.km);
    }

    /// A saved log goes only to the line and tour it was saved on.
    #[test]
    fn a_saved_log_is_not_taken_up_by_another_duty() {
        let trips = [trip(&[("First", 0.0), ("Last", 60.0)])];
        let mut before = Journey::new(("5".into(), "1".into(), 0), &trips, "Test", PathBuf::new());
        before.left((0, 0), (0.0, 0.0));
        let saved = before.saved_text();
        for (line, tour) in [("7", "1"), ("5", "2")] {
            let mut slot = Journey::from_saved(&saved);
            let duty = PlayerDuty::new(line.into(), tour.into(), trips.to_vec(), 0, 0, false);
            note(&mut slot, &duty, (0, 0), None, 0.0, Path::new(""), || {
                "Test".into()
            });
            let j = slot.as_mut().expect("the duty's log");
            j.arrived((0, 1), 0.0);
            j.trip_ended(0, None, |_| false, km);
            let s = j.take_summary().expect("the trip's summary");
            assert_eq!(s.served, (1, 2), "line {line} tour {tour}");
        }
        assert!(Journey::from_saved("not a log").is_none());
    }

    /// A breakdown's delay is told in the summary and costs no punctuality; what the bus is
    /// late beyond it does, and what it makes up excuses nothing later on.
    #[test]
    fn a_breakdown_excuses_its_delay_and_no_more() {
        let row = |stop: usize| Row {
            trip: 0,
            stop,
            name: format!("S{stop}"),
            plan: (stop as f64 * 300.0, stop as f64 * 300.0),
            arrived: None,
            left: None,
            first: stop == 0,
            last: stop == 4,
            odo: None,
            excused: 0.0,
        };
        let mut j = Journey {
            key: ("5".into(), "1".into(), 0),
            head: String::new(),
            trips: vec![TripName::default()],
            rows: (0..5).map(row).collect(),
            dir: std::env::temp_dir(),
            path: None,
            ready: None,
            last: None,
            still: 0.0,
            resume: None,
            taken_at: None,
            excused: 0.0,
        };
        j.left((0, 0), (0.0, 0.0));
        j.broken_down(900.0);
        assert!(j.arrived((0, 1), 900.0));
        assert_eq!(j.own_lateness((0, 1), 900.0), 0.0);
        j.left((0, 1), (900.0, 900.0));
        j.arrived((0, 2), 1500.0);
        assert_eq!(j.own_lateness((0, 2), 1500.0), 600.0);
        // (made up at a long stand, then late anew)
        j.left((0, 2), (1500.0, 0.0));
        j.arrived((0, 3), 400.0);
        assert_eq!(j.own_lateness((0, 3), 400.0), 400.0);
        j.left((0, 3), (400.0, 0.0));
        j.arrived((0, 4), 0.0);
        let s = j
            .trip_ended(0, None, |_| false, |km| km.to_string())
            .unwrap();
        assert_eq!((s.breakdown, s.on_time), (900.0, 3));
        let note = s.note(Part::Punctuality);
        assert!(
            note.contains(&("Delayed by a breakdown", "15 min".to_string())),
            "{note:?}"
        );
    }
}
