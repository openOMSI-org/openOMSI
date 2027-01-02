//! The page's commands: those of every launcher window (`omsi-launcher-api`, run on a
//! worker so the window never waits) and what only this desktop window does - its file and
//! folder pickers (on the window's thread, as macOS wants them), the system's file manager and
//! browser, stepping aside while a game runs, the self-check.

use omsi_launcher_lib as core;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

type Answer = Result<Value, String>;

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

/// Run `f` on a worker thread.
async fn work<F: FnOnce() -> Answer + Send + 'static>(f: F) -> Answer {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

#[tauri::command]
async fn studio_preview(action: String, data: Value) -> Answer {
    work(move || crate::studio::run(&action, &data)).await
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        call,
        call_bytes,
        studio_preview,
        crate::dictionary::setvar_dictionary,
        crate::dictionary::export_dictionary,
        graphics_profile_import,
        graphics_profile_export,
        pick_folder,
        pick_file,
        pick_mod,
        pick_hofs,
        open_path,
        open_url,
        update_relaunch,
        selftest_done,
        page_ready,
        page_error,
        fit_zoom,
        assistant_window,
        nvidia_dlss_status,
        nvidia_dlss_install
    ]
}

/// Read-only DLSS runtime presence and NVIDIA RTX adapter status.
#[tauri::command]
fn nvidia_dlss_status() -> Value {
    crate::nvidia_dlss::status()
}

/// The user's explicit opt-in. The background task downloads from NVIDIA's
/// original release, verifies the pinned SHA256 and Windows signatures and
/// installs only the four DLSS files with their license notices.
#[tauri::command]
async fn nvidia_dlss_install(accepted_terms: bool) -> Answer {
    work(move || crate::nvidia_dlss::install(accepted_terms)).await
}

/// This window, for the commands of `omsi-launcher-api`.
struct Window(AppHandle);

impl omsi_launcher_api::Platform for Window {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
    /// The window stays where it is while the game runs (it is the player's to close or
    /// minimise): a launcher that vanished at every start looked as if it had closed.
    fn launched(&self) {
        crate::service::release();
    }
    fn before_update(&self) {
        crate::service::release();
    }
    fn renderer(&self, req: Value, wait: Duration) -> Result<(Value, Vec<u8>), String> {
        crate::service::ask(req, wait)
    }
    fn selftest(&self) -> Option<String> {
        crate::selftest().then(|| std::env::var("OPENOMSI_LAUNCHER_SELFTEST").unwrap_or_default())
    }
    fn quit(&self) {
        self.0.exit(0);
    }
}

/// A command of the page (see `omsi-launcher-api`).
#[tauri::command]
async fn call(app: AppHandle, cmd: String, args: Value) -> Answer {
    work(move || omsi_launcher_api::call(&cmd, &args, &Window(app))).await
}

/// A command that answers bytes (the bus preview's pictures), as they are.
#[tauri::command]
async fn call_bytes(
    app: AppHandle,
    cmd: String,
    args: Value,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        omsi_launcher_api::call_bytes(&cmd, &args, &Window(app)).map(tauri::ipc::Response::new)
    })
    .await
    .map_err(err)?
}

/// A word to the page when the last running game has ended (its profile, runs and saved
/// situations are read again).
pub fn start_watch(app: AppHandle) {
    std::thread::Builder::new()
        .name("launcher watch".into())
        .spawn(move || {
            let mut was: Vec<core::instances::Instance> = Vec::new();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let asked = std::time::Instant::now();
                let all = core::list_instances();
                let running: Vec<_> = all.iter().filter(|i| i.running).cloned().collect();
                if running.is_empty() {
                    crate::service::no_game_since(asked);
                    crate::service::forget_unused_map();
                }
                for ended in was
                    .iter()
                    .filter_map(|w| all.iter().find(|a| a.id == w.id && !a.running))
                {
                    if let Some((event, what)) = omsi_launcher_api::game_ended(ended) {
                        core::log_to_file(&format!("game {} ended: {event}", ended.pid));
                        let _ = app.emit(event, what);
                    }
                }
                if was.iter().any(|w| !running.iter().any(|r| r.id == w.id)) {
                    omsi_platform::crash_reports::send();
                }
                if !was.is_empty() && running.is_empty() {
                    let _ = app.emit("games-ended", ());
                }
                was = running;
            }
        })
        .ok();
}

// --- the system ------------------------------------------------------------------------

/// The pickers stay on the window thread, as required by macOS.
#[tauri::command]
fn graphics_profile_import() -> Answer {
    let Some(path) = core::pick_graphics_profile(false) else {
        return Ok(Value::Null);
    };
    core::import_graphics_profile(&path)
        .map(|name| json!(name))
        .map_err(err)
}

#[tauri::command]
fn graphics_profile_export(name: String) -> Answer {
    let Some(path) = core::pick_graphics_profile(true) else {
        return Ok(Value::Null);
    };
    core::export_graphics_profile(&name, &path).map_err(err)?;
    Ok(json!(true))
}

/// A folder picker (the window's thread: these commands are not async).
#[tauri::command]
fn pick_folder(title: String) -> Option<String> {
    core::pick_folder(&title).map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn pick_file(title: String) -> Option<String> {
    core::pick_file(&title).map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn pick_mod(archive: bool) -> Option<String> {
    core::pick_mod(archive).map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn pick_hofs(title: String, filter: String) -> Option<Vec<String>> {
    core::pick_hofs(&title, &filter).map(|files| {
        files
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect()
    })
}

/// Show a folder or file in the system's file manager.
#[tauri::command]
async fn open_path(path: String) -> Answer {
    work(move || {
        let p = PathBuf::from(&path);
        if !p.exists() {
            return Err(core::i18n::trf("{path} is not there", &[("path", &path)]));
        }
        open_with_system(p.as_os_str())
    })
    .await
}

/// A web page in the browser (only http and https).
#[tauri::command]
async fn open_url(url: String) -> Answer {
    work(move || {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("not a web address".into());
        }
        // (not open_with_system: explorer loses the parameters of an address)
        omsi_platform::updater::browser(&url)
            .spawn()
            .map(|_| json!(true))
            .map_err(err)
    })
    .await
}

fn open_with_system(what: &std::ffi::OsStr) -> Answer {
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(windows)]
    let mut c = {
        let mut c = std::process::Command::new("explorer");
        c.arg("/n,");
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut c = std::process::Command::new("xdg-open");
    c.arg(what).spawn().map_err(err)?;
    Ok(json!(true))
}

#[tauri::command]
fn fit_zoom(window: tauri::WebviewWindow, size: f64) -> Answer {
    let dpi = window.scale_factor().map_err(err)?;
    let inner = window.inner_size().map_err(err)?;
    let (w, h) = (inner.width as f64 / dpi, inner.height as f64 / dpi);
    let fit = (w / 1440.0).min(h / 820.0).max(1.0);
    let zoom = (0.9 * fit.powf(0.7)).min(1.8) * size.clamp(0.7, 1.5);
    window.set_zoom(zoom).map_err(err)?;
    Ok(json!(zoom))
}

#[tauri::command]
fn assistant_window(window: tauri::WebviewWindow, on: bool) -> Answer {
    crate::window_size::set_assistant(&window, on).map_err(err)?;
    Ok(json!(true))
}

#[tauri::command]
fn update_relaunch(app: AppHandle) -> Answer {
    let place = omsi_platform::updater::install_place().map_err(err)?;
    let game = place.exe.with_file_name(if cfg!(windows) {
        "openomsi.exe"
    } else {
        "openomsi"
    });
    let program = if game.is_file() {
        game
    } else {
        place.exe.clone()
    };
    omsi_launcher_lib::log_to_file(&format!(
        "update: starting {} after the update",
        program.display()
    ));
    std::process::Command::new(&program)
        .current_dir(&place.dir)
        .spawn()
        .map_err(err)?;
    app.exit(0);
    Ok(json!(true))
}

/// The page drew its first frame (`ui/js/app.js`): the launcher's watch for a window that
/// stays empty (`webkit::watch_first_frame`, #2713) is satisfied.
#[tauri::command]
fn page_ready(window: tauri::WebviewWindow) {
    if !crate::PAGE_READY.swap(true, std::sync::atomic::Ordering::Relaxed) {
        core::log_to_file("webview: the page drew its first frame");
        crate::webkit::first_frame();
        crate::window_size::page_drawn(&window);
    }
}

/// An error in the page (`ui/js/page-guard.js`), into launcher.log: a script this web view
/// cannot run leaves an empty window, and the log then says which (#2713).
#[tauri::command]
fn page_error(window: tauri::WebviewWindow, what: String) {
    let what: String = what.chars().take(500).collect();
    core::log_to_file(&format!("webview: page error: {what}"));
    crate::window_size::page_missing(&window);
}

/// The page's self-check is over: its report on stdout, and the program ends (failed checks:
/// exit code 1).
#[tauri::command]
fn selftest_done(app: AppHandle, report: Value) {
    if !crate::selftest() {
        return;
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    let ok = report
        .get("failed")
        .and_then(|f| f.as_array())
        .is_some_and(|f| f.is_empty());
    app.exit(if ok { 0 } else { 1 });
}
