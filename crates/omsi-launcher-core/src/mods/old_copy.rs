//! A switched-off mod installed again: what waits in `Mods/disabled/<id>`, its old copy, goes
//! back under the files the install put in place, as if the mod had been switched on before
//! it. Left there, it stood in the way of switching the mod off again ("is in the way").

use super::{Mod, Registry, disabled_dir, kind_of, move_path, new_id, replaced};
use crate::i18n::trf;
use crate::install::ARCHIVES;
use std::path::Path;

fn has(list: &[String], p: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(p))
}

/// The old copy of the mod `k`, on again since this install, comes back. `versions` are the
/// files of other mods it had replaced, `new` the paths this install made, `over` the files
/// it replaced.
///
/// What cannot come back without taking another mod's file away is kept as a switched-off
/// mod of its own. Returns a warning for what could not be moved there either.
pub(super) fn take_back(
    content: &Path,
    r: &mut Registry,
    k: usize,
    versions: &[String],
    new: &[String],
    over: &[String],
) -> Option<String> {
    let off = disabled_dir(content, &r.mods[k].id);
    let exists = |p: &Path| p.symlink_metadata().is_ok();
    // (a file of its own another mod put its version of meanwhile, which this install
    // replaced: the old one is superseded, and the place is that mod's, see `replaced::keep`)
    for p in over.iter().filter(|p| off.join(p).is_file()) {
        let _ = std::fs::remove_file(off.join(p));
        r.mods[k].paths.retain(|x| !x.eq_ignore_ascii_case(p));
    }
    // (likewise its version of another mod's file that is gone: this install made the file)
    for p in versions {
        if new.iter().any(|n| replaced::under(p, n)) && exists(&content.join(p)) {
            let _ = std::fs::remove_file(off.join(p));
        }
    }
    let left = take_back_under(content, r, k, &off, new, over);
    // (its versions of other mods' files the new one does not have: the file there is the
    // other mod's alone now, so they do not go back over it)
    let dropped: Vec<String> = versions
        .iter()
        .filter(|p| exists(&off.join(p)))
        .cloned()
        .collect();
    if left.is_empty() && dropped.is_empty() {
        let _ = std::fs::remove_dir_all(&off);
        return None;
    }
    let stuck = keep_old_copy(content, r, k, &off, &left, &dropped, new);
    (!stuck.is_empty()).then(|| {
        trf(
            "{name}: {paths} of its earlier version could not be moved and stay in {folder} - switching the mod off stops until they are moved away",
            &[
                ("name", &r.mods[k].name),
                ("paths", &stuck.join(", ")),
                ("folder", &off.display()),
            ],
        )
    })
}

/// Move what the old copy has at `rel` and the content folder has not into its place; true
/// when nothing was left behind.
fn merge(content: &Path, r: &Registry, off: &Path, rel: &str, over: &[String]) -> bool {
    let (from, to) = (off.join(rel), content.join(rel));
    let Ok(meta) = from.symlink_metadata() else {
        return true;
    };
    if meta.is_dir() && to.is_dir() {
        let Ok(rd) = std::fs::read_dir(&from) else {
            return false;
        };
        return rd.flatten().fold(true, |ok, e| {
            let rel = format!("{rel}/{}", e.file_name().to_string_lossy());
            merge(content, r, off, &rel, over) && ok
        });
    }
    if to.symlink_metadata().is_err() {
        return move_path(&from, &to).is_ok();
    }
    match replaced::original_place(content, r, rel) {
        // (another mod's version of it is there, not this install's: it waits under that one)
        Some(under) if meta.is_file() && !has(over, rel) => move_path(&from, &under).is_ok(),
        // (the new version of it)
        _ => true,
    }
}

/// What only the old copy in `off` has comes back under the files this install put in place
/// (`new`).
///
/// Of the mod's paths, one this install did not make whose place is taken (by another mod
/// installed meanwhile, or by hand) is not this mod's to take back: its old copy stays, as
/// does what could not be moved. Returns those paths.
fn take_back_under(
    content: &Path,
    r: &Registry,
    k: usize,
    off: &Path,
    new: &[String],
    over: &[String],
) -> Vec<String> {
    let archives = format!("{}/", ARCHIVES.to_ascii_lowercase());
    let mut left = Vec::new();
    for p in &r.mods[k].paths {
        let (from, to) = (off.join(p), content.join(p));
        let Ok(meta) = from.symlink_metadata() else {
            continue;
        };
        let back = to.symlink_metadata().is_err();
        // (a file there that is another mod's version of this one does not take its place)
        let ours =
            has(new, p) || (meta.is_file() && replaced::original_place(content, r, p).is_some());
        if (!back && !ours) || !merge(content, r, off, p, over) {
            left.push(p.clone());
            continue;
        }
        // (what is left of it is what the new version replaced)
        let _ = if meta.is_dir() {
            std::fs::remove_dir_all(&from)
        } else {
            std::fs::remove_file(&from)
        };
        // (an archive only the old copy had is mounted again, as switching on does)
        if back && to.is_file() && p.to_ascii_lowercase().starts_with(&archives) {
            crate::mount_archive(&to);
        }
    }
    left
}

/// What of the old copy of the mod `k` in `off` did not come back (`left` of its own paths,
/// `dropped` of its versions of other mods' files) is kept as a mod of its own, switched off:
/// the Mods page lists it, to be deleted or switched on, and the reinstalled mod no longer
/// owns a place it did not make.
///
/// Returns the paths of `left` that could not be moved there (a file in use): they stay in
/// `off` and remain the mod's, so that nothing deletes them unnoticed.
fn keep_old_copy(
    content: &Path,
    r: &mut Registry,
    k: usize,
    off: &Path,
    left: &[String],
    dropped: &[String],
    new: &[String],
) -> Vec<String> {
    let name = format!("{} (old copy)", r.mods[k].name);
    let id = new_id(r, &name);
    let to = disabled_dir(content, &id);
    let (mut moved, mut stuck) = (Vec::new(), Vec::new());
    if rename_old(off, &to).is_ok() {
        moved = left.iter().chain(dropped).cloned().collect();
    } else {
        // (a folder does not move while a file in it is open: each path on its own)
        for p in left.iter().chain(dropped) {
            let (a, b) = (off.join(p), to.join(p));
            let parent = b.parent().map_or(Ok(()), std::fs::create_dir_all);
            match parent.and_then(|()| rename_old(&a, &b)) {
                Ok(()) => moved.push(p.clone()),
                Err(e) => {
                    let at = off.display();
                    crate::log_to_file(&format!("mods: {p} of the old copy stays in {at}: {e}"));
                    stuck.push(p.clone());
                }
            }
        }
        if moved.is_empty() {
            let _ = std::fs::remove_dir_all(&to); // (only folders made on the way, empty)
        } else if stuck.is_empty() {
            let _ = std::fs::remove_dir_all(off);
        }
    }
    r.mods[k].paths.retain(|p| has(new, p) || !has(&moved, p));
    stuck.retain(|p| has(left, p));
    if moved.is_empty() {
        return stuck;
    }
    crate::log_to_file(&format!(
        "mods: installed again while off, {} of the old copy did not come back: kept as {name}",
        moved.join(", ")
    ));
    let installed = r.mods[k].installed;
    let (replaced, paths): (Vec<String>, Vec<String>) =
        moved.into_iter().partition(|p| has(dropped, p));
    r.mods.push(Mod {
        id,
        name,
        kind: kind_of(&paths),
        paths,
        enabled: false,
        installed,
        bytes: 0,
        noted: true,
        replaced,
    });
    stuck
}

/// `std::fs::rename` of an old copy, which a test can make fail as a file in use would.
fn rename_old(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if REFUSE.lock().unwrap().iter().any(|x| x == from) {
        return Err(std::io::Error::other("refused by the test"));
    }
    std::fs::rename(from, to)
}

/// The old copies (or paths of one) a test makes fail to move: global, the install has a thread.
#[cfg(test)]
pub(crate) static REFUSE: std::sync::Mutex<Vec<std::path::PathBuf>> =
    std::sync::Mutex::new(Vec::new());
