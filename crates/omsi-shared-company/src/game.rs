//! The player's shifts for the running game: what its menu shows of them, and the questions to
//! the service, asked on a thread of their own.

use super::*;
use omsi_launcher_lib::campaign::{Duty, map_key};
use std::fmt::Display;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// A text in the player's language with its holes filled.
pub type Fill = fn(&str, &[(&str, &dyn Display)]) -> String;

/// Where the timetable is picked up.
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub line: String,
    pub tour: String,
    /// The tour's trip, from 0, and when it leaves (seconds of `date`).
    pub trip: usize,
    pub leaves: f64,
    pub date: String,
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
    pub(super) wrong: Option<String>,
}

type Told = (Option<News>, Option<i64>, Seen);

#[derive(Default)]
pub struct Shifts {
    asked: Option<Receiver<Result<Told, String>>>,
    seen: Seen,
    wrong: Option<String>,
    paid: Option<i64>,
}

/// Whether the player is in a company at all.
pub fn is_member() -> bool {
    is_open() && joined(&core::data_dir()).is_ok_and(|all| all.iter().any(|j| !j.waiting))
}

impl Shifts {
    fn ask(
        &mut self,
        what: impl FnOnce(&Player) -> Result<(Option<News>, Option<i64>), String> + Send + 'static,
    ) {
        if self.asked.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let started = std::thread::Builder::new()
            .name("company-shifts".into())
            .spawn(move || {
                let dir = core::data_dir();
                let told = Player::of(&dir).and_then(|me| {
                    let (news, paid) = what(&me)?;
                    let seen = me.shifts().unwrap_or_else(|why| Seen {
                        wrong: Some(why),
                        ..Default::default()
                    });
                    Ok((news, paid, seen))
                });
                let _ = tx.send(told);
            });
        match started {
            Ok(_) => (self.asked, self.wrong, self.paid) = (Some(rx), None, None),
            Err(e) => self.wrong = Some(err(e)),
        }
    }

    pub fn look(&mut self) {
        self.ask(|_| Ok((None, None)));
    }

    /// `action` is one of those `rows` gave.
    pub fn run(&mut self, action: &str) {
        let action = action.trim();
        if action == "end" {
            return self.ask(|me| {
                let Duty { shift, pay, .. } = me.end()?;
                let (line, tour) = (shift.line, shift.number);
                Ok((Some(News::Ended { line, tour }), Some(pay)))
            });
        }
        let Some((id, duty)) = action.split_once(' ') else {
            return;
        };
        let (id, duty) = (id.to_string(), duty.to_string());
        self.ask(move |me| {
            let told = me.start_duty(&id, &duty)?;
            Ok((Some(News::Drive(drive_of(&told, &duty)?)), None))
        });
    }

    /// Once a frame.
    pub fn news(&mut self) -> Option<News> {
        let told = match self.asked.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(told) => told,
            Err(TryRecvError::Disconnected) => Err(NO_SERVICE.into()),
        };
        self.asked = None;
        match told {
            Ok((news, paid, mut seen)) => {
                self.wrong = seen.wrong.take();
                (self.seen, self.paid) = (seen, paid);
                Some(news.unwrap_or(News::Look))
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
        let mut rows: Vec<Row> = self.wrong.iter().map(|e| note(e)).collect();
        rows.extend(self.paid.map(|n| Row {
            name: tr(
                "The company paid you {pay}",
                &[("{pay}", &format!("{n} €"))],
            ),
            ..Default::default()
        }));
        for (id, company, d) in &self.seen.duties {
            let s = &d.shift;
            let km = s.km.round();
            let trips = match s.trips {
                1 => tr("1 trip, {km} km", &[("{km}", &km)]),
                n => tr("{n} trips, {km} km", &[("{n}", &n), ("{km}", &km)]),
            };
            let on = self.seen.on.as_ref();
            let mine = on.filter(|(on, _)| *on == d.id).map(|(_, done)| *done);
            // (one at a time, and the map stays the one that is loaded)
            let ready = map_key(&s.map) == map_key(map)
                && mine.map_or(on.is_none(), |done| done < s.trips as usize);
            let drive = tr(if mine.is_some() { "Drive on" } else { "Drive" }, &[]);
            rows.push(Row {
                name: format!(
                    "{}   {} {}   {} – {}",
                    time(s.start),
                    tr("Line", &[]),
                    s.line,
                    s.from,
                    s.to
                ),
                detail: format!("{}, {trips}, {company}", d.date),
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
            rows.push(note(
                "Nothing planned. Take a trip on the company's board in the launcher.",
            ));
        }
        rows
    }
}

fn drive_of(told: &Value, duty: &str) -> Result<Drive, String> {
    let d = board_of(told).into_iter().find(|d| d.id == duty);
    let s = d.ok_or("This trip is not there any more")?.shift;
    let done = told["driven"].as_u64().unwrap_or(0) as usize;
    let done = done.min((s.trips as usize).saturating_sub(1));
    Ok(Drive {
        trip: (s.first + done).saturating_sub(1),
        leaves: s.leaves.get(done).copied().unwrap_or(s.start),
        line: s.line,
        tour: s.number,
        date: told["drive_on"].as_str().unwrap_or_default().into(),
    })
}

fn board_of(told: &Value) -> Vec<Duty> {
    serde_json::from_value(told["company"]["board"].clone()).unwrap_or_default()
}

impl Player<'_> {
    fn end(&self) -> Result<Duty, String> {
        let on = self.on_duty()?;
        let told = self.end_duty()?;
        let paid = board_of(&told).into_iter().find(|d| on["duty"] == d.id);
        Ok(paid.unwrap_or_default())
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
                    let name = told["company"]["name"].as_str().unwrap_or_default();
                    let mine = board_of(&told)
                        .into_iter()
                        .filter(|d| d.open() && told["me"] == d.member.as_str());
                    let mine = mine.map(|d| (id.clone(), name.to_string(), d));
                    seen.duties.extend(mine);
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
        rows.into_iter().filter_map(|r| Some(r.button?.1)).collect()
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
    fn a_shift_goes_on_after_the_trips_that_are_done() {
        let told = |driven: usize| {
            json!({
                "company": { "board": [duty("a", "m")] },
                "driven": driven,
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
