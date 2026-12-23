//! The way into a company, as a conversation of three requests (JSON over HTTP, through the
//! owner's tunnel) and the two halves of it as plain data and functions: [`Host`], what the
//! owner's computer does with a request, and [`Joiner`], what the one who asks in checks of
//! the answers. Nothing here opens a socket or reads a clock or makes chance (the caller
//! gives the time and a source of random bytes), so all of it is tested without any.
//!
//! ```text
//! joiner                                         host (the owner, company open)
//!   POST /hello {v, nonce}              ->       {v, company, name, owner, challenge, sig, proof}
//!   (the host proves it knows the invitation code, which the address service never sees)
//!   POST /join  {v, challenge, name, key, sig}  ->  {status: "pending", ticket} | {status: "granted", ...}
//!   POST /poll  {ticket}                ->       {status: "pending"|"denied"} | {status: "granted", company, membership}
//! ```
//!
//! The owner decides on `Host::decide`. What the joiner takes home, the company and its
//! certificate, are the owner's signatures: nothing in the answer is believed that they do not
//! cover.

use super::keys::{self, Key};
use super::{
    Company, InviteMode, MEMBER_NAME_MAX, MEMBERS_MAX, Member, Membership, Role, short_text,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The conversation's version: a host and a joiner of different ones turn each other away.
pub const VERSION: u32 = 1;
/// How long a challenge from `/hello` can be answered, in seconds.
pub const CHALLENGE_TTL: u64 = 300;
/// How long a request waits for the owner, and a granted one waits to be fetched.
pub const REQUEST_TTL: u64 = 600;
/// The most requests waiting for the owner at once.
pub const PENDING_MAX: usize = 20;
/// The most challenges out at once: more is somebody filling the host's memory.
pub const CHALLENGES_MAX: usize = 200;
/// A key the owner refused this many times is turned away for [`BLOCK_SECS`].
pub const REFUSALS_MAX: u32 = 3;
pub const BLOCK_SECS: u64 = 3600;
/// The longest body a request may have.
pub const BODY_MAX: usize = 4096;

/// A source of 16 random bytes.
pub type Random = Box<dyn FnMut() -> [u8; 16] + Send>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Accept,
    Deny,
}

/// Somebody waiting at the door, as the owner sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub ticket: String,
    pub name: String,
    /// The short name of their key.
    pub who: String,
    pub since: u64,
}

enum State {
    Pending,
    Denied,
    Granted(Box<(Company, Membership)>),
}

struct Request {
    ticket: String,
    key: String,
    name: String,
    at: u64,
    state: State,
}

/// What the owner's computer does while the company is open.
pub struct Host {
    key: Key,
    company: Company,
    code: String,
    random: Random,
    challenges: Vec<(String, u64)>,
    requests: Vec<Request>,
    refused: Vec<(String, u32, u64)>,
    changed: bool,
}

fn reply(status: u16, v: Value) -> (u16, String) {
    (status, v.to_string())
}

fn error(status: u16, code: &str) -> (u16, String) {
    reply(status, json!({ "error": code }))
}

impl Host {
    /// The host of `company` (own, signed) with the owner's `key` and the invitation `code`.
    pub fn new(key: Key, company: Company, code: &str, random: Random) -> Host {
        Host {
            key,
            company,
            code: code.to_string(),
            random,
            challenges: Vec::new(),
            requests: Vec::new(),
            refused: Vec::new(),
            changed: false,
        }
    }

    pub fn company(&self) -> &Company {
        &self.company
    }

    /// Another invitation code (the owner changed it): hellos are proven with it from now on.
    pub fn set_code(&mut self, code: &str) {
        self.code = code.to_string();
    }

    /// The company as the owner changed it elsewhere (a new signed revision of it).
    pub fn update_company(&mut self, c: Company) -> bool {
        if c.id != self.company.id
            || c.owner != self.company.owner
            || !c.verify_seal()
            || c.revision < self.company.revision
        {
            return false;
        }
        self.company = c;
        true
    }

    /// The company, when taking somebody in changed it since this was last asked.
    pub fn take_changed(&mut self) -> Option<Company> {
        std::mem::take(&mut self.changed).then(|| self.company.clone())
    }

    /// Those waiting for the owner, the longest first.
    pub fn waiting(&mut self, now: u64) -> Vec<Waiting> {
        self.sweep(now);
        self.requests
            .iter()
            .filter(|r| matches!(r.state, State::Pending))
            .map(|r| Waiting {
                ticket: r.ticket.clone(),
                name: r.name.clone(),
                who: keys::member_id(&r.key),
                since: r.at,
            })
            .collect()
    }

    fn token(&mut self) -> String {
        keys::hex(&(self.random)())
    }

    fn sweep(&mut self, now: u64) {
        self.challenges
            .retain(|(_, at)| now.saturating_sub(*at) <= CHALLENGE_TTL);
        self.requests
            .retain(|r| now.saturating_sub(r.at) <= REQUEST_TTL);
        self.refused
            .retain(|(_, _, until)| *until == 0 || *until > now);
    }

    fn blocked(&self, key: &str, now: u64) -> bool {
        self.refused
            .iter()
            .any(|(k, n, until)| k == key && *n >= REFUSALS_MAX && *until > now)
    }

    /// One request, answered: its status and the JSON of the answer.
    pub fn handle(&mut self, method: &str, path: &str, body: &[u8], now: u64) -> (u16, String) {
        self.sweep(now);
        if method == "GET" && path == "/" {
            return reply(200, json!({ "service": "openomsi-company", "v": VERSION }));
        }
        if method != "POST" {
            return error(405, "bad");
        }
        if body.len() > BODY_MAX {
            return error(413, "bad");
        }
        let Ok(v) = serde_json::from_slice::<Value>(body) else {
            return error(400, "bad");
        };
        if v.get("v").and_then(Value::as_u64) != Some(VERSION as u64) && path != "/poll" {
            return error(400, "version");
        }
        match path {
            "/hello" => self.hello(&v, now),
            "/join" => self.join(&v, now),
            "/poll" => self.poll(&v),
            _ => error(404, "bad"),
        }
    }

    fn hello(&mut self, v: &Value, now: u64) -> (u16, String) {
        let nonce = v.get("nonce").and_then(Value::as_str).unwrap_or("");
        if nonce.len() < 16 || nonce.len() > 64 || keys::unhex(nonce).is_none() {
            return error(400, "bad");
        }
        if self.challenges.len() >= CHALLENGES_MAX {
            return error(429, "busy");
        }
        let challenge = self.token();
        self.challenges.push((challenge.clone(), now));
        let sig = self.key.sign(
            "hello.v1",
            format!("{nonce}|{challenge}|{}", self.company.id).as_bytes(),
        );
        reply(
            200,
            json!({
                "v": VERSION,
                "company": self.company.id,
                "name": self.company.name,
                "description": self.company.description,
                "members": self.company.members.len(),
                "owner": self.company.owner,
                "mode": self.company.invite_mode,
                "challenge": challenge,
                "sig": sig,
                "proof": proof(&self.code, nonce, &challenge, &self.company.id),
            }),
        )
    }

    fn join(&mut self, v: &Value, now: u64) -> (u16, String) {
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
        let (challenge, name, key, sig) =
            (text("challenge"), text("name"), text("key"), text("sig"));
        let Some(at) = self.challenges.iter().position(|(c, _)| c == challenge) else {
            return error(410, "expired");
        };
        // (one answer per challenge)
        self.challenges.remove(at);
        if !keys::public_ok(key)
            || !keys::verify(
                key,
                "join.v1",
                format!("{challenge}|{}|{name}", self.company.id).as_bytes(),
                sig,
            )
        {
            return error(400, "bad");
        }
        let Ok(shown) = short_text(name, MEMBER_NAME_MAX) else {
            return error(400, "name");
        };
        if shown.is_empty() {
            return error(400, "name");
        }
        if key == self.company.owner {
            return error(400, "owner");
        }
        if self.blocked(key, now) {
            return error(403, "blocked");
        }
        // (a member back with their certificate lost: given it again)
        if self.company.members.iter().any(|m| m.key == key) {
            let grant = self.grant(key, &shown, now);
            return self.granted(grant);
        }
        if let Some(r) = self.requests.iter().find(|r| r.key == key) {
            return reply(200, json!({ "status": "pending", "ticket": r.ticket }));
        }
        if self.company.invite_mode == InviteMode::Open {
            if self.company.members.len() >= MEMBERS_MAX {
                return error(429, "full");
            }
            let grant = self.admit(key, &shown, now);
            let ticket = self.token();
            self.requests.push(Request {
                ticket: ticket.clone(),
                key: key.to_string(),
                name: shown,
                at: now,
                state: State::Granted(Box::new(grant.clone())),
            });
            return self.granted(grant);
        }
        if self
            .requests
            .iter()
            .filter(|r| matches!(r.state, State::Pending))
            .count()
            >= PENDING_MAX
        {
            return error(429, "busy");
        }
        let ticket = self.token();
        self.requests.push(Request {
            ticket: ticket.clone(),
            key: key.to_string(),
            name: shown,
            at: now,
            state: State::Pending,
        });
        reply(200, json!({ "status": "pending", "ticket": ticket }))
    }

    fn poll(&mut self, v: &Value) -> (u16, String) {
        let ticket = v.get("ticket").and_then(Value::as_str).unwrap_or("");
        let Some(at) = self.requests.iter().position(|r| r.ticket == ticket) else {
            return error(410, "expired");
        };
        match &self.requests[at].state {
            State::Pending => reply(200, json!({ "status": "pending" })),
            State::Denied => {
                self.requests.remove(at);
                reply(200, json!({ "status": "denied" }))
            }
            State::Granted(g) => {
                let g = (**g).clone();
                self.requests.remove(at);
                self.granted(g)
            }
        }
    }

    fn granted(&self, g: (Company, Membership)) -> (u16, String) {
        reply(
            200,
            json!({ "status": "granted", "company": g.0, "membership": g.1 }),
        )
    }

    /// Takes `key` in as a member: the company gets one more member and a new signature.
    fn admit(&mut self, key: &str, name: &str, now: u64) -> (Company, Membership) {
        self.company.members.push(Member {
            id: keys::member_id(key),
            key: key.to_string(),
            name: name.to_string(),
            role: Role::Driver,
            joined: now,
            ..Default::default()
        });
        self.company.seal(&self.key);
        self.changed = true;
        self.grant(key, name, now)
    }

    /// The certificate of a member, with the company as it stands.
    fn grant(&self, key: &str, name: &str, now: u64) -> (Company, Membership) {
        let mut shared = self.company.clone();
        shared.invite_mode = InviteMode::default();
        let name = self
            .company
            .members
            .iter()
            .find(|m| m.key == key)
            .map_or(name, |m| m.name.as_str());
        (
            shared,
            Membership::issue(&self.key, &self.company.id, key, name, Role::Driver, now),
        )
    }

    /// The owner's answer to one who waits. Fails when nobody waits under that ticket.
    pub fn decide(&mut self, ticket: &str, d: Decision, now: u64) -> Result<(), &'static str> {
        self.sweep(now);
        let at = self
            .requests
            .iter()
            .position(|r| r.ticket == ticket && matches!(r.state, State::Pending))
            .ok_or("This request is not there any more")?;
        let key = self.requests[at].key.clone();
        let name = self.requests[at].name.clone();
        match d {
            Decision::Accept => {
                if self.company.members.len() >= MEMBERS_MAX {
                    return Err("There are too many members");
                }
                let grant = self.admit(&key, &name, now);
                self.requests[at].state = State::Granted(Box::new(grant));
                self.requests[at].at = now;
            }
            Decision::Deny => {
                self.requests[at].state = State::Denied;
                self.requests[at].at = now;
                match self.refused.iter_mut().find(|(k, _, _)| *k == key) {
                    Some((_, n, until)) => {
                        *n += 1;
                        *until = now + BLOCK_SECS;
                    }
                    None => self.refused.push((key, 1, now + BLOCK_SECS)),
                }
            }
        }
        Ok(())
    }

    /// Takes a member out of the company (it is signed again). The member's certificate
    /// stays in their hands until they meet a newer revision: the company's `revision` is the
    /// one a host asks for.
    pub fn remove_member(&mut self, key: &str) -> bool {
        let n = self.company.members.len();
        self.company.members.retain(|m| m.key != key);
        if self.company.members.len() == n {
            return false;
        }
        self.company.seal(&self.key);
        self.changed = true;
        true
    }
}

/// What only one who knows the invitation code can say: the host shows it to every one who
/// asks in, so that a stand-in the address service made up (it knows the code's hash, not
/// the code) cannot pass for the owner.
fn proof(code: &str, nonce: &str, challenge: &str, company: &str) -> String {
    let h = Sha256::new()
        .chain_update(b"openOMSI company proof")
        .chain_update(code.as_bytes())
        .chain_update(format!("|{nonce}|{challenge}|{company}").as_bytes())
        .finalize();
    keys::hex(&h)
}

/// What the owner said of themselves, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub company: String,
    /// The owner's public key: the one the company is signed with.
    pub owner: String,
    pub name: String,
    pub description: String,
    pub members: u64,
    pub mode: InviteMode,
    pub challenge: String,
}

/// What came of asking in.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Wait for the owner; fetch the answer with this ticket.
    Pending(String),
    Denied,
    Granted(Box<(Company, Membership)>),
    /// A reason the host gave, as one of a few codes: `busy`, `blocked`, `expired`, `name`,
    /// `owner`, `full`, `version`, `bad`.
    Refused(String),
}

/// The one who asks in.
pub struct Joiner {
    key: Key,
    name: String,
    nonce: String,
    code: String,
}

#[derive(Deserialize)]
struct HelloIn {
    v: u32,
    company: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    members: u64,
    owner: String,
    mode: InviteMode,
    challenge: String,
    sig: String,
    #[serde(default)]
    proof: String,
}

impl Joiner {
    /// `key` is this player's key; `nonce` is 16 random bytes; `code` is the invitation code
    /// the owner gave.
    pub fn new(key: Key, name: &str, nonce: [u8; 16], code: &str) -> Joiner {
        Joiner {
            key,
            name: name.to_string(),
            nonce: keys::hex(&nonce),
            code: code.to_string(),
        }
    }

    pub fn hello_body(&self) -> String {
        json!({ "v": VERSION, "nonce": self.nonce }).to_string()
    }

    /// The owner's hello, believed only if the host knows the invitation code and signs
    /// this joiner's nonce with the key it names. `known` is that key when the player has been
    /// in this company before: another one is no owner of it.
    pub fn check_hello(&self, text: &str, known: Option<&str>) -> Result<Hello, &'static str> {
        let h: HelloIn =
            serde_json::from_str(text).map_err(|_| "The answer is not from a company")?;
        if h.v != VERSION {
            return Err("This company runs another version of openOMSI");
        }
        let owner = h.owner.as_str();
        if known.is_some_and(|k| k != owner)
            || !keys::public_ok(owner)
            || proof(&self.code, &self.nonce, &h.challenge, &h.company) != h.proof
            || !keys::verify(
                owner,
                "hello.v1",
                format!("{}|{}|{}", self.nonce, h.challenge, h.company).as_bytes(),
                &h.sig,
            )
        {
            return Err("This is not the owner of the company");
        }
        let name =
            short_text(&h.name, super::NAME_MAX).map_err(|_| "The answer is not from a company")?;
        Ok(Hello {
            company: h.company,
            owner: h.owner,
            name,
            description: super::clean(&h.description)
                .chars()
                .take(super::DESCRIPTION_MAX)
                .collect(),
            members: h.members,
            mode: h.mode,
            challenge: h.challenge,
        })
    }

    pub fn join_body(&self, hello: &Hello) -> String {
        let sig = self.key.sign(
            "join.v1",
            format!("{}|{}|{}", hello.challenge, hello.company, self.name).as_bytes(),
        );
        json!({
            "v": VERSION,
            "challenge": hello.challenge,
            "name": self.name,
            "key": self.key.public(),
            "sig": sig,
        })
        .to_string()
    }

    pub fn poll_body(ticket: &str) -> String {
        json!({ "v": VERSION, "ticket": ticket }).to_string()
    }

    /// An answer to `/join` or `/poll`. A grant is believed only when the owner's signatures
    /// say so: the company is signed by `owner` and is `company`, and the certificate is
    /// this joiner's.
    pub fn read(&self, text: &str, owner: &str, company: &str) -> Reply {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return Reply::Refused("bad".into());
        };
        if let Some(code) = v.get("error").and_then(Value::as_str) {
            let known = [
                "busy", "blocked", "expired", "name", "owner", "full", "version",
            ];
            return Reply::Refused(if known.contains(&code) { code } else { "bad" }.into());
        }
        match v.get("status").and_then(Value::as_str) {
            Some("pending") => match v.get("ticket").and_then(Value::as_str) {
                Some(t) if t.len() <= 64 && keys::unhex(t).is_some() => {
                    Reply::Pending(t.to_string())
                }
                // (a poll's "pending" has no ticket: the caller keeps the one it has)
                None => Reply::Pending(String::new()),
                _ => Reply::Refused("bad".into()),
            },
            Some("denied") => Reply::Denied,
            Some("granted") => {
                let c: Result<Company, _> =
                    serde_json::from_value(v.get("company").cloned().unwrap_or(Value::Null));
                let m: Result<Membership, _> =
                    serde_json::from_value(v.get("membership").cloned().unwrap_or(Value::Null));
                let (Ok(c), Ok(m)) = (c, m) else {
                    return Reply::Refused("bad".into());
                };
                if c.id != company
                    || c.owner != owner
                    || !c.verify_seal()
                    || m.owner != owner
                    || m.company != company
                    || m.member != self.key.public()
                    || !m.verify()
                {
                    return Reply::Refused("bad".into());
                }
                Reply::Granted(Box::new((c, m)))
            }
            _ => Reply::Refused("bad".into()),
        }
    }
}
