//! openOMSI Server: the dedicated server's panel in a window of its own. The server itself
//! runs in the terminal (`openomsi-server-launcher`, its console and commands); this app is
//! the other way to run it: it starts the launcher beside it in its `--app` mode and shows
//! the launcher's panel - the server's state, players and moderation, clock and weather,
//! settings and log - in its window, as the desktop launcher shows the game's.
//!
//! The launcher keeps the server; this window only shows its page. Closing the window
//! closes the launcher's input, and the launcher stops the server and ends (also when the
//! app ends any other way).

// a window, not a console program, on Windows
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// How the launcher's `--app` mode says where its panel is (its first line).
const PANEL_AT: &str = "launcher: app panel at ";

/// The launcher, while the app runs.
struct Launcher(Mutex<Option<Child>>);

/// `openomsi-server-launcher` beside this program (or where `OPENOMSI_SERVER_LAUNCHER` says).
fn launcher_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("OPENOMSI_SERVER_LAUNCHER").filter(|p| !p.is_empty()) {
        return p.into();
    }
    let name = format!("openomsi-server-launcher{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(&name)))
        .unwrap_or_else(|| name.into())
}

/// The launcher started in its `--app` mode, with its input ours (its end is the app's end).
fn start_launcher() -> std::io::Result<Child> {
    let mut cmd = Command::new(launcher_exe());
    cmd.arg("--app")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // (no console window of its own on Windows)
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd.spawn()
}

/// The address of the launcher's panel, from its first lines; its output is read on after
/// (a pipe nobody reads would stop it).
fn panel_url(child: &mut Child) -> Option<String> {
    let out = child.stdout.take()?;
    let mut lines = BufReader::new(out).lines();
    let url = lines
        .by_ref()
        .map_while(Result::ok)
        .take(20)
        .find_map(|l| l.strip_prefix(PANEL_AT).map(str::to_owned))?;
    std::thread::spawn(move || lines.for_each(drop));
    Some(url)
}

/// Only the launcher's own panel on this machine is opened in the window.
fn local_panel(url: &str) -> Option<tauri::Url> {
    tauri::Url::parse(url.trim())
        .ok()
        .filter(|u| u.scheme() == "http" && u.host_str() == Some("127.0.0.1"))
}

/// The page tells what went wrong (in the window, where the panel would be).
fn failed(window: &tauri::WebviewWindow, text: &str) {
    let text = format!("{text:?}");
    let _ = window.eval(format!(
        "window.serverAppFailed && window.serverAppFailed({text})"
    ));
}

/// Close the launcher's input and give it a few seconds to stop the server; then end it.
fn stop_launcher(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<Launcher>() else {
        return;
    };
    let Some(mut child) = state.0.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    drop(child.stdin.take());
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            app.manage(Launcher(Mutex::new(None)));
            let window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("openOMSI Server")
                    .inner_size(1180.0, 820.0)
                    .min_inner_size(900.0, 600.0)
                    .center()
                    .prevent_overflow()
                    // (the page's own background: no white window before the panel)
                    .background_color(tauri::webview::Color(13, 15, 18, 255))
                    // (the panel keeps polling the server while the window rests behind another)
                    .background_throttling(
                        tauri::utils::config::BackgroundThrottlingPolicy::Disabled,
                    )
                    .build()?;
            if let Some(icon) = app.default_window_icon().cloned() {
                let _ = window.set_icon(icon);
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // (the placeholder page has loaded before it is told anything)
                std::thread::sleep(Duration::from_millis(300));
                let exe = launcher_exe();
                let mut child = match start_launcher() {
                    Ok(c) => c,
                    Err(e) => {
                        return failed(
                            &window,
                            &format!("{} could not be started: {e}", exe.display()),
                        );
                    }
                };
                let url = panel_url(&mut child);
                let ended = matches!(child.try_wait(), Ok(Some(_)));
                if let Some(state) = handle.try_state::<Launcher>() {
                    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                }
                match url.as_deref().and_then(local_panel) {
                    Some(url) => {
                        if let Err(e) = window.navigate(url) {
                            failed(&window, &format!("the panel could not be opened: {e}"));
                        }
                    }
                    None if ended => failed(&window, "the server's launcher ended at once"),
                    None => failed(&window, "the server's launcher gave no panel address"),
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event
                && window.app_handle().webview_windows().is_empty()
            {
                window.app_handle().exit(0);
            }
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|app, e| {
                if let tauri::RunEvent::Exit = e {
                    stop_launcher(app);
                }
            })
        });
    if let Err(e) = result {
        eprintln!("openOMSI Server: the window could not open: {e}");
        std::process::exit(1);
    }
}
