//! The board of a company with several players: who drives which part of which tour. Only what
//! somebody holds is kept; the free trips are those of the timetable every player has.

use super::day::{after, number, weekday};
use super::*;

pub(crate) const BOARD_DAYS: i64 = 14;
const BOARD_MAX: usize = 400;
const HELD_MAX: usize = 20;
const TRIPS_MAX: u32 = 60;
const LINES_MAX: usize = 1000;
const MODELS_MAX: usize = 500;
const TEXT_MAX: usize = 160;

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DutyState {
    #[default]
    Reserved,
    Driving,
    Done,
    Missed,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Duty {
    pub id: String,
    pub date: String,
    pub member: String,
    /// Who gave it to them; empty when they took it.
    pub given: String,
    pub state: DutyState,
    pub shift: Shift,
    /// What the town paid for a trip when it was taken: the line may be given up meanwhile.
    pub fee: i64,
    /// The driver's part of it in percent, as it was then.
    pub share: Option<u32>,
    /// The driver cannot drive it and asks who takes it.
    pub offered: bool,
    /// The `Weekly` it came from, or that began with it.
    pub weekly: String,
    /// How many of its trips were driven, how far and how well.
    pub trips: u32,
    /// Which ones, counted from 0. Empty on a duty from before this was kept: its first ones.
    pub driven: Vec<usize>,
    pub metres: f64,
    pub mark: f64,
    /// What the driver got.
    pub pay: i64,
    /// The company's bus it is driven with; empty for one of the driver's own.
    pub bus: String,
}

impl Duty {
    pub fn open(&self) -> bool {
        matches!(self.state, DutyState::Reserved | DutyState::Driving)
    }

    fn meets(&self, date: &str, s: &Shift) -> bool {
        let own = &self.shift;
        let end = |first: usize, trips: u32| first.saturating_add(trips as usize);
        let asked = |n: usize| (s.first..end(s.first, s.trips)).contains(&n);
        // (what was left undriven is free again)
        let held = match self.state {
            DutyState::Done if !self.driven.is_empty() => {
                self.driven.iter().any(|k| asked(own.first + k))
            }
            DutyState::Done => {
                own.first < end(s.first, s.trips) && s.first < end(own.first, self.trips)
            }
            _ => own.first < end(s.first, s.trips) && s.first < end(own.first, own.trips),
        };
        self.state != DutyState::Missed
            && self.date == date
            && line_key(&own.map, &own.line) == line_key(&s.map, &s.line)
            && own.tour == s.tour
            && held
    }
}

fn short(text: &str) -> String {
    clean(text, TEXT_MAX)
}

fn sound(n: f64, max: f64) -> f64 {
    if n.is_finite() {
        n.clamp(0.0, max)
    } else {
        0.0
    }
}

/// A shift as somebody sent it, with nothing in it that the board could not hold.
fn checked(s: &Shift) -> Result<Shift> {
    if s.trips == 0 || s.trips > TRIPS_MAX || s.first == 0 || s.tour.is_empty() {
        bail!("This trip is not in the timetable");
    }
    let day = 2.0 * 86_400.0;
    Ok(Shift {
        kind: ShiftKind::at(sound(s.start, day)),
        map: short(&s.map),
        line: short(&s.line),
        tour: short(&s.tour),
        number: short(&s.number),
        first: s.first,
        trips: s.trips,
        more: 0,
        start: sound(s.start, day),
        end: sound(s.end, day),
        from: short(&s.from),
        to: short(&s.to),
        km: sound(s.km, 2000.0),
        stops: Vec::new(),
        leaves: s
            .leaves
            .iter()
            .take(s.trips as usize)
            .map(|t| sound(*t, day))
            .collect(),
    })
}

/// Whether nobody on `board` holds a trip of `s` that day.
pub fn is_free(board: &[Duty], date: &str, s: &Shift) -> bool {
    checked(s).is_ok_and(|s| !board.iter().any(|d| d.meets(date, &s)))
}

impl Shared {
    pub(crate) fn take(
        &mut self,
        by: &str,
        today: &str,
        member: &str,
        date: &str,
        s: &Shift,
    ) -> Result<()> {
        let shift = checked(s)?;
        let date = date.trim();
        let days = number(date).zip(number(today)).map(|(d, t)| d - t);
        // (it is another day already, or still, elsewhere on earth)
        if !days.is_some_and(|d| (-1..=BOARD_DAYS).contains(&d)) {
            bail!("The board covers two weeks from today");
        }
        if self.member(member).is_none() {
            bail!("This person is not a member any more");
        }
        let mut d = Duty {
            id: format!("duty{}", self.duties + 1),
            date: date.into(),
            member: member.into(),
            given: if by == member { "" } else { by }.into(),
            shift,
            ..Default::default()
        };
        self.room_for(&mut d)?;
        self.duties += 1;
        self.board.push(d);
        Ok(())
    }

    /// Whether `d` can go on the board now; it gets what the company pays for it.
    pub(crate) fn room_for(&mut self, d: &mut Duty) -> Result<()> {
        let contract = self.firm.contract_on(&d.shift.map, &d.shift.line);
        let Some(fee) = contract.map(|c| c.trip_pay) else {
            bail!("The company does not serve this line");
        };
        if self.board.iter().any(|x| x.meets(&d.date, &d.shift)) {
            bail!("Somebody has this trip already");
        }
        self.check_room(&d.member)?;
        if self.board.len() >= BOARD_MAX {
            self.forget_one();
        }
        (d.fee, d.share) = (fee, self.share);
        Ok(())
    }

    /// Whether one more open duty fits, for `member` and for the company.
    pub(crate) fn check_room(&self, member: &str) -> Result<()> {
        self.may_hold(member)?;
        if self.board.iter().filter(|x| x.open()).count() >= BOARD_MAX {
            bail!("There are too many trips on the board");
        }
        Ok(())
    }

    pub(crate) fn may_hold(&self, member: &str) -> Result<()> {
        let held = self.board.iter().filter(|d| d.open() && d.member == member);
        if held.count() >= HELD_MAX {
            bail!("There are too many trips on the board");
        }
        Ok(())
    }

    /// Room on the board: what was missed goes first, then the oldest that is done.
    fn forget_one(&mut self) {
        let closed = self.board.iter().enumerate().filter(|(_, d)| !d.open());
        let first = closed.min_by_key(|(_, d)| (d.state == DutyState::Done, &d.date));
        if let Some(k) = first.map(|(k, _)| k) {
            self.board.remove(k);
        }
    }

    /// An open duty of the board, for its driver or for who plans.
    pub(crate) fn duty(&self, id: &str) -> Result<usize> {
        let at = self.board.iter().position(|d| d.id == id && d.open());
        at.ok_or_else(|| anyhow::anyhow!("This trip is not there any more"))
    }

    pub(crate) fn give_back(&mut self, by: &str, id: &str) -> Result<()> {
        let k = self.duty(id)?;
        if self.board[k].member != by && !self.plans(by) {
            bail!("Your role does not allow this");
        }
        self.board.remove(k);
        Ok(())
    }

    pub(crate) fn own_duty(&self, by: &str, id: &str) -> Result<usize> {
        let k = self.duty(id)?;
        if self.board[k].member != by {
            bail!("Somebody has this trip already");
        }
        Ok(k)
    }

    pub(crate) fn set_out(&mut self, by: &str, today: &str, id: &str, bus: &str) -> Result<()> {
        let k = self.own_duty(by, id)?;
        if self.board[k].state == DutyState::Driving {
            return Ok(());
        }
        // (it is tomorrow already elsewhere on earth)
        let days = number(&self.board[k].date).zip(number(today));
        if days.is_none_or(|(d, t)| d > t + 1) {
            bail!("This shift is on another day");
        }
        let out = |d: &Duty| d.member == by && d.state == DutyState::Driving;
        if self.board.iter().any(out) {
            bail!("End the shift you are driving first");
        }
        if !bus.is_empty() {
            self.lend(bus, today)?;
            self.board[k].bus = bus.into();
        }
        (self.board[k].state, self.board[k].offered) = (DutyState::Driving, false);
        Ok(())
    }

    /// The end of a duty, as its driver's game counted it. It is paid here and nowhere else, and
    /// a duty that is done is not open any more.
    pub(crate) fn bring_home(
        &mut self,
        by: &str,
        today: &str,
        id: &str,
        trips: &[Driven],
    ) -> Result<()> {
        let k = self.own_duty(by, id)?;
        let shift = self.board[k].shift.clone();
        let places = shift.places(trips.iter().map(|t| t.number));
        let counted: Vec<(usize, &Driven)> = places
            .into_iter()
            .zip(trips)
            .filter_map(|(k, t)| Some((k?, t)))
            .collect();
        if counted.is_empty() || self.board[k].state != DutyState::Driving {
            bail!("No trip was driven");
        }
        let part = |m: Option<f64>| m.map(|m| sound(m, 100.0));
        let driven: Vec<Driven> = counted
            .iter()
            .map(|(k, t)| Driven {
                time: t.time,
                terminus: short(&t.terminus),
                number: shift.first + k,
                metres: sound(t.metres, 200_000.0),
                served: t.served.max(0),
                stops: t.stops.max(0),
                total: sound(t.total, 100.0),
                mark: sound(t.total, 100.0),
                marks: Marks {
                    punctuality: part(t.marks.punctuality),
                    smoothness: part(t.marks.smoothness),
                    safety: part(t.marks.safety),
                    passengers: part(t.marks.passengers),
                    tickets: part(t.marks.tickets),
                },
                unfair: false,
                by: by.into(),
            })
            .collect();
        let fee = self.board[k].fee;
        let worth: f64 = driven.iter().map(|t| 0.75 + t.mark / 400.0).sum();
        let income = (fee as f64 * worth) as i64;
        let pay = (income as f64 * Shared::part(self.board[k].share)) as i64;
        let line = shift.line.clone();
        let active = Active {
            shift,
            bus: self.board[k].bus.clone(),
            trips: driven,
            ..Default::default()
        };
        self.at_office(by, today, |o| {
            o.own_trips(&active, &active.trips.iter().collect::<Vec<_>>());
            o.book("service", by, income, &line);
            o.book("wages", by, -pay, &line);
            Ok(())
        })?;
        if let Some(m) = self.members.iter_mut().find(|m| m.id == by) {
            m.earned += pay;
            m.trips += active.trips.len() as u32;
        }
        let d = &mut self.board[k];
        (d.state, d.pay) = (DutyState::Done, pay);
        d.trips = active.trips.len() as u32;
        d.driven = counted.iter().map(|(k, _)| *k).collect();
        d.metres = active.trips.iter().map(|t| t.metres).sum();
        d.mark = active.trips.iter().map(|t| t.mark).sum::<f64>() / f64::from(d.trips);
        let d = d.clone();
        self.count_week(by, today, &d)
    }

    /// The days gone by since the last order: the hired drivers drove, the weeks were closed,
    /// and what nobody brought home is missed.
    pub(crate) fn catch_up(&mut self, today: &str) -> Result<()> {
        let Some(now) = number(today) else {
            bail!("The day cannot be read");
        };
        let last = number(&self.day).unwrap_or(now).max(now - 60);
        for k in last..now {
            let day = after(today, k - now);
            self.at_office("", &day, |o| {
                o.fleet_day();
                if weekday(&day) == 6 {
                    o.close_week(|_, _| 0, "");
                }
                Ok(())
            })?;
        }
        if last < now || self.day.is_empty() {
            self.day = today.into();
        }
        self.turn_board(now);
        Ok(())
    }

    /// The board as it is on the day `now`.
    pub(crate) fn turn_board(&mut self, now: i64) {
        let age = |d: &Duty| now - number(&d.date).unwrap_or(0);
        for d in self.board.iter_mut().filter(|d| d.open() && age(d) > 1) {
            d.state = DutyState::Missed;
        }
        self.board.retain(|d| age(d) <= BOARD_DAYS);
        self.fill_weeks(now);
    }

    /// Those who have left hold nothing.
    pub(crate) fn clear_board(&mut self) {
        let here: Vec<&str> = self.members.iter().map(|m| m.id.as_str()).collect();
        self.board
            .retain(|d| !d.open() || here.contains(&d.member.as_str()));
        self.weekly.retain(|w| here.contains(&w.member.as_str()));
    }

    /// The market, the applicants and the lines on offer, once a week, from the maps and buses
    /// of the member who opens it.
    pub(crate) fn open_week(
        &mut self,
        by: &str,
        today: &str,
        home: &str,
        lines: &[LineFact],
        models: &[Model],
    ) -> Result<()> {
        let monday = results::monday(today);
        if self.opened == monday {
            bail!("The office is open already this week");
        }
        if lines.is_empty() || lines.len() > LINES_MAX || models.len() > MODELS_MAX {
            bail!("This map has no timetable to make a career on");
        }
        let home = short(home);
        // (the lines of the other maps the company serves stay as they were)
        self.lines.retain(|l| map_key(&l.map) != map_key(&home));
        self.lines.truncate(LINES_MAX.saturating_sub(lines.len()));
        self.lines.extend(lines.iter().map(|l| LineFact {
            map: home.clone(),
            line: short(&l.line),
            ends: l.ends.iter().take(2).map(|e| short(e)).collect(),
            trips_day: l.trips_day.min(2000),
            km: sound(l.km, 200.0),
            minutes: sound(l.minutes, 1440.0),
        }));
        let models: Vec<Model> = models
            .iter()
            .map(|m| {
                let bus = short(&m.bus);
                let hidden = self.unnamed.iter().any(|u| u.eq_ignore_ascii_case(&bus));
                let shown = |text: String| if hidden { String::new() } else { text };
                Model {
                    name: if hidden { "Bus".into() } else { short(&m.name) },
                    maker: shown(short(&m.maker)),
                    link: shown(fleet::page(&m.link)),
                    bus,
                    ..m.clone()
                }
            })
            .collect();
        for b in &mut self.firm.buses {
            // (one bought before a company told this, or whose maker has a page since)
            let same = |m: &&Model| m.bus.eq_ignore_ascii_case(&b.model.bus);
            if let Some(m) = models.iter().find(same) {
                (b.model.maker, b.model.link) = (m.maker.clone(), m.link.clone());
            }
        }
        self.at_office(by, today, |o| {
            let known = Standing {
                home: &home,
                trust: 0,
                trainee: None,
            };
            o.open_week(&models, &known);
            Ok(())
        })?;
        self.opened = monday;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A Thursday.
    const DAY: &str = "2026-12-31";
    const MAP: &str = "maps/Town/global.cfg";

    fn send(s: &mut Shared, by: &str, day: &str, act: Act) -> Result<bool> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SENT: AtomicU32 = AtomicU32::new(0);
        let id = SENT.fetch_add(1, Ordering::Relaxed).to_string();
        s.order(by, day, &Order { id, act })
    }

    fn company() -> Shared {
        let new = NewShared {
            id: "company".into(),
            name: "Town buses".into(),
            depot: "Depot".into(),
            founder: "ann".into(),
            player: "Ann".into(),
        };
        let mut s = Shared::found(new, DAY, 7).unwrap();
        for (id, role) in [("bob", Role::Driver), ("cem", Role::Driver)] {
            s.members.push(Member {
                id: id.into(),
                name: id.into(),
                role,
                ..Default::default()
            });
        }
        s.firm.contracts.push(Contract {
            id: "c1".into(),
            map: MAP.into(),
            line: "12".into(),
            trip_pay: 100,
            trips_week: 10,
            until: "2027-02-01".into(),
            ..Default::default()
        });
        s
    }

    fn shift(first: usize, trips: u32) -> Shift {
        Shift {
            map: MAP.into(),
            line: "12".into(),
            tour: "1".into(),
            first,
            trips,
            start: 36_000.0,
            ..Default::default()
        }
    }

    fn take(s: &mut Shared, by: &str, member: &str, sh: Shift) -> Result<bool> {
        let act = Act::TakeDuty {
            member: member.into(),
            date: DAY.into(),
            shift: Box::new(sh),
        };
        send(s, by, DAY, act)
    }

    fn end(s: &mut Shared, by: &str, marks: &[f64]) -> Result<bool> {
        let trips = marks.iter().map(|m| Driven {
            total: *m,
            metres: 5000.0,
            ..Default::default()
        });
        let duty = s.board[0].id.clone();
        let trips = trips.collect();
        let _ = send(
            s,
            by,
            DAY,
            Act::StartDuty {
                duty: duty.clone(),
                bus: String::new(),
            },
        );
        send(
            s,
            by,
            DAY,
            Act::EndDuty {
                duty,
                trips,
                wear: Vec::new(),
            },
        )
    }

    #[test]
    fn a_trip_has_one_driver() {
        let mut s = company();
        assert!(is_free(&s.board, DAY, &shift(2, 3)));
        take(&mut s, "bob", "bob", shift(2, 3)).unwrap();
        assert!(!is_free(&s.board, DAY, &shift(4, 2)) && is_free(&s.board, DAY, &shift(5, 1)));
        for (first, trips) in [(2, 3), (1, 2), (4, 1), (1, 9)] {
            assert!(take(&mut s, "cem", "cem", shift(first, trips)).is_err());
        }
        take(&mut s, "cem", "cem", shift(5, 1)).unwrap();
        take(&mut s, "cem", "cem", shift(1, 1)).unwrap();
        assert_eq!(s.board.len(), 3);
        let other = Shift {
            line: "13".into(),
            ..shift(9, 1)
        };
        assert!(take(&mut s, "bob", "bob", other).is_err(), "no contract");
    }

    #[test]
    fn only_a_planner_gives_trips_to_others_or_takes_them_away() {
        let mut s = company();
        assert!(take(&mut s, "bob", "cem", shift(1, 1)).is_err());
        take(&mut s, "ann", "cem", shift(1, 1)).unwrap();
        assert_eq!(s.board[0].given, "ann");
        let drop = |s: &Shared| Act::DropDuty {
            duty: s.board[0].id.clone(),
        };
        let act = drop(&s);
        assert!(send(&mut s, "bob", DAY, act.clone()).is_err());
        send(&mut s, "ann", DAY, act).unwrap();
        assert!(s.board.is_empty());
    }

    #[test]
    fn a_duty_is_paid_once_and_to_its_driver_alone() {
        let mut s = company();
        let before = s.money;
        take(&mut s, "bob", "bob", shift(1, 2)).unwrap();
        assert!(end(&mut s, "cem", &[100.0]).is_err());
        assert!(end(&mut s, "bob", &[]).is_err());
        // (a third trip was never on the board, and no mark is better than 100)
        end(&mut s, "bob", &[100.0, f64::INFINITY, 100.0]).unwrap();
        assert_eq!(s.board[0].state, DutyState::Done);
        let d = &s.board[0];
        assert_eq!((d.trips, d.mark, d.metres, d.pay), (2, 50.0, 10_000.0, 61));
        assert_eq!(s.money - before, 175 - 61);
        assert_eq!((s.members[1].earned, s.members[1].trips), (61, 2));
        assert_eq!(s.firm.contracts[0].done_week, 2);
        assert!(end(&mut s, "bob", &[100.0]).is_err());
        assert_eq!(s.money - before, 175 - 61);
        assert!(take(&mut s, "cem", "cem", shift(1, 1)).is_err(), "driven");
    }

    #[test]
    fn a_line_given_up_is_still_paid_to_who_drives_it() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(1, 1)).unwrap();
        let contract = "c1".to_string();
        send(&mut s, "ann", DAY, Act::GiveUp { contract }).unwrap();
        assert!(s.firm.contracts.is_empty());
        end(&mut s, "bob", &[100.0]).unwrap();
        assert_eq!(s.board[0].pay, 35);
    }

    #[test]
    fn a_duty_nobody_set_out_on_is_not_paid() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(1, 1)).unwrap();
        let duty = s.board[0].id.clone();
        let trips = vec![Driven::default()];
        assert!(
            send(
                &mut s,
                "bob",
                DAY,
                Act::EndDuty {
                    duty,
                    trips,
                    wear: Vec::new()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn the_trips_left_undriven_are_free_again() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(1, 3)).unwrap();
        end(&mut s, "bob", &[80.0]).unwrap();
        assert!(take(&mut s, "cem", "cem", shift(1, 1)).is_err());
        take(&mut s, "cem", "cem", shift(2, 2)).unwrap();
    }

    #[test]
    fn a_trip_left_out_is_free_and_one_driven_is_not() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(4, 3)).unwrap();
        let duty = s.board[0].id.clone();
        let bus = String::new();
        send(
            &mut s,
            "bob",
            DAY,
            Act::StartDuty {
                duty: duty.clone(),
                bus,
            },
        )
        .unwrap();
        // (the last two of trips 4 to 6, one of them twice, and one of another shift)
        let trips = [5, 6, 6, 9].map(|number| Driven {
            number,
            total: 100.0,
            ..Default::default()
        });
        let (trips, wear) = (trips.to_vec(), Vec::new());
        send(&mut s, "bob", DAY, Act::EndDuty { duty, trips, wear }).unwrap();
        assert_eq!((s.board[0].trips, &s.board[0].driven[..]), (2, &[1, 2][..]));
        assert_eq!(s.members[1].trips, 2);
        for driven in [shift(5, 1), shift(6, 1), shift(4, 2)] {
            assert!(take(&mut s, "cem", "cem", driven).is_err());
        }
        take(&mut s, "cem", "cem", shift(4, 1)).unwrap();
    }

    #[test]
    fn a_duty_from_before_its_trips_were_kept_holds_the_first_ones() {
        let old = Duty {
            date: DAY.into(),
            state: DutyState::Done,
            trips: 2,
            shift: shift(1, 3),
            ..Default::default()
        };
        assert!(!is_free(std::slice::from_ref(&old), DAY, &shift(2, 1)));
        assert!(is_free(&[old], DAY, &shift(3, 1)));
    }

    #[test]
    fn a_day_is_written_in_one_way() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(1, 1)).unwrap();
        let act = Act::TakeDuty {
            member: "cem".into(),
            date: format!(" {DAY}  "),
            shift: Box::new(shift(1, 1)),
        };
        assert!(send(&mut s, "cem", DAY, act).is_err());
    }

    #[test]
    fn duties_that_are_over_make_room_for_new_ones() {
        let mut s = company();
        let closed = |k: usize, state| Duty {
            id: format!("old{k}"),
            date: DAY.into(),
            state,
            trips: 1,
            shift: shift(100 + k, 1),
            ..Default::default()
        };
        s.board = (1..BOARD_MAX).map(|k| closed(k, DutyState::Done)).collect();
        s.board.push(closed(BOARD_MAX, DutyState::Missed));
        take(&mut s, "bob", "bob", shift(1, 1)).unwrap();
        assert_eq!(s.board.len(), BOARD_MAX);
        assert!(s.board.iter().all(|d| d.state != DutyState::Missed));
        take(&mut s, "bob", "bob", shift(2, 1)).unwrap();
        assert_eq!((s.board.len(), s.board[0].id.as_str()), (BOARD_MAX, "old2"));
        for d in &mut s.board {
            d.state = DutyState::Reserved;
        }
        assert!(take(&mut s, "cem", "cem", shift(3, 1)).is_err());
    }

    #[test]
    fn what_nobody_brings_home_is_missed_and_free_again() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(1, 1)).unwrap();
        s.catch_up("2027-01-01").unwrap();
        assert!(s.board[0].open(), "it is still yesterday somewhere");
        let seen = s.seen_by("bob", "2027-01-02").unwrap();
        assert_eq!(seen.board[0].state, DutyState::Missed, "without an order");
        s.catch_up("2027-01-02").unwrap();
        assert_eq!(s.board[0].state, DutyState::Missed);
        s.catch_up("2027-01-20").unwrap();
        assert!(s.board.is_empty());
    }

    #[test]
    fn who_leaves_gives_their_trips_back() {
        let mut s = company();
        take(&mut s, "bob", "bob", shift(1, 1)).unwrap();
        send(&mut s, "bob", DAY, Act::Leave).unwrap();
        assert!(s.board.is_empty());
    }

    #[test]
    fn the_days_gone_by_are_counted_once() {
        let mut s = company();
        s.catch_up("2027-01-05").unwrap();
        // (Sunday the 3rd: the rent, and ten trips the town waited for)
        assert_eq!(s.firm.weeks.len(), 1);
        let after = (s.money, s.ledger.len());
        assert!(after.0 < OWNER_SAVINGS);
        s.catch_up("2027-01-05").unwrap();
        s.catch_up("2027-01-04").unwrap();
        assert_eq!((s.money, s.ledger.len()), after);
        assert_eq!(s.day, "2027-01-05");
    }

    #[test]
    fn what_the_moderation_took_from_a_bus_does_not_come_back_with_the_week() {
        let mut s = company();
        let model = |bus: &str| Model {
            bus: bus.into(),
            name: "Rude".into(),
            maker: "Rude".into(),
            link: "https://a.b".into(),
            ..Default::default()
        };
        s.firm.buses.push(Bus {
            id: "b1".into(),
            model: model("Vehicles/A/a.bus"),
            ..Default::default()
        });
        s.unnamed.push("vehicles/a/a.bus".into());
        let week = Act::OpenWeek {
            home: MAP.into(),
            lines: vec![LineFact {
                line: "7".into(),
                trips_day: 20,
                ..Default::default()
            }],
            models: vec![model("Vehicles/A/a.bus"), model("b.bus")],
        };
        send(&mut s, "ann", DAY, week).unwrap();
        assert_eq!(s.firm.buses[0].model.maker, "");
        assert!(!s.firm.market.is_empty());
        for m in s.firm.market.iter().map(|l| &l.model) {
            let all = [&m.name[..], &m.maker, &m.link];
            match m.bus.as_str() {
                "b.bus" => assert_eq!(all, ["Rude", "Rude", "https://a.b"]),
                _ => assert_eq!(all, ["Bus", "", ""]),
            }
        }
    }

    #[test]
    fn the_office_opens_once_a_week_with_the_lines_of_a_map() {
        let mut s = company();
        let act = || Act::OpenWeek {
            home: MAP.into(),
            lines: vec![LineFact {
                line: "7".into(),
                trips_day: 20,
                km: f64::NAN,
                ..Default::default()
            }],
            models: vec![Model {
                bus: "a.bus".into(),
                name: "A".into(),
                ..Default::default()
            }],
        };
        assert!(send(&mut s, "bob", DAY, act()).is_err());
        send(&mut s, "ann", DAY, act()).unwrap();
        assert_eq!((s.firm.market.len(), s.firm.offers.len()), (6, 1));
        assert_eq!(s.lines[0].km, 0.0);
        assert!(send(&mut s, "ann", "2027-01-01", act()).is_err());
        send(&mut s, "ann", "2027-01-04", act()).unwrap();
    }
}
