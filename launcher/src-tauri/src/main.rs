//! openOMSI's desktop launcher: a Tauri window whose page (`launcher/ui`) puts the duty
//! together, keeps the driver's profile, the settings, key bindings and mods, and starts the
//! game. Everything it knows comes from `omsi-launcher-core` (the same functions the old
//! launcher window and `openomsi-launcher --cli` use), called here as Tauri commands.
//!
//! The game program finds this launcher beside itself and opens it on a plain start; when
//! the webview cannot start here (no WebView2 runtime, a WebView2 that refuses the window,
//! no WebKitGTK), the launcher ends with one of `omsi_launcher_lib::launcher_exit`'s codes
//! instead of a panic, and the game tells the player what to do and offers its own menu
//! (#3148). Started on its own, the launcher hands that over to the game program itself.

// a window, not a console program, on Windows
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod commands;
mod discord;
mod nvidia_dlss;
mod protocol;
mod service;

use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// `OPENOMSI_LAUNCHER_SELFTEST=1`: the window stays hidden (and out of the Dock), the page
/// checks itself - commands, the `omsi://` pictures, the font, every page - prints its report
/// and the program ends with it (see `ui/js/selftest.js`). Checks never put a window on the
/// screen.
pub(crate) fn selftest() -> bool {
    std::env::var_os("OPENOMSI_LAUNCHER_SELFTEST").is_some_and(|v| !v.is_empty() && v != "0")
}

/// `OPENOMSI_WEBVIEW_FRESH` (the game starts the launcher so after its window could not open
/// on a Windows that has WebView2): the web view's profile (`EBWebView` in the launcher's data
/// folder) is set aside - a broken one stops WebView2 from starting - and where that folder
/// cannot be written at all, one in the temporary folder is used. None: Tauri's own place.
fn fresh_webview_profile(app: &tauri::App) -> Option<std::path::PathBuf> {
    if !cfg!(windows) || std::env::var_os("OPENOMSI_WEBVIEW_FRESH").is_none() {
        return None;
    }
    let temp = std::env::temp_dir().join("openOMSI-webview");
    let Ok(dir) = app.path().app_local_data_dir() else {
        return Some(temp);
    };
    if std::fs::create_dir_all(&dir).is_err() {
        omsi_launcher_lib::log_to_file(&format!(
            "webview: {} cannot be made, the profile goes to {}",
            dir.display(),
            temp.display()
        ));
        return Some(temp);
    }
    let profile = dir.join("EBWebView");
    if profile.exists() {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let aside = dir.join(format!("EBWebView.old-{secs}"));
        if let Err(e) = std::fs::rename(&profile, &aside) {
            omsi_launcher_lib::log_to_file(&format!(
                "webview: the profile {} cannot be set aside ({e}), using {}",
                profile.display(),
                temp.display()
            ));
            return Some(temp);
        }
        omsi_launcher_lib::log_to_file(&format!(
            "webview: the profile was set aside as {}",
            aside.display()
        ));
    }
    Some(dir)
}

/// Tell the games started from now on which screen this window stands on (#1959, #2025: the
/// game opened on the main screen): the middle of the screen the window is on, else (no
/// screen known) the window's own middle.
fn remember_screen(window: &tauri::Window) {
    let at = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| {
            (
                m.position().x + m.size().width as i32 / 2,
                m.position().y + m.size().height as i32 / 2,
            )
        })
        .or_else(|| {
            let (p, s) = (window.outer_position().ok()?, window.outer_size().ok()?);
            Some((p.x + s.width as i32 / 2, p.y + s.height as i32 / 2))
        });
    if at.is_some() {
        omsi_launcher_lib::instances::set_screen_at(at);
    }
}

/// The launcher's window. `safe`: the second try after the first failed - shown at once
/// (not hidden until its page has loaded), WebView2 without GPU acceleration and with a
/// profile of its own (WebView2 wants one per set of browser arguments).
fn open_window(
    app: &tauri::App,
    profile: Option<std::path::PathBuf>,
    safe: bool,
) -> tauri::Result<tauri::WebviewWindow> {
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()));
    let profile = if safe && cfg!(windows) {
        let base = profile
            .or_else(|| app.path().app_local_data_dir().ok())
            .unwrap_or_else(|| std::env::temp_dir().join("openOMSI-webview"));
        Some(base.join("EBWebView-safe"))
    } else {
        profile
    };
    if let Some(dir) = profile {
        builder = builder.data_directory(dir);
    }
    if safe {
        // (wry's own defaults are replaced by these, so they are repeated)
        builder = builder.additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu --disable-gpu-compositing");
    }
    builder
        .title("openOMSI")
        .inner_size(1280.0, 800.0)
        .min_inner_size(960.0, 620.0)
        .center()
        .prevent_overflow()
        // (the page's own background: no white window before the first picture)
        .background_color(tauri::webview::Color(23, 24, 27, 255))
        .visible(safe && !selftest())
        .show_when_loaded(!safe && !selftest())
        // (the page keeps polling the running games while the window rests behind one)
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        .on_page_load(|_, p| {
            if selftest() {
                eprintln!("page {:?}: {}", p.event(), p.url());
            }
            if matches!(p.event(), tauri::webview::PageLoadEvent::Finished) {
                omsi_launcher_lib::log_to_file(&format!(
                    "webview: page loaded: {}",
                    p.url().path()
                ));
            }
        })
        .app_mode(true)
        .build()
}

/// The web view cannot show the launcher: said in the log, then the launcher ends with
/// `code`. Started by the game (`OPENOMSI_BIN`), the game reads the code and tells the
/// player; started on its own, or as the second try of `watch_first_frame` (whose game no
/// longer waits for it), it starts the game program with the reason, which does the same (and
/// offers the game's own menu) - nobody is left with a program that ended silently.
fn webview_failed(code: i32, why: &str) -> ! {
    use omsi_launcher_lib::launcher_exit::FAILED_ENV;
    omsi_launcher_lib::log_to_file(&format!("the launcher's window could not open: {why}"));
    eprintln!("the launcher's window could not open: {why}");
    let game_waits = std::env::var_os("OPENOMSI_BIN").is_some() && !env_on(RETRY_ENV);
    if !game_waits && std::env::var_os(FAILED_ENV).is_none() {
        if let Some(game) = game_program() {
            omsi_launcher_lib::log_to_file(&format!("handing over to {}", game.display()));
            let _ = std::process::Command::new(&game)
                .env(FAILED_ENV, why)
                .spawn();
        }
    }
    std::process::exit(code)
}

/// The game program beside this launcher.
fn game_program() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let game = exe.parent()?.join(if cfg!(windows) {
        "openomsi.exe"
    } else {
        "openomsi"
    });
    game.is_file().then_some(game)
}

/// Linux: WebKitGTK's DMA-BUF renderer draws nothing on a number of drivers and
/// compositors (#2713: an empty launcher window on Zorin OS, the first release with this
/// launcher being 0.2.35), not only on NVIDIA's, where the Tauri fork already turns it off.
/// The shared-memory path costs a launcher page nothing noticeable, so it is the default;
/// `WEBKIT_DISABLE_DMABUF_RENDERER=0` brings DMA-BUF back. `OPENOMSI_WEBVIEW_SAFE=1` also
/// turns WebKit's accelerated compositing off, for a window still blank with that.
fn webkit_defaults() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let set = |k: &str| {
        if std::env::var_os(k).is_none() {
            // SAFETY: called first thing in main, before any other thread exists
            unsafe { std::env::set_var(k, "1") };
        }
    };
    set("WEBKIT_DISABLE_DMABUF_RENDERER");
    if env_on("OPENOMSI_WEBVIEW_SAFE") {
        set("WEBKIT_DISABLE_COMPOSITING_MODE");
    }
}

/// The page drew its first frame (`page_ready`, from `ui/js/app.js`).
pub(crate) static PAGE_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// How long the page has to draw its first frame. The game waits 10 s for the launcher to fail
/// (`omsi-guard`'s `start_app_launcher`), so a launcher that gives up before then still has the
/// game offer its own menu.
const FIRST_FRAME_WAIT: std::time::Duration = std::time::Duration::from_secs(7);

/// Set on the second launcher started by `watch_first_frame`.
const RETRY_ENV: &str = "OPENOMSI_WEBVIEW_RETRY";

fn env_on(k: &str) -> bool {
    std::env::var_os(k).is_some_and(|v| !v.is_empty() && v != "0")
}

/// Linux: a window whose page never draws stays an empty frame (#2713, on Zorin OS since the
/// first release with this launcher). `FIRST_FRAME_WAIT` after the start without the page's
/// first frame, the launcher starts once more with WebKit's accelerated compositing off
/// (`OPENOMSI_WEBVIEW_SAFE`) and ends. When that one does not draw either, it ends as a web view
/// that failed, and the game offers its own menu instead of a window that never fills.
fn watch_first_frame() {
    if !cfg!(target_os = "linux") || selftest() {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(FIRST_FRAME_WAIT);
        if PAGE_READY.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let secs = FIRST_FRAME_WAIT.as_secs();
        if env_on("OPENOMSI_WEBVIEW_SAFE") {
            webview_failed(
                omsi_launcher_lib::launcher_exit::WEBVIEW_FAILED,
                &format!(
                    "its page drew nothing in {secs} s, with accelerated compositing off as well"
                ),
            );
        }
        omsi_launcher_lib::log_to_file(&format!(
            "webview: the page drew nothing in {secs} s; starting once more with accelerated compositing off"
        ));
        let again = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(std::env::args_os().skip(1))
                .env("OPENOMSI_WEBVIEW_SAFE", "1")
                .env(RETRY_ENV, "1")
                .spawn()
        });
        match again {
            Ok(_) => std::process::exit(0),
            Err(e) => webview_failed(
                omsi_launcher_lib::launcher_exit::WEBVIEW_FAILED,
                &format!("its page drew nothing in {secs} s, and it could not start again: {e}"),
            ),
        }
    });
}

/// What a report needs to tell why the window stayed away, into the log once per start.
fn log_environment() {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut line = format!(
        "system: {} {}, program {exe}, data {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        omsi_launcher_lib::data_dir().display()
    );
    if !exe.is_ascii() {
        line.push_str(" (the path has non-ASCII characters)");
    }
    if cfg!(windows) {
        match omsi_platform::webview2::runtime() {
            Some(rt) => line.push_str(&format!(
                ", WebView2 {}{}",
                rt.version,
                if rt.present {
                    ""
                } else {
                    " (registered, its files are missing)"
                }
            )),
            None => line.push_str(", no WebView2 runtime registered"),
        }
    }
    if cfg!(target_os = "linux") {
        for k in [
            "XDG_SESSION_TYPE",
            "XDG_CURRENT_DESKTOP",
            "WEBKIT_DISABLE_DMABUF_RENDERER",
            "WEBKIT_DISABLE_COMPOSITING_MODE",
            "GDK_BACKEND",
        ] {
            if let Some(v) = std::env::var_os(k) {
                line.push_str(&format!(", {k}={}", v.to_string_lossy()));
            }
        }
        if std::path::Path::new("/proc/driver/nvidia/version").exists() {
            line.push_str(", NVIDIA driver");
        }
        if std::path::Path::new("/.flatpak-info").exists() {
            line.push_str(", in a Flatpak");
        }
    }
    omsi_launcher_lib::log_to_file(&line);
}

/// Windows: a WebView2 runtime that is not there cannot show the window. The game offers
/// Microsoft's installer for it; checked before the window, so the player gets that offer
/// instead of a WebView2 error.
fn check_webview2() {
    if !cfg!(windows) || selftest() {
        return;
    }
    match omsi_platform::webview2::runtime() {
        Some(rt) if rt.present => {}
        Some(rt) => webview_failed(
            omsi_launcher_lib::launcher_exit::WEBVIEW_MISSING,
            &format!(
                "WebView2 {} is registered, but its files are missing",
                rt.version
            ),
        ),
        None => webview_failed(
            omsi_launcher_lib::launcher_exit::WEBVIEW_MISSING,
            "no WebView2 runtime is installed",
        ),
    }
}

fn main() {
    webkit_defaults();
    // A panic ends the launcher with code 101, and on Windows it has no console to say why:
    // the start guard only saw "ended on an error before its first frames" (#2574). Its
    // message and place go into launcher.log, which the support package carries.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        omsi_launcher_lib::log_to_file(&format!(
            "the launcher panicked on thread '{thread}'{at}: {what}"
        ));
        default_hook(info);
    }));
    omsi_cfg::migrate_legacy_data_dir();
    omsi_launcher_lib::adopt_own_inputs();
    let args: Vec<String> = std::env::args().collect();
    // (the terminal commands of the old launcher binary work here too)
    if args.get(1).is_some_and(|a| a == "--cli") {
        let cmd = args.get(2).cloned().unwrap_or_default();
        let arg = args.get(3).cloned().unwrap_or_else(|| "{}".into());
        match omsi_launcher_lib::cli(&cmd, &arg) {
            Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
            Err(e) => {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    omsi_launcher_lib::log_to_file(&format!(
        "launcher (Tauri) {} starting",
        omsi_platform::VERSION
    ));
    log_environment();
    check_webview2();
    omsi_launcher_lib::cleanup();

    let result = tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("omsi", protocol::handle)
        .invoke_handler(commands::handler())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            if selftest() {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            let fresh = fresh_webview_profile(app);
            let window = match open_window(app, fresh.clone(), false) {
                Ok(w) => w,
                Err(first) => {
                    omsi_launcher_lib::log_to_file(&format!("webview: the window could not open: {first}; trying once more without GPU acceleration"));
                    match open_window(app, fresh, true) {
                        Ok(w) => {
                            omsi_launcher_lib::log_to_file("webview: the window opened without GPU acceleration");
                            w
                        }
                        Err(e) => webview_failed(omsi_launcher_lib::launcher_exit::WEBVIEW_FAILED, &format!("{first} (without GPU acceleration: {e})")),
                    }
                }
            };
            if let Some(icon) = app.default_window_icon().cloned() {
                let _ = window.set_icon(icon);
            }
            remember_screen(&window.as_ref().window());
            watch_first_frame();
            commands::start_watch(app.handle().clone());
            if !selftest() {
                discord::start();
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::Focused(true)) {
                remember_screen(window);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if omsi_launcher_api::installing() {
                    api.prevent_close();
                }
            }
            // the window closed while it rests behind a game: the program ends with it
            if let tauri::WindowEvent::Destroyed = event {
                if window.app_handle().webview_windows().is_empty() {
                    window.app_handle().exit(0);
                }
            }
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|_, e| match e {
                tauri::RunEvent::ExitRequested { api, .. } if omsi_launcher_api::installing() => api.prevent_exit(),
                tauri::RunEvent::Exit => service::stop(),
                _ => {}
            })
        });

    if let Err(e) = result {
        webview_failed(
            omsi_launcher_lib::launcher_exit::WEBVIEW_FAILED,
            &e.to_string(),
        );
    }
}
