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
        _ => Err(err(format!("unknown command {cmd}"))),
    }
}

/// Every company, each with its logo as the base64 of a PNG.
fn companies_get() -> Answer {
    // (a career that cannot be read leaves the lines as they are)
    if let Err(e) = core::campaign::follow_contracts() {
        eprintln!("the career's lines: {e:#}");
    }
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
        let c = s.get_mut(&id).ok_or_else(no_company)?;
        c.apply(&patch)?;
        Ok(c.clone())
    })
    .map_err(err)?;
    to_json(c)
}

/// A company's logo (a PNG's base64); none takes it away.
fn company_logo(id: String, logo: Option<String>) -> Answer {
    let c = core::company::update(|s| {
        let c = s.get_mut(&id).ok_or_else(no_company)?;
        c.set_logo(logo.as_deref())?;
        Ok(c.clone())
    })
    .map_err(err)?;
    to_json(c)
}

fn company_remove(id: String) -> Answer {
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
