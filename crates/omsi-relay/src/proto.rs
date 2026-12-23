//! The datagrams between a host and the relay: `oR`, a type byte, then the fields (big-endian).
//! The host's after its HELLO are signed: `auth::Signer`.

use crate::auth::{self, Public, Sealed};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

pub const VERSION: u8 = 2;
/// The game's own limit (`omsi_net::MAX_DATAGRAM` and its encryption): with our header it still fits a 1492-byte path.
pub const MAX_PAYLOAD: usize = 1425;
pub const STREAM_MAGIC: &[u8; 4] = b"oRS2";
/// A HELLO is padded to this, so no answer to an unproven address is larger than its question.
pub const HELLO_LEN: usize = 128;
/// Version 1's: it is told that it is too old.
const HELLO_LEN_1: usize = 64;

pub const HELLO: u8 = 1;
pub const COOKIE: u8 = 2;
pub const OPENED: u8 = 3;
pub const KEEPALIVE: u8 = 4;
pub const ALIVE: u8 = 5;
pub const CLOSE: u8 = 6;
pub const HOST_DATA: u8 = 7;
pub const PEER: u8 = 8;
pub const PEER_DATA: u8 = 9;
pub const WHO: u8 = 10;
pub const STREAM: u8 = 11;
pub const REFUSED: u8 = 12;
pub const GONE: u8 = 13;

pub const KIND_MODS: u8 = 0;
pub const KIND_WEB: u8 = 1;

pub type Key = [u8; 32];
pub type Id = [u8; 8];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    /// Known to the relay and this host only.
    pub key: Key,
    pub id: Id,
    pub port: u16,
}

/// A host that takes its session back: the relay restarted, or the host's address changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resume {
    pub id: Id,
    pub port: u16,
    /// Higher each time: an older HELLO sent again changes nothing.
    pub turn: u32,
    pub proof: [u8; 16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    pub nonce: [u8; 8],
    pub cookie: [u8; 16],
    pub public: Public,
    pub resume: Option<Resume>,
}

pub fn head(kind: u8) -> Vec<u8> {
    vec![b'o', b'R', kind]
}

pub fn kind(d: &[u8]) -> Option<(u8, &[u8])> {
    (d.len() >= 3 && d[..2] == *b"oR").then(|| (d[2], &d[3..]))
}

pub fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (a, rest) = b.split_first_chunk::<N>()?;
    *b = rest;
    Some(*a)
}

impl Hello {
    /// Proves the session's key; bound to the cookie, so to the address it is sent from.
    pub fn proof(&self, key: &Key, id: &Id, port: u16, turn: u32) -> [u8; 16] {
        auth::mac(
            &auth::hmac_key(key),
            &[
                b"resume",
                &self.nonce,
                &self.cookie,
                &self.public,
                id,
                &port.to_be_bytes(),
                &turn.to_be_bytes(),
            ],
        )
    }

    pub fn write(&self) -> Vec<u8> {
        let mut v = head(HELLO);
        v.push(VERSION);
        v.extend_from_slice(&self.nonce);
        v.extend_from_slice(&self.cookie);
        v.extend_from_slice(&self.public);
        if let Some(r) = &self.resume {
            v.extend_from_slice(&r.id);
            v.extend_from_slice(&r.port.to_be_bytes());
            v.extend_from_slice(&r.turn.to_be_bytes());
            v.extend_from_slice(&r.proof);
        }
        v.resize(HELLO_LEN, 0);
        v
    }

    /// Err: a version this relay does not speak.
    pub fn read(whole_len: usize, mut b: &[u8]) -> Option<Result<Hello, u8>> {
        if whole_len < HELLO_LEN_1 {
            return None;
        }
        let [version] = take(&mut b)?;
        if version != VERSION {
            return Some(Err(version));
        }
        if whole_len < HELLO_LEN {
            return None;
        }
        let (nonce, cookie, public) = (take(&mut b)?, take(&mut b)?, take(&mut b)?);
        let r = Resume {
            id: take(&mut b)?,
            port: u16::from_be_bytes(take(&mut b)?),
            turn: u32::from_be_bytes(take(&mut b)?),
            proof: take(&mut b)?,
        };
        Some(Ok(Hello {
            nonce,
            cookie,
            public,
            resume: (r.port != 0).then_some(r),
        }))
    }
}

/// A session is open: its number and port, and its key for the host alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: Id,
    pub port: u16,
    pub public: Public,
    pub sealed: Sealed,
}

impl Opened {
    pub fn about(id: &Id, port: u16) -> [u8; 10] {
        let mut v = [0; 10];
        v[..8].copy_from_slice(id);
        v[8..].copy_from_slice(&port.to_be_bytes());
        v
    }

    pub fn write(&self) -> Vec<u8> {
        let mut v = head(OPENED);
        v.extend_from_slice(&Opened::about(&self.id, self.port));
        v.extend_from_slice(&self.public);
        v.extend_from_slice(&self.sealed);
        v
    }

    pub fn read(b: &mut &[u8]) -> Option<Opened> {
        Some(Opened {
            id: take(b)?,
            port: u16::from_be_bytes(take(b)?),
            public: take(b)?,
            sealed: take(b)?,
        })
    }
}

pub fn put_addr(v: &mut Vec<u8>, a: SocketAddr) {
    let ip = match a.ip() {
        IpAddr::V4(ip) => ip.to_ipv6_mapped(),
        IpAddr::V6(ip) => ip,
    };
    v.extend_from_slice(&ip.octets());
    v.extend_from_slice(&a.port().to_be_bytes());
}

pub fn read_addr(b: &mut &[u8]) -> Option<SocketAddr> {
    let ip = IpAddr::V6(Ipv6Addr::from(take::<16>(b)?)).to_canonical();
    Some(SocketAddr::new(ip, u16::from_be_bytes(take(b)?)))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("the system's random source");
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_and_addresses_round_trip() {
        let r = Resume {
            id: [3; 8],
            port: 27100,
            turn: 5,
            proof: [4; 16],
        };
        for resume in [None, Some(r)] {
            let h = Hello {
                nonce: [1; 8],
                cookie: [2; 16],
                public: [6; 32],
                resume,
            };
            let w = h.write();
            assert_eq!(w.len(), HELLO_LEN);
            assert_eq!(Hello::read(w.len(), kind(&w).unwrap().1), Some(Ok(h)));
            assert_eq!(Hello::read(100, &w[3..100]), None);
            let mut old = w.clone();
            old[3] = 1;
            assert_eq!(Hello::read(64, &old[3..64]), Some(Err(1)));
        }
        let o = Opened {
            id: [3; 8],
            port: 27100,
            public: [6; 32],
            sealed: [8; 48],
        };
        let w = o.write();
        assert!(w.len() <= HELLO_LEN);
        assert_eq!(Opened::read(&mut &w[3..]), Some(o));
        for a in ["1.2.3.4:5", "[2001:db8::1]:65535"] {
            let a: SocketAddr = a.parse().unwrap();
            let mut v = Vec::new();
            put_addr(&mut v, a);
            assert_eq!(read_addr(&mut &v[..]), Some(a));
        }
    }
}
