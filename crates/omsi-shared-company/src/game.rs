//! The player's shifts for the running game: what its menu shows of them, and the questions to
//! the service, asked on a thread of their own.

use super::*;
use omsi_launcher_lib::campaign::{self, Duty, Firm, Shared, Shift, map_key};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// A text in the player's language with its holes filled.
pub type Fill = fn(&str, &[(&str, &dyn Display)]) -> String;

const FREE_MINUTES: u32 = 60;
const FREE_SHOWN: usize = 12;

/// Where the timetable is picked up.
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub line: String,
    pub tour: String,
    /// The tour's trip, from 0, and when it leaves (seconds of `date`).
    pub trip: usize,
    pub leaves: f64,
    pub date: String,
    /// The company's bus in the player's depot; empty for the one they are in.
    pub bus: String,
    /// What the visit to the depot goes on with (the game's `--shift`), when it starts there.
    pub shift: Option<String>,
}

/// A line of the page.
#[derive(Default)]
pub struct Row {
    pub name: String,
    pub detail: String,
    /// What its button says and does.
    pub button: Option<(String, String)>,
}

pub enum News {
    /// The page has something else to show.
    Look,
    Drive(Drive),
    /// The shift is over.
    Ended {
        line: String,
        tour: String,
    },
}

#[derive(Default)]
pub(super) struct Seen {
    /// The company's number, its name and a duty of the player there.
    pub(super) duties: Vec<(String, String, Duty)>,
    /// The duty on the road and how many of its trips are done.
    pub(super) on: Option<(String, usize)>,
    /// What a shift can be driven with: the company's number, the bus's and what it is called.
    pub(super) buses: Vec<(String, String, String)>,
    /// The newest note in the logbook of each, by the bus.
    pub(super) notes: BTreeMap<String, String>,
    pub(super) new: Vec<notices::Notice>,
    pub(super) wrong: Option<String>,
}

/// What a question to the service brought, besides the player's shifts.
#[derive(Default)]
struct Found {
    news: Option<News>,
    paid: Option<String>,
    free: Option<Vec<Free>>,
}

/// The company's number and name, and a shift nobody has yet.
type Free = (String, String, Shift);

#[derive(Default)]
pub struct Shifts {
    asked: Option<Receiver<Result<(Found, Seen), String>>>,
    seen: Seen,
    wrong: Option<String>,
    paid: Option<String>,
    /// Today's free shifts, once the player has asked for them.
    free: Option<Vec<Free>>,
    /// The bus to take, one of `Seen::buses` from 1 on; 0 is the one the player is in.
    bus: usize,
    turned: bool,
    /// The player is at their depot: every shift starts with one of the company's buses.
    depot: bool,
}

/// Whether a bus of the player's depot is a company's, there for a shift.
pub fn is_lent(bus: &str) -> bool {
    (bus.split_once('-')).is_some_and(|(id, duty)| is_number(id) && duty.starts_with("duty"))
}

/// Whether the player is in a company at all.
pub fn is_member() -> bool {
    is_open() && joined(&core::data_dir()).is_ok_and(|all| all.iter().any(|j| !j.waiting))
}

impl Shifts {
    fn ask(&mut self, what: impl FnOnce(&Player) -> Result<Found, String> + Send + 'static) {
        if self.asked.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let started = std::thread::Builder::new()
            .name("company-shifts".into())
            .spawn(move || {
                let dir = core::data_dir();
                let told = Player::of(&dir).and_then(|me| {
                    let found = what(&me)?;
                    let seen = me.shifts().unwrap_or_else(|why| Seen {
                        wrong: Some(why),
                        ..Default::default()
                    });
                    Ok((found, seen))
                });
                let _ = tx.send(told);
            });
        match started {
            Ok(_) => {
                (self.asked, self.wrong) = (Some(rx), None);
                (self.paid, self.free) = (None, None);
            }
            Err(e) => self.wrong = Some(err(e)),
        }
    }

    pub fn look(&mut self, map: &str) {
        self.depot = map_key(map) == map_key(core::DEPOT_MAP);
        self.ask(|_| Ok(Found::default()));
    }

    /// `action` is one of those `rows` gave; `now` is the game's time (seconds of the day).
    pub fn run(&mut self, action: &str, map: &str, now: f64) {
        let action = action.trim();
        if action == "end" {
            return self.ask(|me| {
                let (Duty { shift, .. }, pay) = me.end()?;
                let (line, tour) = (shift.line, shift.number);
                Ok(Found {
                    news: Some(News::Ended { line, tour }),
                    paid: Some(pay),
                    ..Default::default()
                })
            });
        }
        if action == "free" {
            let map = (!self.depot).then(|| map.to_string());
            return self.ask(move |me| {
                Ok(Found {
                    free: Some(me.free(map.as_deref(), now)?),
                    ..Default::default()
                })
            });
        }
        if action == "bus" {
            self.bus = (self.bus + 1) % (self.seen.buses.len() + self.own()).max(1);
            self.turned = true;
            return;
        }
        let Some((id, duty)) = action.split_once(' ') else {
            return;
        };
        if id == "take" {
            let wanted = duty.parse().ok().and_then(|n: usize| {
                let free = self.free.as_ref()?;
                free.get(n).cloned()
            });
            if let Some((id, _, shift)) = wanted {
                self.ask(move |me| me.take(&id, &shift).map(|_| Found::default()));
            }
            return;
        }
        let chosen = self.chosen().filter(|(company, ..)| company == id);
        let bus = chosen.map(|(_, bus, _)| bus.clone()).unwrap_or_default();
        let (id, duty, depot) = (id.to_string(), duty.to_string(), self.depot);
        self.ask(move |me| {
            let told = me.start_duty(&id, &duty, &bus)?;
            let mut drive = drive_of(&told, &duty)?;
            if depot {
                drive.shift = Some(me.out_of_depot(&told, &duty, &drive)?);
            }
            Ok(Found {
                news: Some(News::Drive(drive)),
                ..Default::default()
            })
        });
    }

    /// How many buses can be chosen before the company's: the one the player is in.
    fn own(&self) -> usize {
        usize::from(!self.depot)
    }

    fn chosen(&self) -> Option<&(String, String, String)> {
        self.seen.buses.get(self.bus.checked_sub(self.own())?)
    }

    /// Once a frame.
    pub fn news(&mut self) -> Option<News> {
        if std::mem::take(&mut self.turned) {
            return Some(News::Look);
        }
        let told = match self.asked.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(told) => told,
            Err(TryRecvError::Disconnected) => Err(NO_SERVICE.into()),
        };
        self.asked = None;
        match told {
            Ok((found, mut seen)) => {
                self.wrong = seen.wrong.take();
                let kept = self.chosen().cloned();
                (self.seen, self.paid, self.free) = (seen, found.paid, found.free);
                let at = self
                    .seen
                    .buses
                    .iter()
                    .position(|b| Some(b) == kept.as_ref());
                self.bus = at.map_or(0, |k| k + self.own());
                Some(found.news.unwrap_or(News::Look))
            }
            Err(why) => {
                self.wrong = Some(why);
                Some(News::Look)
            }
        }
    }

    pub fn rows(&self, map: &str, tr: Fill, time: impl Fn(f64) -> String) -> Vec<Row> {
        let note = |key: &str| Row {
            name: tr(key, &[]),
            ..Default::default()
        };
        if self.asked.is_some() {
            return vec![note("Loading")];
        }
        let title = |s: &Shift| title(s, tr, &time);
        let trips = |s: &Shift| {
            let km = s.km.round();
            match s.trips {
                1 => tr("1 trip, {km} km", &[("{km}", &km)]),
                n => tr("{n} trips, {km} km", &[("{n}", &n), ("{km}", &km)]),
            }
        };
        let mut rows: Vec<Row> = self.wrong.iter().map(|e| note(e)).collect();
        rows.extend(self.seen.new.iter().map(|n| Row {
            name: n.told(tr),
            detail: n.name.clone(),
            button: None,
        }));
        rows.extend(self.paid.as_ref().map(|n| Row {
            name: tr("The company paid you {pay}", &[("{pay}", n)]),
            ..Default::default()
        }));
        if !self.seen.buses.is_empty() && self.seen.on.is_none() && !self.seen.duties.is_empty() {
            rows.push(Row {
                name: tr("Bus", &[]),
                detail: self
                    .chosen()
                    .map_or_else(|| tr("The bus you are in", &[]), |b| b.2.clone()),
                button: Some((tr("Change", &[]), "shift bus".into())),
            });
            let note = self.chosen().and_then(|b| self.seen.notes.get(&b.1));
            rows.extend(note.map(|text| Row {
                name: tr("Logbook", &[]),
                detail: text.clone(),
                button: None,
            }));
        }
        for (id, company, d) in &self.seen.duties {
            let s = &d.shift;
            let on = self.seen.on.as_ref();
            let mine = on.filter(|(on, _)| *on == d.id).map(|(_, done)| *done);
            // (one at a time, and the map stays the one that is loaded)
            let here = match self.depot {
                true if mine.is_some() => !d.bus.is_empty(),
                true => self.chosen().is_some_and(|b| b.0 == *id),
                false => map_key(&s.map) == map_key(map),
            };
            let ready = here && mine.map_or(on.is_none(), |done| done < s.trips as usize);
            let drive = tr(if mine.is_some() { "Drive on" } else { "Drive" }, &[]);
            rows.push(Row {
                name: title(s),
                detail: format!("{}, {}, {company}", d.date, trips(s)),
                button: ready.then(|| (drive, format!("shift {id} {}", d.id))),
            });
            match mine {
                None => {}
                Some(0) => rows.push(note("No trip finished yet.")),
                Some(n) => rows.push(Row {
                    name: tr(
                        "{n} of {all} trips driven",
                        &[("{n}", &n), ("{all}", &s.trips)],
                    ),
                    detail: tr(
                        "The company and you are paid for the trips you have driven",
                        &[],
                    ),
                    button: Some((tr("End the shift", &[]), "shift end".into())),
                }),
            }
        }
        if self.seen.duties.is_empty() && self.wrong.is_none() {
            rows.push(note("Nothing planned."));
        }
        match &self.free {
            None => rows.push(Row {
                button: Some((tr("Search", &[]), "shift free".into())),
                ..note("Look for a free trip")
            }),
            Some(free) if free.is_empty() => rows.push(note("No free trip on this map today")),
            Some(free) => rows.extend(free.iter().enumerate().map(|(n, (_, company, s))| Row {
                name: title(s),
                detail: format!("{}, {company}", trips(s)),
                button: Some((tr("Take it", &[]), format!("shift take {n}"))),
            })),
        }
        rows
    }
}

fn title(s: &Shift, tr: Fill, time: &impl Fn(f64) -> String) -> String {
    let line = tr("Line", &[]);
    let start = time(s.start);
    format!("{start}   {line} {}   {} – {}", s.line, s.from, s.to)
}

/// Today's shift of the player's own career, which starts on the launcher's page.
pub fn career_shift(tr: Fill, time: impl Fn(f64) -> String) -> Option<String> {
    let career = campaign::load().ok()??;
    let day = career.today().filter(|d| !d.done)?;
    Some(title(day.shift.as_ref()?, tr, &time))
}

fn drive_of(told: &Value, duty: &str) -> Result<Drive, String> {
    let d = board_of(told).into_iter().find(|d| d.id == duty);
    let s = d.ok_or("This trip is not there any more")?.shift;
    let done = told["next"].as_u64().unwrap_or(0) as usize;
    let done = done.min((s.trips as usize).saturating_sub(1));
    Ok(Drive {
        trip: (s.first + done).saturating_sub(1),
        leaves: s.leaves.get(done).copied().unwrap_or(s.start),
        line: s.line,
        tour: s.number,
        date: told["drive_on"].as_str().unwrap_or_default().into(),
        bus: told["lent"].as_str().unwrap_or_default().into(),
        shift: None,
    })
}

/// Who and what is on the road, as the launcher was last told.
fn usual(dir: &Path) -> core::Duty {
    let set: Value = stored(&dir.join("launcher-duty.json"))
        .ok()
        .flatten()
        .unwrap_or_default();
    core::Duty {
        traffic: set["traffic"].as_f64().map(|n| n as u32),
        passengers: set["passengers"].as_bool(),
        schedule: set["schedule"].as_bool(),
        autostart: set["autostart"].as_bool(),
        ..Default::default()
    }
}

fn board_of(told: &Value) -> Vec<Duty> {
    serde_json::from_value(told["company"]["board"].clone()).unwrap_or_default()
}

/// The buses of a company the player can take: at home, in order and installed here.
fn buses_of(told: &Value, id: &str, name: &str) -> Vec<(String, String, String)> {
    let company: Shared = serde_json::from_value(told["company"].clone()).unwrap_or_default();
    let here =
        |b: &&campaign::Bus| duties::inside(&b.model.bus) && core::is_installed(&b.model.bus);
    let today = duties::today();
    let home = company.buses_at_home(&today).filter(here);
    home.map(|b| {
        let number = company.records.get(&b.id).map(|r| r.number.as_str());
        let number = number.filter(|n| !n.is_empty());
        let called: Vec<&str> = [Some(&b.model.name[..]), number, Some(name)]
            .into_iter()
            .flatten()
            .collect();
        (id.to_string(), b.id.clone(), called.join(", "))
    })
    .collect()
}

impl Player<'_> {
    fn end(&self) -> Result<(Duty, String), String> {
        let on = self.on_duty()?;
        let told = self.end_duty()?;
        let paid = board_of(&told).into_iter().find(|d| on["duty"] == d.id);
        let paid = paid.unwrap_or_default();
        let firm: Firm =
            serde_json::from_value(told["company"]["firm"].clone()).unwrap_or_default();
        let (rate, currency) = firm.currency();
        let sign = if currency == "EUR" { "€" } else { currency };
        let pay = format!("{} {sign}", (paid.pay as f64 * rate).round());
        Ok((paid, pay))
    }

    /// The `--shift` with which a duty whose bus stands at the depot goes out of its gate.
    fn out_of_depot(&self, told: &Value, duty: &str, drive: &Drive) -> Result<String, String> {
        let gone = "This bus is not there any more";
        let d = board_of(told).into_iter().find(|d| d.id == duty);
        let d = d.filter(|_| !drive.bus.is_empty()).ok_or(gone)?;
        let firm: Firm =
            serde_json::from_value(told["company"]["firm"].clone()).unwrap_or_default();
        let bus = firm.buses.into_iter().find(|b| b.id == d.bus).ok_or(gone)?;
        let clock = |s: f64| format!("{:02}:{:02}", s as u32 / 3600 % 24, s as u32 / 60 % 60);
        let from = (drive.leaves - 300.0).max(0.0);
        let day = campaign::after(&drive.date, (from / 86_400.0) as i64);
        let args = core::duty_args(&core::Duty {
            map: d.shift.map,
            bus: bus.model.bus,
            depot: Some(drive.bus.clone()),
            entry: Some(-1),
            line: Some(drive.line.clone()),
            tour: Some(drive.tour.clone()),
            trip: Some((drive.trip + 1).to_string()),
            whole_tour: true,
            date: Some(day),
            time: clock(from),
            departs: Some(clock(drive.leaves)),
            own_clock: true,
            from_depot: true,
            ..usual(self.dir)
        })
        .map_err(err)?;
        args.into_iter().last().ok_or_else(|| gone.into())
    }

    /// The free shifts of today on `map`, or on every map of the companies: those after `now` first.
    pub(super) fn free(&self, map: Option<&str>, now: f64) -> Result<Vec<Free>, String> {
        let (mut all, mut wrong) = (Vec::new(), None);
        let today = duties::today();
        for j in joined(self.dir)?.into_iter().filter(|j| !j.waiting) {
            let told = match self.ask(&j.id, None) {
                Ok(told) => told,
                Err(why) => {
                    wrong = Some(why);
                    continue;
                }
            };
            let board = board_of(&told);
            let firm: Firm =
                serde_json::from_value(told["company"]["firm"].clone()).unwrap_or_default();
            for c in firm.contracts {
                if map.is_some_and(|map| map_key(&c.map) != map_key(map)) {
                    continue;
                }
                let day = campaign::shifts_on(&c.map, &today, &c.line, FREE_MINUTES);
                let day = day.map_err(err)?.into_iter();
                let free = day.filter(|s| campaign::is_free(&board, &today, s));
                all.extend(free.map(|s| (j.id.clone(), j.name.clone(), s)));
            }
        }
        if let Some(why) = wrong.filter(|_| all.is_empty()) {
            return Err(why);
        }
        all.sort_by(|(.., a), (.., b)| {
            let gone = |s: &Shift| s.start < now;
            (gone(a).cmp(&gone(b))).then(a.start.total_cmp(&b.start))
        });
        all.truncate(FREE_SHOWN);
        Ok(all)
    }

    fn take(&self, id: &str, shift: &Shift) -> Answer {
        let me = self.ask(id, None)?["me"].take();
        let date = duties::today();
        let act = json!({ "do": "take_duty", "member": me, "date": date, "shift": shift });
        self.ask(id, Some(act))
    }

    /// What the player has to drive, in all their companies, the next one first. A company that
    /// does not answer hides no other.
    pub(super) fn shifts(&self) -> Result<Seen, String> {
        let mut seen = Seen::default();
        let mut ids: Vec<String> = joined(self.dir)?
            .into_iter()
            .filter(|j| !j.waiting)
            .map(|j| j.id)
            .collect();
        // (left on another device: only its own answer ends the duty here)
        let on = self.on_duty()?["company"].as_str().map(str::to_string);
        ids.extend(on.filter(|on| !ids.contains(on)));
        for id in ids {
            match self.ask(&id, None) {
                Ok(told) => {
                    seen.new
                        .extend(notices::of(self.dir, &id, &told, false).unwrap_or_default());
                    let name = told["company"]["name"].as_str().unwrap_or_default();
                    let mine = board_of(&told)
                        .into_iter()
                        .filter(|d| d.open() && told["me"] == d.member.as_str());
                    let mine = mine.map(|d| (id.clone(), name.to_string(), d));
                    seen.duties.extend(mine);
                    seen.buses.extend(buses_of(&told, &id, name));
                    let records = told["company"]["records"].as_object().into_iter().flatten();
                    seen.notes.extend(records.filter_map(|(bus, r)| {
                        Some((bus.clone(), r["notes"][0]["text"].as_str()?.to_string()))
                    }));
                }
                Err(why) if joined(self.dir)?.iter().any(|j| j.id == id) => seen.wrong = Some(why),
                // (it is gone, and its shifts with it)
                Err(_) => {}
            }
        }
        seen.duties.sort_by(|(.., a), (.., b)| {
            (a.date.cmp(&b.date)).then(a.shift.start.total_cmp(&b.shift.start))
        });
        let on = self.on_duty()?;
        let done = on["driven"].as_u64().unwrap_or(0) as usize;
        seen.on = on["duty"].as_str().map(|d| (d.to_string(), done));
        Ok(seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_launcher_lib::campaign::Shift;

    fn tr(key: &str, holes: &[(&str, &dyn Display)]) -> String {
        (holes.iter()).fold(key.into(), |t, (k, v)| t.replace(k, &v.to_string()))
    }

    fn duty(id: &str, map: &str) -> Duty {
        Duty {
            id: id.into(),
            date: "2026-12-31".into(),
            shift: Shift {
                map: map.into(),
                line: "12".into(),
                number: "Tour 1".into(),
                first: 3,
                trips: 2,
                leaves: vec![36_000.0, 39_600.0],
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn actions(on: Option<(&str, usize)>) -> Vec<String> {
        let of = |d: Duty| ("c".to_string(), "Town".to_string(), d);
        let shifts = Shifts {
            seen: Seen {
                duties: vec![
                    of(duty("a", "maps/Town/global.cfg")),
                    of(duty("b", "maps/Far/global.cfg")),
                ],
                on: on.map(|(d, n)| (d.to_string(), n)),
                ..Default::default()
            },
            ..Default::default()
        };
        let rows = shifts.rows("Maps\\town\\global.cfg", tr, |s| s.to_string());
        let all = rows.into_iter().filter_map(|r| Some(r.button?.1));
        all.filter(|a| a != "shift free").collect()
    }

    #[test]
    fn a_shift_can_be_driven_on_the_map_that_is_open_one_at_a_time() {
        assert_eq!(actions(None), ["shift c a"]);
        assert_eq!(actions(Some(("a", 0))), ["shift c a"]);
        assert_eq!(actions(Some(("a", 1))), ["shift c a", "shift end"]);
        assert_eq!(actions(Some(("a", 2))), ["shift end"]);
        assert_eq!(actions(Some(("b", 1))), ["shift end"]);
    }

    #[test]
    fn a_bus_of_the_company_is_chosen_and_stays_chosen() {
        let bus = |id: &str| ("c".to_string(), id.to_string(), format!("Bus {id}"));
        let seen = |ids: &[&str]| Seen {
            duties: vec![("c".into(), "Town".into(), duty("a", "maps/Town/global.cfg"))],
            buses: ids.iter().map(|id| bus(id)).collect(),
            ..Default::default()
        };
        let mut shifts = Shifts {
            seen: seen(&["1", "2"]),
            ..Default::default()
        };
        let shown = |s: &Shifts| s.rows("", tr, |s| s.to_string())[0].detail.clone();
        assert_eq!(shown(&shifts), "The bus you are in");
        shifts.run("bus", "", 0.0);
        shifts.run("bus", "", 0.0);
        assert!(matches!(shifts.news(), Some(News::Look)));
        assert_eq!(shown(&shifts), "Bus 2");
        let mut answer = |ids: &[&str]| {
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(Ok((Found::default(), seen(ids)))).unwrap();
            shifts.asked = Some(rx);
            shifts.news();
            shown(&shifts)
        };
        assert_eq!(answer(&["2", "3"]), "Bus 2");
        assert_eq!(answer(&["3"]), "The bus you are in", "somebody took it");
    }

    #[test]
    fn at_the_depot_a_shift_on_any_map_starts_with_a_bus_of_its_company() {
        let bus = |company: &str| (company.to_string(), "b".to_string(), "Bus".to_string());
        let mut shifts = Shifts {
            seen: Seen {
                duties: vec![("c".into(), "Town".into(), duty("a", "maps/Far/global.cfg"))],
                ..Default::default()
            },
            depot: true,
            ..Default::default()
        };
        let drives = |s: &Shifts| {
            let rows = s.rows(core::DEPOT_MAP, tr, |s| s.to_string());
            rows.into_iter()
                .any(|r| r.button.is_some_and(|b| b.1 == "shift c a"))
        };
        assert!(!drives(&shifts), "no bus is at home");
        shifts.run("bus", "", 0.0);
        shifts.seen.buses = vec![bus("other"), bus("c")];
        assert!(!drives(&shifts), "a bus of another company");
        shifts.run("bus", "", 0.0);
        assert!(drives(&shifts));
    }

    #[test]
    fn a_free_shift_is_looked_for_and_taken() {
        let map = "maps/Town/global.cfg";
        let texts = |shifts: &Shifts| -> Vec<String> {
            let rows = shifts.rows(map, tr, |s| s.to_string());
            let action = |r: Row| r.button.map_or(r.name, |b| b.1);
            rows.into_iter().map(action).collect()
        };
        let mut shifts = Shifts::default();
        assert_eq!(texts(&shifts), ["Nothing planned.", "shift free"]);
        shifts.free = Some(vec![]);
        assert_eq!(texts(&shifts)[1], "No free trip on this map today");
        let free = ("c".to_string(), "Town".to_string(), duty("a", map).shift);
        shifts.free = Some(vec![free.clone(), free]);
        assert_eq!(texts(&shifts)[1..], ["shift take 0", "shift take 1"]);
        shifts.run("take 7", map, 0.0);
        assert!(shifts.asked.is_none(), "it is not on the page");
    }

    #[test]
    fn a_shift_goes_on_after_the_trips_that_are_done() {
        let told = |next: usize| {
            json!({
                "company": { "board": [duty("a", "m")] },
                "next": next,
                "drive_on": "2006-12-31",
            })
        };
        let at = |n| drive_of(&told(n), "a").map(|d| (d.trip, d.leaves));
        assert_eq!(at(0), Ok((2, 36_000.0)));
        assert_eq!(at(1), Ok((3, 39_600.0)));
        assert_eq!(at(5), Ok((3, 39_600.0)));
        assert!(drive_of(&told(0), "b").is_err());
    }
}
