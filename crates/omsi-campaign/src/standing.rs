//! The same shift each week, and a shift its driver cannot drive.

use super::board::BOARD_DAYS;
use super::day::{after, number};
use super::*;

const WEEKLY_EACH: usize = 14;
const WEEKLY_MAX: usize = 200;

/// A shift that is put on the board again each week, two weeks ahead like all others.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Weekly {
    pub id: String,
    pub member: String,
    pub given: String,
    pub shift: Shift,
    /// The last day it was put on the board for.
    pub last: String,
}

impl Shared {
    pub(crate) fn each_week(&mut self, by: &str, today: &str, duty: &str) -> Result<()> {
        let k = self.duty(duty)?;
        if self.board[k].member != by && !self.plans(by) {
            bail!("Your role does not allow this");
        }
        if !self.board[k].weekly.is_empty() {
            return Ok(());
        }
        let member = self.board[k].member.clone();
        let own = self.weekly.iter().filter(|w| w.member == member).count();
        if own >= WEEKLY_EACH || self.weekly.len() >= WEEKLY_MAX {
            bail!("There are too many trips on the board");
        }
        self.duties += 1;
        // (begins as every duty does: that is how a bus lent for one is known)
        let id = format!("dutyw{}", self.duties);
        let d = &mut self.board[k];
        d.weekly.clone_from(&id);
        let w = Weekly {
            id,
            member,
            given: d.given.clone(),
            shift: d.shift.clone(),
            last: d.date.clone(),
        };
        self.weekly.push(w);
        self.fill_weeks(number(today).unwrap_or_default());
        Ok(())
    }

    /// What is on the board already stays there.
    pub(crate) fn end_weekly(&mut self, by: &str, id: &str) -> Result<()> {
        let plans = self.plans(by);
        let Some(k) = self.weekly.iter().position(|w| w.id == id) else {
            return Ok(());
        };
        if self.weekly[k].member != by && !plans {
            bail!("Your role does not allow this");
        }
        self.weekly.remove(k);
        for d in self.board.iter_mut().filter(|d| d.weekly == id) {
            d.weekly.clear();
        }
        Ok(())
    }

    /// A day on which it cannot be put there (somebody has it, the line was given up) is left out.
    pub(crate) fn fill_weeks(&mut self, now: i64) {
        for k in 0..self.weekly.len() {
            loop {
                let w = &self.weekly[k];
                let date = after(&w.last, 7);
                let days = number(&date).map(|d| d - now);
                let Some(days) = days.filter(|d| *d <= BOARD_DAYS) else {
                    break;
                };
                let mut d = Duty {
                    id: format!("{}-{date}", w.id),
                    date: date.clone(),
                    member: w.member.clone(),
                    given: w.given.clone(),
                    shift: w.shift.clone(),
                    weekly: w.id.clone(),
                    ..Default::default()
                };
                self.weekly[k].last = date;
                if days >= 0 && self.room_for(&mut d).is_ok() {
                    self.board.push(d);
                }
            }
        }
    }

    /// Whether the others are asked to take it over; it stays its driver's until somebody does.
    pub(crate) fn offer(&mut self, by: &str, duty: &str, on: bool) -> Result<()> {
        let k = self.own_duty(by, duty)?;
        if self.board[k].state != DutyState::Reserved {
            bail!("This shift is being driven");
        }
        self.board[k].offered = on;
        Ok(())
    }

    pub(crate) fn take_over(&mut self, by: &str, duty: &str) -> Result<()> {
        let k = self.duty(duty)?;
        if !self.board[k].offered || self.board[k].member == by {
            bail!("Somebody has this trip already");
        }
        self.may_hold(by)?;
        let d = &mut self.board[k];
        (d.member, d.offered) = (by.into(), false);
        d.given.clear();
        d.weekly.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::members::{Act, Member, Order, Role};

    // A Thursday.
    const DAY: &str = "2026-12-31";
    const MAP: &str = "maps/Town/global.cfg";

    fn send(s: &mut Shared, by: &str, day: &str, act: Act) -> Result<bool> {
        let id = format!("{}-{by}", s.orders_done());
        s.order(by, day, &Order { id, act })
    }

    fn company() -> Shared {
        let member = |id: &str, role| Member {
            id: id.into(),
            name: id.into(),
            role,
            ..Default::default()
        };
        let mut s = Shared {
            members: vec![
                member("ann", Role::Director),
                member("bob", Role::Driver),
                member("cem", Role::Driver),
            ],
            ..Default::default()
        };
        s.firm.contracts.push(Contract {
            map: MAP.into(),
            line: "12".into(),
            trip_pay: 100,
            until: "2027-06-01".into(),
            ..Default::default()
        });
        let shift = Shift {
            map: MAP.into(),
            line: "12".into(),
            tour: "1".into(),
            first: 1,
            trips: 2,
            ..Default::default()
        };
        let (member, date, shift) = ("bob".into(), DAY.into(), Box::new(shift));
        let take = Act::TakeDuty {
            member,
            date,
            shift,
        };
        send(&mut s, "bob", DAY, take).unwrap();
        s
    }

    fn days(s: &Shared) -> Vec<&str> {
        s.board.iter().map(|d| d.date.as_str()).collect()
    }

    #[test]
    fn a_weekly_shift_comes_back_until_it_is_ended() {
        let mut s = company();
        let duty = s.board[0].id.clone();
        send(&mut s, "bob", DAY, Act::EachWeek { duty }).unwrap();
        assert_eq!(days(&s), [DAY, "2027-01-07", "2027-01-14"]);
        let seen = s.seen_by("bob", "2027-01-07").unwrap();
        assert_eq!(seen.board.last().unwrap().date, "2027-01-21");
        let duty = s.board[1].id.clone();
        send(&mut s, "bob", "2027-01-07", Act::DropDuty { duty }).unwrap();
        assert!(
            s.board
                .iter()
                .any(|d| d.id == seen.board.last().unwrap().id)
        );
        assert!(!days(&s).contains(&"2027-01-07"), "one week was left out");
        let weekly = s.weekly[0].id.clone();
        let end = Act::EndWeekly { weekly };
        assert!(send(&mut s, "cem", "2027-01-08", end.clone()).is_err());
        send(&mut s, "bob", "2027-01-08", end).unwrap();
        let on = Act::Free { days: [true; 7] };
        send(&mut s, "bob", "2027-01-21", on).unwrap();
        assert_eq!(*days(&s).last().unwrap(), "2027-01-21");
    }

    #[test]
    fn a_weekly_shift_leaves_with_its_driver() {
        let mut s = company();
        let duty = s.board[0].id.clone();
        send(&mut s, "bob", DAY, Act::EachWeek { duty }).unwrap();
        send(&mut s, "bob", DAY, Act::Leave).unwrap();
        assert!(s.weekly.is_empty() && s.board.is_empty());
    }

    #[test]
    fn a_shift_changes_hands_once() {
        let mut s = company();
        let duty = s.board[0].id.clone();
        let over = || Act::TakeOver { duty: duty.clone() };
        assert!(send(&mut s, "cem", DAY, over()).is_err(), "not offered");
        let offer = |on| Act::OfferDuty {
            duty: duty.clone(),
            on,
        };
        assert!(send(&mut s, "cem", DAY, offer(true)).is_err());
        send(&mut s, "bob", DAY, offer(true)).unwrap();
        assert_eq!(s.board[0].member, "bob", "until somebody takes it");
        send(&mut s, "cem", DAY, over()).unwrap();
        assert!(send(&mut s, "ann", DAY, over()).is_err());
        assert_eq!((s.board[0].member.as_str(), s.board.len()), ("cem", 1));
        assert_eq!(
            (s.events[0].what.as_str(), s.events[0].member.as_str()),
            ("take_over", "bob")
        );
    }

    #[test]
    fn a_shift_on_the_road_is_not_offered() {
        let mut s = company();
        let duty = s.board[0].id.clone();
        let (bus, on) = (String::new(), true);
        let offer = Act::OfferDuty {
            duty: duty.clone(),
            on,
        };
        send(&mut s, "bob", DAY, offer.clone()).unwrap();
        send(&mut s, "bob", DAY, Act::StartDuty { duty, bus }).unwrap();
        assert!(!s.board[0].offered);
        assert!(send(&mut s, "bob", DAY, offer).is_err());
    }
}
