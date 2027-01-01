//! What each member of a company drove, week by week, and what they get for it.

use super::day::{after, weekday};
use super::*;

const WEEKS_KEPT: usize = 8;
const TARGET_TRIPS: u32 = 200;
const TARGET_BONUS: i64 = 2_000;
const SHARE_MAX: u32 = 80;
/// A driver's part of what a trip brings, in percent, where the company has not chosen one.
const SHARE: u32 = 35;

/// A member's week, from its Monday on.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Results {
    pub from: String,
    pub trips: u32,
    pub metres: f64,
    /// The average of its trips.
    pub mark: f64,
    pub pay: i64,
    pub bonus: i64,
}

/// A member who drives `trips` in a week gets `bonus` once; no trips: there is no target.
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Target {
    pub trips: u32,
    pub bonus: i64,
}

pub(crate) fn monday(day: &str) -> String {
    after(day, -(weekday(day) as i64))
}

impl Shared {
    /// The driver's part, from 0 to 1, of a shift taken when it was `percent`.
    pub(crate) fn part(percent: Option<u32>) -> f64 {
        f64::from(percent.unwrap_or(SHARE)) / 100.0
    }

    pub(crate) fn set_share(&mut self, percent: u32) -> Result<()> {
        if percent > SHARE_MAX {
            bail!("The drivers' share is too high");
        }
        self.share = Some(percent);
        Ok(())
    }

    pub(crate) fn set_target(&mut self, trips: u32, bonus: i64) -> Result<()> {
        if trips > TARGET_TRIPS || !(0..=TARGET_BONUS).contains(&bonus) {
            bail!("This target is too high");
        }
        self.target = Target { trips, bonus };
        Ok(())
    }

    /// A duty is over: into its driver's week, and the bonus once the target is reached.
    pub(crate) fn count_week(&mut self, by: &str, today: &str, d: &Duty) -> Result<()> {
        let target = self.target;
        let Some(m) = self.members.iter_mut().find(|m| m.id == by) else {
            return Ok(());
        };
        let from = monday(today);
        if m.weeks.first().is_none_or(|w| w.from != from) {
            m.weeks.insert(
                0,
                Results {
                    from,
                    ..Default::default()
                },
            );
            m.weeks.truncate(WEEKS_KEPT);
        }
        let w = &mut m.weeks[0];
        let (had, new) = (f64::from(w.trips), f64::from(d.trips));
        w.mark = (w.mark * had + d.mark * new) / (had + new).max(1.0);
        w.trips += d.trips;
        w.metres += d.metres;
        w.pay += d.pay;
        if target.trips == 0 || target.bonus == 0 || w.bonus > 0 || w.trips < target.trips {
            return Ok(());
        }
        w.bonus = target.bonus;
        m.earned += target.bonus;
        self.at_office(by, today, |o| {
            o.book("bonus", by, -target.bonus, "");
            Ok(())
        })?;
        self.tell(Event {
            date: today.into(),
            by: by.into(),
            what: "bonus".into(),
            n: target.trips.into(),
            ..Default::default()
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::members::{Member, Role};

    // A Thursday.
    const DAY: &str = "2026-12-31";

    fn company() -> Shared {
        let member = |id: &str, role| Member {
            id: id.into(),
            name: id.into(),
            role,
            ..Default::default()
        };
        Shared {
            members: vec![member("ann", Role::Director), member("bob", Role::Driver)],
            money: 1000,
            ..Default::default()
        }
    }

    fn drove(trips: u32, mark: f64) -> Duty {
        Duty {
            trips,
            mark,
            metres: 1000.0 * f64::from(trips),
            pay: 10,
            ..Default::default()
        }
    }

    #[test]
    fn a_week_adds_up_and_the_next_one_starts_anew() {
        let mut s = company();
        s.count_week("bob", DAY, &drove(1, 100.0)).unwrap();
        s.count_week("bob", "2027-01-03", &drove(3, 60.0)).unwrap();
        s.count_week("bob", "2027-01-04", &drove(2, 50.0)).unwrap();
        let w = &s.members[1].weeks;
        assert_eq!((w[1].trips, w[1].mark, w[1].pay), (4, 70.0, 20));
        assert_eq!((w[0].from.as_str(), w[0].trips), ("2027-01-04", 2));
        for k in 1..20 {
            let day = after(DAY, 7 * k);
            s.count_week("bob", &day, &drove(1, 50.0)).unwrap();
        }
        assert_eq!(s.members[1].weeks.len(), WEEKS_KEPT);
    }

    #[test]
    fn the_bonus_is_paid_once_a_week() {
        let mut s = company();
        s.set_target(3, 100).unwrap();
        s.count_week("bob", DAY, &drove(2, 80.0)).unwrap();
        assert_eq!(s.money, 1000);
        s.count_week("bob", DAY, &drove(1, 80.0)).unwrap();
        s.count_week("bob", DAY, &drove(5, 80.0)).unwrap();
        assert_eq!((s.money, s.members[1].earned), (900, 100));
        assert_eq!((s.ledger[0].kind.as_str(), s.events.len()), ("bonus", 1));
        s.count_week("bob", "2027-01-05", &drove(3, 80.0)).unwrap();
        assert_eq!(s.money, 800);
        assert!(s.set_target(3, -1).is_err() && s.set_target(3, 1 << 40).is_err());
    }

    #[test]
    fn a_company_from_before_pays_what_it_always_did() {
        assert_eq!(Shared::part(company().share), 0.35);
        let mut s = company();
        assert!(s.set_share(81).is_err());
        s.set_share(0).unwrap();
        assert_eq!(Shared::part(s.share), 0.0);
    }
}
