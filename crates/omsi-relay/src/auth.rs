//! Who may steer a session: only the host that opened it. The session's key never goes over the
//! network readable (X25519, ChaCha20-Poly1305); every datagram of the host carries a counter and
//! a tag (HMAC-SHA256) of a key made anew each time the session is opened or taken back.

use crate::proto::{Id, Key};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::hmac;
use ring::rand::SystemRandom;

pub type Public = [u8; 32];
/// The session's key as it travels: encrypted, with its tag.
pub type Sealed = [u8; 48];

pub fn hmac_key(k: &Key) -> hmac::Key {
    hmac::Key::new(hmac::HMAC_SHA256, k)
}

pub fn mac<const N: usize>(key: &hmac::Key, parts: &[&[u8]]) -> [u8; N] {
    let mut c = hmac::Context::with_key(key);
    for p in parts {
        c.update(&(p.len() as u32).to_be_bytes());
        c.update(p);
    }
    let tag = c.sign();
    std::array::from_fn(|i| tag.as_ref()[i])
}

/// Compared in the same time wherever they differ.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub struct Pair {
    private: EphemeralPrivateKey,
    pub public: Public,
}

impl Pair {
    pub fn new() -> Option<Pair> {
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).ok()?;
        let public = private.compute_public_key().ok()?;
        let public = public.as_ref().try_into().ok()?;
        Some(Pair { private, public })
    }

    fn cipher(self, theirs: &Public, host: &Public, relay: &Public) -> Option<LessSafeKey> {
        let salt = Salt::new(HKDF_SHA256, &[&host[..], &relay[..]].concat());
        agree_ephemeral(
            self.private,
            &UnparsedPublicKey::new(&X25519, theirs),
            |s| {
                let prk = salt.extract(s);
                let okm = prk.expand(&[b"openOMSI relay"], &CHACHA20_POLY1305).ok()?;
                Some(LessSafeKey::new(UnboundKey::from(okm)))
            },
        )
        .ok()?
    }

    /// The relay's: `key` for the host alone.
    pub fn seal(self, host: &Public, key: &Key, about: &[u8]) -> Option<Sealed> {
        let relay = self.public;
        let mut v = key.to_vec();
        // (one key, one use: the nonce may be fixed)
        self.cipher(host, host, &relay)?
            .seal_in_place_append_tag(zero(), Aad::from(about), &mut v)
            .ok()?;
        v.try_into().ok()
    }

    /// The host's.
    pub fn open(self, relay: &Public, sealed: &Sealed, about: &[u8]) -> Option<Key> {
        let (host, mut v) = (self.public, *sealed);
        let key = self.cipher(relay, &host, relay)?;
        let plain = key.open_in_place(zero(), Aad::from(about), &mut v).ok()?;
        (*plain).try_into().ok()
    }
}

fn zero() -> Nonce {
    Nonce::assume_unique_for_key([0; 12])
}

/// The key of the host's datagrams, from now until the session is next taken back.
pub fn control_key(session: &Key, nonce: &[u8; 8], host: &Public, relay: &Public) -> hmac::Key {
    hmac_key(&mac(&hmac_key(session), &[b"control", nonce, host, relay]))
}

fn tag(key: &hmac::Key, kind: u8, n: &[u8], body: &[u8]) -> [u8; 8] {
    mac(key, &[&[kind], n, body])
}

/// The host's side: signs what it sends.
pub struct Signer {
    pub id: Id,
    pub key: hmac::Key,
    sent: u64,
}

impl Signer {
    pub fn new(id: Id, key: hmac::Key) -> Signer {
        Signer { id, key, sent: 0 }
    }

    /// `oR`, kind, session, counter (6 bytes), tag (8 bytes), body.
    pub fn datagram(&mut self, kind: u8, body: &[u8]) -> Vec<u8> {
        self.sent += 1;
        let n = &self.sent.to_be_bytes()[2..];
        let mut v = Vec::with_capacity(25 + body.len());
        v.extend_from_slice(&[b'o', b'R', kind]);
        v.extend_from_slice(&self.id);
        v.extend_from_slice(n);
        v.extend_from_slice(&tag(&self.key, kind, n, body));
        v.extend_from_slice(body);
        v
    }
}

pub fn stream_tag(key: &hmac::Key, stream: u64) -> [u8; 16] {
    mac(key, &[b"stream", &stream.to_be_bytes()])
}

/// The relay's side: takes each datagram of the host once.
pub struct Checker {
    pub key: hmac::Key,
    newest: u64,
    /// Bit n: the datagram n before the newest came.
    seen: u128,
}

impl Checker {
    pub fn new(key: hmac::Key) -> Checker {
        Checker {
            key,
            newest: 0,
            seen: 1,
        }
    }

    /// The body of what `Signer::datagram` made, `d` being all after the session.
    pub fn check<'a>(&mut self, kind: u8, d: &'a [u8]) -> Option<&'a [u8]> {
        let (n, rest) = d.split_first_chunk::<6>()?;
        let (theirs, body) = rest.split_first_chunk::<8>()?;
        let at = n.iter().fold(0, |a, b| a << 8 | u64::from(*b));
        let old = self.newest.checked_sub(at);
        if old.is_some_and(|o| o >= 128 || self.seen >> o & 1 == 1)
            || !same(&tag(&self.key, kind, n, body), theirs)
        {
            return None;
        }
        match old {
            Some(o) => self.seen |= 1 << o,
            None => {
                let by = (at - self.newest).min(128) as u32;
                self.seen = self.seen.checked_shl(by).unwrap_or(0) | 1;
                self.newest = at;
            }
        }
        Some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_host_that_asked_reads_the_key() {
        let (host, other) = (Pair::new().unwrap(), Pair::new().unwrap());
        let relay = Pair::new().unwrap();
        let (at, key) = (relay.public, [7; 32]);
        let sealed = relay.seal(&host.public, &key, b"id").unwrap();
        assert_eq!(other.open(&at, &sealed, b"id"), None);
        assert_eq!(host.open(&at, &sealed, b"id"), Some(key));
    }

    #[test]
    fn a_datagram_counts_once_and_unchanged() {
        let key = || control_key(&[1; 32], &[2; 8], &[3; 32], &[4; 32]);
        let mut s = Signer::new([9; 8], key());
        let all: Vec<_> = (0..300u32)
            .map(|i| s.datagram(7, &i.to_be_bytes()))
            .collect();
        let mut c = Checker::new(key());
        let mut take = |kind, d: &[u8]| c.check(kind, &d[11..]).map(<[u8]>::to_vec);
        assert_eq!(take(7, &all[1]), Some(vec![0, 0, 0, 1]));
        assert!(take(7, &all[1]).is_none(), "again");
        assert!(take(7, &all[0]).is_some(), "late, not seen yet");
        assert!(take(6, &all[2]).is_none(), "another kind");
        let mut changed = all[2].clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(take(7, &changed).is_none());
        assert!(take(7, &all[299]).is_some());
        assert!(take(7, &all[298]).is_some() && take(7, &all[298]).is_none());
        assert!(take(7, &all[5]).is_none(), "too old to know");
        let mut later = Checker::new(control_key(&[1; 32], &[2; 8], &[3; 32], &[5; 32]));
        assert!(
            later.check(7, &all[299][11..]).is_none(),
            "taken back since"
        );
    }
}
