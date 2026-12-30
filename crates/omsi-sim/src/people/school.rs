//! School traffic (`PeopleSim::school`, the setting "Pupils on school days", #5339): on school
//! days small groups of young passengers wait for the bus to school in the morning, and at the
//! school's stop for the way home after lessons. Which stops are a school's says the map's
//! `schools.txt`, or else their names.

use super::*;
use std::collections::HashSet;
use std::path::Path;

/// Lessons begin and end then (s of the day), where the map says nothing else.
const BEGIN: f64 = 8.0 * 3600.0;
const END: f64 = 13.25 * 3600.0;
/// Pupils set out this long to that long before lessons begin (s).
const MORNING: (f64, f64) = (70.0 * 60.0, 15.0 * 60.0);
/// They are at the school's stop within this time of the end (s).
const HOME: f64 = 40.0 * 60.0;
/// A group that found no bus or no room is given up after this (s).
const GIVE_UP: f64 = 15.0 * 60.0;
/// How many groups a stop may see in a morning, and a school's stop after lessons.
const GROUPS: (u32, u32) = (2, 3);
/// The largest group.
const MOST: usize = 6;
/// Pupils are of these ages.
const AGES: std::ops::RangeInclusive<i32> = 6..=19;

/// A school: the stop next to it, and its hours.
#[derive(Clone, Debug, PartialEq)]
struct School {
    stop: String,
    begin: f64,
    end: f64,
}

#[derive(Clone, Debug, Default)]
pub struct SchoolTraffic {
    /// The setting "Pupils on school days".
    pub on: bool,
    /// Whether today is a school day (set by the app: the map's calendar).
    pub day: bool,
    /// Today's calendar day `(year, day_of_year)` (set by the app: the map's calendar).
    pub date: Option<(i32, i32)>,
    /// What `schools.txt` of the map names, once read (none: the names of the stops tell).
    listed: Option<Vec<School>>,
    salt: u64,
    /// The calendar day `come` belongs to.
    come_date: Option<(i32, i32)>,
    /// The groups that have come: the stop and which of its groups, morning or not.
    come: HashSet<(i64, u32, bool)>,
    next_look: f64,
}

/// `h:mm` as seconds of the day.
fn clock(s: &str) -> Option<f64> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m) = (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?);
    (h < 24 && m < 60).then_some((h * 3600 + m * 60) as f64)
}

/// `schools.txt`: `[school]`, then the stop's name, when lessons begin and when they end.
fn listed(f: &omsi_cfg::CfgFile) -> Vec<School> {
    let mut r = f.reader();
    let mut out = Vec::new();
    while let Some(k) = r.next_keyword() {
        if k == "school" {
            let stop = r.str().trim().to_string();
            let begin = clock(r.str()).unwrap_or(BEGIN);
            let end = clock(r.str()).unwrap_or(END);
            if !stop.is_empty() && begin < end {
                out.push(School { stop, begin, end });
            }
        }
    }
    out
}

fn read(map_dir: &Path) -> Vec<School> {
    let path = omsi_cfg::resolve_path(map_dir, "schools.txt");
    omsi_cfg::CfgFile::read(&path).map_or_else(|_| Vec::new(), |f| listed(&f))
}

/// Whether a stop is called after a school. (By whole words: a Schulstrasse is a street, a
/// Schulzenstrasse is not even that.)
fn names_a_school(stop: &str) -> bool {
    const WORDS: [&str; 22] = [
        "schule",
        "schulen",
        "schulzentrum",
        "gymnasium",
        "gesamtschule",
        "school",
        "schools",
        "college",
        "collège",
        "lycée",
        "lycee",
        "école",
        "ecole",
        "szkoła",
        "liceum",
        "škola",
        "skola",
        "skolan",
        "escuela",
        "instituto",
        "scuola",
        "liceo",
    ];
    let lower = stop.to_lowercase();
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| WORDS.contains(&w) || (w.ends_with("schule") && !w.ends_with("hochschule")))
}

/// When group `k` of stop `id` comes, within `len` seconds (the same all session).
fn moment(id: i64, k: u32, salt: u64, len: f64) -> f64 {
    let z = omsi_script::mix_seed(salt ^ (id as u64).rotate_left(17) ^ k as u64);
    (z >> 11) as f64 / (1u64 << 53) as f64 * len
}

/// Which of `groups` that come within `len` from `start` is due at `now`.
fn due(id: i64, groups: u32, salt: u64, (start, len): (f64, f64), now: f64) -> Option<u32> {
    (0..groups).find(|&k| {
        let at = start + moment(id, k, salt, len);
        (at..at + GIVE_UP).contains(&now)
    })
}

impl SchoolTraffic {
    /// The school whose stop is called `name` (or `alias`).
    fn of(&self, name: &str, alias: &str) -> Option<School> {
        match self.listed.as_deref() {
            Some(l) if !l.is_empty() => {
                let is = |x: &&School| x.stop == name.trim() || x.stop == alias.trim();
                l.iter().find(is).cloned()
            }
            _ => names_a_school(name).then(|| School {
                stop: name.to_string(),
                begin: BEGIN,
                end: END,
            }),
        }
    }

    /// Whether any school's morning window is open at `now`.
    fn morning_open(&self, now: f64) -> bool {
        let len = MORNING.0 - MORNING.1;
        let open = |begin: f64| {
            let start = begin - MORNING.0;
            (start..start + len + GIVE_UP).contains(&now)
        };
        match self.listed.as_deref() {
            Some(l) if !l.is_empty() => l.iter().any(|x| open(x.begin)),
            _ => open(BEGIN),
        }
    }
}

impl PeopleSim {
    /// Pupils come to the stops near the player (once a second is plenty).
    pub(super) fn school_tick(&mut self, world: &dyn World) {
        if !self.school.on || !self.school.day || self.mirror || self.avatar_only {
            self.school.come.clear();
            self.school.come_date = self.school.date;
            return;
        }
        if self.school.come_date != self.school.date {
            self.school.come.clear();
            self.school.come_date = self.school.date;
        }
        if self.time < self.school.next_look {
            return;
        }
        self.school.next_look = self.time + 1.0;
        if self.school.listed.is_none() {
            self.school.listed = Some(read(world.map_dir()));
            self.school.salt = self.rand();
        }
        let mut near: Vec<i64> = (self.stops.iter())
            .filter(|(_, s)| s.near)
            .map(|(id, _)| *id)
            .collect();
        near.sort_unstable();
        let now = self.time_of_day;
        for id in near {
            let salt = self.school.salt;
            let own = self
                .school
                .of(&self.stops[&id].name, &self.stops[&id].alias);
            let home = own.as_ref().and_then(|s| {
                let k = due(id, GROUPS.1, salt, (s.end, HOME), now)?;
                Some((k, self.draw_dest(id).0?))
            });
            let (k, morning, dest) = match home {
                Some((k, dest)) => (k, false, dest),
                None if own.is_none() => match self.way_to_school(id, now) {
                    Some((k, dest)) => (k, true, dest),
                    None => continue,
                },
                None => continue,
            };
            if self.school.come.contains(&(id, k, morning)) {
                continue;
            }
            // (not out of thin air in front of the player, unless there is no time left)
            let s = &self.stops[&id];
            if (s.pos - self.center).length() < 60.0 && self.seen(s.pos) {
                continue;
            }
            self.school.come.insert((id, k, morning));
            self.pupils_come(world, id, &dest);
        }
    }

    /// The group due at stop `id` in the morning, and the school's stop it goes to by a bus
    /// that calls here soon.
    fn way_to_school(&self, id: i64, now: f64) -> Option<(u32, String)> {
        if !self.school.morning_open(now) {
            return None;
        }
        let s = self.stops.get(&id)?;
        let soon = if self.stops_fill_by_numbers() {
            None
        } else {
            self.due_dests.as_ref().map(|d| d.get(&id))
        };
        let len = MORNING.0 - MORNING.1;
        s.dests.iter().find_map(|(name, _)| {
            if soon.is_some_and(|set| set.is_none_or(|x| !x.contains(name.trim()))) {
                return None;
            }
            // (the destinations are the timetable's names, the stops have their own)
            let school = (self.stops.values().find(|o| o.is_named(name)))
                .and_then(|o| self.school.of(&o.name, &o.alias))
                .or_else(|| self.school.of(name, ""))?;
            let start = school.begin - MORNING.0;
            Some((
                due(id, GROUPS.0, self.school.salt, (start, len), now)?,
                name.clone(),
            ))
        })
    }

    /// A group of pupils at stop `id`, bound for `dest`.
    fn pupils_come(&mut self, world: &dyn World, id: i64, dest: &str) {
        self.use_map_humans(world);
        let pool = self.pool_types.min(self.types.len());
        let young: Vec<usize> = (0..pool)
            .filter(|&k| {
                self.types[k]
                    .def
                    .age
                    .is_some_and(|a| AGES.contains(&(a as i32)))
            })
            .collect();
        if young.is_empty() {
            return;
        }
        // (the passengers setting thins them out as it does everybody)
        let size = 3 + self.rand() as usize % (MOST - 2);
        let size = (size as f32 * self.density.clamp(0.0, 1.0)).round() as usize;
        for _ in 0..size {
            let kind = young[self.rand() as usize % young.len()];
            let Some(i) = self.spawn_waiting_as(world, id, Some((kind, dest))) else {
                break;
            };
            if self.belongings {
                self.people[i].carry = Carry::Backpack;
            }
            if let Some(p) = self.pax_mut(i) {
                p.pupil = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_that_mean_a_school() {
        for s in [
            "Spektefeld Schulzentrum",
            "Grundschule Nord",
            "St. Mary's School",
            "Lycée",
        ] {
            assert!(names_a_school(s), "{s}");
        }
        for s in [
            "Schulzenstr",
            "Schulstraße",
            "Schulenburgbrücke",
            "Fachhochschule",
            "Markt",
        ] {
            assert!(!names_a_school(s), "{s}");
        }
    }

    #[test]
    fn a_map_lists_its_schools() {
        let text = "[school]\r\nMarkt\r\n7:45\r\n14:30\r\n\r\n[school]\r\nDorf\r\n\r\n\r\n";
        let l = listed(&omsi_cfg::CfgFile::from_str("schools.txt", text));
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].begin, l[0].end), (7.75 * 3600.0, 14.5 * 3600.0));
        assert_eq!(
            (l[1].stop.as_str(), l[1].begin, l[1].end),
            ("Dorf", BEGIN, END)
        );
        assert_eq!(
            (clock("24:00"), clock("7.30"), clock("0:05")),
            (None, None, Some(300.0))
        );
    }

    #[test]
    fn a_group_comes_within_its_time() {
        let at = |now| due(5, 1, 99, (1000.0, 600.0), now);
        let first = (0..4000)
            .map(|t| t as f64)
            .find(|t| at(*t).is_some())
            .unwrap();
        assert!((1000.0..1601.0).contains(&first));
        assert!(at(first + GIVE_UP + 1.0).is_none() && at(999.0).is_none());
        assert_ne!(moment(5, 0, 99, 600.0), moment(5, 1, 99, 600.0));
    }

    fn stop(name: &str, pos: DVec3, near: bool, dests: Vec<(&str, f32)>) -> PaxStop {
        PaxStop {
            name: name.into(),
            alias: String::new(),
            pos,
            heading: 0.0,
            side: 0,
            gather: DVec3::ZERO,
            spots: Vec::new(),
            taken: Vec::new(),
            enter_max: 1.0,
            enter_min: 0.0,
            length: 30.0,
            lane: None,
            was_near: false,
            near,
            out_of_reach: 0.0,
            clock_ms: 0.0,
            want: 0,
            factor: 1.0,
            buses: Vec::new(),
            dests: dests.into_iter().map(|(n, w)| (n.into(), w)).collect(),
            lines: Vec::new(),
        }
    }

    #[test]
    fn come_resets_across_consecutive_school_days() {
        let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
        h.map_humans_done = true;
        h.school.on = true;
        h.school.day = true;
        h.school.date = Some((2026, 150));
        h.school.listed = Some(Vec::new());
        h.school.salt = 42;
        h.stops.insert(
            1,
            stop(
                "Grundschule Nord",
                DVec3::new(200.0, 0.0, 0.0),
                true,
                vec![("Markt", 1.0)],
            ),
        );
        let world = super::super::stuck_tests::Bare::default();
        let at = END + moment(1, 0, h.school.salt, HOME);
        let k = due(1, GROUPS.1, h.school.salt, (END, HOME), at + 1.0).unwrap();
        h.time_of_day = at + 1.0;

        // First school day: group arrives and is recorded.
        h.school_tick(&world);
        assert!(h.school.come.contains(&(1, k, false)));
        assert_eq!(h.school.come_date, Some((2026, 150)));

        // Later on the same school day: entry stays recorded.
        h.time = 2.0;
        h.time_of_day = at + 10.0;
        h.school_tick(&world);
        assert!(h.school.come.contains(&(1, k, false)));

        // Next consecutive school day (before lessons end): come is cleared.
        h.school.date = Some((2026, 151));
        h.time = 4.0;
        h.time_of_day = 60.0;
        h.school_tick(&world);
        assert!(h.school.come.is_empty());
        assert_eq!(h.school.come_date, Some((2026, 151)));

        // Afternoon of the next school day: group can arrive again.
        h.time = 6.0;
        h.time_of_day = at + 1.0;
        h.school_tick(&world);
        assert!(h.school.come.contains(&(1, k, false)));
    }

    #[test]
    fn way_to_school_skips_outside_morning_window() {
        let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
        h.school.listed = Some(Vec::new());
        h.school.salt = 42;
        h.stops.insert(
            1,
            stop("Markt", DVec3::ZERO, true, vec![("Grundschule Nord", 1.0)]),
        );
        h.stops.insert(
            2,
            stop(
                "Grundschule Nord",
                DVec3::new(500.0, 0.0, 0.0),
                false,
                vec![],
            ),
        );
        let start = BEGIN - MORNING.0;
        let len = MORNING.0 - MORNING.1;
        let at = start + moment(1, 0, h.school.salt, len);
        assert!(!h.school.morning_open(start - 1.0));
        assert!(!h.school.morning_open(start + len + GIVE_UP));
        assert!(h.school.morning_open(at + 1.0));
        assert_eq!(h.way_to_school(1, start - 1.0), None);
        assert_eq!(h.way_to_school(1, start + len + GIVE_UP), None);
        assert_eq!(
            h.way_to_school(1, at + 1.0).map(|(_, d)| d),
            Some("Grundschule Nord".into())
        );

        // Listed school hours override the default morning window.
        h.school.listed = Some(vec![School {
            stop: "Grundschule Nord".into(),
            begin: 10.0 * 3600.0,
            end: 15.0 * 3600.0,
        }]);
        assert!(!h.school.morning_open(at + 1.0));
        assert_eq!(h.way_to_school(1, at + 1.0), None);
        let listed_start = 10.0 * 3600.0 - MORNING.0;
        let listed_at = listed_start + moment(1, 0, h.school.salt, len);
        assert!(h.school.morning_open(listed_at + 1.0));
        assert_eq!(
            h.way_to_school(1, listed_at + 1.0).map(|(_, d)| d),
            Some("Grundschule Nord".into())
        );
    }
}
