//! The launcher's page for the optional AI: what is set, which models there are and fit this
//! computer, their downloads, the key of an online service, and a test of the connection.

use crate::{Answer, arg, err};
use omsi_ai::config::{Config, Source};
use omsi_ai::download::{Downloads, Item, Progress, State};
use omsi_ai::hardware::{Machine, fit, needed};
use omsi_ai::provider::{Kind, Request, account, external, from_config};
use omsi_ai::{AiError, catalogue, schema, secret};
use omsi_launcher_lib::auto_setup;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ENGINE: &str = "engine";
const LOCAL: bool = cfg!(not(any(target_os = "android", target_os = "ios")));

pub(super) fn answer(what: &str, args: &Value) -> Answer {
    match what {
        "state" => Ok(state()),
        "save" => save(arg(args, "config")?),
        "key_save" => key_save(&arg::<String>(args, "key")?),
        "key_clear" => key_clear(),
        "models" => models(),
        "test" => test(arg(args, "passengers")?),
        "download" => download(&arg::<String>(args, "id")?),
        "pause" => {
            Downloads::shared().pause(&arg::<String>(args, "id")?);
            Ok(Value::Null)
        }
        "remove" => remove(&arg::<String>(args, "id")?),
        other => Err(format!("unknown command llm_{other}")),
    }
}

fn state() -> Value {
    let config = Config::load();
    let known = auto_setup::computer().unwrap_or_default();
    let vram = known.vram_mb.unwrap_or(0) * 1024 * 1024;
    let machine = Machine::here(known.gpu.unwrap_or_default(), vram);
    let chosen = &config.external;
    let place = account(chosen.provider, chosen.address())
        .ok()
        .and_then(|a| secret::place(&a));
    let services: Vec<Value> = (Kind::ALL.iter())
        .map(|k| {
            json!({
                "id": k.id(),
                "name": k.name(),
                "endpoint": k.default_endpoint(),
                "needs_key": k.needs_key(),
            })
        })
        .collect();
    json!({
        "measured": vram > 0,
        "machine": machine,
        "key": place,
        "services": services,
        "local": local(&config, &machine),
        "config": config,
    })
}

fn local(config: &Config, machine: &Machine) -> Value {
    let Some(build) = catalogue::build().filter(|_| LOCAL) else {
        return Value::Null;
    };
    let list = catalogue::get();
    let about =
        |size: u64| json!({"memory": needed(size), "fit": fit(size, machine, config.local.gpu)});
    let models: Vec<Value> = (list.models.iter())
        .map(|m| {
            let mut out = about(m.size);
            out["id"] = json!(m.id);
            out["name"] = json!(format!("{} {}", m.name, m.quantisation));
            out["licence"] = json!(m.licence);
            out["publisher"] = json!(m.publisher);
            out["size"] = json!(m.size);
            out["tier"] = json!(m.tier);
            out["progress"] = json!(progress(&m.id, catalogue::model_item(m)));
            out
        })
        .collect();
    let own: Vec<Value> = (catalogue::own_models().into_iter())
        .map(|(id, size)| {
            let mut out = about(size);
            out["name"] = json!(id.trim_start_matches("file:"));
            out["id"] = json!(id);
            out["size"] = json!(size);
            out
        })
        .collect();
    json!({
        "models": models,
        "own": own,
        "folder": catalogue::models_folder(),
        "engine": {
            "version": list.engine.version,
            "licence": list.engine.licence,
            "size": build.size,
            "progress": progress(ENGINE, catalogue::engine_item()),
        },
    })
}

fn progress(id: &str, item: Result<Item, AiError>) -> Option<Progress> {
    let item = item.ok()?;
    let installed = if id == ENGINE {
        catalogue::engine_program().is_some()
    } else {
        item.to.is_file()
    };
    Some(Downloads::shared().progress(id, &item, installed))
}

fn save(config: Config) -> Answer {
    config.clamped().save().map_err(err)?;
    Ok(state())
}

fn chosen_account() -> Result<String, String> {
    let chosen = Config::load().external;
    account(chosen.provider, chosen.address()).map_err(err)
}

fn key_save(key: &str) -> Answer {
    let key = secret::Secret::new(key).map_err(err)?;
    secret::save(&chosen_account()?, &key).map_err(err)?;
    Ok(state())
}

fn key_clear() -> Answer {
    secret::clear(&chosen_account()?).map_err(err)?;
    Ok(state())
}

/// The models the chosen service offers.
fn models() -> Answer {
    let chosen = Config::load().external;
    let account = account(chosen.provider, chosen.address()).map_err(err)?;
    let key = secret::load(&account);
    let service = external(chosen.provider, chosen.address(), "", key).map_err(err)?;
    Ok(json!(service.models().map_err(err)?))
}

/// Asks the model one small question, the way the game asks it.
fn test(passengers: bool) -> Answer {
    let config = Config::load();
    let own = if passengers {
        &config.passengers.model
    } else {
        &config.vehicles.model
    };
    let service = from_config(&config, config.model_for(own), 1).map_err(err)?;
    let shape = json!({
        "type": "object",
        "properties": {"line": {"type": "string", "maxLength": 200}},
        "required": ["line"],
        "additionalProperties": false,
    });
    // (a model on this computer is read from the disk first)
    let patience = if config.source == Source::Local {
        120
    } else {
        30
    };
    let begun = Instant::now();
    let reply = service.complete(&Request {
        system: "You are a friendly passenger of a city bus. Answer only with the JSON object \
                 that was asked for."
            .into(),
        user: "Greet the driver in one short sentence.".into(),
        schema_name: "line",
        schema: Arc::new(shape.clone()),
        max_tokens: config.generation.max_tokens,
        temperature: config.generation.temperature,
        timeout: Duration::from_secs(patience),
    });
    let ms = begun.elapsed().as_millis() as u64;
    service.stop();
    let reply = reply.map_err(err)?;
    let said = schema::parse(&reply.text, &shape).map_err(err)?;
    let line = said["line"].as_str().unwrap_or_default();
    Ok(json!({"line": omsi_ai::text::quoted(line, 200), "ms": ms, "tokens": reply.tokens_out}))
}

fn item(id: &str) -> Result<Item, String> {
    if !LOCAL {
        return Err("there is no local AI engine for this system".into());
    }
    if id == ENGINE {
        return catalogue::engine_item().map_err(err);
    }
    let models = &catalogue::get().models;
    let model = models.iter().find(|m| m.id == id).ok_or("no such model")?;
    catalogue::model_item(model).map_err(err)
}

/// Only ever from the button of the page, whose question names the size.
fn download(id: &str) -> Answer {
    let item = item(id)?;
    let finish = (id == ENGINE).then_some(catalogue::install_engine as fn(&_) -> _);
    (Downloads::shared().start(id, item, finish)).map_err(err)?;
    Ok(Value::Null)
}

fn remove(id: &str) -> Answer {
    let item = item(id)?;
    let busy = progress(id, Ok(item.clone()))
        .is_some_and(|p| matches!(p.state, State::Running | State::Checking));
    Downloads::shared().remove(id, &item).map_err(err)?;
    if id == ENGINE && !busy {
        catalogue::remove_engine().map_err(err)?;
    }
    Ok(Value::Null)
}
