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
//!
//! Several mods can replace the same file. They lie on one another, the last installed or
//! switched on at the top (`stack`): the content folder holds the top one's version, and each
//! keeps what lay under it - the version of the mod below, the lowest the original. A mod
//! taken out of the middle hands what it kept to the one above it.

use super::{Mod, Registry, disabled_dir, load, save};
use std::path::{Path, PathBuf};

/// Where the originals of the replacing mods wait, in `<content>/Mods`.
pub const REPLACED: &str = "replaced";

fn replaced_dir(content: &Path, id: &str) -> PathBuf {
    content.join("Mods").join(REPLACED).join(id)
}

/// The switched-on mods that replaced the file `rel`, the lowest first.
fn stack(r: &Registry, rel: &str) -> Vec<usize> {
    let order = r.layers.get(&rel.to_ascii_lowercase());
    let mut on: Vec<usize> = (0..r.mods.len())
        .filter(|&k| r.mods[k].enabled && r.mods[k].replaced.iter().any(|x| eq(x, rel)))
        .collect();
    // (one without a place, in a note without `layers`, lies under those that have one)
    on.sort_by_key(|&k| order.and_then(|o| o.iter().position(|id| *id == r.mods[k].id)));
    on
}

/// The mod `k` lies on top of the others that replaced `rel` from now on.
fn raise(r: &mut Registry, rel: &str, k: usize) {
    let id = r.mods[k].id.clone();
    let order = r.layers.entry(rel.to_ascii_lowercase()).or_default();
    order.retain(|x| *x != id);
    order.push(id);
}

/// `raise` for every file the mod `k` replaced: it was switched on.
pub(super) fn raise_all(r: &mut Registry, k: usize) {
    for rel in r.mods[k].replaced.clone() {
        raise(r, &rel, k);
    }
}

/// Where the mod `k` keeps what lay under its version of `rel`.
fn kept(content: &Path, r: &Registry, k: usize, rel: &str) -> PathBuf {
    replaced_dir(content, &r.mods[k].id).join(rel)
}

/// Where the switched-on mod `k`'s own version of `rel` is: in the content folder, or kept by
/// the mod that lies on it.
fn version(content: &Path, r: &Registry, k: usize, rel: &str) -> PathBuf {
    let on = stack(r, rel);
    let above = on.iter().position(|&x| x == k).and_then(|i| on.get(i + 1));
    above.map_or_else(|| content.join(rel), |&x| kept(content, r, x, rel))
}

/// Where the original of `rel` belongs when what is in the content folder is another mod's
/// version of it and nothing lies under that yet: its own mod was off.
pub(super) fn original_place(content: &Path, r: &Registry, rel: &str) -> Option<PathBuf> {
    let &low = stack(r, rel).first()?;
    let noted = r.mods[low].replaced.iter().find(|x| eq(x, rel))?;
    let under = kept(content, r, low, noted);
    (content.join(rel).is_file() && !under.exists()).then_some(under)
}

/// Whether the folder `rel` of the switched-off mod `name` is in the content folder only for
/// the versions other mods have of its files: installed again, the mod makes it anew.
pub(crate) fn only_versions(content: &Path, name: &str, rel: &str) -> bool {
    let r = load(content);
    let off = |m: &Mod| !m.enabled && disabled_dir(content, &m.id).join(rel).is_dir();
    if !r.mods.iter().any(|m| eq(&m.name, name) && off(m)) {
        return false;
    }
    let there = files(&content.join(rel));
    !there.is_empty()
        && there
            .iter()
            .all(|f| original_place(content, &r, &format!("{rel}/{f}")).is_some())
}

/// The start of the name of an install's folder of originals, `.install-<pid>-<job>`.
pub(crate) const INSTALLING: &str = ".install-";

/// Where the install `job` puts the files it replaces until it is noted. Named after the
/// launcher process as well as the job: job numbers start again at each launch, and a new
/// install must never take the originals another run left behind (#2247 review).
pub(crate) fn install_dir(content: &Path, job: u64) -> PathBuf {
    content
        .join("Mods")
        .join(REPLACED)
        .join(format!("{INSTALLING}{}-{job}", std::process::id()))
}

/// The originals an install put aside in `backup` go back into their places, `place(rel)`,
/// over the versions it put there: an install that failed, or one a launcher left
/// unfinished. What cannot move stays in `backup`, to be tried again. Returns how many
/// files went back.
pub(crate) fn give_back(backup: &Path, place: impl Fn(&str) -> PathBuf) -> usize {
    let mut back = 0;
    let mut left = 0;
    for rel in files(backup) {
        match shift(&backup.join(&rel), &place(&rel)) {
            Ok(()) => back += 1,
            Err(e) => {
                left += 1;
                crate::log_to_file(&format!("mods: an original stays aside: {e:#}"));
            }
        }
    }
    if left == 0 {
        let _ = std::fs::remove_dir_all(backup);
    }
    back
}

fn eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Whether `rel` is `path` or lies inside it.
pub(super) fn under(rel: &str, path: &str) -> bool {
    eq(rel, path)
        || rel
            .to_ascii_lowercase()
            .starts_with(&format!("{}/", path.to_ascii_lowercase()))
}

/// The files under `dir`, relative with '/'.
pub(crate) fn files(dir: &Path) -> Vec<String> {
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
    #[cfg(test)]
    if REFUSE.with(|r| {
        r.borrow()
            .iter()
            .any(|(a, b)| a.as_path() == from && b.as_path() == to)
    }) {
        anyhow::bail!(
            "moving {} to {}: refused by the test",
            from.display(),
            to.display()
        );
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

#[cfg(test)]
thread_local! {
    /// The moves (from, to) a test makes fail, as a locked file would.
    pub(crate) static REFUSE: std::cell::RefCell<Vec<(PathBuf, PathBuf)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The start of the name of the folder of a delete under way, `.deleting-<pid>-<id>`.
const DELETING: &str = ".deleting-";
/// The same folder once the delete cannot fail any more: only there to be removed.
const DELETED: &str = ".deleted-";

/// Where the paths of a mod being deleted wait until nothing else can fail, in `Mods/replaced`
/// (which the game never mounts): a new folder each time, as one a delete could not undo
/// still holds files.
pub(super) fn trash_dir(content: &Path, id: &str) -> PathBuf {
    let (at, pid) = (content.join("Mods").join(REPLACED), std::process::id());
    let mut dir = at.join(format!("{DELETING}{pid}-{id}"));
    let mut n = 2;
    while dir.exists() {
        dir = at.join(format!("{DELETING}{pid}.{n}-{id}"));
        n += 1;
    }
    dir
}

/// The process and the mod of a `.deleting-` folder's name.
fn deleting(name: &str) -> Option<(u32, &str)> {
    let (by, id) = name.strip_prefix(DELETING)?.split_once('-')?;
    Some((by.split('.').next()?.parse().ok()?, id))
}

/// The folders in `Mods/replaced` with their names.
fn aside(content: &Path) -> Vec<(PathBuf, String)> {
    std::fs::read_dir(content.join("Mods").join(REPLACED))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.path(), e.file_name().to_string_lossy().to_string()))
        .collect()
}

/// Whether files of the mod `id` wait in the folder of a delete that did not end.
pub(super) fn half_deleted(content: &Path, id: &str) -> bool {
    aside(content)
        .iter()
        .any(|(_, n)| deleting(n).is_some_and(|d| d.1 == id))
}

/// The delete of the mod `id` went through: its folder, and any an earlier try left, is
/// renamed, so that a launcher closed while a large one is being removed does not take it
/// for a delete to put back, and removed.
pub(super) fn throw_away(content: &Path, id: &str) {
    for (dir, name) in aside(content) {
        if deleting(&name).is_some_and(|d| d.1 == id) {
            let gone = dir.with_file_name(name.replacen(DELETING, DELETED, 1));
            let _ = std::fs::remove_dir_all(&gone);
            let at = if std::fs::rename(&dir, &gone).is_ok() {
                gone
            } else {
                dir
            };
            let _ = std::fs::remove_dir_all(at);
        }
    }
}

/// What the deletes of launchers that are gone left: a mod already deleted is removed for
/// good, the files of one that was not go back into their places. One whose place is taken
/// stays where it is.
pub(crate) fn clean_up_deletes(content: &Path, alive: impl Fn(u32) -> bool) -> Vec<String> {
    let _changing = super::changing();
    let mut out = Vec::new();
    for (dir, name) in aside(content) {
        if name.starts_with(DELETED) {
            if std::fs::remove_dir_all(&dir).is_ok() {
                out.push(format!("removed what was left of a deleted mod ({name})"));
            }
            continue;
        }
        let Some((pid, id)) = deleting(&name) else {
            continue;
        };
        if pid == std::process::id() || alive(pid) {
            continue;
        }
        let (r, off) = (load(content), disabled_dir(content, id));
        let mut back = 0;
        let mut left = 0;
        for rel in files(&dir) {
            let Some((part, p)) = rel.split_once('/') else {
                continue;
            };
            let here = content.join(p);
            let noted = r.mods.iter().position(|m| m.id == id);
            let to = if part == "off" {
                off.join(p)
            } else if let (Some(k), "versions") = (noted, part) {
                // (its version of another mod's file: what took its place goes under it again)
                let (at, under) = (version(content, &r, k, p), kept(content, &r, k, p));
                if !under.exists() {
                    let _ = shift(&at, &under);
                }
                at
            } else if !here.exists() {
                here
            } else {
                // (another mod's version of it is there: the original waits with that mod)
                let others = stack(&r, p);
                let low = others.into_iter().find(|&k| r.mods[k].id != id);
                low.map_or(here, |k| kept(content, &r, k, p))
            };
            if !to.exists() && shift(&dir.join(&rel), &to).is_ok() {
                back += 1;
            } else {
                left += 1;
            }
        }
        if left == 0 {
            let _ = std::fs::remove_dir_all(&dir);
        }
        out.push(format!(
            "put back {back} file(s) of a delete that did not end, {left} left in {name}"
        ));
    }
    out
}

/// The moves of a switch of a mod, in order, so that a failure half-way can undo them:
/// a mod is either on or off, never half (#2247 review).
#[derive(Default)]
pub(super) struct Journal(Vec<(PathBuf, PathBuf)>);

impl Journal {
    /// `shift`, noted when something moved.
    pub(super) fn shift(&mut self, from: &Path, to: &Path) -> anyhow::Result<()> {
        let moves = from.symlink_metadata().is_ok();
        shift(from, to)?;
        if moves {
            self.0.push((from.to_path_buf(), to.to_path_buf()));
        }
        Ok(())
    }

    /// Exchange the files `a` and `b`.
    fn swap(&mut self, a: &Path, b: &Path) -> anyhow::Result<()> {
        let mut tmp = b.as_os_str().to_owned();
        tmp.push(".swap");
        let tmp = PathBuf::from(tmp);
        self.shift(b, &tmp)?;
        self.shift(a, b)?;
        self.shift(&tmp, a)
    }

    /// Every move noted goes back, the last first. False when one could not: what it moved
    /// is still where it went.
    pub(super) fn undo(self) -> bool {
        let mut whole = true;
        for (from, to) in self.0.into_iter().rev() {
            // (a folder a later move made on the way to its files, empty again)
            let _ = std::fs::remove_dir(&from);
            if let Err(e) = shift(&to, &from) {
                crate::log_to_file(&format!("mods: a switch could not be undone: {e:#}"));
                whole = false;
            }
        }
        whole
    }
}

/// Exchange the files `a` and `b`; failing half-way, what moved goes back: left, one of them
/// waited under a `.swap` name and its place stood empty.
fn swap(a: &Path, b: &Path) -> anyhow::Result<()> {
    let mut j = Journal::default();
    j.swap(a, b).inspect_err(|_| {
        j.undo();
    })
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

/// The paths of the mod `name` that are its own in the content folder before it is installed
/// again. Switched off, only those that stayed there for another map: what is in the places
/// of the others is another mod's.
pub(crate) fn in_place(content: &Path, name: &str) -> Vec<String> {
    load(content)
        .mods
        .into_iter()
        .find(|m| eq(&m.name, name))
        .map(|m| {
            let off = disabled_dir(content, &m.id);
            let mut own = m.paths;
            own.retain(|p| m.enabled || !off.join(p).exists());
            own
        })
        .unwrap_or_default()
}

/// The file `rel` the install of the mod `k` replaced, put aside as `old`, finds its place.
/// `own`: the mod's own file, not another's.
fn keep_one(
    content: &Path,
    r: &mut Registry,
    k: usize,
    rel: &str,
    old: &Path,
    own: bool,
) -> anyhow::Result<()> {
    let on = stack(r, rel);
    let at = on.iter().position(|&x| x == k);
    // (where an earlier version waits until nothing can fail any more)
    let mut earlier = old.as_os_str().to_owned();
    earlier.push(".earlier");
    let earlier = PathBuf::from(earlier);
    let mut j = Journal::default();
    let moved = (|| -> anyhow::Result<()> {
        if own {
            // (`old` is the version of the mod on top, when there is one: it stays there, and
            // the new version goes under the lowest, where the earlier one was)
            if let Some(&low) = on.first() {
                let (here, under) = (content.join(rel), kept(content, r, low, rel));
                j.shift(&under, &earlier)?;
                j.shift(&here, &under)?;
                j.shift(old, &here)?;
            }
            return Ok(());
        }
        let under = kept(content, r, k, rel);
        if let Some(i) = at {
            let Some(&above) = on.get(i + 1) else {
                // (on top already: `old` is its own earlier version)
                return Ok(());
            };
            // (from the middle to the top: the mod above lies on what this one lay on)
            let its = kept(content, r, above, rel);
            j.shift(&its, &earlier)?;
            j.shift(&under, &its)?;
        }
        j.shift(old, &under)
    })();
    if let Err(e) = moved {
        j.undo();
        return Err(e);
    }
    // (dropped, so that neither is ever given back as an original should `backup` stay)
    let _ = std::fs::remove_file(old);
    let _ = std::fs::remove_file(&earlier);
    if !own {
        // (a path of its own another mod took while it was off is that mod's now)
        r.mods[k].paths.retain(|p| !eq(p, rel));
        if !r.mods[k].replaced.iter().any(|x| eq(x, rel)) {
            r.mods[k].replaced.push(rel.to_string());
        }
        raise(r, rel, k);
    }
    Ok(())
}

/// After the install of `name`: the files it replaced, put aside in `backup`, wait in its own
/// folder from now on. A file it replaced in its `own` paths, or its earlier version of one
/// whose original it keeps already (installed again), is not kept.
pub(crate) fn keep(content: &Path, name: &str, backup: &Path, own: &[String]) {
    let found = files(backup);
    if found.is_empty() {
        let _ = std::fs::remove_dir_all(backup);
        return;
    }
    let _changing = super::changing();
    let mut r = load(content);
    // (an install that only replaced files made no folder, so `record` noted nothing)
    let k = super::note_of(&mut r, name);
    let mut stuck = 0;
    for rel in found {
        let own = own.iter().any(|p| under(&rel, p));
        if let Err(e) = keep_one(content, &mut r, k, &rel, &backup.join(&rel), own) {
            crate::log_to_file(&format!("mods: an original stays aside: {e:#}"));
            stuck += 1;
        }
    }
    // (an original that could not move waits where it is: the next launcher's clean-up puts
    // it back, as for an interrupted install. Deleted with the folder, it was lost)
    if stuck == 0 {
        let _ = std::fs::remove_dir_all(backup);
    }
    if let Err(e) = save(content, &r) {
        crate::log_to_file(&format!("mods: the note of {name} was not written: {e:#}"));
    }
}

/// The mod `k` switched off (its versions to `Mods/disabled/<id>`) or on (back, on top of the
/// files in their places, which are put aside again), after its own paths moved. `r` is as
/// before the switch.
pub(super) fn switch(
    content: &Path,
    r: &Registry,
    k: usize,
    on: bool,
    j: &mut Journal,
) -> anyhow::Result<()> {
    let off = disabled_dir(content, &r.mods[k].id);
    for rel in &r.mods[k].replaced {
        if on {
            let here = content.join(rel);
            j.shift(&here, &kept(content, r, k, rel))?;
            j.shift(&off.join(rel), &here)?;
        } else {
            let at = version(content, r, k, rel);
            j.shift(&at, &off.join(rel))?;
            j.shift(&kept(content, r, k, rel), &at)?;
        }
    }
    if !on {
        let _ = std::fs::remove_dir_all(replaced_dir(content, &r.mods[k].id));
    }
    Ok(())
}

/// The mod `k` being deleted: switched on, what lay under its versions takes their places,
/// and they go to `trash`. Its folder of originals goes once the delete cannot fail any more
/// (`forgotten`).
pub(super) fn forget(
    content: &Path,
    r: &Registry,
    k: usize,
    trash: &Path,
    j: &mut Journal,
) -> anyhow::Result<()> {
    if r.mods[k].enabled {
        for rel in &r.mods[k].replaced {
            let at = version(content, r, k, rel);
            if at.is_file() {
                j.shift(&at, &trash.join("versions").join(rel))?;
            }
            j.shift(&kept(content, r, k, rel), &at)?;
        }
    }
    Ok(())
}

/// The mod `m` deleted for good: its folder of originals goes, and its places among the mods
/// that replaced the same files.
pub(super) fn forgotten(content: &Path, r: &mut Registry, m: &Mod) {
    let _ = std::fs::remove_dir_all(replaced_dir(content, &m.id));
    r.layers.retain(|_, order| {
        order.retain(|id| *id != m.id);
        !order.is_empty()
    });
}

/// The files of the paths `moving` (the mod `k`'s, about to leave the content folder or to
/// come back) that a switched-on mod replaced: (the content folder's file, where the
/// original is kept: with the lowest of the mods that replaced it).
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
            if !moving.iter().any(|p| under(rel, p)) {
                continue;
            }
            if stack(r, rel).into_iter().find(|&x| x != k) == Some(j) {
                out.push((content.join(rel), kept(content, r, j, rel)));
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
        let done = if on {
            if !here.is_file() || kept.exists() {
                continue;
            }
            shift(&here, &kept).inspect(|()| {
                if let Some(top) = moving
                    .iter()
                    .map(|p| content.join(p))
                    .find(|p| here.starts_with(p))
                {
                    prune(&here, &top);
                }
            })
        } else {
            if !kept.is_file() {
                continue;
            }
            swap(&here, &kept)
        };
        // (one that cannot move: those before it go back, and the switch is refused as a
        // whole rather than leaving them half moved)
        if let Err(e) = done {
            undo(Held(held, on));
            return Err(e);
        }
        held.push((here, kept));
    }
    Ok(Held(held, on))
}

/// After the paths moved: the other mods' versions are in the content folder again, and the
/// originals that came back wait where those mods keep them.
pub(super) fn after(held: &Held, j: &mut Journal) -> anyhow::Result<()> {
    let Held(files, on) = held;
    for (here, kept) in files {
        if *on {
            j.swap(here, kept)?;
        } else {
            j.shift(kept, here)?;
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
