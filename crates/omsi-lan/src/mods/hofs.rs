//! The depot files (`.hof`) of a dedicated server's AI buses, for the players who take mods from
//! it, used there in place of any of their own. The host tells each bus's depot file by name (`TRAF`'s numbers
//! section); a player who looked that name up in its own files found another file under it, or
//! none, and showed other signs. So the host serves the very file its bus uses (`offer`), else
//! the one of that name in the global `HOFs` folder, and a player fetches it once a session
//! (`fetched`) and draws the host's buses with it whatever it has itself.
//!
//! A depot file is a part of a mod like any other: it goes only as far as mods are passed on
//! (`upload::passing_on`) and its author allows it (`guard`), and a player asks only when they
//! take mods (`upload::taking`). What came is kept in memory, never written to the disk. The
//! request is `DEPOT`: the `HOF` of earlier versions wrote it there, and is refused.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A depot file larger than this is not one (the largest are a few hundred KB).
pub(super) const MAX_HOF: u64 = 4 << 20;

/// At most this many depot files are fetched from one host.
const MAX_FETCHES: usize = 64;

/// A folder with more files and folders than this is not looked through: it stays here.
const MAX_LISTED: usize = 50_000;

/// How long the word on a depot file holds before its folder is looked through again.
const JUDGED_FOR: Duration = Duration::from_secs(60);

/// A depot file of the host, and the bus (its file) that uses it.
#[derive(Clone)]
struct Offered {
    path: PathBuf,
    bus: Option<PathBuf>,
}

/// The host's depot files by name in lower case (the file name without `.hof`).
static OFFERED: Mutex<Option<HashMap<String, Offered>>> = Mutex::new(None);

/// May the depot file go, and since when that is known (`may_go`).
static JUDGED: Mutex<Option<HashMap<PathBuf, (Instant, bool)>>> = Mutex::new(None);

/// A player's fetches in the session they are of: the file, once here, or None when the host had
/// none to give. Another session (another host, in the same process: the phone's launcher and
/// game are one) starts afresh.
static FETCHED: Mutex<Option<(u64, HashMap<String, Fetch>)>> = Mutex::new(None);

/// This session's fetches, the table emptied when it is another session's.
fn of_session(
    guard: &mut Option<(u64, HashMap<String, Fetch>)>,
    session: u64,
) -> &mut HashMap<String, Fetch> {
    if guard.as_ref().is_none_or(|(s, _)| *s != session) {
        *guard = Some((session, HashMap::new()));
    }
    &mut guard.as_mut().expect("set above").1
}

#[derive(Clone)]
enum Fetch {
    Asking,
    Have(Arc<[u8]>),
    None,
}

/// A depot file name as it may travel: a file name without its extension, no folder.
fn valid(name: &str) -> Option<String> {
    let n = name.trim();
    let ok = !n.is_empty()
        && n.len() <= 128
        && n != "."
        && n != ".."
        && !n
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\0') || c.is_control());
    ok.then(|| n.to_lowercase())
}

/// The host: `path` is the depot file its AI bus of depot `name` uses (`bus`: that bus's file);
/// a player asking for `name` gets that file, if it may go.
pub fn offer(name: &str, path: &Path, bus: &Path) {
    let Some(key) = valid(name) else { return };
    let mut guard = OFFERED.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if !map.contains_key(&key) {
        let (path, bus) = (path.to_path_buf(), Some(bus.to_path_buf()));
        map.insert(key, Offered { path, bus });
    }
}

/// The host's file for depot `name`: its bus's own, else `HOFs/<name>.hof` of the content.
fn served(name: &str) -> Option<Offered> {
    let key = valid(name)?;
    let offered = OFFERED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&key).cloned());
    offered
        .or_else(|| {
            let (_, path) = omsi_cfg::find_in_roots(&format!("HOFs/{}.hof", name.trim()))?;
            Some(Offered { path, bus: None })
        })
        .filter(|o| {
            let ext = o.path.extension();
            ext.is_some_and(|e| e.eq_ignore_ascii_case("hof"))
        })
}

/// The models in `dir` and below; None when it holds too much to be looked through.
fn models_in(dir: &Path) -> Option<Vec<PathBuf>> {
    let (mut out, mut dirs, mut seen) = (Vec::new(), vec![dir.to_path_buf()], 0);
    while let Some(d) = dirs.pop() {
        for (name, is_dir) in omsi_cfg::vfs::list_dir(&d).unwrap_or_default() {
            seen += 1;
            if seen > MAX_LISTED {
                return None;
            }
            let p = d.join(name);
            if is_dir {
                dirs.push(p);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("o3d")) {
                out.push(p);
            }
        }
    }
    Some(out)
}

/// Why the depot file `o` (`data`) may not go to other players, if it may not. It is judged
/// with the folder it lies in: a protected or paid model there keeps it back too. One in the
/// shared `HOFs` goes by the word of the bus that uses it (`also`), or of a file there.
fn kept_back(root: &Path, o: &Offered, data: &[u8]) -> Option<String> {
    use super::guard;
    let mut files = vec![(o.path.clone(), super::sha256_of(data))];
    files.extend(o.bus.iter().map(|b| (b.clone(), String::new())));
    let rel_of = |p: &Path| super::bus_files::relative(root, p);
    let Some(own) = rel_of(&o.path) else {
        return Some("it lies outside the content's folders".into());
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    for (p, _) in &files {
        let Some(rel) = rel_of(p).filter(|r| !guard::group_of(r).starts_with("hofs")) else {
            continue;
        };
        dirs.extend(guard::folder_on_disk(&rel, p).filter(|d| !dirs.contains(d)));
    }
    for d in &dirs {
        let Some(models) = models_in(d) else {
            return Some(format!("{} holds too much to be checked", d.display()));
        };
        files.extend(models.into_iter().map(|p| (p, String::new())));
    }
    let files: Vec<(String, PathBuf, String)> = files
        .into_iter()
        .filter_map(|(p, sha)| Some((rel_of(&p)?, p, sha)))
        .collect();
    let kept = guard::kept(
        files.iter().map(|(rel, source, sha256)| guard::File {
            rel,
            source,
            sha256,
        }),
        &guard::Packs::installed(),
    );
    kept.get(&guard::group_of(&own)).map(ToString::to_string)
}

/// May the depot file `o` (`data`) go to other players? (Its folder is looked through once in
/// `JUDGED_FOR`, however often it is asked for.)
fn may_go(root: &Path, name: &str, o: &Offered, data: &[u8]) -> bool {
    let judged = || JUDGED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, ok)) = judged().as_ref().and_then(|j| j.get(&o.path)) {
        if at.elapsed() < JUDGED_FOR {
            return *ok;
        }
    }
    let why = kept_back(root, o, data);
    if let Some(why) = &why {
        log::info!("depot file {name} is not passed on: {why}");
    }
    judged()
        .get_or_insert_with(HashMap::new)
        .insert(o.path.clone(), (Instant::now(), why.is_none()));
    why.is_none()
}

/// The host's answer to `DEPOT <name>`: `OK <len>` and the file, or `ERR`.
pub(super) fn answer(root: &Path, name: &str, out: &mut impl Write) -> std::io::Result<()> {
    if !super::upload::passing_on() {
        return writeln!(out, "ERR {}", super::failure::says::STAYS);
    }
    // (as every file sent: never one that resolves outside the content's folders)
    let trusted = |o: &Offered| super::server_fleet::trusted_source(root, &o.path);
    let Some(o) = served(name).filter(trusted) else {
        return writeln!(out, "ERR no depot file {name}");
    };
    match omsi_cfg::vfs::read_bounded(&o.path, MAX_HOF) {
        Ok(bytes) if may_go(root, name, &o, &bytes) => {
            writeln!(out, "OK {}", bytes.len())?;
            out.write_all(&bytes)
        }
        Ok(_) => writeln!(out, "ERR its author has not allowed it to be passed on"),
        Err(_) => writeln!(out, "ERR the depot file cannot be read"),
    }
}

/// A player: the host's depot file `name`, once fetched. The first ask starts the fetch in the
/// background; until it is here (or when the host has none) None, and the caller's own lookup
/// stands in. Nothing is asked for by a player who takes no mods here.
fn fetched(name: &str) -> Option<Arc<[u8]>> {
    if !super::upload::taking() {
        return None;
    }
    let key = valid(name)?;
    let (host, session) = super::upload::host()?;
    let mut guard = FETCHED.lock().unwrap_or_else(|e| e.into_inner());
    let map = of_session(&mut guard, session);
    match map.get(&key) {
        Some(Fetch::Have(p)) => return Some(p.clone()),
        Some(Fetch::Asking | Fetch::None) => return None,
        None => {}
    }
    // (a map has a few depot files: a host naming more gets no more fetches)
    if map.len() >= MAX_FETCHES {
        return None;
    }
    map.insert(key.clone(), Fetch::Asking);
    drop(guard);
    let name = name.trim().to_string();
    std::thread::spawn(move || {
        let state = match fetch(host, session, &name) {
            Ok(p) => {
                log::info!("depot file {name}: the host's taken ({} bytes)", p.len());
                Fetch::Have(p)
            }
            Err(e) => {
                log::info!(
                    "depot file {name}: not had from the host ({e}); this game's own is used"
                );
                Fetch::None
            }
        };
        // (kept only while its session is still the one: an answer from the last host is not
        // this one's)
        let mut guard = FETCHED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, map)) = guard.as_mut().filter(|(s, _)| *s == session) {
            map.insert(key, state);
        }
    });
    None
}

/// A player: has the host's answer about depot file `name` come (the file, or that it has
/// none)? Before, a lookup of our own stands in only for the moment.
fn settled(name: &str) -> bool {
    if !super::upload::taking() {
        return true;
    }
    let Some(key) = valid(name) else { return true };
    // (no host to ask: our own lookup is all there is)
    let Some((_, session)) = super::upload::host() else {
        return true;
    };
    let mut guard = FETCHED.lock().unwrap_or_else(|e| e.into_inner());
    let map = of_session(&mut guard, session);
    match map.get(&key) {
        Some(Fetch::Have(_) | Fetch::None) => true,
        Some(Fetch::Asking) => false,
        // (never asked: past the fetches one host gets)
        None => map.len() >= MAX_FETCHES,
    }
}

/// A player's depot file of a host's vehicle, kept in `cache` by `key` with whether it is final:
/// the host's file of `name` once it is here (`host` reads its bytes), else `own` (this game's lookup,
/// made once per key: kept as provisional while the host's answer is on its way, and final once
/// it has come). No name: `own`, final.
pub fn cached<K: std::hash::Hash + Eq + Clone, T: Clone, S: std::hash::BuildHasher>(
    cache: &mut hashbrown::HashMap<K, (T, bool), S>,
    key: K,
    name: Option<&str>,
    host: impl Fn(&[u8]) -> Option<T>,
    own: impl FnOnce() -> T,
) -> T {
    cached_with(cache, key, name, fetched, settled, host, own)
}

/// `cached`, with how the host's answer is asked for and known to have come.
fn cached_with<K: std::hash::Hash + Eq + Clone, T: Clone, S: std::hash::BuildHasher>(
    cache: &mut hashbrown::HashMap<K, (T, bool), S>,
    key: K,
    name: Option<&str>,
    fetched: impl Fn(&str) -> Option<Arc<[u8]>>,
    settled: impl Fn(&str) -> bool,
    host: impl Fn(&[u8]) -> Option<T>,
    own: impl FnOnce() -> T,
) -> T {
    let provisional = match cache.get(&key) {
        Some((t, true)) => return t.clone(),
        Some((t, false)) => Some(t.clone()),
        None => None,
    };
    if let Some(t) = name.and_then(&fetched).and_then(|p| host(&p)) {
        cache.insert(key, (t.clone(), true));
        return t;
    }
    let settled = name.is_none_or(&settled);
    let t = provisional.unwrap_or_else(own);
    cache.insert(key, (t.clone(), settled));
    t
}

/// Asks the host for depot file `name`: its bytes, checked as every file that comes.
fn fetch(host: std::net::SocketAddr, session: u64, name: &str) -> Result<Arc<[u8]>, String> {
    let (_raw, mut out, mut input) =
        super::failure::open(host, session).map_err(|e| e.to_string())?;
    writeln!(out, "DEPOT {}", super::server_fleet::hex_text(name))
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())?;
    let len = super::failure::reply(&mut input)
        .map_err(|e| e.to_string())?
        .ok_or("none")?;
    if len > MAX_HOF {
        return Err("too large".into());
    }
    let mut body = vec![0u8; len as usize];
    input.read_exact(&mut body).map_err(|e| e.to_string())?;
    let _ = writeln!(out, "BYE").and_then(|_| out.flush());
    super::quarantine::screen(&format!("{name}.hof"), &body)?;
    Ok(body.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_depot_name_is_a_file_name_only() {
        assert_eq!(valid(" Spandau 1986 ").as_deref(), Some("spandau 1986"));
        for bad in ["", "..", "../x", "a/b", "a\\b", "c:x", "a\nb"] {
            assert!(valid(bad).is_none(), "{bad:?}");
        }
    }

    /// While the host's file is on its way this game's own lookup stands in, made once; the
    /// host's file replaces it once here and is kept. Without a host the own one is final.
    #[test]
    fn the_own_lookup_stands_in_until_the_hosts_file_is_here() {
        use std::cell::Cell;
        let mut cache = hashbrown::HashMap::new();
        let (asked, here) = (Cell::new(0), Cell::new(false));
        let look = |cache: &mut hashbrown::HashMap<_, _>| {
            cached_with(
                cache,
                ("bus", "town"),
                Some("Town"),
                |_| here.get().then(|| Arc::from(&b"[name]"[..])),
                |_| here.get(),
                |_| Some(99),
                || {
                    asked.set(asked.get() + 1);
                    7
                },
            )
        };
        assert_eq!(look(&mut cache), 7, "on its way: our own");
        assert_eq!(look(&mut cache), 7);
        assert_eq!(asked.get(), 1, "our own looked up once");
        here.set(true);
        assert_eq!(look(&mut cache), 99, "the host's, once here");
        here.set(false);
        assert_eq!(look(&mut cache), 99, "and kept");
        assert_eq!(asked.get(), 1);
        let mut none = hashbrown::HashMap::new();
        assert_eq!(
            cached_with(
                &mut none,
                1,
                Some("Town"),
                |_| None,
                |_| true,
                |_| Some(99),
                || 7
            ),
            7
        );
        assert_eq!(
            none.get(&1),
            Some(&(7, true)),
            "the host has none: ours is final"
        );
    }

    /// Another session's fetches are not this one's: a file, a failure or the count.
    #[test]
    fn a_new_session_fetches_afresh() {
        let mut table = None;
        of_session(&mut table, 1).insert("town".into(), Fetch::None);
        assert!(of_session(&mut table, 1).contains_key("town"));
        assert!(of_session(&mut table, 2).is_empty());
    }

    fn answered(root: &Path, name: &str) -> String {
        let mut out = Vec::new();
        answer(root, name, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    fn judge_again() {
        *JUDGED.lock().unwrap() = None;
    }

    /// A bus with its own depot file and one in the shared `HOFs`.
    fn content(mark: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("omsi-hofs-{mark}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bus = dir.join("Vehicles").join(mark);
        std::fs::create_dir_all(bus.join("model")).unwrap();
        std::fs::create_dir_all(dir.join("HOFs")).unwrap();
        std::fs::write(bus.join("b.bus"), "[model]\nmodel\\model.cfg\n").unwrap();
        for name in [
            bus.join(format!("{mark}Own.hof")),
            dir.join(format!("HOFs/{mark}All.hof")),
        ] {
            std::fs::write(name, "[name]\nTown\n").unwrap();
        }
        for name in ["Own", "All"] {
            let folder = if name == "Own" {
                &bus
            } else {
                &dir.join("HOFs")
            };
            let file = folder.join(format!("{mark}{name}.hof"));
            offer(&format!("{mark}{name}"), &file, &bus.join("b.bus"));
        }
        (dir, bus)
    }

    const SENT: &str = "OK 12\n[name]\nTown\n";

    /// The bus's own depot file is served under its name; another name is not a path.
    #[test]
    fn the_host_serves_its_buses_depot_file() {
        let _turn = crate::mods::vehicles::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _travel = crate::mods::upload::let_buses_travel();
        let (dir, bus) = content("Served");
        assert_eq!(
            served("servedown").map(|o| o.path),
            Some(bus.join("ServedOwn.hof"))
        );
        assert_eq!(answered(&dir, "SERVEDOWN"), SENT);
        assert!(answered(&dir, "../ServedOwn").starts_with("ERR"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A depot file goes as every other file of a mod: with the terms agreed to, from a
    /// dedicated server, and only with its author's word.
    #[test]
    fn a_depot_file_goes_only_where_mods_are_passed_on_and_its_author_allows_it() {
        use crate::mods::upload;
        let _turn = crate::mods::vehicles::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _word = crate::mods::guard::needs_word_for_test();
        let (dir, bus) = content("Word");
        let yes = bus.join("openomsi-share.txt");
        std::fs::write(&yes, "share = yes\nalso = HOFs/WordAll.hof\n").unwrap();
        assert!(answered(&dir, "WordOwn").starts_with("ERR"), "no terms");
        {
            let _travel = upload::let_buses_travel();
            for name in ["WordOwn", "WordAll"] {
                assert_eq!(answered(&dir, name), SENT);
            }
            upload::passes_on(false);
            let hosted = answered(&dir, "WordOwn");
            upload::passes_on(true);
            assert!(hosted.starts_with("ERR"), "a player's game hosts");

            let refused = |why: &str| {
                judge_again();
                for name in ["WordOwn", "WordAll"] {
                    assert!(answered(&dir, name).starts_with("ERR"), "{name}: {why}");
                }
            };
            std::fs::write(bus.join("noshare.txt"), "").unwrap();
            refused("the author's marker");
            std::fs::remove_file(bus.join("noshare.txt")).unwrap();
            let mesh = bus.join("model/m.o3d");
            std::fs::write(&mesh, crate::mods::guard::tests::PROTECTED).unwrap();
            refused("a protected model in its folder");
            std::fs::remove_file(&mesh).unwrap();
            std::fs::remove_file(&yes).unwrap();
            refused("nobody allowed it");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A player who has not agreed to the terms, or takes nothing here, asks for nothing: their
    /// own file is final at once.
    #[test]
    fn a_player_who_takes_no_mods_asks_for_no_depot_file() {
        use crate::mods::upload;
        let _turn = crate::mods::vehicles::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        upload::remember_host("127.0.0.1:9".parse().unwrap(), 0x4f5);
        let asked = || {
            let table = FETCHED.lock().unwrap();
            table
                .as_ref()
                .is_some_and(|(s, m)| *s == 0x4f5 && !m.is_empty())
        };
        assert!(fetched("Town").is_none() && settled("Town"), "no terms");
        let _travel = upload::let_buses_travel();
        upload::take_from_host(false);
        assert!(fetched("Town").is_none() && settled("Town"), "not here");
        assert!(!asked());
        upload::take_from_host(true);
        assert!(!settled("Town") && fetched("Town").is_none());
        assert!(asked());
    }

    /// From a server to a player: the bytes come and stay in memory. An older game's request
    /// is refused, since it writes the file to the disk.
    #[test]
    fn a_depot_file_travels_without_touching_the_disk() {
        let _turn = crate::mods::vehicles::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _travel = crate::mods::upload::let_buses_travel();
        let (dir, _) = content("Travel");
        omsi_cfg::add_content_root(dir.clone());
        let (host, session) = crate::mods::upload::test_server();
        let came = fetch(host, session, "TravelOwn").unwrap();
        assert_eq!(&came[..], b"[name]\nTown\n");
        let old = crate::mods::server_fleet::hex_text("TravelOwn");
        let (_raw, mut out, mut input) = crate::mods::open(host, session).unwrap();
        writeln!(out, "HOF {old}").unwrap();
        out.flush().unwrap();
        assert!(crate::mods::read_reply(&mut input).is_err());
        omsi_cfg::remove_content_root(&dir);
        let on_disk = crate::mods::sandbox_base().map(|b| b.join("hofs"));
        assert!(on_disk.is_none_or(|d| !d.join(format!("{session:016x}")).exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
