use super::people::REGULAR_KINDS;
use super::*;

const MAP: &str = "maps/M/global.cfg";

fn week(dates: usize) -> WeekInput {
    let line = |n: usize| {
        let trips = (0..30)
            .map(|k| {
                let start = 5.0 * 3600.0 + k as f64 * 2000.0;
                TourTrip {
                    index: k + 1,
                    service: true,
                    from: "Alt".into(),
                    to: "Neu".into(),
                    start,
                    end: start + 1000.0,
                    km: 8.0,
                    stops: vec!["Alt".into(), "Markt".into(), "Neu".into()],
                }
            })
            .collect();
        Tour {
            map: MAP.into(),
            line: format!("{n}"),
            id: format!("t{n}"),
            number: "1".into(),
            trips,
        }
    };
    let tours: Vec<Tour> = (1..=6).map(line).collect();
    WeekInput {
        lines: tours
            .iter()
            .map(|t| LineFact {
                map: MAP.into(),
                line: t.line.clone(),
                ends: vec!["Alt".into(), "Neu".into()],
                trips_day: 30,
                km: 8.0,
                minutes: 17.0,
            })
            .collect(),
        days: vec![tours; dates],
        models: vec![Model {
            bus: "Vehicles/A/A.bus".into(),
            name: "A".into(),
            ..Default::default()
        }],
    }
}

fn career(difficulty: Difficulty, owner: bool) -> Campaign {
    career_with(difficulty, owner, 7, Pack::default())
}

fn career_with(difficulty: Difficulty, owner: bool, seed: u64, pack: Pack) -> Campaign {
    let mut c = Campaign::start(NewCareer {
        id: "c".into(),
        seed,
        now: 1,
        player: Person {
            id: "me".into(),
            name: "Me".into(),
        },
        map: MAP.into(),
        date: "1989-05-30".into(),
        difficulty,
        minutes: 30,
        owner,
        pack,
    })
    .unwrap();
    let w = week(c.week_dates().len());
    c.plan_week(&w).unwrap();
    c
}

fn trip(c: &Campaign, time: u64, mark: f64) -> Trip {
    let s = &c.active.as_ref().unwrap().shift;
    Trip {
        time,
        map: "Maps\\M\\global.cfg".into(),
        line: s.line.clone(),
        tour: s.number.clone(),
        metres: 8000.0,
        served: 3,
        stops: 3,
        total: mark,
        marks: Marks {
            punctuality: Some(mark),
            smoothness: Some(mark),
            safety: Some(mark),
            passengers: Some(mark),
            tickets: None,
        },
        ..Default::default()
    }
}

/// Drives today's shift at `mark`, or lets a day of rest pass; the trips driven.
fn live(c: &mut Campaign, clock: &mut u64, mark: f64) -> u32 {
    if c.needs_week() {
        let w = week(c.week_dates().len());
        c.plan_week(&w).unwrap();
    }
    let mut driven = 0;
    if c.today().unwrap().shift.is_some() {
        if c.today()
            .unwrap()
            .incident
            .as_ref()
            .is_some_and(Incident::open)
        {
            c.answer(0).unwrap();
        }
        let bus = c
            .firm
            .as_ref()
            .and_then(|f| f.buses.iter().find(|b| b.fit(&c.date)))
            .map(|b| b.id.clone())
            .unwrap_or_default();
        c.go(*clock, &bus).unwrap();
        driven = c.active.as_ref().unwrap().shift.trips;
        let trips: Vec<Trip> = (0..driven)
            .map(|k| trip(c, *clock + u64::from(k), mark))
            .collect();
        assert_eq!(c.sync(&trips), driven as usize);
        assert_eq!(c.sync(&trips), 0, "a trip counts once");
        *clock += 1000;
    }
    if c.end_day().unwrap().is_none() {
        c.answer(0).unwrap();
        c.end_day().unwrap().unwrap();
    }
    driven
}

#[test]
fn dates_go_there_and_back() {
    for (date, wd) in [("1989-05-30", 1), ("2000-02-29", 1), ("2026-12-31", 3)] {
        let n = number(date).unwrap();
        assert_eq!((text(n), weekday(date)), (date.to_string(), wd));
    }
    assert_eq!(after("1999-12-31", 1), "2000-01-01");
    assert_eq!(after("1900-02-28", 1), "1900-03-01");
    for bad in ["1989-02-30", "1989-13-01", "x", "", "1989-5-3"] {
        assert_eq!(number(bad), None, "{bad}");
    }
}

#[test]
fn the_first_week_runs_to_sunday_and_begins_with_work() {
    let c = career(Difficulty::Normal, false);
    assert_eq!(c.week.len(), 6, "Tuesday to Sunday");
    assert!(c.today().unwrap().shift.is_some());
    assert_eq!(c.week.iter().filter(|d| d.shift.is_none()).count(), 2);
    let lines: BTreeSet<_> = c
        .week
        .iter()
        .filter_map(|d| d.shift.as_ref())
        .map(|s| &s.line)
        .collect();
    assert_eq!(lines.len(), 1, "a trainee stays on one line");
    let s = c.today().unwrap().shift.as_ref().unwrap();
    assert!((s.end - s.start) / 60.0 >= 24.0 && s.trips == 2, "{s:?}");
}

#[test]
fn only_trips_of_the_shift_count() {
    let mut c = career(Difficulty::Normal, false);
    c.go(100, "").unwrap();
    let ours = trip(&c, 150, 90.0);
    let other_line = Trip {
        line: "nope".into(),
        ..ours.clone()
    };
    let before = Trip {
        time: 99,
        ..ours.clone()
    };
    let other_map = Trip {
        map: "maps/N/global.cfg".into(),
        ..ours.clone()
    };
    let other_tour = Trip {
        tour: "9".into(),
        ..ours.clone()
    };
    assert_eq!(
        c.sync(&[other_line, before, other_map, other_tour, ours]),
        1
    );
}

#[test]
fn an_unfair_trip_counts_for_nothing() {
    let mut c = career(Difficulty::Normal, false);
    c.go(100, "").unwrap();
    let trips = [trip(&c, 101, 90.0), trip(&c, 102, 5.0)];
    c.sync(&trips);
    c.call_unfair(102, true).unwrap();
    let r = c.end_day().unwrap().unwrap();
    assert_eq!((r.mark, c.stats.trips), (Some(90.0), 1));
    assert!(r.reputation > 0);
}

#[test]
fn a_day_can_be_taken_back_except_in_the_hard_career() {
    for (difficulty, ok) in [(Difficulty::Normal, true), (Difficulty::Hard, false)] {
        let mut c = career(difficulty, false);
        let before = c.clone();
        live(&mut c, &mut 100, 95.0);
        assert_ne!(c.date, before.date);
        assert_eq!(c.take_back().is_ok(), ok);
        assert_eq!(c.date == before.date && c.money == before.money, ok);
    }
}

#[test]
fn a_missed_shift_costs_trust_and_no_money() {
    let mut c = career(Difficulty::Normal, false);
    let r = c.end_day().unwrap().unwrap();
    assert_eq!((c.money, r.trust, c.stats.refused), (0, -6, 1));
}

#[test]
fn a_week_without_service_is_a_week_of_rest() {
    let mut c = career(Difficulty::Normal, false);
    c.week.clear();
    let days = c.week_dates().len();
    let empty = WeekInput {
        days: vec![Vec::new(); days],
        ..Default::default()
    };
    c.plan_week(&empty).unwrap();
    assert_eq!(c.lines.len(), 6, "the lines are still known");
    for _ in 0..days {
        assert!(c.today().unwrap().shift.is_none());
        c.end_day().unwrap().unwrap();
    }
    assert!(c.needs_week());
    live(&mut c, &mut 100, 90.0);
}

/// A career at work whose day brings something, from the first of the seeds that does.
fn with_incident() -> Campaign {
    (0..60)
        .map(|seed| {
            let mut c = career_with(Difficulty::Normal, false, seed, Pack::default());
            c.stats.shifts = 1;
            c.prepare_day();
            c
        })
        .find(|c| c.today().unwrap().incident.is_some())
        .unwrap()
}

#[test]
fn an_answered_day_brings_nothing_more() {
    let mut c = with_incident();
    let today = c.date.clone();
    c.swap(&today, 0).unwrap();
    c.answer(0).unwrap();
    let before = c.clone();
    assert!(c.swap(&today, 0).is_err(), "no second one by a swap");
    assert_eq!(c, before);
    c.move_to(MAP, Pack::default()).unwrap();
    let w = week(c.week_dates().len());
    c.plan_week(&w).unwrap();
    assert!(c.today().unwrap().incident.is_none(), "nor by a move");
}

#[test]
fn the_trainee_waits_for_an_answer() {
    let mut c = career(Difficulty::Normal, false);
    (c.chapter, c.stats.shifts) = (4, 14);
    c.prepare_day();
    let today = c.date.clone();
    c.swap(&today, 0).unwrap();
    let kind = |c: &Campaign| c.today().unwrap().incident.clone().unwrap().note.kind;
    assert_eq!(kind(&c), "event.trainee");
    c.answer(0).unwrap();
    assert!(c.flags.contains("trainee") && c.flags.contains("teaching"));
}

#[test]
fn only_one_day_is_taken_back() {
    let mut c = career(Difficulty::Normal, false);
    live(&mut c, &mut 100, 90.0);
    let second = c.date.clone();
    c.end_day().unwrap().unwrap();
    c.take_back().unwrap();
    assert_eq!(c.date, second, "a day at home counts as one too");
}

#[test]
fn incidents_come_about_one_shift_in_three_and_every_answer_works() {
    let mut seen = BTreeSet::new();
    let (mut shifts, mut incidents) = (0, 0);
    for seed in 0..60 {
        for choice in 0..2 {
            let mut c = career_with(Difficulty::Normal, false, seed, Pack::default());
            c.stats.shifts = 1;
            c.chapter = 2;
            for _ in 0..12 {
                if c.needs_week() {
                    let w = week(c.week_dates().len());
                    c.plan_week(&w).unwrap();
                }
                let day = c.today().unwrap();
                shifts += u32::from(day.shift.is_some());
                if let Some(i) = day.incident.clone().filter(Incident::open) {
                    incidents += 1;
                    let choice = choice.min(i.answers.len() - 1);
                    seen.insert(i.answers[choice].id.clone());
                    assert!(c.answer(choice).unwrap().kind.ends_with(".reply"));
                }
                c.end_day().unwrap().unwrap();
            }
        }
    }
    let share = f64::from(incidents) / f64::from(shifts);
    assert!((0.25..0.42).contains(&share), "{share}");
    assert!(seen.len() >= 11, "{seen:?}");
}

#[test]
fn a_story_has_one_teller() {
    let mut c = career(Difficulty::Normal, false);
    for line in ["1", "2", "3", "4"] {
        for n in 0..60 {
            c.meet_regular(MAP, line, &["Alt".into()], n);
        }
    }
    let mut kinds: Vec<u8> = c
        .regulars
        .values()
        .flatten()
        .map(|r| r.kind)
        .filter(|k| usize::from(*k) < REGULAR_KINDS)
        .collect();
    kinds.sort();
    assert_eq!(kinds, [0, 1, 2, 3, 4, 5]);
    assert!(c.inbox.iter().any(|m| m.note.kind == "regular.0.3"));
}

#[test]
fn a_maps_own_file_is_kept_within_bounds() {
    let p = Pack::parse(
        r#"{"people": {"tutor": "Hanna"}, "regulars": ["Olga"],
            "events": [{"who": "Olga", "text": "Hello",
                        "answers": [{"text": "Hi", "money": 999999, "reputation": 99}]},
                       {"text": "no answer"}]}"#,
    )
    .unwrap();
    assert_eq!(p.events.len(), 1);
    assert_eq!(p.events[0].answers[0].money, 300);
    assert_eq!(p.events[0].answers[0].reputation, 10);
    let c = career_with(Difficulty::Normal, false, 1, p);
    assert_eq!(c.cast.tutor, "Hanna");
    assert!(Pack::parse("[").is_err());
}

fn owner() -> Campaign {
    let mut c = career(Difficulty::Normal, true);
    c.found("company", "Depot", &week(1).models).unwrap();
    c.money = 200_000;
    c
}

#[test]
fn an_office_is_paid_for_and_never_beyond_its_means() {
    let mut c = owner();
    let lot = c.firm.as_ref().unwrap().market[0].clone();
    assert!(
        c.sign(&c.firm.as_ref().unwrap().offers[0].id.clone())
            .is_err()
    );
    c.money = lot.price - 1;
    assert!(c.buy_bus(&lot.id).is_err());
    assert!(c.firm.as_ref().unwrap().buses.is_empty());
    c.money = lot.price;
    let bus = c.buy_bus(&lot.id).unwrap();
    assert_eq!(c.money, 0);
    assert!(c.buy_bus(&lot.id).is_err(), "sold");
    assert!(c.sell_bus(&bus.id).unwrap().id == bus.id && c.money < lot.price);
    assert!(c.borrow(1_000_000).is_err());
    c.borrow(5_000).unwrap();
    c.borrow(-1_000_000).unwrap();
    assert_eq!(c.firm.as_ref().unwrap().loan, 0);
}

#[test]
fn a_full_depot_takes_no_bus() {
    let mut c = owner();
    for _ in 0..DEPOT_PLACES {
        let id = c.firm.as_ref().unwrap().market[0].id.clone();
        c.buy_bus(&id).unwrap();
    }
    let id = c.firm.as_ref().unwrap().market[0].id.clone();
    assert!(c.buy_bus(&id).is_err());
    let site = c.firm.as_ref().unwrap().depots[0].id.clone();
    c.build(&site, "place", "").unwrap();
    c.buy_bus(&id).unwrap();
}

#[test]
fn a_hired_driver_brings_at_most_half_of_the_owners_trip() {
    let mut c = owner();
    let f = c.firm.as_ref().unwrap();
    let (lot, offer, who) = (
        f.market[2].id.clone(),
        f.offers[0].id.clone(),
        f.applicants[0].id.clone(),
    );
    let bus = c.buy_bus(&lot).unwrap().id;
    c.sign(&offer).unwrap();
    c.hire(&who).unwrap();
    let contract = c.firm.as_ref().unwrap().contracts[0].clone();
    c.assign(&who, &contract.id, &bus, "early").unwrap();
    for _ in 0..7 {
        if let Some(d) = c.fleet_day().filter(|d| d.trips > 0) {
            let each = (d.earned - d.spent) as f64 / f64::from(d.trips);
            let own = contract.trip_pay as f64 * OWN_TRIP * 0.95;
            assert!(each > 0.0 && each <= own / 2.0, "{each} of {own}");
        }
        c.date = after(&c.date, 1);
    }
}

#[test]
fn a_loan_is_paid_back_by_the_week() {
    let mut c = owner();
    c.borrow(12_000).unwrap();
    for _ in 0..80 {
        c.close_week().unwrap();
    }
    let loans = c.ledger.iter().filter(|e| e.kind == "loan");
    let left: i64 = loans.map(|e| e.amount).sum();
    assert_eq!((c.firm.unwrap().loan, left), (0, 0));
}

#[test]
fn debts_close_the_company_and_not_the_career() {
    let mut c = owner();
    c.stats.shifts = 40;
    c.money = -5_000;
    for _ in 0..3 {
        c.close_week();
    }
    assert!(c.firm.is_none());
    assert_eq!((c.chapter, c.money, c.stats.shifts), (3, 0, 40));
    assert!(c.can_found(), "a second try is open");
}

/// Drives a whole career as a sensible player would, and holds its pace to the one intended.
#[test]
fn a_career_keeps_its_pace() {
    let mut c = career(Difficulty::Normal, false);
    let (mut clock, mut trips) = (100, 0);
    let mut reached: BTreeMap<u8, f64> = BTreeMap::new();
    let mut first_driver = None;
    for day in 0..1500 {
        // (one shift in four is first class)
        trips += live(&mut c, &mut clock, if day % 4 == 0 { 94.0 } else { 80.0 });
        let hours = f64::from(trips) * 22.0 / 60.0;
        if c.needs_week() {
            let w = week(c.week_dates().len());
            c.plan_week(&w).unwrap();
        }
        if c.can_found() {
            c.found("company", "Depot", &week(1).models).unwrap();
        }
        if c.firm.is_some() {
            manage(&mut c);
        }
        if first_driver.is_none() && c.stats.most_staff > 0 {
            first_driver = Some(hours);
        }
        reached.entry(c.chapter).or_insert(hours);
        if !c.endings().is_empty() {
            reached.insert(7, hours);
            break;
        }
    }
    let at = |ch: u8| reached.get(&ch).copied().unwrap_or(f64::NAN);
    let pace = format!("{reached:?}, first driver {first_driver:?}, {:?}", c.stats);
    println!("{pace}");
    assert!((1.0..=4.0).contains(&at(2)), "{pace}");
    assert!((10.0..=18.0).contains(&at(4)), "{pace}");
    assert!(
        (12.0..=26.0).contains(&first_driver.unwrap_or(f64::NAN)),
        "{pace}"
    );
    assert!((25.0..=65.0).contains(&at(7)), "{pace}");
}

/// What a careful owner does each day: a reserve, repairs, then growth.
fn manage(c: &mut Campaign) {
    let f = c.firm.clone().unwrap();
    for b in &f.buses {
        if b.inspection_left(&c.date) < 3 {
            let _ = c.service_bus(&b.id, "inspect");
        }
        if b.broken || b.condition < 62.0 {
            let _ = c.service_bus(&b.id, "repair");
        }
        if b.clean < 35.0 {
            let _ = c.service_bus(&b.id, "wash");
        }
    }
    if f.buses.is_empty() && f.loan == 0 {
        let _ = c.borrow(f.credit());
    }
    let reserve = if f.buses.is_empty() { 0 } else { 2_500 };
    if (f.places() as usize) <= f.buses.len() && c.money > reserve + PLACE {
        let _ = c.build(&f.depots[0].id, "place", "");
    }
    let lot = f
        .market
        .iter()
        .filter(|l| !l.leased)
        .min_by_key(|l| l.price);
    if let Some(l) = lot.filter(|l| c.money > reserve + l.price) {
        let _ = c.buy_bus(&l.id);
    }
    let f = c.firm.clone().unwrap();
    if f.contracts.len() * 2 <= f.buses.len()
        && !f.buses.is_empty()
        && let Some(o) = f.offers.first()
    {
        let _ = c.sign(&o.id);
    }
    let f = c.firm.clone().unwrap();
    if f.staff.len() + 1 < f.buses.len() + usize::from(c.money > 1_500)
        && let Some(a) = f.applicants.first()
    {
        let _ = c.hire(&a.id);
    }
    let f = c.firm.clone().unwrap();
    if f.contracts.is_empty() {
        return;
    }
    for (k, s) in f.staff.iter().enumerate() {
        let contract = &f.contracts[k % f.contracts.len()].id;
        if let Some(b) = f.buses.get(k) {
            c.assign(&s.id, contract, &b.id, &s.wants).unwrap();
        }
        if s.morale < 40.0 {
            let _ = c.care(&s.id, "raise");
        }
    }
}

#[test]
fn a_career_file_survives_a_failed_change_and_refuses_a_newer_one() {
    let dir = std::env::temp_dir().join(format!("omsi_campaign_{}", std::process::id()));
    let p = dir.join("career.json");
    assert!(update_in(&p, |c| Ok(c.is_none())).unwrap());
    let c = career(Difficulty::Normal, false);
    update_in(&p, |s| {
        *s = Some(c.clone());
        Ok(())
    })
    .unwrap();
    let failed = update_in(&p, |s| {
        *s = None;
        anyhow::bail!("no") as Result<()>
    });
    assert!(failed.is_err());
    assert_eq!(load_from(&p).unwrap().unwrap(), c);
    set_damaged_aside(&p).unwrap();
    assert!(p.exists(), "a good file stays");
    std::fs::write(&p, r#"{"schema": 99, "date": 3}"#).unwrap();
    set_damaged_aside(&p).unwrap();
    assert!(load_from(&p).is_err(), "so does a newer one");
    std::fs::write(&p, "{").unwrap();
    set_damaged_aside(&p).unwrap();
    assert!(load_from(&p).unwrap().is_none());
    assert!(dir.join("career-damaged.json").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A company without a career behind it: two people run it from one purse, and the books say
/// who did what.
#[test]
fn a_company_is_run_by_several_people_from_its_own_purse() {
    let w = week(1);
    let mut o = Office {
        firm: Office::found("company", "Depot", "1989-05-30"),
        today: "1989-05-30".into(),
        money: 100_000,
        seed: 7,
        lines: w.lines,
        ..Default::default()
    };
    let known = Standing {
        home: MAP,
        trust: 0,
        trainee: None,
    };
    o.open_week(&w.models, &known);
    o.by = "ann".into();
    let bus = o.buy_bus(&o.firm.market[2].id.clone()).unwrap();
    o.sign(&o.firm.offers[0].id.clone()).unwrap();
    o.by = "bob".into();
    o.service_bus(&bus.id, "wash").unwrap();
    let by: Vec<&str> = o.entries.iter().map(|e| e.by.as_str()).collect();
    assert_eq!(by, ["ann", "bob"]);
    let spent: i64 = o.entries.iter().map(|e| e.amount).sum();
    assert_eq!(o.money, 100_000 + spent);
    o.money = 0;
    assert!(o.service_bus(&bus.id, "inspect").is_err());
    assert_eq!(o.entries.len(), 2, "what is refused is not in the books");
}
