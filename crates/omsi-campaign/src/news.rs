//! What the members of a company tell each other, and what was done in it.

use super::members::{Act, Role, Shared};
use super::*;

const NOTES_MAX: usize = 30;
const NOTES_EACH: usize = 5;
const NOTE_CHARS: usize = 280;
const NOTE_DAYS: i64 = 60;
const EVENTS_MAX: usize = 200;
const EVENT_DAYS: i64 = 30;
/// In place of who gave a shift and has left; nobody's id.
const GONE: &str = "-";

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Message {
    pub id: u64,
    pub date: String,
    pub by: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Event {
    pub date: String,
    pub by: String,
    /// The order it came from (`Act`), or "drove".
    pub what: String,
    /// The bus, line, hired driver or role it is about.
    pub about: String,
    pub member: String,
    pub n: i64,
}

impl Shared {
    pub(crate) fn write_note(&mut self, by: &str, today: &str, text: &str) -> Result<()> {
        let text = firm::clean(text, NOTE_CHARS);
        if text.is_empty() {
            bail!("There is nothing written");
        }
        if self.notes.iter().filter(|n| n.by == by).count() >= NOTES_EACH {
            bail!("Delete one of your older messages first");
        }
        self.noted += 1;
        self.notes.insert(
            0,
            Message {
                id: self.noted,
                date: today.into(),
                by: by.into(),
                text,
            },
        );
        self.notes.truncate(NOTES_MAX);
        Ok(())
    }

    pub(crate) fn delete_note(&mut self, by: &str, id: u64) -> Result<()> {
        let plans = self.plans(by);
        let Some(k) = self.notes.iter().position(|n| n.id == id) else {
            return Ok(());
        };
        if self.notes[k].by != by && !plans {
            bail!("Your role does not allow this");
        }
        self.notes.remove(k);
        Ok(())
    }

    /// What `act` is to be remembered as; asked before it is carried out, as what it is about may
    /// be gone afterwards.
    pub(crate) fn event_of(&self, by: &str, today: &str, act: &Act) -> Option<Event> {
        let f = &self.firm;
        let bus = |id: &str| f.buses.iter().find(|b| b.id == id);
        let bus = |id: &str| bus(id).map(|b| b.model.name.clone());
        let line = |all: &[firm::Contract], id: &str| {
            all.iter().find(|c| c.id == id).map(|c| c.line.clone())
        };
        let hired = |all: &[firm::Driver], id: &str| {
            all.iter().find(|d| d.id == id).map(|d| d.name.clone())
        };
        let (what, about) = match act {
            Act::Join { .. } => ("join", String::new()),
            Act::Accept { .. } => ("accept", String::new()),
            Act::SetRole { role, .. } => ("set_role", role.word().into()),
            Act::HandOver { .. } => ("hand_over", String::new()),
            Act::Leave if self.member(by).is_some() => ("leave", String::new()),
            Act::Exclude { .. } => ("exclude", String::new()),
            Act::EndDuty { duty, .. } => {
                let d = self.board.iter().find(|d| d.id == *duty)?;
                ("drove", d.shift.line.clone())
            }
            Act::BuyBus { lot } => {
                let lot = f.market.iter().find(|l| l.id == *lot)?;
                ("buy_bus", lot.model.name.clone())
            }
            Act::SellBus { bus: id } => ("sell_bus", bus(id)?),
            Act::Service { bus: id, what } if what != "refuel" => ("service", bus(id)?),
            Act::Hire { driver } => ("hire", hired(&f.applicants, driver)?),
            Act::Dismiss { driver } => ("dismiss", hired(&f.staff, driver)?),
            Act::Sign { offer } => ("sign", line(&f.offers, offer)?),
            Act::GiveUp { contract } => ("give_up", line(&f.contracts, contract)?),
            Act::Build { .. } => ("build", String::new()),
            Act::TakeOver { duty } => {
                let d = self.board.iter().find(|d| d.id == *duty)?;
                ("take_over", d.shift.line.clone())
            }
            Act::Target { trips, .. } if *trips > 0 => ("target", String::new()),
            Act::Share { .. } => ("share", String::new()),
            _ => return None,
        };
        let (member, n) = match act {
            Act::Accept { member, .. } | Act::SetRole { member, .. } | Act::HandOver { member } => {
                (member.clone(), 0)
            }
            Act::TakeOver { duty } => {
                let d = self.board.iter().find(|d| d.id == *duty)?;
                (d.member.clone(), 0)
            }
            Act::Target { trips, .. } => (String::new(), i64::from(*trips)),
            Act::Share { percent } => (String::new(), i64::from(*percent)),
            _ => Default::default(),
        };
        Some(Event {
            date: today.into(),
            by: by.into(),
            what: what.into(),
            about: firm::clean(&about, 80),
            member,
            n,
        })
    }

    pub(crate) fn remember(&mut self, mut e: Event, act: &Act) {
        if let Act::EndDuty { duty, .. } = act {
            let d = self.board.iter().find(|d| d.id == *duty);
            e.n = d.map_or(0, |d| d.trips.into());
        }
        // (who only asks to join is not in yet)
        if e.what == "join" && self.member(&e.by).is_none() {
            return;
        }
        self.tell(e);
    }

    pub(crate) fn tell(&mut self, e: Event) {
        self.events.insert(0, e);
        self.events.truncate(EVENTS_MAX);
    }

    /// What is too old goes, and so does what would name somebody who has left.
    pub(crate) fn clear_news(&mut self, now: i64) {
        let age = |date: &str| now - day::number(date).unwrap_or(0);
        let here: Vec<String> = self.members.iter().map(|m| m.id.clone()).collect();
        let keeps = |n: &Message| here.contains(&n.by) && age(&n.date) <= NOTE_DAYS;
        self.notes.retain(keeps);
        for r in self.records.values_mut() {
            r.notes.retain(keeps);
        }
        self.events.retain(|e| age(&e.date) <= EVENT_DAYS);
        let gone = |id: &mut String| {
            if !here.contains(id) {
                id.clear();
            }
        };
        for e in &mut self.events {
            gone(&mut e.by);
            gone(&mut e.member);
        }
        self.ledger.iter_mut().for_each(|e| gone(&mut e.by));
        let over = self.board.iter_mut().filter(|d| !d.open());
        over.for_each(|d| gone(&mut d.member));
        let given = self.board.iter_mut().map(|d| &mut d.given);
        let given = given.chain(self.weekly.iter_mut().map(|w| &mut w.given));
        for g in given.filter(|g| !g.is_empty()) {
            gone(g);
            // (an open shift is still one that somebody gave)
            if g.is_empty() {
                *g = GONE.into();
            }
        }
    }
}

impl Role {
    fn word(self) -> &'static str {
        match self {
            Role::Director => "director",
            Role::Dispatcher => "dispatcher",
            Role::Workshop => "workshop",
            Role::Driver => "driver",
            Role::Trainee => "trainee",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::members::{NewShared, Order};

    const DAY: &str = "2026-12-31";

    fn send(s: &mut Shared, by: &str, day: &str, act: Act) -> Result<bool> {
        let id = format!("{}-{by}", s.orders_done());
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
        s.invitation = "come-and-drive".into();
        for who in ["bob", "cem"] {
            let (name, invitation) = (who.into(), "come-and-drive".into());
            send(&mut s, who, DAY, Act::Join { name, invitation }).unwrap();
            let (member, role) = (who.into(), Role::Driver);
            send(&mut s, "ann", DAY, Act::SetRole { member, role }).unwrap();
        }
        s
    }

    fn write(s: &mut Shared, by: &str, text: &str) -> Result<bool> {
        let text = text.into();
        send(s, by, DAY, Act::Write { text })
    }

    #[test]
    fn a_note_is_short_and_its_writer_or_a_planner_deletes_it() {
        let mut s = company();
        assert!(write(&mut s, "bob", " \n ").is_err());
        write(&mut s, "bob", &"é\u{7}".repeat(400)).unwrap();
        assert_eq!(s.notes[0].text, "é".repeat(NOTE_CHARS));
        for _ in 1..NOTES_EACH {
            write(&mut s, "bob", "Hello").unwrap();
        }
        assert!(write(&mut s, "bob", "One more").is_err());
        let note = s.notes[0].id;
        assert!(send(&mut s, "cem", DAY, Act::Erase { note }).is_err());
        send(&mut s, "bob", DAY, Act::Erase { note }).unwrap();
        let note = s.notes[0].id;
        send(&mut s, "ann", DAY, Act::Erase { note }).unwrap();
        assert_eq!(s.notes.len(), NOTES_EACH - 2);
        let (member, role) = ("bob".into(), Role::Trainee);
        send(&mut s, "ann", DAY, Act::SetRole { member, role }).unwrap();
        assert!(write(&mut s, "bob", "Hello").is_err(), "a trainee reads");
    }

    #[test]
    fn who_leaves_takes_their_notes_and_their_name_along() {
        let mut s = company();
        write(&mut s, "bob", "Hello").unwrap();
        assert!(s.events.iter().any(|e| e.by == "bob" && e.what == "join"));
        assert!(
            s.events
                .iter()
                .any(|e| e.member == "bob" && e.about == "driver")
        );
        send(&mut s, "bob", DAY, Act::Leave).unwrap();
        assert!(s.notes.is_empty());
        assert!(s.events.iter().all(|e| e.by != "bob" && e.member != "bob"));
        assert_eq!(s.events[0].what, "leave");
        let text = serde_json::to_string(&s.seen_by("ann", DAY).unwrap()).unwrap();
        assert!(!text.contains("bob"));
    }

    #[test]
    fn who_gave_a_shift_and_left_is_nobody_but_the_shift_was_given() {
        let mut s = company();
        let duty = |given: &str| board::Duty {
            id: "duty1".into(),
            member: "bob".into(),
            given: given.into(),
            date: DAY.into(),
            ..Default::default()
        };
        s.board = vec![duty("cem"), duty("")];
        send(&mut s, "cem", DAY, Act::Leave).unwrap();
        let given: Vec<&str> = s.board.iter().map(|d| d.given.as_str()).collect();
        assert_eq!(given, [GONE, ""]);
    }

    #[test]
    fn who_only_asked_leaves_no_trace() {
        let mut s = company();
        s.open = true;
        let before = s.events.clone();
        let (name, invitation) = ("Dan".into(), String::new());
        send(&mut s, "dan", DAY, Act::Join { name, invitation }).unwrap();
        send(&mut s, "dan", DAY, Act::Leave).unwrap();
        assert_eq!(s.events, before);
    }

    #[test]
    fn old_news_go() {
        let mut s = company();
        write(&mut s, "bob", "Hello").unwrap();
        let seen = s.seen_by("bob", "2027-02-15").unwrap();
        assert_eq!((seen.notes.len(), seen.events.len()), (1, 0));
        assert!(s.seen_by("bob", "2027-03-15").unwrap().notes.is_empty());
        for _ in 1..NOTES_EACH {
            write(&mut s, "bob", "Hello").unwrap();
        }
        let text = "An old one does not count".into();
        send(&mut s, "bob", "2027-03-15", Act::Write { text }).unwrap();
        assert_eq!(s.notes.len(), 1);
    }

    #[test]
    fn a_company_from_before_the_news_opens_with_none() {
        let mut old = serde_json::to_value(company()).unwrap();
        for new in ["notes", "noted", "events"] {
            old.as_object_mut().unwrap().remove(new);
        }
        let mut s: Shared = serde_json::from_value(old).unwrap();
        assert!(s.notes.is_empty() && s.events.is_empty());
        write(&mut s, "ann", "Hello").unwrap();
        assert_eq!(s.notes[0].id, 1);
    }
}
