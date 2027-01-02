//! A company with several players: its members, what each role may do, and the orders they
//! give. Whoever keeps the company (the online service, a dedicated server) has checked who
//! sends an order and says which day it is; nothing here trusts the sender for either.

use super::board::Duty;
use super::firm::*;
use super::news::{Event, Message};
use super::*;
use std::collections::VecDeque;

pub const MEMBERS_MAX: usize = 100;
const WAITING_MAX: usize = 50;
const NAME_MAX: usize = 32;
const LEDGER_MAX: usize = 400;
/// Orders remembered, so that one sent twice counts once.
const DONE_MAX: usize = 1000;

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Director,
    Dispatcher,
    Workshop,
    Driver,
    #[default]
    Trainee,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub since: String,
    /// The days of the week they can drive, Monday first.
    pub free: [bool; 7],
    pub trips: u32,
    pub earned: i64,
    /// The newest first.
    pub weeks: Vec<Results>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Shared {
    pub schema: u32,
    pub name: String,
    pub firm: Firm,
    pub money: i64,
    pub seed: u64,
    pub difficulty: Difficulty,
    pub lines: Vec<LineFact>,
    pub members: Vec<Member>,
    /// Those who asked to join and wait for an answer.
    pub waiting: Vec<Member>,
    /// Whoever knows it joins at once; empty for none.
    pub invitation: String,
    /// Anybody may ask to join.
    pub open: bool,
    pub ledger: Vec<Entry>,
    pub board: Vec<Duty>,
    /// By `Bus::id`.
    pub records: BTreeMap<String, BusRecord>,
    /// How many duties there were, for their numbers.
    pub duties: u64,
    /// The last day an order was carried out on, and the Monday the office opened on.
    pub day: String,
    pub opened: String,
    /// The newest first, as the events.
    pub notes: Vec<Message>,
    /// How many notes there ever were: the last one's number.
    pub noted: u64,
    pub events: Vec<Event>,
    pub weekly: Vec<Weekly>,
    pub target: Target,
    /// The drivers' part of what a trip brings, in percent; none until the company chose one.
    pub share: Option<u32>,
    pub about: String,
    /// "#rrggbb", or empty.
    pub color: String,
    /// A PNG in base64. It is long: only who asks for it is told it, and the rest its number.
    pub logo: String,
    pub logo_no: u64,
    /// The bus files whose name, maker and page the service's people have taken away.
    pub unnamed: Vec<String>,
    pub(crate) done: VecDeque<String>,
}

#[derive(Default)]
pub struct NewShared {
    pub id: String,
    pub name: String,
    pub depot: String,
    /// The founder's id, and the name they go by.
    pub founder: String,
    pub player: String,
}

fn person_name(text: &str) -> Result<String> {
    let name = clean(text, NAME_MAX);
    if name.is_empty() {
        bail!("A driver needs a name");
    }
    Ok(name)
}

/// Names that look the same to a reader give the same text: no case, spaces or signs, and one
/// letter for those that are drawn alike in Latin, Cyrillic and Greek.
fn looks(name: &str) -> String {
    let drawn = |c: char| match c {
        '0' | 'о' | 'ο' => 'o',
        '1' | 'i' | '|' | 'і' | 'ι' | 'ı' | 'ӏ' => 'l',
        '5' | 'ѕ' => 's',
        'а' | 'α' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' => 'c',
        'е' | 'ε' => 'e',
        'һ' | 'н' | 'η' => 'h',
        'ј' => 'j',
        'к' | 'κ' => 'k',
        'м' | 'μ' => 'm',
        'ν' => 'v',
        'р' | 'ρ' => 'p',
        'т' | 'τ' => 't',
        'у' | 'υ' => 'y',
        'х' | 'χ' => 'x',
        'ζ' => 'z',
        c => c,
    };
    let lower = name.to_lowercase();
    let letters = |c: &char| c.is_alphanumeric() || *c == '|';
    let text: String = lower.chars().filter(letters).map(drawn).collect();
    if text.is_empty() { lower } else { text }
}

/// One change to a company. `id` is drawn by the sender and stays the same when it is sent
/// again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Order {
    pub id: String,
    pub act: Act,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Act {
    Join {
        name: String,
        invitation: String,
    },
    Accept {
        member: String,
        role: Role,
    },
    Refuse {
        member: String,
    },
    RefuseAll,
    SetRole {
        member: String,
        role: Role,
    },
    Exclude {
        member: String,
    },
    HandOver {
        member: String,
    },
    Leave,
    /// A few words for everybody in the company.
    Write {
        text: String,
    },
    Erase {
        note: u64,
    },
    /// The days of the week the sender can drive.
    Free {
        days: [bool; 7],
    },
    TakeDuty {
        member: String,
        date: String,
        shift: Box<Shift>,
    },
    DropDuty {
        duty: String,
    },
    /// The same shift each week from now on.
    EachWeek {
        duty: String,
    },
    EndWeekly {
        weekly: String,
    },
    /// The sender cannot drive it: who takes it?
    OfferDuty {
        duty: String,
        on: bool,
    },
    TakeOver {
        duty: String,
    },
    StartDuty {
        duty: String,
        /// The company's bus they take; empty for one of their own.
        #[serde(default)]
        bus: String,
    },
    EndDuty {
        duty: String,
        trips: Vec<Driven>,
        #[serde(default)]
        wear: Vec<(String, f32)>,
    },
    SignBus {
        bus: String,
        paint: String,
        plate: String,
        number: String,
    },
    /// A few words in the bus's logbook.
    WriteOnBus {
        bus: String,
        text: String,
    },
    EraseOnBus {
        bus: String,
        note: u64,
    },
    Target {
        trips: u32,
        bonus: i64,
    },
    Share {
        percent: u32,
    },
    Profile {
        about: String,
        color: String,
    },
    Logo {
        logo: String,
    },
    OpenWeek {
        home: String,
        lines: Vec<LineFact>,
        models: Vec<Model>,
    },
    Invite {
        code: String,
    },
    Open {
        open: bool,
    },
    BuyBus {
        lot: String,
    },
    SellBus {
        bus: String,
    },
    Service {
        bus: String,
        what: String,
    },
    Hire {
        driver: String,
    },
    Dismiss {
        driver: String,
    },
    Assign {
        driver: String,
        contract: String,
        bus: String,
        hours: String,
    },
    Care {
        driver: String,
        what: String,
    },
    Sign {
        offer: String,
    },
    GiveUp {
        contract: String,
    },
    Bid {
        tender: String,
        bid: String,
    },
    Borrow {
        amount: i64,
    },
    Currency {
        code: String,
    },
    Build {
        site: String,
        what: String,
        name: String,
    },
}

impl Role {
    pub fn may(self, act: &Act) -> bool {
        use Role::*;
        match act {
            Act::Join { .. }
            | Act::Leave
            | Act::Free { .. }
            | Act::TakeDuty { .. }
            | Act::DropDuty { .. }
            | Act::EachWeek { .. }
            | Act::EndWeekly { .. }
            | Act::OfferDuty { .. }
            | Act::TakeOver { .. }
            | Act::StartDuty { .. }
            | Act::EndDuty { .. } => true,
            Act::Write { .. }
            | Act::Erase { .. }
            | Act::WriteOnBus { .. }
            | Act::EraseOnBus { .. } => self != Trainee,
            Act::Service { what, .. } if what == "refuel" => true,
            Act::Service { .. } | Act::SignBus { .. } => {
                matches!(self, Director | Dispatcher | Workshop)
            }
            Act::Accept { role, .. } => {
                self == Director || (self == Dispatcher && matches!(role, Driver | Trainee))
            }
            Act::Refuse { .. } | Act::RefuseAll | Act::Assign { .. } | Act::OpenWeek { .. } => {
                matches!(self, Director | Dispatcher)
            }
            _ => self == Director,
        }
    }
}

impl Shared {
    /// `seed` is drawn by whoever keeps the company and told to nobody: it decides the market,
    /// the applicants and the tenders to come.
    pub fn found(n: NewShared, today: &str, seed: u64) -> Result<Shared> {
        let (name, depot) = (clean(&n.name, DEPOT_NAME), clean(&n.depot, DEPOT_NAME));
        if name.is_empty() || depot.is_empty() {
            bail!("The company and its depot need a name");
        }
        Ok(Shared {
            schema: SCHEMA,
            name,
            firm: Office::found(&n.id, &depot, today),
            money: OWNER_SAVINGS,
            seed,
            members: vec![Member {
                id: n.founder,
                name: person_name(&n.player)?,
                role: Role::Director,
                since: today.into(),
                ..Default::default()
            }],
            day: today.into(),
            ..Default::default()
        })
    }

    /// What a file of the company holds: everything it owns and owes, and none of its members.
    pub fn to_file(&self, by: &str) -> Result<Shared> {
        if self.member(by).is_none_or(|m| m.role != Role::Director) {
            bail!("Your role does not allow this");
        }
        let mut firm = self.firm.clone();
        // (they come with the next week's office)
        (firm.market, firm.applicants) = Default::default();
        (firm.offers, firm.tenders) = Default::default();
        let (mut ledger, mut records) = (self.ledger.clone(), self.records.clone());
        for e in &mut ledger {
            e.by.clear();
        }
        for r in records.values_mut() {
            r.notes.clear();
        }
        Ok(Shared {
            schema: SCHEMA,
            name: self.name.clone(),
            firm,
            money: self.money,
            difficulty: self.difficulty,
            records,
            ledger,
            target: self.target,
            share: self.share,
            about: self.about.clone(),
            color: self.color.clone(),
            logo: self.logo.clone(),
            unnamed: self.unnamed.clone(),
            ..Default::default()
        })
    }

    /// A company goes on from its file, as a new one whose only member is `n.founder`. Its name
    /// and its depots are the file's.
    pub fn from_file(file: Shared, n: NewShared, today: &str, seed: u64) -> Result<Shared> {
        if file.schema > SCHEMA {
            bail!("This file is from a newer openOMSI");
        }
        let depot = file.firm.depots.first().map(|d| d.name.clone());
        let new = NewShared {
            name: file.name,
            depot: depot.unwrap_or_default(),
            ..n
        };
        let mut s = Shared::found(new, today, seed)?;
        let (company, mut firm) = (s.firm.company.clone(), file.firm);
        firm.company.clone_from(&company);
        s.ledger = file.ledger;
        for e in &mut s.ledger {
            e.company.clone_from(&company);
        }
        (s.firm, s.money, s.records) = (firm, file.money, file.records);
        (s.difficulty, s.target, s.share) = (file.difficulty, file.target, file.share);
        (s.about, s.color, s.logo) = (file.about, file.color, file.logo);
        s.unnamed = file.unnamed;
        s.logo_no = u64::from(!s.logo.is_empty());
        Ok(s)
    }

    /// The company as one of its members may see it.
    pub fn seen_by(&self, id: &str, today: &str) -> Result<Shared> {
        let Some(me) = self.member(id) else {
            bail!("You are not a member of this company");
        };
        let mut s = self.clone();
        s.seed = 0;
        s.logo.clear();
        if let Some(now) = day::number(today) {
            s.turn_board(now);
            s.clear_news(now);
        }
        s.hide_wear(id);
        s.done.clear();
        for t in &mut s.firm.tenders {
            t.rival = 0.0;
        }
        if me.role != Role::Director {
            s.invitation.clear();
        }
        if !matches!(me.role, Role::Director | Role::Dispatcher) {
            s.waiting.clear();
        }
        Ok(s)
    }

    #[cfg(test)]
    pub(crate) fn orders_done(&self) -> usize {
        self.done.len()
    }

    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    /// Whether they decide who drives what.
    pub(crate) fn plans(&self, id: &str) -> bool {
        self.member(id)
            .is_some_and(|m| matches!(m.role, Role::Director | Role::Dispatcher))
    }

    /// Nobody is left: the company can be deleted.
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Carry out an order of `by`. False when it was carried out before.
    pub fn order(&mut self, by: &str, today: &str, order: &Order) -> Result<bool> {
        if order.id.is_empty() || order.id.len() > 64 {
            bail!("The order has no number");
        }
        let key = format!("{by}|{}", order.id);
        if self.done.contains(&key) {
            return Ok(false);
        }
        match (self.member(by), &order.act) {
            (None, Act::Join { .. }) => {}
            (None, Act::Leave) if self.waiting.iter().any(|m| m.id == by) => {}
            (None, _) => bail!("You are not a member of this company"),
            (Some(m), act) if !m.role.may(act) => bail!("Your role does not allow this"),
            _ => {}
        }
        self.catch_up(today)?;
        let now = day::number(today).unwrap_or_default();
        self.clear_news(now);
        let event = self.event_of(by, today, &order.act);
        self.carry_out(by, today, &order.act)?;
        if let Some(e) = event {
            self.remember(e, &order.act);
        }
        self.clear_board();
        self.clear_records();
        self.clear_news(now);
        self.done.push_back(key);
        if self.done.len() > DONE_MAX {
            self.done.pop_front();
        }
        Ok(true)
    }

    fn carry_out(&mut self, by: &str, today: &str, act: &Act) -> Result<()> {
        match act {
            Act::Join { name, invitation } => self.join(by, today, name, invitation),
            Act::Accept { member, role } => self.accept(member, *role, today),
            Act::Refuse { member } => {
                self.waiting.retain(|m| m.id != *member);
                Ok(())
            }
            Act::RefuseAll => {
                self.waiting.clear();
                Ok(())
            }
            Act::SetRole { member, role } => {
                self.other(by, member)?.role = *role;
                Ok(())
            }
            Act::Exclude { member } => {
                self.other(by, member)?;
                self.members.retain(|m| m.id != *member);
                // (they know it: they would be back at once)
                self.invitation.clear();
                Ok(())
            }
            Act::HandOver { member } => {
                self.other(by, member)?.role = Role::Director;
                for m in self.members.iter_mut().filter(|m| m.id == by) {
                    m.role = Role::Dispatcher;
                }
                Ok(())
            }
            Act::Leave => self.leave(by),
            Act::Write { text } => self.write_note(by, today, text),
            Act::Erase { note } => self.delete_note(by, *note),
            Act::Free { days } => {
                for m in self.members.iter_mut().filter(|m| m.id == by) {
                    m.free = *days;
                }
                Ok(())
            }
            Act::TakeDuty {
                member,
                date,
                shift,
            } => {
                if member != by && !self.plans(by) {
                    bail!("Your role does not allow this");
                }
                self.take(by, today, member, date, shift)
            }
            Act::DropDuty { duty } => self.give_back(by, duty),
            Act::EachWeek { duty } => self.each_week(by, today, duty),
            Act::EndWeekly { weekly } => self.end_weekly(by, weekly),
            Act::OfferDuty { duty, on } => self.offer(by, duty, *on),
            Act::TakeOver { duty } => self.take_over(by, duty),
            Act::WriteOnBus { bus, text } => self.write_on_bus(by, today, bus, text),
            Act::EraseOnBus { bus, note } => self.erase_on_bus(by, bus, *note),
            Act::Target { trips, bonus } => self.set_target(*trips, *bonus),
            Act::Share { percent } => self.set_share(*percent),
            Act::Profile { about, color } => self.set_profile(about, color),
            Act::Logo { logo } => self.set_logo(logo),
            Act::StartDuty { duty, bus } => self.set_out(by, today, duty, bus),
            Act::EndDuty { duty, trips, wear } => {
                self.bring_home(by, today, duty, trips)?;
                let at = self.board.iter().find(|d| d.id == *duty);
                let bus = at.map(|d| d.bus.clone()).unwrap_or_default();
                self.bus_home(&bus, wear);
                Ok(())
            }
            Act::SignBus {
                bus,
                paint,
                plate,
                number,
            } => self.sign_bus(bus, paint, plate, number),
            Act::Service { bus, what } if what == "refuel" => self.refuel(bus),
            Act::Service { bus, what } => {
                self.check_home(bus)?;
                self.at_office(by, today, |o| o.service_bus(bus, what).map(drop))?;
                self.worked_on(bus, what);
                Ok(())
            }
            Act::SellBus { bus } => {
                self.check_home(bus)?;
                self.at_office(by, today, |o| o.sell_bus(bus).map(drop))
            }
            Act::Assign { bus, .. } if self.out_with(bus).is_some() => self.check_home(bus),
            Act::OpenWeek {
                home,
                lines,
                models,
            } => self.open_week(by, today, home, lines, models),
            Act::Invite { code } => {
                if !code.is_empty() && !(8..=64).contains(&code.len()) {
                    bail!("An invitation has 8 to 64 characters");
                }
                self.invitation = code.clone();
                Ok(())
            }
            Act::Open { open } => {
                self.open = *open;
                Ok(())
            }
            _ => self.at_office(by, today, |o| match act {
                Act::BuyBus { lot } => o.buy_bus(lot).map(drop),
                Act::Hire { driver } => o.hire(driver),
                Act::Dismiss { driver } => o.dismiss(driver),
                Act::Assign {
                    driver,
                    contract,
                    bus,
                    hours,
                } => o.assign(driver, contract, bus, hours),
                Act::Care { driver, what } => o.care(driver, what),
                Act::Sign { offer } => o.sign(offer),
                Act::GiveUp { contract } => o.give_up(contract),
                Act::Bid { tender, bid } => o.bid(tender, bid),
                Act::Borrow { amount } => o.borrow(*amount),
                Act::Currency { code } => o.firm.set_currency(code),
                Act::Build { site, what, name } => o.build(site, what, name),
                _ => bail!("The office does not know this order"),
            }),
        }
    }

    fn join(&mut self, by: &str, today: &str, name: &str, invitation: &str) -> Result<()> {
        if self.member(by).is_some() {
            bail!("You are a member of this company already");
        }
        let name = person_name(name)?;
        let invited = !invitation.is_empty() && invitation == self.invitation;
        if !invited && !self.open {
            bail!("This company takes nobody without an invitation");
        }
        let alike = looks(&name);
        let mut others = self.members.iter().chain(&self.waiting);
        if others.any(|m| m.id != by && looks(&m.name) == alike) {
            bail!("Somebody here already has this name or one that looks like it");
        }
        let m = Member {
            id: by.into(),
            name,
            role: Role::Trainee,
            since: today.into(),
            ..Default::default()
        };
        if invited {
            self.enlist(m)?;
            self.waiting.retain(|m| m.id != by);
            return Ok(());
        }
        self.waiting.retain(|m| m.id != by);
        if self.waiting.len() >= WAITING_MAX {
            bail!("Too many people wait for an answer of this company");
        }
        self.waiting.push(m);
        Ok(())
    }

    fn accept(&mut self, member: &str, role: Role, today: &str) -> Result<()> {
        let Some(m) = self.waiting.iter().find(|m| m.id == member).cloned() else {
            bail!("This person does not ask to join any more");
        };
        self.enlist(Member {
            role,
            since: today.into(),
            ..m
        })?;
        self.waiting.retain(|m| m.id != member);
        Ok(())
    }

    fn enlist(&mut self, m: Member) -> Result<()> {
        if self.members.len() >= MEMBERS_MAX {
            bail!("This company is full");
        }
        self.members.push(m);
        Ok(())
    }

    fn leave(&mut self, by: &str) -> Result<()> {
        let stays = |m: &&Member| m.id != by;
        let director = |m: &Member| m.role == Role::Director;
        if self.members.iter().any(|m| m.id != by)
            && !self.members.iter().filter(stays).any(director)
        {
            bail!("Hand the company over first");
        }
        self.members.retain(|m| m.id != by);
        self.waiting.retain(|m| m.id != by);
        Ok(())
    }

    /// Another member than `by`: nobody can take their own role away by mistake.
    fn other(&mut self, by: &str, member: &str) -> Result<&mut Member> {
        if by == member {
            bail!("You cannot do this to yourself");
        }
        self.members
            .iter_mut()
            .find(|m| m.id == member)
            .ok_or_else(|| anyhow::anyhow!("This person is not a member any more"))
    }

    /// Something done at the office; nothing of it stays when it is refused.
    pub(crate) fn at_office(
        &mut self,
        by: &str,
        today: &str,
        act: impl FnOnce(&mut Office) -> Result<()>,
    ) -> Result<()> {
        let mut o = Office {
            firm: self.firm.clone(),
            today: today.into(),
            by: by.into(),
            money: self.money,
            seed: self.seed,
            difficulty: self.difficulty,
            chapter: 6,
            lines: std::mem::take(&mut self.lines),
            ..Default::default()
        };
        let done = act(&mut o);
        self.lines = o.lines;
        done?;
        self.firm = o.firm;
        self.money = o.money;
        for e in o.entries {
            self.ledger.insert(0, e);
        }
        self.ledger.truncate(LEDGER_MAX);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-12-31";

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
        s.firm.market.push(Lot {
            id: "lot1".into(),
            price: 1000,
            condition: 50.0,
            ..Default::default()
        });
        s
    }

    fn send(s: &mut Shared, by: &str, id: &str, act: Act) -> Result<bool> {
        let order = Order { id: id.into(), act };
        s.order(by, DAY, &order)
    }

    fn join(s: &mut Shared, who: &str, invitation: &str) -> Result<bool> {
        let act = Act::Join {
            name: who.into(),
            invitation: invitation.into(),
        };
        send(s, who, "join", act)
    }

    #[test]
    fn a_company_goes_on_from_its_file_without_its_members() {
        let mut s = company();
        join(&mut s, "bob", "come-and-drive").unwrap();
        let lot = "lot1".to_string();
        send(&mut s, "ann", "buy", Act::BuyBus { lot }).unwrap();
        assert!(s.to_file("bob").is_err(), "a trainee");
        let file = s.to_file("ann").unwrap();
        let text = serde_json::to_string(&file).unwrap();
        for of_members in ["ann", "Ann", "bob", "come-and-drive"] {
            assert!(!text.contains(of_members), "{of_members} in {text}");
        }
        let new = NewShared {
            id: "other".into(),
            founder: "cem".into(),
            player: "Cem".into(),
            ..Default::default()
        };
        let now = Shared::from_file(file, new, "2027-02-01", 8).unwrap();
        assert_eq!((now.name.as_str(), now.money), ("Town buses", s.money));
        assert_eq!(now.firm.buses, s.firm.buses);
        assert_eq!(now.firm.company, "other");
        assert_eq!(
            (now.members.len(), now.members[0].role),
            (1, Role::Director)
        );
        assert_eq!((now.seed, now.opened.as_str()), (8, ""));
        assert!(now.ledger.iter().all(|e| e.company == "other"));
        let newer = Shared {
            schema: SCHEMA + 1,
            ..now
        };
        assert!(Shared::from_file(newer, NewShared::default(), DAY, 1).is_err());
    }

    #[test]
    fn an_order_sent_twice_counts_once() {
        let mut s = company();
        let buy = || Act::BuyBus { lot: "lot1".into() };
        assert!(send(&mut s, "ann", "1", buy()).unwrap());
        assert!(!send(&mut s, "ann", "1", buy()).unwrap());
        assert_eq!((s.firm.buses.len(), s.ledger.len()), (1, 1));
        assert_eq!(s.money, OWNER_SAVINGS - 1000);
        assert!(send(&mut s, "ann", "2", buy()).is_err(), "sold");
    }

    #[test]
    fn a_refused_order_changes_nothing_and_may_be_sent_again() {
        let mut s = company();
        s.money = 10;
        let buy = || Act::BuyBus { lot: "lot1".into() };
        assert!(send(&mut s, "ann", "1", buy()).is_err());
        assert_eq!((s.money, s.firm.market.len(), s.ledger.len()), (10, 1, 0));
        s.money = 5000;
        assert!(send(&mut s, "ann", "1", buy()).unwrap());
    }

    #[test]
    fn people_come_in_by_invitation_or_by_asking() {
        let mut s = company();
        assert!(join(&mut s, "bob", "wrong").is_err());
        assert!(join(&mut s, "bob", "").is_err());
        assert!(join(&mut s, "bob", "come-and-drive").unwrap());
        assert_eq!(s.member("bob").unwrap().role, Role::Trainee);
        s.open = true;
        s.invitation.clear();
        assert!(join(&mut s, "cid", "").unwrap());
        assert!(s.member("cid").is_none(), "waits for an answer");
        let accept = |role| Act::Accept {
            member: "cid".into(),
            role,
        };
        assert!(send(&mut s, "bob", "a", accept(Role::Driver)).is_err());
        assert!(send(&mut s, "ann", "a", accept(Role::Driver)).unwrap());
        assert_eq!(s.member("cid").unwrap().role, Role::Driver);
        assert!(s.waiting.is_empty());
    }

    #[test]
    fn a_role_does_what_it_may_and_no_more() {
        let mut s = company();
        join(&mut s, "bob", "come-and-drive").unwrap();
        let role = |role| Act::SetRole {
            member: "bob".into(),
            role,
        };
        let wash = |bus: &str| Act::Service {
            bus: bus.into(),
            what: "wash".into(),
        };
        send(&mut s, "ann", "b", Act::BuyBus { lot: "lot1".into() }).unwrap();
        let bus = s.firm.buses[0].id.clone();
        assert!(send(&mut s, "bob", "1", wash(&bus)).is_err());
        assert!(send(&mut s, "bob", "2", role(Role::Director)).is_err());
        send(&mut s, "ann", "3", role(Role::Workshop)).unwrap();
        assert!(send(&mut s, "bob", "4", wash(&bus)).unwrap());
        assert_eq!(s.ledger[0].by, "bob");
        assert!(send(&mut s, "bob", "5", Act::Borrow { amount: 100 }).is_err());
        send(&mut s, "ann", "6", role(Role::Dispatcher)).unwrap();
        s.open = true;
        join(&mut s, "cid", "").unwrap();
        let accept = |role| Act::Accept {
            member: "cid".into(),
            role,
        };
        assert!(send(&mut s, "bob", "7", accept(Role::Director)).is_err());
        assert!(send(&mut s, "bob", "8", accept(Role::Trainee)).unwrap());
        assert!(send(&mut s, "dan", "9", Act::Leave).is_err(), "a stranger");
    }

    #[test]
    fn a_company_is_never_left_without_a_director() {
        let mut s = company();
        join(&mut s, "bob", "come-and-drive").unwrap();
        assert!(send(&mut s, "ann", "1", Act::Leave).is_err());
        let myself = Act::Exclude {
            member: "ann".into(),
        };
        assert!(send(&mut s, "ann", "2", myself).is_err());
        let over = Act::HandOver {
            member: "bob".into(),
        };
        send(&mut s, "ann", "3", over).unwrap();
        assert_eq!(s.member("ann").unwrap().role, Role::Dispatcher);
        send(&mut s, "ann", "4", Act::Leave).unwrap();
        send(&mut s, "bob", "5", Act::Leave).unwrap();
        assert!(s.is_empty());
    }

    #[test]
    fn somebody_excluded_does_not_come_back_with_the_old_invitation() {
        let mut s = company();
        join(&mut s, "bob", "come-and-drive").unwrap();
        let out = Act::Exclude {
            member: "bob".into(),
        };
        send(&mut s, "ann", "1", out).unwrap();
        let again = Act::Join {
            name: "Bob".into(),
            invitation: "come-and-drive".into(),
        };
        assert!(send(&mut s, "bob", "2", again).is_err());
    }

    #[test]
    fn a_full_company_keeps_those_who_wait() {
        let mut s = company();
        s.open = true;
        join(&mut s, "bob", "").unwrap();
        s.members.resize(MEMBERS_MAX, s.members[0].clone());
        let invited = Act::Join {
            name: "Bob".into(),
            invitation: "come-and-drive".into(),
        };
        assert!(send(&mut s, "bob", "2", invited).is_err());
        assert_eq!(s.waiting.len(), 1);
    }

    #[test]
    fn a_closed_company_says_nothing_of_its_members_names() {
        let mut s = company();
        let mut answer = |name: &str, invitation: &str| {
            let act = Act::Join {
                name: name.into(),
                invitation: invitation.into(),
            };
            send(&mut s, "bob", name, act).unwrap_err().to_string()
        };
        let free = answer("Bill", "");
        assert_eq!(answer("Ann", ""), free);
        assert_ne!(answer("Ann", "come-and-drive"), free);
    }

    #[test]
    fn nobody_joins_under_a_name_that_looks_like_another() {
        let mut s = company();
        s.open = true;
        let mut named = |id: &str, name: &str| {
            let act = Act::Join {
                name: name.into(),
                invitation: String::new(),
            };
            send(&mut s, id, name, act).is_ok()
        };
        for alike in ["Ann", "ann ", "A.n.n", "\u{410}nn", "An\u{200b}n"] {
            assert!(!named("bob", alike), "{alike}");
        }
        assert!(named("bob", "Bill"));
        assert!(!named("cid", "B1ll"), "somebody who waits counts too");
        assert!(named("bob", "Bill"), "one's own name");
        assert!(named("cid", "★") && !named("dan", "★") && named("dan", "☆"));
    }

    #[test]
    fn an_application_can_be_taken_back() {
        let mut s = company();
        s.open = true;
        join(&mut s, "bob", "").unwrap();
        assert!(send(&mut s, "bob", "1", Act::Leave).unwrap());
        assert!(s.waiting.is_empty());
        assert!(send(&mut s, "bob", "2", Act::Leave).is_err());
        assert_eq!(s.members.len(), 1);
    }

    #[test]
    fn a_flood_of_applications_is_refused_at_once() {
        let mut s = company();
        s.open = true;
        for n in 0..WAITING_MAX {
            join(&mut s, &format!("key{n}"), "").unwrap();
        }
        assert!(join(&mut s, "bob", "").is_err());
        assert!(send(&mut s, "key1", "1", Act::RefuseAll).is_err());
        send(&mut s, "ann", "1", Act::RefuseAll).unwrap();
        assert!(join(&mut s, "bob", "").unwrap());
        assert_eq!(s.waiting.len(), 1);
    }

    #[test]
    fn a_member_sees_what_their_role_may_and_no_secret() {
        let mut s = company();
        join(&mut s, "bob", "come-and-drive").unwrap();
        s.open = true;
        join(&mut s, "cid", "").unwrap();
        s.firm.tenders.push(Tender {
            rival: 61.0,
            ..Default::default()
        });
        for (who, invitation, waiting) in [("ann", "come-and-drive", 1), ("bob", "", 0)] {
            let seen = s.seen_by(who, DAY).unwrap();
            assert_eq!(
                (seen.invitation.as_str(), seen.waiting.len()),
                (invitation, waiting)
            );
            assert_eq!((seen.seed, seen.done.len()), (0, 0));
            assert_eq!(seen.firm.tenders[0].rival, 0.0);
        }
        assert!(s.seen_by("cid", DAY).is_err());
    }

    #[test]
    fn a_name_typed_is_cleaned_before_it_is_in_the_books() {
        let mut s = company();
        s.money = 100_000;
        let act = Act::Build {
            site: String::new(),
            what: "depot".into(),
            name: format!("Nor\nth{}", "x".repeat(5000)),
        };
        send(&mut s, "ann", "1", act).unwrap();
        assert_eq!(s.ledger[0].about.len(), DEPOT_NAME);
        assert_eq!(s.ledger[0].about, s.firm.depots[1].name);
        assert!(s.ledger[0].about.starts_with("North"));
    }

    #[test]
    fn a_company_and_an_order_keep_their_form_in_json() {
        let mut s = company();
        send(&mut s, "ann", "1", Act::BuyBus { lot: "lot1".into() }).unwrap();
        let text = serde_json::to_string(&s).unwrap();
        let mut back: Shared = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), text);
        assert!(!send(&mut back, "ann", "1", Act::Leave).unwrap(), "known");
        let o: Order = serde_json::from_str(r#"{"id":"7","act":{"do":"leave"}}"#).unwrap();
        assert_eq!(o.act, Act::Leave);
    }
}
