//! What a session's host answers to `GET /mods` (`omsi_net::ws::SessionMods`): the buses its
//! players drive, the map, what the map is built of and the traffic's vehicles, each with
//! whether this host passes it on to a player who lacks it - as `guard`, the terms
//! (`upload::agree`) and `share_maps` have decided, not judged here once more.

use super::*;
use omsi_cfg::share_permission::{self, Statement};
use omsi_net::ws::{SessionMod, SessionMods};

#[derive(Default)]
struct State {
    source: ModSource,
    /// The buses driven: (bus file, fingerprint).
    buses: Vec<(String, String)>,
    /// The folders of the list joining players are given (`collect`), with their sizes.
    passed_on: HashMap<String, u64>,
    /// The map's parts and the traffic's vehicles, once looked up.
    looked: Option<(Vec<SessionMod>, Vec<SessionMod>)>,
    looking: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(State::default))
}

/// A session opens: its host answers from now on.
pub(super) fn open(source: &ModSource) {
    with(|s| {
        *s = State {
            source: source.clone(),
            ..Default::default()
        }
    });
    omsi_net::ws::answer_mods(answer);
}

/// The list joining players are given was made.
pub(super) fn passes_on(m: &Manifest) {
    let mut folders: HashMap<String, u64> = HashMap::new();
    for e in &m.entries {
        *folders.entry(guard::group_of(&e.path)).or_default() += e.size;
    }
    with(|s| s.passed_on = folders);
}

/// The buses driven in the session now, with their fingerprints (about once a second).
pub fn driven<'a>(buses: impl Iterator<Item = (&'a str, &'a str)>) {
    let mut now: Vec<(String, String)> = buses
        .filter(|(b, _)| !b.is_empty())
        .map(|(b, fp)| (b.replace('\\', "/"), fp.to_string()))
        .collect();
    now.sort();
    now.dedup();
    with(|s| s.buses = now);
}

fn answer() -> SessionMods {
    let (source, buses, passed_on, looked, look) = with(|s| {
        let look = s.looked.is_none() && !std::mem::replace(&mut s.looking, true);
        (
            s.source.clone(),
            s.buses.clone(),
            s.passed_on.clone(),
            s.looked.clone(),
            look,
        )
    });
    // (a player's game that hosts passes nothing on)
    let sharing = upload::players_buses_travel() && source.passed_on;
    // (only once somebody asks, and not on the gateway's thread: it reads the whole map)
    if look {
        let map = source.map.clone();
        let spawned = std::thread::Builder::new()
            .name("session mods".into())
            .spawn(move || {
                let found = used_by(&map);
                with(|s| {
                    // (another session may have opened meanwhile)
                    if s.source.map == map {
                        s.looked = Some(found);
                    }
                    s.looking = false;
                });
            });
        if spawned.is_err() {
            with(|s| s.looking = false);
        }
    }
    let ready = looked.is_some();
    let (mut parts, mut traffic) = looked.unwrap_or_default();
    for m in parts.iter_mut().chain(&mut traffic) {
        let size = passed_on.get(&m.path.to_lowercase()).filter(|_| sharing);
        m.share = size.is_some();
        m.bytes = size.copied().unwrap_or(0);
    }
    let map = source.map.replace('\\', "/");
    let group = guard::group_of(&map);
    let map_size = passed_on.get(&group).filter(|_| sharing);
    let said = folder_word(&group);
    SessionMods {
        sharing,
        map: SessionMod {
            share: map_size.is_some(),
            bytes: map_size.copied().unwrap_or(0),
            path: map,
            author: said.author,
            link: said.link,
        },
        ready,
        parts,
        traffic,
        buses: buses.iter().map(|(b, fp)| bus(b, fp, sharing)).collect(),
    }
}

/// A bus somebody drives: passed on once this host has it whole (`vehicles::commit` took it, so
/// its author allows it).
fn bus(path: &str, fp: &str, sharing: bool) -> SessionMod {
    let kept =
        vehicles::manifest(fp).filter(|_| sharing && vehicles::vetted() && vehicles::may_go(fp));
    let mut said = folder_word(&guard::group_of(path));
    if let Some(m) = &kept {
        let word = format!("{}/{}", guard::group_of(&m.bus), share_permission::FILE);
        let theirs = m
            .entries
            .iter()
            .find(|e| e.path.eq_ignore_ascii_case(&word))
            .and_then(|e| vehicles::blob(&e.sha256));
        if let Some(data) = theirs {
            said = Statement::parse(&data);
        }
    }
    SessionMod {
        path: path.to_string(),
        share: kept.is_some(),
        bytes: kept.map_or(0, |m| m.size()),
        author: said.author,
        link: said.link,
    }
}

/// What the author of the folder `rel`, as it is installed here, says.
fn folder_word(rel: &str) -> Statement {
    omsi_cfg::find_in_roots(rel)
        .and_then(|(_, dir)| share_permission::in_folder(&dir))
        .unwrap_or_default()
}

/// The folders of objects and splines `map` is built of, and those of its traffic's vehicles.
fn used_by(map: &str) -> (Vec<SessionMod>, Vec<SessionMod>) {
    let t0 = Instant::now();
    let (files, _) = session_files(map, None, None, None);
    let mut seen: HashSet<String> = HashSet::new();
    let (mut parts, mut traffic) = (Vec::new(), Vec::new());
    for (rel, _) in &files {
        let group = guard::group_of(rel);
        let vehicle = match group.split_once('/').map(|(top, _)| top) {
            Some("sceneryobjects" | "splines") => false,
            Some("vehicles" | "trains") => true,
            _ => continue,
        };
        if !seen.insert(group.clone()) {
            continue;
        }
        let said = folder_word(&group);
        // (as its files spell it)
        let path: Vec<&str> = rel.split('/').take(2).collect();
        let list = if vehicle { &mut traffic } else { &mut parts };
        if list.len() < omsi_net::ws::MOST {
            list.push(SessionMod {
                path: path.join("/"),
                author: said.author,
                link: said.link,
                ..Default::default()
            });
        }
    }
    log::info!(
        "LAN mods: {map} uses {} folders of objects and splines and {} of vehicles (looked up in {:.1} s)",
        parts.len(),
        traffic.len(),
        t0.elapsed().as_secs_f64()
    );
    (parts, traffic)
}

#[cfg(test)]
#[path = "overview_tests.rs"]
mod tests;
