//! What a session's host tells of its mods (`GET /mods`), with which of them are installed here;
//! and what the author of a mod installed here says about passing it on.

use crate::{Answer, arg};
use omsi_cfg::share_permission::{self, clean_link, clean_name};
use omsi_net::ws::{SessionMod, folder_hash, is_folder_hash, mod_folder};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_CACHE: usize = 4096;
const MAX_QUEUE: usize = 512;

#[derive(Default)]
struct HashState {
    entries: HashMap<String, (Instant, String)>,
    pending: HashSet<String>,
    queue: VecDeque<String>,
    running: bool,
}

static LOCAL_HASHES: Mutex<Option<HashState>> = Mutex::new(None);

fn with_cache<T>(f: impl FnOnce(&mut HashState) -> T) -> T {
    f(LOCAL_HASHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashState::default))
}

fn cached_or_queue(folder: &str, refresh: bool) -> Option<String> {
    let key = folder.to_lowercase();
    let (result, spawn) = with_cache(|s| {
        if refresh {
            s.entries.remove(&key);
        }
        if let Some((at, hash)) = s.entries.get(&key) {
            if at.elapsed() < CACHE_TTL {
                return (Some(hash.clone()), false);
            }
            s.entries.remove(&key);
        }
        if !s.pending.contains(&key) {
            if s.queue.len() >= MAX_QUEUE {
                return (Some(String::new()), false);
            }
            s.pending.insert(key);
            s.queue.push_back(folder.to_string());
        }
        let spawn = if !s.running && !s.queue.is_empty() {
            s.running = true;
            true
        } else {
            false
        };
        (None, spawn)
    });
    if spawn {
        let spawned = std::thread::Builder::new()
            .name("mod-hash-check".into())
            .spawn(run_hash_worker);
        if spawned.is_err() {
            with_cache(|s| {
                s.running = false;
                s.pending.clear();
                s.queue.clear();
            });
        }
    }
    result
}

fn run_hash_worker() {
    // (both closures below reach it: one looks up, the other stores)
    let file_cache: RefCell<HashMap<(PathBuf, u64, u64), String>> = RefCell::default();
    loop {
        let next = with_cache(|s| {
            let next = s.queue.pop_front();
            s.running = next.is_some();
            next
        });
        let Some(folder) = next else { return };
        let computed = mod_folder(&folder)
            .and_then(|f| {
                folder_hash(
                    &f,
                    |p, len, mtime| {
                        let cache = file_cache.borrow();
                        cache.get(&(p.to_path_buf(), len, mtime)).cloned()
                    },
                    |p, len, mtime, h| {
                        let mut cache = file_cache.borrow_mut();
                        if cache.len() < 100_000 {
                            cache.insert((p.to_path_buf(), len, mtime), h.to_string());
                        }
                    },
                )
            })
            .unwrap_or_default();
        let key = folder.to_lowercase();
        with_cache(|s| {
            s.pending.remove(&key);
            if s.entries.len() >= MAX_CACHE {
                s.entries.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
                if s.entries.len() >= MAX_CACHE {
                    s.entries.clear();
                }
            }
            s.entries.insert(key, (Instant::now(), computed));
        });
    }
}

/// The commands about them.
pub(crate) fn answer(cmd: &str, args: &Value) -> Answer {
    match cmd {
        "session_mods" => session_mods(
            arg(args, "address")?,
            args.get("refresh")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        "mod_permission" => mod_permission(arg(args, "path")?),
        _ => Err(format!("unknown command {cmd}")),
    }
}

fn told(m: &SessionMod, refresh: bool) -> Value {
    let installed = omsi_cfg::find_in_roots(&m.path).is_some();
    let folder = mod_folder(&m.path).unwrap_or_default();
    let remote_hash = if is_folder_hash(&m.hash) {
        m.hash.as_str()
    } else {
        ""
    };
    let (status, local_hash) = if !installed {
        ("missing", String::new())
    } else if remote_hash.is_empty() || folder.is_empty() {
        ("installed", String::new())
    } else {
        match cached_or_queue(&folder, refresh) {
            Some(local) if local.is_empty() => ("installed", String::new()),
            Some(local) if local == remote_hash => ("match", local),
            Some(local) => ("mismatch", local),
            None => ("checking", String::new()),
        }
    };
    json!({
        "path": m.path,
        "folder": folder,
        "installed": installed,
        "status": status,
        "hash": remote_hash,
        "local_hash": local_hash,
        "share": m.share,
        "bytes": m.bytes,
        // (another machine's words: a plain name, a plain web address)
        "author": clean_name(&m.author),
        "link": clean_link(&m.link),
    })
}

/// The mods of the session whose gateway is at `address` (`server_query`'s `reached_at`).
fn session_mods(address: String, refresh: bool) -> Answer {
    let m = omsi_net::ws::query_mods(&address)?;
    let list = |l: &[SessionMod]| l.iter().map(|x| told(x, refresh)).collect::<Vec<_>>();
    Ok(json!({
        "sharing": m.sharing,
        "ready": m.ready,
        "hashes_ready": m.hashes_ready,
        "map": (!m.map.path.is_empty()).then(|| told(&m.map, refresh)),
        "parts": list(&m.parts),
        "traffic": list(&m.traffic),
        "sounds": list(&m.sounds),
        "buses": list(&m.buses),
        "vehicles": list(&m.vehicles),
    }))
}

/// May the mod `path` (a file of it, `Vehicles/<folder>/x.bus`, or its folder) be passed on? What
/// its author's file says; `said` is false where there is none, `paid` true for a paid add-on from
/// Steam, which never may. The game looks further before it
/// sends anything: a protected model never goes, nor a file nobody spoke for.
fn mod_permission(path: String) -> Answer {
    let path = path.replace('\\', "/");
    let folder: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).take(2).collect();
    if folder.len() < 2 || folder.contains(&"..") {
        return Err("no mod's path".into());
    }
    let rel = folder.join("/");
    let dir = omsi_cfg::find_in_roots(&rel).map(|(_, dir)| dir);
    let known = omsi_cfg::steam_dlc::Paid::installed();
    let paid = dir.as_deref().is_some_and(|d| known.in_folder(&rel, d));
    // (nobody but its publisher can speak for OMSI 2's own content)
    let word = dir
        .filter(|_| !known.is_base(&rel))
        .and_then(|dir| share_permission::in_folder(&dir));
    let said = word.is_some();
    let w = word.unwrap_or_default();
    Ok(
        json!({ "said": said, "paid": paid, "share": w.share && !paid, "author": w.author, "link": w.link }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_permission_is_what_its_author_says() {
        let content = std::env::temp_dir().join(format!("openomsi-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&content);
        for (bus, word) in [
            ("PermYes", Some("share = yes\nauthor = Ann")),
            ("PermNone", None),
            // (OMSI 2's own: nobody here can allow it)
            ("MAN_SD200", Some("share = yes")),
        ] {
            let dir = content.join("Vehicles").join(bus);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("a.bus"), "").unwrap();
            if let Some(w) = word {
                std::fs::write(dir.join(share_permission::FILE), w).unwrap();
            }
        }
        omsi_cfg::add_content_root(content.clone());
        let ask = |p: &str| mod_permission(p.into());
        let yes = ask("Vehicles\\PermYes\\a.bus").unwrap();
        assert_eq!(
            (&yes["share"], &yes["author"]),
            (&json!(true), &json!("Ann"))
        );
        for bus in ["PermNone", "MAN_SD200"] {
            let none = ask(&format!("Vehicles/{bus}/a.bus")).unwrap();
            assert_eq!(
                (&none["share"], &none["said"]),
                (&json!(false), &json!(false))
            );
        }
        assert!(ask("Vehicles").is_err() && ask("../Vehicles/x").is_err());
        let shown = told(
            &SessionMod {
                path: "Vehicles/PermYes/a.bus".into(),
                link: "javascript:alert(1)".into(),
                ..Default::default()
            },
            false,
        );
        assert_eq!(
            (&shown["installed"], &shown["status"], &shown["link"]),
            (&json!(true), &json!("installed"), &json!(""))
        );
        let other = format!("f1-{}", "11".repeat(32));
        let wait_status = |hash: &str| {
            let t0 = Instant::now();
            loop {
                let v = told(
                    &SessionMod {
                        path: "Vehicles/PermYes/a.bus".into(),
                        hash: hash.into(),
                        ..Default::default()
                    },
                    false,
                );
                if v["status"] != "checking" || t0.elapsed() > Duration::from_secs(5) {
                    return v;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let mismatch = wait_status(&other);
        assert_eq!(mismatch["status"], json!("mismatch"));
        assert_eq!(mismatch["folder"], json!("Vehicles/PermYes"));
        let local = mismatch["local_hash"].as_str().unwrap().to_string();
        assert!(is_folder_hash(&local));
        let matched = wait_status(&local);
        assert_eq!(matched["status"], json!("match"));
        omsi_cfg::remove_content_root(&content);
        let _ = std::fs::remove_dir_all(&content);
    }
}
