//! openOMSI's companies: a name, a logo, a fleet and the lines a company runs, kept on the
//! player's computer (`companies.json`). This is the first part of the companies of
//! issue #1072: a company lives in the launcher, alone. Members, invitation codes and
//! signatures are not part of it; the `schema` number is there for them.
//!
//! Everything a company holds comes from the player or from a file the player imported, so
//! every text and number is checked and cleaned here (`Company::sanitize`), never trusted.
//! Nothing here knows the game's `App`, the renderer or the network.

mod base64;
mod id;
pub use id::new as new_id;
mod logo;
mod store;

pub use logo::{LOGO_MAX_BYTES, LOGO_MAX_SIDE, check_logo};
pub use store::{load_from, save_to, update_in};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The file layout this version writes.
pub const SCHEMA: u32 = 1;

pub const NAME_MAX: usize = 48;
pub const DESCRIPTION_MAX: usize = 280;
pub const FLEET_MAX: usize = 200;
pub const LINES_MAX: usize = 100;
pub const COMPANIES_MAX: usize = 50;
/// A company file bigger than this is not read: the logo is the most it holds.
pub const EXPORT_MAX_BYTES: usize = 512 * 1024;

/// The marker of an exported company file.
const EXPORT_FORMAT: &str = "openomsi-company";

/// The brand colour a new company starts with (the launcher's orange).
pub const DEFAULT_COLOR: &str = "#f47f30";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Company {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub description: String,
    /// `#rrggbb`.
    pub color: String,
    /// The logo as the base64 of a PNG (see [`check_logo`]).
    pub logo: Option<String>,
    /// Seconds since 1970.
    pub created: u64,
    pub updated: u64,
    pub fleet: Vec<FleetEntry>,
    pub lines: Vec<LineRule>,
}

impl Default for Company {
    fn default() -> Self {
        Company {
            schema: SCHEMA,
            id: String::new(),
            name: String::new(),
            description: String::new(),
            color: DEFAULT_COLOR.into(),
            logo: None,
            created: 0,
            updated: 0,
            fleet: Vec::new(),
            lines: Vec::new(),
        }
    }
}

/// One vehicle of the company's fleet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FleetEntry {
    pub id: String,
    /// The bus file, as the launcher lists it (`Vehicles/MAN_SD200/MAN_SD77.bus`).
    pub bus: String,
    /// The livery (a paint scheme's name); empty is the bus's standard one.
    pub paint: String,
    /// The fleet number; empty has none. Two buses of a company never share one.
    pub number: String,
    /// What the company calls this bus.
    pub name: String,
}

/// A line the company runs, and when.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineRule {
    pub id: String,
    /// The map's folder (`maps/Grundorf`).
    pub map: String,
    pub line: String,
    /// Empty is every tour of the line.
    pub tour: String,
    /// The days of the week, Monday is bit 0 (1) to Sunday bit 6 (64). Zero means inactive.
    pub days: u8,
    /// Minutes after midnight of the first and the last departure. The end may be before the
    /// start: the shift runs past midnight.
    pub start: u16,
    pub end: u16,
    /// The career contract that put the line here; empty for a line the player added.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub contract: String,
}

/// A contract of the career, as far as a company's lines go.
#[derive(Debug, Clone, PartialEq)]
pub struct Contracted {
    pub id: String,
    pub map: String,
    pub line: String,
}

/// Every company of the player (`companies.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub schema: u32,
    pub companies: Vec<Company>,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Whether `c` is a character a name may hold: no control characters, no invisible or
/// direction-changing ones (they hide text in a list), no line breaks.
fn plain(c: char) -> bool {
    !c.is_control()
        && !matches!(c,
            '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
            | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
            | '\u{FFA0}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
}

/// A text made of plain characters, trimmed, with runs of white space made one space.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .filter(|c| plain(*c) || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name of a company, of a bus of its fleet and so on: the cleaned text, at most `max`
/// characters long.
fn short_text(text: &str, max: usize) -> Result<String> {
    let t = clean(text);
    if t.chars().count() > max {
        bail!("The name is too long");
    }
    Ok(t)
}

/// `#rrggbb` in lower case, or the default colour.
fn colour(text: &str) -> String {
    let t = text.trim();
    let hex = t.strip_prefix('#').unwrap_or("");
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("#{}", hex.to_ascii_lowercase())
    } else {
        DEFAULT_COLOR.into()
    }
}

/// A path the launcher lists (a bus file, a map folder): forward slashes, no `..`, no
/// drive, nothing a file system would read elsewhere.
fn game_path(text: &str) -> String {
    let t = clean(text).replace('\\', "/");
    if t.starts_with('/') || t.split('/').any(|p| p == "..") || t.contains(':') {
        return String::new();
    }
    t.chars().take(260).collect()
}

impl Company {
    /// A new company with an id of its own.
    pub fn new(name: &str) -> Result<Company> {
        let name = short_text(name, NAME_MAX)?;
        if name.is_empty() {
            bail!("The name is empty");
        }
        let t = now();
        Ok(Company {
            id: id::new(),
            name,
            created: t,
            updated: t,
            ..Default::default()
        })
    }

    /// Makes every field one the launcher can show and the files can hold. What cannot be
    /// made right is dropped (a fleet entry with no bus, a line with no name); too many
    /// entries is an error rather than a silent cut.
    pub fn sanitize(&mut self) -> Result<()> {
        self.schema = SCHEMA;
        self.name = short_text(&self.name, NAME_MAX)?;
        if self.name.is_empty() {
            bail!("The name is empty");
        }
        self.description = clean(&self.description);
        if self.description.chars().count() > DESCRIPTION_MAX {
            bail!("The description is too long");
        }
        self.color = colour(&self.color);
        if let Some(l) = &self.logo {
            if l.is_empty() {
                self.logo = None;
            } else {
                logo::check_logo(l)?;
            }
        }
        if self.fleet.len() > FLEET_MAX {
            bail!("The fleet is too big");
        }
        if self.lines.len() > LINES_MAX {
            bail!("There are too many lines");
        }
        let mut seen: Vec<String> = Vec::new();
        let mut fleet = Vec::new();
        for mut f in std::mem::take(&mut self.fleet) {
            f.bus = game_path(&f.bus);
            if f.bus.is_empty() {
                continue;
            }
            f.paint = short_text(&f.paint, 96)?;
            f.name = short_text(&f.name, NAME_MAX)?;
            f.number = short_text(&f.number, 12)?;
            if !f.number.is_empty() {
                let key = f.number.to_lowercase();
                if seen.contains(&key) {
                    bail!("Two buses have the same fleet number");
                }
                seen.push(key);
            }
            if f.id.is_empty() || fleet.iter().any(|x: &FleetEntry| x.id == f.id) {
                f.id = id::new();
            }
            fleet.push(f);
        }
        self.fleet = fleet;
        let mut lines: Vec<LineRule> = Vec::new();
        for mut l in std::mem::take(&mut self.lines) {
            l.line = short_text(&l.line, 48)?;
            if l.line.is_empty() {
                continue;
            }
            l.map = game_path(&l.map);
            l.tour = short_text(&l.tour, 96)?;
            l.contract = short_text(&l.contract, 64)?;
            l.days &= 0x7f;
            l.start = l.start.min(1439);
            l.end = l.end.min(1439);
            if l.id.is_empty() || lines.iter().any(|x| x.id == l.id) {
                l.id = id::new();
            }
            lines.push(l);
        }
        self.lines = lines;
        Ok(())
    }

    /// Makes the lines follow the career's `contracts` (none: the company is not the career's):
    /// a line is added for each new one, round the clock on every day, and goes with its
    /// contract. Lines the player added stay as they are, and one of them on the same map and
    /// line stands for the contract. A contract whose line name a company cannot hold gets no
    /// line. True when something changed.
    pub fn follow_contracts(&mut self, contracts: &[Contracted]) -> bool {
        let before = self.lines.len();
        self.lines
            .retain(|l| l.contract.is_empty() || contracts.iter().any(|c| c.id == l.contract));
        let mut changed = self.lines.len() != before;
        for c in contracts {
            let map = game_path(&c.map);
            // (a timetable's file name has no limit of its own; a line that `sanitize` refuses
            // would leave the whole store unreadable)
            let (Ok(line), Ok(contract)) = (short_text(&c.line, 48), short_text(&c.id, 64)) else {
                continue;
            };
            let name = line.to_lowercase();
            let there = self.lines.iter().any(|l| {
                l.contract == c.id
                    || (l.map.eq_ignore_ascii_case(&map) && l.line.to_lowercase() == name)
            });
            if there || name.is_empty() || self.lines.len() >= LINES_MAX {
                continue;
            }
            self.lines.push(LineRule {
                id: id::new(),
                map,
                line,
                tour: String::new(),
                days: 0x7f,
                start: 0,
                end: 1439,
                contract,
            });
            changed = true;
        }
        if changed {
            self.updated = now();
        }
        changed
    }

    /// Changes the fields `patch` names (`name`, `description`, `color`, `fleet`, `lines`;
    /// the last two replace the whole list) and keeps the company as it was when a value is
    /// not right.
    pub fn apply(&mut self, patch: &Value) -> Result<()> {
        let mut next = self.clone();
        let obj = patch.as_object();
        let Some(obj) = obj else {
            bail!("The change is not a set of fields");
        };
        for (k, v) in obj {
            match k.as_str() {
                "name" => next.name = text_of(v)?,
                "description" => next.description = text_of(v)?,
                "color" => next.color = text_of(v)?,
                "fleet" => {
                    next.fleet = serde_json::from_value(v.clone())
                        .map_err(|_| anyhow::anyhow!("The fleet is not valid"))?
                }
                "lines" => {
                    next.lines = serde_json::from_value(v.clone())
                        .map_err(|_| anyhow::anyhow!("The lines are not valid"))?
                }
                _ => {}
            }
        }
        next.sanitize()?;
        next.updated = now();
        *self = next;
        Ok(())
    }

    /// The logo of this company: a PNG's base64, or `None` to take it away.
    pub fn set_logo(&mut self, logo: Option<&str>) -> Result<()> {
        match logo.map(str::trim).filter(|l| !l.is_empty()) {
            Some(l) => {
                logo::check_logo(l)?;
                self.logo = Some(l.to_string());
            }
            None => self.logo = None,
        }
        self.updated = now();
        Ok(())
    }

    /// The company as a file the player can keep or send: the same fields, marked.
    pub fn export(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&serde_json::json!({
            "format": EXPORT_FORMAT,
            "schema": SCHEMA,
            "company": self,
        }))?)
    }
}

fn text_of(v: &Value) -> Result<String> {
    match v.as_str() {
        Some(s) => Ok(s.to_string()),
        None => bail!("A text was expected"),
    }
}

impl Store {
    pub fn get(&self, id: &str) -> Option<&Company> {
        self.companies.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Company> {
        self.companies.iter_mut().find(|c| c.id == id)
    }

    /// A new company with `name`; its id.
    pub fn create(&mut self, name: &str) -> Result<String> {
        if self.companies.len() >= COMPANIES_MAX {
            bail!("There are too many companies");
        }
        let c = Company::new(name)?;
        let id = c.id.clone();
        self.companies.push(c);
        Ok(id)
    }

    /// Whether a company was there to remove.
    pub fn remove(&mut self, id: &str) -> bool {
        let n = self.companies.len();
        self.companies.retain(|c| c.id != id);
        self.companies.len() != n
    }

    /// A company read from an exported file, kept as a new one (its own id, the time it
    /// came). The text is a file of anybody's: it is read with a size limit and every field
    /// is checked.
    pub fn import(&mut self, text: &str) -> Result<String> {
        if self.companies.len() >= COMPANIES_MAX {
            bail!("There are too many companies");
        }
        if text.len() > EXPORT_MAX_BYTES {
            bail!("This file is too big for a company");
        }
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| anyhow::anyhow!("This file is not an openOMSI company"))?;
        if v.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT) {
            bail!("This file is not an openOMSI company");
        }
        if v.get("schema").and_then(Value::as_u64).unwrap_or(0) > SCHEMA as u64 {
            bail!("This company comes from a newer openOMSI");
        }
        let mut c: Company =
            serde_json::from_value(v.get("company").cloned().unwrap_or(Value::Null))
                .map_err(|_| anyhow::anyhow!("This file is not an openOMSI company"))?;
        c.sanitize()?;
        // (the contracts of a career stay with the computer it is on)
        c.lines.iter_mut().for_each(|l| l.contract.clear());
        let t = now();
        c.id = id::new();
        c.created = t;
        c.updated = t;
        let id = c.id.clone();
        self.companies.push(c);
        Ok(id)
    }
}

#[cfg(test)]
mod tests;
