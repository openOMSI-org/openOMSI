//! The buses of a company with several players: who has which, and how the last one left it.

use super::firm::{Bus, clean};
use super::*;

const WEAR_MAX: usize = 400;
const SIGN_MAX: usize = 24;
const PAINT_MAX: usize = 160;
const NOTES_MAX: usize = 12;
const NOTE_CHARS: usize = 200;
/// How dirty a body is (0..1), among the wear.
const DIRT: &str = "dirt_norm";

/// What a bus carries from one driver to the next, besides the figures of `Bus`.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct BusRecord {
    pub paint: String,
    pub plate: String,
    pub number: String,
    /// The script variables of its last outing, as `depot.json` keeps them.
    pub wear: Vec<(String, f32)>,
    /// What the workshop did since, for the next driver's game to do to `wear`.
    pub works: Vec<String>,
    /// What its drivers and the workshop wrote about it, the newest first.
    pub notes: Vec<Message>,
}

/// The web page its maker gives for a bus, when it can be shown and opened.
pub(crate) fn page(link: &str) -> String {
    let plain = |c: char| c.is_ascii_graphic() && !"\"<>\\`'@".contains(c);
    let host = |rest: &str| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let label =
            |l: &str| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let last = host.rsplit('.').next().unwrap_or_default();
        host.contains('.')
            && host.split('.').all(label)
            && last.starts_with(|c: char| c.is_ascii_alphabetic())
    };
    let good = link.len() <= 300
        && link.strip_prefix("https://").is_some_and(host)
        && link.chars().all(plain);
    if good { link.into() } else { String::new() }
}

impl Shared {
    /// The duty that is being driven with this bus.
    pub fn out_with(&self, bus: &str) -> Option<&Duty> {
        let mut out = self.board.iter().filter(|d| d.state == DutyState::Driving);
        out.find(|d| !bus.is_empty() && d.bus == bus)
    }

    pub(crate) fn check_home(&self, bus: &str) -> Result<()> {
        if self.out_with(bus).is_some() {
            bail!("This bus is on the road");
        }
        Ok(())
    }

    /// Whether a member can set out with it now.
    pub(crate) fn lend(&self, bus: &str, today: &str) -> Result<()> {
        let Some(b) = self.firm.bus(bus) else {
            bail!("This bus is not there any more");
        };
        self.check_home(bus)?;
        if self.firm.staff.iter().any(|s| s.bus == bus) {
            bail!("A hired driver has this bus");
        }
        if !b.fit(today) {
            bail!("This bus has to go to the workshop first");
        }
        Ok(())
    }

    /// The buses a member can take now.
    pub fn buses_at_home(&self, today: &str) -> impl Iterator<Item = &Bus> {
        let buses = self.firm.buses.iter();
        buses.filter(move |b| self.lend(&b.id, today).is_ok())
    }

    pub(crate) fn bus_home(&mut self, bus: &str, wear: &[(String, f32)]) {
        if wear.is_empty() || self.firm.bus(bus).is_none() {
            return;
        }
        let sound = |(n, v): &&(String, f32)| {
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
            v.is_finite() && !n.is_empty() && n.len() <= 64 && n.chars().all(plain)
        };
        let wear: Vec<_> = wear.iter().filter(sound).take(WEAR_MAX).cloned().collect();
        let dirt = wear.iter().find(|(n, _)| n.eq_ignore_ascii_case(DIRT));
        if let Some((_, dirt)) = dirt {
            let clean = 100.0 - f64::from(dirt.clamp(0.0, 1.0)) * 100.0;
            for b in self.firm.buses.iter_mut().filter(|b| b.id == bus) {
                b.clean = clean;
            }
        }
        let r = self.records.entry(bus.into()).or_default();
        (r.wear, r.works) = (wear, Vec::new());
    }

    /// The workshop's work also reaches the bus the next driver gets.
    pub(crate) fn worked_on(&mut self, bus: &str, what: &str) {
        let r = self.records.entry(bus.into()).or_default();
        if !r.works.iter().any(|w| w == what) {
            r.works.push(what.into());
        }
    }

    pub(crate) fn write_on_bus(
        &mut self,
        by: &str,
        today: &str,
        bus: &str,
        text: &str,
    ) -> Result<()> {
        if self.firm.bus(bus).is_none() {
            bail!("This bus is not there any more");
        }
        let text = clean(text, NOTE_CHARS);
        if text.is_empty() {
            bail!("There is nothing written");
        }
        self.noted += 1;
        let note = Message {
            id: self.noted,
            date: today.into(),
            by: by.into(),
            text,
        };
        let notes = &mut self.records.entry(bus.into()).or_default().notes;
        notes.insert(0, note);
        notes.truncate(NOTES_MAX);
        Ok(())
    }

    /// By who wrote it, or by who repairs the buses.
    pub(crate) fn erase_on_bus(&mut self, by: &str, bus: &str, note: u64) -> Result<()> {
        let workshop = self.member(by).is_some_and(|m| m.role == Role::Workshop);
        let may = workshop || self.plans(by);
        let Some(r) = self.records.get_mut(bus) else {
            return Ok(());
        };
        if !may && r.notes.iter().any(|n| n.id == note && n.by != by) {
            bail!("Your role does not allow this");
        }
        r.notes.retain(|n| n.id != note);
        Ok(())
    }

    /// The fuel is paid by the kilometre: filling up costs nothing more.
    pub(crate) fn refuel(&mut self, bus: &str) -> Result<()> {
        if self.firm.bus(bus).is_none() {
            bail!("This bus is not there any more");
        }
        self.check_home(bus)?;
        self.worked_on(bus, "refuel");
        Ok(())
    }

    pub(crate) fn sign_bus(
        &mut self,
        bus: &str,
        paint: &str,
        plate: &str,
        number: &str,
    ) -> Result<()> {
        if self.firm.bus(bus).is_none() {
            bail!("This bus is not there any more");
        }
        let (plate, number) = (clean(plate, SIGN_MAX), clean(number, SIGN_MAX));
        let same = |a: &str, b: &str| !b.is_empty() && a.eq_ignore_ascii_case(b);
        let mut others = self.records.iter().filter(|(id, _)| *id != bus);
        if others.any(|(_, r)| same(&r.plate, &plate) || same(&r.number, &number)) {
            bail!("Another bus of the company has this number or plate");
        }
        let r = self.records.entry(bus.into()).or_default();
        (r.paint, r.plate, r.number) = (clean(paint, PAINT_MAX), plate, number);
        Ok(())
    }

    /// Nothing is kept of a bus that was sold.
    pub(crate) fn clear_records(&mut self) {
        let firm = &self.firm;
        self.records.retain(|id, _| firm.bus(id).is_some());
    }

    /// The wear is told to who drives the bus only: it is long.
    pub(crate) fn hide_wear(&mut self, member: &str) {
        let own = |d: &&Duty| d.state == DutyState::Driving && d.member == member;
        let mine: Vec<&str> = self.board.iter().filter(own).map(|d| &d.bus[..]).collect();
        for (id, r) in &mut self.records {
            if !mine.contains(&id.as_str()) {
                r.wear.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logbook_is_short_and_its_writer_or_the_workshop_erases_in_it() {
        let member = |id: &str, role| Member {
            id: id.into(),
            role,
            ..Default::default()
        };
        let mut s = Shared {
            members: vec![
                member("ann", Role::Workshop),
                member("bob", Role::Driver),
                member("cem", Role::Driver),
            ],
            ..Default::default()
        };
        s.firm.buses.push(Bus {
            id: "b1".into(),
            ..Default::default()
        });
        let day = "2026-12-31";
        assert!(s.write_on_bus("bob", day, "b2", "x").is_err());
        assert!(s.write_on_bus("bob", day, "b1", " \n ").is_err());
        for _ in 0..20 {
            s.write_on_bus("bob", day, "b1", &"a".repeat(500)).unwrap();
        }
        let notes = |s: &Shared| s.records["b1"].notes.clone();
        assert_eq!((notes(&s).len(), notes(&s)[0].text.len()), (12, 200));
        let (one, two) = (notes(&s)[0].id, notes(&s)[1].id);
        assert!(s.erase_on_bus("cem", "b1", one).is_err());
        s.erase_on_bus("bob", "b1", one).unwrap();
        s.erase_on_bus("ann", "b1", two).unwrap();
        assert_eq!(notes(&s).len(), 10);
        s.members.remove(1);
        s.clear_news(day::number(day).unwrap());
        assert!(notes(&s).is_empty(), "they go with their writer");
    }

    #[test]
    fn only_a_plain_web_page_is_told() {
        assert_eq!(
            page("https://example.org/a?b=1"),
            "https://example.org/a?b=1"
        );
        for bad in [
            "http://a.b",
            "javascript:x",
            "https://a@b.c",
            "https://a.b/\"x",
            "https://a b",
            "https://",
            "https:///x",
            "https://x",
            "https://a.b:99999/",
            "https://1.2.3.999",
            "https://.b",
        ] {
            assert_eq!(page(bad), "", "{bad}");
        }
    }
    use crate::firm::Contract;
    use std::sync::atomic::{AtomicU32, Ordering};

    const DAY: &str = "2026-12-31";
    const MAP: &str = "maps/Town/global.cfg";
    const FUEL: &str = "engine_tank_content";

    fn send(s: &mut Shared, by: &str, act: Act) -> Result<bool> {
        static SENT: AtomicU32 = AtomicU32::new(0);
        let id = SENT.fetch_add(1, Ordering::Relaxed).to_string();
        s.order(by, DAY, &Order { id, act })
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
        s.members.push(Member {
            id: "bob".into(),
            name: "Bob".into(),
            role: Role::Driver,
            ..Default::default()
        });
        s.firm.contracts.push(Contract {
            id: "c1".into(),
            map: MAP.into(),
            line: "12".into(),
            trip_pay: 100,
            trips_week: 10,
            until: "2027-02-01".into(),
            ..Default::default()
        });
        for id in ["b1", "b2"] {
            s.firm.buses.push(Bus {
                id: id.into(),
                condition: 90.0,
                clean: 90.0,
                inspected: DAY.into(),
                ..Default::default()
            });
        }
        for (by, first) in [("ann", 1), ("bob", 2)] {
            let shift = Shift {
                map: MAP.into(),
                line: "12".into(),
                tour: "1".into(),
                first,
                trips: 1,
                ..Default::default()
            };
            let act = Act::TakeDuty {
                member: by.into(),
                date: DAY.into(),
                shift: Box::new(shift),
            };
            send(&mut s, by, act).unwrap();
        }
        s
    }

    fn start(s: &mut Shared, by: &str, duty: &str, bus: &str) -> Result<bool> {
        let (duty, bus) = (duty.into(), bus.into());
        send(s, by, Act::StartDuty { duty, bus })
    }

    fn end(s: &mut Shared, by: &str, duty: &str, wear: &[(&str, f32)]) {
        let act = Act::EndDuty {
            duty: duty.into(),
            trips: vec![Driven {
                total: 80.0,
                metres: 5000.0,
                ..Default::default()
            }],
            wear: wear.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
        };
        send(s, by, act).unwrap();
    }

    fn work(s: &mut Shared, by: &str, bus: &str, what: &str) -> Result<bool> {
        let (bus, what) = (bus.into(), what.into());
        send(s, by, Act::Service { bus, what })
    }

    #[test]
    fn the_next_driver_finds_the_bus_as_it_was_left() {
        let mut s = company();
        start(&mut s, "ann", "duty1", "b1").unwrap();
        assert!(start(&mut s, "bob", "duty2", "b1").is_err(), "it is out");
        let home: Vec<_> = s.buses_at_home(DAY).map(|b| &b.id[..]).collect();
        assert_eq!(home, ["b2"]);
        assert!(work(&mut s, "ann", "b1", "wash").is_err());
        let sell = Act::SellBus { bus: "b1".into() };
        assert!(send(&mut s, "ann", sell).is_err());
        let left = [
            (FUEL, 40.0),
            ("Dirt_Norm", 0.5),
            ("bad name", 1.0),
            ("odd", f32::NAN),
        ];
        end(&mut s, "ann", "duty1", &left);
        let bus = s.firm.bus("b1").unwrap();
        assert_eq!((bus.clean, bus.km), (50.0, 5.0));
        assert_eq!(s.records["b1"].wear.len(), 2);
        assert!(work(&mut s, "bob", "b1", "wash").is_err());
        work(&mut s, "bob", "b1", "refuel").unwrap();
        assert!(s.seen_by("bob", DAY).unwrap().records["b1"].wear.is_empty());
        start(&mut s, "bob", "duty2", "b1").unwrap();
        let seen = s.seen_by("bob", DAY).unwrap();
        assert_eq!(seen.records["b1"].wear[0].1, 40.0);
        assert_eq!(seen.records["b1"].works, ["refuel"]);
        assert!(s.seen_by("ann", DAY).unwrap().records["b1"].wear.is_empty());
        end(&mut s, "bob", "duty2", &[(FUEL, 300.0)]);
        assert!(s.records["b1"].works.is_empty());
        send(&mut s, "ann", Act::SellBus { bus: "b1".into() }).unwrap();
        assert!(s.records.is_empty());
    }

    #[test]
    fn a_bus_that_cannot_go_is_not_lent_and_a_trip_given_back_frees_it() {
        let mut s = company();
        s.firm.buses[0].broken = true;
        assert!(start(&mut s, "ann", "duty1", "b1").is_err());
        assert!(start(&mut s, "ann", "duty1", "none").is_err());
        assert_eq!(s.board[0].state, DutyState::Reserved);
        start(&mut s, "bob", "duty2", "b2").unwrap();
        start(&mut s, "bob", "duty2", "b1").unwrap();
        assert_eq!(s.board[1].bus, "b2", "a duty keeps its bus");
        let act = Act::DropDuty {
            duty: "duty2".into(),
        };
        send(&mut s, "ann", act).unwrap();
        start(&mut s, "ann", "duty1", "b2").unwrap();
    }

    #[test]
    fn one_shift_at_a_time_and_none_before_its_day() {
        let mut s = company();
        s.board[1].member = "ann".into();
        s.board[0].date = after(DAY, 2);
        assert!(start(&mut s, "ann", "duty1", "b1").is_err());
        s.board[0].date = after(DAY, 1);
        start(&mut s, "ann", "duty1", "b1").unwrap();
        assert!(start(&mut s, "ann", "duty2", "b2").is_err());
        assert_eq!(s.buses_at_home(DAY).count(), 1);
        end(&mut s, "ann", "duty1", &[]);
        start(&mut s, "ann", "duty2", "b2").unwrap();
    }

    #[test]
    fn the_company_signs_its_buses_and_no_two_alike() {
        let mut s = company();
        let sign = |bus: &str, plate: &str| Act::SignBus {
            bus: bus.into(),
            paint: "Town".into(),
            plate: plate.into(),
            number: String::new(),
        };
        assert!(send(&mut s, "bob", sign("b1", "AB-1")).is_err());
        send(&mut s, "ann", sign("b1", " AB-1\n")).unwrap();
        assert_eq!(s.records["b1"].plate, "AB-1");
        assert!(send(&mut s, "ann", sign("b2", "ab-1")).is_err());
        send(&mut s, "ann", sign("b1", "AB-1")).unwrap();
        assert!(send(&mut s, "ann", sign("none", "X")).is_err());
    }
}
