//! OMSI 2 from the player's own Steam account (`omsi-steam`), for the Setup page.
//!
//! The page asks `steam_status` about twice a second while it is open. A sign-in
//! (`steam_login`) and a download (`steam_download`) run on threads of their own; the status
//! says where they are: the QR code to show, "scanned", what Steam Guard asks after a password,
//! how far the download is. The sign-in (never the password) is kept in `~/.openomsi/steam.json` (readable by the player alone) for the next time.

use crate::arg;
use omsi_launcher_lib as core;
use omsi_steam::{Depot, LoginEvent, OMSI2_APP, Progress, Session, auth};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Answer = Result<Value, String>;

#[derive(Default)]
struct State {
    /// idle, waiting (a code shown), scanned, failed
    login: &'static str,
    qr: Option<String>,
    /// The code's link (an app can draw the code itself, a phone can open it).
    qr_url: Option<String>,
    /// A sign-in with a password: how Steam Guard lets the player confirm it (empty until
    /// Steam has said so).
    guard: Option<Vec<&'static str>>,
    /// The Steam Guard code typed, until the sign-in takes it.
    code: Option<String>,
    wrong_code: bool,
    login_error: Option<String>,
    login_cancel: Option<Arc<AtomicBool>>,
    /// The depots of the account (asked for once a sign-in is there).
    library: Option<Vec<Depot>>,
    download: Option<Download>,
}

struct Download {
    folder: PathBuf,
    /// preparing, downloading, done, failed, cancelled
    state: &'static str,
    message: String,
    progress: Arc<Progress>,
    started: Instant,
    finished: Option<f64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(held.get_or_insert_with(|| State {
        login: "idle",
        ..State::default()
    }))
}

/// The sign-in, in the settings folder (#3172: the one chosen for this installation).
fn account_path() -> PathBuf {
    core::data_dir().join("steam.json")
}

/// Where a download goes unless the page says otherwise.
fn default_folder() -> PathBuf {
    core::data_dir().join("OMSI 2")
}

fn err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

pub fn answer(cmd: &str, args: &Value) -> Answer {
    match cmd {
        "status" => status(),
        "login" => login(),
        "login_password" => login_password(args),
        "login_code" => login_code(arg(args, "code")?),
        "login_cancel" => login_cancel(),
        "logout" => logout(),
        "library" => library(arg::<Option<bool>>(args, "refresh")?.unwrap_or(false)),
        "download" => download(
            arg::<Option<String>>(args, "folder")?.unwrap_or_default(),
            arg::<String>(args, "language")?,
            arg::<Option<Vec<u32>>>(args, "dlc")?.unwrap_or_default(),
        ),
        "cancel" => cancel(),
        _ => Err(format!("unknown command steam_{cmd}")),
    }
}

pub fn status() -> Answer {
    if !omsi_steam::CONTENT_DOWNLOADS_ENABLED {
        return Ok(json!({
            "available": false,
            "disabled_reason": omsi_steam::CONTENT_DOWNLOADS_DISABLED_REASON,
            "default_folder": default_folder(),
            "account": null,
            "login": "disabled",
            "qr": null,
            "qr_url": null,
            "download": null,
        }));
    }
    let account = auth::load_account(&account_path())
        .ok()
        .flatten()
        .map(|a| a.account_name);
    Ok(with(|s| {
        let download = s.download.as_ref().map(|d| {
            let p = &d.progress;
            let secs = d
                .finished
                .unwrap_or_else(|| d.started.elapsed().as_secs_f64())
                .max(0.1);
            json!({
                "folder": d.folder,
                "state": d.state,
                "message": d.message,
                "done": p.done.load(Ordering::Relaxed),
                "total": p.total.load(Ordering::Relaxed),
                "rate": p.fetched.load(Ordering::Relaxed) as f64 / secs,
                "seconds": secs,
            })
        });
        json!({
            "available": true,
            "account": account,
            "login": s.login,
            "qr": s.qr,
            "qr_url": s.qr_url,
            "guard": s.guard,
            "wrong_code": s.wrong_code,
            "login_error": s.login_error,
            "download": download,
            "default_folder": default_folder(),
        })
    }))
}

/// Starts a QR sign-in (a running one is left as it is).
pub fn login() -> Answer {
    start_login(None)
}

/// Starts a sign-in with the account's name and password (a running one is left as it is).
pub fn login_password(args: &Value) -> Answer {
    let name: String = arg(args, "name")?;
    start_login(Some((name.trim().to_string(), arg(args, "password")?)))
}

/// The Steam Guard code of a sign-in with a password.
pub fn login_code(code: String) -> Answer {
    with(|s| {
        s.code = Some(code.trim().to_uppercase());
        s.wrong_code = false;
    });
    status()
}

fn start_login(password: Option<(String, String)>) -> Answer {
    omsi_steam::ensure_content_downloads_enabled().map_err(err)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let started = with(|s| {
        if matches!(s.login, "waiting" | "scanned") {
            return false;
        }
        s.login = "waiting";
        s.qr = None;
        s.qr_url = None;
        s.guard = password.is_some().then(Vec::new);
        s.code = None;
        s.wrong_code = false;
        s.login_error = None;
        s.login_cancel = Some(cancel.clone());
        true
    });
    if started {
        std::thread::Builder::new()
            .name("steam sign-in".into())
            .spawn(move || {
                let device = format!("openOMSI on {}", std::env::consts::OS);
                let on = |e: LoginEvent| match e {
                    LoginEvent::Code(url) => {
                        let svg = omsi_steam::qr_svg(url).ok();
                        with(|s| {
                            s.qr = svg;
                            s.qr_url = Some(url.to_string());
                        });
                    }
                    LoginEvent::Scanned => with(|s| s.login = "scanned"),
                    LoginEvent::Guard(ways) => {
                        with(|s| s.guard = Some(ways.iter().map(|g| g.name()).collect()));
                    }
                    LoginEvent::WrongCode => with(|s| s.wrong_code = true),
                };
                let r = match &password {
                    None => omsi_steam::qr_login(&device, &cancel, on),
                    Some((name, password)) => {
                        let code = || with(|s| s.code.take());
                        omsi_steam::password_login(&device, name, password, &cancel, code, on)
                    }
                }
                .and_then(|a| {
                    // the token must log on before it is kept
                    let s = Session::logon(&a)?;
                    s.cm.close();
                    auth::save_account(&account_path(), &a)?;
                    Ok(())
                });
                with(|s| {
                    s.qr = None;
                    s.qr_url = None;
                    s.guard = None;
                    s.code = None;
                    s.login_cancel = None;
                    s.library = None;
                    match r {
                        Ok(()) => s.login = "idle",
                        Err(e) if cancel.load(Ordering::Relaxed) => {
                            let _ = e;
                            s.login = "idle";
                        }
                        Err(e) => {
                            core::log_to_file(&format!("steam sign-in: {e:#}"));
                            s.login = "failed";
                            s.login_error = Some(err(e));
                        }
                    }
                });
            })
            .map_err(|e| e.to_string())?;
    }
    status()
}

pub fn login_cancel() -> Answer {
    with(|s| {
        if let Some(c) = &s.login_cancel {
            c.store(true, Ordering::Relaxed);
        }
    });
    status()
}

pub fn logout() -> Answer {
    match std::fs::remove_file(account_path()) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    with(|s| s.library = None);
    status()
}

fn session() -> Result<Session, String> {
    let account = auth::load_account(&account_path())
        .map_err(err)?
        .ok_or_else(|| "Not signed in to Steam.".to_string())?;
    Session::logon(&account).map_err(|e| {
        if e.downcast_ref::<auth::LogonError>()
            .is_some_and(|l| l.expired())
        {
            "The Steam sign-in has expired: sign in again.".to_string()
        } else {
            err(e)
        }
    })
}

/// What the account has of OMSI 2: the base game and every DLC (owned or not), with the
/// sizes per language.
pub fn library(refresh: bool) -> Answer {
    omsi_steam::ensure_content_downloads_enabled().map_err(err)?;
    let cached = with(|s| if refresh { None } else { s.library.clone() });
    let depots = match cached {
        Some(d) => d,
        None => {
            let mut s = session()?;
            let owns = s.owned.apps.contains(&OMSI2_APP);
            let d = s.depots(OMSI2_APP).map_err(err)?;
            s.cm.close();
            if !owns {
                return Ok(json!({ "owned": false }));
            }
            with(|st| st.library = Some(d.clone()));
            d
        }
    };
    let mut languages: Vec<String> = depots.iter().filter_map(|d| d.language.clone()).collect();
    languages.sort();
    languages.dedup();
    let size = |pick: &dyn Fn(&Depot) -> bool| -> Value {
        let mut m = serde_json::Map::new();
        m.insert(
            "".into(),
            json!(
                depots
                    .iter()
                    .filter(|d| pick(d) && d.language.is_none())
                    .map(|d| d.size)
                    .sum::<u64>()
            ),
        );
        for l in &languages {
            m.insert(
                l.clone(),
                json!(
                    depots
                        .iter()
                        .filter(|d| pick(d) && d.language.as_deref() == Some(l))
                        .map(|d| d.size)
                        .sum::<u64>()
                ),
            );
        }
        Value::Object(m)
    };
    let mut dlc: Vec<(u32, String, bool)> = Vec::new();
    for d in &depots {
        if let Some(a) = d.dlc_app
            && !dlc.iter().any(|x| x.0 == a)
        {
            dlc.push((
                a,
                d.dlc_name.clone().unwrap_or_else(|| format!("DLC {a}")),
                d.owned,
            ));
        }
    }
    dlc.sort_by_key(|x| (!x.2, x.1.to_lowercase()));
    let dlc: Vec<Value> = dlc
        .iter()
        .map(|(a, name, owned)| json!({ "app": a, "name": name, "owned": owned, "size": size(&|d: &Depot| d.dlc_app == Some(*a)) }))
        .collect();
    Ok(
        json!({ "owned": true, "languages": languages, "base": size(&|d: &Depot| d.dlc_app.is_none()), "dlc": dlc }),
    )
}

/// Downloads the base game and the DLC in `dlc` in `language` into `folder` (empty: the
/// default one), then makes it the OMSI 2 folder.
pub fn download(folder: String, language: String, dlc: Vec<u32>) -> Answer {
    omsi_steam::ensure_content_downloads_enabled().map_err(err)?;
    let folder = if folder.trim().is_empty() {
        default_folder()
    } else {
        PathBuf::from(folder.trim())
    };
    // (our own folder, perhaps filled before downloads were marked)
    if folder == default_folder() {
        omsi_steam::download::mark(&folder).map_err(err)?;
    }
    omsi_steam::download::check_target(&folder).map_err(err)?;
    let progress = Arc::new(Progress::default());
    let busy = with(|s| {
        if s.download
            .as_ref()
            .is_some_and(|d| matches!(d.state, "preparing" | "downloading"))
        {
            return true;
        }
        s.download = Some(Download {
            folder: folder.clone(),
            state: "preparing",
            message: String::new(),
            progress: progress.clone(),
            started: Instant::now(),
            finished: None,
        });
        false
    });
    if busy {
        return Err("A Steam download is running already.".into());
    }
    std::thread::Builder::new()
        .name("steam download".into())
        .spawn(move || {
            let r = run_download(&folder, &language, &dlc, &progress);
            with(|s| {
                let Some(d) = s.download.as_mut() else { return };
                d.finished = Some(d.started.elapsed().as_secs_f64());
                match r {
                    Ok(msg) => {
                        d.state = "done";
                        d.message = msg;
                    }
                    Err(_) if progress.cancel.load(Ordering::Relaxed) => d.state = "cancelled",
                    Err(e) => {
                        core::log_to_file(&format!("steam download: {e}"));
                        d.state = "failed";
                        d.message = e;
                    }
                }
            });
        })
        .map_err(|e| e.to_string())?;
    status()
}

fn set_state(state: &'static str) {
    with(|s| {
        if let Some(d) = s.download.as_mut() {
            d.state = state;
        }
    });
}

fn run_download(
    folder: &std::path::Path,
    language: &str,
    dlc: &[u32],
    progress: &Progress,
) -> Result<String, String> {
    let mut s = session()?;
    let all = s.depots(OMSI2_APP).map_err(err)?;
    let chosen = omsi_steam::selection(&all, language, dlc);
    if chosen.is_empty() {
        return Err("This Steam account does not own OMSI 2.".into());
    }
    let (cdn, jobs) = s.prepare(&chosen).map_err(err)?;
    s.cm.close();
    set_state("downloading");
    // which files are paid add-ons, so that they never go to other players; before the first
    // of them is there
    omsi_steam::download::check_target(folder).map_err(err)?;
    omsi_steam::download::mark(folder).map_err(err)?;
    let of = |dlc: bool| {
        let depots = chosen.iter().zip(&jobs);
        depots
            .filter(move |(d, _)| d.dlc_app.is_some() == dlc)
            .flat_map(|(_, j)| &j.manifest.files)
            .filter(|f| f.flags & omsi_steam::content::FLAG_DIRECTORY == 0)
    };
    omsi_cfg::steam_dlc::note(
        folder,
        of(true).map(|f| (f.name.as_str(), f.size, f.sha.as_slice())),
        of(false).map(|f| f.name.as_str()),
    )
    .map_err(|e| e.to_string())?;
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(4, 16))
        .unwrap_or(8);
    let report =
        omsi_steam::download::download(&cdn, &jobs, folder, threads, progress).map_err(err)?;
    // the folder becomes the OMSI 2 the launcher plays
    let _one = crate::CONFIG_WRITE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut c = core::load_config();
    c.root = folder.to_string_lossy().into_owned();
    core::save_config(&c).map_err(err)?;
    omsi_cfg::content_changed();
    Ok(format!("{} files", report.files))
}

pub fn cancel() -> Answer {
    with(|s| {
        if let Some(d) = &s.download {
            d.progress.cancel.store(true, Ordering::Relaxed);
        }
    });
    status()
}

#[cfg(test)]
mod suspension_tests {
    use super::*;

    #[test]
    fn status_reflects_content_download_availability() {
        let current = status().unwrap();
        assert_eq!(current["available"], omsi_steam::CONTENT_DOWNLOADS_ENABLED);
        assert!(current["default_folder"].is_string());
    }

    #[test]
    fn disabled_requests_never_start_login_or_download_jobs() {
        if omsi_steam::CONTENT_DOWNLOADS_ENABLED {
            return;
        }
        assert_eq!(status().unwrap()["available"], false);
        assert_eq!(status().unwrap()["login"], "disabled");
        // Native Apple clients decode this required field even while downloads are disabled.
        assert!(status().unwrap()["default_folder"].is_string());
        assert_eq!(
            login().unwrap_err(),
            omsi_steam::CONTENT_DOWNLOADS_DISABLED_REASON
        );
        assert_eq!(
            login_password(&json!({ "name": "a", "password": "b" })).unwrap_err(),
            omsi_steam::CONTENT_DOWNLOADS_DISABLED_REASON
        );
        assert_eq!(
            library(false).unwrap_err(),
            omsi_steam::CONTENT_DOWNLOADS_DISABLED_REASON
        );
        assert_eq!(
            download(String::new(), String::new(), vec![]).unwrap_err(),
            omsi_steam::CONTENT_DOWNLOADS_DISABLED_REASON
        );
        with(|s| {
            assert!(s.login_cancel.is_none());
            assert!(s.download.is_none());
            assert!(s.library.is_none());
        });
    }
}
