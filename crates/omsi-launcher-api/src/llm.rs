//! The launcher's page for the optional AI: what is set, which models there are and fit this
//! computer, their downloads, the key of an online service, and tests of the connection and the
//! passengers' voice.

use crate::{Answer, arg, err};
use omsi_ai::catalogue::{Catalogue, Engine, Model};
use omsi_ai::config::{Config, Source};
use omsi_ai::download::{Downloads, Item, Progress, State};
use omsi_ai::hardware::{Machine, fit, needed, recommended};
use omsi_ai::provider::{Kind, Request, account, external, from_config};
use omsi_ai::speech::{Speaker, Speech, SpeechServer};
use omsi_ai::{AiError, catalogue, schema, secret};
use omsi_launcher_lib::auto_setup;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LOCAL: bool = cfg!(not(any(target_os = "android", target_os = "ios")));
const GREETING: &str = "Hello, one ticket to the city centre, please.";

const ENGINES: [(&str, Engine); 2] = [("engine", Engine::Words), ("speech", Engine::Speech)];

fn engine(id: &str) -> Option<Engine> {
    ENGINES.iter().find(|e| e.0 == id).map(|e| e.1)
}

pub(super) fn answer(what: &str, args: &Value) -> Answer {
    match what {
        "state" => Ok(state()),
        "progress" => Ok(progress_of_all()),
        "save" => save(arg(args, "config")?),
        "key_save" => key_save(&arg::<String>(args, "key")?),
        "key_clear" => key_clear(),
        "models" => models(),
        "test" => test(arg(args, "passengers")?),
        "voice_test" => voice_test(),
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
        "speech": speech(&config, &machine),
        "storage": storage(),
        "config": config,
    })
}

fn storage() -> Value {
    if !LOCAL {
        return Value::Null;
    }
    let extras: Vec<Value> = (catalogue::extras().into_iter())
        .map(|e| json!({"id": e.id, "name": e.id.trim_start_matches("file:"), "size": e.size}))
        .collect();
    json!({"used": catalogue::used(), "folder": catalogue::folder(), "extras": extras})
}

/// The downloads alone, which the page asks for again and again while one runs.
fn progress_of_all() -> Value {
    let engines = ENGINES.iter().map(|(id, e)| (*id, e.item()));
    let models = (catalogue::get().all()).map(|m| (&*m.id, catalogue::model_item(m)));
    (engines.chain(models).filter(|_| LOCAL))
        .map(|(id, item)| (id.to_string(), json!(progress(id, item))))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn local(config: &Config, machine: &Machine) -> Value {
    let Some(engine) = engine_state("engine") else {
        return Value::Null;
    };
    let gpu = config.local.gpu;
    let own: Vec<Value> = (catalogue::own_models().into_iter())
        .map(|(id, size)| {
            let mut out = about(size, 0, machine, gpu);
            out["name"] = json!(id.trim_start_matches("file:"));
            out["id"] = json!(id);
            out
        })
        .collect();
    let list = &catalogue::get().models;
    let mut models = models_state(list, machine, gpu);
    for (model, advice) in recommended(list, machine, gpu) {
        if let Some(out) = models.iter_mut().find(|m| m["id"] == model.id) {
            out["advice"] = json!(advice);
        }
    }
    json!({
        "models": models,
        "own": own,
        "folder": catalogue::models_folder(),
        "engine": engine,
    })
}

fn speech(config: &Config, machine: &Machine) -> Value {
    let Some(engine) = engine_state("speech") else {
        return Value::Null;
    };
    let Catalogue { voices, ears, .. } = catalogue::get();
    let gpu = config.voice.gpu && Engine::Speech.build().is_some_and(|b| b.backend != "cpu");
    json!({
        "voices": models_state(voices, machine, gpu),
        "ears": models_state(ears, machine, gpu),
        "engine": engine,
    })
}

fn about(size: u64, aside: u64, machine: &Machine, gpu: bool) -> Value {
    json!({"size": size, "memory": needed(size), "fit": fit(size, aside, machine, gpu)})
}

fn models_state(models: &[Model], machine: &Machine, gpu: bool) -> Vec<Value> {
    (models.iter())
        .map(|m| {
            let mut out = about(m.size, m.aside, machine, gpu);
            out["id"] = json!(m.id);
            out["name"] = json!(format!("{} {}", m.name, m.quantisation));
            out["licence"] = json!(m.licence);
            out["terms"] = json!(m.terms);
            out["publisher"] = json!(m.publisher);
            out["languages"] = json!(m.languages);
            out["tier"] = json!(m.tier);
            out["progress"] = json!(progress(&m.id, catalogue::model_item(m)));
            out
        })
        .collect()
}

/// An engine and its download; none when this system has no build of it.
fn engine_state(id: &str) -> Option<Value> {
    let engine = engine(id).filter(|_| LOCAL)?;
    Some(json!({
        "version": engine.release().version,
        "licence": engine.release().licence,
        "size": engine.build()?.size,
        "progress": progress(id, engine.item()),
    }))
}

fn progress(id: &str, item: Result<Item, AiError>) -> Option<Progress> {
    let item = item.ok()?;
    let installed = match engine(id) {
        Some(engine) => engine.program().is_some(),
        None => item.to.is_file(),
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
        before: Vec::new(),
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

/// Lets the chosen voice say one sentence and, when speech recognition is on, listens to it.
fn voice_test() -> Answer {
    let mut config = Config::load();
    config.enabled = true;
    config.passengers.enabled = true;
    config.voice.speak = true;
    let server = SpeechServer::from_config(&config).map_err(err)?;
    let who = Speaker {
        id: 1,
        female: true,
        age: 35.0,
    };
    let patience = Duration::from_secs(120);
    let begun = Instant::now();
    let heard = server.say(GREETING, &who, "en", patience).and_then(|s| {
        if config.listens() {
            server.hear(&s.wav, "en", patience)
        } else {
            Ok(GREETING.into())
        }
    });
    let ms = begun.elapsed().as_millis() as u64;
    server.stop();
    Ok(json!({"line": heard.map_err(err)?, "ms": ms}))
}

fn item(id: &str) -> Result<Item, String> {
    if !LOCAL {
        return Err("there is no local AI engine for this system".into());
    }
    if let Some(engine) = engine(id) {
        return engine.item().map_err(err);
    }
    let model = catalogue::get().all().find(|m| m.id == id);
    catalogue::model_item(model.ok_or("no such model")?).map_err(err)
}

/// Only ever from the button of the page, whose question names the size.
fn download(id: &str) -> Answer {
    let item = item(id)?;
    let finish: Option<fn(&Path) -> Result<(), AiError>> = match engine(id) {
        Some(Engine::Words) => Some(|archive| Engine::Words.install(archive)),
        Some(Engine::Speech) => Some(|archive| Engine::Speech.install(archive)),
        None => None,
    };
    (Downloads::shared().start(id, item, finish)).map_err(err)?;
    Ok(Value::Null)
}

fn remove(id: &str) -> Answer {
    if LOCAL && catalogue::extras().iter().any(|e| e.id == id) {
        catalogue::remove_extra(id).map_err(err)?;
        return Ok(Value::Null);
    }
    let item = item(id)?;
    let busy = progress(id, Ok(item.clone()))
        .is_some_and(|p| matches!(p.state, State::Running | State::Checking));
    Downloads::shared().remove(id, &item).map_err(err)?;
    if let Some(engine) = engine(id).filter(|_| !busy) {
        engine.remove().map_err(err)?;
    }
    Ok(Value::Null)
}
