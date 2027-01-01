//! The week's roster, cut out of the map's own timetable: a shift is a run of trips of one tour,
//! as long as the player asked for.

use super::day::{Dice, after, weekday};
use super::{Campaign, Goal, Incident, Rule, map_key};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

const DAY: f64 = 86_400.0;

/// A tour of the timetable as it runs on one day.
#[derive(Clone, Default, Debug)]
pub struct Tour {
    pub map: String,
    pub line: String,
    pub id: String,
    pub number: String,
    pub trips: Vec<TourTrip>,
}

#[derive(Clone, Default, Debug)]
pub struct TourTrip {
    /// Its place in the tour, from 1, as the game's `--trip` takes it.
    pub index: usize,
    /// Carries passengers (a run to the depot does not).
    pub service: bool,
    pub from: String,
    pub to: String,
    pub start: f64,
    pub end: f64,
    pub km: f64,
    pub stops: Vec<String>,
}

/// What a line is worth: how much runs on it and how long its trips are.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct LineFact {
    pub map: String,
    pub line: String,
    /// The two ends, as its trips name them.
    pub ends: Vec<String>,
    pub trips_day: u32,
    pub km: f64,
    pub minutes: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ShiftKind {
    Early,
    #[default]
    Day,
    Late,
    Night,
}

impl ShiftKind {
    pub fn at(start: f64) -> ShiftKind {
        match (start / 3600.0) as u32 {
            4..=7 => ShiftKind::Early,
            8..=13 => ShiftKind::Day,
            14..=19 => ShiftKind::Late,
            _ => ShiftKind::Night,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Shift {
    pub kind: ShiftKind,
    pub map: String,
    pub line: String,
    pub tour: String,
    pub number: String,
    /// The tour's trip it begins with, from 1.
    pub first: usize,
    pub trips: u32,
    /// Trips of the tour left after it, for a longer day.
    pub more: u32,
    pub start: f64,
    pub end: f64,
    pub from: String,
    pub to: String,
    pub km: f64,
    pub stops: Vec<String>,
    /// When each of its trips leaves, and those of the tour left after it.
    pub leaves: Vec<f64>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Day {
    pub date: String,
    /// None on a day of rest.
    pub shift: Option<Shift>,
    /// What it can be swapped for.
    pub others: Vec<Shift>,
    pub goal: Goal,
    pub incident: Option<Incident>,
    pub rules: Vec<Rule>,
    /// Volunteered for on a day of rest.
    pub overtime: bool,
    pub done: bool,
    /// The day's mark, once driven.
    pub mark: Option<f64>,
}

/// What the launcher reads from the content for a new week.
#[derive(Clone, Default, Debug)]
pub struct WeekInput {
    /// The tours of each day of [`Campaign::week_dates`].
    pub days: Vec<Vec<Tour>>,
    pub lines: Vec<LineFact>,
    pub models: Vec<super::Model>,
}

/// Every shift of about `minutes` a tour can give.
pub fn cuts(t: &Tour, minutes: u32) -> Vec<Shift> {
    let wanted = f64::from(minutes) * 60.0;
    let mut out = Vec::new();
    for (i, first) in t.trips.iter().enumerate() {
        if !first.service || !(0.0..DAY).contains(&first.start) {
            continue;
        }
        let run: Vec<&TourTrip> = t.trips[i..].iter().take_while(|x| x.service).collect();
        let enough = run
            .iter()
            .position(|x| x.end - first.start >= wanted * 0.8)
            .unwrap_or(run.len() - 1);
        let last = run[enough];
        out.push(Shift {
            kind: ShiftKind::at(first.start),
            map: t.map.clone(),
            line: t.line.clone(),
            tour: t.id.clone(),
            number: t.number.clone(),
            first: first.index,
            trips: enough as u32 + 1,
            more: (run.len() - enough - 1) as u32,
            start: first.start,
            end: last.end,
            from: first.from.clone(),
            to: last.to.clone(),
            km: run[..=enough].iter().map(|x| x.km).sum(),
            stops: first.stops.iter().take(40).cloned().collect(),
            leaves: run.iter().map(|x| x.start).collect(),
        });
    }
    out
}

impl Campaign {
    pub fn needs_week(&self) -> bool {
        self.active.is_none() && !self.week.iter().any(|d| d.date == self.date)
    }

    /// The days the next roster covers: from today to Sunday.
    pub fn week_dates(&self) -> Vec<String> {
        (0..7 - weekday(&self.date) as i64)
            .map(|k| after(&self.date, k))
            .collect()
    }

    /// Draw up the roster of the days of [`Campaign::week_dates`], and with a new week the
    /// office's market and offers.
    pub fn plan_week(&mut self, w: &WeekInput) -> Result<()> {
        let dates = self.week_dates();
        if w.days.len() != dates.len() {
            bail!("The roster needs the timetable of each day");
        }
        // (none in a week without service, as in the school holidays)
        if !w.lines.is_empty() {
            self.lines = w.lines.clone();
        }
        self.swaps = 0;
        let mut dice = self.dice("week");
        // (two days of rest in a row; a first week begins with work)
        let rest = if self.week.is_empty() {
            5
        } else {
            [5, 5, 2, 0, 3][dice.below(5)]
        };
        let late_week = dice.chance(45) && self.chapter > 1;
        let mut week = Vec::new();
        for (date, tours) in dates.iter().zip(&w.days) {
            let wd = weekday(date);
            let resting =
                (wd == rest || wd == (rest + 1) % 7) && !(week.is_empty() && self.week.is_empty());
            let others = self.choices(date, tours, late_week);
            let mut day = Day {
                date: date.clone(),
                goal: Goal::draw(&mut Dice::new(self.seed, date, "goal")),
                others,
                ..Default::default()
            };
            if !resting && !day.others.is_empty() {
                day.shift = Some(day.others.remove(0));
            }
            week.push(day);
        }
        self.week = week;
        self.office_week(&w.models);
        self.prepare_day();
        Ok(())
    }

    /// The day's shift and what it can be swapped for, the best suited first.
    fn choices(&self, date: &str, tours: &[Tour], late_week: bool) -> Vec<Shift> {
        let mut d = Dice::new(self.seed, date, "shift");
        let all: Vec<Shift> = tours.iter().flat_map(|t| cuts(t, self.minutes)).collect();
        let wanted_line = self.line_for(&mut d, &all);
        let kind = match self.chapter {
            1 => ShiftKind::Day,
            _ if self.trust < 25 => ShiftKind::Night,
            _ if d.chance(8) => ShiftKind::Night,
            _ if late_week => ShiftKind::Late,
            _ if d.chance(60) => ShiftKind::Early,
            _ => ShiftKind::Day,
        };
        let mut out: Vec<Shift> = Vec::new();
        let mut take = |fits: &dyn Fn(&Shift) -> bool, out: &mut Vec<Shift>| {
            let list: Vec<&Shift> = all
                .iter()
                .filter(|s| fits(s) && !out.iter().any(|o| o == *s))
                .collect();
            if let Some(s) = d.pick(&list) {
                out.push((*s).clone());
            }
        };
        take(&|s| s.line == wanted_line && s.kind == kind, &mut out);
        if out.is_empty() {
            take(&|s| s.line == wanted_line, &mut out);
        }
        if out.is_empty() {
            take(&|_| true, &mut out);
        }
        // (another hour on the same line, then other lines: a trusted driver has more to choose)
        take(&|s| s.line == wanted_line && s.kind != kind, &mut out);
        for _ in 0..1 + self.trust.clamp(0, 99) / 34 {
            let had: Vec<String> = out.iter().map(|s| s.line.clone()).collect();
            take(&|s| !had.contains(&s.line), &mut out);
        }
        out
    }

    /// The line of the day: a trainee stays on one, a replacement goes where they are needed,
    /// a driver with a line has it most days, an owner drives for their contracts.
    fn line_for(&self, d: &mut Dice, all: &[Shift]) -> String {
        let mut lines: Vec<&str> = Vec::new();
        for s in all {
            if !lines.contains(&s.line.as_str()) {
                lines.push(&s.line);
            }
        }
        let home = map_key(&self.map);
        let first = Dice::new(self.seed, "", "first line")
            .pick(&lines)
            .map(|l| l.to_string());
        let contracts: Vec<String> = self
            .firm
            .iter()
            .flat_map(|f| &f.contracts)
            .filter(|c| map_key(&c.map) == home && lines.contains(&c.line.as_str()))
            .map(|c| c.line.clone())
            .collect();
        if let Some(l) = d.pick(&contracts) {
            return l.clone();
        }
        if self.chapter == 1 {
            return first.unwrap_or_default();
        }
        if lines.contains(&self.own_line.as_str()) && d.chance(75) {
            return self.own_line.clone();
        }
        // (a replacement is sent first to the lines still to be learnt)
        let known = |l: &str| self.reputation_of(&self.map, l);
        let mut unknown: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|l| (1..40).contains(&known(l)))
            .collect();
        let begun = lines.iter().filter(|l| known(l) > 0).count();
        unknown.extend(
            lines
                .iter()
                .filter(|l| known(l) == 0)
                .take(3usize.saturating_sub(begun)),
        );
        let from = if unknown.is_empty() { &lines } else { &unknown };
        d.pick(from).map(|l| l.to_string()).unwrap_or_default()
    }

    pub fn today(&self) -> Option<&Day> {
        self.week.iter().find(|d| d.date == self.date)
    }

    pub(crate) fn today_mut(&mut self) -> Option<&mut Day> {
        let date = self.date.clone();
        self.week.iter_mut().find(|d| d.date == date)
    }

    /// Take another shift on a day still to come: one swap a week is free, the next ones cost
    /// the dispatcher's patience. On a day of rest it is overtime, and welcome.
    pub fn swap(&mut self, date: &str, choice: usize) -> Result<()> {
        if self.active.is_some() {
            bail!("End the shift you are driving first");
        }
        let owner = self.firm.is_some();
        let answered = self.answered.clone();
        let open = |d: &&mut Day| d.date == date && !d.done && d.date != answered;
        let Some(day) = self.week.iter_mut().find(open) else {
            bail!("This day is over");
        };
        if choice >= day.others.len() {
            bail!("This shift is not there any more");
        }
        let taken = day.others.remove(choice);
        let overtime = day.shift.is_none();
        if let Some(old) = day.shift.replace(taken) {
            day.others.insert(choice, old);
        }
        day.overtime |= overtime;
        day.incident = None;
        day.rules.clear();
        if overtime {
            self.add_trust(3);
        } else if !owner {
            self.swaps += 1;
            if self.swaps > 1 {
                self.add_trust(-3);
            }
        }
        if date == self.date {
            self.prepare_day();
        }
        Ok(())
    }

    pub fn choose_line(&mut self, line: &str) -> Result<()> {
        if self.chapter < 3 {
            bail!("A line of your own comes with the third chapter");
        }
        if !self.home_lines().iter().any(|l| l.line == line) {
            bail!("This line is not there any more");
        }
        self.own_line = line.into();
        Ok(())
    }

    /// How long the shifts of the next roster are to be.
    pub fn set_minutes(&mut self, minutes: u32) {
        self.minutes = minutes.clamp(15, 240);
    }
}
