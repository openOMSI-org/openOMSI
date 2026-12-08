//! The files a mod replaced when it was installed (another mod's, or ones put there by hand):
//! the originals wait in `Mods/replaced/<id>` while the mod is on, and go back into their
//! places when it is switched off or deleted (#2247). Without them, switching a mod off left
//! its versions of the other mod's files in place, and switching it on again with the other
//! mod off took those files away with that mod's folders.
//!
//! A replaced file lies inside another mod's path (its folder, or its own file in a shared
//! folder such as `Fonts`). While both are on, the content folder holds the replacing mod's
//! version and `Mods/replaced/<id>` the original. When the other mod is switched off or
//! deleted, its original goes with it and the replacing mod's version stays; when it comes
//! back, its original is put aside again.

use super::{Mod, Registry, disabled_dir, load, save};
use std::path::{Path, PathBuf};

/// Where the originals of the replacing mods wait, in `<content>/Mods`.
pub const REPLACED: &str = "replaced";

fn replaced_dir(content: &Path, id: &str) -> PathBuf {
    content.join("Mods").join(REPLACED).join(id)
}

/// Where the install `job` puts the files it replaces until it is noted.
pub(crate) fn install_dir(content: &Path, job: u64) -> PathBuf {
    content
        .join("Mods")
        .join(REPLACED)
        .join(format!(".install-{job}"))
}

fn eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Whether `rel` is `path` or lies inside it.
fn under(rel: &str, path: &str) -> bool {
    eq(rel, path)
        || rel
            .to_ascii_lowercase()
            .starts_with(&format!("{}/", path.to_ascii_lowercase()))
}

/// The files under `dir`, relative with '/'.
fn files(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if e.path().is_dir() {
                walk(&e.path(), &rel, out);
            } else {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out
}

/// Move `from` to `to` (nothing to move: nothing done), over whatever file `to` was.
fn shift(from: &Path, to: &Path) -> anyhow::Result<()> {
    if from.symlink_metadata().is_err() {
        return Ok(());
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    if to.is_file() {
        std::fs::remove_file(to)?;
    }
    std::fs::rename(from, to)
        .map_err(|e| anyhow::anyhow!("moving {} to {}: {e}", from.display(), to.display()))
}

/// Exchange the files `a` and `b`.
fn swap(a: &Path, b: &Path) -> anyhow::Result<()> {
    let mut tmp = b.as_os_str().to_owned();
    tmp.push(".swap");
    let tmp = PathBuf::from(tmp);
    shift(b, &tmp)?;
    shift(a, b)?;
    shift(&tmp, a)
}

/// The folders between `file` and `stop` that are empty once `file` is gone.
fn prune(file: &Path, stop: &Path) {
    let mut at = file.parent();
    while let Some(d) = at {
        if !d.starts_with(stop) || std::fs::remove_dir(d).is_err() {
            break;
        }
        if d == stop {
            break;
        }
        at = d.parent();
    }
}

/// After the install of `name`: the files it replaced, put aside in `backup`, wait in its own
/// folder from now on. A file it replaced in its own paths, or one whose original it keeps
/// already (installed again), was its own and is not kept.
pub(crate) fn keep(content: &Path, name: &str, backup: &Path) {
    let found = files(backup);
    if found.is_empty() {
        let _ = std::fs::remove_dir_all(backup);
        return;
    }
    let mut r = load(content);
    // (an install that only replaced files made no folder, so `record` noted nothing)
    let k = super::note_of(&mut r, name);
    let id = r.mods[k].id.clone();
    for rel in found {
        let m = &r.mods[k];
        let own = m.paths.iter().any(|p| under(&rel, p));
        let had = m.replaced.iter().any(|x| eq(x, &rel));
        let to = replaced_dir(content, &id).join(&rel);
        // (noted but not kept: it was given back when the mod was switched off, and this
        // install put it aside again)
        if own || (had && to.exists()) || shift(&backup.join(&rel), &to).is_err() {
            continue;
        }
        if !had {
            r.mods[k].replaced.push(rel);
        }
    }
    let _ = std::fs::remove_dir_all(backup);
    if let Err(e) = save(content, &r) {
        crate::log_to_file(&format!("mods: the note of {name} was not written: {e:#}"));
    }
}

/// The mod `m` switched off (its versions to `Mods/disabled/<id>`) or on (back, the files
/// in their places put aside again), after its own paths moved.
pub(super) fn switch(content: &Path, m: &Mod, on: bool) -> anyhow::Result<()> {
    let (off, kept) = (disabled_dir(content, &m.id), replaced_dir(content, &m.id));
    for rel in &m.replaced {
        let here = content.join(rel);
        if on {
            shift(&here, &kept.join(rel))?;
            shift(&off.join(rel), &here)?;
        } else {
            shift(&here, &off.join(rel))?;
            shift(&kept.join(rel), &here)?;
        }
    }
    if !on {
        let _ = std::fs::remove_dir_all(&kept);
    }
    Ok(())
}

/// The mod `m` deleted: switched on, the originals take the places of its versions; its
/// folder of originals goes.
pub(super) fn forget(content: &Path, m: &Mod) -> anyhow::Result<()> {
    if m.enabled {
        for rel in &m.replaced {
            let here = content.join(rel);
            if here.is_file() {
                std::fs::remove_file(&here)?;
            }
            shift(&replaced_dir(content, &m.id).join(rel), &here)?;
        }
    }
    let _ = std::fs::remove_dir_all(replaced_dir(content, &m.id));
    Ok(())
}

/// The files of the paths `moving` (the mod `k`'s, about to leave the content folder or to
/// come back) that a switched-on mod replaced: (the content folder's file, where the
/// replacing mod keeps the original).
fn replacements(
    content: &Path,
    r: &Registry,
    k: usize,
    moving: &[String],
) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for (j, m) in r.mods.iter().enumerate() {
        if j == k || !m.enabled {
            continue;
        }
        for rel in &m.replaced {
            if moving.iter().any(|p| under(rel, p)) {
                out.push((content.join(rel), replaced_dir(content, &m.id).join(rel)));
            }
        }
    }
    out
}

/// What `before` set aside, for `after`.
pub(super) struct Held(Vec<(PathBuf, PathBuf)>, bool);

/// Before the mod `k`'s paths `moving` leave the content folder (`on` false) or come back:
/// leaving, its originals another mod keeps go back into its paths, to leave with them;
/// coming back, the other mod's versions in their way are put aside.
pub(super) fn before(
    content: &Path,
    r: &Registry,
    k: usize,
    moving: &[String],
    on: bool,
) -> anyhow::Result<Held> {
    let mut held = Vec::new();
    for (here, kept) in replacements(content, r, k, moving) {
        if on {
            if !here.is_file() || kept.exists() {
                continue;
            }
            shift(&here, &kept)?;
            if let Some(top) = moving
                .iter()
                .map(|p| content.join(p))
                .find(|p| here.starts_with(p))
            {
                prune(&here, &top);
            }
        } else {
            if !kept.is_file() {
                continue;
            }
            swap(&here, &kept)?;
        }
        held.push((here, kept));
    }
    Ok(Held(held, on))
}

/// After the paths moved: the other mods' versions are in the content folder again, and the
/// originals that came back wait where those mods keep them.
pub(super) fn after(held: Held) -> anyhow::Result<()> {
    let Held(files, on) = held;
    for (here, kept) in files {
        if on {
            swap(&here, &kept)?;
        } else {
            shift(&kept, &here)?;
        }
    }
    Ok(())
}

/// The paths could not move after all: what `before` did is undone.
pub(super) fn undo(held: Held) {
    let Held(files, on) = held;
    for (here, kept) in files {
        let _ = if on {
            shift(&kept, &here)
        } else {
            swap(&here, &kept)
        };
    }
}
