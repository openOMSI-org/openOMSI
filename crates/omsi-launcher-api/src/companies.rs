//! The player's companies (`companies.json`): a name, a logo, a fleet, lines. What a company
//! is and how it is checked is `omsi-company`; these are the launcher's commands on them.

use super::{Answer, arg, err, to_json};
use omsi_launcher_lib as core;
use serde_json::{Value, json};
use std::path::Path;

/// The command of the Companies page `cmd` names, or none when it is not one of theirs.
pub(crate) fn dispatch(cmd: &str, args: &Value) -> Option<Answer> {
    matches!(
        cmd,
        "companies_get"
            | "company_create"
            | "company_update"
            | "company_logo"
            | "company_remove"
            | "company_export"
            | "company_import"
            | "company_open"
            | "company_close"
            | "company_hosting"
            | "company_invite"
            | "company_invite_new"
            | "company_decide"
            | "company_member_remove"
            | "company_assign"
            | "company_join_start"
            | "company_shift"
            | "company_history"
            | "company_history_clear"
            | "company_member_refresh"
            | "company_join_status"
            | "company_join_cancel"
    )
    .then(|| run(cmd, args))
}

fn run(cmd: &str, args: &Value) -> Answer {
    match cmd {
        "companies_get" => companies_get(),
        "company_create" => company_create(arg::<String>(args, "name")?),
        "company_update" => {
            company_update(arg::<String>(args, "id")?, arg::<Value>(args, "patch")?)
        }
        "company_logo" => company_logo(
            arg::<String>(args, "id")?,
            arg::<Option<String>>(args, "logo")?,
        ),
        "company_remove" => company_remove(arg::<String>(args, "id")?),
        "company_export" => {
            company_export(arg::<String>(args, "id")?, arg::<String>(args, "folder")?)
        }
        "company_import" => company_import(arg::<String>(args, "path")?),
        "company_open" => company_open(arg::<String>(args, "id")?),
        "company_close" => company_close(arg::<String>(args, "id")?),
        "company_hosting" => company_hosting(),
        "company_invite" => company_invite(arg::<String>(args, "id")?),
        "company_invite_new" => company_invite_new(arg::<String>(args, "id")?),
        "company_decide" => company_decide(
            arg::<String>(args, "id")?,
            arg::<String>(args, "ticket")?,
            arg::<bool>(args, "accept")?,
        ),
        "company_member_remove" => {
            company_member_remove(arg::<String>(args, "id")?, arg::<String>(args, "key")?)
        }
        "company_assign" => company_assign(
            arg::<String>(args, "id")?,
            arg::<String>(args, "key")?,
            arg::<String>(args, "line")?,
            arg::<String>(args, "bus")?,
        ),
        "company_join_start" => {
            company_join_start(arg::<String>(args, "code")?, arg::<String>(args, "name")?)
        }
        "company_shift" => company_shift(
            arg::<String>(args, "id")?,
            arg::<String>(args, "key")?,
            arg::<u8>(args, "days")?,
            arg::<u16>(args, "start")?,
            arg::<u16>(args, "end")?,
        ),
        "company_history" => company_history(arg::<String>(args, "id")?),
        "company_history_clear" => company_history_clear(
            arg::<String>(args, "id")?,
            arg::<Option<String>>(args, "key").unwrap_or(None),
        ),
        "company_member_refresh" => company_member_refresh(arg::<String>(args, "id")?),
        "company_join_status" => company_join_status(arg::<String>(args, "job")?),
        "company_join_cancel" => company_join_cancel(arg::<String>(args, "job")?),
        _ => Err(err(format!("unknown command {cmd}"))),
    }
}

/// Every company, each with its logo as the base64 of a PNG.
fn companies_get() -> Answer {
    let s = core::company::load().map_err(err)?;
    to_json(s.companies)
}

/// A new company with this name; its id.
fn company_create(name: String) -> Answer {
    let id = core::company::update(|s| s.create(&name)).map_err(err)?;
    Ok(json!(id))
}

fn no_company() -> anyhow::Error {
    anyhow::anyhow!(core::i18n::tr("This company is not there any more"))
}

/// The fields of a company the patch names (`name`, `description`, `color`, `fleet`,
/// `lines`); the company as it is now.
fn company_update(id: String, patch: Value) -> Answer {
    let c = core::company::update(|s| {
        s.get_mut(&id).ok_or_else(no_company)?.apply(&patch)?;
        // (a company that has been opened is signed again with every change)
        s.touch(&id)?;
        Ok(s.get(&id).cloned())
    })
    .map_err(err)?;
    core::company_net::refresh(&id);
    to_json(c)
}

/// A company's logo (a PNG's base64); none takes it away.
fn company_logo(id: String, logo: Option<String>) -> Answer {
    let c = core::company::update(|s| {
        s.get_mut(&id)
            .ok_or_else(no_company)?
            .set_logo(logo.as_deref())?;
        s.touch(&id)?;
        Ok(s.get(&id).cloned())
    })
    .map_err(err)?;
    core::company_net::refresh(&id);
    to_json(c)
}

fn company_remove(id: String) -> Answer {
    core::company_net::close(&id);
    core::company::update(|s| {
        if s.remove(&id) {
            Ok(())
        } else {
            Err(no_company())
        }
    })
    .map_err(err)?;
    Ok(json!(true))
}

/// Opens a company to people who have its invitation code: its door, its tunnel and its
/// address at the service. It is reachable once `company_hosting` says it is `online`.
fn company_open(id: String) -> Answer {
    core::company_net::open(&id).map_err(err)?;
    Ok(json!(true))
}

fn company_close(id: String) -> Answer {
    core::company_net::close(&id);
    Ok(json!(true))
}

/// The companies that are open: their state and who waits at their doors.
fn company_hosting() -> Answer {
    Ok(core::company_net::status())
}

/// The invitation code of a company of this computer, made the first time it is asked for.
fn company_invite(id: String) -> Answer {
    let code = core::company::update(|s| {
        s.ensure_secret(
            &id,
            omsi_net::secure_random::<32>(),
            omsi_net::secure_random::<10>(),
        )?;
        Ok(s.secret(&id).map(|x| x.code.clone()).unwrap_or_default())
    })
    .map_err(err)?;
    core::company_net::refresh(&id);
    Ok(json!(code))
}

/// Another invitation code: the old one stops working.
fn company_invite_new(id: String) -> Answer {
    let code = core::company_net::new_code(&id).map_err(err)?;
    Ok(json!(code))
}

/// The owner's answer to one who waits at the door of an open company.
fn company_decide(id: String, ticket: String, accept: bool) -> Answer {
    core::company_net::decide(&id, &ticket, accept).map_err(err)?;
    Ok(json!(true))
}

/// A member taken out of a company (the company is signed again).
fn company_member_remove(id: String, key: String) -> Answer {
    let removed = core::company_net::remove_member(&id, &key).map_err(err)?;
    core::company_net::refresh(&id);
    Ok(json!(removed))
}

/// What a member of the company is given to drive: a line and a bus of the company (ids;
/// empty: none). The company is signed again and an open company hands out the new one.
fn company_assign(id: String, key: String, line: String, bus: String) -> Answer {
    core::company::update(|s| s.assign(&id, &key, &line, &bus)).map_err(err)?;
    core::company_net::refresh(&id);
    Ok(json!(true))
}

/// Asks a company, by its invitation code, to take this player in; the job to follow.
fn company_join_start(code: String, name: String) -> Answer {
    let job = core::company_net::join_start(&code, &name).map_err(err)?;
    Ok(json!(job.to_string()))
}

/// A member's shift: the days (a week's bits, 0: none) between two times of the day.
fn company_shift(id: String, key: String, days: u8, start: u16, end: u16) -> Answer {
    core::company::update(|s| s.set_shift(&id, &key, days, start, end)).map_err(err)?;
    core::company_net::refresh(&id);
    Ok(json!(true))
}

/// What this computer's sessions saw of each member of company `id`.
fn company_history(id: String) -> Answer {
    let s = core::company::load().map_err(err)?;
    let list: Vec<Value> = s
        .visits_of(&id)
        .iter()
        .map(|v| json!({ "key": v.key, "sessions": v.sessions, "seconds": v.seconds, "last": v.last }))
        .collect();
    Ok(json!(list))
}

/// Forgets what this computer saw of a company's members (of one member, with `key`); how many
/// records were forgotten.
fn company_history_clear(id: String, key: Option<String>) -> Answer {
    let n = core::company::update(|s| Ok(s.clear_history(&id, key.as_deref()))).map_err(err)?;
    Ok(json!(n))
}

/// A company one is a member of, asked for the owner's newer copy; the job to follow.
fn company_member_refresh(id: String) -> Answer {
    let job = core::company_net::member_refresh(&id).map_err(err)?;
    Ok(json!(job.to_string()))
}

fn company_join_status(job: String) -> Answer {
    let job = job.parse::<u64>().map_err(err)?;
    core::company_net::join_status(job).map_err(err)
}

fn company_join_cancel(job: String) -> Answer {
    if let Ok(job) = job.parse::<u64>() {
        core::company_net::join_cancel(job);
    }
    Ok(json!(true))
}

/// A company written as a file into `folder`, under its name; the file's path.
fn company_export(id: String, folder: String) -> Answer {
    let s = core::company::load().map_err(err)?;
    let c = s.get(&id).ok_or_else(|| err(no_company()))?;
    let text = c.export().map_err(err)?;
    let stem: String = c
        .name
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let stem = if stem.trim_matches('_').is_empty() {
        "company".to_string()
    } else {
        stem
    };
    let dir = Path::new(&folder);
    let mut path = dir.join(format!("{stem}.omsicompany"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{stem} ({n}).omsicompany"));
    }
    std::fs::write(&path, text).map_err(err)?;
    Ok(json!(path.to_string_lossy()))
}

/// A company read from a file made by `company_export`, kept as a new one; its id.
fn company_import(path: String) -> Answer {
    let len = std::fs::metadata(&path).map_err(err)?.len();
    if len > omsi_company::EXPORT_MAX_BYTES as u64 {
        return Err(core::i18n::tr("This file is too big for a company"));
    }
    let text = std::fs::read_to_string(&path).map_err(err)?;
    let id = core::company::update(|s| s.import(&text)).map_err(err)?;
    Ok(json!(id))
}
