//! `career.json`: read, changed under one lock and written aside first, as `companies.json` is.

use super::{Campaign, SCHEMA};
use anyhow::{Context, Result};
use std::{fs::OpenOptions, path::Path};

/// The career of the file at `p`; none when there is no file.
pub fn load_from(p: &Path) -> Result<Option<Campaign>> {
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {}", p.display())),
    };
    let c: Option<Campaign> =
        serde_json::from_slice(&bytes).with_context(|| format!("reading {}", p.display()))?;
    if c.as_ref().is_some_and(|c| c.schema > SCHEMA) {
        anyhow::bail!("{} comes from a newer openOMSI", p.display());
    }
    Ok(c)
}

/// Put a file that cannot be read aside, as `career-damaged.json`, so that a new career can
/// begin; one from a newer openOMSI stays.
pub fn set_damaged_aside(p: &Path) -> Result<()> {
    let Ok(bytes) = std::fs::read(p) else {
        return Ok(());
    };
    let newer = serde_json::from_slice::<serde_json::Value>(&bytes)
        .is_ok_and(|v| v["schema"].as_u64() > Some(SCHEMA.into()));
    if newer || serde_json::from_slice::<Option<Campaign>>(&bytes).is_ok() {
        return Ok(());
    }
    let to = p.with_file_name("career-damaged.json");
    std::fs::rename(p, &to).with_context(|| format!("writing {}", to.display()))
}

static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Load the career, change it with `f` and save it, the whole way under one lock. Nothing is
/// written when `f` fails.
pub fn update_in<R>(p: &Path, f: impl FnOnce(&mut Option<Campaign>) -> Result<R>) -> Result<R> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let lock_path = p.with_extension("json.lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("opening {}", lock_path.display()))?;
    lock.lock()
        .with_context(|| format!("locking {}", p.display()))?;
    let mut c = load_from(p)?;
    let before = c.clone();
    let r = f(&mut c)?;
    if c != before {
        let tmp = p.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec(&c)?)?;
        std::fs::rename(&tmp, p).with_context(|| format!("writing {}", p.display()))?;
    }
    Ok(r)
}
