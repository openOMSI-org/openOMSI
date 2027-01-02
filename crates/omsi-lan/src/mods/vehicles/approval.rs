//! An admin's word on each bus a dedicated server's players sent. Until an admin approves it a
//! bus is kept but goes to nobody - neither its list nor a file only it has. One the server has
//! itself, file for file, needs no word. A refused bus is removed, and not taken again.
//!
//! The words are kept beside the lists of the buses (`vehicles/approvals.json`), so they hold
//! after a restart; a store of before has none, and all its buses wait.

use super::*;
use omsi_cfg::share_permission::{self, Statement};
use std::collections::BTreeMap;

const FILE: &str = "approvals.json";
/// Refused buses remembered at most (made-up ones cannot fill the file; the oldest go).
const MOST_REFUSED: usize = 500;
/// As many of the buses the server has itself: one forgotten is approved anew when it comes.
const MOST_OWN: usize = 500;
/// Who approved those.
const OWN: &str = "the server has it";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Word {
    ok: bool,
    bus: String,
    by: String,
    /// Seconds since 1970.
    at: u64,
}

/// The words given, by the buses' fingerprints, and the files that may go by them.
#[derive(Debug, Default)]
pub(super) struct Words {
    given: BTreeMap<String, Word>,
    /// The files (SHA-256) of the approved buses.
    files: HashSet<String>,
    /// What the admins see (`mods`), until a bus comes, goes or gets a word.
    shown: Option<Vec<omsi_admin::ModView>>,
}

impl Words {
    pub(super) fn read(dir: &Path) -> Words {
        let given = std::fs::read(dir.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Words {
            given,
            ..Default::default()
        }
    }
}

/// The oldest words over the limits go, but the one just given on `fp`. An admin's yes stays.
fn forget_old(given: &mut BTreeMap<String, Word>, fp: &str) {
    for (most, one) in [
        (MOST_REFUSED, (|w: &Word| !w.ok) as fn(&Word) -> bool),
        (MOST_OWN, |w| w.ok && w.by == OWN),
    ] {
        let mut some: Vec<_> = given.iter().filter(|(_, w)| one(w)).collect();
        some.sort_by_key(|(f, w)| (*f == fp, w.at));
        let over = some.len().saturating_sub(most);
        let old: Vec<String> = some[..over].iter().map(|r| r.0.clone()).collect();
        given.retain(|f, _| !old.contains(f));
    }
}

impl Vehicles {
    /// A bus came or went, or got a word: what may go is worked out again.
    pub(super) fn judge_again(&mut self) {
        let given = &self.words.given;
        let approved = self
            .manifests
            .iter()
            .filter(|(fp, _)| given.get(fp).is_some_and(|w| w.ok));
        self.words.files = approved
            .flat_map(|(_, m)| m.entries.iter().map(|e| e.sha256.to_ascii_lowercase()))
            .collect();
        self.words.shown = None;
    }

    /// Did an admin approve the bus `fp`?
    pub(super) fn approved(&self, fp: &str) -> bool {
        self.words.given.get(fp).is_some_and(|w| w.ok)
    }

    fn give(&mut self, fp: &str, word: Word) -> Result<(), String> {
        let mut given = self.words.given.clone();
        given.insert(fp.to_string(), word);
        forget_old(&mut given, fp);
        // (written before it holds: a word that did not reach the disk is none)
        let file = self.dir.join(FILE);
        let tmp = file.with_extension("part");
        std::fs::write(&tmp, serde_json::to_vec(&given).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, &file))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        self.words.given = given;
        self.judge_again();
        Ok(())
    }
}

/// The word on the bus `fp`, if one was given.
pub(in crate::mods) fn word_on(fp: &str) -> Option<bool> {
    buses().word_on(fp)
}

/// May the bus `fp` go to other players?
pub(in crate::mods) fn may_go(fp: &str) -> bool {
    !buses().asks() || word_on(fp) == Some(true)
}

/// May the kept file `sha` go to other players: is it one of an approved bus?
pub(in crate::mods) fn file_may_go(sha: &str) -> bool {
    let b = buses();
    !b.asks()
        || b.lock()
            .as_ref()
            .is_some_and(|v| v.words.files.contains(&sha.to_ascii_lowercase()))
}

/// The bus `fp` (`m`) has come: whether it may go now. One this server has itself is approved.
pub(in crate::mods) fn came(fp: &str, m: &VehicleManifest) -> bool {
    buses().came(fp, m)
}

/// An admin's word on the bus whose fingerprint begins with `id` (as `mods` shows it).
pub fn decide(id: &str, ok: bool, by: &str) -> Result<String, String> {
    buses().decide(id, ok, by)
}

/// The buses of the store and those refused, for the admins: the ones that wait first.
pub fn mods() -> Vec<omsi_admin::ModView> {
    buses().mods()
}

/// Until it is dropped, this process's store asks for an admin's word, as the game's does.
#[cfg(test)]
pub(in crate::mods) struct Asks;

#[cfg(test)]
pub(in crate::mods) fn ask_for_test() -> Asks {
    buses().approval.store(true, Ordering::SeqCst);
    Asks
}

#[cfg(test)]
impl Drop for Asks {
    fn drop(&mut self) {
        buses().approval.store(false, Ordering::SeqCst);
    }
}

impl Buses {
    fn asks(&self) -> bool {
        self.approval.load(Ordering::SeqCst)
    }

    fn word_on(&self, fp: &str) -> Option<bool> {
        Some(self.lock().as_ref()?.words.given.get(fp)?.ok)
    }

    fn came(&self, fp: &str, m: &VehicleManifest) -> bool {
        if !self.asks() {
            return true;
        }
        if let Some(ok) = self.word_on(fp) {
            return ok;
        }
        let own = |e: &Entry| {
            omsi_cfg::find_in_roots(&e.path)
                .filter(|(r, _)| !omsi_cfg::is_sandbox(r))
                .and_then(|(_, p)| self.local_sha(&p, e.size))
                .is_some_and(|h| h.eq_ignore_ascii_case(&e.sha256))
        };
        m.entries.iter().all(own) && self.decide(fp, true, OWN).is_ok()
    }

    pub(super) fn decide(&self, id: &str, ok: bool, by: &str) -> Result<String, String> {
        let id = id.trim().to_ascii_lowercase();
        let (fp, bus) = {
            let mut g = self.lock();
            let v = g.as_mut().ok_or("this server keeps no buses")?;
            // (with or without the `v2-` before it)
            let named = |fp: &str| {
                fp == id
                    || (id.len() >= 8 && fp.split_once('-').is_some_and(|f| f.1.starts_with(&id)))
            };
            let kept = v.manifests.iter().map(|(fp, m)| (fp, &m.bus));
            let mut found: Vec<(String, String)> = kept
                .chain(v.words.given.iter().map(|(fp, w)| (fp, &w.bus)))
                .filter(|(fp, _)| named(fp))
                .map(|(fp, bus)| (fp.clone(), bus.clone()))
                .collect();
            found.sort();
            found.dedup_by(|a, b| a.0 == b.0);
            let [(fp, bus)] = found.as_slice() else {
                return Err(match found.len() {
                    0 => "no such mod (see the list of mods)".into(),
                    n => format!("{n} mods begin like that: give more of the number"),
                });
            };
            let word = Word {
                ok,
                bus: bus.clone(),
                by: omsi_admin::clean(by, 80),
                at: omsi_admin::unix_now(),
            };
            v.give(fp, word)?;
            (fp.clone(), bus.clone())
        };
        if !ok {
            self.forget_bus(&fp);
        }
        log::info!(
            "mods: {bus} ({fp}) {}",
            if ok { "approved" } else { "refused" }
        );
        Ok(format!("{bus} {}", if ok { "approved" } else { "refused" }))
    }

    pub(super) fn mods(&self) -> Vec<omsi_admin::ModView> {
        let mut g = self.lock();
        let Some(v) = g.as_mut() else {
            return Vec::new();
        };
        if let Some(shown) = &v.words.shown {
            return shown.clone();
        }
        let mut all: Vec<omsi_admin::ModView> = v
            .manifests
            .iter()
            .map(|(fp, m)| {
                let file = format!(
                    "{}/{}",
                    crate::mods::guard::group_of(&m.bus),
                    share_permission::FILE
                );
                let said = m
                    .entries
                    .iter()
                    .find(|e| e.path.eq_ignore_ascii_case(&file))
                    .and_then(|e| v.store.read(e).ok())
                    .map(|d| Statement::parse(&d))
                    .unwrap_or_default();
                let word = v.words.given.get(fp);
                omsi_admin::ModView {
                    id: fp.clone(),
                    bus: m.bus.clone(),
                    author: share_permission::clean_name(&said.author),
                    link: share_permission::clean_link(&said.link),
                    bytes: m.size(),
                    ok: word.map(|w| w.ok),
                    by: word.map(|w| w.by.clone()).unwrap_or_default(),
                    from: Vec::new(),
                }
            })
            .collect();
        let refused = v.words.given.iter().filter(|(_, w)| !w.ok);
        all.extend(refused.map(|(fp, w)| omsi_admin::ModView {
            id: fp.clone(),
            bus: w.bus.clone(),
            ok: Some(false),
            by: w.by.clone(),
            ..Default::default()
        }));
        all.sort_by(|a, b| (&a.bus, &a.id).cmp(&(&b.bus, &b.id)));
        // (a refused one last: `None`, then approved, then refused)
        all.sort_by_key(|m| match m.ok {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        });
        v.words.shown = Some(all.clone());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player's game cannot fill the file, neither with refused buses nor with ever other
    /// selections of the server's own files.
    #[test]
    fn made_up_buses_do_not_fill_the_words() {
        let mut given = BTreeMap::new();
        let mut say = |fp: String, ok, by: &str, at| {
            let (bus, by) = (String::new(), by.to_string());
            given.insert(fp.clone(), Word { ok, bus, by, at });
            forget_old(&mut given, &fp);
            given.len()
        };
        for n in 0..2 * MOST_OWN {
            say(format!("admin-{n}"), true, "an admin", 0);
        }
        for n in 0..MOST_OWN + 20 {
            say(format!("own-{n}"), true, OWN, 5);
            say(format!("no-{n}"), false, "an admin", n as u64);
        }
        // (the word just given stays, whatever the clock says)
        assert_eq!(say("a".into(), true, OWN, 1), 3 * MOST_OWN + MOST_REFUSED);
        assert!(given.contains_key("a") && given.contains_key("admin-0"));
        assert!(!given.contains_key("no-0") && given.contains_key("no-519"));
    }
}
