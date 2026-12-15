//! openOMSI's companies: a name, a logo, a fleet and the lines a company runs, kept on the
//! player's computer (`companies.json`). This is the first part of the companies of
//! issue #1072: a company lives in the launcher, alone. Members, invitation codes and
//! signatures are not part of it; the `schema` number is there for them.
//!
//! Everything a company holds comes from the player or from a file the player imported, so
//! every text and number is checked and cleaned here (`Company::sanitize`), never trusted.
//! Nothing here knows the game's `App`, the renderer or the network.

mod base64;
pub mod gate;
pub mod http;
mod id;
pub mod invite;
pub mod join;
pub mod keys;
mod logo;
pub mod member;
mod store;

pub use logo::{LOGO_MAX_BYTES, LOGO_MAX_SIDE, check_logo};
pub use member::{Assignment, InviteMode, Member, Membership, Role};
pub use store::{load_from, record_visits_in, save_to, update_in};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The file layout this version writes.
pub const SCHEMA: u32 = 2;

pub const NAME_MAX: usize = 48;
pub const DESCRIPTION_MAX: usize = 280;
pub const FLEET_MAX: usize = 200;
pub const LINES_MAX: usize = 100;
pub const COMPANIES_MAX: usize = 50;
pub const MEMBERS_MAX: usize = 200;
pub const MEMBER_NAME_MAX: usize = 32;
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
    /// The owner's public key (64 hex digits); empty until the company is first signed.
    pub owner: String,
    /// Goes up by one at every signature.
    pub revision: u64,
    pub members: Vec<Member>,
    /// How the people with the invitation code get in. Only the owner's computer uses it.
    pub invite_mode: InviteMode,
    /// The owner's signature of everything but `updated`, `invite_mode` and `membership`.
    pub signature: String,
    /// Set on a company joined with somebody else's invitation: the certificate. Such a
    /// company is the owner's: it is not changed, nor exported, here.
    pub membership: Option<Membership>,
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
            owner: String::new(),
            revision: 0,
            members: Vec::new(),
            invite_mode: InviteMode::default(),
            signature: String::new(),
            membership: None,
        }
    }
}

/// What a member was given: the line and the bus, when the company still has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Given<'a> {
    pub line: Option<&'a LineRule>,
    pub bus: Option<&'a FleetEntry>,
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
    /// The days of the week, Monday is bit 0 (1) to Sunday bit 6 (64).
    pub days: u8,
    /// Minutes after midnight of the first and the last departure. The end may be before the
    /// start: the shift runs past midnight.
    pub start: u16,
    pub end: u16,
}

/// Every company of the player (`companies.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub schema: u32,
    pub companies: Vec<Company>,
    /// The keys and invitation codes of the companies this computer owns. They stay in this
    /// file: no command of the launcher gives them away and no export holds them.
    pub secrets: Vec<Secret>,
    /// This player's own key, the one they ask into other people's companies with: 64 hex
    /// digits, made the first time it is needed.
    pub member_seed: String,
    /// The invitation codes this player asked into companies with, to ask again for the
    /// owner's newer copy. They stay in this file, like the keys.
    pub invites: Vec<Invite>,
    /// What the sessions this computer hosted for its own companies saw of each member. The
    /// host sees it itself, so it is not a member's word. It stays here: the signed company
    /// and the export hold none of it.
    pub history: Vec<Visits>,
}

/// What a host saw of one member of a company of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visits {
    pub company: String,
    /// The member's public key.
    pub key: String,
    /// How many times they came into a session of the company.
    pub sessions: u32,
    /// Seconds they stayed in them, all together.
    pub seconds: u64,
    /// When they were last seen (seconds since 1970).
    pub last: u64,
}

/// The invitation code a player came into a company with.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Invite {
    pub id: String,
    pub code: String,
}

impl std::fmt::Debug for Invite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invite({})", self.id)
    }
}

/// The owner's key and invitation code of one company.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Secret {
    pub id: String,
    /// The key's seed, 64 hex digits.
    pub seed: String,
    /// `EMP-XXXX-XXXX-XXXX-XXXX`.
    pub code: String,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret({})", self.id)
    }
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
pub(crate) fn clean(text: &str) -> String {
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
pub(crate) fn short_text(text: &str, max: usize) -> Result<String> {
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
    /// made right is dropped (a fleet entry with no bus, a line with no days); too many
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
            l.days &= 0x7f;
            if l.days == 0 {
                continue;
            }
            l.start = l.start.min(1439);
            l.end = l.end.min(1439);
            if l.id.is_empty() || lines.iter().any(|x| x.id == l.id) {
                l.id = id::new();
            }
            lines.push(l);
        }
        self.lines = lines;
        if !self.owner.is_empty() && !keys::public_ok(&self.owner) {
            bail!("This company is not valid");
        }
        if !self.signature.is_empty()
            && !(self.signature.len() == 128 && keys::unhex(&self.signature).is_some())
        {
            bail!("This company is not valid");
        }
        if self.members.len() > MEMBERS_MAX {
            bail!("There are too many members");
        }
        let mut members: Vec<Member> = Vec::new();
        for mut m in std::mem::take(&mut self.members) {
            if !keys::public_ok(&m.key) || members.iter().any(|x| x.key == m.key) {
                continue;
            }
            m.id = keys::member_id(&m.key);
            m.name = short_text(&m.name, MEMBER_NAME_MAX)?;
            m.assignment.days &= 0x7f;
            m.assignment.start = m.assignment.start.min(1439);
            m.assignment.end = m.assignment.end.min(1439);
            if m.assignment.days == 0 {
                m.assignment.start = 0;
                m.assignment.end = 0;
            }
            for id in [&mut m.assignment.line, &mut m.assignment.bus] {
                if id.len() > 32 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    id.clear();
                }
            }
            members.push(m);
        }
        self.members = members;
        // (a certificate that does not hold is none)
        if self
            .membership
            .as_ref()
            .is_some_and(|m| !m.verify() || m.company != self.id)
        {
            self.membership = None;
        }
        Ok(())
    }

    /// The company without its owner, its people and its signature: what an export holds and
    /// an import makes of it.
    fn reset_identity(&mut self) {
        self.owner.clear();
        self.signature.clear();
        self.revision = 0;
        self.members.clear();
        self.invite_mode = InviteMode::default();
        self.membership = None;
    }

    /// What member `key` was given to drive, as the company's own line and bus (an id that
    /// is no longer in the company is none).
    pub fn given_to(&self, key: &str) -> Given<'_> {
        let m = self.members.iter().find(|m| m.key == key);
        Given {
            line: m.and_then(|m| self.lines.iter().find(|l| l.id == m.assignment.line)),
            bus: m.and_then(|m| self.fleet.iter().find(|f| f.id == m.assignment.bus)),
        }
    }

    /// Whether the owner's changes are this computer's to make: it is not a company joined
    /// with somebody's invitation.
    pub fn is_own(&self) -> bool {
        self.membership.is_none()
    }

    fn body(&self) -> Vec<u8> {
        #[derive(Serialize)]
        struct Body<'a> {
            schema: u32,
            id: &'a str,
            name: &'a str,
            description: &'a str,
            color: &'a str,
            logo: &'a Option<String>,
            created: u64,
            owner: &'a str,
            revision: u64,
            fleet: &'a [FleetEntry],
            lines: &'a [LineRule],
            members: &'a [Member],
        }
        serde_json::to_vec(&Body {
            schema: self.schema,
            id: &self.id,
            name: &self.name,
            description: &self.description,
            color: &self.color,
            logo: &self.logo,
            created: self.created,
            owner: &self.owner,
            revision: self.revision,
            fleet: &self.fleet,
            lines: &self.lines,
            members: &self.members,
        })
        .unwrap_or_default()
    }

    /// Signs the company as it is now with the owner's key: the revision goes up by one.
    pub fn seal(&mut self, owner: &keys::Key) {
        self.schema = SCHEMA;
        self.owner = owner.public();
        self.revision += 1;
        self.signature = owner.sign("company.v1", &self.body());
    }

    /// Whether the owner it names signed it as it stands.
    pub fn verify_seal(&self) -> bool {
        !self.owner.is_empty()
            && keys::verify(&self.owner, "company.v1", &self.body(), &self.signature)
    }

    /// Changes the fields `patch` names (`name`, `description`, `color`, `fleet`, `lines`;
    /// the last two replace the whole list) and keeps the company as it was when a value is
    /// not right.
    pub fn apply(&mut self, patch: &Value) -> Result<()> {
        if !self.is_own() {
            bail!("This company is its owner's: only the owner changes it");
        }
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
                "invite_mode" => {
                    next.invite_mode = serde_json::from_value(v.clone())
                        .map_err(|_| anyhow::anyhow!("The way of letting people in is not valid"))?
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
        if !self.is_own() {
            bail!("This company is its owner's: only the owner changes it");
        }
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
        if !self.is_own() {
            bail!("This company is its owner's: only the owner exports it");
        }
        // (the people and the signature stay here: an import is a company of its own, with
        // its own owner key)
        let mut c = self.clone();
        c.reset_identity();
        Ok(serde_json::to_string_pretty(&serde_json::json!({
            "format": EXPORT_FORMAT,
            "schema": SCHEMA,
            "company": c,
        }))?)
    }
}

fn not_there() -> anyhow::Error {
    anyhow::anyhow!("This company is not there any more")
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

    /// Whether a company was there to remove (with its key and its code).
    pub fn remove(&mut self, id: &str) -> bool {
        let n = self.companies.len();
        self.companies.retain(|c| c.id != id);
        self.secrets.retain(|s| s.id != id);
        self.invites.retain(|i| i.id != id);
        self.history.retain(|v| v.company != id);
        self.companies.len() != n
    }

    /// A host saw member `key` of own company `id`: `came` when they have just come in, and
    /// `seconds` more that they stayed (`now`: seconds since 1970). Somebody who is not a
    /// member of a company of this computer is not written down.
    pub fn record_visit(&mut self, id: &str, key: &str, came: bool, seconds: u64, now: u64) {
        let is_member = self
            .get(id)
            .is_some_and(|c| c.is_own() && c.members.iter().any(|m| m.key == key));
        if !is_member {
            return;
        }
        let at = match self
            .history
            .iter()
            .position(|v| v.company == id && v.key == key)
        {
            Some(at) => at,
            None => {
                self.history.push(Visits {
                    company: id.to_string(),
                    key: key.to_string(),
                    ..Default::default()
                });
                self.history.len() - 1
            }
        };
        let v = &mut self.history[at];
        v.sessions = v.sessions.saturating_add(u32::from(came));
        v.seconds = v.seconds.saturating_add(seconds);
        v.last = now;
    }

    /// Forgets what was seen of the members of company `id` (all of them, or only of member
    /// `key`); how many were forgotten.
    pub fn clear_history(&mut self, id: &str, key: Option<&str>) -> usize {
        let n = self.history.len();
        self.history
            .retain(|v| !(v.company == id && key.is_none_or(|k| v.key == k)));
        n - self.history.len()
    }

    /// What was seen of the members of company `id`.
    pub fn visits_of(&self, id: &str) -> Vec<&Visits> {
        self.history.iter().filter(|v| v.company == id).collect()
    }

    /// Keeps the code `code` that joined company `id` (one the player is a member of), to ask
    /// again with.
    pub fn remember_invite(&mut self, id: &str, code: &str) {
        let joined = self.get(id).is_some_and(|c| c.membership.is_some());
        if !joined || code.is_empty() || code.len() > 64 {
            return;
        }
        self.invites.retain(|i| i.id != id);
        self.invites.push(Invite {
            id: id.to_string(),
            code: code.to_string(),
        });
    }

    /// The code company `id` was joined with, and the name the player went by there.
    pub fn invite_of(&self, id: &str) -> Option<(String, String)> {
        let name = self.get(id)?.membership.as_ref()?.name.clone();
        let code = self.invites.iter().find(|i| i.id == id)?.code.clone();
        Some((code, name))
    }

    /// This player's key for asking into companies; made from `seed` the first time.
    pub fn member_key(&mut self, seed: [u8; 32]) -> keys::Key {
        if let Some(k) = keys::Key::from_hex(&self.member_seed) {
            return k;
        }
        let k = keys::Key::from_seed(seed);
        self.member_seed = k.seed_hex();
        k
    }

    pub fn secret(&self, id: &str) -> Option<&Secret> {
        self.secrets.iter().find(|s| s.id == id)
    }

    /// The owner's key of company `id`, when this computer owns it and has made the key.
    pub fn key_of(&self, id: &str) -> Option<keys::Key> {
        keys::Key::from_hex(&self.secret(id)?.seed)
    }

    /// Gives an own company its key (from `seed`) and its invitation code (from `code`), unless
    /// it has them, and signs it. The caller brings the chance.
    pub fn ensure_secret(&mut self, id: &str, seed: [u8; 32], code: [u8; 10]) -> Result<()> {
        if !self.get(id).ok_or_else(not_there)?.is_own() {
            bail!("This company is its owner's: only the owner changes it");
        }
        if self.secret(id).is_some() {
            return Ok(());
        }
        let key = keys::Key::from_seed(seed);
        self.secrets.push(Secret {
            id: id.to_string(),
            seed: key.seed_hex(),
            code: invite::code_from(code),
        });
        self.seal(id)
    }

    /// Signs company `id` again with its owner key (its revision goes up).
    pub fn seal(&mut self, id: &str) -> Result<()> {
        let key = self
            .key_of(id)
            .ok_or_else(|| anyhow::anyhow!("This company has no key yet"))?;
        let c = self.get_mut(id).ok_or_else(not_there)?;
        c.seal(&key);
        Ok(())
    }

    /// Signs company `id` again when it has been signed before: a change of an own company
    /// that was never opened to anybody stays unsigned.
    pub fn touch(&mut self, id: &str) -> Result<()> {
        if self.secret(id).is_some() {
            self.seal(id)?;
        }
        Ok(())
    }

    /// Gives member `key` of own company `id` a line and a bus of the company (ids; empty is
    /// none); the company is signed again.
    pub fn assign(&mut self, id: &str, key: &str, line: &str, bus: &str) -> Result<()> {
        let c = self.get_mut(id).ok_or_else(not_there)?;
        if !c.is_own() {
            bail!("This company is its owner's: only the owner changes it");
        }
        if (!line.is_empty() && !c.lines.iter().any(|l| l.id == line))
            || (!bus.is_empty() && !c.fleet.iter().any(|f| f.id == bus))
        {
            bail!("This line or bus is not in the company any more");
        }
        let m = c
            .members
            .iter_mut()
            .find(|m| m.key == key)
            .ok_or_else(|| anyhow::anyhow!("This member is not in the company"))?;
        m.assignment.line = line.to_string();
        m.assignment.bus = bus.to_string();
        self.touch(id)?;
        Ok(())
    }

    /// Gives member `key` of own company `id` a shift: the `days` (a week's bits, 0: none)
    /// between `start` and `end` (minutes from midnight); the company is signed again.
    pub fn set_shift(&mut self, id: &str, key: &str, days: u8, start: u16, end: u16) -> Result<()> {
        let c = self.get_mut(id).ok_or_else(not_there)?;
        if !c.is_own() {
            bail!("This company is its owner's: only the owner changes it");
        }
        let m = c
            .members
            .iter_mut()
            .find(|m| m.key == key)
            .ok_or_else(|| anyhow::anyhow!("This member is not in the company"))?;
        m.assignment.days = days & 0x7f;
        m.assignment.start = start;
        m.assignment.end = end;
        c.sanitize()?;
        self.touch(id)?;
        Ok(())
    }

    /// Takes a member out of own company `id` (it is signed again); whether there was one.
    pub fn remove_member(&mut self, id: &str, key: &str) -> Result<bool> {
        let c = self.get_mut(id).ok_or_else(not_there)?;
        let n = c.members.len();
        c.members.retain(|m| m.key != key);
        if c.members.len() == n {
            return Ok(false);
        }
        self.touch(id)?;
        Ok(true)
    }

    /// Another invitation code for company `id` (the old one stops working once the service
    /// is told); the new one.
    pub fn rotate_code(&mut self, id: &str, code: [u8; 10]) -> Result<String> {
        let s = self
            .secrets
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow::anyhow!("This company has no key yet"))?;
        s.code = invite::code_from(code);
        Ok(s.code.clone())
    }

    /// The company a host's game made while taking people in (it is signed by this
    /// computer's key): kept in place of the one stored, if it is newer.
    pub fn keep_signed(&mut self, c: Company) -> Result<()> {
        let at = self
            .companies
            .iter()
            .position(|x| x.id == c.id)
            .ok_or_else(not_there)?;
        let old = &self.companies[at];
        if !old.is_own() || c.owner != old.owner || !c.verify_seal() || c.revision < old.revision {
            bail!("This company is not the one stored");
        }
        let invite_mode = old.invite_mode;
        let mut c = c;
        c.invite_mode = invite_mode;
        self.companies[at] = c;
        Ok(())
    }

    /// A company joined with somebody's invitation, kept (in place of the one of the same
    /// id, when there is one); its id. Nothing is trusted that is not the owner's: the
    /// company's seal and the certificate are both checked.
    pub fn keep_joined(&mut self, mut c: Company, m: Membership) -> Result<String> {
        if !c.verify_seal() || !m.verify() || m.owner != c.owner || m.company != c.id {
            bail!("The company is not signed by its owner");
        }
        c.membership = Some(m);
        c.invite_mode = InviteMode::default();
        c.sanitize()?;
        if c.membership.is_none() {
            bail!("The company is not signed by its owner");
        }
        let id = c.id.clone();
        match self.companies.iter().position(|x| x.id == id) {
            Some(at) if self.companies[at].is_own() => bail!("This company is already yours"),
            Some(at) => {
                if self.companies[at].owner != c.owner {
                    bail!("This company is not the one stored");
                }
                if self.companies[at].revision > c.revision {
                    bail!("This company is older than the one stored");
                }
                self.companies[at] = c;
            }
            None => {
                if self.companies.len() >= COMPANIES_MAX {
                    bail!("There are too many companies");
                }
                self.companies.push(c);
            }
        }
        Ok(id)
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
        c.reset_identity();
        c.sanitize()?;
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

#[cfg(test)]
mod join_tests;
