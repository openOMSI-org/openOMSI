//! A day of driving: the trips the game marked become the day's report, its pay and what
//! people think of the driver.

use super::day::{Dice, after, weekday};
use super::*;

/// How the day's marks are read, after an incident.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    LateIsFine,
    PunctualTwice,
    SmoothTwice,
    SafeTwice,
    /// Reputation moves twice as much, both ways.
    Inspected,
    /// One trip more, paid better.
    Longer,
}

/// The parts of a trip's mark, 0 to 100; none where there was nothing to judge.
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Marks {
    pub punctuality: Option<f64>,
    pub smoothness: Option<f64>,
    pub safety: Option<f64>,
    pub passengers: Option<f64>,
    pub tickets: Option<f64>,
}

impl Marks {
    /// The mark under the day's rules, with the weights of the game's own.
    fn total(&self, rules: &[Rule]) -> Option<f64> {
        let has = |r| rules.contains(&r);
        let twice = |on: bool| if on { 2.0 } else { 1.0 };
        let punctual = if has(Rule::LateIsFine) {
            0.0
        } else {
            35.0 * twice(has(Rule::PunctualTwice))
        };
        let parts = [
            (self.punctuality, punctual),
            (self.smoothness, 25.0 * twice(has(Rule::SmoothTwice))),
            (self.safety, 20.0 * twice(has(Rule::SafeTwice))),
            (self.passengers, 10.0),
            (self.tickets, 10.0),
        ];
        let (sum, weight) = parts
            .iter()
            .filter_map(|(p, w)| p.map(|p| (p * w, *w)))
            .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        (weight > 0.0).then(|| sum / weight)
    }
}

/// A trip the game finished and marked, as the launcher's logbook reads it.
#[derive(Clone, Default, Debug)]
pub struct Trip {
    pub time: u64,
    pub map: String,
    pub line: String,
    pub tour: String,
    pub terminus: String,
    /// Its place in the tour, from 1; 0 when the game did not say.
    pub number: usize,
    pub metres: f64,
    pub served: i32,
    pub stops: i32,
    pub total: f64,
    pub marks: Marks,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Driven {
    pub time: u64,
    pub terminus: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub number: usize,
    pub metres: f64,
    pub served: i32,
    pub stops: i32,
    /// The mark the game gave, then the day's.
    pub total: f64,
    pub mark: f64,
    pub marks: Marks,
    /// Called unfair by the player: it counts for nothing.
    pub unfair: bool,
    pub by: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Active {
    pub shift: Shift,
    pub started: u64,
    /// The company's bus driven, when it is one.
    pub bus: String,
    pub trips: Vec<Driven>,
    pub evening: Option<Incident>,
    pub evening_drawn: bool,
}

/// The day's small aim.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Goal {
    pub id: String,
    pub need: f64,
}

impl Goal {
    pub(crate) fn draw(d: &mut Dice) -> Goal {
        let (id, need) = [
            ("punctual", 90.0),
            ("smooth", 85.0),
            ("safe", 95.0),
            ("welcome", 85.0),
            ("steady", 0.0),
        ][d.below(5)];
        Goal {
            id: id.into(),
            need,
        }
    }

    fn met(&self, trips: &[&Driven], good: f64) -> bool {
        let mean = |of: fn(&Marks) -> Option<f64>| {
            let all: Vec<f64> = trips.iter().filter_map(|t| of(&t.marks)).collect();
            !all.is_empty() && all.iter().sum::<f64>() / all.len() as f64 >= self.need
        };
        !trips.is_empty()
            && match self.id.as_str() {
                "punctual" => mean(|m| m.punctuality),
                "smooth" => mean(|m| m.smoothness),
                "safe" => mean(|m| m.safety),
                "welcome" => mean(|m| m.passengers),
                _ => trips.iter().all(|t| t.mark >= good),
            }
    }
}

/// Money that moved, whose doing it was and for which company.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Entry {
    pub date: String,
    pub kind: String,
    pub amount: i64,
    pub about: String,
    pub by: String,
    pub company: String,
}

/// The evening's report.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Report {
    pub date: String,
    /// None for a day without driving.
    pub shift: Option<Shift>,
    pub trips: Vec<Driven>,
    pub mark: Option<f64>,
    pub goal: Goal,
    pub goal_met: bool,
    pub reputation: i32,
    pub trust: i32,
    pub entries: Vec<Entry>,
    pub word: Option<Note>,
    /// The chapter this day opened.
    pub chapter: Option<u8>,
    /// What the company's drivers did meanwhile.
    pub fleet: Option<FleetDay>,
    /// The week's accounts, on its last day.
    pub week: Option<Week>,
}

impl Shift {
    /// The trips among `trips` that belong to it, driven from `since` on, in their order.
    pub fn driven<'a>(&self, since: u64, trips: &'a [Trip]) -> Vec<&'a Trip> {
        let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
        let map = map_key(&self.map);
        let mut own: Vec<&Trip> = trips
            .iter()
            .filter(|t| {
                t.time >= since
                    && map_key(&t.map) == map
                    && same(&t.line, &self.line)
                    && same(&t.tour, &self.number)
            })
            .collect();
        own.sort_by_key(|t| t.time);
        own
    }

    /// Which trips of it `trips` are, counted from 0, each once: with the number the game gave
    /// it, else the next one.
    pub fn places(&self, trips: impl IntoIterator<Item = usize>) -> Vec<Option<usize>> {
        let mut had = Vec::new();
        let place = |number: usize| {
            let k = match number.checked_sub(self.first) {
                _ if number == 0 => (0..).find(|k| !had.contains(k))?,
                k => k?,
            };
            let new = k < self.trips as usize && !had.contains(&k);
            new.then(|| {
                had.push(k);
                k
            })
        };
        trips.into_iter().map(place).collect()
    }
}

impl Campaign {
    /// Go on duty: from `now` on, the trips the game marks on this line count.
    pub fn go(&mut self, now: u64, bus: &str) -> Result<()> {
        if self.active.is_some() {
            bail!("End the shift you are driving first");
        }
        let day = self.today().cloned().unwrap_or_default();
        let Some(shift) = day.shift.filter(|_| !day.done) else {
            bail!("There is no shift today");
        };
        if day.incident.is_some_and(|i| i.open()) {
            bail!("Answer the message of the day first");
        }
        if !bus.is_empty() {
            let Some(b) = self.firm.as_ref().and_then(|f| f.bus(bus)) else {
                bail!("This bus is not there any more");
            };
            if !b.fit(&self.date) {
                bail!("This bus has to go to the workshop first");
            }
        }
        self.keep_morning();
        self.active = Some(Active {
            shift,
            started: now,
            bus: bus.into(),
            ..Default::default()
        });
        Ok(())
    }

    /// What [`Campaign::take_back`] goes back to.
    fn keep_morning(&mut self) {
        self.morning = None;
        self.morning = (self.difficulty != Difficulty::Hard).then(|| Box::new(self.clone()));
    }

    /// Leave the shift as if it had not begun; only while no trip was finished.
    pub fn stand_down(&mut self) -> Result<()> {
        if self.active.as_ref().is_some_and(|a| !a.trips.is_empty()) {
            bail!("A trip was driven: end the day instead");
        }
        self.active = None;
        self.morning = None;
        Ok(())
    }

    /// Take over the trips the game marked since the shift began; how many are new.
    pub fn sync(&mut self, trips: &[Trip]) -> usize {
        let rules = self.today().map(|d| d.rules.clone()).unwrap_or_default();
        let by = self.player.id.clone();
        let Some(a) = self.active.as_mut() else {
            return 0;
        };
        let mut new = a.shift.driven(a.started, trips);
        new.retain(|t| !a.trips.iter().any(|d| d.time == t.time));
        let count = new.len();
        for t in new {
            let mark = if rules.is_empty() {
                t.total
            } else {
                t.marks.total(&rules).unwrap_or(t.total)
            };
            a.trips.push(Driven {
                time: t.time,
                terminus: t.terminus.clone(),
                number: t.number,
                metres: t.metres.max(0.0),
                served: t.served,
                stops: t.stops,
                total: t.total,
                mark: mark.clamp(0.0, 100.0),
                marks: t.marks,
                unfair: false,
                by: by.clone(),
            });
        }
        count
    }

    pub fn call_unfair(&mut self, time: u64, unfair: bool) -> Result<()> {
        let trip = self
            .active
            .as_mut()
            .and_then(|a| a.trips.iter_mut().find(|t| t.time == time));
        let Some(t) = trip else {
            bail!("This trip is not there any more");
        };
        t.unfair = unfair;
        Ok(())
    }

    /// End the day. None when something found in the bus waits for an answer first.
    pub fn end_day(&mut self) -> Result<Option<Report>> {
        let Some(day) = self.today().cloned() else {
            bail!("The next roster is not drawn up yet");
        };
        if self
            .active
            .as_ref()
            .is_some_and(|a| !a.evening_drawn && !a.trips.is_empty())
        {
            let found = self.evening();
            if let Some(a) = self.active.as_mut() {
                a.evening = found;
                a.evening_drawn = true;
            }
        }
        let evening = self.active.as_ref().and_then(|a| a.evening.as_ref());
        if evening.is_some_and(Incident::open) {
            return Ok(None);
        }
        if self.active.is_none() {
            self.keep_morning();
        }
        let trust = self.trust;
        let mut report = Report {
            date: self.date.clone(),
            goal: day.goal.clone(),
            ..Default::default()
        };
        match self.active.take() {
            Some(a) => self.close_shift(&day, a, &mut report),
            None if day.shift.is_some() && self.firm.is_none() => {
                self.stats.refused += 1;
                self.add_trust(-6);
                report.word = Some(Note::new("dispatcher", "word.missed"));
            }
            None => {}
        }
        if let Some(d) = self.today_mut() {
            d.done = true;
            d.mark = report.mark;
        }
        report.fleet = self.fleet_day();
        if weekday(&self.date) == 6 {
            report.week = self.close_week();
        }
        report.chapter = self.advance();
        report.trust = self.trust - trust;
        self.date = after(&self.date, 1);
        self.prepare_day();
        self.reports.insert(0, report.clone());
        self.reports.truncate(REPORTS);
        Ok(Some(report))
    }

    fn close_shift(&mut self, day: &Day, a: Active, report: &mut Report) {
        let (good, great) = (self.difficulty.good(), self.difficulty.great());
        let shift = &a.shift;
        let counted: Vec<&Driven> = a.trips.iter().filter(|t| !t.unfair).collect();
        let firm_line = self
            .firm
            .as_ref()
            .and_then(|f| f.contract_on(&shift.map, &shift.line))
            .map(|c| c.trip_pay);
        let by = self.player.id.clone();
        let twice = if day.rules.contains(&Rule::Inspected) {
            2
        } else {
            1
        };
        for (n, t) in counted.iter().enumerate() {
            let change = match t.mark {
                m if m >= great => 9,
                m if m >= good => 6,
                m if m >= good - 20.0 => 0,
                _ => -4,
            };
            report.reputation += self.add_reputation(&shift.map, &shift.line, change * twice);
            self.stats.trips += 1;
            self.stats.metres += t.metres;
            self.stats.good_trips += u32::from(t.mark >= good);
            self.stats.great_trips += u32::from(t.mark >= great);
            if t.mark >= good {
                self.meet_regular(&shift.map, &shift.line, &shift.stops, n);
            }
        }
        if !counted.is_empty() {
            let mark = counted.iter().map(|t| t.mark).sum::<f64>() / counted.len() as f64;
            report.mark = Some(mark);
            self.stats.shifts += 1;
            self.stats.great_shifts += u32::from(mark >= great);
            let pay = match firm_line {
                Some(trip_pay) => {
                    let worth = 0.75 + mark / 400.0;
                    // (a tour has no more trips than these, however often one is driven again)
                    let paid = counted.len().min((shift.trips + shift.more) as usize);
                    (paid as f64 * trip_pay as f64 * OWN_TRIP * worth) as i64
                }
                None => self.wage(day, shift, counted.len()),
            };
            let kind = if firm_line.is_some() {
                "service"
            } else {
                "wage"
            };
            report.entries.push(self.book(kind, &by, pay, &shift.line));
            let bonus: i64 = counted
                .iter()
                .map(|t| match t.mark {
                    m if m >= great => GREAT_TRIP,
                    m if m >= good => GOOD_TRIP,
                    _ => 0,
                })
                .sum();
            if bonus > 0 {
                report
                    .entries
                    .push(self.book("bonus", &by, bonus, &shift.line));
            }
            report.goal_met = day.goal.met(&counted, good);
            if report.goal_met {
                report
                    .entries
                    .push(self.book("goal", &by, GOAL_BONUS, &shift.line));
            }
            self.add_trust(if mark >= good { 1 } else { -1 });
            if self.flags.contains("teaching") && mark >= good {
                let key = "taught";
                let n = self.reputation.get(key).copied().unwrap_or(0);
                self.reputation.insert(key.into(), (n + 2).min(39));
            }
            report.word = Some(self.word(mark, shift));
        }
        self.own_trips(&a, &counted);
        report.shift = Some(a.shift.clone());
        report.trips = a.trips;
    }

    fn wage(&self, day: &Day, shift: &Shift, driven: usize) -> i64 {
        let base = WAGES[usize::from(self.chapter.clamp(1, 3)) - 1] as f64;
        let part = (driven as f64 / f64::from(shift.trips.max(1))).min(1.0);
        let mut factor = part;
        if day.overtime {
            factor *= 1.25;
        }
        if day.rules.contains(&Rule::Longer) {
            factor *= 1.3;
        }
        if matches!(shift.kind, ShiftKind::Night) {
            factor *= 1.15;
        }
        if self.trust >= 70 {
            factor *= 1.05;
        }
        (base * factor).round() as i64
    }

    fn word(&self, mark: f64, shift: &Shift) -> Note {
        let mut d = self.dice("word");
        let how = match mark {
            m if m >= self.difficulty.great() => "great",
            m if m >= self.difficulty.good() => "good",
            m if m >= self.difficulty.good() - 20.0 => "fair",
            _ => "poor",
        };
        let who = if self.chapter <= 2 {
            "tutor"
        } else {
            "dispatcher"
        };
        Note::new(who, &format!("word.{how}.{}", d.below(3)))
            .with("line", &shift.line)
            .with("terminus", &shift.to)
    }
}
