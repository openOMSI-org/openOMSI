//! Events near a stop (`PeopleSim::events`, #5340): a match or a concert that people ride to
//! before it begins and leave together once it has ended. From the map's `events.txt`, at
//! random on some days (both with the setting "Events at stops"), or set by the player for the
//! present drive.

use super::*;
use std::path::Path;

const DAY: f64 = 86_400.0;
/// They ride there within this time before it begins (s).
const BEFORE: f64 = 3600.0;
/// The last have left the place this long after the end (s).
const AFTER: f64 = 45.0 * 60.0;
/// One day in so many has a random event.
const ONE_DAY_IN: u64 = 3;
/// The most people an event may have.
pub const MOST: u32 = 400;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Event {
    /// What it is called (may be empty).
    pub name: String,
    pub stops: Vec<String>,
    /// Seconds of the day.
    pub begin: f64,
    pub end: f64,
    pub people: u32,
    /// Set by the player.
    pub own: bool,
    /// Day it begins on (YYYYMMDD; 0 if unscheduled).
    date: i32,
    /// How many have set out for it, and how many have come back to a stop.
    gone_there: u32,
    left: u32,
}

/// The days an event of the file is on.
#[derive(Clone, Debug, PartialEq)]
enum Days {
    All,
    /// Monday (0) to Sunday (6).
    Week(Vec<i32>),
    /// YYYYMMDD
    Date(i32),
}

impl Days {
    /// `1` to `7` (Monday to Sunday, `67`: at the weekend), a date `20270514`, or nothing.
    fn from(s: &str) -> Option<Days> {
        let s = s.trim();
        if s.is_empty() {
            return Some(Days::All);
        }
        let n: i32 = s.parse().ok()?;
        if s.len() == 8 {
            return Some(Days::Date(n));
        }
        let days: Vec<i32> = s.bytes().map(|b| b as i32 - '1' as i32).collect();
        (days.iter().all(|d| (0..7).contains(d))).then_some(Days::Week(days))
    }

    fn on(&self, date: i32, weekday: i32) -> bool {
        match self {
            Days::All => true,
            Days::Week(d) => d.contains(&weekday),
            Days::Date(d) => *d == date,
        }
    }
}

/// `h:mm` as seconds of the day.
fn clock(s: &str) -> Option<f64> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m) = (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some((h * 3600 + m * 60) as f64)
}

/// `events.txt`: `[event]`, then its name, its stops (`;` between them), when it begins and
/// ends, how many people come, and on which days.
fn listed(f: &omsi_cfg::CfgFile) -> Vec<(Event, Days)> {
    let mut r = f.reader();
    let mut out = Vec::new();
    while let Some(k) = r.next_keyword() {
        if k != "event" {
            continue;
        }
        let name = r.str().trim().to_string();
        let stops: Vec<String> = (r.str().split(';'))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let (begin, end) = (clock(r.str()), clock(r.str()));
        let people = r.str().trim().parse::<u32>().unwrap_or(0).min(MOST);
        let days = Days::from(r.str());
        if let (Some(begin), Some(end), Some(days)) = (begin, end, days)
            && !stops.is_empty()
            && people > 0
        {
            let e = Event {
                name,
                stops,
                begin,
                end,
                people,
                ..Default::default()
            };
            out.push((e, days));
        }
    }
    out
}

fn read(map_dir: &Path) -> Vec<(Event, Days)> {
    let path = omsi_cfg::resolve_path(map_dir, "events.txt");
    omsi_cfg::CfgFile::read(&path).map_or_else(|_| Vec::new(), |f| listed(&f))
}

/// The random event of `date` on a map with these `stops`, if it has one. The same whenever
/// it is asked for, so that a player told of it can pick the duty that goes there.
fn random(date: i32, stops: &[String]) -> Option<Event> {
    let roll = |k: u64| omsi_script::mix_seed((date as u64) << 8 | k);
    if stops.is_empty() || roll(0) % ONE_DAY_IN != 0 {
        return None;
    }
    // (15:00 to 20:30 in half hours, for an hour and a half to three hours)
    let begin = 15.0 * 3600.0 + (roll(1) % 12) as f64 * 1800.0;
    let end = begin + (3 + roll(2) % 4) as f64 * 1800.0;
    Some(Event {
        stops: vec![stops[roll(3) as usize % stops.len()].clone()],
        begin,
        end: end % DAY,
        people: 30 + (roll(4) % 10) as u32 * 10,
        ..Default::default()
    })
}

/// Days since 1970-01-01 for `YYYYMMDD` (Howard Hinnant's `days_from_civil`).
pub(super) fn day_number(date: i32) -> i32 {
    let y = date / 10_000 - i32::from((date / 100) % 100 <= 2);
    let m = (date / 100) % 100;
    let d = date % 100;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `(YYYYMMDD, weekday)` shifted by `days` using `SimClock`'s calendar.
fn shift_date(date: i32, days: i32) -> (i32, i32) {
    let mut c = crate::clock::SimClock::default();
    c.set_date(date / 10_000, (date / 100) % 100, date % 100);
    for _ in 0..days.abs() {
        if days < 0 {
            c.prev_day();
        } else {
            c.next_day();
        }
    }
    (c.date_code(), c.weekday())
}

impl Event {
    fn at(&self, s: &PaxStop) -> bool {
        self.stops.iter().any(|n| s.is_named(n))
    }

    /// End time on the clock of `self.date` (past `DAY` when it crosses midnight).
    fn end_time(&self) -> f64 {
        if self.end < self.begin {
            self.end + DAY
        } else {
            self.end
        }
    }

    /// Seconds since 00:00 on `self.date` (falls back to `now` when unscheduled).
    fn clock_from(&self, date: i32, now: f64) -> f64 {
        if self.date == 0 || date == 0 {
            return now;
        }
        (day_number(date) - day_number(self.date)) as f64 * DAY + now
    }

    fn still_active(&self, date: i32, now: f64) -> bool {
        self.clock_from(date, now) <= self.end_time() + AFTER
    }

    fn not_over(&self, date: i32, now: f64) -> bool {
        self.clock_from(date, now) < self.end_time() + AFTER
    }

    fn leaving_window(&self, date: i32, now: f64) -> bool {
        let past = if self.date == 0 || date == 0 {
            (now - self.end).rem_euclid(DAY)
        } else {
            self.clock_from(date, now) - self.end_time()
        };
        (0.0..=AFTER).contains(&past)
    }

    /// How many are still to set out for it at `(date, now)`.
    fn coming(&self, date: i32, now: f64, scale: f32) -> u32 {
        if self.own {
            return 0;
        }
        let ahead = if self.date == 0 || date == 0 {
            (self.begin - now).rem_euclid(DAY)
        } else {
            self.begin - self.clock_from(date, now)
        };
        if !(0.0..=BEFORE).contains(&ahead) {
            return 0;
        }
        self.scaled(scale).saturating_sub(self.gone_there)
    }

    /// How many are still to come to its stops at `(date, now)`, after the end.
    fn leaving(&self, date: i32, now: f64, scale: f32) -> u32 {
        if !self.leaving_window(date, now) {
            return 0;
        }
        self.scaled(scale).saturating_sub(self.left)
    }

    fn scaled(&self, scale: f32) -> u32 {
        (self.people as f32 * scale.clamp(0.0, 1.0)).round() as u32
    }
}

#[derive(Clone, Debug, Default)]
pub struct Events {
    /// The setting "Events at stops": the map's and random ones.
    pub on: bool,
    /// Today (YYYYMMDD, Monday 0) and the player's passengers setting, from the app.
    pub date: i32,
    pub weekday: i32,
    pub scale: f32,
    today: Vec<Event>,
    /// What `today` was made for: `(date, on, near_midnight)`.
    made: Option<(i32, bool, bool)>,
    /// Those the player has not been told of yet.
    news: Vec<Event>,
}

impl Events {
    pub fn today(&self) -> &[Event] {
        &self.today
    }

    /// An event to tell the player of.
    pub fn take_news(&mut self) -> Option<Event> {
        self.news.pop()
    }

    /// The player has one end at `stop` at `end`, with `people`; asked again, not any more.
    pub fn set_own(&mut self, stop: &str, end: f64, people: u32) {
        let n = self.today.len();
        self.today.retain(|e| !(e.own && e.stops[0] == stop));
        if self.today.len() == n {
            let raw_begin = end - 7200.0;
            let date = if self.date == 0 {
                0
            } else {
                shift_date(self.date, raw_begin.div_euclid(DAY) as i32).0
            };
            self.today.push(Event {
                stops: vec![stop.to_string()],
                begin: raw_begin.rem_euclid(DAY),
                end: end.rem_euclid(DAY),
                people: people.min(MOST),
                own: true,
                date,
                ..Default::default()
            });
        }
    }

    /// How many more people than usual want to wait at `s`, counting the `waiting` event
    /// passengers already there for a leaving event so each arrival does not shrink the target.
    pub(super) fn crowd(&self, s: &PaxStop, now: f64, waiting: usize) -> usize {
        let mut leaving = 0u32;
        let mut any_after = false;
        let mut coming = 0u32;
        for e in &self.today {
            if e.at(s) {
                if e.leaving_window(self.date, now) {
                    any_after = true;
                    leaving += e.leaving(self.date, now, self.scale);
                }
                continue;
            }
            let rides = s.dests.iter().any(|(d, _)| e.stops.contains(d));
            let n = e.coming(self.date, now, self.scale);
            if n > 0 && rides {
                coming += n.min(4);
            }
        }
        leaving as usize + if any_after { waiting } else { 0 } + coming as usize
    }

    /// Somebody has come to `s`, bound for `dest`. Returns whether they came for a leaving
    /// event at `s`.
    pub(super) fn came(&mut self, s: &PaxStop, dest: Option<&str>, now: f64) -> bool {
        let (date, scale) = (self.date, self.scale);
        for e in &mut self.today {
            if e.at(s) && e.leaving(date, now, scale) > 0 {
                e.left += 1;
                return true;
            }
            if dest.is_some_and(|d| e.stops.iter().any(|x| x == d.trim()))
                && e.coming(date, now, scale) > 0
            {
                e.gone_there += 1;
                return false;
            }
        }
        false
    }

    /// Which of `dests` people ride to an event for now.
    pub(super) fn draws(&self, dests: &[(&String, f32)], now: f64) -> Option<String> {
        let to = |e: &&Event| e.coming(self.date, now, self.scale) > 0;
        self.today.iter().filter(to).find_map(|e| {
            let d = dests
                .iter()
                .find(|(n, _)| e.stops.iter().any(|x| x == n.trim()))?;
            Some(d.0.clone())
        })
    }
}

impl PeopleSim {
    fn event_stop_names(&self, world: &dyn World) -> Vec<String> {
        // (from all stops the timetable serves: those near the player change with the
        // drive; without a timetable any stop)
        let mut names: Vec<String> = match &self.stop_targets {
            Some(t) => t
                .values()
                .flatten()
                .map(|x| x.0.trim().to_string())
                .collect(),
            None => world
                .bus_stops()
                .iter()
                .map(|s| s.3.trim().to_string())
                .collect(),
        };
        names.retain(|n| !n.is_empty());
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Today's events, made anew when the day, the setting or the lead-in before midnight changes.
    pub(super) fn events_tick(&mut self, world: &dyn World) {
        if self.mirror || self.avatar_only {
            return;
        }
        let near_midnight = self.time_of_day >= DAY - BEFORE;
        let want = (self.events.date, self.events.on, near_midnight);
        if self.events.made == Some(want) || self.stops.is_empty() || self.events.date == 0 {
            return;
        }
        self.events.made = Some(want);
        self.events.news.clear();
        if !self.events.on {
            self.events.today.retain(|e| e.own);
            return;
        }
        let (date, weekday) = (self.events.date, self.events.weekday);
        let now = self.time_of_day;
        let kept: Vec<Event> = self
            .events
            .today
            .drain(..)
            .filter(|e| {
                if e.own {
                    e.date == 0 || e.date >= date || e.still_active(date, now)
                } else {
                    e.date == date || e.still_active(date, now)
                }
            })
            .collect();
        let listed_all = read(world.map_dir());
        let (prev_date, prev_weekday) = shift_date(date, -1);
        let (next_date, next_weekday) = shift_date(date, 1);
        let mut cached_names: Option<Vec<String>> = None;
        let mut day_events = |d: i32, wd: i32| -> Vec<Event> {
            let mut out: Vec<Event> = listed_all
                .iter()
                .filter(|(_, days)| days.on(d, wd))
                .map(|(e, _)| Event {
                    date: d,
                    ..e.clone()
                })
                .collect();
            if out.is_empty() {
                let names = cached_names.get_or_insert_with(|| self.event_stop_names(world));
                out.extend(random(d, names).map(|e| Event { date: d, ..e }));
            }
            out
        };
        let mut next: Vec<Event> = kept.iter().filter(|e| e.own).cloned().collect();
        let mut new_news: Vec<Event> = Vec::new();
        let same = |a: &Event, b: &Event| {
            a.own == b.own
                && a.date == b.date
                && a.name == b.name
                && a.stops == b.stops
                && a.begin == b.begin
                && a.end == b.end
        };
        let mut push = |e: Event, announce: bool| {
            if next.iter().any(|k| same(k, &e)) {
                return;
            }
            if let Some(prev) = kept.iter().find(|k| same(k, &e)) {
                next.push(prev.clone());
                return;
            }
            if announce && e.not_over(date, now) {
                new_news.push(e.clone());
            }
            next.push(e);
        };
        // Yesterday's events still running or in their AFTER window.
        for e in day_events(prev_date, prev_weekday) {
            if e.still_active(date, now) {
                push(e, true);
            }
        }
        // Today's events.
        for e in day_events(date, weekday) {
            push(e, true);
        }
        // Tomorrow's early events once their BEFORE window has opened.
        if near_midnight {
            for (e, days) in &listed_all {
                if e.begin < BEFORE && days.on(next_date, next_weekday) {
                    push(
                        Event {
                            date: next_date,
                            ..e.clone()
                        },
                        false,
                    );
                }
            }
        }
        self.events.today = next;
        self.events.news = new_news;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event() -> Event {
        Event {
            stops: vec!["Stadium".into()],
            begin: 20.0 * 3600.0,
            end: 22.0 * 3600.0,
            people: 100,
            ..Default::default()
        }
    }

    #[test]
    fn a_map_lists_its_events() {
        let text = "[event]\r\nCup\r\nStadium; North Gate\r\n20:00\r\n22:15\r\n250\r\n67\r\n\r\n\
                    [event]\r\nBroken\r\nStadium\r\n25:00\r\n22:15\r\n250\r\n\r\n";
        let l = listed(&omsi_cfg::CfgFile::from_str("events.txt", text));
        assert_eq!(l.len(), 1);
        let (e, days) = &l[0];
        assert_eq!((e.name.as_str(), e.stops.len(), e.people), ("Cup", 2, 250));
        assert_eq!(e.end, 22.25 * 3600.0);
        assert!(days.on(0, 5) && days.on(0, 6) && !days.on(0, 4));
    }

    #[test]
    fn the_days_of_an_event() {
        assert_eq!(Days::from(""), Some(Days::All));
        assert_eq!(Days::from("20270514"), Some(Days::Date(20_270_514)));
        assert_eq!((Days::from("08"), Days::from("Monday")), (None, None));
    }

    #[test]
    fn they_ride_there_before_and_leave_after() {
        let e = event();
        let h = |h: f64| h * 3600.0;
        assert_eq!(
            [e.coming(0, h(18.5), 1.0), e.coming(0, h(19.5), 1.0)],
            [0, 100]
        );
        assert_eq!(e.coming(0, h(20.5), 1.0), 0);
        assert_eq!(
            [e.leaving(0, h(21.9), 1.0), e.leaving(0, h(22.1), 0.5)],
            [0, 50]
        );
        assert_eq!(e.leaving(0, h(23.0), 1.0), 0);
        // past midnight
        let late = Event {
            end: h(23.9),
            ..event()
        };
        assert_eq!(late.leaving(0, h(0.1), 1.0), 100);
    }

    struct MapWorld {
        dir: std::path::PathBuf,
        bare: super::super::stuck_tests::Bare,
    }

    impl World for MapWorld {
        fn root(&self) -> &Path {
            self.bare.root()
        }
        fn map_dir(&self) -> &Path {
            &self.dir
        }
        fn walk_height(&self, x: f64, y: f64) -> Option<f64> {
            self.bare.walk_height(x, y)
        }
        fn walk_height_near(&self, x: f64, y: f64, z: f64) -> Option<f64> {
            self.bare.walk_height_near(x, y, z)
        }
        fn has_ground(&self, x: f64, y: f64) -> bool {
            self.bare.has_ground(x, y)
        }
        fn stop_exit_weight(&self, id: i64) -> f32 {
            self.bare.stop_exit_weight(id)
        }
        fn stop_enter(&self, id: i64) -> (f32, f32) {
            self.bare.stop_enter(id)
        }
        fn stop_side(&self, id: i64) -> f32 {
            self.bare.stop_side(id)
        }
        fn stop_length(&self, id: i64) -> f32 {
            self.bare.stop_length(id)
        }
        fn bus_stops(&self) -> &[(i64, DVec3, f64, String)] {
            self.bare.bus_stops()
        }
        fn waiting_places(&self) -> &[crate::world_data::WaitingPlace] {
            self.bare.waiting_places()
        }
        fn object_positions(&self) -> &crate::world_data::ObjectPlaces {
            self.bare.object_positions()
        }
        fn collision(&self) -> &Arc<crate::collision::CollisionWorld> {
            self.bare.collision()
        }
        fn parked_boxes(&self) -> &Arc<Vec<crate::collision::Obb>> {
            self.bare.parked_boxes()
        }
        fn tiles_generation(&self) -> u64 {
            self.bare.tiles_generation()
        }
    }

    fn temp_map_dir(tag: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("omsi-events-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("events.txt"), text).unwrap();
        dir
    }

    fn setup_stop(tag: &str, spots: usize, enter: f32) -> PeopleSim {
        let (mut h, _) = pax_stops::brt_tests::setup(tag, None);
        h.types = vec![h.people[0].ty.clone()];
        h.pool_types = 1;
        h.people.clear();
        h.map_humans_done = true;
        h.stop_targets = None;
        h.due_dests = None;
        h.density = 1.0;
        let stop = h.stops.get_mut(&42).unwrap();
        h.center = stop.pos;
        stop.name = "Stadium".into();
        stop.spots = (0..spots)
            .map(|k| WaitSpot {
                pos: stop.pos + DVec3::X * k as f64,
                face: 0.0,
                height: 0.0,
            })
            .collect();
        stop.taken = vec![false; spots];
        stop.enter_max = enter;
        stop.enter_min = enter;
        stop.factor = 1.0;
        stop.near = true;
        stop.clock_ms = 0.0;
        h
    }

    fn waiting_count(h: &PeopleSim, stop: i64) -> usize {
        h.people
            .iter()
            .filter(|p| matches!(&p.state, State::Pax(x) if x.stop == Some(stop)))
            .count()
    }

    #[test]
    fn a_leaving_event_gathers_the_full_crowd() {
        let world = super::super::stuck_tests::Bare::default();
        let mut h = setup_stop("event-full-crowd", 30, 0.0);
        h.events.on = true;
        h.events.date = 20_261_226;
        h.events.weekday = 5;
        h.events.scale = 1.0;
        h.time_of_day = 22.0 * 3600.0;
        h.events.set_own("Stadium", h.time_of_day, 20);
        // Spawn one by one while already at the stop (the path that stopped at 10).
        for _ in 0..25 {
            h.stops_tick(1.1, &world);
        }
        assert_eq!(waiting_count(&h, 42), 20);
        assert_eq!(h.stops[&42].want, 20);
        // Usual passengers are still kept on top of the event crowd.
        h.stops.get_mut(&42).unwrap().enter_min = 3.0;
        h.stops.get_mut(&42).unwrap().enter_max = 3.0;
        for _ in 0..5 {
            h.stops.get_mut(&42).unwrap().clock_ms = 15_001.0;
            h.stops_tick(0.1, &world);
        }
        assert_eq!(waiting_count(&h, 42), 23);
        // Once event riders leave the stop, the spent event does not spawn replacements.
        for i in (0..10).rev() {
            h.release(i);
            let p = h.people.swap_remove(i);
            h.retire(&p);
        }
        h.stops.get_mut(&42).unwrap().clock_ms = 15_001.0;
        h.stops_tick(0.1, &world);
        assert_eq!(waiting_count(&h, 42), 13);
    }

    #[test]
    fn a_midnight_crossing_event_fires_on_the_night_after() {
        let dir = temp_map_dir(
            "midnight-cross",
            "[event]\nMatch\nStadium\n22:00\n00:30\n20\n6\n",
        );
        let world = MapWorld {
            dir: dir.clone(),
            bare: Default::default(),
        };
        let mut h = setup_stop("event-midnight-cross", 30, 0.0);
        h.events.on = true;
        h.events.scale = 1.0;
        // Saturday 00:30 (2026-12-26 is Saturday, weekday 5): must not leave yet.
        (h.events.date, h.events.weekday) = (20_261_226, 5);
        h.time_of_day = 0.5 * 3600.0;
        h.events_tick(&world);
        let sat = h
            .events
            .today()
            .iter()
            .find(|e| e.name == "Match")
            .expect("Saturday match loaded");
        assert_eq!(sat.leaving(h.events.date, h.time_of_day, 1.0), 0);
        // Saturday 21:30: riders head to the match.
        h.time_of_day = 21.5 * 3600.0;
        h.events_tick(&world);
        let sat = h
            .events
            .today()
            .iter()
            .find(|e| e.name == "Match")
            .expect("Saturday match still loaded");
        assert_eq!(sat.coming(h.events.date, h.time_of_day, 1.0), 20);
        assert_eq!(sat.leaving(h.events.date, h.time_of_day, 1.0), 0);
        // Midnight rolls over to Sunday 00:00 -> 00:30: the Saturday match leaves now.
        (h.events.date, h.events.weekday) = (20_261_227, 6);
        h.time_of_day = 0.5 * 3600.0;
        h.events_tick(&world);
        let sun = h
            .events
            .today()
            .iter()
            .find(|e| e.name == "Match")
            .expect("Saturday match carried into Sunday");
        assert_eq!(sun.leaving(h.events.date, h.time_of_day, 1.0), 20);
        assert_eq!(sun.leaving(h.events.date, 1.25 * 3600.0, 1.0), 20);
        assert_eq!(sun.leaving(h.events.date, 1.26 * 3600.0, 1.0), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_daily_event_ending_late_does_not_spawn_twice_after_midnight() {
        let dir = temp_map_dir(
            "daily-late",
            "[event]\nConcert\nStadium\n21:00\n23:30\n20\n\n",
        );
        let world = MapWorld {
            dir: dir.clone(),
            bare: Default::default(),
        };
        let mut h = setup_stop("event-daily-late", 30, 0.0);
        h.events.on = true;
        h.events.scale = 1.0;
        // Day 1 at 23:30: spawn all 20 leaving passengers.
        (h.events.date, h.events.weekday) = (20_261_226, 5);
        h.time_of_day = 23.5 * 3600.0;
        h.events_tick(&world);
        for _ in 0..25 {
            h.stops_tick(1.1, &world);
        }
        assert_eq!(waiting_count(&h, 42), 20);
        // Riders board and leave before midnight.
        for i in (0..h.people.len()).rev() {
            h.release(i);
            let p = h.people.swap_remove(i);
            h.retire(&p);
        }
        // Day 2 at 00:05 (still inside Day 1's 45 min AFTER window): must not spawn again.
        (h.events.date, h.events.weekday) = (20_261_227, 6);
        h.time_of_day = 5.0 * 60.0;
        h.events_tick(&world);
        h.stops_tick(1.1, &world);
        assert_eq!(waiting_count(&h, 42), 0);
        assert_eq!(h.stops[&42].want, 0);
        // Day 2 at 23:30: the next day's concert leaves normally.
        h.time_of_day = 23.5 * 3600.0;
        h.events_tick(&world);
        for _ in 0..25 {
            h.stops_tick(1.1, &world);
        }
        assert_eq!(waiting_count(&h, 42), 20);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mirror_does_not_latch_events_made() {
        let dir = temp_map_dir("mirror", "[event]\nShow\nStadium\n20:00\n22:00\n20\n\n");
        let world = MapWorld {
            dir: dir.clone(),
            bare: Default::default(),
        };
        let mut h = setup_stop("event-mirror", 30, 0.0);
        h.events.on = true;
        h.events.scale = 1.0;
        (h.events.date, h.events.weekday) = (20_261_226, 5);
        h.time_of_day = 21.0 * 3600.0;
        h.mirror = true;
        h.events_tick(&world);
        assert!(h.events.today().is_empty());
        assert!(h.events.made.is_none());
        h.set_mirror(false);
        h.events_tick(&world);
        assert!(h.events.today().iter().any(|e| e.name == "Show"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_random_event_is_the_same_all_day() {
        let stops: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        let days: Vec<_> = (20_270_101..20_270_131)
            .map(|d| random(d, &stops))
            .collect();
        let again: Vec<_> = (20_270_101..20_270_131)
            .map(|d| random(d, &stops))
            .collect();
        assert_eq!(days, again);
        let some = days.iter().flatten().count();
        assert!((3..20).contains(&some), "{some} of 30 days");
        assert!(random(20_270_101, &[]).is_none());
    }

    #[test]
    fn the_players_own_event_is_taken_back() {
        let mut e = Events::default();
        e.set_own("Market", 100.0, 40);
        assert_eq!(
            (e.today()[0].people, e.today()[0].begin),
            (40, DAY - 7100.0)
        );
        e.set_own("Market", 200.0, 40);
        assert!(e.today().is_empty());
    }
}
