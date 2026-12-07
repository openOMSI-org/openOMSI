//! The variables and commands of the developer tools: one registry that the console, the
//! widgets and the input scripts all go through.
//!
//! A variable keeps its value as text in a canonical form (`1`/`0` for a switch, a number as
//! Rust prints it, an option by its name); the typed getters parse it. Most variables are
//! the tools' own and change at once. A variable with [`APP`] belongs to the game (the time,
//! the weather, a setting): the registry keeps the value the game last published, and a
//! write is queued in [`Vars::changes`] for the game to carry out and publish back.

use std::collections::BTreeMap;
use std::path::Path;

/// Saved in `vars.cfg` and read again at the next start.
pub const ARCHIVE: u8 = 1;
/// Shown, never written from outside (a measurement, a build fact, an environment flag).
pub const READONLY: u8 = 2;
/// The game's own: a write is a request the game carries out (see the module's notes).
pub const APP: u8 = 4;

/// What values a variable takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Int {
        min: i64,
        max: i64,
    },
    Float {
        min: f64,
        max: f64,
        step: f64,
    },
    Text,
    /// One of these names (case is ignored when set; an index into the list is taken too).
    Enum(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Var {
    pub name: String,
    pub help: String,
    pub kind: Kind,
    pub value: String,
    pub default: String,
    pub flags: u8,
}

impl Var {
    pub fn is(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    pub fn on(&self) -> bool {
        self.value == "1"
    }
}

/// What the console offers after a command's name.
#[derive(Clone, Debug, PartialEq)]
pub enum Complete {
    Nothing,
    Vars,
    Commands,
    Widgets,
    Options(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Cmd {
    pub name: String,
    pub usage: String,
    pub help: String,
    /// Carried out by the game (queued in [`Vars::calls`]), not by the tools.
    pub app: bool,
    pub complete: Complete,
}

#[derive(Default)]
pub struct Vars {
    vars: BTreeMap<String, Var>,
    cmds: BTreeMap<String, Cmd>,
    /// Values read from `vars.cfg` before their variable was defined.
    preset: BTreeMap<String, String>,
    /// Writes of the game's variables, for the game to carry out: (name, value).
    pub changes: Vec<(String, String)>,
    /// Command lines for the game.
    pub calls: Vec<String>,
    /// An archived variable changed since `vars.cfg` was written.
    pub archive_dirty: bool,
    pub aliases: BTreeMap<String, String>,
}

/// `text` as a switch: 1/0, on/off, true/false, yes/no.
pub fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" | "y" => Some(true),
        "0" | "off" | "false" | "no" | "n" => Some(false),
        _ => None,
    }
}

/// A number with no more places than it needs.
pub fn fmt_float(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

impl Kind {
    /// `text` in the canonical form of this kind, or why it is no value of it.
    pub fn normalize(&self, text: &str) -> Result<String, String> {
        let t = text.trim();
        match self {
            Kind::Bool => parse_bool(t)
                .map(|b| if b { "1" } else { "0" }.to_string())
                .ok_or_else(|| format!("'{t}' is not 0 or 1")),
            Kind::Int { min, max } => t
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| (v.round() as i64).clamp(*min, *max).to_string())
                .ok_or_else(|| format!("'{t}' is not a whole number")),
            Kind::Float { min, max, step } => t
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| {
                    let v = v.clamp(*min, *max);
                    let v = if *step > 0.0 {
                        (v / step).round() * step
                    } else {
                        v
                    };
                    fmt_float(v)
                })
                .ok_or_else(|| format!("'{t}' is not a number")),
            Kind::Text => Ok(t.to_string()),
            Kind::Enum(options) => options
                .iter()
                .find(|o| o.eq_ignore_ascii_case(t))
                .or_else(|| t.parse::<usize>().ok().and_then(|i| options.get(i)))
                .cloned()
                .ok_or_else(|| format!("'{t}' is not one of {}", options.join(", "))),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Kind::Bool => "0/1".into(),
            Kind::Int { min, max } => format!("integer {min}..{max}"),
            Kind::Float { min, max, .. } => {
                format!("number {}..{}", fmt_float(*min), fmt_float(*max))
            }
            Kind::Text => "text".into(),
            Kind::Enum(o) => o.join(" | "),
        }
    }
}

impl Vars {
    /// Add variable `name` (or redefine it: its value is kept when it still fits). A value
    /// read from `vars.cfg` for it is taken over.
    pub fn define(&mut self, name: &str, kind: Kind, default: &str, flags: u8, help: &str) {
        let default = kind
            .normalize(default)
            .unwrap_or_else(|_| default.to_string());
        let old = self.vars.get(name).map(|v| v.value.clone());
        let preset = self.preset.remove(name);
        let value = old
            .or(preset)
            .and_then(|v| kind.normalize(&v).ok())
            .unwrap_or_else(|| default.clone());
        if flags & APP != 0 && flags & ARCHIVE != 0 && value != default {
            // (an archived value of the game's: the game is told at the start)
            self.changes.push((name.to_string(), value.clone()));
        }
        self.vars.insert(
            name.to_string(),
            Var {
                name: name.to_string(),
                help: help.to_string(),
                kind,
                value,
                default,
                flags,
            },
        );
    }

    pub fn bool_var(&mut self, name: &str, default: bool, flags: u8, help: &str) {
        self.define(
            name,
            Kind::Bool,
            if default { "1" } else { "0" },
            flags,
            help,
        );
    }

    pub fn command(&mut self, name: &str, usage: &str, app: bool, complete: Complete, help: &str) {
        self.cmds.insert(
            name.to_string(),
            Cmd {
                name: name.to_string(),
                usage: usage.to_string(),
                help: help.to_string(),
                app,
                complete,
            },
        );
    }

    pub fn var(&self, name: &str) -> Option<&Var> {
        self.vars.get(name)
    }

    pub fn cmd(&self, name: &str) -> Option<&Cmd> {
        self.cmds.get(name)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(|v| v.value.as_str())
    }

    pub fn on(&self, name: &str) -> bool {
        self.vars.get(name).is_some_and(Var::on)
    }

    pub fn float(&self, name: &str) -> f64 {
        self.get(name).and_then(|v| v.parse().ok()).unwrap_or(0.0)
    }

    pub fn int(&self, name: &str) -> i64 {
        self.get(name).and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    /// Set `name` from outside (the console, a widget): validated and put in canonical
    /// form; a game's variable is queued for the game. The value it now has, or why not.
    pub fn set(&mut self, name: &str, text: &str) -> Result<String, String> {
        let v = self
            .vars
            .get_mut(name)
            .ok_or_else(|| format!("no variable {name}"))?;
        if v.is(READONLY) {
            return Err(format!("{name} is read-only"));
        }
        let value = v.kind.normalize(text)?;
        if v.is(APP) {
            self.changes.push((name.to_string(), value.clone()));
        }
        if v.is(ARCHIVE) && v.value != value {
            self.archive_dirty = true;
        }
        v.value = value.clone();
        Ok(value)
    }

    /// A switch turned over (a number: between 0 and 1).
    pub fn toggle(&mut self, name: &str) -> Result<String, String> {
        let next = if self.on(name) { "0" } else { "1" };
        self.set(name, next)
    }

    pub fn reset(&mut self, name: &str) -> Result<String, String> {
        let d = self
            .vars
            .get(name)
            .map(|v| v.default.clone())
            .ok_or_else(|| format!("no variable {name}"))?;
        self.set(name, &d)
    }

    /// The game says what its variable is now (no request is made of it).
    pub fn publish(&mut self, name: &str, value: &str) {
        if let Some(v) = self.vars.get_mut(name) {
            if v.value != value {
                v.value = value.to_string();
            }
        }
    }

    /// Take a variable away (a setting the game no longer has).
    pub fn remove(&mut self, name: &str) {
        self.vars.remove(name);
    }

    pub fn vars(&self) -> impl Iterator<Item = &Var> {
        self.vars.values()
    }

    pub fn cmds(&self) -> impl Iterator<Item = &Cmd> {
        self.cmds.values()
    }

    /// Names of variables and commands starting with `prefix` (case ignored), sorted.
    pub fn names_from(&self, prefix: &str) -> Vec<String> {
        let p = prefix.to_ascii_lowercase();
        let mut out: Vec<String> = self
            .vars
            .keys()
            .chain(self.cmds.keys())
            .chain(self.aliases.keys())
            .filter(|n| n.to_ascii_lowercase().starts_with(&p))
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Variables and commands whose name or help has `text` in it.
    pub fn search(&self, text: &str) -> Vec<String> {
        let q = text.to_ascii_lowercase();
        let hit = |n: &str, h: &str| {
            n.to_ascii_lowercase().contains(&q) || h.to_ascii_lowercase().contains(&q)
        };
        let mut out: Vec<String> = self
            .vars
            .values()
            .filter(|v| hit(&v.name, &v.help))
            .map(|v| v.name.clone())
            .chain(
                self.cmds
                    .values()
                    .filter(|c| hit(&c.name, &c.help))
                    .map(|c| c.name.clone()),
            )
            .collect();
        out.sort();
        out
    }

    /// The archived variables that differ from their defaults, as `vars.cfg` keeps them.
    pub fn archive_text(&self) -> String {
        let mut out = String::from("# openOMSI developer tools: saved variables (name value)\n");
        for v in self.vars.values().filter(|v| v.is(ARCHIVE)) {
            if v.value != v.default {
                out.push_str(&format!("{} {}\n", v.name, quote(&v.value)));
            }
        }
        for (k, v) in &self.aliases {
            out.push_str(&format!("alias {k} {}\n", quote(v)));
        }
        out
    }

    /// Read `vars.cfg`'s text: values for variables (now or when they are defined) and the
    /// aliases.
    pub fn read_archive(&mut self, text: &str) {
        for line in text.lines() {
            let words = crate::exec::words(line);
            match words.as_slice() {
                [a, name, rest @ ..] if a == "alias" && !rest.is_empty() => {
                    self.aliases.insert(name.clone(), rest.join(" "));
                }
                [name, value] => {
                    if let Some(v) = self.vars.get_mut(name) {
                        if let Ok(x) = v.kind.normalize(value) {
                            v.value = x;
                        }
                    } else {
                        self.preset.insert(name.clone(), value.clone());
                    }
                }
                _ => {}
            }
        }
    }

    pub fn load(&mut self, path: &Path) {
        if let Ok(t) = std::fs::read_to_string(path) {
            self.read_archive(&t);
        }
    }

    pub fn save(&mut self, path: &Path) {
        self.archive_dirty = false;
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = std::fs::write(path, self.archive_text()) {
            log::warn!("devtools: {}: {e}", path.display());
        }
    }
}

/// A value as a console word: in quotes when it has spaces or is empty.
pub fn quote(v: &str) -> String {
    if v.is_empty() || v.contains(char::is_whitespace) || v.contains(';') || v.contains('"') {
        format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_kept_in_canonical_form() {
        let mut v = Vars::default();
        v.bool_var("a", false, 0, "");
        v.define("n", Kind::Int { min: 0, max: 10 }, "3", 0, "");
        v.define(
            "f",
            Kind::Float {
                min: 0.0,
                max: 2.0,
                step: 0.25,
            },
            "1",
            0,
            "",
        );
        v.define(
            "e",
            Kind::Enum(vec!["low".into(), "high".into()]),
            "low",
            0,
            "",
        );
        assert_eq!(v.set("a", "on").unwrap(), "1");
        assert_eq!(v.set("n", "42").unwrap(), "10");
        assert_eq!(v.set("f", "0,6").unwrap(), "0.5");
        assert_eq!(v.set("e", "HIGH").unwrap(), "high");
        assert_eq!(v.set("e", "0").unwrap(), "low");
        assert!(v.set("e", "mid").is_err());
        assert!(v.set("nope", "1").is_err());
        assert_eq!(v.toggle("a").unwrap(), "0");
    }

    #[test]
    fn game_variables_are_requests_and_read_only_ones_refuse() {
        let mut v = Vars::default();
        v.define("time", Kind::Text, "12:00", APP, "");
        v.define("fps", Kind::Text, "0", READONLY, "");
        v.set("time", "08:30").unwrap();
        assert_eq!(v.changes, vec![("time".into(), "08:30".into())]);
        assert!(v.set("fps", "1").is_err());
        v.publish("fps", "60");
        assert_eq!(v.get("fps"), Some("60"));
    }

    #[test]
    fn the_archive_keeps_changed_values_and_aliases() {
        let mut v = Vars::default();
        v.bool_var("keep", false, ARCHIVE, "");
        v.bool_var("skip", false, 0, "");
        v.set("keep", "1").unwrap();
        v.set("skip", "1").unwrap();
        v.aliases.insert("q".into(), "open perf; open log".into());
        let text = v.archive_text();
        let mut w = Vars::default();
        w.read_archive(&text);
        w.bool_var("keep", false, ARCHIVE, "");
        w.bool_var("skip", false, 0, "");
        assert!(w.on("keep") && !w.on("skip"));
        assert_eq!(w.aliases["q"], "open perf; open log");
    }
}
