use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};

const BUCKET: Duration = Duration::from_secs(30);
const MACHINES_MAX: usize = 64;

pub(crate) struct Ban {
    pub nonce: Option<u64>,
    pub ip: Option<IpAddr>,
    pub why: String,
    /// One made by an earlier host of the room.
    pub mark: Option<BanMark>,
}

/// An address as the next host of a room is told it: salted with the session it was banned in,
/// and short, so that many addresses have the same and nobody reads the one meant out of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BanMark {
    pub salt: u64,
    pub mark: u32,
}

impl BanMark {
    fn of(salt: u64, ip: IpAddr) -> BanMark {
        let hash = ring::digest::digest(
            &ring::digest::SHA256,
            format!("openomsi-ban|{salt:x}|{ip}").as_bytes(),
        );
        let b = hash.as_ref();
        let mark = u32::from_be_bytes([0, b[0], b[1], b[2]]);
        BanMark { salt, mark }
    }
}

impl crate::LanSession {
    /// The host's bans, for whoever goes on with the room. (Another host is told other
    /// identifiers: a machine goes on as the address it was last seen at.)
    pub fn ban_marks(&self) -> Vec<BanMark> {
        let own = |b: &Ban| b.ip.map(|ip| BanMark::of(self.session, ip));
        let machines = self.machines_sent_away.iter();
        let machines = machines.filter(|(h, _)| self.hw_bans.iter().any(|b| b.0 == *h));
        (self.banned.iter().filter_map(|b| b.mark.or(own(b))))
            .chain(machines.map(|(_, mark)| *mark))
            .collect()
    }

    pub(crate) fn machine_sent_away(&mut self, hwid: Option<&str>, from: Option<SocketAddr>) {
        let (Some(hwid), Some(ip)) = (hwid, from.and_then(source_ip)) else {
            return;
        };
        let seen = (hwid.to_string(), BanMark::of(self.session, ip));
        let list = &mut self.machines_sent_away;
        if !list.contains(&seen) {
            list.truncate(MACHINES_MAX - 1);
            list.insert(0, seen);
        }
    }

    pub fn inherit_bans(&mut self, marks: &[BanMark]) {
        self.banned.extend(marks.iter().map(|m| Ban {
            nonce: None,
            ip: None,
            why: String::new(),
            mark: Some(*m),
        }));
    }
}

/// Who a datagram comes from, as bans and locks count it: the player behind the web
/// gateway (not the gateway's own loopback socket), an IPv6 address by its /64; none for
/// this machine.
pub fn source_ip(from: SocketAddr) -> Option<IpAddr> {
    let ip = crate::ws::gateway_client(from).unwrap_or(from.ip());
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| crate::ws::source_key(ip))
}

pub(crate) fn banned(bans: &[Ban], nonce: Option<u64>, from: SocketAddr) -> Option<&str> {
    let ip = source_ip(from);
    bans.iter()
        .find(|b| {
            (b.nonce.is_some() && b.nonce == nonce)
                || (b.ip.is_some() && b.ip == ip)
                || (b.mark.is_some()
                    && b.mark == b.mark.and_then(|m| ip.map(|ip| BanMark::of(m.salt, ip))))
        })
        .map(|b| b.why.as_str())
}

/// A player's name without what begins the host's own lines in the chat: "* " its notices,
/// "Admin (private)" its word to one player. Empty when nothing else is left.
pub(crate) fn player_name(name: &str) -> String {
    let mut name = name;
    while let Some(rest) = name.strip_prefix("* ") {
        name = rest.trim_start();
    }
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    let letters: String = letters.flat_map(char::to_lowercase).collect();
    if letters.starts_with("adminprivate") {
        return String::new();
    }
    name.to_string()
}

/// The name a chat line from player `id` is shown under; the host's is left as it is.
pub(crate) fn speaker(id: u32, name: String) -> String {
    if id == 1 {
        return name;
    }
    match player_name(&name) {
        n if n.is_empty() => format!("player {id}"),
        n => n,
    }
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    if SystemRandom::new().fill(&mut out).is_err() {
        for chunk in out.chunks_mut(6) {
            let r = crate::random_session_id().to_le_bytes();
            chunk.copy_from_slice(&r[..chunk.len()]);
        }
    }
    out
}

pub(crate) fn secret_hex(secret: &[u8; 16]) -> String {
    secret.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn parse_secret(hex: &str) -> Option<[u8; 16]> {
    let hex = hex.trim();
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

pub(crate) fn proof(secret: &[u8; 16], challenge: u64) -> u64 {
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, secret),
        &challenge.to_be_bytes(),
    );
    u64::from_be_bytes(tag.as_ref()[..8].try_into().expect("8 bytes"))
}

pub(crate) struct Rebind {
    key: hmac::Key,
    started: Instant,
}

impl Rebind {
    pub fn new() -> Rebind {
        Rebind {
            key: hmac::Key::new(hmac::HMAC_SHA256, &random_bytes::<32>()),
            started: Instant::now(),
        }
    }

    fn challenge_at(&self, nonce: u64, from: SocketAddr, bucket: u64) -> u64 {
        let mut ctx = hmac::Context::with_key(&self.key);
        ctx.update(&nonce.to_be_bytes());
        ctx.update(from.to_string().as_bytes());
        ctx.update(&bucket.to_be_bytes());
        u64::from_be_bytes(ctx.sign().as_ref()[..8].try_into().expect("8 bytes"))
    }

    fn bucket(&self) -> u64 {
        self.started.elapsed().as_secs() / BUCKET.as_secs()
    }

    pub fn challenge(&self, nonce: u64, from: SocketAddr) -> u64 {
        self.challenge_at(nonce, from, self.bucket())
    }

    pub fn proven(
        &self,
        nonce: u64,
        from: SocketAddr,
        secret: &[u8; 16],
        challenge: &str,
        answer: &str,
    ) -> bool {
        let (Ok(c), Ok(a)) = (
            u64::from_str_radix(challenge.trim(), 16),
            u64::from_str_radix(answer.trim(), 16),
        ) else {
            return false;
        };
        let now = self.bucket();
        let fresh = [Some(now), now.checked_sub(1)]
            .into_iter()
            .flatten()
            .any(|b| self.challenge_at(nonce, from, b) == c);
        fresh && proof(secret, c) == a
    }
}

#[cfg(test)]
#[path = "admission_tests.rs"]
mod tests;
