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

impl Event {
    fn at(&self, s: &PaxStop) -> bool {
        self.stops.iter().any(|n| s.is_named(n))
    }

    /// How many are still to set out for it at `now`.
    fn coming(&self, now: f64, scale: f32) -> u32 {
        let ahead = (self.begin - now).rem_euclid(DAY);
        if self.own || ahead > BEFORE {
            return 0;
        }
        self.scaled(scale).saturating_sub(self.gone_there)
    }

    /// How many are still to come to its stops at `now`, after the end.
    fn leaving(&self, now: f64, scale: f32) -> u32 {
        if (now - self.end).rem_euclid(DAY) > AFTER {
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
    /// What `today` was made for.
    made: Option<(i32, bool)>,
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
            self.today.push(Event {
                stops: vec![stop.to_string()],
                begin: (end - 7200.0).rem_euclid(DAY),
                end: end.rem_euclid(DAY),
                people: people.min(MOST),
                own: true,
                ..Default::default()
            });
        }
    }

    /// How many more people than usual want to wait at `s`, bound for one of `dests`.
    pub(super) fn crowd(&self, s: &PaxStop, now: f64) -> usize {
        let n: u32 = (self.today.iter())
            .map(|e| {
                if e.at(s) {
                    return e.leaving(now, self.scale);
                }
                let rides = |e: &Event| s.dests.iter().any(|(d, _)| e.stops.contains(d));
                match e.coming(now, self.scale) {
                    n if n > 0 && rides(e) => n.min(4),
                    _ => 0,
                }
            })
            .sum();
        n as usize
    }

    /// Somebody has come to `s`, bound for `dest`.
    pub(super) fn came(&mut self, s: &PaxStop, dest: Option<&str>, now: f64) {
        for e in &mut self.today {
            if e.at(s) && e.leaving(now, self.scale) > 0 {
                e.left += 1;
                return;
            }
            if dest.is_some_and(|d| e.stops.iter().any(|x| x == d.trim()))
                && e.coming(now, self.scale) > 0
            {
                e.gone_there += 1;
                return;
            }
        }
    }

    /// Which of `dests` people ride to an event for now.
    pub(super) fn draws(&self, dests: &[(&String, f32)], now: f64) -> Option<String> {
        let to = |e: &&Event| e.coming(now, self.scale) > 0;
        self.today.iter().filter(to).find_map(|e| {
            let d = dests
                .iter()
                .find(|(n, _)| e.stops.iter().any(|x| x == n.trim()))?;
            Some(d.0.clone())
        })
    }
}

impl PeopleSim {
    /// Today's events, made anew when the day or the setting changes.
    pub(super) fn events_tick(&mut self, world: &dyn World) {
        let want = (self.events.date, self.events.on);
        if self.events.made == Some(want) || self.stops.is_empty() || self.events.date == 0 {
            return;
        }
        self.events.made = Some(want);
        self.events.today.retain(|e| e.own);
        self.events.news.clear();
        if !self.events.on || self.mirror || self.avatar_only {
            return;
        }
        let (date, weekday) = (self.events.date, self.events.weekday);
        let mut new: Vec<Event> = (read(world.map_dir()).into_iter())
            .filter(|(_, d)| d.on(date, weekday))
            .map(|(e, _)| e)
            .collect();
        if new.is_empty() {
            // (from all stops the timetable serves: those near the player change with the
            // drive; without a timetable any stop)
            let mut names: Vec<String> = match &self.stop_targets {
                Some(t) => t
                    .values()
                    .flatten()
                    .map(|x| x.0.trim().to_string())
                    .collect(),
                None => (world.bus_stops().iter())
                    .map(|s| s.3.trim().to_string())
                    .collect(),
            };
            names.retain(|n| !n.is_empty());
            names.sort_unstable();
            names.dedup();
            new.extend(random(date, &names));
        }
        // (nothing to tell of one that is over)
        let now = self.time_of_day;
        let over = |e: &&Event| e.end < e.begin || now < e.end + AFTER;
        self.events.news = new.iter().filter(over).cloned().collect();
        self.events.today.extend(new);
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
        assert_eq!([e.coming(h(18.5), 1.0), e.coming(h(19.5), 1.0)], [0, 100]);
        assert_eq!(e.coming(h(20.5), 1.0), 0);
        assert_eq!([e.leaving(h(21.9), 1.0), e.leaving(h(22.1), 0.5)], [0, 50]);
        assert_eq!(e.leaving(h(23.0), 1.0), 0);
        // past midnight
        let late = Event {
            end: h(23.9),
            ..event()
        };
        assert_eq!(late.leaving(h(0.1), 1.0), 100);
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
