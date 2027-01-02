//! The encryption of a session's datagrams. A joining game and the host agree on keys before
//! the first real message (ephemeral X25519, HKDF-SHA256), and everything after goes in
//! ChaCha20-Poly1305: one key per direction, a counter as the nonce, a repeated datagram is
//! dropped. The host signs the agreement with its session key, whose fingerprint is the
//! session id in the code: whoever carries the datagrams cannot put itself in between.
//!
//! ```text
//! HELLO|<proto>|KEYS|<client key>|<padding>                       client → host
//! KEYED|<proto>|<client key>|<host key>|<session key>|<signature> host → client
//! 0xEC <counter, 8 bytes> <ciphertext> <tag, 16 bytes>            both ways, all the rest
//! ```
//!
//! Plain text are only these two, the search on the local network (`DISCOVER`, `HERE`), the
//! relay's challenge (`RELAY`, sent back as it came) and the refusal of a game of another version. `KEYS` begins as a hello so that an older host
//! answers it with that refusal.

use crate::hostkey::{self, HostKey, hex, unhex};
use crate::{PROTOCOL, field};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::digest::{SHA256, digest};
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::rand::SystemRandom;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

const MAGIC: u8 = 0xEC;
const HEAD: usize = 9;
/// What the encryption adds to a datagram.
pub const OVERHEAD: usize = HEAD + 16;
/// A `KEYS` is at least as long as its answer: no amplifier for a forged address.
const ASK_LEN: usize = 360;
/// Datagrams that may come later than a newer one.
const WINDOW: u64 = 1024;
/// Unused offers to one address: a joining game asks all of the host's addresses at once.
const OFFERS: usize = 4;
const MAX_LINKS: usize = 1024;
const IDLE: Duration = Duration::from_secs(300);
/// An unanswered key pair of a joining game is given up for a new one.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// Agreements a second, all together and for one address.
const AGREEMENTS: u32 = 200;
const AGREEMENTS_PER_SOURCE: u32 = 20;
/// Games of another version told so a second: the answer is longer than what asks for it.
const REFUSALS: u32 = 20;
const REFUSALS_PER_SOURCE: u32 = 4;
/// Searches on the local network answered a second: a game asks five times a second on each
/// of its networks, until the first answer.
const SEARCHES: u32 = 200;
const SEARCHES_PER_SOURCE: u32 = 20;

struct KeyPair {
    private: EphemeralPrivateKey,
    public: [u8; 32],
}

impl KeyPair {
    fn new() -> Option<KeyPair> {
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).ok()?;
        let public = private
            .compute_public_key()
            .ok()?
            .as_ref()
            .try_into()
            .ok()?;
        Some(KeyPair { private, public })
    }
}

fn signed(client: &[u8], host: &[u8]) -> Vec<u8> {
    let mut v = PROTOCOL.to_be_bytes().to_vec();
    v.extend_from_slice(client);
    v.extend_from_slice(host);
    v
}

/// The two directions' keys: (client → host, host → client).
fn keys(
    mine: EphemeralPrivateKey,
    peer: &[u8],
    client: &[u8],
    host: &[u8],
    session_key: &[u8],
) -> Option<(LessSafeKey, LessSafeKey)> {
    let mut bound = b"openOMSI datagrams".to_vec();
    bound.extend_from_slice(&signed(client, host));
    bound.extend_from_slice(session_key);
    let salt = Salt::new(HKDF_SHA256, digest(&SHA256, &bound).as_ref());
    agree_ephemeral(mine, &UnparsedPublicKey::new(&X25519, peer), |shared| {
        let prk = salt.extract(shared);
        let key = |info: &[u8]| {
            let info = [info];
            let okm = prk.expand(&info, &CHACHA20_POLY1305).ok()?;
            Some(LessSafeKey::new(UnboundKey::from(okm)))
        };
        Some((key(b"client")?, key(b"host")?))
    })
    .ok()?
}

fn nonce(n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[4..].copy_from_slice(&n.to_be_bytes());
    Nonce::assume_unique_for_key(b)
}

/// Which counters came already: the newest and the `WINDOW` before it.
struct Seen {
    newest: u64,
    bits: [u64; (WINDOW / 64) as usize],
}

impl Seen {
    fn new() -> Seen {
        Seen {
            newest: 0,
            bits: [0; (WINDOW / 64) as usize],
        }
    }

    fn at(n: u64) -> (usize, u64) {
        ((n / 64 % (WINDOW / 64)) as usize, 1 << (n % 64))
    }

    fn fresh(&self, n: u64) -> bool {
        let (word, bit) = Seen::at(n);
        // (a word's worth less than the window: its oldest word is cleared for the newest)
        n > self.newest || (self.newest - n < WINDOW - 64 && self.bits[word] & bit == 0)
    }

    fn mark(&mut self, n: u64) {
        if n > self.newest {
            let words = (n / 64 - self.newest / 64).min(WINDOW / 64);
            for w in 0..words {
                self.bits[((n / 64 - w) % (WINDOW / 64)) as usize] = 0;
            }
            self.newest = n;
        }
        let (word, bit) = Seen::at(n);
        self.bits[word] |= bit;
    }
}

struct Link {
    out: LessSafeKey,
    into: LessSafeKey,
    sent: u64,
    seen: Seen,
}

impl Link {
    fn new(out: LessSafeKey, into: LessSafeKey) -> Link {
        Link {
            out,
            into,
            sent: 0,
            seen: Seen::new(),
        }
    }

    fn seal(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        // (from 1: `Seen` starts at 0)
        self.sent = self.sent.checked_add(1)?;
        let mut v = Vec::with_capacity(data.len() + OVERHEAD);
        v.push(MAGIC);
        v.extend_from_slice(&self.sent.to_be_bytes());
        let mut body = data.to_vec();
        self.out
            .seal_in_place_append_tag(nonce(self.sent), Aad::from(&v), &mut body)
            .ok()?;
        v.extend_from_slice(&body);
        Some(v)
    }

    fn open(&mut self, d: &[u8]) -> Option<Vec<u8>> {
        let (head, body) = d.split_at_checked(HEAD)?;
        let n = u64::from_be_bytes(head[1..].try_into().ok()?);
        if !self.seen.fresh(n) {
            return None;
        }
        let mut body = body.to_vec();
        let len = self
            .into
            .open_in_place(nonce(n), Aad::from(head), &mut body)
            .ok()?
            .len();
        self.seen.mark(n);
        body.truncate(len);
        Some(body)
    }
}

/// Keys a host offered: they replace the ones in use once the other side has used them (a
/// forged address cannot cut a player off).
struct Offer {
    client: [u8; 32],
    answer: String,
    link: Link,
}

struct Entry {
    link: Option<Link>,
    offers: Vec<Offer>,
    at: Instant,
    /// The other side may have lost these keys, or sees us at a new address: ask again.
    doubt: bool,
}

/// The keys of a session with everybody it talks to.
pub(crate) struct Secure {
    links: HashMap<SocketAddr, Entry>,
    /// A joining game's: whom it asked, with which key pair.
    asked: Vec<(SocketAddr, KeyPair, Instant)>,
    /// The key of the host a joining game last agreed with.
    met: Option<Vec<u8>>,
    second: Second,
    refused: Second,
    found: Second,
    /// The datagram just opened was the first with new keys.
    pub renewed: bool,
}

/// What was done in this second, all together and for each address.
struct Second(Instant, u32, HashMap<IpAddr, u32>);

impl Second {
    fn new() -> Second {
        Second(Instant::now(), 0, HashMap::new())
    }

    /// Counts one more for `from`, unless `most` are done or `most_each` for that address.
    fn allows(&mut self, from: SocketAddr, most: u32, most_each: u32) -> bool {
        let Second(since, all, each) = self;
        if since.elapsed() >= Duration::from_secs(1) {
            (*since, *all) = (Instant::now(), 0);
            each.clear();
        }
        if *all >= most {
            return false;
        }
        if let Some(ip) = crate::source_ip(from) {
            let n = each.entry(ip).or_default();
            if *n >= most_each {
                return false;
            }
            *n += 1;
        }
        *all += 1;
        true
    }
}

impl Secure {
    pub fn new() -> Secure {
        Secure {
            links: HashMap::new(),
            asked: Vec::new(),
            met: None,
            second: Second::new(),
            refused: Second::new(),
            found: Second::new(),
            renewed: false,
        }
    }

    pub fn met(&self) -> Option<&[u8]> {
        self.met.as_deref()
    }

    pub fn is_sealed(d: &[u8]) -> bool {
        d.first() == Some(&MAGIC)
    }

    pub fn seal(&mut self, d: &[u8], to: SocketAddr) -> Option<Vec<u8>> {
        self.links.get_mut(&to)?.link.as_mut()?.seal(d)
    }

    pub fn open(&mut self, d: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
        let e = self.links.get_mut(&from)?;
        let plain = match e.link.as_mut().and_then(|l| l.open(d)) {
            Some(p) => p,
            None => {
                let (i, p) = e
                    .offers
                    .iter_mut()
                    .enumerate()
                    .find_map(|(i, o)| Some((i, o.link.open(d)?)))?;
                e.link = Some(e.offers.swap_remove(i).link);
                e.offers.clear();
                self.renewed = true;
                p
            }
        };
        e.at = Instant::now();
        Some(plain)
    }

    /// Whether `to` was heard, encrypted, within `within`.
    pub fn heard(&self, to: SocketAddr, within: Duration) -> bool {
        self.links
            .get(&to)
            .is_some_and(|e| e.link.is_some() && !e.doubt && e.at.elapsed() < within)
    }

    pub fn doubt(&mut self, to: SocketAddr) {
        if let Some(e) = self.links.get_mut(&to) {
            e.doubt = true;
        }
    }

    pub fn knows(&self, to: SocketAddr) -> bool {
        self.links.get(&to).is_some_and(|e| e.link.is_some())
    }

    /// Joining game: what asks `to` for keys.
    pub fn ask(&mut self, to: SocketAddr) -> Option<String> {
        self.asked.retain(|(_, _, at)| at.elapsed() < ASK_AGAIN);
        let public = match self.asked.iter().find(|(a, _, _)| *a == to) {
            Some((_, k, _)) => k.public,
            None => {
                let k = KeyPair::new()?;
                let public = k.public;
                self.asked.push((to, k, Instant::now()));
                public
            }
        };
        let ask = format!("HELLO|{PROTOCOL}|KEYS|{}|", hex(&public));
        Some(format!("{ask:0<ASK_LEN$}"))
    }

    /// Joining game: a host's answer from `from`. `session`: the code's, when there is one.
    pub fn on_keyed(&mut self, parts: &[&str], from: SocketAddr, session: Option<u64>) -> bool {
        self.keyed(parts, from, session).is_some()
    }

    fn keyed(&mut self, parts: &[&str], from: SocketAddr, session: Option<u64>) -> Option<()> {
        if field(parts, 1).parse() != Ok(PROTOCOL) {
            return None;
        }
        let [client, host, public, sig] = [2, 3, 4, 5].map(|i| unhex(field(parts, i)));
        let (client, host, public, sig) = (client?, host?, public?, sig?);
        let i = self
            .asked
            .iter()
            .position(|(_, k, _)| k.public[..] == client[..])?;
        let expected = session.unwrap_or_else(|| hostkey::session_of(&public));
        let text = signed(&client, &host);
        if !hostkey::verify(expected, &public, "datagrams", &text, &sig) {
            log::warn!("LAN: {from} is not the host of this session: its key is another one");
            return None;
        }
        if session.is_none() && self.met.as_ref().is_some_and(|m| *m != public) {
            log::warn!("LAN: {from} is another host than the one joined before");
        }
        let (_, k, _) = self.asked.swap_remove(i);
        let (out, into) = keys(k.private, &host, &client, &host, &public)?;
        self.met = Some(public);
        self.links.insert(
            from,
            Entry {
                link: Some(Link::new(out, into)),
                offers: Vec::new(),
                at: Instant::now(),
                doubt: false,
            },
        );
        Some(())
    }

    /// Host: the answer to a `KEYS` of `len` bytes from `from`.
    pub fn on_keys(
        &mut self,
        parts: &[&str],
        len: usize,
        from: SocketAddr,
        key: &HostKey,
    ) -> Option<String> {
        let client: [u8; 32] = unhex(field(parts, 3))?.try_into().ok()?;
        if len < ASK_LEN {
            return None;
        }
        let offers = self.links.get(&from).map_or(&[][..], |e| &e.offers);
        if let Some(o) = offers.iter().find(|o| o.client == client) {
            return Some(o.answer.clone());
        }
        if !self.may_agree(from) || !self.room_for(from) {
            return None;
        }
        let mine = KeyPair::new()?;
        let host = mine.public;
        let sig = key.sign("datagrams", &signed(&client, &host));
        let (into, out) = keys(mine.private, &client, &client, &host, key.public())?;
        let answer = format!(
            "KEYED|{PROTOCOL}|{}|{}|{}|{}",
            hex(&client),
            hex(&host),
            hex(key.public()),
            hex(&sig)
        );
        let e = self.links.entry(from).or_insert_with(|| Entry {
            link: None,
            offers: Vec::new(),
            at: Instant::now(),
            doubt: false,
        });
        if e.offers.len() >= OFFERS {
            e.offers.remove(0);
        }
        e.offers.push(Offer {
            client,
            answer: answer.clone(),
            link: Link::new(out, into),
        });
        Some(answer)
    }

    /// Host: whether one more game of another version is answered in this second.
    pub fn may_refuse(&mut self, from: SocketAddr) -> bool {
        self.refused.allows(from, REFUSALS, REFUSALS_PER_SOURCE)
    }

    /// Host: whether one more search on the local network is answered in this second.
    pub fn may_be_found(&mut self, from: SocketAddr) -> bool {
        self.found.allows(from, SEARCHES, SEARCHES_PER_SOURCE)
    }

    fn may_agree(&mut self, from: SocketAddr) -> bool {
        self.second.allows(from, AGREEMENTS, AGREEMENTS_PER_SOURCE)
    }

    fn room_for(&mut self, from: SocketAddr) -> bool {
        if self.links.len() < MAX_LINKS || self.links.contains_key(&from) {
            return true;
        }
        self.links.retain(|_, e| e.at.elapsed() < IDLE);
        if self.links.len() >= MAX_LINKS {
            // (whoever never used its keys goes first; a player in the session never does)
            let oldest = self
                .links
                .iter()
                .filter(|(_, e)| e.link.is_none())
                .min_by_key(|(_, e)| e.at)
                .map(|(a, _)| *a);
            if let Some(a) = oldest {
                self.links.remove(&a);
            }
        }
        self.links.len() < MAX_LINKS
    }
}

#[cfg(test)]
#[path = "secure_tests.rs"]
mod tests;
