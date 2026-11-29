//! Named sets of bus variables (`setvar`s) saved in the game and switched to later. Both
//! graphics front ends use the same file, next to the launcher's own choices. Presets belong
//! to a bus type; whatever is read back is checked before it can be handed to a bus.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// How many presets and variables one preset may hold, and how many variables a page shows.
pub const PRESET_LIMIT: usize = 64;
pub const VARIABLE_LIMIT: usize = 64;
pub const NAME_LIMIT: usize = 64;
pub const VALUE_LIMIT: usize = 64;
pub const BUS_LIMIT: usize = 256;
pub const PAGE_SIZE: usize = 8;

const FILE_VERSION: u32 = 1;

/// One named choice of variables. Values are the text a `.cti` writes (`0`, `0.5`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Preset {
    /// The bus type's directory, so a bus shows only its own presets.
    pub bus: String,
    pub name: String,
    pub vars: BTreeMap<String, String>,
}

/// The contents of `setvar_presets.json`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Presets {
    pub version: u32,
    pub presets: Vec<Preset>,
}

/// A preset name as it may be kept: trimmed, printable and short enough to show in a list.
pub fn name(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_LIMIT)
        .collect()
}

/// A bus type's directory as it may be kept as a preset's key.
pub fn bus_key(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(BUS_LIMIT)
        .collect()
}

/// A variable name as it may be passed to `--setvar`: no separators or control characters.
pub fn variable(text: &str) -> Option<String> {
    let v = text.trim();
    (!v.is_empty()
        && v.chars().count() <= NAME_LIMIT * 2
        && !v.chars().any(|c| c.is_control() || matches!(c, ',' | '=')))
    .then(|| v.to_string())
}

/// A value as the game's `setvar` takes it: a finite, plain decimal number. `NaN`, `inf`,
/// strings and overlong lines are discarded rather than written into a bus's variables.
pub fn value(text: &str) -> Option<String> {
    let v = text.trim();
    if v.is_empty()
        || v.len() > VALUE_LIMIT
        || !v
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
        || !v.parse::<f32>().is_ok_and(|n| n.is_finite())
    {
        return None;
    }
    Some(v.to_string())
}

impl Presets {
    /// The saved presets, or safe defaults when the text is damaged.
    fn parse(text: &str) -> Self {
        serde_json::from_str::<Self>(text)
            .map(Self::cleaned)
            .unwrap_or_default()
    }

    /// Only well-formed, distinct presets and variables survive a read or a write.
    pub fn cleaned(mut self) -> Self {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for p in self.presets.drain(..) {
            let bus = bus_key(&p.bus);
            let name = name(&p.name);
            if bus.is_empty()
                || name.is_empty()
                || !seen.insert((bus.clone(), name.to_ascii_lowercase()))
            {
                continue;
            }
            let mut vars = BTreeMap::new();
            for (k, v) in p.vars {
                if let (Some(k), Some(v)) = (variable(&k), value(&v)) {
                    vars.insert(k, v);
                }
                if vars.len() == VARIABLE_LIMIT {
                    break;
                }
            }
            if !vars.is_empty() {
                out.push(Preset { bus, name, vars });
            }
            if out.len() == PRESET_LIMIT {
                break;
            }
        }
        out.sort_by(|a, b| {
            (a.bus.as_str(), a.name.to_ascii_lowercase())
                .cmp(&(b.bus.as_str(), b.name.to_ascii_lowercase()))
        });
        Self {
            version: FILE_VERSION,
            presets: out,
        }
    }

    /// Add a preset, or replace the one with the same name for that bus.
    pub fn put(&mut self, preset: Preset) {
        self.presets
            .retain(|p| !(p.bus == preset.bus && p.name.eq_ignore_ascii_case(&preset.name)));
        self.presets.push(preset);
        *self = self.clone().cleaned();
    }

    /// Forget the preset of that name for that bus, if any.
    pub fn remove(&mut self, bus: &str, name: &str) {
        self.presets
            .retain(|p| !(p.bus == bus && p.name.eq_ignore_ascii_case(name)));
    }

    /// The saved presets, or safe defaults when the file is missing or damaged.
    pub fn load() -> Self {
        match std::fs::read_to_string(path()) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    /// Write the presets back. Only checked values go out.
    pub fn save(&self) -> std::io::Result<()> {
        let clean = self.clone().cleaned();
        let text = serde_json::to_string_pretty(&clean)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path(), text)
    }
}

/// Where the game and the launchers keep the presets (`~/.openomsi`).
pub fn path() -> std::path::PathBuf {
    omsi_launcher_lib::data_dir().join("setvar_presets.json")
}

/// What the editor keeps while it is open: the bus's current values, the presets of its type,
/// and the text of its fields. It knows nothing of a window or a bus, so both front ends use it.
#[derive(Default)]
pub struct Editor {
    pub bus: String,
    pub vars: Vec<String>,
    pub values: BTreeMap<String, String>,
    pub presets: Presets,
    pub filter: String,
    pub preset_name: String,
    pub chosen: Option<String>,
    pub first: usize,
    pub said: Option<String>,
}

impl Editor {
    /// Start with the values the bus has now, so a saved preset is its whole configuration.
    pub fn new(bus: String, mut vars: Vec<String>, values: BTreeMap<String, String>) -> Self {
        vars.sort();
        vars.dedup();
        Self {
            bus: bus_key(&bus),
            vars,
            values,
            presets: Presets::load(),
            ..Self::default()
        }
    }

    /// The presets that belong to this bus type, sorted by name.
    pub fn names(&self) -> Vec<String> {
        self.presets
            .presets
            .iter()
            .filter(|p| p.bus == self.bus)
            .map(|p| p.name.clone())
            .collect()
    }

    /// The variable names passing the filter.
    pub fn filtered(&self) -> Vec<&String> {
        let filter = self.filter.to_ascii_lowercase();
        self.vars
            .iter()
            .filter(|n| filter.is_empty() || n.contains(&filter))
            .collect()
    }

    /// The first variable of the visible page, and the number of pages.
    pub fn page(&self) -> (usize, usize) {
        let pages = self.filtered().len().div_ceil(PAGE_SIZE);
        (self.first.min(pages.saturating_sub(1)) * PAGE_SIZE, pages)
    }

    /// Turn a page, keeping the first line within what the filter shows.
    pub fn turn_page(&mut self, dir: i32) {
        let (first, pages) = self.page();
        let page = ((first / PAGE_SIZE) as i32 + dir).max(0) as usize;
        self.first = page.min(pages.saturating_sub(1)) * PAGE_SIZE;
        self.said = None;
    }

    pub fn set_name(&mut self, text: &str) {
        self.preset_name = text
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME_LIMIT)
            .collect();
        self.said = None;
    }

    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.chars().take(NAME_LIMIT * 2).collect();
        self.first = 0;
        self.said = None;
    }

    /// Keep what was typed, and return it if the front end should set it on the bus.
    pub fn set_value(&mut self, var: &str, text: &str) -> Option<String> {
        if !self.values.contains_key(var) {
            return None;
        }
        let text = text.chars().take(VALUE_LIMIT).collect::<String>();
        self.values.insert(var.to_string(), text.clone());
        self.said = None;
        Some(text)
    }

    /// A switch for the common on/off variables. Returns the value to set on the bus.
    pub fn toggle(&mut self, var: &str) -> Option<String> {
        let now = self.values.get(var)?;
        let next = if now.parse::<f32>().is_ok_and(|v| v > 0.5) {
            "0"
        } else {
            "1"
        };
        let next = next.to_string();
        self.values.insert(var.to_string(), next.clone());
        self.said = None;
        Some(next)
    }

    /// Pick a preset by its place in this bus's list. Its values go into the fields.
    pub fn choose(&mut self, at: Option<usize>) -> Option<Preset> {
        let own: Vec<Preset> = self
            .presets
            .presets
            .iter()
            .filter(|p| p.bus == self.bus)
            .cloned()
            .collect();
        let preset = at.and_then(|i| own.get(i)).cloned()?;
        for (n, v) in &preset.vars {
            self.values.insert(n.clone(), v.clone());
        }
        self.chosen = Some(preset.name.clone());
        self.said = Some(format!("Applied {}", preset.name));
        Some(preset)
    }

    /// Pick the chosen preset again, after its values were changed by hand.
    pub fn apply(&mut self) -> Option<Preset> {
        let at = self.chosen.as_deref().and_then(|n| {
            self.presets
                .presets
                .iter()
                .position(|p| p.bus == self.bus && p.name.eq_ignore_ascii_case(n))
        });
        self.choose(at)
    }

    /// Save the whole current configuration under the typed name.
    pub fn save(&mut self) -> Option<String> {
        let preset_name = name(&self.preset_name);
        if preset_name.is_empty() {
            return Some("Enter a name for the preset".to_string());
        }
        let mut vars = BTreeMap::new();
        for (n, v) in &self.values {
            if let (Some(n), Some(v)) = (variable(n), value(v)) {
                vars.insert(n, v);
            }
            if vars.len() == VARIABLE_LIMIT {
                break;
            }
        }
        if vars.is_empty() {
            return Some("No setvars to save".to_string());
        }
        let saved = Preset {
            bus: self.bus.clone(),
            name: preset_name.clone(),
            vars,
        };
        self.presets.put(saved);
        self.chosen = Some(preset_name);
        match self.presets.save() {
            Ok(()) => None,
            Err(e) => Some(format!("Not saved: {e}")),
        }
    }

    /// Forget the chosen preset. It stays on the bus until another one is applied.
    pub fn delete(&mut self) -> Option<String> {
        let Some(name) = self.chosen.clone() else {
            return None;
        };
        self.presets.remove(&self.bus, &name);
        self.chosen = None;
        match self.presets.save() {
            Ok(()) => Some(format!("Deleted {name}")),
            Err(e) => Some(format!("Not saved: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_file_gives_empty_presets() {
        assert_eq!(Presets::parse("{not json"), Presets::default());
    }

    #[test]
    fn only_finite_values_and_clean_names_are_kept() {
        let p = serde_json::from_str::<Presets>(
            r#"{"version":9,"presets":[
                {"bus":"bus/a","name":" winter ","vars":{"v_drzwi":"1","bad":"NaN","other":"0.5","":"2"}},
                {"bus":"bus/a","name":"winter","vars":{"vis_ibis_type":"3"}},
                {"bus":"","name":"ignored","vars":{"x":"1"}}
            ]}"#,
        )
        .unwrap()
        .cleaned();
        assert_eq!(p.version, 1);
        assert_eq!(p.presets.len(), 1);
        assert_eq!(p.presets[0].name, "winter");
        assert_eq!(
            p.presets[0].vars,
            [
                ("v_drzwi".to_string(), "1".to_string()),
                ("other".to_string(), "0.5".to_string())
            ]
            .into_iter()
            .collect()
        );
    }

    #[test]
    fn a_saved_preset_round_trips() {
        let mut p = Presets::default();
        let vars = [("v_drzwi".to_string(), "1".to_string())]
            .into_iter()
            .collect();
        p.put(Preset {
            bus: "bus/a".into(),
            name: "summer".into(),
            vars,
        });
        let text = serde_json::to_string(&p).unwrap();
        let back: Presets = serde_json::from_str::<Presets>(&text).unwrap().cleaned();
        assert_eq!(back, p);
        assert_eq!(back.version, 1);
        assert_eq!(back.presets[0].bus, "bus/a");
    }
}
