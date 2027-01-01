//! The player as the owner of a company: the career's purse, calendar and mail are the
//! company's too.

use super::firm::*;
use super::*;

impl Campaign {
    pub fn can_found(&self) -> bool {
        self.firm.is_none()
            && self.active.is_none()
            && self.chapter >= 3
            && self.flags.contains("licence")
    }

    pub fn found(&mut self, company: &str, depot: &str, models: &[Model]) -> Result<()> {
        if !self.can_found() {
            bail!("A company of your own comes with the fourth chapter");
        }
        self.firm = Some(Office::found(company, depot, &self.date));
        self.chapter = 4;
        self.morning = None;
        self.say(Note::new("tutor", "chapter.4"));
        self.say(Note::new("rival", "rival.hello"));
        self.office_week(models);
        Ok(())
    }

    /// Something done at the company's office; none without a company.
    fn at_office<T>(&mut self, act: impl FnOnce(&mut Office) -> T) -> Option<T> {
        let firm = self.firm.take()?;
        let kept = firm.kept;
        let mut o = Office {
            firm,
            today: self.date.clone(),
            by: self.player.id.clone(),
            money: self.money,
            seed: self.seed,
            difficulty: self.difficulty,
            chapter: self.chapter,
            lines: std::mem::take(&mut self.lines),
            ..Default::default()
        };
        let done = act(&mut o);
        self.lines = o.lines;
        self.stats.most_buses = self.stats.most_buses.max(o.firm.buses.len() as u32);
        self.stats.most_staff = self.stats.most_staff.max(o.firm.staff.len() as u32);
        self.stats.contracts_kept += o.firm.kept - kept;
        self.firm = Some(o.firm);
        for e in o.entries {
            self.enter(e);
        }
        for n in o.notes {
            self.say(n);
        }
        Some(done)
    }

    fn decide<T>(&mut self, act: impl FnOnce(&mut Office) -> Result<T>) -> Result<T> {
        self.at_office(act)
            .unwrap_or_else(|| bail!("There is no company yet"))
    }

    pub(crate) fn office_week(&mut self, models: &[Model]) {
        let (home, trust) = (self.map.clone(), self.trust);
        let trainee = self.cast.trainee.clone();
        let taught = self.reputation.get("taught").copied().unwrap_or(0);
        self.at_office(|o| {
            let known = Standing {
                home: &home,
                trust,
                trainee: (taught > 0).then_some((trainee.as_str(), taught)),
            };
            o.open_week(models, &known);
        });
    }

    pub fn buy_bus(&mut self, lot: &str) -> Result<Bus> {
        let bus = self.decide(|o| o.buy_bus(lot))?;
        self.morning = None;
        self.advance();
        Ok(bus)
    }

    pub fn link_bus(&mut self, id: &str, depot_bus: &str, fleet_entry: &str) {
        self.at_office(|o| o.link_bus(id, depot_bus, fleet_entry));
    }

    pub fn sell_bus(&mut self, id: &str) -> Result<Bus> {
        if self.active.as_ref().is_some_and(|a| a.bus == id) {
            bail!("End the shift you are driving first");
        }
        let bus = self.decide(|o| o.sell_bus(id))?;
        self.morning = None;
        Ok(bus)
    }

    pub fn service_bus(&mut self, id: &str, what: &str) -> Result<Bus> {
        let bus = self.decide(|o| o.service_bus(id, what))?;
        self.morning = None;
        Ok(bus)
    }

    pub fn hire(&mut self, id: &str) -> Result<()> {
        self.decide(|o| o.hire(id))
    }

    pub fn dismiss(&mut self, id: &str) -> Result<()> {
        self.decide(|o| o.dismiss(id))
    }

    pub fn assign(&mut self, id: &str, contract: &str, bus: &str, hours: &str) -> Result<()> {
        self.decide(|o| o.assign(id, contract, bus, hours))
    }

    pub fn care(&mut self, id: &str, what: &str) -> Result<()> {
        self.decide(|o| o.care(id, what))
    }

    pub fn sign(&mut self, offer: &str) -> Result<()> {
        self.decide(|o| o.sign(offer))?;
        self.advance();
        Ok(())
    }

    pub fn give_up(&mut self, contract: &str) -> Result<()> {
        self.decide(|o| o.give_up(contract))
    }

    pub fn bid(&mut self, tender: &str, bid: &str) -> Result<()> {
        self.decide(|o| o.bid(tender, bid))
    }

    pub fn set_currency(&mut self, code: &str) -> Result<()> {
        self.decide(|o| o.firm.set_currency(code))
    }

    pub fn borrow(&mut self, amount: i64) -> Result<()> {
        self.decide(|o| o.borrow(amount))
    }

    pub fn build(&mut self, site: &str, what: &str, name: &str) -> Result<()> {
        self.decide(|o| o.build(site, what, name))
    }

    pub(crate) fn own_trips(&mut self, a: &Active, counted: &[&Driven]) {
        self.at_office(|o| o.own_trips(a, counted));
    }

    pub(crate) fn fleet_day(&mut self) -> Option<FleetDay> {
        self.at_office(Office::fleet_day)
    }

    pub(crate) fn close_week(&mut self) -> Option<Week> {
        let (reputation, rival) = (self.reputation.clone(), self.cast.rival.clone());
        let known = |map: &str, line: &str| {
            let r = reputation.get(&line_key(map, line));
            r.copied().unwrap_or(0)
        };
        let (week, bankrupt) =
            self.at_office(|o| (o.close_week(known, &rival), o.is_bankrupt()))?;
        if bankrupt {
            self.bankrupt();
        }
        Some(week)
    }

    /// The company closes; the driver, what they know and who knows them stay.
    fn bankrupt(&mut self) {
        self.firm = None;
        self.chapter = 3;
        self.money = 0;
        self.morning = None;
        self.flags.insert("bankrupt".into());
        self.say(Note::new("tutor", "tutor.bankrupt"));
    }
}
