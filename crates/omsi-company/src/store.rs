//! `companies.json`: read, changed under one lock and written aside first, as the depot's file is.

use super::{SCHEMA, Store};
use anyhow::{Context, Result};
use std::{fs::OpenOptions, path::Path};

/// The companies of the file at `p`; none when it is not there.
pub fn load_from(p: &Path) -> Result<Store> {
    match std::fs::read(p) {
        Ok(bytes) => {
            let mut s: Store = serde_json::from_slice(&bytes)
                .with_context(|| format!("reading {}", p.display()))?;
            // (a file of a newer version holds what this one cannot keep: it is left alone
            // rather than written back without it)
            if s.schema > SCHEMA {
                anyhow::bail!("{} comes from a newer openOMSI", p.display());
            }
            s.schema = SCHEMA;
            for (index, c) in s.companies.iter_mut().enumerate() {
                // (a hand-edited file: what is wrong is made right, not shown wrong)
                let mut fixed = c.clone();
                fixed.sanitize().with_context(|| {
                    format!("invalid company at index {index} in {}", p.display())
                })?;
                *c = fixed;
            }
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Store {
            schema: SCHEMA,
            ..Default::default()
        }),
        Err(e) => Err(e).with_context(|| format!("reading {}", p.display())),
    }
}

/// Serialize updates in this process as well as across the launcher and game processes.
static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Load the companies, change them with `f` and save them, the whole way under one lock.
pub fn update_in<R>(p: &Path, f: impl FnOnce(&mut Store) -> Result<R>) -> Result<R> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = p.parent().filter(|parent| !parent.as_os_str().is_empty()) {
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
    let mut s = load_from(p)?;
    let r = f(&mut s)?;
    save_to(p, &s)?;
    Ok(r)
}

/// Written aside first, so that a crash never leaves half a file.
pub fn save_to(p: &Path, s: &Store) -> Result<()> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = p.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, p).with_context(|| format!("writing {}", p.display()))
}

/// Writes down what a host saw of members of own company `company` in the file at `path` (see
/// [`Store::record_visit`]): each is (the member's key, came in just now, more seconds they
/// stayed), as of now.
pub fn record_visits_in(path: &Path, company: &str, visits: &[(String, bool, u64)]) -> Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    update_in(path, |s| {
        for (key, came, seconds) in visits {
            s.record_visit(company, key, *came, *seconds, now);
        }
        Ok(())
    })
}
