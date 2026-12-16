//! A session that takes the people of a company: the host's door and the player's pass.
//!
//! The words travel as the session's own commands (`LanSession::command`, one line of at most
//! 160 characters each), so the network protocol stays what it is:
//!
//! 1. player → host `company-hi <company id> <member key>`: who I say I am;
//! 2. host → player `company-ask <nonce>`: a number made for this one;
//! 3. player → host `company-sig <0|1> <64 hex>`: the member key's signature over the
//!    nonce, the company and the player's number in the session (two halves, the signature
//!    being 128 digits);
//! 4. host → player `company-ok <name>` (they are in; the host knows what they were given) or
//!    `company-no <why>`.
//!
//! The host never takes a name, a line or a bus from the player: it takes them from the
//! company the owner signed. The key proves who asks; the company says what they may.

use std::collections::HashMap;
use std::time::Instant;

use crate::{Company, Given, keys};

/// Purpose of the answer's signature (see [`keys`]).
const PURPOSE: &str = "session.v1";
/// Longest a player may take to answer, in seconds.
pub const ASK_TTL: u64 = 30;
/// How many players may be answering at the same time.
pub const PENDING_MAX: usize = 64;

/// What a session of a company starts with, as host (the door) or as member (the pass).
pub enum Start {
    Door(Gate),
    Pass(keys::Key),
}

/// Starts a session of company `id` from the companies of this computer (`None`: the file
/// could not be read). Anything that is not right is an error to show the player and the
/// session does not start: a session for a company never falls back to one for anybody.
pub fn start(store: Option<&crate::Store>, id: &str, host: bool) -> Result<Start, String> {
    let store =
        store.ok_or_else(|| "Could not read the companies on this computer.".to_string())?;
    let company = store
        .get(id)
        .cloned()
        .ok_or_else(|| format!("Company {id} was not found on this computer."))?;
    if host {
        let name = company.name.clone();
        return Gate::new(company).map(Start::Door).ok_or_else(|| {
            format!("{name} is not signed by its owner. Open it in the launcher before hosting.")
        });
    }
    // (the owner's own key, or the one this player asked in with)
    store
        .key_of(id)
        .or_else(|| keys::Key::from_hex(&store.member_seed))
        .map(Start::Pass)
        .ok_or_else(|| format!("This computer has no membership key for {}.", company.name))
}

/// What the host says to a player and what it keeps of them.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Nothing to say (a half of a signature, a line that is not ours).
    Quiet,
    /// Say this to the player.
    Say(String),
    /// The player is a member: what to say to them, who they are and what they were given.
    In(String, Admitted),
}

/// A member the host let in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub key: String,
    pub name: String,
    pub owner: bool,
    /// The company's line given to them (its id in the company; empty: none).
    pub line: String,
    /// The company's bus given to them (its id in the company; empty: none).
    pub bus: String,
}

struct Ask {
    key: String,
    nonce: String,
    asked: u64,
    first: Option<String>,
}

/// The host's door: one company, the players who are answering and the ones let in.
pub struct Gate {
    company: Company,
    asking: HashMap<u32, Ask>,
    inside: HashMap<u32, Admitted>,
    /// When each one inside was last counted (see [`Gate::stays`]).
    counted: HashMap<u32, Instant>,
}

impl Gate {
    /// The door of `company` (as the host has it: signed by its owner).
    pub fn new(company: Company) -> Option<Gate> {
        company.verify_seal().then(|| Gate {
            company,
            asking: HashMap::new(),
            inside: HashMap::new(),
            counted: HashMap::new(),
        })
    }

    pub fn company(&self) -> &Company {
        &self.company
    }

    /// The company after the owner changed it: who is inside is checked again (a member the
    /// owner took out is not let to stay), and the ones whose line or bus changed are given
    /// again. Returns who is no longer a member.
    pub fn update(&mut self, company: Company) -> Vec<u32> {
        if !company.verify_seal() || company.id != self.company.id {
            return Vec::new();
        }
        self.company = company;
        let mut gone = Vec::new();
        for (peer, a) in &mut self.inside {
            if !is_member(&self.company, &a.key) {
                gone.push(*peer);
                continue;
            }
            let g = self.company.given_to(&a.key);
            a.line = g.line.map(|l| l.id.clone()).unwrap_or_default();
            a.bus = g.bus.map(|f| f.id.clone()).unwrap_or_default();
        }
        for p in &gone {
            self.inside.remove(p);
        }
        gone.sort_unstable();
        gone
    }

    /// Whether player `peer` is a member the door let in.
    pub fn admitted(&self, peer: u32) -> Option<&Admitted> {
        self.inside.get(&peer)
    }

    /// The players the door let in.
    pub fn admitted_ids(&self) -> Vec<u32> {
        self.inside.keys().copied().collect()
    }

    /// What `peer` was given, as the company's own line and bus.
    pub fn given(&self, peer: u32) -> Option<Given<'_>> {
        let a = self.inside.get(&peer)?;
        Some(self.company.given_to(&a.key))
    }

    /// A player left (or is gone): the door forgets them.
    pub fn left(&mut self, peer: u32) {
        self.asking.remove(&peer);
        self.inside.remove(&peer);
        self.counted.remove(&peer);
    }

    /// How long each member inside has stayed since the last call, as visits to write down
    /// (see `record_visits_in`): their key, `false` (they did not come in just now), the seconds.
    pub fn stays(&mut self) -> Vec<(String, bool, u64)> {
        let mut out = Vec::new();
        for (peer, a) in &self.inside {
            if let Some(t) = self.counted.get_mut(peer) {
                out.push((a.key.clone(), false, t.elapsed().as_secs()));
                *t = Instant::now();
            }
        }
        out
    }

    /// The players inside who are not in `here` any more are forgotten; what they stayed since
    /// they were last counted comes back as visits (see [`Gate::stays`]).
    pub fn sweep(&mut self, here: &std::collections::HashSet<u32>) -> Vec<(String, bool, u64)> {
        let gone: Vec<u32> = self
            .inside
            .keys()
            .filter(|p| !here.contains(p))
            .copied()
            .collect();
        let mut out = Vec::new();
        for peer in gone {
            if let (Some(a), Some(t)) = (self.inside.get(&peer), self.counted.get(&peer)) {
                out.push((a.key.clone(), false, t.elapsed().as_secs()));
            }
            self.left(peer);
        }
        out
    }

    /// A command from player number `peer` (`company-...`); `nonce` is a fresh number the
    /// caller makes (the system's random source) for the case that it is a `company-hi`.
    pub fn command(&mut self, peer: u32, text: &str, now: u64, nonce: [u8; 16]) -> Outcome {
        self.asking
            .retain(|_, a| now.saturating_sub(a.asked) <= ASK_TTL);
        let mut words = text.split(' ');
        match words.next() {
            Some("company-hi") => {
                let (Some(company), Some(key), None) = (words.next(), words.next(), words.next())
                else {
                    return no("malformed");
                };
                self.hi(peer, company, key, now, nonce)
            }
            Some("company-sig") => {
                let (Some(part), Some(hex), None) = (words.next(), words.next(), words.next())
                else {
                    return no("malformed");
                };
                self.sig(peer, part, hex)
            }
            _ => Outcome::Quiet,
        }
    }

    fn hi(&mut self, peer: u32, company: &str, key: &str, now: u64, nonce: [u8; 16]) -> Outcome {
        if company != self.company.id {
            return no("This session is not for that company");
        }
        if !keys::public_ok(key) {
            return no("malformed");
        }
        if !is_member(&self.company, key) {
            return no("You are not in this company");
        }
        if !self.asking.contains_key(&peer) && self.asking.len() >= PENDING_MAX {
            return no("busy");
        }
        let nonce = keys::hex(&nonce);
        self.inside.remove(&peer);
        self.asking.insert(
            peer,
            Ask {
                key: key.to_string(),
                nonce: nonce.clone(),
                asked: now,
                first: None,
            },
        );
        Outcome::Say(format!("company-ask {nonce}"))
    }

    fn sig(&mut self, peer: u32, part: &str, hex: &str) -> Outcome {
        let Some(ask) = self.asking.get_mut(&peer) else {
            return no("No one asked");
        };
        if hex.len() != 64 || keys::unhex(hex).is_none() {
            self.asking.remove(&peer);
            return no("malformed");
        }
        match (part, ask.first.take()) {
            ("0", _) => {
                ask.first = Some(hex.to_string());
                Outcome::Quiet
            }
            ("1", Some(first)) => {
                let ask = self.asking.remove(&peer).expect("it was there");
                let sig = format!("{first}{hex}");
                let msg = answer_text(&self.company.id, peer, &ask.nonce);
                if !keys::verify(&ask.key, PURPOSE, msg.as_bytes(), &sig) {
                    return no("The answer is not the member's");
                }
                let owner = ask.key == self.company.owner;
                let g = self.company.given_to(&ask.key);
                let name = if owner {
                    "owner".to_string()
                } else {
                    self.company
                        .members
                        .iter()
                        .find(|m| m.key == ask.key)
                        .map(|m| m.name.clone())
                        .unwrap_or_default()
                };
                let a = Admitted {
                    key: ask.key,
                    name,
                    owner,
                    line: g.line.map(|l| l.id.clone()).unwrap_or_default(),
                    bus: g.bus.map(|f| f.id.clone()).unwrap_or_default(),
                };
                self.inside.insert(peer, a.clone());
                self.counted.insert(peer, Instant::now());
                Outcome::In(format!("company-ok {}", a.name), a)
            }
            _ => {
                self.asking.remove(&peer);
                no("malformed")
            }
        }
    }
}

fn no(why: &str) -> Outcome {
    Outcome::Say(format!("company-no {why}"))
}

fn is_member(c: &Company, key: &str) -> bool {
    key == c.owner || c.members.iter().any(|m| m.key == key)
}

/// What the answer's signature covers: the company, the player's number in this session and
/// the number the host asked with (so an answer is no use in another session, for another
/// seat or another time).
fn answer_text(company: &str, peer: u32, nonce: &str) -> String {
    format!("{company}|{peer}|{nonce}")
}

/// The player's side: what to say, and the answer to the host's question.
pub struct Pass<'a> {
    pub company: &'a str,
    pub key: &'a keys::Key,
}

impl Pass<'_> {
    /// The first line, for the host (player 1).
    pub fn hello(&self) -> String {
        format!("company-hi {} {}", self.company, self.key.public())
    }

    /// The answer to `company-ask <nonce>`: the two lines to send back; `me` is this
    /// player's number in the session. None when the nonce is not one the host could make.
    pub fn answer(&self, ask: &str, me: u32) -> Option<[String; 2]> {
        let nonce = ask.strip_prefix("company-ask ")?.trim();
        if nonce.len() != 32 || keys::unhex(nonce).is_none() {
            return None;
        }
        let sig = self
            .key
            .sign(PURPOSE, answer_text(self.company, me, nonce).as_bytes());
        Some([
            format!("company-sig 0 {}", &sig[..64]),
            format!("company-sig 1 {}", &sig[64..]),
        ])
    }
}

/// What a member is told when they come in: the line, the bus and the shift the owner chose.
pub fn welcome(c: &Company, key: &str) -> Option<String> {
    let m = c.members.iter().find(|m| m.key == key)?;
    let given = c.given_to(key);
    let mut parts = Vec::new();
    if let Some(l) = given.line {
        parts.push(if l.tour.is_empty() {
            format!("line {}", l.line)
        } else {
            format!("line {} tour {}", l.line, l.tour)
        });
    }
    if let Some(f) = given.bus {
        let file = f.bus.rsplit('/').next().unwrap_or(&f.bus);
        parts.push(if f.number.is_empty() {
            format!("bus {file}")
        } else {
            format!("bus {file} #{}", f.number)
        });
    }
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let shift = m.assignment.shift_text(&days);
    if !shift.is_empty() {
        parts.push(format!("shift {shift}"));
    }
    // (a command is one line of at most 160 characters)
    (!parts.is_empty()).then(|| {
        format!("{}: {}", c.name, parts.join(", "))
            .chars()
            .take(120)
            .collect()
    })
}
