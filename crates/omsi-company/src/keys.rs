//! The owner's key and what it signs. A company is signed by its owner with Ed25519; whoever
//! holds a company's file can check that it is what the owner made. The key's 32 bytes (the
//! seed) are given by the caller, who has the system's random source: nothing here makes
//! chance. Every signature names its purpose, so one signed for a company is no use as a
//! certificate or an answer (the same way `omsi-net`'s host key frames its signatures).

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn unhex_n<const N: usize>(s: &str) -> Option<[u8; N]> {
    unhex(s)?.try_into().ok()
}

/// The bytes a signature covers: the purpose, a zero, the message.
fn framed(purpose: &str, msg: &[u8]) -> Vec<u8> {
    let mut v = b"openOMSI company ".to_vec();
    v.extend_from_slice(purpose.as_bytes());
    v.push(0);
    v.extend_from_slice(msg);
    v
}

/// An owner's or a member's key pair.
pub struct Key {
    key: SigningKey,
}

impl Key {
    pub fn from_seed(seed: [u8; 32]) -> Key {
        Key {
            key: SigningKey::from_bytes(&seed),
        }
    }

    /// The key of a seed written as 64 hex digits.
    pub fn from_hex(seed: &str) -> Option<Key> {
        Some(Key::from_seed(unhex_n::<32>(seed)?))
    }

    pub fn seed_hex(&self) -> String {
        hex(&self.key.to_bytes())
    }

    /// The public key, 64 hex digits.
    pub fn public(&self) -> String {
        hex(self.key.verifying_key().as_bytes())
    }

    /// The signature (128 hex digits) of `msg` for `purpose`.
    pub fn sign(&self, purpose: &str, msg: &[u8]) -> String {
        hex(&self.key.sign(&framed(purpose, msg)).to_bytes())
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // (never the seed)
        write!(f, "Key({})", member_id(&self.public()))
    }
}

/// Whether `sig` (128 hex digits) is `public`'s signature of `msg` for `purpose`.
pub fn verify(public: &str, purpose: &str, msg: &[u8], sig: &str) -> bool {
    let (Some(p), Some(s)) = (unhex_n::<32>(public), unhex_n::<64>(sig)) else {
        return false;
    };
    let Ok(key) = VerifyingKey::from_bytes(&p) else {
        return false;
    };
    key.verify_strict(&framed(purpose, msg), &Signature::from_bytes(&s))
        .is_ok()
}

/// Whether `public` is the 64 hex digits of a public key.
pub fn public_ok(public: &str) -> bool {
    unhex_n::<32>(public).is_some_and(|p| VerifyingKey::from_bytes(&p).is_ok())
}

/// The short name of a key (16 hex digits): who a member is in lists.
pub fn member_id(public: &str) -> String {
    let h = Sha256::new()
        .chain_update(b"openOMSI company member")
        .chain_update(public.as_bytes())
        .finalize();
    hex(&h[..8])
}
