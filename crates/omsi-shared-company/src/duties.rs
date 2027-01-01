//! What a member drives for their company: the trips of the timetable on this computer, the duty
//! they are on, and what the game counted when it is over.

use super::*;
use omsi_launcher_lib::campaign::{self, BusRecord, Driven, Duty, Firm, Shift};
use omsi_launcher_lib::depot::{self, DepotBus};

const ON_DUTY: &str = "shared-duty.json";
const SHIFTS_MAX: usize = 300;
const MODELS_SENT: usize = 100;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct OnDuty {
    company: String,
    duty: String,
    started: u64,
    shift: Shift,
    /// The company's bus, in the player's own depot meanwhile; empty for one of theirs.
    lent: String,
}

fn now() -> u64 {
    now_ms() / 1000
}

/// The day at the company, which is the service's.
pub(super) fn today() -> String {
    campaign::text((now() / 86_400) as i64)
}

/// What a page needs to show a company and its members do not have to be told.
pub(super) fn add_facts(told: &mut Value) {
    if told["company"].is_object() {
        let firm = Deserialize::deserialize(&told["company"]["firm"]).unwrap_or_default();
        told["prices"] = json!(campaign::Prices::of(Some(&firm)));
        told["today"] = json!(today());
    }
}

fn on_duty(dir: &Path) -> Result<Option<OnDuty>, String> {
    stored(&dir.join(ON_DUTY))
}

const DEPOT: &str = "depot.json";

/// Whether a path a member named stays in the game's folder.
pub(super) fn inside(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let mut parts = Path::new(&path).components();
    parts.all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// The company's bus among the player's own, so that the game gives it its wear and keeps it.
fn borrow(dir: &Path, told: &Value, d: &Duty) -> Result<String, String> {
    let company = &told["company"];
    let firm: Firm = serde_json::from_value(company["firm"].clone()).map_err(err)?;
    let Some(bus) = firm.buses.into_iter().find(|b| b.id == d.bus) else {
        return Err("This bus is not there any more".into());
    };
    let record = company["records"][&bus.id].clone();
    let record: BusRecord = serde_json::from_value(record).unwrap_or_default();
    if !inside(&bus.model.bus) {
        return Err("This bus is not there any more".into());
    }
    let mut lent = DepotBus {
        id: format!("{}-{}", told["id"].as_str().unwrap_or_default(), d.id),
        name: bus.model.name,
        bus: bus.model.bus,
        paint: record.paint,
        plate: record.plate,
        number: record.number,
        group: company["name"].as_str().unwrap_or_default().into(),
        // (a member sent it: nothing but wear reaches the bus's scripts)
        wear: (record.wear.into_iter())
            .filter(|(n, v)| depot::is_kept(n) && depot::keeps(n, *v))
            .collect(),
        ..Default::default()
    };
    for work in &record.works {
        lent.service(work);
    }
    let id = lent.id.clone();
    depot::update_in(&dir.join(DEPOT), |own| {
        if own.get(&id).is_none() {
            own.buses.push(lent);
        }
        Ok(())
    })
    .map_err(err)?;
    Ok(id)
}

fn off_duty(dir: &Path) -> Result<(), String> {
    if let Some(d) = on_duty(dir)?.filter(|d| !d.lent.is_empty()) {
        let back = |own: &mut depot::Depot| {
            own.remove(&d.lent);
            Ok(())
        };
        depot::update_in(&dir.join(DEPOT), back).map_err(err)?;
    }
    match std::fs::remove_file(dir.join(ON_DUTY)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(err(e)),
        _ => Ok(()),
    }
}

/// The trips that count, and the first one still to drive (from 0).
fn driven(d: &OnDuty) -> (Vec<Driven>, usize) {
    let trips = campaign::marked_trips(d.started);
    let own = d.shift.driven(d.started, &trips);
    let places = d.shift.places(own.iter().map(|t| t.number));
    let next = (0..).find(|k| !places.contains(&Some(*k))).unwrap_or(0);
    let own = own.into_iter().zip(&places).filter(|(_, k)| k.is_some());
    let trips = own
        .map(|(t, _)| Driven {
            time: t.time,
            terminus: t.terminus.clone(),
            number: t.number,
            metres: t.metres,
            served: t.served,
            stops: t.stops,
            total: t.total,
            marks: t.marks,
            ..Default::default()
        })
        .collect();
    (trips, next)
}

/// The shifts of about `minutes` the timetable has on a line, for the board.
pub(super) fn shifts(args: &Value) -> Answer {
    let line: String = arg(args, "line")?;
    let of = |map: String, date: String| {
        campaign::shifts_on(&map, &date, &line, arg(args, "minutes").unwrap_or(60))
    };
    let mut all = of(arg(args, "map")?, arg(args, "date")?).map_err(err)?;
    all.sort_by(|a, b| a.start.total_cmp(&b.start));
    all.truncate(SHIFTS_MAX);
    for s in &mut all {
        s.stops.clear();
    }
    Ok(json!(all))
}

impl Player<'_> {
    /// The duty driven on this computer and how many of its trips are done; null without one.
    pub(super) fn on_duty(&self) -> Answer {
        Ok(match on_duty(self.dir)? {
            Some(d) => {
                json!({ "company": d.company, "duty": d.duty, "driven": driven(&d).0.len() })
            }
            None => Value::Null,
        })
    }

    pub(super) fn open_week(&self, id: &str, map: &str) -> Answer {
        let lines = campaign::week_lines(map, &today()).map_err(err)?;
        let mut models = campaign::models();
        // (a big collection: some of everything, not the first makers of the alphabet)
        let step = models.len().div_ceil(MODELS_SENT).max(1);
        models = models.into_iter().step_by(step).collect();
        let act = json!({ "do": "open_week", "home": map, "lines": lines, "models": models });
        self.ask(id, Some(act))
    }

    /// `bus` is the company's one to take, empty for one of the player's. Also says the day to
    /// drive on, how many trips are done already and which bus of the depot it is driven with.
    pub(super) fn start_duty(&self, id: &str, duty: &str, bus: &str) -> Answer {
        let other = |d: &OnDuty| d.duty != duty || d.company != id;
        if let Some(d) = on_duty(self.dir)?.filter(other) {
            // (it may have been left or taken back on another device)
            let _ = self.ask(&d.company, None);
            if on_duty(self.dir)?.is_some_and(|d| other(&d)) {
                return Err("End the shift you are driving first".into());
            }
        }
        let mut told = self.ask(
            id,
            Some(json!({ "do": "start_duty", "duty": duty, "bus": bus })),
        )?;
        let board: Vec<Duty> =
            serde_json::from_value(told["company"]["board"].clone()).map_err(err)?;
        let Some(d) = board.into_iter().find(|d| d.id == duty) else {
            return Err("This trip is not there any more".into());
        };
        // (back into the game after a break: what was driven before counts)
        let lent = if d.bus.is_empty() {
            String::new()
        } else {
            borrow(self.dir, &told, &d)?
        };
        let kept = match on_duty(self.dir)? {
            Some(kept) => kept,
            None => {
                let new = OnDuty {
                    lent,
                    company: id.into(),
                    duty: d.id,
                    started: now(),
                    shift: d.shift,
                };
                save(&self.dir.join(ON_DUTY), &new)?;
                new
            }
        };
        told["drive_on"] = json!(campaign::game_date(&kept.shift.map, &d.date).unwrap_or(d.date));
        let (trips, next) = driven(&kept);
        (told["driven"], told["next"]) = (json!(trips.len()), json!(next));
        told["lent"] = json!(kept.lent);
        Ok(told)
    }

    pub(super) fn end_duty(&self) -> Answer {
        let Some(d) = on_duty(self.dir)? else {
            return Err("This trip is not there any more".into());
        };
        let (trips, _) = driven(&d);
        if trips.is_empty() {
            return Err("No trip was driven".into());
        }
        let own = depot::load_from(&self.dir.join(DEPOT)).map_err(err)?;
        let wear = own.get(&d.lent).map(|b| &b.wear[..]).unwrap_or_default();
        let act = json!({ "do": "end_duty", "duty": d.duty, "trips": trips, "wear": wear });
        self.ask(&d.company, Some(act))
    }

    /// A duty that is over, taken back or gone with its company is not driven here any more.
    pub(super) fn check_duty(&self, id: &str, told: &Value) -> Result<(), String> {
        let Some(d) = on_duty(self.dir)?.filter(|d| d.company == id) else {
            return Ok(());
        };
        // (an answer from before the start says "reserved")
        let open = |x: &Value| {
            x["id"] == json!(d.duty) && matches!(x["state"].as_str(), Some("reserved" | "driving"))
        };
        let over = match told["company"]["board"].as_array() {
            Some(board) => !board.iter().any(open),
            // (no company and no refusal: the player has left it)
            None => told["gone"] == true || !told["error"].is_string(),
        };
        if over { off_duty(self.dir) } else { Ok(()) }
    }
}
