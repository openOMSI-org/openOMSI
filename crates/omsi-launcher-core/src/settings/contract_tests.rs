//! What each setting reads from a file and writes back, held to `contract.txt`: players' files
//! depend on it. A setting that is not in the list yet passes; after a wanted change run the
//! test with `UPDATE_SETTINGS_CONTRACT=1` and look at the diff.

use crate::{settings_from_text_on, settings_to_text};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A value no setting knows: what it gives is listed as `else`.
const UNKNOWN: &str = "abc";

const VALUES: &str = "0 1 2 -1 0.1 0.3 1.7 3 15.5 46 100 250 1000 1e9 -1e9 nan inf 50% x4 \
    true TRUE on yes false off no none disabled auto low Medium high eco every full standard \
    enhanced enhanced_plus vanilla omsi OMSI original street all max far farthest normal player \
    compact detailed opentrack udp Tobii light dark front first_two rear as_bus always never \
    improved mixed advanced simple open ptt beta stable direct 12h 24h british imperial vulkan dx12 \
    d3d11 gl xbox ps4 PS5 ultra balanced performance custom quality native ultra_performance \
    fsr1 fsr3 DLSS metalfx default tickets fr PTB ed-d!b 1920x1080 100x100";

/// Files whose lines act on each other: old versions, other spellings, kept and dropped lines.
const FILES: &[&str] = &[
    "boarding=pay;passenger_animation=enhanced;passenger_mass=0;sim_thread=0",
    "version=1;boarding=pay;passenger_mass=0;sim_thread=0",
    "version=2;boarding=pay;passenger_animation=enhanced",
    "version=3;passenger_animation=enhanced;graphics=vanilla",
    "version=4;passenger_animation=enhanced;graphics=vanilla;shadows=1",
    "version=5;graphics=vanilla;passenger_mass=0;sim_thread=0",
    "version=6;graphics=vanilla;passenger_mass=0;sim_thread=0",
    "version=7;boarding=pay;passenger_animation=enhanced;passenger_mass=0;sim_thread=0",
    "version=7;min_fps=0",
    "version=7;min_fps=45",
    "version=8;min_fps=0",
    "version=8;audio_acoustics=0",
    "version=9;audio_acoustics=0",
    "version=8;audio_headphones=0",
    "version=8;audio_headphones=1",
    "version=9;audio_headphones=off",
    "version=9;discord_status=0",
    "version=10;discord_status=0",
    "version=7;enhanced=1",
    "version=7;enhanced=1;graphics=vanilla",
    "version=7;renderer=enhanced+",
    "version=7;graphics=enhanced_plus;ray_tracing=0",
    "version=7;rt=1;window_size=800x600",
    "version=7;af=2;ambient_occlusion=0;fractal=0;lang=fr;navigator_opacity=0.5;gear_buttons_hold=1",
    "version=7;texture_memory=401;texmemlimit=300;nav_light=1;mx_graphics=1;future=a=b;no value",
    "version=7;nav_light=1;ui_theme=dark",
    "version=7;nav_arrows=1;nav_map_arrows=0",
    "version=7;# ssao=0;msaa=4; MSAA = 8 ;video_memory=1024;video_memory=abc;announce_new=1",
];

fn shown(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

fn lines(text: &str) -> BTreeMap<&str, &str> {
    text.lines().filter_map(|l| l.split_once('=')).collect()
}

/// What came out for `value`: `whole` or `number` when it is the number given, `same` for its text.
fn against(value: &str, came: &Value) -> String {
    match came {
        Value::String(s) if s == value => "same".into(),
        Value::Number(n) if came.as_f64() == value.parse().ok() => {
            if n.is_f64() { "number" } else { "whole" }.into()
        }
        _ => shown(came),
    }
}

/// `result: what gives it; ...`, what comes out as for `UNKNOWN` (or no value) last as `else`.
fn grouped(results: &[(String, String)]) -> String {
    let rest = &results[0].1;
    let mut groups: Vec<(&str, String)> = Vec::new();
    for (value, result) in results.iter().filter(|(_, r)| r != rest) {
        match groups.iter_mut().find(|(r, _)| r == result) {
            Some((_, values)) => write!(values, " {value}").unwrap(),
            None => groups.push((result, value.clone())),
        }
    }
    let mut out = String::new();
    for (result, values) in groups {
        write!(out, "[{result}]: {values}; ").unwrap();
    }
    out + &format!("[{rest}]: else")
}

/// Per key its default, what each value reads as and is written as, and what each value of the
/// launcher's page is written as.
fn behaviours(keys: &[String]) -> BTreeMap<String, String> {
    let everything = |value: &str| -> String {
        let all: String = keys.iter().map(|k| format!("{k}={value}\n")).collect();
        format!("{all}version=10\n")
    };
    let default = settings_from_text_on(Some("version=10"), false);
    let read: Vec<(&str, Value, String)> = [UNKNOWN, ""]
        .into_iter()
        .chain(VALUES.split_whitespace())
        .map(|value| {
            let v = settings_from_text_on(Some(&everything(value)), false);
            let text = settings_to_text(&v, None);
            (value, v, text)
        })
        .collect();
    let page: Vec<(String, String)> = [
        Value::Null,
        json!(true),
        json!(false),
        json!(2),
        json!(-5),
        json!(5000),
        json!(0.3),
        json!(2.6),
        json!("2.6"),
        json!("a\nb"),
    ]
    .into_iter()
    .map(|value| {
        let v: serde_json::Map<_, _> = keys.iter().map(|k| (k.clone(), value.clone())).collect();
        (value.to_string(), settings_to_text(&Value::Object(v), None))
    })
    .collect();
    let read: Vec<_> = read.iter().map(|(p, v, t)| (*p, v, lines(t))).collect();
    let page: Vec<_> = page.iter().map(|(p, t)| (p, lines(t))).collect();
    keys.iter()
        .map(|key| {
            let k = key.as_str();
            let from_file: Vec<(String, String)> = read
                .iter()
                .map(|(p, v, t)| {
                    let text = if t[k] == *p { "same" } else { t[k] };
                    let named = if p.is_empty() { "\"\"" } else { p };
                    (named.into(), format!("{} > {text}", against(p, &v[k])))
                })
                .collect();
            let from_page: Vec<_> = page
                .iter()
                .map(|(p, t)| {
                    let text = if t[k] == **p { "same" } else { t[k] };
                    (p.to_string(), text.to_string())
                })
                .collect();
            let behaviour = format!(
                "default {} | {} | page {}",
                shown(&default[k]),
                grouped(&from_file),
                grouped(&from_page)
            );
            (key.clone(), behaviour)
        })
        .collect()
}

fn changes(from: &Value, to: &Value) -> String {
    let changed = to.as_object().unwrap().iter();
    let changed = changed.filter(|(k, x)| from.get(k) != Some(x));
    let mut changed: Vec<_> = changed.map(|(k, x)| format!("{k}={}", shown(x))).collect();
    // (omsi-app's dependencies turn serde_json's `preserve_order` on)
    changed.sort();
    or_none(changed)
}

fn or_none(changed: Vec<String>) -> String {
    if changed.is_empty() {
        return "nothing".into();
    }
    changed.join(" ")
}

/// The defaults that differ on a phone and without a file, then `FILES`: what differs from an
/// empty file and, after `>`, the lines written that an empty file does not give.
fn files() -> String {
    let mut out = String::new();
    let base = settings_from_text_on(Some("version=10"), false);
    let written = settings_to_text(&base, None);
    let no_file = settings_from_text_on(None, false);
    let phone = settings_from_text_on(Some("version=10"), true);
    writeln!(out, "no file: {}", changes(&base, &no_file)).unwrap();
    writeln!(out, "phone: {}", changes(&base, &phone)).unwrap();
    for file in FILES {
        let text = file.replace(';', "\n");
        let v = settings_from_text_on(Some(&text), false);
        let new: Vec<_> = settings_to_text(&v, Some(&text))
            .lines()
            .filter(|l| !written.lines().any(|w| w == *l))
            .map(str::to_string)
            .collect();
        writeln!(out, "{file}\n  {} > {}", changes(&base, &v), or_none(new)).unwrap();
    }
    out
}

#[test]
fn every_setting_reads_and_writes_as_players_files_expect() {
    let written = settings_to_text(&json!({}), None);
    let order: Vec<String> = written
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, _)| k.to_string())
        .collect();
    if std::env::var_os("UPDATE_SETTINGS_CONTRACT").is_some() {
        let settings: Vec<_> = order.iter().filter(|k| *k != "version").cloned().collect();
        let mut alike: Vec<(String, Vec<String>)> = Vec::new();
        let behaviours = behaviours(&settings);
        for key in &settings {
            match alike.iter_mut().find(|(b, _)| *b == behaviours[key]) {
                Some((_, keys)) => keys.push(key.clone()),
                None => alike.push((behaviours[key].clone(), vec![key.clone()])),
            }
        }
        let mut out = format!("{}\n\n{}", order.join(" "), files());
        for (behaviour, keys) in alike {
            write!(out, "\n{}\n  {behaviour}\n", keys.join(" ")).unwrap();
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/settings/contract.txt");
        std::fs::write(path, out).unwrap();
        return;
    }
    let contract = include_str!("contract.txt").replace("\r\n", "\n");
    let mut parts = contract.split("\n\n");
    let mut now = order.iter();
    for key in parts.next().unwrap().split(' ') {
        assert!(now.any(|k| k == key), "{key} is gone or moved in the file");
    }
    assert_eq!(files().trim_end(), parts.next().unwrap());
    let expected: Vec<(String, &str)> = parts
        .filter_map(|part| part.split_once('\n'))
        .flat_map(|(keys, b)| keys.split(' ').map(move |k| (k.to_string(), b.trim())))
        .collect();
    let keys: Vec<String> = expected.iter().map(|(k, _)| k.clone()).collect();
    let behaviours = behaviours(&keys);
    for (key, behaviour) in &expected {
        assert_eq!(behaviours[key], *behaviour, "{key}");
    }
}
