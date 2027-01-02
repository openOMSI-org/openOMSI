//! Crash reports: once the player turned them on (setting `crash_reports`, asked once by the
//! launcher), the records of the games that ended badly (`diagnostics`) go to the project's
//! service (`services/reports/`), cut down to the fields of `report`. A game that ended well
//! sends nothing.

use crate::support_bundle::redact_label;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const SERVICE: &str = "https://reports.openomsi.org";
const SENT: &str = ".sent.json";
const KEPT: &str = ".kept.json";
const AT_ONCE: usize = 10;

/// The only error texts that leave the computer, digits as `#`: what Rust itself says. Any other
/// message can hold a name or a path; its file and line find it in the source.
const MESSAGES: &[&str] = &[
    "index out of bounds: the len is # but the index is #",
    "range start index # out of range for slice of length #",
    "range end index # out of range for slice of length #",
    "slice index starts at # but ends at #",
    "called `Option::unwrap()` on a `None` value",
    "called `Result::unwrap()` on an `Err` value",
    "called `Result::unwrap_err()` on an `Ok` value",
    "attempt to divide by zero",
    "attempt to calculate the remainder with a divisor of zero",
    "attempt to add with overflow",
    "attempt to subtract with overflow",
    "attempt to multiply with overflow",
    "internal error: entered unreachable code",
    "assertion `left == right` failed",
    "assertion `left != right` failed",
    "assertion failed",
    "byte index # is not a char boundary",
    "byte index # is out of bounds",
    "memory allocation of # bytes failed",
    "out of memory",
    "capacity overflow",
    "not implemented",
    "not yet implemented",
    "wgpu error: Validation Error",
    "wgpu error: Out of Memory",
    "Error in Device::poll: Validation Error",
    "Error in Buffer::get_mapped_range: Validation Error",
    "access violation",
    "native exception",
    "device lost: hung",
    "device lost: removed",
    "device lost: reset",
    "device lost: driver error",
    "device lost: invalid call",
    "device lost: out of memory",
    "device lost: invalid resources",
    "device lost: unexpected",
    "device lost: no reason",
];

/// Windows' exit codes of a game that ended without an error: by itself, and with the session.
const HARMLESS_EXITS: [&str; 2] = ["0x00000000", "0x40010004"];

/// How the system says a game ended that shares its process with the launcher (Android).
pub struct SystemEnd {
    pub pid: u32,
    /// Unix seconds.
    pub ended: u64,
    /// The player or the system closed the app: no fault of the game.
    pub harmless: bool,
    pub signal: Option<i32>,
    /// Letters and spaces only: it is sent as the report's message.
    pub why: &'static str,
}

static SYSTEM_ENDS: OnceLock<Vec<SystemEnd>> = OnceLock::new();

/// Set once, at the start, before anything is sent.
pub fn set_system_ends(ends: Vec<SystemEnd>) {
    let _ = SYSTEM_ENDS.set(ends);
}

fn system_end<'a>(name: &str, ends: &'a [SystemEnd]) -> Option<&'a SystemEnd> {
    let created = created_at(name);
    ends.iter()
        .filter(|e| Some(e.pid) == process_of(name) && e.ended + 5 >= created)
        .min_by_key(|e| e.ended)
}

fn system_ends() -> &'static [SystemEnd] {
    SYSTEM_ENDS.get().map_or(&[], Vec::as_slice)
}

fn known_message(message: &str) -> Option<&'static str> {
    let mut masked = String::new();
    for c in message.chars() {
        match c {
            '0'..='9' if masked.ends_with('#') => {}
            '0'..='9' => masked.push('#'),
            c => masked.push(c),
        }
    }
    MESSAGES.iter().copied().find(|m| masked.starts_with(m))
}

/// The names this computer's account goes by: a text that holds one is left out.
fn account_names() -> Vec<String> {
    let home = ["USERPROFILE", "HOME"].iter().find_map(std::env::var_os);
    let home = home.and_then(|h| {
        let name = std::path::Path::new(&h).file_name()?;
        Some(name.to_string_lossy().into_owned())
    });
    ["USERNAME", "USER"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .chain(home)
        .map(|n| n.to_lowercase())
        .filter(|n| n.chars().count() >= 3)
        .collect()
}

struct Filter {
    names: Vec<String>,
}

impl Filter {
    fn label(&self, value: &Value) -> Option<String> {
        let text = redact_label(value.as_str()?);
        let lower = text.to_lowercase();
        let named = self.names.iter().any(|n| lower.contains(n));
        let text: String = text
            .chars()
            .filter(|c| c.is_alphanumeric() || " _.,:;()+-[]&'!#".contains(*c))
            .take(96)
            .collect();
        (!named && !text.is_empty() && text != "[redacted]").then_some(text)
    }

    /// The map's or the bus's folder of `maps/Grundorf/global.cfg`.
    fn content(&self, value: &Value) -> Option<String> {
        self.label(&json!(value.as_str()?.split('/').nth(1)?))
    }

    fn symbol(&self, value: &Value) -> Option<String> {
        let text = value.as_str()?;
        let lower = text.to_lowercase();
        let fits = text.len() <= 200
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_:<>{}#&*[](),.$'=;+- ".contains(c));
        (fits && !self.names.iter().any(|n| lower.contains(n))).then(|| text.to_string())
    }
}

fn source_file(value: &Value) -> Option<&str> {
    value.as_str().filter(|f| {
        f.len() <= 160
            && f.ends_with(".rs")
            && !f.contains("..")
            && f.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-./".contains(c))
            && (f.starts_with("crates/") || !f.contains('/'))
    })
}

fn gigabytes(value: &Value, unit: f64) -> Option<u64> {
    let gb = (value.as_f64()? / unit).round() as u64;
    (gb > 0).then_some(gb)
}

/// Not every failed allocation ends the game: a record that goes on after it ended otherwise.
fn ended_on_a_failed_allocation(record: &Value) -> bool {
    let time = |key: &str| record[key].as_u64();
    time("failed_allocation")
        .zip(time("recorded_unix_seconds"))
        .is_some_and(|(failed, last)| {
            last.saturating_sub(failed) <= crate::diagnostics::ENDS_WITHIN
        })
}

/// What is sent of a record; None for a game that ended well or was only put in the background.
/// Every field is named here: what a record gains later is not sent.
fn report(record: &Value, exit: Option<String>, names: &[String]) -> Option<Value> {
    let filter = Filter {
        names: names.to_vec(),
    };
    // (the program's own constants: an account called "mac" must not empty them)
    let program = Filter { names: Vec::new() };
    let error = &record["error"];
    let end = match (record["end"].as_str()?, error.is_object()) {
        ("device_lost", _) => "device_lost",
        ("clean", true) => "error",
        ("open", true) => "crash",
        ("open", false) if exit.as_deref().is_some_and(|e| HARMLESS_EXITS.contains(&e)) => {
            return None;
        }
        ("open", false) if record["background"] != true => "vanished",
        _ => return None,
    };
    let no_memory = end == "vanished" && ended_on_a_failed_allocation(record);
    let stack = error["stack"].as_array().into_iter().flatten();
    let frames = &record["frame_times"];
    let driving = frames["frames"].as_u64().unwrap_or(0) > 0;
    let graphics = &record["graphics"];
    let driver = [&graphics["driver"], &graphics["driver_info"]]
        .into_iter()
        .filter_map(|d| filter.label(d))
        .collect::<Vec<_>>()
        .join(" ");
    Some(json!({
        "v": 1,
        "version": program.label(&record["version"]),
        "build": program.label(&record["build"]),
        "os": program.label(&record["os"]),
        "arch": program.label(&record["architecture"]),
        "os_version": filter.label(&record["os_version"]),
        "end": end,
        "exit": exit,
        "phase": if driving { "driving" } else { "loading" },
        "minutes": (frames["seconds"].as_f64().unwrap_or(0.0) / 60.0).round() as u64,
        "message": error["message"].as_str().or(record["device_lost"].as_str()).or(no_memory.then_some("out of memory")).and_then(known_message),
        "file": source_file(&error["file"]),
        "line": error["line"].as_u64(),
        "stack": stack.filter_map(|s| filter.symbol(s)).take(24).collect::<Vec<_>>(),
        "gpu": filter.label(&graphics["adapter"]),
        "driver": filter.label(&json!(driver)),
        "backend": filter.label(&graphics["backend"]),
        "ram_gb": gigabytes(&record["physical_memory_bytes"], 1024.0 * 1024.0 * 1024.0),
        "vram_gb": gigabytes(&record["adapter_vram_mb"], 1024.0),
        "preset": filter.label(&record["graphics_settings"]["preset"]),
        "map": filter.content(&record["session"]["map"]),
        "bus": filter.content(&record["session"]["bus"]),
    }))
}

fn process_of(name: &str) -> Option<u32> {
    name.split('-').nth(1)?.parse().ok()
}

fn created_at(name: &str) -> u64 {
    let created = name.split('-').next().and_then(|t| t.parse().ok());
    created.unwrap_or(0)
}

/// How the launcher or the system saw this game end: `Err` when it was no fault of the game.
fn seen_end(
    name: &str,
    record: &Value,
    games: &[omsi_launcher_lib::instances::Instance],
    ends: &[SystemEnd],
) -> Result<Option<String>, ()> {
    if let Some(end) = system_end(name, ends) {
        let faultless = record["end"] == "open" && !record["error"].is_object();
        return match end.harmless {
            true if faultless => Err(()),
            true => Ok(None),
            false => Ok(end.signal.map(|s| format!("signal {s}"))),
        };
    }
    let created = created_at(name);
    let game = games.iter().find(|g| {
        Some(g.pid) == process_of(name)
            && g.started <= created
            && g.ended.is_none_or(|e| e + 5 >= created)
    });
    let Some(game) = game else { return Ok(None) };
    if game.killed || game.stopping.is_some() {
        return Err(());
    }
    Ok(match (game.exit_code, game.signal) {
        (Some(code), _) => Some(format!("0x{:08x}", code as u32)),
        (None, Some(signal)) => Some(format!("signal {signal}")),
        _ => None,
    })
}

/// The records of the games that are over, less those sent or set aside.
fn finished(dir: &Path) -> impl Iterator<Item = (String, Value)> {
    crate::diagnostics::recent_in(dir)
        .into_iter()
        .filter(|(name, _)| !name.ends_with(SENT) && !name.ends_with(KEPT))
        .filter(|(name, record)| {
            record["end"] != "open"
                || process_of(name).is_some_and(|pid| {
                    pid != std::process::id()
                        && omsi_launcher_lib::instances::process_start(pid).is_none()
                })
        })
}

/// Set aside for good what must never be sent: the games the player stopped (the launcher forgets
/// how a game ended half an hour later), and every game that ended while the answer was "No".
fn set_aside(dir: &Path, games: &[omsi_launcher_lib::instances::Instance], refused: bool) {
    for (name, record) in finished(dir) {
        if refused || seen_end(&name, &record, games, system_ends()).is_err() {
            let kept = dir.join(name.replace(".json", KEPT));
            if let Err(e) = std::fs::rename(dir.join(&name), kept) {
                log::warn!("crash reports: {name} cannot be set aside: {e}");
            }
        }
    }
}

fn waiting(epoch: u64) -> Vec<(String, Value)> {
    let games = omsi_launcher_lib::list_instances();
    waiting_in(&crate::diagnostics::dir(), &games, epoch)
}

fn waiting_in(
    dir: &Path,
    games: &[omsi_launcher_lib::instances::Instance],
    epoch: u64,
) -> Vec<(String, Value)> {
    let names = account_names();
    finished(dir)
        .filter(|(_, record)| of_epoch(record, epoch))
        .filter_map(|(name, record)| {
            let exit = seen_end(&name, &record, games, system_ends()).ok()?;
            let mut report = report(&record, exit, &names)?;
            if report["end"] == "vanished"
                && let Some(end) = system_end(&name, system_ends())
            {
                report["message"] = json!(end.why);
            }
            Some((name, report))
        })
        .collect()
}

/// What the launcher shows under "See exactly what is sent": the reports that wait, or this
/// computer's last record as it would look after a crash.
pub fn preview() -> Value {
    let reports: Vec<Value> = waiting(consent().1).into_iter().map(|(_, r)| r).collect();
    if !reports.is_empty() {
        return json!({ "example": false, "reports": reports });
    }
    let last = crate::diagnostics::recent().into_iter().next();
    let mut record = last.map_or_else(
        || json!({ "version": crate::VERSION, "build": crate::BUILD, "os": std::env::consts::OS, "architecture": std::env::consts::ARCH }),
        |(_, r)| r,
    );
    record["end"] = json!("open");
    record["error"] = json!({
        "message": "index out of bounds: the len is 4 but the index is 4",
        "file": "crates/omsi-sim/src/bus.rs", "line": 120,
        "stack": ["omsi_sim::bus::Bus::step"],
    });
    json!({ "example": true, "reports": [report(&record, None, &account_names())] })
}

/// The player's answer and its epoch: `u64::MAX`, of which nothing is sent, when unreadable.
fn consent() -> (Value, u64) {
    let path = omsi_launcher_lib::data_dir().join("settings.cfg");
    let text = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return (Value::Null, u64::MAX),
    };
    let answer = omsi_launcher_lib::settings_from_text(Some(&text))["crash_reports"].take();
    (answer, omsi_launcher_lib::crash_reports_epoch(&text))
}

/// What the record of a game that starts now keeps of the player's answer.
pub(crate) fn epoch_at_start() -> u64 {
    match consent() {
        (answer, _) if answer == "off" => u64::MAX,
        (_, epoch) => epoch,
    }
}

/// Whether this game started under the answer of now. (A record of a version before the question
/// has no epoch: it is of the first.)
fn of_epoch(record: &Value, epoch: u64) -> bool {
    let started = &record["consent_epoch"];
    epoch != u64::MAX && (started == &json!(epoch) || started.is_null() && epoch == 0)
}

/// When a game has ended and when the launcher starts: send what waits, in the background;
/// nothing unless the player turned the reports on.
pub fn send() {
    static SENDING: AtomicBool = AtomicBool::new(false);
    let (answer, epoch) = consent();
    let games = omsi_launcher_lib::list_instances();
    set_aside(&crate::diagnostics::dir(), &games, answer == "off");
    if answer != "on" || SENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let thread = std::thread::Builder::new()
        .name("crash-reports".into())
        .spawn(move || {
            send_waiting(epoch);
            SENDING.store(false, Ordering::SeqCst);
        });
    if thread.is_err() {
        SENDING.store(false, Ordering::SeqCst);
    }
}

fn send_waiting(epoch: u64) {
    let base = omsi_cfg::flags::OMSI_CRASH_REPORTS_URL
        .var()
        .unwrap_or(SERVICE);
    let url = format!("{}/v1/report", base.trim_end_matches('/'));
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .redirects(0)
        .user_agent("openOMSI")
        .build();
    let mut sent = 0;
    for (name, report) in waiting(epoch).into_iter().take(AT_ONCE) {
        // (taken back, or taken back and given again, while these were on their way)
        if consent() != (json!("on"), epoch) {
            break;
        }
        let answer = agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&report.to_string());
        match answer {
            Ok(r) if r.status() == 204 => sent += 1,
            // (refused for good: asking again would not change it)
            Err(ureq::Error::Status(code @ (400 | 413), _)) => {
                log::warn!("crash reports: the service refused {name} ({code})");
            }
            _ => break,
        }
        let dir = crate::diagnostics::dir();
        let done = name.replace(".json", SENT);
        if std::fs::rename(dir.join(&name), dir.join(done)).is_err() {
            break;
        }
    }
    if sent > 0 {
        log::info!("crash reports: {sent} sent");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Value {
        json!({
            "version": "0.3.67", "build": "abc1234 2026-12-27", "os": "windows", "architecture": "x86_64",
            "os_version": "Windows 10.0.26100", "started_unix_seconds": 1_798_000_000u64,
            "recorded_unix_seconds": 1_798_000_900u64, "end": "open",
            "graphics": {"adapter": "AMD Radeon RX 7900 XT", "driver": "AMD", "driver_info": "26.11.1", "backend": "Vulkan", "vendor_id": 4098, "device_id": 29772},
            "graphics_settings": {"preset": "enhanced"},
            "session": {"map": "maps/Grundorf/global.cfg", "bus": "Vehicles/Isaacs bus/bus.bus", "line": "76", "tour": "Isaac 1"},
            "physical_memory_bytes": 34_190_000_000u64, "adapter_vram_mb": 20464,
            "frame_times": {"frames": 9000, "seconds": 900.0},
            "error": {"message": "player Isaac at C:\\Users\\Isaac", "file": "crates/omsi-sim/src/bus.rs", "line": 12,
                "stack": ["omsi_sim::bus::Bus::step", "/home/isaac/x", "<omsi_app::App as winit::Handler>::event"], "thread": "main"},
            "driver_name": "Isaac", "address": "203.0.113.7", "consent_epoch": 48151,
        })
    }

    #[test]
    fn a_report_holds_the_named_fields_and_nobodys_name() {
        let sent = report(&record(), Some("0xc0000005".into()), &["isaac".to_string()]).unwrap();
        let text = sent.to_string();
        for gone in [
            "saac",
            "Users",
            "203.0",
            "1798",
            "29772",
            "tour",
            "76\"",
            "driver_name",
            "48151",
            "epoch",
        ] {
            assert!(!text.contains(gone), "{gone}: {text}");
        }
        assert_eq!(sent["end"], "crash");
        assert_eq!(sent["map"], "Grundorf");
        assert_eq!(sent["bus"], Value::Null);
        assert_eq!(sent["message"], Value::Null);
        assert_eq!(sent["file"], "crates/omsi-sim/src/bus.rs");
        assert_eq!(sent["stack"].as_array().unwrap().len(), 2);
        assert_eq!(
            (&sent["ram_gb"], &sent["vram_gb"]),
            (&json!(32), &json!(20))
        );
        assert_eq!(sent["driver"], "AMD 26.11.1");
        assert_eq!(sent["minutes"], 15);
        let named_as_the_system = report(&record(), None, &["windows".to_string()]).unwrap();
        assert_eq!(named_as_the_system["os"], "windows");
    }

    #[test]
    fn only_a_bad_end_is_reported() {
        let end = |end: &str, error: bool, background: bool| {
            let mut r = record();
            r["end"] = json!(end);
            r["background"] = json!(background);
            if !error {
                r["error"] = Value::Null;
            }
            report(&r, None, &[]).map(|r| r["end"].as_str().unwrap().to_string())
        };
        assert_eq!(end("clean", false, false), None);
        assert_eq!(end("open", false, true), None);
        assert_eq!(end("open", false, false).as_deref(), Some("vanished"));
        assert_eq!(end("clean", true, false).as_deref(), Some("error"));
        assert_eq!(
            end("device_lost", false, false).as_deref(),
            Some("device_lost")
        );
    }

    #[test]
    fn a_game_that_ended_by_itself_or_with_windows_is_not_reported() {
        let mut vanished = record();
        vanished["error"] = Value::Null;
        for (exit, sent) in [
            ("0x00000000", false),
            ("0x40010004", false),
            ("0xcfffffff", true),
        ] {
            assert_eq!(report(&vanished, Some(exit.into()), &[]).is_some(), sent);
            assert!(report(&record(), Some(exit.into()), &[]).is_some());
        }
    }

    #[test]
    fn a_failed_allocation_is_told_only_of_a_game_that_ended_with_it() {
        let mut r = record();
        r["failed_allocation"] = json!(1_798_000_897u64);
        r["error"]["message"] = json!("device lost: hung");
        assert_eq!(
            report(&r, None, &[]).unwrap()["message"],
            "device lost: hung"
        );
        r["error"] = Value::Null;
        let sent = report(&r, Some("0xc0000409".into()), &[]).unwrap();
        assert_eq!(sent["message"], "out of memory");
        r["failed_allocation"] = json!(1_797_997_300u64);
        let sent = report(&r, Some("0xc0000409".into()), &[]).unwrap();
        assert_eq!(sent["message"], Value::Null, "an hour before the end");
        r["end"] = json!("clean");
        assert!(report(&r, None, &[]).is_none(), "the game went on");
    }

    #[test]
    fn a_lost_device_says_why() {
        let mut lost = record();
        lost["end"] = json!("device_lost");
        lost["error"] = Value::Null;
        lost["device_lost"] = json!("device lost: hung");
        assert_eq!(
            report(&lost, None, &[]).unwrap()["message"],
            "device lost: hung"
        );
        lost["device_lost"] = json!("Isaac");
        assert_eq!(report(&lost, None, &[]).unwrap()["message"], Value::Null);
    }

    #[test]
    fn the_phone_says_how_a_game_ended() {
        let end = |ended, harmless| SystemEnd {
            pid: 42,
            ended,
            harmless,
            signal: Some(9),
            why: "low memory",
        };
        let mut silent = record();
        silent["error"] = Value::Null;
        let seen = |ends: &[SystemEnd]| seen_end("150-42-0.json", &silent, &[], ends);
        assert_eq!(seen(&[end(200, false)]), Ok(Some("signal 9".into())));
        assert_eq!(seen(&[end(200, true)]), Err(()));
        assert_eq!(seen(&[end(100, true)]), Ok(None), "an earlier process");
        assert_eq!(
            seen(&[end(900, true), end(200, false)]),
            Ok(Some("signal 9".into()))
        );
        let mut lost = silent.clone();
        lost["end"] = json!("device_lost");
        let mut caught = record();
        caught["end"] = json!("clean");
        for fault in [record(), lost, caught] {
            let exit = seen_end("150-42-0.json", &fault, &[], &[end(200, true)]);
            assert_eq!(exit, Ok(None), "closed after its fault");
            assert!(report(&fault, exit.unwrap(), &[]).is_some());
        }
    }

    #[test]
    fn a_message_is_one_of_rusts_own_or_left_out() {
        assert_eq!(
            known_message("index out of bounds: the len is 0 but the index is 11"),
            Some("index out of bounds: the len is # but the index is #")
        );
        assert_eq!(
            known_message("called `Result::unwrap()` on an `Err` value: Os { message: "),
            Some("called `Result::unwrap()` on an `Err` value")
        );
        assert_eq!(known_message("no bus called Isaac"), None);
    }

    #[test]
    fn a_game_the_player_stopped_is_not_reported() {
        let game = |killed: bool| omsi_launcher_lib::instances::Instance {
            pid: 42,
            started: 100,
            ended: Some(200),
            killed,
            exit_code: Some(0xc000_0005_u32 as i32),
            ..Default::default()
        };
        assert_eq!(
            seen_end("150-42-0.json", &record(), &[game(false)], &[]),
            Ok(Some("0xc0000005".into()))
        );
        assert_eq!(
            seen_end("150-42-0.json", &record(), &[game(true)], &[]),
            Err(())
        );
        assert_eq!(
            seen_end("900-42-0.json", &record(), &[game(true)], &[]),
            Ok(None)
        );
    }

    #[test]
    fn a_stopped_game_stays_unreported_once_the_launcher_forgot_it() {
        // (no system gives out this process id)
        let pid = 4_000_000_000;
        let game = |killed: bool| omsi_launcher_lib::instances::Instance {
            pid,
            started: 100,
            ended: Some(200),
            killed,
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("omsi-crash-reports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("150-{pid}-0.json");
        std::fs::write(dir.join(&name), record().to_string()).unwrap();
        set_aside(&dir, &[game(false)], false);
        assert_eq!(waiting_in(&dir, &[], 48151).len(), 1);
        set_aside(&dir, &[game(true)], false);
        assert!(waiting_in(&dir, &[], 48151).is_empty());
        assert_eq!(crate::diagnostics::recent_in(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_that_ran_out_of_memory_says_so_in_what_is_sent() {
        let dir = std::env::temp_dir().join(format!("omsi-crash-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut record = record();
        record["error"] = Value::Null;
        record["failed_allocation"] = record["recorded_unix_seconds"].clone();
        std::fs::write(dir.join("150-4000000000-0.json"), record.to_string()).unwrap();
        let waiting = waiting_in(&dir, &[], 48151);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(waiting[0].1["end"], "vanished");
        assert_eq!(waiting[0].1["message"], "out of memory");
    }

    #[test]
    fn only_a_game_started_under_the_answer_of_now_is_reported() {
        let dir = std::env::temp_dir().join(format!("omsi-crash-epoch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let waits = |started: Value, now: u64| {
            let mut record = record();
            record["consent_epoch"] = started;
            std::fs::write(dir.join("150-4000000000-0.json"), record.to_string()).unwrap();
            waiting_in(&dir, &[], now).len()
        };
        assert_eq!(waits(json!(0), 0), 1);
        assert_eq!(waits(Value::Null, 0), 1, "a version before the question");
        assert_eq!(waits(json!(2), 2), 1);
        for (started, now) in [
            (json!(0), 1),
            (Value::Null, 1),
            (json!(1), 2),
            (json!(2), 1),
            (json!("0"), 0),
        ] {
            assert_eq!(waits(started, now), 0);
        }
        assert_eq!(waits(json!(u64::MAX), 1), 0, "started under a no");
        assert_eq!(waits(json!(u64::MAX), u64::MAX), 0, "unreadable");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
