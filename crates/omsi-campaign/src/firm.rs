//! A company: depots, buses, drivers, line contracts and tenders. Its name, its
//! colours and its logo are a company of `omsi-company`, linked by its id.

use super::day::{Dice, after, number, weekday};
use super::people::full_name;
use super::*;

/// A bus installed on this computer, as the market sells it.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Model {
    pub bus: String,
    pub name: String,
    pub electric: bool,
    pub articulated: bool,
    /// Who made it and their web page, for a member who has not installed it.
    pub maker: String,
    pub link: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Firm {
    /// The id of the company in `companies.json`.
    pub company: String,
    /// Its code ("JPY"); empty for the euro.
    pub currency: String,
    pub founded: String,
    pub depots: Vec<Site>,
    pub buses: Vec<Bus>,
    pub staff: Vec<Driver>,
    pub contracts: Vec<Contract>,
    pub offers: Vec<Contract>,
    pub market: Vec<Lot>,
    pub applicants: Vec<Driver>,
    pub tenders: Vec<Tender>,
    pub loan: i64,
    /// What the town thinks of the company, 0 to 100.
    pub image: f64,
    pub kept: u32,
    pub red_weeks: u32,
    pub week: Week,
    pub weeks: Vec<Week>,
    pub seq: u64,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Site {
    pub id: String,
    pub name: String,
    pub places: u32,
    pub workshop: bool,
    pub chargers: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Bus {
    pub id: String,
    /// The same bus in the player's depot (`depot.json`), which keeps its real wear.
    pub depot_bus: String,
    /// And in the company's fleet (`companies.json`).
    pub fleet_entry: String,
    pub model: Model,
    pub km: f64,
    pub condition: f64,
    pub clean: f64,
    pub inspected: String,
    pub leased: bool,
    /// What it cost, or its lease by the week.
    pub price: i64,
    pub site: String,
    pub broken: bool,
    pub earned: i64,
}

impl Bus {
    pub fn fit(&self, today: &str) -> bool {
        !self.broken && self.condition >= UNFIT && self.inspection_left(today) >= 0
    }

    pub fn inspection_left(&self, today: &str) -> i64 {
        let days = |d: &str| number(d).unwrap_or(0);
        INSPECTION_DAYS - (days(today) - days(&self.inspected))
    }

    fn worth(&self) -> i64 {
        if self.leased {
            return 0;
        }
        (self.price as f64 * (0.35 + 0.35 * self.condition / 100.0)) as i64
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Lot {
    pub id: String,
    pub model: Model,
    pub km: f64,
    pub condition: f64,
    pub price: i64,
    pub leased: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Driver {
    pub id: String,
    pub name: String,
    /// "calm", "quick", "chatty", "careful", "tireless" or "dreamer".
    pub character: String,
    pub skill: f64,
    pub morale: f64,
    /// The hours they like: "early" or "late".
    pub wants: String,
    pub hours: String,
    pub wage: i64,
    /// The contract they drive and the bus they have.
    pub contract: String,
    pub bus: String,
    pub trainee: bool,
    pub trips: u32,
    pub mark: Option<f64>,
}

const CHARACTERS: [&str; 6] = ["calm", "quick", "chatty", "careful", "tireless", "dreamer"];

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Contract {
    pub id: String,
    pub map: String,
    pub line: String,
    pub trip_pay: i64,
    /// Trips the town wants each week.
    pub trips_week: u32,
    /// "punctual" or "comfort": which mark is looked at.
    pub aim: String,
    pub target: f64,
    pub bonus: i64,
    pub until: String,
    pub done_week: u32,
    pub marks: f64,
    pub marked: u32,
    pub missed: u32,
}

impl Contract {
    pub fn mean(&self) -> Option<f64> {
        (self.marked > 0).then(|| self.marks / f64::from(self.marked))
    }

    fn drove(&mut self, mark: f64) {
        self.done_week += 1;
        self.marks += mark;
        self.marked += 1;
    }
}

/// Lines a town gives to the best bid.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Tender {
    pub id: String,
    pub lines: Vec<Contract>,
    pub closes: String,
    pub rival: f64,
    /// "low", "fair" or "high", once the company has bid.
    pub bid: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Week {
    pub from: String,
    pub income: BTreeMap<String, i64>,
    pub costs: BTreeMap<String, i64>,
}

impl Week {
    pub fn net(&self) -> i64 {
        self.income.values().sum::<i64>() - self.costs.values().sum::<i64>()
    }
}

/// What the hired drivers did on a day.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct FleetDay {
    pub trips: u32,
    pub earned: i64,
    pub spent: i64,
    pub mark: Option<f64>,
    pub broken: Vec<String>,
}

impl Firm {
    pub fn bus(&self, id: &str) -> Option<&Bus> {
        self.buses.iter().find(|b| b.id == id)
    }

    pub fn contract_on(&self, map: &str, line: &str) -> Option<&Contract> {
        let key = line_key(map, line);
        self.contracts
            .iter()
            .find(|c| line_key(&c.map, &c.line) == key)
    }

    pub fn has_workshop(&self) -> bool {
        self.depots.iter().any(|d| d.workshop)
    }

    pub fn repair_point(&self) -> i64 {
        REPAIR_POINT / if self.has_workshop() { 2 } else { 1 }
    }

    pub fn places(&self) -> u32 {
        self.depots.iter().map(|d| d.places).sum()
    }

    pub fn credit(&self) -> i64 {
        (12_000 + 6_000 * self.contracts.len() as i64 - self.loan).max(0)
    }

    pub fn month_net(&self) -> i64 {
        if self.weeks.len() < 4 {
            return 0;
        }
        self.weeks.iter().take(4).map(Week::net).sum()
    }

    fn id(&mut self, kind: &str) -> String {
        self.seq += 1;
        format!("{kind}{}", self.seq)
    }

    pub(crate) fn count(&mut self, e: &Entry) {
        // (what is bought stays in the company, a loan has to be given back: neither is a
        // week's profit or loss)
        if matches!(e.kind.as_str(), "bus" | "sale" | "loan" | "building") {
            return;
        }
        let side = if e.amount >= 0 {
            &mut self.week.income
        } else {
            &mut self.week.costs
        };
        *side.entry(e.kind.clone()).or_insert(0) += e.amount.abs();
    }
}

/// A text somebody typed, as it is kept: on one line and no longer than `max`.
pub(crate) fn clean(text: &str, max: usize) -> String {
    let line: String = text.chars().filter(|c| !c.is_control()).collect();
    line.trim().chars().take(max).collect()
}

fn contract_for(d: &mut Dice, id: String, l: &LineFact, today: &str) -> Contract {
    let pay = TRIP_BASE + TRIP_KM * l.km.clamp(1.0, 40.0);
    let aim = if d.chance(50) { "punctual" } else { "comfort" };
    let trips_week = (l.trips_day * 7 / 4).clamp(8, 60);
    let trip_pay = (pay * d.between(92, 110) as f64 / 100.0) as i64;
    Contract {
        id,
        map: l.map.clone(),
        line: l.line.clone(),
        trip_pay,
        trips_week,
        aim: aim.into(),
        target: d.between(66, 80) as f64,
        bonus: trip_pay * i64::from(trips_week) / 3,
        until: after(today, CONTRACT_DAYS),
        ..Default::default()
    }
}

/// A company at work: who acts, on which day, and what it has in its purse. What they do is
/// written into `entries` and `notes`, for whoever keeps the company.
#[derive(Clone, Default, Debug)]
pub struct Office {
    pub firm: Firm,
    pub today: String,
    pub by: String,
    pub money: i64,
    pub seed: u64,
    pub difficulty: Difficulty,
    /// How far the company may go: a second depot from 5, tenders from 6.
    pub chapter: u8,
    pub lines: Vec<LineFact>,
    pub entries: Vec<Entry>,
    pub notes: Vec<Note>,
}

/// What the town knows of the owner when a new week opens.
pub struct Standing<'a> {
    pub home: &'a str,
    pub trust: i32,
    /// A trainee the owner has taught, and how much: they apply first.
    pub trainee: Option<(&'a str, i32)>,
}

impl Office {
    pub fn found(company: &str, depot: &str, today: &str) -> Firm {
        let mut f = Firm {
            company: company.into(),
            founded: today.into(),
            image: 50.0,
            week: Week {
                from: today.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let id = f.id("depot");
        f.depots.push(Site {
            id,
            name: depot.into(),
            places: DEPOT_PLACES,
            ..Default::default()
        });
        f
    }

    pub(crate) fn book(&mut self, kind: &str, by: &str, amount: i64, about: &str) {
        let e = Entry {
            date: self.today.clone(),
            kind: kind.into(),
            amount,
            about: about.into(),
            by: by.into(),
            company: self.firm.company.clone(),
        };
        self.money += amount;
        self.firm.count(&e);
        self.entries.push(e);
    }

    fn pay_for(&mut self, kind: &str, amount: i64, about: &str) -> Result<()> {
        if self.money < amount {
            bail!("There is not enough money for this");
        }
        let by = self.by.clone();
        self.book(kind, &by, -amount, about);
        Ok(())
    }

    fn dice(&self, question: &str) -> Dice {
        Dice::new(self.seed, &self.today, question)
    }

    /// The office on a Monday: buses for sale, people looking for work, lines on offer.
    pub fn open_week(&mut self, models: &[Model], known: &Standing) {
        let (today, chapter, trust) = (self.today.clone(), self.chapter, known.trust);
        let mut d = self.dice("office");
        let facts = &self.lines;
        let f = &mut self.firm;
        f.market.clear();
        for k in 0..6 {
            let electric = f.depots.iter().any(|s| s.chargers);
            let list: Vec<&Model> = models.iter().filter(|m| electric || !m.electric).collect();
            let Some(m) = d.pick(&list).map(|m| (*m).clone()) else {
                break;
            };
            let new = 52_000
                + if m.articulated { 18_000 } else { 0 }
                + if m.electric { 24_000 } else { 0 };
            let (leased, km, condition, price) = match k {
                0 | 1 => (
                    false,
                    d.between(420, 780) as f64 * 1000.0,
                    d.between(48, 66) as f64,
                    new * d.between(15, 22) / 100,
                ),
                2 | 3 => (
                    false,
                    d.between(120, 380) as f64 * 1000.0,
                    d.between(68, 86) as f64,
                    new * d.between(34, 48) / 100,
                ),
                4 => (true, d.between(5, 90) as f64 * 1000.0, 92.0, new * 9 / 1000),
                _ => (false, d.between(1, 90) as f64, 100.0, new),
            };
            let id = f.id("lot");
            f.market.push(Lot {
                id,
                model: m,
                km,
                condition,
                price: price / 10 * 10,
                leased,
            });
        }
        f.applicants.clear();
        for _ in 0..3 + usize::from(f.image >= 65.0) {
            let skill = d.between(38, 60 + (f.image / 5.0) as i64) as f64;
            let id = f.id("driver");
            f.applicants.push(Driver {
                id,
                name: full_name(&mut d),
                character: CHARACTERS[d.below(6)].into(),
                skill,
                morale: d.between(60, 80) as f64,
                wants: if d.chance(50) { "early" } else { "late" }.into(),
                hours: "early".into(),
                wage: 80 + skill as i64,
                ..Default::default()
            });
        }
        if let Some((trainee, taught)) =
            known.trainee.filter(|_| !f.staff.iter().any(|s| s.trainee))
        {
            let id = f.id("driver");
            f.applicants.insert(
                0,
                Driver {
                    id,
                    name: trainee.into(),
                    character: "careful".into(),
                    skill: 40.0 + f64::from(taught),
                    morale: 95.0,
                    wants: "early".into(),
                    hours: "early".into(),
                    wage: 105,
                    trainee: true,
                    ..Default::default()
                },
            );
        }
        let home = map_key(known.home);
        let taken = |f: &Firm, l: &LineFact| {
            f.contract_on(&l.map, &l.line).is_some()
                || f.tenders
                    .iter()
                    .flat_map(|t| &t.lines)
                    .chain(&f.offers)
                    .any(|c| line_key(&c.map, &c.line) == line_key(&l.map, &l.line))
        };
        f.offers.clear();
        for _ in 0..3 {
            let free: Vec<LineFact> = facts
                .iter()
                .filter(|l| l.trips_day > 0 && map_key(&l.map) == home && !taken(f, l))
                .cloned()
                .collect();
            let Some(l) = d.pick(&free) else { break };
            let id = f.id("offer");
            let c = contract_for(&mut d, id, l, &today);
            f.offers.push(c);
        }
        if chapter >= 6 && f.tenders.is_empty() {
            for _ in 0..2 {
                let mut lines = Vec::new();
                for _ in 0..2 {
                    let free: Vec<LineFact> = facts
                        .iter()
                        .filter(|l| l.trips_day > 0 && !taken(f, l))
                        .filter(|l| {
                            lines.iter().all(|c: &Contract| {
                                c.line != l.line && map_key(&c.map) == map_key(&l.map)
                            })
                        })
                        .cloned()
                        .collect();
                    if let Some(l) = d.pick(&free) {
                        let id = f.id("offer");
                        lines.push(contract_for(&mut d, id, l, &today));
                    }
                }
                if !lines.is_empty() {
                    let id = f.id("tender");
                    f.tenders.push(Tender {
                        id,
                        lines,
                        closes: after(&today, 6),
                        rival: d.between(45, 82) as f64 - f64::from(trust) / 20.0,
                        ..Default::default()
                    });
                }
            }
        }
    }

    /// Buy or lease a bus of the market; the new bus, for the launcher to put in the depot.
    pub fn buy_bus(&mut self, lot: &str) -> Result<Bus> {
        let today = self.today.clone();
        let f = &mut self.firm;
        let Some(l) = f.market.iter().find(|l| l.id == lot).cloned() else {
            bail!("This bus is sold");
        };
        let site = f.depots.iter().find(|s| {
            (f.buses.iter().filter(|b| b.site == s.id).count() as u32) < s.places
                && (!l.model.electric || s.chargers)
        });
        let Some(site) = site.map(|s| s.id.clone()) else {
            bail!("There is no room left in the depot");
        };
        self.pay_for(
            if l.leased { "lease" } else { "bus" },
            l.price,
            &l.model.name,
        )?;
        let f = &mut self.firm;
        f.market.retain(|x| x.id != lot);
        let bus = Bus {
            id: f.id("bus"),
            model: l.model,
            km: l.km,
            condition: l.condition,
            clean: 80.0,
            inspected: today,
            leased: l.leased,
            price: l.price,
            site,
            ..Default::default()
        };
        f.buses.push(bus.clone());
        Ok(bus)
    }

    /// The bus of the player's depot, and of the company's fleet, a bus of the company is.
    pub fn link_bus(&mut self, id: &str, depot_bus: &str, fleet_entry: &str) {
        if let Some(b) = self.firm.buses.iter_mut().find(|b| b.id == id) {
            b.depot_bus = depot_bus.into();
            b.fleet_entry = fleet_entry.into();
        }
    }

    /// Sell a bus or give a leased one back; it is returned for the launcher to take it out of
    /// the depot.
    pub fn sell_bus(&mut self, id: &str) -> Result<Bus> {
        let by = self.by.clone();
        let f = &mut self.firm;
        let Some(k) = f.buses.iter().position(|b| b.id == id) else {
            bail!("This bus is not there any more");
        };
        let b = f.buses.remove(k);
        for s in f.staff.iter_mut().filter(|s| s.bus == id) {
            s.bus.clear();
        }
        if b.worth() > 0 {
            self.book("sale", &by, b.worth(), &b.model.name);
        }
        Ok(b)
    }

    /// "wash", "repair" or "inspect"; the bus, for the launcher to do the same in the depot.
    pub fn service_bus(&mut self, id: &str, what: &str) -> Result<Bus> {
        let today = self.today.clone();
        let point = self.firm.repair_point();
        let Some(b) = self.firm.bus(id).cloned() else {
            bail!("This bus is not there any more");
        };
        let price = match what {
            "wash" => WASH,
            "inspect" => INSPECTION,
            "repair" => (100.0 - b.condition).ceil().max(1.0) as i64 * point,
            _ => bail!("The workshop does not know this work"),
        };
        self.pay_for("maintenance", price, &b.model.name)?;
        let f = &mut self.firm;
        let Some(b) = f.buses.iter_mut().find(|b| b.id == id) else {
            bail!("This bus is not there any more");
        };
        match what {
            "wash" => b.clean = 100.0,
            "inspect" => b.inspected = today,
            _ => {
                b.condition = 100.0;
                b.broken = false;
            }
        }
        let b = b.clone();
        Ok(b)
    }

    pub fn hire(&mut self, id: &str) -> Result<()> {
        let f = &mut self.firm;
        let Some(k) = f.applicants.iter().position(|a| a.id == id) else {
            bail!("This driver has found work elsewhere");
        };
        let mut a = f.applicants.remove(k);
        a.hours = a.wants.clone();
        f.staff.push(a);
        Ok(())
    }

    pub fn dismiss(&mut self, id: &str) -> Result<()> {
        let f = &mut self.firm;
        let Some(k) = f.staff.iter().position(|a| a.id == id) else {
            bail!("This driver is not there any more");
        };
        let gone = f.staff.remove(k);
        for s in &mut f.staff {
            s.morale = (s.morale - 4.0).max(0.0);
        }
        let by = self.by.clone();
        self.book("wages", &by, -gone.wage * 5, &gone.name);
        Ok(())
    }

    /// Give a driver a contract, a bus and hours; a bus has one driver on the same hours.
    pub fn assign(&mut self, id: &str, contract: &str, bus: &str, hours: &str) -> Result<()> {
        let f = &mut self.firm;
        if !contract.is_empty() && !f.contracts.iter().any(|c| c.id == contract) {
            bail!("This contract is over");
        }
        if !bus.is_empty() && f.bus(bus).is_none() {
            bail!("This bus is not there any more");
        }
        if !matches!(hours, "early" | "late") {
            bail!("A driver works early or late");
        }
        if !f.staff.iter().any(|s| s.id == id) {
            bail!("This driver is not there any more");
        }
        for s in &mut f.staff {
            if s.id == id {
                s.contract = contract.into();
                s.bus = bus.into();
                s.hours = hours.into();
            } else if !bus.is_empty() && s.bus == bus && s.hours == hours {
                s.bus.clear();
            }
        }
        Ok(())
    }

    /// "train", "raise" or "leave": a course, more pay, a paid day off.
    pub fn care(&mut self, id: &str, what: &str) -> Result<()> {
        let Some(s) = self.firm.staff.iter().find(|s| s.id == id).cloned() else {
            bail!("This driver is not there any more");
        };
        match what {
            "train" if s.skill >= 95.0 => bail!("This driver has nothing left to learn there"),
            "train" => self.pay_for("training", TRAINING, &s.name)?,
            "leave" if s.morale >= 95.0 => bail!("This driver is happy as it is"),
            "leave" => self.pay_for("wages", s.wage, &s.name)?,
            "raise" => {}
            _ => bail!("There is nothing to do for this driver"),
        }
        let f = &mut self.firm;
        for s in f.staff.iter_mut().filter(|s| s.id == id) {
            match what {
                "train" => s.skill = (s.skill + 6.0).min(95.0),
                "leave" => s.morale = (s.morale + 10.0).min(100.0),
                _ => {
                    s.wage += (s.wage / 12).max(5);
                    s.morale = (s.morale + 15.0).min(100.0);
                }
            }
        }
        Ok(())
    }

    /// Sign a line offered; the trips it wants begin with the week that runs.
    pub fn sign(&mut self, offer: &str) -> Result<()> {
        let today = self.today.clone();
        let f = &mut self.firm;
        let Some(k) = f.offers.iter().position(|c| c.id == offer) else {
            bail!("This contract is not on offer any more");
        };
        if f.buses.is_empty() {
            bail!("A contract needs a bus first");
        }
        let mut c = f.offers.remove(k);
        c.until = after(&today, CONTRACT_DAYS);
        // (a week begun asks only for the days it has left)
        c.done_week = c.trips_week * weekday(&today) as u32 / 7;
        f.contracts.push(c);
        Ok(())
    }

    pub fn give_up(&mut self, contract: &str) -> Result<()> {
        let by = self.by.clone();
        let f = &mut self.firm;
        let Some(k) = f.contracts.iter().position(|c| c.id == contract) else {
            bail!("This contract is over");
        };
        let c = f.contracts.remove(k);
        f.image = (f.image - 6.0).max(0.0);
        for s in f.staff.iter_mut().filter(|s| s.contract == c.id) {
            s.contract.clear();
        }
        self.book("penalty", &by, -c.bonus / 2, &c.line);
        Ok(())
    }

    pub fn bid(&mut self, tender: &str, bid: &str) -> Result<()> {
        if !matches!(bid, "low" | "fair" | "high" | "") {
            bail!("A bid is low, fair or high");
        }
        let f = &mut self.firm;
        let Some(t) = f.tenders.iter_mut().find(|t| t.id == tender) else {
            bail!("This tender is closed");
        };
        t.bid = bid.into();
        Ok(())
    }

    /// Borrow, or give back when negative.
    pub fn borrow(&mut self, amount: i64) -> Result<()> {
        let (money, by) = (self.money, self.by.clone());
        let f = &mut self.firm;
        if amount > f.credit() {
            bail!("The bank does not lend that much");
        }
        let amount = amount.max(-f.loan).max(-money.max(0));
        if amount == 0 {
            bail!("There is nothing to give back");
        }
        f.loan += amount;
        self.book("loan", &by, amount, "");
        Ok(())
    }

    /// "place", "workshop" or "chargers" for a depot, or a "depot" more.
    pub fn build(&mut self, site: &str, what: &str, name: &str) -> Result<()> {
        let chapter = self.chapter;
        let name = &clean(name, DEPOT_NAME);
        let f = &mut self.firm;
        let Some(s) = f.depots.iter().find(|s| s.id == site || what == "depot") else {
            bail!("This depot is not there any more");
        };
        let price = match what {
            "place" if s.places >= DEPOT_MAX => bail!("There is no room left to build"),
            "place" => PLACE,
            "workshop" if s.workshop => bail!("It is built already"),
            "workshop" => WORKSHOP,
            "chargers" if s.chargers => bail!("It is built already"),
            "chargers" => CHARGERS,
            "depot" if chapter < 5 => bail!("A second depot comes with the fifth chapter"),
            "depot" if name.is_empty() => bail!("The depot needs a name"),
            "depot" => SECOND_DEPOT,
            _ => bail!("Nobody builds this"),
        };
        self.pay_for("building", price, name)?;
        let f = &mut self.firm;
        if what == "depot" {
            let id = f.id("depot");
            f.depots.push(Site {
                id,
                name: name.clone(),
                places: DEPOT_PLACES,
                ..Default::default()
            });
        }
        for s in f.depots.iter_mut().filter(|s| s.id == site) {
            match what {
                "place" => s.places += 1,
                "workshop" => s.workshop = true,
                "chargers" => s.chargers = true,
                _ => {}
            }
        }
        Ok(())
    }

    /// The owner's own trips: they count for the contract, and the bus has done them.
    pub fn own_trips(&mut self, a: &Active, counted: &[&Driven]) {
        let key = line_key(&a.shift.map, &a.shift.line);
        let mut energy = 0;
        let f = &mut self.firm;
        if let Some(c) = f
            .contracts
            .iter_mut()
            .find(|c| line_key(&c.map, &c.line) == key)
        {
            for t in counted {
                let part = match c.aim.as_str() {
                    "punctual" => t.marks.punctuality,
                    _ => t.marks.smoothness,
                };
                c.drove(part.unwrap_or(t.mark));
            }
        }
        if let Some(b) = f.buses.iter_mut().find(|b| b.id == a.bus) {
            for t in &a.trips {
                let km = t.metres / 1000.0;
                b.km += km;
                b.clean = (b.clean - 3.0).max(0.0);
                let rough = t.marks.safety.is_some_and(|s| s < 60.0);
                b.condition = (b.condition - WEAR_TRIP - if rough { 4.0 } else { 0.0 }).max(0.0);
                let rate = if b.model.electric {
                    ENERGY_KM_ELECTRIC
                } else {
                    ENERGY_KM
                };
                energy += (km * rate).ceil() as i64;
            }
        }
        if energy > 0 {
            let by = self.by.clone();
            self.book("energy", &by, -energy, &a.shift.line);
        }
    }

    /// The hired drivers' day: it takes no time of the player's.
    pub fn fleet_day(&mut self) -> FleetDay {
        let (today, seed, risk) = (self.today.clone(), self.seed, self.difficulty.breakdowns());
        let facts = &self.lines;
        let wd = weekday(&today) as u64;
        let f = &mut self.firm;
        let mut day = FleetDay::default();
        let mut booked: Vec<(&str, String, i64, String)> = Vec::new();
        let mut marks = (0.0, 0u32);
        for s in &mut f.staff {
            let mut d = Dice::new(seed, &today, &s.id);
            // (five days a week, their two days off by their id)
            let off = Dice::new(seed, "", &s.id).below(7) as u64;
            if wd == off || wd == (off + 1) % 7 {
                s.morale = (s.morale + 1.0).min(100.0);
                continue;
            }
            let contract = f.contracts.iter_mut().find(|c| c.id == s.contract);
            let bus = f.buses.iter_mut().find(|b| b.id == s.bus && b.fit(&today));
            booked.push(("wages", s.id.clone(), -s.wage, s.name.clone()));
            let (Some(c), Some(b)) = (contract, bus) else {
                s.morale = (s.morale - 1.0).max(0.0);
                continue;
            };
            let km = facts
                .iter()
                .find(|l| line_key(&l.map, &l.line) == line_key(&c.map, &c.line))
                .map_or(8.0, |l| l.km.clamp(1.0, 40.0));
            let trips = DRIVER_TRIPS + u32::from(s.character == "tireless");
            let suits = match (s.character.as_str(), c.aim.as_str()) {
                ("quick", "punctual") | ("calm" | "careful", "comfort") => 6.0,
                ("dreamer", "punctual") | ("quick", "comfort") => -6.0,
                _ => 0.0,
            };
            let mut income = 0;
            for _ in 0..trips {
                let mark = 38.0 + s.skill * 0.5 + s.morale * 0.12 + suits + d.between(-8, 8) as f64;
                let mark = mark.clamp(0.0, 100.0);
                marks = (marks.0 + mark, marks.1 + 1);
                s.mark = Some(s.mark.map_or(mark, |m| m * 0.95 + mark * 0.05));
                if c.done_week < c.trips_week {
                    income += c.trip_pay;
                }
                c.drove(mark);
            }
            s.trips += trips;
            day.trips += trips;
            s.skill = (s.skill + 0.12).min(95.0);
            let content = if s.hours == s.wants { 0.4 } else { -1.2 }
                + if b.clean < 35.0 { -0.8 } else { 0.0 }
                + if s.character == "chatty" { 0.3 } else { 0.0 };
            s.morale = (s.morale + content).clamp(0.0, 100.0);
            let far = km * f64::from(trips);
            b.km += far;
            b.clean = (b.clean - 6.0).max(0.0);
            let careful = if s.character == "careful" { 0.7 } else { 1.0 };
            b.condition = (b.condition - WEAR_TRIP * f64::from(trips) * careful).max(0.0);
            b.earned += income;
            let rate = if b.model.electric {
                ENERGY_KM_ELECTRIC
            } else {
                ENERGY_KM
            };
            booked.push(("contract", s.id.clone(), income, c.line.clone()));
            booked.push((
                "energy",
                s.id.clone(),
                -(far * rate).ceil() as i64,
                c.line.clone(),
            ));
            let weak = (62.0 - b.condition).max(0.0) / 9.0 * risk;
            if d.between(0, 999) < (weak * 10.0) as i64 {
                b.broken = true;
                day.broken.push(b.model.name.clone());
            }
        }
        for (kind, by, amount, about) in booked {
            if amount != 0 {
                self.book(kind, &by, amount, &about);
                if amount > 0 {
                    day.earned += amount;
                } else {
                    day.spent -= amount;
                }
            }
        }
        for name in &day.broken {
            self.notes
                .push(Note::new("workshop", "workshop.broken").with("bus", name));
        }
        day.mark = (marks.1 > 0).then(|| marks.0 / f64::from(marks.1));
        day
    }

    /// Sunday evening: rents, leases, the bank, the contracts and the tenders.
    pub fn close_week(&mut self, reputation: impl Fn(&str, &str) -> i32, rival: &str) -> Week {
        let by = self.by.clone();
        let f = &self.firm;
        let rent = f.depots.len() as i64 * DEPOT_RENT;
        let lease: i64 = f.buses.iter().filter(|b| b.leased).map(|b| b.price).sum();
        let interest = (f.loan as f64 * LOAN_INTEREST).ceil() as i64;
        let back = ((f.loan as f64 * LOAN_WEEK).ceil() as i64)
            .max(100)
            .min(f.loan);
        for (kind, amount) in [("rent", rent), ("lease", lease), ("interest", interest)] {
            if amount > 0 {
                self.book(kind, &by, -amount, "");
            }
        }
        if back > 0 {
            self.book("loan", &by, -back, "");
            self.firm.loan -= back;
        }
        self.close_contracts();
        self.close_tenders(rival);
        self.resignations();
        let today = self.today.clone();
        let reputation = self.mean_reputation(reputation);
        let f = &mut self.firm;
        let n = f.buses.len().max(1) as f64;
        let state = f
            .buses
            .iter()
            .map(|b| (b.condition + b.clean) / 2.0)
            .sum::<f64>()
            / n;
        let aim = 0.5 * reputation + 0.3 * state + 0.2 * f64::from(f.kept.min(10) * 10);
        f.image = (f.image * 0.8 + aim * 0.2).clamp(0.0, 100.0);
        let week = std::mem::replace(
            &mut f.week,
            Week {
                from: after(&today, 1),
                ..Default::default()
            },
        );
        f.weeks.insert(0, week.clone());
        f.weeks.truncate(52);
        f.red_weeks = if self.money < 0 { f.red_weeks + 1 } else { 0 };
        let red = f.red_weeks;
        if red > 0 {
            self.notes
                .push(Note::new("bank", "bank.red").with("weeks", red));
        }
        week
    }

    /// Whether the bank closes the company.
    pub fn is_bankrupt(&self) -> bool {
        let limit = self.difficulty.red_weeks();
        limit.is_some_and(|w| self.firm.red_weeks >= w)
    }

    fn mean_reputation(&self, reputation: impl Fn(&str, &str) -> i32) -> f64 {
        let all: Vec<f64> = self
            .firm
            .contracts
            .iter()
            .map(|c| f64::from(reputation(&c.map, &c.line)).max(c.mean().unwrap_or(0.0)))
            .collect();
        if all.is_empty() {
            return 40.0;
        }
        all.iter().sum::<f64>() / all.len() as f64
    }

    fn close_contracts(&mut self) {
        let (today, by) = (self.today.clone(), self.by.clone());
        let f = &mut self.firm;
        let mut booked = Vec::new();
        let mut notes = Vec::new();
        for c in &mut f.contracts {
            let short = c.trips_week.saturating_sub(c.done_week);
            c.missed += short;
            c.done_week = 0;
            if short > 0 {
                booked.push((i64::from(short) * -MISSED_TRIP, c.line.clone()));
            }
            if number(&c.until) > number(&today) {
                continue;
            }
            let kept = c.mean().is_some_and(|m| m >= c.target);
            let (kind, money) = if kept {
                ("contract.kept", c.bonus)
            } else {
                ("contract.failed", -c.bonus / 2)
            };
            booked.push((money, c.line.clone()));
            f.image = (f.image + if kept { 4.0 } else { -6.0 }).clamp(0.0, 100.0);
            f.kept += u32::from(kept);
            notes.push(
                Note::new("town", kind)
                    .with("line", &c.line)
                    .with("money", money),
            );
            if kept {
                c.trip_pay += c.trip_pay / 25;
            }
            c.until = after(&today, CONTRACT_DAYS);
            c.marks = 0.0;
            c.marked = 0;
            c.missed = 0;
        }
        for (amount, line) in booked {
            let kind = if amount > 0 { "bonus" } else { "penalty" };
            self.book(kind, &by, amount, &line);
        }
        for n in notes {
            self.notes.push(n);
        }
    }

    fn close_tenders(&mut self, rival: &str) {
        let today = self.today.clone();
        let mut d = self.dice("tender");
        let f = &mut self.firm;
        let (closed, open): (Vec<Tender>, Vec<Tender>) = f
            .tenders
            .drain(..)
            .partition(|t| number(&t.closes) <= number(&today));
        f.tenders = open;
        let mut notes = Vec::new();
        for t in closed.into_iter().filter(|t| !t.bid.is_empty()) {
            let (edge, pay) = match t.bid.as_str() {
                "low" => (16.0, 0.85),
                "high" => (-14.0, 1.15),
                _ => (0.0, 1.0),
            };
            let score = f.image + edge + d.between(-8, 8) as f64;
            let lines: Vec<String> = t.lines.iter().map(|c| c.line.clone()).collect();
            let won = score >= t.rival;
            let kind = if won { "tender.won" } else { "tender.lost" };
            notes.push(
                Note::new(if won { "town" } else { "rival" }, kind)
                    .with("lines", lines.join(", "))
                    .with("name", rival),
            );
            if won {
                f.contracts.extend(t.lines.into_iter().map(|mut c| {
                    c.trip_pay = (c.trip_pay as f64 * pay) as i64;
                    c.until = after(&today, CONTRACT_DAYS);
                    c
                }));
            }
        }
        for n in notes {
            self.notes.push(n);
        }
    }

    fn resignations(&mut self) {
        let f = &mut self.firm;
        let (gone, stay): (Vec<Driver>, Vec<Driver>) =
            f.staff.drain(..).partition(|s| s.morale <= 5.0);
        f.staff = stay;
        for s in gone {
            self.notes
                .push(Note::new("staff", "staff.left").with("name", &s.name));
        }
    }
}
