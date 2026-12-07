//! The tools' own commands, and the running of a console line.

use crate::logbus::{self, Level};
use crate::vars::{Complete, Kind, Vars, quote};
use crate::{DevTools, World};

pub(crate) fn say(text: &str) {
    for l in text.lines() {
        logbus::push(Level::Output, "", l);
    }
}

pub(crate) fn fail(text: &str) {
    logbus::push(Level::Error, "console", text);
}

pub fn define(v: &mut Vars) {
    let c =
        |v: &mut Vars, n: &str, u: &str, comp: Complete, h: &str| v.command(n, u, false, comp, h);
    c(
        v,
        "help",
        "[name]",
        Complete::Commands,
        "What a variable or command is; all commands without a name.",
    );
    c(
        v,
        "find",
        "<text>",
        Complete::Nothing,
        "Variables and commands whose name or help has the text.",
    );
    c(
        v,
        "list",
        "[prefix]",
        Complete::Nothing,
        "Variables starting with the prefix, with their values.",
    );
    c(
        v,
        "set",
        "<var> <value>",
        Complete::Vars,
        "Set a variable (as `<var> <value>`).",
    );
    c(v, "toggle", "<var>", Complete::Vars, "Turn a switch over.");
    c(
        v,
        "reset",
        "<var>",
        Complete::Vars,
        "Set a variable back to its default.",
    );
    c(
        v,
        "echo",
        "<text>",
        Complete::Nothing,
        "Write the text into the console.",
    );
    c(
        v,
        "clear",
        "",
        Complete::Nothing,
        "Empty the console and the log view.",
    );
    c(v, "open", "<widget>", Complete::Widgets, "Open a widget.");
    c(
        v,
        "close",
        "<widget|all>",
        Complete::Widgets,
        "Close a widget, or all of them.",
    );
    c(
        v,
        "widget",
        "<widget>",
        Complete::Widgets,
        "Open a widget, or close it when it is open.",
    );
    c(v, "widgets", "", Complete::Nothing, "List the widgets.");
    c(
        v,
        "layout",
        "save|load|reset",
        Complete::Options(vec!["save".into(), "load".into(), "reset".into()]),
        "Save, read again or reset the windows' layout.",
    );
    c(
        v,
        "alias",
        "[name [line]]",
        Complete::Nothing,
        "Name a line (kept); list the aliases without a name.",
    );
    c(
        v,
        "unalias",
        "<name>",
        Complete::Nothing,
        "Forget an alias.",
    );
    c(
        v,
        "exec",
        "<file>",
        Complete::Nothing,
        "Run every line of a file (relative to ~/.openomsi/devtools).",
    );
    c(
        v,
        "log",
        "save <file>|record <file>|stop|level <level>",
        Complete::Options(vec![
            "save".into(),
            "record".into(),
            "stop".into(),
            "level".into(),
        ]),
        "Write the kept log to a file, record new lines to one, or set the console's level.",
    );
    c(
        v,
        "perf",
        "record [file]|stop|reset|print|pause",
        Complete::Options(vec![
            "record".into(),
            "stop".into(),
            "reset".into(),
            "print".into(),
            "pause".into(),
        ]),
        "Record every frame to CSV, stop, start over, print the figures, pause the tracker.",
    );
    c(
        v,
        "sys",
        "print|copy",
        Complete::Options(vec!["print".into(), "copy".into()]),
        "The system information into the console or the clipboard.",
    );
    c(
        v,
        "bar",
        "show|hide|toggle",
        Complete::Options(vec!["show".into(), "hide".into(), "toggle".into()]),
        "Show or hide the tools: the menu bar and the open windows (Ctrl+Shift+D).",
    );
    c(
        v,
        "bus.watch",
        "<name|$name>",
        Complete::Nothing,
        "Watch a script variable of the player's bus ($: a string variable).",
    );
    c(
        v,
        "bus.unwatch",
        "<name|$name>",
        Complete::Nothing,
        "Stop watching a script variable.",
    );
    c(
        v,
        "bus.set",
        "<name>=<value>",
        Complete::Nothing,
        "Set a script variable of the player's bus once.",
    );
    c(
        v,
        "bus.hold",
        "<name>=<value>",
        Complete::Nothing,
        "Hold a script variable at a value every frame.",
    );
    c(
        v,
        "bus.release",
        "<name>",
        Complete::Nothing,
        "Let a held variable go.",
    );
    c(
        v,
        "bus.vars",
        "[text]",
        Complete::Nothing,
        "The bus's script variables with the text in their name, and their values.",
    );
    c(
        v,
        "bus.mirror",
        "<n> <dx>,<dy>,<dz>,<dyaw>,<dpitch>,<dfov>",
        Complete::Nothing,
        "Move, turn and widen a mirror of the bus.",
    );
    c(
        v,
        "bus.mirror_block",
        "<n>",
        Complete::Nothing,
        "Copy a mirror's [add_camera_reflexion_2] block.",
    );
    c(
        v,
        "bus.overlay",
        "<name>|all|none",
        Complete::Options(
            crate::widgets::bus_overlay::KEYS
                .iter()
                .map(|k| k.to_string())
                .chain(["all".to_string(), "none".to_string()])
                .collect(),
        ),
        "Show or hide an overlay of the bus's files over the picture.",
    );
    c(
        v,
        "bus.auto_reload",
        "[on|off]",
        Complete::Options(vec!["on".into(), "off".into()]),
        "Read the bus's files again when they change (while a bus tool is open).",
    );
    c(
        v,
        "ai.select",
        "<id>|nearest|none",
        Complete::Nothing,
        "Choose an AI vehicle for the traffic widget and the overlays.",
    );
    c(
        v,
        "ai.list",
        "[n]",
        Complete::Nothing,
        "The nearest AI vehicles with their state.",
    );
    c(
        v,
        "people.select",
        "<id>|nearest|none",
        Complete::Nothing,
        "Choose a person for the people widget and the overlays.",
    );
}

/// Run `line` (its commands one after another).
pub fn exec(d: &mut DevTools, world: &mut World, line: &str) {
    logbus::push(Level::Input, "", line);
    run(d, world, line, 0);
}

fn run(d: &mut DevTools, world: &mut World, line: &str, depth: u32) {
    for cmd in crate::exec::commands(line) {
        let w = crate::exec::words(&cmd);
        let Some(name) = w.first() else { continue };
        if let Some(a) = d.vars.aliases.get(name).cloned() {
            if depth > 8 {
                fail("aliases nest too deep");
                return;
            }
            run(d, world, &a, depth + 1);
            continue;
        }
        let args = &w[1..];
        let rest = cmd[name.len().min(cmd.len())..].trim();
        if builtin(d, world, name, args, rest) {
            continue;
        }
        if let Some(c) = d.vars.cmd(name) {
            if c.app {
                d.vars.calls.push(cmd.clone());
            } else {
                fail(&format!("{name}: {}", c.usage));
            }
            continue;
        }
        if d.vars.var(name).is_some() {
            if args.is_empty() {
                print_var(&d.vars, name);
            } else {
                set_var(&mut d.vars, name, &args.join(" "));
            }
            continue;
        }
        let near = d.vars.names_from(&name[..name.len().min(3)]);
        if near.is_empty() {
            fail(&format!("unknown command or variable: {name}"));
        } else {
            fail(&format!(
                "unknown command or variable: {name} (try: {})",
                near.into_iter().take(6).collect::<Vec<_>>().join(", ")
            ));
        }
    }
}

fn print_var(vars: &Vars, name: &str) {
    if let Some(v) = vars.var(name) {
        say(&format!(
            "{} = {}   ({}; default {})",
            v.name,
            quote(&v.value),
            v.kind.describe(),
            quote(&v.default)
        ));
    }
}

fn set_var(vars: &mut Vars, name: &str, value: &str) {
    match vars.set(name, value) {
        Ok(v) => say(&format!("{name} = {}", quote(&v))),
        Err(e) => fail(&e),
    }
}

/// A variable's name and value from `a=b` or `a b`.
pub(crate) fn assignment(rest: &str) -> Option<(String, String)> {
    let (n, v) = rest.split_once('=').or_else(|| rest.split_once(' '))?;
    Some((n.trim().to_string(), v.trim().trim_matches('"').to_string()))
}

fn builtin(d: &mut DevTools, world: &mut World, name: &str, args: &[String], rest: &str) -> bool {
    let a0 = args.first().map(String::as_str).unwrap_or("");
    match name {
        "help" => help(&d.vars, a0),
        "find" => {
            let hits = d.vars.search(rest);
            if hits.is_empty() {
                say("nothing found");
            }
            for n in hits.iter().take(200) {
                let help = d
                    .vars
                    .var(n)
                    .map(|v| v.help.clone())
                    .or_else(|| d.vars.cmd(n).map(|c| c.help.clone()))
                    .unwrap_or_default();
                say(&format!("{n:<34} {help}"));
            }
            if hits.len() > 200 {
                say(&format!("... {} more", hits.len() - 200));
            }
        }
        "list" => {
            let mut n = 0;
            for v in d.vars.vars().filter(|v| {
                v.name.starts_with(a0) && (!a0.is_empty() || !v.name.starts_with("env."))
            }) {
                say(&format!("{:<34} {}", v.name, quote(&v.value)));
                n += 1;
            }
            say(&format!("{n} variables"));
        }
        "set" => match args {
            [n, v @ ..] if !v.is_empty() => set_var(&mut d.vars, n, &v.join(" ")),
            _ => fail("set <var> <value>"),
        },
        "toggle" => match d.vars.toggle(a0) {
            Ok(v) => say(&format!("{a0} = {v}")),
            Err(e) => fail(&e),
        },
        "reset" => match d.vars.reset(a0) {
            Ok(v) => say(&format!("{a0} = {}", quote(&v))),
            Err(e) => fail(&e),
        },
        "echo" => say(rest),
        "clear" => logbus::clear(),
        "open" | "widget" | "close" => {
            if a0 == "all" && name == "close" {
                let ids: Vec<String> = d.wm.wins.iter().map(|w| w.id.clone()).collect();
                for id in ids {
                    d.wm.close(&id);
                }
            } else if d.wm.get(a0).is_none() {
                fail(&format!(
                    "no widget {a0} (widgets: {})",
                    crate::widget_ids().join(", ")
                ));
            } else {
                match name {
                    "open" => {
                        d.wm.open(a0);
                        // (a widget opened is shown, with the bar)
                        let _ = d.vars.set("dev.bar", "1");
                    }
                    "close" => d.wm.close(a0),
                    _ => {
                        d.wm.toggle(a0);
                        if d.wm.is_open(a0) {
                            let _ = d.vars.set("dev.bar", "1");
                        }
                    }
                }
            }
        }
        "widgets" => {
            for w in crate::WIDGETS {
                say(&format!(
                    "{:<14} {}{}",
                    w.id,
                    w.title,
                    if d.wm.is_open(w.id) { "  (open)" } else { "" }
                ));
            }
        }
        "layout" => match a0 {
            "save" => {
                d.save_layout();
                say("layout saved");
            }
            "load" => match std::fs::read_to_string(d.dir.join("layout.cfg")) {
                Ok(t) => d.wm.read_layout(&t),
                Err(e) => fail(&e.to_string()),
            },
            "reset" => d.wm.reset(),
            _ => fail("layout save|load|reset"),
        },
        "alias" => match args {
            [] => {
                for (k, v) in &d.vars.aliases {
                    say(&format!("{k} = {v}"));
                }
            }
            [n] => match d.vars.aliases.get(n) {
                Some(v) => say(&format!("{n} = {v}")),
                None => fail(&format!("no alias {n}")),
            },
            [n, ..] => {
                let line = rest[n.len()..].trim().trim_matches('"').to_string();
                d.vars.aliases.insert(n.clone(), line);
                d.vars.archive_dirty = true;
            }
        },
        "unalias" => {
            d.vars.aliases.remove(a0);
            d.vars.archive_dirty = true;
        }
        "exec" => {
            let p = d.dir.join(a0);
            match std::fs::read_to_string(&p) {
                Ok(t) => {
                    for l in t.lines() {
                        run(d, world, l, 1);
                    }
                }
                Err(e) => fail(&format!("{}: {e}", p.display())),
            }
        }
        "log" => log_cmd(d, args),
        "perf" => perf_cmd(d, args),
        "sys" => match a0 {
            "copy" => {
                d.clipboard = Some(d.sys.text());
                say("system information copied");
            }
            _ => say(&d.sys.text()),
        },
        "bar" => {
            let show = match a0 {
                "show" => true,
                "hide" => false,
                _ => !d.vars.on("dev.bar"),
            };
            let _ = d.vars.set("dev.bar", if show { "1" } else { "0" });
        }
        n if n.starts_with("bus.") => crate::widgets::modding::command(d, world, n, args, rest),
        "ai.select" | "ai.list" => {
            crate::widgets::traffic::command(&mut d.traffic, world, name, a0)
        }
        "people.select" => crate::widgets::people::command(&mut d.people, world, a0),
        _ => return false,
    }
    true
}

fn help(vars: &Vars, name: &str) {
    if name.is_empty() {
        say(
            "Commands (help <name> for one; find <text> searches; <var> prints it, <var> <value> sets it):",
        );
        let mut app = Vec::new();
        for c in vars.cmds() {
            let line = format!("  {:<18} {:<30} {}", c.name, c.usage, c.help);
            if c.app { app.push(line) } else { say(&line) }
        }
        if !app.is_empty() {
            say("The game's commands:");
            for l in app {
                say(&l);
            }
        }
        say("Variables: list [prefix], or open the Variables widget (System menu).");
        return;
    }
    if let Some(c) = vars.cmd(name) {
        say(&format!("{} {}\n  {}", c.name, c.usage, c.help));
    } else if let Some(v) = vars.var(name) {
        print_var(vars, name);
        say(&format!("  {}", v.help));
        if let Kind::Enum(o) = &v.kind {
            say(&format!("  one of: {}", o.join(", ")));
        }
    } else {
        fail(&format!("no command or variable {name}"));
    }
}

fn log_cmd(d: &mut DevTools, args: &[String]) {
    let a1 = args.get(1).map(String::as_str);
    match args.first().map(String::as_str) {
        Some("save") => {
            let p = a1
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| d.dir.join(stamp("log", "txt")));
            match logbus::save(&p) {
                Ok(n) => say(&format!("{n} lines written to {}", p.display())),
                Err(e) => fail(&e.to_string()),
            }
        }
        Some("record") => {
            let p = a1
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| d.dir.join(stamp("log", "txt")));
            match logbus::record_to(Some(&p)) {
                Ok(()) => say(&format!("recording the log to {}", p.display())),
                Err(e) => fail(&e.to_string()),
            }
        }
        Some("stop") => {
            let _ = logbus::record_to(None);
            say("log recording stopped");
        }
        Some("level") => set_var(&mut d.vars, "log.capture", a1.unwrap_or("info")),
        _ => fail("log save <file>|record <file>|stop|level <level>"),
    }
}

fn perf_cmd(d: &mut DevTools, args: &[String]) {
    match args.first().map(String::as_str) {
        Some("record") => {
            let p = args
                .get(1)
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| d.dir.join(stamp("perf", "csv")));
            match d.perf.record(&p) {
                Ok(()) => say(&format!("recording every frame to {}", p.display())),
                Err(e) => fail(&e.to_string()),
            }
        }
        Some("stop") => match d.perf.stop_recording() {
            Some((p, n)) => say(&format!("{n} frames written to {}", p.display())),
            None => fail("nothing is being recorded"),
        },
        Some("reset") => d.perf.reset(),
        Some("pause") => d.perf.paused = !d.perf.paused,
        Some("print") | None => say(&d.perf.report()),
        _ => fail("perf record [file]|stop|reset|print|pause"),
    }
}

/// A file name with the date and time in it.
fn stamp(what: &str, ext: &str) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("{what}-{secs}.{ext}")
}
