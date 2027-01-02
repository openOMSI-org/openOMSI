//! The career (`~/.openomsi/career.json`): what it reads from the timetables and the logbook,
//! and what its company changes in the depot and in the companies. Its rules are
//! `omsi-campaign`.

use crate::{LineInfo, TourInfo, TripInfo, company, depot};
use anyhow::{Context, Result, ensure};
pub use omsi_campaign::*;
use std::path::{Path, PathBuf};

/// The file a map's author can put beside its `global.cfg`.
const PACK_FILE: &str = "openomsi-career.json";
const PACK_BYTES: u64 = 512 * 1024;

pub fn path() -> PathBuf {
    crate::data_dir().join("career.json")
}

pub fn update<R>(f: impl FnOnce(&mut Option<Campaign>) -> Result<R>) -> Result<R> {
    update_in(&path(), f)
}

pub fn load() -> Result<Option<Campaign>> {
    load_from(&path())
}

/// Put the career `old` of the file aside before another one, or none, takes its place.
pub fn keep_old(old: &Option<Campaign>) -> Result<()> {
    keep_beside(&path(), old)
}

fn keep_beside(from: &Path, old: &Option<Campaign>) -> Result<()> {
    if old.is_some() {
        let to = from.with_file_name("career-previous.json");
        std::fs::copy(from, &to).with_context(|| format!("writing {}", to.display()))?;
    }
    Ok(())
}

/// What the map brings to its careers; nothing when its file is missing or cannot be read.
pub fn pack_of(map: &str) -> Pack {
    let read = || -> Result<Option<Pack>> {
        let global = crate::resolve_content(map)?;
        let file = global.with_file_name(PACK_FILE);
        if !file.is_file() {
            return Ok(None);
        }
        ensure!(
            std::fs::metadata(&file)?.len() <= PACK_BYTES,
            "{} is too big",
            file.display()
        );
        Pack::parse(&std::fs::read_to_string(&file)?).map(Some)
    };
    match read() {
        Ok(p) => p.unwrap_or_default(),
        Err(e) => {
            eprintln!("the career file of {map}: {e:#}");
            Pack::default()
        }
    }
}

/// The trips the game marked in the last sessions, as the career counts them.
pub fn marked_trips(since: u64) -> Vec<Trip> {
    crate::logbook::trips_of(&crate::sessions())
        .into_iter()
        .filter(|t| t.time >= since)
        .map(|t| Trip {
            time: t.time,
            map: t.map,
            line: t.line,
            tour: t.tour,
            terminus: t.terminus,
            number: t.number,
            metres: t.metres,
            served: t.served,
            stops: t.stops,
            total: t.total,
            marks: Marks {
                punctuality: t.parts.punctuality,
                smoothness: t.parts.smoothness,
                safety: t.parts.safety,
                passengers: t.parts.passengers,
                tickets: t.parts.tickets,
            },
        })
        .collect()
}

fn in_service(t: &TripInfo) -> bool {
    !t.line.trim().is_empty() && t.stops.len() > 1 && t.arrival > t.departure
}

/// Whether the tour sets out on `date`, not only the day before with trips past midnight.
fn sets_out(t: &TourInfo, date: &str) -> bool {
    t.runs && t.next_run.as_deref() == Some(date)
}

fn tours_of(map: &str, date: &str, lines: &[LineInfo]) -> Vec<Tour> {
    lines
        .iter()
        .filter(|l| l.user_allowed)
        .flat_map(|l| l.tours.iter().map(move |t| (l, t)))
        .filter(|(_, t)| sets_out(t, date))
        .map(|(l, t)| Tour {
            map: map.into(),
            line: l.name.clone(),
            id: t.id.clone(),
            number: t.number.clone(),
            trips: t
                .trips
                .iter()
                .map(|x| TourTrip {
                    index: x.index,
                    service: in_service(x),
                    from: x.from.clone(),
                    to: x.terminus.clone(),
                    start: x.departure,
                    end: x.arrival,
                    km: x.km,
                    stops: (x.stops.iter().filter(|s| !s.passed))
                        .map(|s| s.name.clone())
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

fn facts_of(map: &str, date: &str, lines: &[LineInfo]) -> Vec<LineFact> {
    lines
        .iter()
        .filter(|l| l.user_allowed)
        .filter_map(|l| {
            let trips: Vec<&TripInfo> = l
                .tours
                .iter()
                .filter(|t| sets_out(t, date))
                .flat_map(|t| &t.trips)
                .filter(|t| in_service(t))
                .collect();
            let n = trips.len() as f64;
            (!trips.is_empty()).then(|| LineFact {
                map: map.into(),
                line: l.name.clone(),
                ends: l.termini.clone(),
                trips_day: trips.len() as u32,
                km: trips.iter().map(|t| t.km).sum::<f64>() / n,
                minutes: trips.iter().map(|t| t.arrival - t.departure).sum::<f64>() / n / 60.0,
            })
        })
        .collect()
}

// shortcut: told by the bus's name, which only sets its price; read the model when it matters
fn model_of(v: crate::VehicleInfo) -> Model {
    let name = v.name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    Model {
        electric: v.transport.iter().any(|t| t == "trolleybus")
            || has(&["electric", "ecitaro", "e-bus", "elektro"]),
        articulated: has(&["gelenk", "articul", " gn", " ng", "18m", "18 m", "citaro g"]),
        bus: v.file,
        name: v.name,
        ..Default::default()
    }
}

/// What a bus's author says about who made it and where it is found, with the bus.
pub fn with_author(mut m: Model) -> Model {
    let file = crate::resolve_content(&m.bus).ok();
    let folder = file.as_deref().and_then(Path::parent);
    if let Some(said) = folder.and_then(omsi_cfg::share_permission::in_folder) {
        (m.maker, m.link) = (said.author, said.link);
    }
    m
}

pub fn models() -> Vec<Model> {
    crate::list_vehicles()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| {
            v.transport.is_empty() || v.transport.iter().any(|t| t == "bus" || t == "trolleybus")
        })
        .map(model_of)
        .collect()
}

/// The lines of a map in the week from `today`, each on its busiest day.
pub fn week_lines(map: &str, today: &str) -> Result<Vec<LineFact>> {
    let mut all = Vec::new();
    for k in 0..7 {
        let date = game_date(map, &after(today, k))?;
        busiest(
            &mut all,
            facts_of(map, &date, &crate::list_lines(map, &date)?),
        );
    }
    ensure!(
        !all.is_empty(),
        "This map has no timetable to make a career on"
    );
    Ok(all)
}

fn busiest(all: &mut Vec<LineFact>, day: Vec<LineFact>) {
    for f in day {
        match all.iter_mut().find(|x| x.line == f.line) {
            Some(x) if x.trips_day >= f.trips_day => {}
            Some(x) => *x = f,
            None => all.push(f),
        }
    }
}

/// The day a map is driven on when it is `date` for the company: that day in a year the map has.
pub fn game_date(map: &str, date: &str) -> Result<String> {
    let global = omsi_map::GlobalCfg::load(&crate::resolve_content(map)?)?;
    Ok(crate::fit_date_to_years(date, crate::year_span_of(&global)))
}

/// The shifts of about `minutes` on a line of a map that day.
pub fn shifts_on(map: &str, date: &str, line: &str, minutes: u32) -> Result<Vec<Shift>> {
    let date = &game_date(map, date)?;
    let key = line_key(map, line);
    Ok(tours_of(map, date, &crate::list_lines(map, date)?)
        .iter()
        .filter(|t| line_key(map, &t.line) == key)
        .flat_map(|t| cuts(t, minutes))
        .collect())
}

/// The timetables of the days `c` has to plan, and for the one who runs a network the lines of
/// two more maps.
pub fn week_input(c: &Campaign) -> Result<WeekInput> {
    let mut w = WeekInput::default();
    let mut any = false;
    for date in c.week_dates() {
        let lines = crate::list_lines(&c.map, &date)?;
        let own = lines.iter().filter(|l| l.user_allowed);
        any |= own
            .flat_map(|l| &l.tours)
            .flat_map(|t| &t.trips)
            .any(in_service);
        busiest(&mut w.lines, facts_of(&c.map, &date, &lines));
        w.days.push(tours_of(&c.map, &date, &lines));
    }
    ensure!(any, "This map has no timetable to make a career on");
    if c.firm.is_some() {
        w.models = models();
    }
    if c.chapter >= 6 {
        let others = crate::list_maps()?;
        w.lines.extend(
            others
                .iter()
                .filter(|m| m.file != c.map)
                .filter_map(|m| Some((m, crate::list_lines(&m.file, &c.date).ok()?)))
                .map(|(m, lines)| facts_of(&m.file, &c.date, &lines))
                .filter(|f| !f.is_empty())
                .take(2)
                .flatten(),
        );
    }
    Ok(w)
}

/// The company a career founds: one of `companies.json`, or a new one of this name.
pub fn company_for(id: &str, name: &str, color: &str) -> Result<company::Company> {
    company::update(|s| {
        let id = if s.get(id).is_some() {
            id.to_string()
        } else {
            s.create(name)?
        };
        let c = s
            .get_mut(&id)
            .context("This company is not there any more")?;
        if !color.is_empty() {
            c.apply(&serde_json::json!({ "color": color }))?;
        }
        Ok(c.clone())
    })
}

/// The first fleet number neither the company nor the depot has.
fn free_number(fleet: &[company::FleetEntry], depot: &[depot::DepotBus]) -> String {
    let taken =
        |n: &str| fleet.iter().any(|f| f.number == n) || depot.iter().any(|b| b.number == n);
    (1..)
        .map(|n: u32| n.to_string())
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// Put a bus the career bought into the depot, with the kilometres it was sold with, and into
/// the company's fleet; the ids it has there.
pub fn park(c: &Campaign, bus: &Bus, paint: &str, seed: u64) -> Result<(String, String)> {
    let firm = c.firm.as_ref().context("There is no company yet")?;
    let site = firm.depots.iter().find(|s| s.id == bus.site);
    let group = site.map(|s| s.name.clone()).unwrap_or_default();
    let companies = company::load()?;
    let fleet = companies.get(&firm.company).map(|c| c.fleet.clone());
    let (id, number) = depot::update(|d| {
        let number = free_number(&fleet.unwrap_or_default(), &d.buses);
        d.add_group(&group);
        let plate = d.new_plate(seed);
        let id = d.add(depot::DepotBus {
            name: format!("{} {number}", bus.model.name),
            bus: bus.model.bus.clone(),
            paint: paint.into(),
            plate,
            number: number.clone(),
            group,
            wear: vec![("kmcounter_km".into(), bus.km as f32)],
            ..Default::default()
        });
        Ok((id, number))
    })?;
    let entry = company::update(|s| match s.get_mut(&firm.company) {
        Some(c) => add_to_fleet(c, bus, paint, &number),
        None => Ok(String::new()),
    });
    // (the career goes on without it: the bus is bought and stands in the depot)
    let entry = entry.unwrap_or_else(|e| {
        eprintln!("the company's fleet: {e:#}");
        String::new()
    });
    Ok((id, entry))
}

/// The id of the new entry.
fn add_to_fleet(c: &mut company::Company, bus: &Bus, paint: &str, number: &str) -> Result<String> {
    let mut fleet = c.fleet.clone();
    fleet.push(company::FleetEntry {
        id: String::new(),
        bus: bus.model.bus.clone(),
        paint: paint.into(),
        number: number.into(),
        name: bus
            .model
            .name
            .chars()
            .take(omsi_company::NAME_MAX)
            .collect(),
    });
    c.apply(&serde_json::json!({ "fleet": fleet }))?;
    Ok(c.fleet.last().map(|f| f.id.clone()).unwrap_or_default())
}

/// Take a sold bus out of the depot and out of the company's fleet.
pub fn unpark(company_id: &str, bus: &Bus) -> Result<()> {
    depot::update(|d| {
        d.remove(&bus.depot_bus);
        Ok(())
    })?;
    if bus.fleet_entry.is_empty() {
        return Ok(());
    }
    company::update(|s| {
        if let Some(c) = s.get_mut(company_id) {
            c.fleet.retain(|f| f.id != bus.fleet_entry);
        }
        Ok(())
    })
}

pub fn service(bus: &Bus, what: &str) -> Result<()> {
    depot::update(|d| {
        if let Some(b) = d.get_mut(&bus.depot_bus) {
            b.service(if what == "inspect" { "refuel" } else { what });
        }
        Ok(())
    })
}

/// What the signs of the player's depot say: the company of their career, else the one they
/// changed last, else openOMSI.
pub fn company_name() -> String {
    let firm = load().ok().flatten().and_then(|c| c.firm);
    let all = company::load().map(|s| s.companies).unwrap_or_default();
    sign_name(firm.map(|f| f.company).as_deref(), &all)
}

fn sign_name(career: Option<&str>, all: &[company::Company]) -> String {
    let named = || all.iter().filter(|c| !c.name.trim().is_empty());
    // (`rev`: of two of the same time the first counts)
    (named().find(|c| Some(c.id.as_str()) == career))
        .or_else(|| named().rev().max_by_key(|c| c.updated))
        .map_or_else(|| "openOMSI".into(), |c| c.name.clone())
}

/// The depot's buses to show, the last driven first, each with whether it is out of order;
/// `here`: the ids of those in the world already.
pub fn depot_fleet(here: &[&str]) -> Vec<(depot::DepotBus, bool)> {
    let career = load().ok().flatten().and_then(|c| c.firm);
    let broken: Vec<String> = (career.iter().flat_map(|f| &f.buses))
        .filter(|b| b.broken)
        .map(|b| b.depot_bus.clone())
        .collect();
    let mut buses = depot::load().map(|d| d.buses).unwrap_or_default();
    buses.retain(|b| !here.contains(&b.id.as_str()));
    buses.sort_by_key(|b| std::cmp::Reverse(b.last_used.max(b.added)));
    (buses.into_iter())
        .map(|b| {
            let out = broken.contains(&b.id) || !b.faults().is_empty();
            (b, out)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip(index: usize, line: &str, stops: usize) -> TripInfo {
        TripInfo {
            name: String::new(),
            index,
            line: line.into(),
            from: "A".into(),
            terminus: "B".into(),
            departure: 100.0 * index as f64,
            arrival: 100.0 * index as f64 + 60.0,
            stops: (0..stops)
                .map(|_| crate::StopInfo {
                    name: "A".into(),
                    arr: 0.0,
                    dep: 0.0,
                    after: 0.0,
                    passed: false,
                })
                .collect(),
            calls: stops,
            km: 5.0,
        }
    }

    #[test]
    fn a_bought_bus_never_takes_the_place_of_the_players_own() {
        let bus = |name: &str| Bus {
            model: Model {
                bus: "Vehicles/A/A.bus".into(),
                name: name.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut c = company::Company::new("Havel Bus").unwrap();
        let own = add_to_fleet(&mut c, &bus("Mine"), "", "1").unwrap();
        let number = free_number(&c.fleet, &[]);
        assert_eq!(number, "2");
        let long = "A very long name of a bus, longer than a company lets one be";
        let bought = add_to_fleet(&mut c, &bus(long), "", &number).unwrap();
        assert_ne!(own, bought);
        assert_eq!(free_number(&c.fleet, &[]), "3");
        c.fleet.retain(|f| f.id != bought);
        assert_eq!((c.fleet.len(), c.fleet[0].id.as_str()), (1, own.as_str()));
        assert_eq!(free_number(&c.fleet, &[]), "2", "free again");
    }

    #[test]
    fn the_depots_signs_name_the_players_own_company() {
        let firm = |id: &str, name: &str, updated| company::Company {
            id: id.into(),
            name: name.into(),
            updated,
            ..Default::default()
        };
        let all = [
            firm("a", "Älvdal Buss", 5),
            firm("b", "Havel Bus", 9),
            firm("c", " ", 20),
        ];
        assert_eq!(sign_name(Some("a"), &all), "Älvdal Buss", "the career's");
        assert_eq!(sign_name(None, &all), "Havel Bus", "changed last");
        assert_eq!(sign_name(Some("gone"), &all[..1]), "Älvdal Buss");
        let same = [firm("a", "First", 0), firm("b", "Second", 0)];
        assert_eq!(sign_name(None, &same), "First");
        assert_eq!(sign_name(None, &all[2..]), "openOMSI", "none with a name");
    }

    #[test]
    fn beginning_again_keeps_the_career_that_was_ended() {
        let dir = std::env::temp_dir().join(format!("omsi_keep_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("career.json");
        std::fs::write(&file, "the old one").unwrap();
        keep_beside(&file, &Some(Campaign::default())).unwrap();
        std::fs::write(&file, "null").unwrap();
        keep_beside(&file, &None).unwrap();
        let kept = std::fs::read_to_string(dir.join("career-previous.json")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(kept, "the old one");
    }

    #[test]
    fn a_line_is_told_by_the_trips_that_run_with_passengers() {
        const TODAY: &str = "1989-05-30";
        let tour = |day: &str, from_yesterday| TourInfo {
            prep_previous: true,
            from_yesterday,
            id: "1".into(),
            number: "1".into(),
            ai_group: String::new(),
            first: 0.0,
            last: 0.0,
            days: String::new(),
            runs: day == TODAY || from_yesterday,
            next_run: Some(day.into()),
            trips: vec![trip(1, "", 2), trip(2, "5", 2), trip(3, "5", 2)],
        };
        let lines = [
            LineInfo {
                name: "5".into(),
                user_allowed: true,
                termini: vec![],
                tours: vec![
                    tour(TODAY, true),
                    tour("1989-06-03", false),
                    tour("1989-06-03", true),
                ],
            },
            LineInfo {
                name: "tram".into(),
                user_allowed: false,
                termini: vec![],
                tours: vec![tour(TODAY, false)],
            },
        ];
        let tours = tours_of("m", TODAY, &lines);
        assert_eq!(tours.len(), 1);
        let service: Vec<bool> = tours[0].trips.iter().map(|t| t.service).collect();
        assert_eq!(service, [false, true, true]);
        let facts = facts_of("m", TODAY, &lines);
        assert_eq!((facts.len(), facts[0].km), (1, 5.0));
    }

    #[test]
    fn a_tour_names_only_the_stops_its_bus_serves() {
        let mut t = trip(1, "5", 3);
        t.stops[1].name = "Driven by".into();
        t.stops[1].passed = true;
        let line = LineInfo {
            name: "5".into(),
            user_allowed: true,
            termini: vec![],
            tours: vec![TourInfo {
                prep_previous: false,
                from_yesterday: false,
                id: "1".into(),
                number: "1".into(),
                ai_group: String::new(),
                first: 0.0,
                last: 0.0,
                days: String::new(),
                runs: true,
                next_run: Some("1989-05-30".into()),
                trips: vec![t],
            }],
        };
        let tours = tours_of("m", "1989-05-30", &[line]);
        assert_eq!(tours[0].trips[0].stops, ["A", "A"]);
    }

    #[test]
    fn a_shift_goes_over_the_duty_chosen() {
        let chosen = crate::Duty {
            bus: "Vehicles/x.bus".into(),
            time: "09:00".into(),
            traffic: Some(12),
            tour: Some("1".into()),
            ..Default::default()
        };
        let own = serde_json::json!({"tour": "3", "time": "07:55", "own_clock": true});
        let d = chosen.with(&own).unwrap();
        assert_eq!((d.bus.as_str(), d.traffic), ("Vehicles/x.bus", Some(12)));
        assert_eq!((d.tour.as_deref(), d.own_clock), (Some("3"), true));
    }
}
