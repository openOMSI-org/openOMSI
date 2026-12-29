//! The Career page's commands: `career_get`, `career_new` and `career_do`, whose `op` names
//! what is done. Each answers the whole career as it stands then.

use super::{Answer, arg, err, plate_seed};
use anyhow::{Result, bail};
use omsi_launcher_lib::campaign::{self, Campaign};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub(crate) fn dispatch(cmd: &str, args: &Value) -> Option<Answer> {
    Some(match cmd {
        "career_get" => get(),
        "career_new" => new(args),
        "career_do" => act(args),
        _ => return None,
    })
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_secs())
        .unwrap_or(0)
}

/// The career as it stands, with the trips driven since the last look; null without one.
fn get() -> Answer {
    campaign::update(|c| {
        let Some(c) = c else { return Ok(Value::Null) };
        sync(c);
        shown(c)
    })
    .map_err(err)
}

/// The career for the page, without what only the file needs.
fn shown(c: &Campaign) -> Result<Value> {
    let mut v = serde_json::to_value(c.view())?;
    if let Some(career) = v["career"].as_object_mut() {
        career.remove("morning");
        career.remove("pack");
    }
    Ok(v)
}

fn sync(c: &mut Campaign) {
    if let Some(a) = &c.active {
        let trips = campaign::marked_trips(a.started);
        c.sync(&trips);
    }
}

fn new(args: &Value) -> Answer {
    let map = arg::<String>(args, "map")?;
    let n = campaign::NewCareer {
        id: omsi_company::new_id(),
        seed: plate_seed(),
        now: now(),
        player: campaign::Person {
            id: omsi_company::new_id(),
            name: arg::<Option<String>>(args, "name")?.unwrap_or_default(),
        },
        pack: campaign::pack_of(&map),
        map,
        date: arg(args, "date")?,
        difficulty: arg(args, "difficulty")?,
        minutes: arg(args, "minutes")?,
        owner: arg::<Option<bool>>(args, "owner")?.unwrap_or(false),
    };
    let mut c = Campaign::start(n).map_err(err)?;
    c.plan_week(&campaign::week_input(&c).map_err(err)?)
        .map_err(err)?;
    let view = shown(&c).map_err(err)?;
    campaign::update(|old| {
        campaign::keep_old()?;
        *old = Some(c);
        Ok(())
    })
    .map_err(err)?;
    Ok(view)
}

fn act(args: &Value) -> Answer {
    let op = arg::<String>(args, "op")?;
    if op == "abandon" {
        campaign::update(|c| {
            campaign::keep_old()?;
            *c = None;
            Ok(())
        })
        .map_err(err)?;
        return Ok(Value::Null);
    }
    campaign::update(|c| {
        let Some(c) = c else {
            bail!("There is no career yet");
        };
        let result = one(c, &op, args)?;
        let mut v = shown(c)?;
        v["result"] = result;
        Ok(v)
    })
    .map_err(err)
}

fn one(c: &mut Campaign, op: &str, args: &Value) -> Result<Value> {
    let text = |k: &str| get_or::<String>(args, k);
    let done = Ok(Value::Null);
    match op {
        "plan" => {
            if c.needs_week() {
                c.plan_week(&campaign::week_input(c)?)?;
            }
            done
        }
        "go" => c.go(now(), &text("bus")).and(done),
        "stand_down" => {
            sync(c);
            c.stand_down().and(done)
        }
        "end_day" => {
            sync(c);
            Ok(json!(c.end_day()?))
        }
        "answer" => Ok(json!(c.answer(get_or(args, "choice"))?)),
        "unfair" => c
            .call_unfair(get_or(args, "time"), get_or(args, "on"))
            .and(done),
        "swap" => c.swap(&text("date"), get_or(args, "choice")).and(done),
        "line" => c.choose_line(&text("line")).and(done),
        "minutes" => {
            c.set_minutes(get_or(args, "minutes"));
            done
        }
        "move" => {
            let map = text("map");
            c.move_to(&map, campaign::pack_of(&map))?;
            c.plan_week(&campaign::week_input(c)?)?;
            done
        }
        "favourite" => {
            c.favourite_bus = text("bus");
            done
        }
        "take_back" => c.take_back().and(done),
        "finish" => c.finish(&text("ending")).and(done),
        "read" => {
            c.read_mail();
            done
        }
        _ => office(c, op, args),
    }
}

fn office(c: &mut Campaign, op: &str, args: &Value) -> Result<Value> {
    let text = |k: &str| get_or::<String>(args, k);
    let id = text("id");
    let done = Ok(Value::Null);
    match op {
        "found" => {
            if !c.can_found() {
                bail!("A company of your own comes with the fourth chapter");
            }
            let models = campaign::models();
            let company = campaign::company_for(&id, &text("name"), &text("color"))?;
            c.found(&company.id, &text("depot"), &models).and(done)
        }
        "buy" => {
            let bus = c.buy_bus(&id)?;
            let parked = campaign::park(c, &bus, &text("paint"), plate_seed())?;
            c.link_bus(&bus.id, &parked);
            done
        }
        "sell" => {
            let company = c.firm.as_ref().map(|f| f.company.clone());
            let bus = c.sell_bus(&id)?;
            campaign::unpark(&company.unwrap_or_default(), &bus).and(done)
        }
        "service" => {
            let what = text("what");
            let bus = c.service_bus(&id, &what)?;
            campaign::service(&bus, &what).and(done)
        }
        "hire" => c.hire(&id).and(done),
        "dismiss" => c.dismiss(&id).and(done),
        "assign" => c
            .assign(&id, &text("contract"), &text("bus"), &text("hours"))
            .and(done),
        "care" => c.care(&id, &text("what")).and(done),
        "sign" => c.sign(&id).and(done),
        "give_up" => c.give_up(&id).and(done),
        "bid" => c.bid(&id, &text("bid")).and(done),
        "borrow" => c.borrow(get_or(args, "amount")).and(done),
        "build" => c.build(&id, &text("what"), &text("name")).and(done),
        _ => bail!("unknown career command {op}"),
    }
}

fn get_or<T: DeserializeOwned + Default>(args: &Value, key: &str) -> T {
    args.get(key)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
