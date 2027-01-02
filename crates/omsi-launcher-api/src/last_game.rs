//! What the last game's log says went wrong (Troubleshooting → Last game).

use crate::{Answer, core, err, to_json};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const HEAD: u64 = 1024 * 1024;
const TAIL: u64 = 4 * 1024 * 1024;
const PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));
const PHONE_START: &str = "starting the game:";

const CARD_MEMORY: &str = "The graphics card ran out of memory. Lower texture quality or a lower quality preset usually helps.";
const DRIVER_DX12: &str = "The graphics driver stopped the game. Updating the graphics driver usually helps; you can also let the game draw with DirectX 12 instead of Vulkan (the button below, or Settings → Graphics API).";
const DRIVER: &str = "The graphics driver stopped the game. Updating the graphics driver usually helps; Settings → Graphics API can switch to OpenGL.";
const NO_CARD: &str =
    "The game could not use the graphics card. Updating the graphics driver usually helps.";
const PLUGIN: &str =
    "A plugin held the game up. Start once without plugins to see whether that helps.";
const MEMORY: &str = "The computer almost ran out of memory (RAM). Close other programs, or lower the AI traffic and the view distance in Settings.";
const SLOW_DRIVER: &str = "The graphics driver was very slow, so the game stutters. Restarting the computer usually helps.";
const HEAT: &str = "The phone got hot, so the game lowered its frame rate. Let it cool down, or choose a lower quality preset.";
const MISSING: &str = "This map uses objects or roads that are not installed. The game leaves them out. Install the add-ons they come from.";
const ISSUES: &str = "https://github.com/openOMSI-org/openOMSI/issues/new";
/// GitHub's sign-in page gets the address encoded once more, and fails on it from about 6000.
const URL_ROOM: usize = 5000;
const REPORT_ROOM: usize = 3500;
const ISSUE_LINES: usize = 150;
const CRASH: &str = "The game closed on an error";
const SYSTEM: &str = "The system closed the game while it was running, typically because the device ran out of memory (RAM). Lowering texture resolution or reducing AI traffic in Settings helps prevent memory exhaustion.";

#[derive(Serialize, Debug, PartialEq)]
struct Fix {
    key: &'static str,
    value: Value,
    label: &'static str,
}

#[derive(Serialize, Debug)]
struct Finding {
    level: &'static str,
    text: &'static str,
    evidence: String,
    items: Vec<String>,
    fix: Option<Fix>,
}

fn read(path: &Path, phone: bool) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut bytes = Vec::new();
    if len > HEAD + TAIL {
        file.by_ref().take(HEAD).read_to_end(&mut bytes)?;
        bytes.push(b'\n');
        if phone {
            // (without a later start, what follows the cut is all of the last game)
            bytes.extend_from_slice(format!("{PHONE_START} (cut)\n").as_bytes());
        }
        file.seek(SeekFrom::Start(len - TAIL))?;
    }
    file.take(HEAD + TAIL).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The newest game log of `dir`, with the time it was last written.
fn newest(dir: &Path, phone: bool) -> Option<(PathBuf, u64, String)> {
    let mut logs: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name == "game.log" || (name.starts_with("game-") && name.ends_with(".log"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    logs.sort_by(|a, b| b.cmp(a));
    logs.into_iter().find_map(|(at, path)| {
        let text = read(&path, phone).ok()?;
        // (a phone's launcher writes the same file, without a game too)
        (!text.is_empty() && (!phone || text.contains(PHONE_START))).then(|| {
            let at = at.duration_since(std::time::UNIX_EPOCH).ok();
            (path, at.map_or(0, |t| t.as_secs()), text)
        })
    })
}

fn last_run(log: &str) -> &str {
    log.rfind(PHONE_START).map_or(log, |i| &log[i..])
}

fn hot(line: &str) -> bool {
    ["severe", "serious", "critical", "emergency", "shutdown"]
        .iter()
        .any(|s| line.contains(&format!("the phone's heat is \"{s}\"")))
}

fn findings(
    log: &str,
    crash: Option<&str>,
    settings: &Value,
    addons: &[String],
    windows: bool,
) -> Vec<Finding> {
    let lines: Vec<&str> = last_run(log)
        .lines()
        .filter(|l| !l.contains("LAN chat"))
        .collect();
    let last = |ok: &dyn Fn(&str) -> bool| lines.iter().rev().find(|l| ok(l)).copied();
    let mut out = Vec::new();
    let mut add = |level, text, line: &str, fix: Option<Fix>, items: &[String]| {
        out.push(Finding {
            level,
            text,
            evidence: core::crash::redact(line).chars().take(400).collect(),
            items: items.to_vec(),
            fix: fix.filter(|f| settings[f.key] != f.value),
        });
    };
    let fix = |key, value, label| Some(Fix { key, value, label });

    let lost_at = lines.iter().rposition(|l| {
        (l.contains("device lost (") || l.contains("graphics device was lost ("))
            && !l.contains("this run was started again after")
    });
    let lost = lost_at.map(|i| lines[i]);
    // (the game starts again on another interface: the one in use when the card was lost)
    let vulkan = lines[..lost_at.unwrap_or(0)]
        .iter()
        .rev()
        .find(|l| l.contains("graphics adapter: "))
        .is_some_and(|l| l.contains(", Vulkan"));
    let full = lost
        .filter(|l| l.to_ascii_lowercase().contains("out of memory"))
        .or_else(|| last(&|l| l.contains("put down to the card being out of memory")));
    if let Some(line) = full {
        let level = if lost.is_some() { "error" } else { "warn" };
        let less = fix(
            "texture_vram_saver",
            json!(true),
            "Lower texture quality to save video memory",
        );
        add(level, CARD_MEMORY, line, less, &[]);
    } else if let Some(line) = lost {
        if windows && vulkan && settings["graphics_api"] != "dx12" {
            let dx12 = fix("graphics_api", json!("dx12"), "Use DirectX 12");
            add("error", DRIVER_DX12, line, dx12, &[]);
        } else {
            add("error", DRIVER, line, None, &[]);
        }
    }
    let no_card = last(&|l| {
        l.contains("no graphics device could be opened")
            || l.contains("no graphics chip could be opened")
    });
    if let Some(line) = no_card {
        add("error", NO_CARD, line, None, &[]);
    }
    if let Some(what) = crash.filter(|_| lost.is_none() && no_card.is_none()) {
        let text = if crate::silent(what) { SYSTEM } else { CRASH };
        add("error", text, what, None, &[]);
    }
    if let Some(line) = last(&|l| {
        l.contains("the frame's stage 'integrations' has been running for")
            || (l.contains("plugin ") && l.contains(": the host stopped answering ("))
    }) {
        let off = fix("disable_plugins", json!(true), "Disable plugins");
        add("warn", PLUGIN, line, off, &[]);
    }
    if let Some(line) = last(&|l| {
        (l.contains("] memory: ") && l.contains(" MB left"))
            || l.starts_with("memory allocation of ")
    }) {
        add("warn", MEMORY, line, None, &[]);
    }
    if let Some(line) = last(&|l| l.contains("graphics: the driver copies only")) {
        add("warn", SLOW_DRIVER, line, None, &[]);
    }
    if let Some(line) = last(&|l| hot(l)) {
        add("info", HEAT, line, None, &[]);
    }
    if let Some(line) = last(&|l| l.contains("missing content: "))
        .filter(|l| !l.contains("missing content: 0 objects, 0 splines"))
    {
        add("info", MISSING, line, None, addons);
    }
    out
}

/// The add-on folders of `missing_content.txt`, as the game lists them (`folder (3 files)`).
fn addons(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with(char::is_whitespace) && l.ends_with(" files)"))
        .take(20)
        .map(|l| l.chars().take(100).collect())
        .collect()
}

/// The findings in English, to paste into a message or an issue.
fn report(log: &str, found: &[Finding]) -> String {
    let mut out = format!(
        "openOMSI {} ({})\n",
        omsi_platform::VERSION,
        std::env::consts::OS
    );
    for key in ["] system: ", "] graphics adapter: "] {
        if let Some((_, what)) = log.lines().rev().find_map(|l| l.split_once(key)) {
            out.push_str(&format!("{}{what}\n", &key[2..]));
        }
    }
    if found.is_empty() {
        out.push_str("\nNo known problem was found in the last game.\n");
    }
    for f in found {
        out.push_str(&format!("\n[{}] {}\n  {}\n", f.level, f.text, f.evidence));
        for item in &f.items {
            out.push_str(&format!("  - {item}\n"));
        }
    }
    core::crash::redact(&out)
}

fn signed_out_len(url: &str) -> usize {
    url::form_urlencoded::byte_serialize(url.as_bytes())
        .map(str::len)
        .sum()
}

/// A new GitHub issue with the report and as much of the log's end as an address holds.
fn issue_url(log: &str, crash: Option<&str>, report: &str) -> String {
    let fenced = |text: &str| text.replace("```", "~~~");
    let title = crash.map_or("Problem in the last game".to_string(), |what| {
        format!("Crash: {}", what.chars().take(80).collect::<String>())
    });
    let lines: Vec<&str> = last_run(log).lines().collect();
    let end = lines[lines.len().saturating_sub(ISSUE_LINES)..].join("\n");
    let end = fenced(&core::crash::redact(&end));
    let lines: Vec<&str> = end.lines().collect();
    let url = |report: &str, from: usize| {
        let body = format!(
            "**What happened?**\n\n\n```\n{}\n```\n\nThe end of the log:\n```\n{}\n```\n",
            report.trim_end(),
            lines[from..].join("\n")
        );
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("title", &title)
            .append_pair("body", &body)
            .finish();
        format!("{ISSUES}?{query}")
    };
    let report = fenced(report);
    let mut short = String::new();
    for line in report.lines() {
        let longer = format!("{short}{line}\n");
        if signed_out_len(&url(&longer, lines.len())) > REPORT_ROOM {
            short.push_str("...\n");
            break;
        }
        short = longer;
    }
    let mut out = url(&short, lines.len());
    for from in (0..lines.len()).rev() {
        let longer = url(&short, from);
        if signed_out_len(&longer) > URL_ROOM {
            break;
        }
        out = longer;
    }
    out
}

/// Whether the findings explain the last game: what is only worth knowing never explains a crash.
fn answered(found: &[Finding], crash: Option<&str>) -> bool {
    found
        .iter()
        .any(|f| f.text != CRASH && (crash.is_none() || f.level != "info"))
}

/// The last game's findings in the launcher's language, or null when no game has left a log.
pub(crate) fn last_game(p: &dyn crate::Platform) -> Answer {
    let dir = core::data_dir();
    let Some((path, at, log)) = newest(&dir, PHONE) else {
        return Ok(Value::Null);
    };
    let running = core::instances::list()
        .iter()
        .any(|i| i.running && (PHONE || Path::new(&i.log) == path));
    let crash = (!running)
        .then(|| {
            core::crash::crash_of(&path).or_else(|| {
                // (a game played since then has a log of its own)
                path.ends_with("game-prev.log")
                    .then(|| p.previous_run_crash())
                    .flatten()
            })
        })
        .flatten();
    let missing = read(&dir.join("missing_content.txt"), false).unwrap_or_default();
    let crash = crash.as_ref().map(|c| c.0.as_str());
    let found = findings(
        &log,
        crash,
        &core::get_settings().map_err(err)?,
        &addons(&missing),
        cfg!(windows),
    );
    let report = report(&log, &found);
    let mut shown = to_json(&found)?;
    for f in shown.as_array_mut().into_iter().flatten() {
        f["text"] = json!(core::i18n::tr(f["text"].as_str().unwrap_or_default()));
        if let Some(label) = f["fix"]["label"].as_str().map(core::i18n::tr) {
            f["fix"]["label"] = json!(label);
        }
    }
    Ok(json!({
        "at": at,
        "findings": shown,
        "answered": answered(&found, crash),
        "issue": issue_url(&log, crash, &report),
        "report": report,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(log: &str, crash: Option<&str>) -> Vec<&'static str> {
        findings(log, crash, &json!({}), &[], true)
            .iter()
            .map(|f| f.text)
            .collect()
    }

    #[test]
    fn each_known_line_gives_its_answer() {
        for (line, text) in [
            (
                "[t ERROR g] ending the session: the graphics device was lost (Unknown: Out of memory)",
                CARD_MEMORY,
            ),
            (
                "[t WARN g] device lost (Unknown): the game goes on in a new start",
                DRIVER,
            ),
            (
                "[t ERROR g] no graphics device could be opened (no adapter can show a window); updating",
                NO_CARD,
            ),
            (
                "[t WARN g] watchdog: the frame's stage 'integrations' has been running for 10 s (a long load, or stuck)",
                PLUGIN,
            ),
            (
                "[t WARN p] plugin a.dll: the host stopped answering (no answer for 20 s); it is left out from now on",
                PLUGIN,
            ),
            (
                "[t WARN g] memory: 400 MB of 8000 MB left, the game holds 5000 MB",
                MEMORY,
            ),
            ("memory allocation of 1966080 bytes failed", MEMORY),
            (
                "[t WARN g] graphics: the driver copies only 252 MB/s towards the card",
                SLOW_DRIVER,
            ),
            (
                "[t INFO h] the phone's heat is \"severe\": the frame limit follows",
                HEAT,
            ),
            (
                "[t WARN g] missing content: 3 objects, 0 splines, 1 textures (list: x)",
                MISSING,
            ),
        ] {
            assert_eq!(said(line, None), [text], "{line}");
        }
    }

    #[test]
    fn harmless_lines_give_nothing() {
        for line in [
            "[t INFO h] the phone's heat is \"none\": the frame limit follows",
            "[t WARN g] missing content: 0 objects, 0 splines, 9 textures (list: x)",
            "[t WARN g] watchdog: the frame's stage 'loading' has been running for 12 s (a long load, or stuck)",
            "[t WARN g] memory: in 5 minutes RAM +500 MB, graphics card +0 MB",
            "[t INFO l] LAN chat bob: the graphics device was lost (x)",
            "[t WARN g] graphics: Card (Vulkan) could not be opened: the renderer's pipelines failed",
        ] {
            assert!(said(line, None).is_empty(), "{line}");
        }
    }

    const ON_VULKAN: &str = "[t INFO r] graphics adapter: RX 7900 (DiscreteGpu, Vulkan, 20000 MB of its own), texture memory taken for it: 9 MB\n";
    const ON_DX12: &str = "[t INFO r] graphics adapter: RX 7900 (DiscreteGpu, Dx12, 20000 MB of its own), texture memory taken for it: 9 MB\n";
    const AGAIN: &str = "[t WARN g] this run was started again after the graphics device was lost (1): lighter graphics for this run\n";

    #[test]
    fn a_restart_does_not_hide_why_the_card_was_lost() {
        let log = format!(
            "{ON_VULKAN}[t WARN g] device lost (Unknown: Out of memory): the game goes on in a new start\n{ON_DX12}{AGAIN}"
        );
        assert_eq!(said(&log, None), [CARD_MEMORY]);
    }

    #[test]
    fn directx_12_is_offered_only_when_vulkan_was_in_use() {
        let lost = "[t WARN g] device lost (Unknown): the game goes on in a new start\n";
        assert_eq!(
            said(&format!("{ON_VULKAN}{lost}{ON_DX12}{AGAIN}"), None),
            [DRIVER_DX12]
        );
        assert_eq!(
            said(&format!("{ON_DX12}{lost}{ON_VULKAN}{AGAIN}"), None),
            [DRIVER]
        );
    }

    #[test]
    fn an_unknown_crash_is_named_only_when_nothing_else_explains_it() {
        assert_eq!(said("", Some("panicked at a.rs")), [CRASH]);
        let lost = "[t ERROR g] ending the session: the graphics device was lost (Unknown)";
        assert_eq!(said(lost, Some("the graphics device was lost")), [DRIVER]);
    }

    #[test]
    fn missing_content_does_not_explain_a_crash() {
        let log = "[t WARN g] missing content: 3 objects, 0 splines, 0 textures (list: x)";
        let says = |crash| answered(&findings(log, crash, &json!({}), &[], true), crash);
        assert!(says(None));
        assert!(!says(Some("panicked at a.rs")));
    }

    #[test]
    fn a_phones_log_counts_from_its_last_game() {
        let log = "[t WARN g] memory: 1 MB of 8000 MB left\n[t INFO g] starting the game: two\n";
        assert!(said(log, None).is_empty());
    }

    #[test]
    fn a_game_closed_by_the_system_is_said_so() {
        let what = "the game closed without a word while it was running (the last it said: x)";
        assert_eq!(
            said("[t INFO g] starting the game: a\n", Some(what)),
            [SYSTEM]
        );
    }

    #[test]
    fn a_fix_already_made_is_not_offered() {
        let log = "[t WARN p] plugin a: the host stopped answering (x); it is left out";
        let fix = |settings| findings(log, None, &settings, &[], false).remove(0).fix;
        assert_eq!(
            fix(json!({"disable_plugins": false})).unwrap().key,
            "disable_plugins"
        );
        assert_eq!(fix(json!({"disable_plugins": true})), None);
    }

    #[test]
    fn the_report_names_nobody_and_lists_the_add_ons() {
        let log = "[t INFO g] system: Windows 11\n[t WARN g] missing content: 1 objects, 0 splines, 0 textures (list: C:\\Users\\Isaac\\.openomsi\\missing_content.txt)\n";
        let list = addons("map: x\n\nSceneryobjects/Foo (2 files)\n  object: a (9 files)\n");
        assert_eq!(list, ["Sceneryobjects/Foo (2 files)"]);
        let text = report(log, &findings(log, None, &json!({}), &list, true));
        assert!(text.contains("system: Windows 11"), "{text}");
        assert!(text.contains("  - Sceneryobjects/Foo (2 files)"), "{text}");
        assert!(!text.contains("Isaac"), "{text}");
    }

    #[test]
    fn an_issue_holds_the_report_and_the_end_of_the_log_only() {
        let mut log = "[t INFO g] /home/isaac/é ``` & more\n".repeat(5000);
        log.push_str("[t INFO g] the very end\n");
        let issue = issue_url(&log, Some("panicked"), "openOMSI 1");
        assert!(signed_out_len(&issue) <= URL_ROOM, "{issue}");
        let url = url::Url::parse(&issue).unwrap();
        let of = |key| url.query_pairs().find(|(k, _)| k == key).unwrap().1;
        assert_eq!(of("title"), "Crash: panicked");
        let body = of("body");
        assert!(body.contains("openOMSI 1") && body.contains("the very end"));
        assert!(!body.contains("isaac"), "{body}");
        assert_eq!(body.matches("```").count(), 4);
        assert!(issue_url("", None, "x").contains("title=Problem+in+the+last+game"));
        let long = "Дорога ".repeat(15) + "\n";
        let issue = issue_url(&long.repeat(200), Some(&long), &long.repeat(40));
        assert!(signed_out_len(&issue) <= URL_ROOM, "{issue}");
    }

    #[test]
    fn the_newest_log_is_read_and_a_long_one_is_cut_in_the_middle() {
        let dir = std::env::temp_dir().join(format!("openomsi-last-game-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(newest(&dir, false).is_none());
        let mut long = b"first\n".to_vec();
        long.resize((HEAD + TAIL) as usize + 1000, b'x');
        long.extend_from_slice(b"\nlast");
        std::fs::write(dir.join("game-2.log"), &long).unwrap();
        std::fs::write(dir.join("launcher.log"), "no").unwrap();
        let (path, _, text) = newest(&dir, false).unwrap();
        assert!(path.ends_with("game-2.log"));
        assert!(text.starts_with("first\n") && text.ends_with("\nlast"));
        assert_eq!(text.len() as u64, HEAD + TAIL + 1);
        let (_, _, text) = newest(&dir, true).unwrap();
        assert!(!last_run(&text).contains("first") && text.ends_with("\nlast"));
        std::fs::write(dir.join("game-2.log"), "launcher only").unwrap();
        assert!(newest(&dir, true).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
