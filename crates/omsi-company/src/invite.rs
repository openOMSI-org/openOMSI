//! The invitation code of a company: `EMP-XXXX-XXXX-XXXX-XXXX`, 16 characters of the alphabet
//! the session codes use (24 letters without I and O, and the digits 2 to 9), so that it can be
//! read out loud. It is made
//! of chance (80 bits), not of the owner's key, so that the owner can change it without
//! changing who the company is. The public address service only ever sees its hash.

use sha2::{Digest, Sha256};

/// The characters of a code: 32 of them, none that look alike (the session codes' alphabet).
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// The 16 characters of a code, with the bytes (10) given.
pub fn code_from(bytes: [u8; 10]) -> String {
    // 80 bits, 5 at a time
    let mut bits = 0u128;
    for b in bytes {
        bits = bits << 8 | b as u128;
    }
    let mut out = String::from("EMP");
    for i in 0..16 {
        if i % 4 == 0 {
            out.push('-');
        }
        out.push(ALPHABET[(bits >> (75 - 5 * i) & 31) as usize] as char);
    }
    out
}

/// A code as typed: any case, spaces, with or without the dashes; the code as written by
/// [`code_from`], or `None` when it is none.
pub fn parse(text: &str) -> Option<String> {
    let t: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    let body = t.strip_prefix("EMP")?;
    if body.len() != 16 || !body.bytes().all(|b| ALPHABET.contains(&b)) {
        return None;
    }
    let mut out = String::from("EMP");
    for (i, c) in body.chars().enumerate() {
        if i % 4 == 0 {
            out.push('-');
        }
        out.push(c);
    }
    Some(out)
}

/// What the address service is given in place of the code: 64 hex digits.
pub fn hash(code: &str) -> String {
    let h = Sha256::new()
        .chain_update(b"openOMSI company invite")
        .chain_update(code.as_bytes())
        .finalize();
    super::keys::hex(&h)
}
