//! Interactive dedicated-server console (local stdin only).
//!
//! The reader never touches LAN or world state. The server's simulation thread
//! drains a bounded queue and executes commands on its own tick, through the
//! existing administrative command path. No extra web endpoint is opened.

use crate::settings::{self, Applies};
use crate::updates::Goal;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};

const QUEUE_LIMIT: usize = 128;
const LINE_LIMIT: usize = 512;
const PER_TICK: usize = 16;

static INPUT: OnceLock<Mutex<mpsc::Receiver<String>>> = OnceLock::new();
static STOP: AtomicBool = AtomicBool::new(false);
static RELOAD: AtomicBool = AtomicBool::new(false);
static RESTART: AtomicBool = AtomicBool::new(false);
static NEW_START: AtomicBool = AtomicBool::new(false);
static CONFIG: OnceLock<PathBuf> = OnceLock::new();

/// The console's commands by what they are for: the command and what it does.
const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "server",
        &[
            ("status", "players connected and how the server keeps up"),
            ("restart", "build the world again; the players stay"),
            ("restart server", "start the whole server again"),
            ("stop", "end the server"),
            (
                "update",
                "look for a new version (update download, update status)",
            ),
            (
                "update install",
                "fetch the new version and start again with it (needs the launcher)",
            ),
            ("update back", "return to the version before the update"),
        ],
    ),
    (
        "settings",
        &[
            (
                "settings [word]",
                "every setting and its value, or those about a word",
            ),
            ("get <setting>", "one setting, explained"),
            (
                "set <setting> <value>",
                "change a setting and save it in server.cfg",
            ),
            ("reload", "apply what you changed in server.cfg yourself"),
        ],
    ),
    (
        "players",
        &[
            ("list", "who is here, with their numbers"),
            ("say <text>", "a message to everybody"),
            ("tell <number> <text>", "a message to one player"),
            ("kick <number> [reason]", "send a player away"),
            ("ban <number> [reason]", "send a player away for good"),
            (
                "hwban <number> session|all [12h|3d] [reason]",
                "ban the machine, here or in all your servers",
            ),
            ("unban <ban number>", "let a banned player in again"),
            (
                "mods",
                "the mods players sent, those that wait for you first",
            ),
            (
                "approve <mod number>",
                "let a mod go to the other players (refuse: never)",
            ),
            (
                "vmute <number>",
                "silence a player's voice chat (vunmute allows it again)",
            ),
            ("unstick <number>", "put a player's bus back on its wheels"),
            (
                "service repair|refuel|wash <number>|all",
                "look after the buses",
            ),
        ],
    ),
    (
        "world",
        &[
            (
                "clock <seconds>",
                "the time of day, in seconds since midnight (28800 is 08:00)",
            ),
            ("time <seconds>", "move the clock on, or back with a minus"),
            ("speed <1-30>", "how fast the clock runs"),
            (
                "weather next",
                "the next weather (weather cycle: by itself; weather set <file>)",
            ),
            (
                "traffic <cars>",
                "how many AI cars (traffic clear takes them away)",
            ),
            ("passengers <0-3>", "how many passengers, 1 as the map says"),
        ],
    ),
    (
        "timings",
        &[
            ("tps", "simulation steps a second"),
            (
                "timings on|off|report|reset",
                "where the server's time goes",
            ),
        ],
    ),
];

/// Start reading lines in a separate thread. In non-interactive containers with
/// closed stdin this thread simply exits; the host continues to serve players.
pub fn start() {
    let (tx, rx) = mpsc::sync_channel(QUEUE_LIMIT);
    if INPUT.set(Mutex::new(rx)).is_err() {
        return;
    }
    let result = std::thread::Builder::new()
        .name("server console".into())
        .spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(text) => {
                        let Some(command) = normalize(&text) else {
                            continue;
                        };
                        if tx.try_send(command.to_owned()).is_err() {
                            log::warn!("server console: command queue full or closed");
                        }
                    }
                    Err(error) => {
                        log::warn!("server console: stdin read failed: {error}");
                        break;
                    }
                }
            }
            if std::env::var(crate::SUPERVISED).is_ok_and(|v| v == crate::SUPERVISED_BY_PANEL) {
                log::warn!("server console: the launcher is gone: the server stops");
                STOP.store(true, Ordering::SeqCst);
            }
        });
    if let Err(error) = result {
        log::warn!("server console: unable to read stdin: {error}");
    } else {
        log::info!("server console: type help for commands (stdin, no remote console access)");
    }
}

/// Leading slash is optional; never accept multiple-line/control input.
fn normalize(text: &str) -> Option<&str> {
    let text = text.trim();
    let text = text.strip_prefix('/').unwrap_or(text).trim();
    (!text.is_empty() && text.len() <= LINE_LIMIT && !text.chars().any(char::is_control))
        .then_some(text)
}

pub fn take() -> Vec<String> {
    let Some(queue) = INPUT.get() else {
        return Vec::new();
    };
    let Ok(rx) = queue.lock() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for _ in 0..PER_TICK {
        match rx.try_recv() {
            Ok(line) => result.push(line),
            Err(_) => break,
        }
    }
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Builtin {
    Help,
    List,
    Status,
    Tps,
    Stop,
    Reload,
    Restart,
    NewStart,
    UpdateCheck,
    UpdateDownload,
    UpdateInstall,
    UpdateBack,
    UpdateStatus,
    TimingStart,
    TimingStop,
    TimingReset,
    TimingReport,
    Mods,
}

fn builtin(command: &str) -> Option<Builtin> {
    match command {
        "help" | "?" => Some(Builtin::Help),
        "list" | "players" => Some(Builtin::List),
        "mods" => Some(Builtin::Mods),
        "status" => Some(Builtin::Status),
        "tps" => Some(Builtin::Tps),
        "stop" => Some(Builtin::Stop),
        "reload" => Some(Builtin::Reload),
        "restart" => Some(Builtin::Restart),
        "restart server" => Some(Builtin::NewStart),
        "update" | "update check" => Some(Builtin::UpdateCheck),
        "update download" => Some(Builtin::UpdateDownload),
        "update install" => Some(Builtin::UpdateInstall),
        "update back" => Some(Builtin::UpdateBack),
        "update status" => Some(Builtin::UpdateStatus),
        "timings on" | "timings start" | "spark start" | "profile start" => {
            Some(Builtin::TimingStart)
        }
        "timings off" | "timings stop" | "spark stop" | "profile stop" => Some(Builtin::TimingStop),
        "timings reset" | "spark reset" | "profile reset" => Some(Builtin::TimingReset),
        "timings" | "timings report" | "spark" | "spark report" | "profile" | "profile report" => {
            Some(Builtin::TimingReport)
        }
        _ => None,
    }
}

/// Handle commands that do not alter game state. All other accepted admin
/// actions are validated and executed by the LAN admin command implementation.
pub fn run_builtin(
    command: &str,
    lan: &omsi_net::LanSession,
    metrics: &omsi_admin::metrics::TickMeter,
    profiler: &mut omsi_admin::profiler::Profiler,
) -> bool {
    if let Some(word) = command.strip_prefix("help ") {
        say(&help(word.trim()));
        return true;
    }
    if let Some(answer) = settings_command(command) {
        say(&answer);
        return true;
    }
    match builtin(command) {
        Some(Builtin::Help) => {
            say(&help(""));
        }
        Some(Builtin::List) => {
            let players: Vec<_> = lan
                .peers()
                .filter(|p| p.has_info)
                .map(|p| {
                    format!(
                        "{} (#{}{}): {}",
                        omsi_admin::clean(&p.pose.name, 64),
                        p.pose.id,
                        lan.ping(p.pose.id)
                            .map(|ms| format!(", {ms} ms"))
                            .unwrap_or_default(),
                        omsi_admin::clean(&p.pose.bus, 100)
                    )
                })
                .collect();
            log::info!(
                "server console: {} player(s): {}",
                players.len(),
                if players.is_empty() {
                    "none".into()
                } else {
                    players.join(", ")
                }
            );
        }
        Some(Builtin::Mods) => {
            let mods = omsi_lan::admin::mods(lan);
            let line = |m: &omsi_admin::ModView| {
                let state = match m.ok {
                    None => "waits for you",
                    Some(true) => "approved",
                    Some(false) => "refused",
                };
                let digits = m.id.split_once('-').map_or("", |f| f.1);
                format!(
                    "{} {} ({:.0} MB, author: {}, driven by: {}): {state}",
                    &digits[..digits.len().min(12)],
                    omsi_admin::clean(&m.bus, 100),
                    m.bytes as f64 / 1e6,
                    if m.author.is_empty() { "-" } else { &m.author },
                    if m.from.is_empty() {
                        "-".into()
                    } else {
                        m.from.join(", ")
                    },
                )
            };
            if mods.is_empty() {
                say(&["no player has sent a mod".to_string()]);
            } else {
                say(&mods.iter().map(line).collect::<Vec<_>>());
            }
        }
        Some(Builtin::Status) => {
            let players = lan.peers().filter(|p| p.has_info).count();
            let tps = metrics
                .tps()
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "warming up".into());
            log::info!(
                "server console: online, {players} players, TPS {tps}/{:.0}",
                metrics.target()
            );
        }
        Some(Builtin::Tps) => match metrics.tps() {
            Some(rate) => log::info!(
                "server console: TPS {rate:.1}/{:.0} (completed ticks per wall-clock second)",
                metrics.target()
            ),
            None => {
                log::info!("server console: TPS warming up (first one-second sample not finished)")
            }
        },
        Some(Builtin::TimingStart) => {
            profiler.start();
            log::info!("server console: timings enabled (recording a new bounded sample)");
        }
        Some(Builtin::TimingStop) => {
            profiler.stop();
            log::info!("server console: timings disabled (report retained)");
        }
        Some(Builtin::TimingReset) => {
            profiler.reset();
            log::info!("server console: timings reset");
        }
        Some(Builtin::TimingReport) => {
            let report = profiler.report();
            log::info!(
                "server console: timings {}, {} ticks in {:.1} s, tick avg {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
                if report.enabled { "running" } else { "stopped" },
                report.ticks,
                report.seconds,
                report.avg_tick_ms,
                report.p95_tick_ms,
                report.p99_tick_ms,
                report.max_tick_ms
            );
            for entry in report.stages {
                log::info!(
                    "server console: {:<18} mean {:.3} ms, max {:.3} ms, total {:.1} ms ({:.1}%), calls {}",
                    entry.name,
                    entry.avg_ms,
                    entry.max_ms,
                    entry.total_ms,
                    entry.share_pct,
                    entry.calls
                );
            }
        }
        Some(Builtin::Reload) => {
            RELOAD.store(true, Ordering::SeqCst);
            log::info!("server console: config reload requested (on next simulation tick)");
        }
        Some(Builtin::Restart) => {
            RESTART.store(true, Ordering::SeqCst);
            log::info!(
                "server console: in-session simulation restart requested (LAN identity retained)"
            );
        }
        Some(Builtin::NewStart) => {
            if start_again() {
                log::info!("server console: the server starts again; the players have to rejoin");
            } else {
                log::warn!(
                    "server console: only openomsi-server-launcher starts the server again: `stop` it and start it yourself"
                );
            }
        }
        Some(Builtin::UpdateCheck) => crate::updates::start(Goal::Check),
        Some(Builtin::UpdateDownload) => crate::updates::start(Goal::Download),
        Some(Builtin::UpdateInstall) => crate::updates::start(Goal::Install),
        Some(Builtin::UpdateBack) => crate::updates::back(),
        Some(Builtin::UpdateStatus) => crate::updates::report(),
        Some(Builtin::Stop) => {
            STOP.store(true, Ordering::SeqCst);
            log::info!("server console: graceful shutdown requested");
        }
        None => return false,
    }
    true
}

fn say(lines: &[String]) {
    for line in lines {
        log::info!("{line}");
    }
}

/// The commands, or those that hold `word`.
fn help(word: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (group, commands) in HELP {
        let whole = word.is_empty() || group.eq_ignore_ascii_case(word);
        let list: Vec<_> = commands
            .iter()
            .filter(|(c, what)| whole || c.contains(word) || what.contains(word))
            .collect();
        if !list.is_empty() {
            out.push(format!("{}:", group.to_uppercase()));
        }
        out.extend(list.iter().map(|(c, what)| format!("  {c}  -  {what}")));
    }
    if out.is_empty() {
        out.push(format!(
            "nothing about {:?}: `help` lists every command",
            omsi_admin::clean(word, 40)
        ));
    } else if word.is_empty() {
        out.push("`help <word>` shows only the commands about it. Players go by the number `list` gives.".into());
    }
    out
}

/// The `server.cfg` this server runs with, which `set` changes.
pub fn use_config(path: &Path) {
    let _ = CONFIG.set(path.to_path_buf());
}

/// `settings`, `get` and `set`, answered; None: another command.
fn settings_command(command: &str) -> Option<Vec<String>> {
    let (verb, rest) = command.split_once(' ').unwrap_or((command, ""));
    if !matches!(verb, "settings" | "get" | "set") {
        return None;
    }
    let Some(path) = CONFIG.get() else {
        return Some(vec!["the settings are not ready yet".into()]);
    };
    Some(match std::fs::read_to_string(path) {
        Err(e) => vec![format!("{} cannot be read: {e}", path.display())],
        Ok(text) if verb == "set" => match set(path, &text, rest.trim()) {
            Ok((answer, applies)) => {
                if applies == Some(Applies::Live) {
                    RELOAD.store(true, Ordering::SeqCst);
                }
                vec![answer]
            }
            Err(e) => vec![e],
        },
        Ok(text) if verb == "get" => get(&text, rest.trim()),
        Ok(text) => list(&text, rest.trim()),
    })
}

/// A setting's value as the console shows it: a password never.
fn shown(s: &settings::Setting, text: &str) -> String {
    let v = s.value_in(text);
    match (s.is_password(), v.is_empty()) {
        (_, true) => "(empty)".into(),
        (true, false) => "(set)".into(),
        (false, false) => match (s.kind.as_str(), v.as_str()) {
            ("flag", "1") => "on".into(),
            ("flag", "0") => "off".into(),
            _ => v,
        },
    }
}

fn list(text: &str, word: &str) -> Vec<String> {
    let mut out: Vec<String> = settings::matching(word)
        .iter()
        .map(|s| format!("  {} = {}  -  {}", s.key, shown(s, text), s.label))
        .collect();
    if out.is_empty() {
        out.push(format!(
            "no setting about {:?}: `settings` lists them all",
            omsi_admin::clean(word, 40)
        ));
    } else {
        out.push("`get <setting>` explains one, `set <setting> <value>` changes it".into());
    }
    out
}

fn unknown(key: &str) -> String {
    if settings::UNUSED.contains(&key) {
        return format!("{key} does nothing on this server");
    }
    let key = omsi_admin::clean(key, 40);
    let near: Vec<&str> = settings::matching(&key)
        .iter()
        .map(|s| s.key.as_str())
        .take(5)
        .collect();
    if near.is_empty() || key.is_empty() {
        format!("there is no setting {key:?}: `settings` lists them all")
    } else {
        format!("there is no setting {key:?}. Perhaps: {}", near.join(", "))
    }
}

fn get(text: &str, key: &str) -> Vec<String> {
    let Some(s) = settings::find(key) else {
        return vec![unknown(key)];
    };
    let new = settings::default_of(&s.key);
    vec![
        format!("{} = {}  -  {}", s.key, shown(s, text), s.label),
        format!("  {}", s.help),
        format!(
            "  {}; a new server has {}",
            match s.applies {
                Applies::Live => "a change applies at once",
                Applies::World => "a change applies after `restart` (the players stay)",
                Applies::Restart => "a change applies after `restart server`",
            },
            if new.is_empty() {
                "it empty".into()
            } else {
                new
            }
        ),
    ]
}

/// `set <key> <value>`: the file changed, and what is left to do for it to apply.
fn set(path: &Path, text: &str, rest: &str) -> Result<(String, Option<Applies>), String> {
    let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
    let s = settings::find(key).ok_or_else(|| unknown(key))?;
    if value.trim().is_empty() && !s.empty {
        return Err(format!("say the value too: set {} <value>", s.key));
    }
    let value = match value.trim() {
        "\"\"" => "",
        v => v,
    };
    let value = s.check(value).map_err(|e| format!("{}: {e}", s.key))?;
    let next = crate::cfg_edit::set(text, &s.key, &value);
    settings::check_together(&next)?;
    if settings::changed(text, &next).is_empty() {
        return Ok((format!("{} already is {}", s.key, shown(s, &next)), None));
    }
    crate::cfg_edit::write(path, &next)
        .map_err(|e| format!("{} cannot be written: {e}", path.display()))?;
    let then = match s.applies {
        Applies::Live => "saved, and applied now",
        Applies::World => "saved; `restart` applies it (the players stay)",
        Applies::Restart => "saved; `restart server` applies it",
    };
    Ok((
        format!("{} = {}: {then}", s.key, shown(s, &next)),
        Some(s.applies),
    ))
}

/// One-shot local-console request. The simulation thread alone validates
/// and applies the config; no input thread mutates host/network state.
pub fn take_reload_requested() -> bool {
    RELOAD.swap(false, Ordering::SeqCst)
}

/// Restart only the CPU map/simulation while retaining the owning process,
/// session key/code and WebSocket gateway. Consumed only by the tick thread.
pub fn take_restart_requested() -> bool {
    RESTART.swap(false, Ordering::SeqCst)
}

/// End the server for the launcher to start it again; false: no launcher runs it.
pub(crate) fn start_again() -> bool {
    let supervised = std::env::var_os(crate::SUPERVISED).is_some();
    if supervised {
        NEW_START.store(true, Ordering::SeqCst);
        STOP.store(true, Ordering::SeqCst);
    }
    supervised
}

/// Whether the stop asked for is to be followed by a new start (`restart server`).
pub fn new_start_requested() -> bool {
    NEW_START.load(Ordering::SeqCst)
}

pub fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_exact_builtins_and_a_single_safe_line() {
        assert_eq!(normalize(" /tps "), Some("tps"));
        assert_eq!(normalize(" say hello there "), Some("say hello there"));
        assert_eq!(normalize("stop\nstatus"), None);
        assert_eq!(normalize(" ".repeat(LINE_LIMIT + 1).as_str()), None);
        assert_eq!(builtin("stop"), Some(Builtin::Stop));
        assert_eq!(builtin("reload"), Some(Builtin::Reload));
        assert_eq!(builtin("restart"), Some(Builtin::Restart));
        assert_eq!(builtin("update"), Some(Builtin::UpdateCheck));
        assert_eq!(builtin("update check"), Some(Builtin::UpdateCheck));
        assert_eq!(builtin("update download"), Some(Builtin::UpdateDownload));
        assert_eq!(builtin("update install"), Some(Builtin::UpdateInstall));
        assert_eq!(builtin("update back"), Some(Builtin::UpdateBack));
        assert_eq!(builtin("update status"), Some(Builtin::UpdateStatus));
        assert_eq!(builtin("update apply"), None);
        assert_eq!(builtin("restart server"), Some(Builtin::NewStart));
        assert_eq!(builtin("restart now"), None);
        assert_eq!(normalize(" /reload "), Some("reload"));
        assert_eq!(builtin("reload now"), None);
        assert_eq!(builtin("stop now"), None);
        assert_eq!(builtin("tps"), Some(Builtin::Tps));
        assert_eq!(builtin("timings on"), Some(Builtin::TimingStart));
        assert_eq!(builtin("spark stop"), Some(Builtin::TimingStop));
        assert_eq!(builtin("admin password"), None);
    }

    #[test]
    fn help_is_found_by_a_word_and_names_real_commands() {
        let all = help("");
        assert!(all.iter().any(|l| l.contains("set <setting> <value>")));
        let some = help("ban").join("\n");
        assert!(
            some.contains("unban") && !some.contains("weather"),
            "{some}"
        );
        assert!(help("players").len() > 5);
        assert_eq!(help("xyzzy").len(), 1);
        // (each command of the help is one the server takes, with an example of its arguments)
        for (_, commands) in HELP {
            for (c, _) in *commands {
                let line = c
                    .replace("<number>|all", "3")
                    .replace("<number>", "3")
                    .replace("<ban number>", "a1b2")
                    .replace("<mod number>", "0123456789ab")
                    .replace("<seconds>", "60")
                    .replace("<1-30>", "2")
                    .replace("<0-3>", "1")
                    .replace("<cars>", "10")
                    .replace("<text>", "hello")
                    .replace("session|all", "session")
                    .replace("repair|refuel|wash", "repair")
                    .replace("on|off|report|reset", "on");
                let line = line.split(" [").next().unwrap_or_default();
                let known = builtin(line).is_some()
                    || matches!(line.split(' ').next(), Some("settings" | "get" | "set"))
                    || omsi_lan::admin::Action::parse(line).is_some();
                assert!(known, "{c}: {line}");
            }
        }
    }

    #[test]
    fn a_setting_is_shown_explained_and_changed_from_the_console() {
        let path = std::env::temp_dir().join(format!("omsi-set-{}.cfg", std::process::id()));
        let text = "# mine\ntraffic = 30\nadmin_password = a long secret\n";
        std::fs::write(&path, text).unwrap();
        let (said, applies) = set(&path, text, "traffic 12").unwrap();
        assert_eq!(said, "traffic = 12: saved, and applied now");
        assert_eq!(applies, Some(Applies::Live));
        let now = std::fs::read_to_string(&path).unwrap();
        assert!(now.starts_with("# mine\ntraffic = 12\n"), "{now}");
        // (said again it changes nothing, and a wrong value is explained)
        assert_eq!(set(&path, &now, "traffic 12").unwrap().1, None);
        let wrong = set(&path, &now, "max_players many").unwrap_err();
        assert_eq!(wrong, "max_players: a whole number from 1 to 64");
        assert!(
            set(&path, &now, "name")
                .unwrap_err()
                .contains("say the value")
        );
        assert!(
            set(&path, &now, "player 3")
                .unwrap_err()
                .contains("max_players")
        );
        assert!(
            set(&path, &now, "radius 3")
                .unwrap_err()
                .contains("nothing")
        );
        // (a password is never said back)
        let (said, _) = set(&path, &now, "admin_password another secret").unwrap();
        assert!(said.starts_with("admin_password = (set)"), "{said}");
        let all = [list(&now, ""), get(&now, "admin_password")]
            .concat()
            .join("\n");
        assert!(!all.contains("a long secret"));
        assert!(all.contains("traffic = 12"));
        std::fs::remove_file(path).unwrap();
    }
}
