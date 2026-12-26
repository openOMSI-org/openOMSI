//! Every key of `server.cfg`, described once (`settings_catalog.json`): its name and help in
//! plain words, the values it takes, and when a change applies. The launcher's panel draws its
//! settings page from it, and the console's `settings`, `get` and `set` read it.

use crate::cfg_edit;
use serde_json::Value;
use std::sync::OnceLock;

/// The catalog as the panel reads it.
pub const CATALOG: &str = include_str!("settings_catalog.json");

/// Keys of `server.cfg` this server reads past: the game's own `--server` uses them, and here
/// the map's tiles are streamed round the players and no parked cars are made.
pub const UNUSED: &[&str] = &["radius", "ai_max_parked"];

/// When a changed key applies to a running server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Applies {
    /// At once (`reload`).
    Live,
    /// When the world is built again (`restart`: the players stay connected).
    World,
    /// When the server's program starts again (`restart server`).
    Restart,
}

#[derive(Debug)]
pub struct Setting {
    pub key: String,
    pub kind: String,
    pub applies: Applies,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<String>,
    /// It may be left empty.
    pub empty: bool,
    /// What the server takes when the key is not in the file at all, where that is not the
    /// value a new file has.
    pub missing: Option<String>,
    pub label: String,
    pub help: String,
    /// Other words somebody may look for it with.
    pub words: Vec<String>,
}

/// The settings, in the panel's order.
pub fn all() -> &'static [Setting] {
    static ALL: OnceLock<Vec<Setting>> = OnceLock::new();
    ALL.get_or_init(|| {
        let v: Value = serde_json::from_str(CATALOG).unwrap_or_default();
        let list = v["settings"].as_array().cloned().unwrap_or_default();
        list.iter().map(read).collect()
    })
}

fn read(s: &Value) -> Setting {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Setting {
        key: text(&s["key"]),
        kind: text(&s["kind"]),
        applies: match s["applies"].as_str() {
            Some("live") => Applies::Live,
            Some("world") => Applies::World,
            _ => Applies::Restart,
        },
        min: s["min"].as_f64(),
        max: s["max"].as_f64(),
        options: s["options"]
            .as_array()
            .map(|o| o.iter().map(text).collect())
            .unwrap_or_default(),
        empty: s["empty"].as_bool().unwrap_or(false),
        missing: s["missing"].as_str().map(str::to_string),
        label: text(&s["en"][0]),
        help: text(&s["en"][1]),
        words: s["words"]
            .as_array()
            .map(|w| w.iter().map(text).collect())
            .unwrap_or_default(),
    }
}

pub fn find(key: &str) -> Option<&'static Setting> {
    all().iter().find(|s| s.key.eq_ignore_ascii_case(key))
}

/// The value a new `server.cfg` has for `key`.
pub fn default_of(key: &str) -> String {
    cfg_edit::get(omsi_lan::server_cfg::DEFAULT_CFG, key).unwrap_or_default()
}

impl Setting {
    pub fn is_password(&self) -> bool {
        self.kind == "password"
    }

    /// What the server takes from `text`, the file's.
    pub fn value_in(&self, text: &str) -> String {
        cfg_edit::get(text, &self.key).unwrap_or_else(|| {
            self.missing
                .clone()
                .unwrap_or_else(|| default_of(&self.key))
        })
    }

    /// `value` as it goes into the file, or what is wrong with it (never the value itself: it
    /// may be a password).
    pub fn check(&self, value: &str) -> Result<String, String> {
        let v = value.trim();
        if v.chars()
            .any(|c| c.is_control() && !(self.is_list() && c == '\n'))
        {
            return Err("one line only, please".into());
        }
        if v.is_empty() {
            return if self.empty {
                Ok(String::new())
            } else {
                Err("it cannot be empty".into())
            };
        }
        match self.kind.as_str() {
            "flag" => match v.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => Ok("1".into()),
                "0" | "false" | "no" | "off" => Ok("0".into()),
                _ => Err("say on or off".into()),
            },
            "int" | "number" => self.number(v),
            "choice" => self
                .options
                .iter()
                .find(|o| o.eq_ignore_ascii_case(v))
                .cloned()
                .ok_or_else(|| format!("one of: {}", self.options.join(", "))),
            "time" => hours_minutes(v).ok_or_else(|| "a time such as 08:00".into()),
            "date" => date(v)
                .then(|| v.to_string())
                .ok_or_else(|| "a date such as 2026-05-31".into()),
            "password" if v.chars().count() < self.min.unwrap_or(0.0) as usize => Err(format!(
                "at least {} characters",
                self.min.unwrap_or_default()
            )),
            "vehicles" | "list" => Ok(v
                .split(['\n', ';'])
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("; ")),
            "text" if v.chars().count() > self.max.unwrap_or(500.0) as usize => Err(format!(
                "at most {} characters",
                self.max.unwrap_or_default()
            )),
            _ => Ok(v.to_string()),
        }
    }

    fn is_list(&self) -> bool {
        matches!(self.kind.as_str(), "vehicles" | "list")
    }

    fn number(&self, v: &str) -> Result<String, String> {
        let (min, max) = (self.min.unwrap_or(f64::MIN), self.max.unwrap_or(f64::MAX));
        // (a decimal comma, as many countries write it)
        let text = v.replace(',', ".");
        let whole = self.kind == "int";
        text.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && (min..=max).contains(n) && (!whole || n.fract() == 0.0))
            .map(|n| n.to_string())
            .ok_or_else(|| {
                let what = if whole { "a whole number" } else { "a number" };
                format!("{what} from {min} to {max}")
            })
    }
}

/// `8:5` as `08:05`.
fn hours_minutes(v: &str) -> Option<String> {
    let (h, m) = v.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

fn date(v: &str) -> bool {
    let parts: Vec<&str> = v.split('-').collect();
    let [y, m, d] = parts[..] else { return false };
    let number = |s: &str, len: usize| (s.len() == len).then(|| s.parse::<u32>().ok()).flatten();
    number(y, 4).is_some_and(|y| y >= 1900)
        && number(m, 2).is_some_and(|m| (1..=12).contains(&m))
        && number(d, 2).is_some_and(|d| (1..=31).contains(&d))
}

/// `admin_web = remote` puts the login on the internet: both passwords need 16 characters
/// (`ServerCfg::load` would keep the panel on this machine otherwise).
pub fn check_together(text: &str) -> Result<(), String> {
    let get = |k: &str| cfg_edit::get(text, k).unwrap_or_default();
    let short = |k: &str| {
        let n = get(k).chars().count();
        n > 0 && n < omsi_lan::admin::REMOTE_MIN_PASSWORD
    };
    if get("admin_web").eq_ignore_ascii_case("remote")
        && [
            "admin_password",
            "moderator_password",
            "dispatcher_password",
        ]
        .iter()
        .any(|k| short(k))
    {
        return Err(format!(
            "admin_web: remote needs passwords of {} characters or more",
            omsi_lan::admin::REMOTE_MIN_PASSWORD
        ));
    }
    let n = |k: &str| get(k).parse::<usize>().unwrap_or(0);
    // (without a line of its own it is off, see `mod_policy`)
    let off = |k: &str| matches!(get(k).as_str(), "" | "0" | "false" | "no" | "off");
    if n("parked_buses") > 0 && off("accept_uploads") {
        return Err("parked_buses: needs accept_uploads on".into());
    }
    Ok(())
}

/// The keys whose value differs between two texts of `server.cfg`.
pub fn changed(old: &str, new: &str) -> Vec<&'static Setting> {
    all()
        .iter()
        .filter(|s| s.value_in(old) != s.value_in(new))
        .collect()
}

/// The settings whose key, name or help holds `word`, for the console.
pub fn matching(word: &str) -> Vec<&'static Setting> {
    let w = word.trim().to_lowercase();
    all()
        .iter()
        .filter(|s| {
            [&s.key, &s.label, &s.help]
                .into_iter()
                .chain(&s.words)
                .any(|t| t.to_lowercase().contains(&w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Value {
        serde_json::from_str(CATALOG).unwrap()
    }

    /// A key added to `server.cfg` has to come here too, or no panel shows it.
    #[test]
    fn every_key_of_a_new_server_cfg_is_in_the_catalog() {
        for line in omsi_lan::server_cfg::DEFAULT_CFG.lines() {
            let Some((key, value)) = line.split_once('=').filter(|_| !line.starts_with('#')) else {
                continue;
            };
            if UNUSED.contains(&key.trim()) {
                assert!(find(key.trim()).is_none(), "{key} does nothing here");
                continue;
            }
            let s = find(key.trim()).unwrap_or_else(|| panic!("{key} is not in the catalog"));
            // (and the value a new file has is one it takes)
            s.check(value).unwrap_or_else(|e| panic!("{key}: {e}"));
        }
    }

    #[test]
    fn every_setting_has_its_group_and_its_texts_in_both_languages() {
        let c = catalog();
        let groups: Vec<&str> = c["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["id"].as_str().unwrap())
            .collect();
        let mut seen = std::collections::HashSet::new();
        for s in c["settings"].as_array().unwrap() {
            let key = s["key"].as_str().unwrap();
            assert!(seen.insert(key), "{key} stands twice");
            assert!(groups.contains(&s["group"].as_str().unwrap()), "{key}");
            for lang in ["en", "pt"] {
                for i in 0..2 {
                    let text = s[lang][i].as_str().unwrap_or_default();
                    assert!(!text.is_empty(), "{key} {lang} {i}");
                }
            }
        }
    }

    #[test]
    fn a_value_is_checked_in_plain_words() {
        let check = |k: &str, v: &str| find(k).unwrap().check(v);
        assert_eq!(check("max_players", " 20 ").unwrap(), "20");
        assert_eq!(
            check("max_players", "65").unwrap_err(),
            "a whole number from 1 to 64"
        );
        assert!(check("max_players", "2.5").is_err());
        assert_eq!(check("passenger_density", "0,5").unwrap(), "0.5");
        assert_eq!(check("tunnel", "On").unwrap(), "1");
        assert!(check("tunnel", "maybe").is_err());
        assert_eq!(check("time", "8:5").unwrap(), "08:05");
        assert!(check("time", "25:00").is_err());
        assert!(check("date", "2026-13-01").is_err());
        assert!(check("name", "").is_err());
        assert_eq!(check("motd", "").unwrap(), "");
        assert!(check("motd", "a\nadmin_password = x").is_err());
        assert_eq!(
            check("vehicles", "Vehicles/A\nVehicles/B/b.bus\n").unwrap(),
            "Vehicles/A; Vehicles/B/b.bus"
        );
        // (never the password itself in what is said)
        let said = check("admin_password", "hunter2").unwrap_err();
        assert!(!said.contains("hunter2"), "{said}");
    }

    #[test]
    fn only_what_the_server_would_take_otherwise_is_a_change() {
        let old = "traffic = 30\nname = A\n";
        assert!(changed(old, "name = A\n").is_empty());
        let keys = |new: &str| {
            changed(old, new)
                .iter()
                .map(|s| (s.key.as_str(), s.applies))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys("traffic = 10\nname = B\ntimetable = 0\n"),
            [
                ("name", Applies::Restart),
                ("traffic", Applies::Live),
                ("timetable", Applies::World)
            ]
        );
    }

    #[test]
    fn remote_administration_needs_long_passwords() {
        let cfg = |p: &str| format!("admin_web = remote\nadmin_password = {p}\n");
        assert!(check_together(&cfg("twelve chars")).is_err());
        assert!(check_together(&cfg("sixteen or more characters")).is_ok());
        assert!(check_together("parked_buses = 3\naccept_uploads = 0\n").is_err());
        assert!(check_together("parked_buses = 3\n").is_err());
    }
}
