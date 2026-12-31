//! `openomsi-server-launcher`: starts the dedicated server (`openomsi-server`) and keeps it
//! running.
//!
//! - By default, the terminal: the server's console, its output and its commands (`help`),
//!   the server started again after a crash; the server's own web panel (`/admin/` on its
//!   `web_port`, with `admin_password`) is the panel of this mode. With a screen the first
//!   start asks in the terminal for the OMSI 2 folder, the map, the name, the ports, the
//!   players and the admin password (`setup`; `--setup` asks again). `--cli`, and a machine
//!   with no screen or a container, never ask.
//! - `--app`: for the openOMSI Server app (`launcher/server-app`), which starts the launcher
//!   so and shows its panel in its own window: the server's state, players and moderation,
//!   clock and weather, its settings, start, stop and restart, and its log, served on this
//!   machine only. The server stops and the launcher ends when the app closes (its input).
//! - `--web`: the same panel in the browser instead, beside the terminal.
//!
//! ```text
//! openomsi-server-launcher [--cli] [--setup] [--web [--port N] [--no-browser]] [--root DIR]
//!                          [--config FILE] [--no-restart] [--max-restarts N]
//! ```
//! `--server FILE`, `--server-map MAP` and `--list-maps` are what the game took while it was the
//! server too (`openomsi --root DIR --server FILE`): own start scripts, services and containers
//! go on with them, in the terminal mode.
//!
//! In the terminal mode `OMSI_ROOT` and `OPENOMSI_SERVER_CFG` stand for `--root` and
//! `--config`.

mod server_api;
mod settings;
mod setup;
mod supervisor;
mod update;
mod web;

use anyhow::{Context, Result, bail};
use settings::Settings;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Default)]
struct Args {
    cli: bool,
    setup: bool,
    root: Option<PathBuf>,
    config: Option<PathBuf>,
    no_restart: bool,
    max_restarts: Option<u32>,
    port: u16,
    no_browser: bool,
    app: bool,
    web: bool,
    map: Option<String>,
    list_maps: bool,
}

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args> {
    let mut a = Args::default();
    while let Some(flag) = it.next() {
        let mut value = |name: &str| it.next().with_context(|| format!("{name} needs a value"));
        match flag.as_str() {
            "--cli" | "--terminal" => a.cli = true,
            "--setup" => a.setup = true,
            "--root" => a.root = Some(value("--root")?.into()),
            "--config" => a.config = Some(value("--config")?.into()),
            "--server" => {
                a.config = Some(value("--server")?.into());
                a.cli = true;
            }
            "--server-map" => a.map = Some(value("--server-map")?),
            "--list-maps" => a.list_maps = true,
            "--no-restart" => a.no_restart = true,
            "--max-restarts" => a.max_restarts = Some(value("--max-restarts")?.parse()?),
            "--port" => a.port = value("--port")?.parse()?,
            "--no-browser" => a.no_browser = true,
            "--app" => a.app = true,
            "--web" => a.web = true,
            "--help" | "-h" => {
                println!(
                    "openomsi-server-launcher [--cli] [--setup] [--web [--port N] [--no-browser]] [--root DIR] [--config FILE] [--server-map MAP] [--no-restart] [--max-restarts N]\nopenomsi-server-launcher --root DIR [--config FILE] --list-maps"
                );
                std::process::exit(0);
            }
            _ => bail!("unknown option {flag} (see --help)"),
        }
    }
    Ok(a)
}

/// What `dir` lacks of a complete original OMSI 2 (the game's own test); empty when it is one.
pub fn missing_original(dir: &Path) -> Vec<String> {
    if dir.as_os_str().is_empty() {
        return vec!["Omsi.exe".into()];
    }
    omsi_cfg::missing_original_essentials(dir)
}

/// Is `dir` a complete installation of the original OMSI 2?
pub fn is_omsi_root(dir: &Path) -> bool {
    missing_original(dir).is_empty()
}

/// The maps installed in `root` (and in the content folder), as server.cfg names them.
pub fn installed_maps(root: &Path) -> Vec<String> {
    let mut dirs = vec![root.join("maps")];
    if let Some(content) = omsi_cfg::content_dir() {
        dirs.push(content.join("maps"));
    }
    let mut maps: Vec<String> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|r| r.flatten())
        .filter(|e| e.path().join("global.cfg").is_file())
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .map(|n| format!("maps/{n}/global.cfg"))
        })
        .collect();
    maps.sort_unstable_by_key(|m| m.to_ascii_lowercase());
    maps.dedup();
    maps
}

/// No screen to open a window on: Linux with no display, or a container.
fn headless() -> bool {
    if Path::new("/.dockerenv").exists() || std::env::var_os("container").is_some() {
        return true;
    }
    cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
}

fn main() -> Result<()> {
    let args = parse(std::env::args().skip(1))?;
    let exe = std::env::current_exe().context("locating the launcher")?;
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut s = Settings::load(&dir);
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let in_terminal = !args.app && !args.web;
    if let Some(why) = s.unread.as_ref().filter(|_| in_terminal) {
        bail!("{why}");
    }
    if let Some(r) = args
        .root
        .or_else(|| in_terminal.then(|| env("OMSI_ROOT")).flatten())
    {
        s.root = r;
    }
    if let Some(c) = args
        .config
        .or_else(|| in_terminal.then(|| env("OPENOMSI_SERVER_CFG")).flatten())
    {
        s.config = c;
    }
    if args.list_maps {
        return list_maps(&s);
    }
    s.map = args.map;
    if args.no_restart {
        s.restart = false;
    }
    if let Some(m) = args.max_restarts {
        s.max_restarts = m.clamp(1, 60);
    }
    if args.app {
        return app(s);
    }
    if !args.cli && !headless() && setup::due(&s, args.setup) {
        s = setup::run(s)?;
    }
    if args.web {
        window(s, args.port, args.no_browser)
    } else {
        terminal(s)
    }
}

fn need_root(s: &Settings) -> Result<()> {
    if !is_omsi_root(&s.root) {
        bail!(
            "{:?} is not a complete original OMSI 2 (missing: {}): give its folder with --root (or OMSI_ROOT)",
            s.root,
            missing_original(&s.root).join(", ")
        );
    }
    Ok(())
}

/// The installed maps, one a line, for a start script; server.cfg is written when missing.
fn list_maps(s: &Settings) -> Result<()> {
    need_root(s)?;
    omsi_lan::server_cfg::ServerCfg::load(
        &s.config,
        omsi_server::population::MAX_EXPERIMENTAL_TRAFFIC,
    )?;
    for map in installed_maps(&s.root) {
        println!("{map}");
    }
    Ok(())
}

fn terminal(s: Settings) -> Result<()> {
    need_root(&s)?;
    println!(
        "launcher: OMSI 2 in {}, server.cfg {}, restart after a crash: {}",
        s.root.display(),
        s.config.display(),
        if s.restart { "yes" } else { "no" }
    );
    println!("launcher: the server's commands are typed here (help lists them)");
    let sup = supervisor::Supervisor::new(s.plan(true));
    sup.start();
    while !sup.finished() {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let st = sup.status();
    if let Some(note) = st.note {
        bail!("{note}");
    }
    Ok(())
}

/// The token the panel's page is given and every call to its API carries.
fn token() -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(std::process::id());
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default(),
    );
    format!("{:016x}", h.finish())
}

/// The panel on this machine only, at `port` (0: any free one), and its address.
fn panel(s: Settings, port: u16) -> Result<(Arc<web::Web>, std::net::TcpListener, String)> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))
        .with_context(|| format!("opening the launcher's panel on port {port}"))?;
    let token = token();
    let url = format!(
        "http://127.0.0.1:{}/?key={token}",
        listener.local_addr()?.port()
    );
    let web = Arc::new(web::Web {
        sup: supervisor::Supervisor::new(s.plan(false)),
        settings: std::sync::Mutex::new(s),
        token,
        api: Default::default(),
    });
    Ok((web, listener, url))
}

fn window(s: Settings, port: u16, no_browser: bool) -> Result<()> {
    let (web, listener, url) = panel(s, port)?;
    println!("launcher: the window is at {url} (keep this terminal open)");
    if !no_browser {
        open_browser(&url);
    }
    web.serve(listener);
    Ok(())
}

/// `--app`: the panel for the openOMSI Server app, on a free port, its address said on the
/// first line of the output (`launcher: app panel at <url>`). When the app closes its end of
/// our input (it closed, or crashed), the server is stopped and the launcher ends.
fn app(s: Settings) -> Result<()> {
    let (web, listener, url) = panel(s, 0)?;
    println!("{APP_PANEL_AT}{url}");
    std::io::Write::flush(&mut std::io::stdout())?;
    let sup = web.sup.clone();
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        sup.stop();
        std::process::exit(0);
    });
    web.serve(listener);
    Ok(())
}

/// How the `--app` panel's address starts, as the app reads it.
const APP_PANEL_AT: &str = "launcher: app panel at ";

fn open_browser(url: &str) {
    let result = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = result {
        println!("launcher: open {url} in a browser ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args> {
        parse(line.split(' ').map(String::from))
    }

    #[test]
    fn the_games_old_server_command_starts_the_server_in_the_terminal() {
        let a = args("--root /omsi --server /server/server.cfg --server-map maps/X/global.cfg")
            .unwrap();
        assert!(a.cli && !a.app && !a.web && !a.list_maps);
        assert_eq!(a.root.unwrap(), Path::new("/omsi"));
        assert_eq!(a.config.unwrap(), Path::new("/server/server.cfg"));
        assert_eq!(a.map.unwrap(), "maps/X/global.cfg");
        assert!(
            args("--root /omsi --server server.cfg --list-maps")
                .unwrap()
                .list_maps
        );
        assert!(args("--server").is_err() && args("--lan-host 1").is_err());
    }
}
