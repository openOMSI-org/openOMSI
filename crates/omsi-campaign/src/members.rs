//! A company with several players: its members, what each role may do, and the orders they
//! give. Whoever keeps the company (the online service, a dedicated server) has checked who
//! sends an order and says which day it is; nothing here trusts the sender for either.

use super::firm::*;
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
    done: VecDeque<String>,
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
            Act::Join { .. } | Act::Leave => true,
            Act::Service { .. } => matches!(self, Director | Dispatcher | Workshop),
            Act::Accept { role, .. } => {
                self == Director || (self == Dispatcher && matches!(role, Driver | Trainee))
            }
            Act::Refuse { .. } | Act::Assign { .. } => matches!(self, Director | Dispatcher),
            _ => self == Director,
        }
    }
}

impl Shared {
    pub fn found(name: &str, company: &str, depot: &str, today: &str, founder: Member) -> Shared {
        Shared {
            schema: SCHEMA,
            name: name.into(),
            firm: Office::found(company, depot, today),
            money: OWNER_SAVINGS,
            members: vec![Member {
                role: Role::Director,
                since: today.into(),
                ..founder
            }],
            ..Default::default()
        }
    }

    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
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
            (None, _) => bail!("You are not a member of this company"),
            (Some(m), act) if !m.role.may(act) => bail!("Your role does not allow this"),
            _ => {}
        }
        self.carry_out(by, today, &order.act)?;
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
            Act::SetRole { member, role } => {
                self.other(by, member)?.role = *role;
                Ok(())
            }
            Act::Exclude { member } => {
                self.other(by, member)?;
                self.members.retain(|m| m.id != *member);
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
                Act::SellBus { bus } => o.sell_bus(bus).map(drop),
                Act::Service { bus, what } => o.service_bus(bus, what).map(drop),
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
                Act::Build { site, what, name } => o.build(site, what, name),
                _ => bail!("The office does not know this order"),
            }),
        }
    }

    fn join(&mut self, by: &str, today: &str, name: &str, invitation: &str) -> Result<()> {
        if self.member(by).is_some() {
            bail!("You are a member of this company already");
        }
        let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            bail!("A name has 1 to 32 characters");
        }
        let invited = !invitation.is_empty() && invitation == self.invitation;
        if !invited && !self.open {
            bail!("This company takes nobody without an invitation");
        }
        self.waiting.retain(|m| m.id != by);
        let m = Member {
            id: by.into(),
            name,
            role: Role::Trainee,
            since: today.into(),
        };
        if invited {
            return self.enlist(m);
        }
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
    fn at_office(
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
        let ann = Member {
            id: "ann".into(),
            name: "Ann".into(),
            ..Default::default()
        };
        let mut s = Shared::found("Town buses", "company", "Depot", DAY, ann);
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
