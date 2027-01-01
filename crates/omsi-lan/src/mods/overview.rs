//! What a session's host answers to `GET /mods` (`omsi_net::ws::SessionMods`): the buses its
//! players drive, the map, what the map is built of and the traffic's vehicles, each with
//! whether this host passes it on to a player who lacks it - as `guard`, the terms
//! (`upload::agree`) and `share_maps` have decided, not judged here once more.

use super::*;
use omsi_cfg::share_permission::{self, Statement};
use omsi_net::ws::{SessionMod, SessionMods};

#[derive(Copy, Clone)]
enum Bucket {
    Parts,
    Traffic,
    Sounds,
}

#[derive(Default)]
struct State {
    epoch: u64,
    source: ModSource,
    vehicles: Vec<String>,
    /// The buses driven: (bus file, fingerprint).
    buses: Vec<(String, String)>,
    /// The folders of the list joining players are given (`collect`), with their sizes.
    passed_on: HashMap<String, u64>,
    /// The map's parts, traffic's vehicles and sound folders, once looked up.
    looked: Option<(Vec<SessionMod>, Vec<SessionMod>, Vec<SessionMod>)>,
    looking: bool,
    hashes: HashMap<String, String>,
    /// The folders still to be hashed, and all that ever were to be.
    to_hash: Vec<String>,
    hash_seen: HashSet<String>,
    hashing: bool,
}

impl State {
    fn queue_hash(&mut self, folder: String) {
        let room = self.hash_seen.len() < 4 * omsi_net::ws::MOST;
        if room && self.hash_seen.insert(folder.to_lowercase()) {
            self.to_hash.push(folder);
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(State::default))
}

fn configured_vehicles() -> Vec<String> {
    let Some(list) = crate::server_cfg::SERVER_VEHICLES.get() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for v in list {
        let norm = v.replace('\\', "/");
        if !omsi_net::ws::plain_path(&norm) || !seen.insert(norm.to_lowercase()) {
            continue;
        }
        out.push(norm);
        if out.len() >= omsi_net::ws::MOST {
            break;
        }
    }
    out
}

/// A session opens: its host answers from now on.
pub(super) fn open(source: &ModSource) {
    let vehicles = configured_vehicles();
    with(|s| {
        let epoch = s.epoch.wrapping_add(1);
        *s = State {
            epoch,
            source: source.clone(),
            vehicles,
            ..Default::default()
        };
    });
    omsi_net::ws::answer_mods(answer);
}

#[cfg(test)]
pub(super) fn set_vehicles_for_test(vehicles: Vec<String>) {
    with(|s| {
        s.vehicles = vehicles
            .into_iter()
            .map(|v| v.replace('\\', "/"))
            .filter(|v| omsi_net::ws::plain_path(v))
            .collect();
    });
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
    let (epoch, source, vehicles, buses, passed_on, looked, hashes, hashes_ready, look, hash) =
        with(|s| {
            let look = s.looked.is_none() && !std::mem::replace(&mut s.looking, true);
            let driven: Vec<String> = s
                .buses
                .iter()
                .filter_map(|(b, _)| omsi_net::ws::mod_folder(b))
                .collect();
            for folder in driven {
                s.queue_hash(folder);
            }
            let hash = s.looked.is_some() && !s.hashing && !s.to_hash.is_empty();
            s.hashing |= hash;
            (
                s.epoch,
                s.source.clone(),
                s.vehicles.clone(),
                s.buses.clone(),
                s.passed_on.clone(),
                s.looked.clone(),
                s.hashes.clone(),
                s.looked.is_some() && !s.hashing,
                look,
                hash,
            )
        });
    // (a player's game that hosts passes nothing on)
    let sharing = upload::players_buses_travel() && source.passed_on;
    // (only once somebody asks, and not on the gateway's thread: it reads the whole map)
    if look {
        let map = source.map.clone();
        let own_bus = source.bus.clone();
        let list_vehicles = vehicles.clone();
        let spawned = std::thread::Builder::new()
            .name("session mods".into())
            .spawn(move || {
                let (parts, traffic, sounds, to_hash) =
                    used_by(&map, own_bus.as_deref(), &list_vehicles);
                with(|s| {
                    if s.epoch == epoch {
                        s.looked = Some((parts, traffic, sounds));
                        s.looking = false;
                        s.hashing = true;
                        for folder in to_hash {
                            s.queue_hash(folder);
                        }
                    }
                });
                hash_queued(epoch);
            });
        if spawned.is_err() {
            with(|s| {
                if s.epoch == epoch {
                    s.looking = false;
                }
            });
        }
    }
    if hash {
        let spawned = std::thread::Builder::new()
            .name("session mods".into())
            .spawn(move || hash_queued(epoch));
        if spawned.is_err() {
            with(|s| s.hashing = false);
        }
    }
    let ready = looked.is_some();
    let (mut parts, mut traffic, mut sounds) = looked.unwrap_or_default();
    for m in parts.iter_mut().chain(&mut traffic) {
        let key = m.path.to_lowercase();
        let size = passed_on.get(&key).filter(|_| sharing);
        m.share = size.is_some();
        m.bytes = size.copied().unwrap_or(0);
        m.hash = hashes.get(&key).cloned().unwrap_or_default();
    }
    for m in &mut sounds {
        m.hash = hashes
            .get(&m.path.to_lowercase())
            .cloned()
            .unwrap_or_default();
    }
    let map = source.map.replace('\\', "/");
    let group = guard::group_of(&map);
    let map_size = passed_on.get(&group).filter(|_| sharing);
    let said = folder_word(&group);
    let map_hash = omsi_net::ws::mod_folder(&map)
        .and_then(|f| hashes.get(&f.to_lowercase()).cloned())
        .unwrap_or_default();
    let vehicle_items = vehicles
        .iter()
        .map(|b| server_vehicle(b, &hashes))
        .collect();
    SessionMods {
        sharing,
        map: SessionMod {
            share: map_size.is_some(),
            bytes: map_size.copied().unwrap_or(0),
            path: map,
            author: said.author,
            link: said.link,
            hash: map_hash,
        },
        ready,
        hashes_ready: Some(hashes_ready),
        parts,
        traffic,
        sounds,
        buses: buses
            .iter()
            .map(|(b, fp)| bus(b, fp, sharing, &hashes))
            .collect(),
        vehicles: vehicle_items,
    }
}

/// Hashes what is queued until nothing is left of it, the buses players join with included.
fn hash_queued(epoch: u64) {
    let mut fresh = HashMap::new();
    loop {
        let next = with(|s| {
            if s.epoch != epoch {
                return None;
            }
            let next = (!s.to_hash.is_empty()).then(|| s.to_hash.remove(0));
            s.hashing = next.is_some();
            next
        });
        let Some(folder) = next else { break };
        let hash = omsi_net::ws::folder_hash(
            &folder,
            |p, len, mtime| {
                hash_remembered(&p.to_string_lossy())
                    .filter(|(l, m, _)| *l == len && *m == mtime)
                    .map(|(_, _, h)| h)
            },
            |p, len, mtime, h| {
                fresh.insert(
                    p.to_string_lossy().into_owned(),
                    (len, mtime, h.to_string()),
                );
            },
        );
        if let Some(hash) = hash {
            with(|s| {
                if s.epoch == epoch {
                    s.hashes.insert(folder.to_lowercase(), hash);
                }
            });
        }
    }
    save_hash_cache(&fresh);
}

fn server_vehicle(path: &str, hashes: &HashMap<String, String>) -> SessionMod {
    let group = guard::group_of(path);
    let said = folder_word(&group);
    let bytes = server_fleet::model_summary(path).map_or(0, |(_, sz)| sz);
    let hash = omsi_net::ws::mod_folder(path)
        .and_then(|f| hashes.get(&f.to_lowercase()).cloned())
        .unwrap_or_default();
    SessionMod {
        path: path.to_string(),
        share: false,
        bytes,
        author: said.author,
        link: said.link,
        hash,
    }
}

/// A bus somebody drives: passed on once this host has it whole (`vehicles::commit` took it, so
/// its author allows it).
fn bus(path: &str, fp: &str, sharing: bool, hashes: &HashMap<String, String>) -> SessionMod {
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
    let hash = omsi_net::ws::mod_folder(path)
        .and_then(|f| hashes.get(&f.to_lowercase()).cloned())
        .unwrap_or_default();
    SessionMod {
        path: path.to_string(),
        share: kept.is_some(),
        bytes: kept.map_or(0, |m| m.size()),
        author: said.author,
        link: said.link,
        hash,
    }
}

/// What the author of the folder `rel`, as it is installed here, says.
fn folder_word(rel: &str) -> Statement {
    omsi_cfg::find_in_roots(rel)
        .and_then(|(_, dir)| share_permission::in_folder(&dir))
        .unwrap_or_default()
}

fn pack_folder(rel: &str) -> Option<(String, String, Bucket)> {
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 {
        return None;
    }
    let bucket = match parts[0].to_ascii_lowercase().as_str() {
        "sceneryobjects" | "splines" => Bucket::Parts,
        "vehicles" | "trains" => Bucket::Traffic,
        "sound" | "sounds" | "announcements" => Bucket::Sounds,
        _ => return None,
    };
    let path = format!("{}/{}", parts[0], parts[1]);
    Some((path.to_lowercase(), path, bucket))
}

fn push_folder(
    seen: &mut HashSet<String>,
    parts: &mut Vec<SessionMod>,
    traffic: &mut Vec<SessionMod>,
    sounds: &mut Vec<SessionMod>,
    to_hash: &mut Vec<String>,
    hash_seen: &mut HashSet<String>,
    rel: &str,
) {
    let Some((key, path, bucket)) = pack_folder(rel) else {
        return;
    };
    if !seen.insert(key.clone()) {
        return;
    }
    let said = folder_word(&key);
    let list = match bucket {
        Bucket::Parts => parts,
        Bucket::Traffic => traffic,
        Bucket::Sounds => sounds,
    };
    if list.len() < omsi_net::ws::MOST {
        if hash_seen.insert(key) {
            to_hash.push(path.clone());
        }
        list.push(SessionMod {
            path,
            author: said.author,
            link: said.link,
            ..Default::default()
        });
    }
}

/// The folders of objects, splines, traffic vehicles and sounds `map` and `vehicles` use.
fn used_by(
    map: &str,
    own_bus: Option<&str>,
    vehicles: &[String],
) -> (
    Vec<SessionMod>,
    Vec<SessionMod>,
    Vec<SessionMod>,
    Vec<String>,
) {
    let t0 = Instant::now();
    let (files, _) = session_files(map, None, None, None);
    let mut seen: HashSet<String> = HashSet::new();
    let mut hash_seen: HashSet<String> = HashSet::new();
    let mut to_hash: Vec<String> = Vec::new();
    let mut add_hash = |p: &str| {
        if let Some(folder) = omsi_net::ws::mod_folder(p) {
            if hash_seen.insert(folder.to_lowercase()) {
                to_hash.push(folder);
            }
        }
    };
    add_hash(map);
    if let Some(b) = own_bus {
        add_hash(b);
    }
    let (mut parts, mut traffic, mut sounds) = (Vec::new(), Vec::new(), Vec::new());
    for (rel, _) in &files {
        push_folder(
            &mut seen,
            &mut parts,
            &mut traffic,
            &mut sounds,
            &mut to_hash,
            &mut hash_seen,
            rel,
        );
    }
    for bus in vehicles {
        let own_folder = omsi_net::ws::mod_folder(bus).map(|f| f.to_lowercase());
        if let Some(folder) = omsi_net::ws::mod_folder(bus) {
            if hash_seen.insert(folder.to_lowercase()) {
                to_hash.push(folder);
            }
        }
        if let Some((entries, _)) = server_fleet::model_summary(bus) {
            for rel in &entries {
                if pack_folder(rel).is_some_and(|(k, _, _)| Some(k) != own_folder) {
                    push_folder(
                        &mut seen,
                        &mut parts,
                        &mut traffic,
                        &mut sounds,
                        &mut to_hash,
                        &mut hash_seen,
                        rel,
                    );
                }
            }
        }
    }
    log::info!(
        "LAN mods: {map} uses {} folders of objects and splines, {} of vehicles and {} of sounds (looked up in {:.1} s)",
        parts.len(),
        traffic.len(),
        sounds.len(),
        t0.elapsed().as_secs_f64()
    );
    (parts, traffic, sounds, to_hash)
}

#[cfg(test)]
#[path = "overview_tests.rs"]
mod tests;
