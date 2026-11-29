//! A Markdown reference written from the registry: a table per group of functions and one of
//! the events. docs/PLUGIN_API.md is the published reference; the `api_manifest` test checks it
//! names every function and event of the registry.

use super::{ApiFn, Perm, events, registry};

/// The groups in the order of the documentation, with their headings.
pub const GROUPS: &[(&str, &str)] = &[
    ("vehicle", "The player's bus"),
    ("data", "Game data getters"),
    ("hof", "The loaded HOF depot file"),
    ("duty", "Duty and timetable"),
    ("map", "The map"),
    ("object", "Scenery objects (for scripts a .sco names)"),
    ("traffic", "AI traffic"),
    ("people", "People"),
    ("time", "Time"),
    ("weather", "Weather"),
    ("camera", "Camera"),
    ("input", "Input"),
    ("audio", "Sound"),
    ("ui", "On screen"),
    ("scene", "Cables and meshes in the world"),
    ("events", "Events, timers and watches"),
    ("plugin", "The plugin itself"),
    ("storage", "Storage and files"),
    ("process", "External programs"),
    ("network", "Programs on this computer"),
    ("system", "Full access: files, network, commands"),
    ("lan", "LAN games"),
    ("game", "The game"),
    ("util", "Helpers"),
];

/// Where a generated part starts and ends in a Markdown file (see `splice`).
pub const BEGIN: &str = "<!-- api:begin (written from the registry: OMSI_API_BLESS=1 cargo test -p omsi-plugin api_manifest) -->";
pub const END: &str = "<!-- api:end -->";

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn signature(f: &ApiFn) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            if p.optional {
                format!("[{}]", p.name)
            } else {
                p.name.to_string()
            }
        })
        .collect();
    format!("`omsi.{}({})`", f.name, params.join(", "))
}

/// The generated Markdown.
pub fn markdown() -> String {
    let mut out = String::new();
    out.push_str(BEGIN);
    out.push_str("\n\n");
    for (group, title) in GROUPS {
        let fns: Vec<&&ApiFn> = registry().iter().filter(|f| f.group == *group).collect();
        if fns.is_empty() {
            continue;
        }
        out.push_str(&format!("#### {title}\n\n| Function | Returns | What it does | Since |\n| --- | --- | --- | --- |\n"));
        for f in fns {
            let perm = if f.perm == Perm::None {
                String::new()
            } else {
                format!(" *Permission: `{}`.*", f.perm.as_str())
            };
            out.push_str(&format!(
                "| {} | {} | {}{} | {} |\n",
                signature(f),
                cell(f.returns),
                cell(f.doc),
                perm,
                f.since
            ));
        }
        out.push('\n');
    }
    out.push_str(
        "#### Events\n\n| Event | Arguments | When | Since |\n| --- | --- | --- | --- |\n",
    );
    for e in events::EVENTS {
        let args = if e.args.is_empty() {
            "-".to_string()
        } else {
            e.args
                .iter()
                .map(|a| format!("`{a}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            e.name,
            args,
            cell(e.doc),
            e.since
        ));
    }
    out.push('\n');
    out.push_str(END);
    out
}

/// Replace the generated part of a docs text (None: it has no markers).
pub fn splice(doc: &str) -> Option<String> {
    let a = doc.find(BEGIN)?;
    let b = doc[a..].find(END)? + a + END.len();
    Some(format!("{}{}{}", &doc[..a], markdown(), &doc[b..]))
}
