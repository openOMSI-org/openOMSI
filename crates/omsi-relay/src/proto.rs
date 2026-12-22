//! The datagrams between a host and the relay: `oR`, a type byte, then the fields (big-endian).

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

pub const VERSION: u8 = 1;
/// The game's own limit (`omsi_net::MAX_DATAGRAM` and its encryption): with our header it still fits a 1492-byte path.
pub const MAX_PAYLOAD: usize = 1425;
pub const STREAM_MAGIC: &[u8; 4] = b"oRS1";
/// A HELLO is padded to this, so no answer to an unproven address is larger than its question.
pub const HELLO_LEN: usize = 64;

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

pub type Token = [u8; 16];
pub type Id = [u8; 8];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub token: Token,
    pub id: Id,
    pub port: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    pub nonce: [u8; 8],
    pub cookie: [u8; 16],
    /// The session this host had before the relay restarted, to get it back.
    pub resume: Option<Grant>,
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

fn put_grant(v: &mut Vec<u8>, g: &Grant) {
    v.extend_from_slice(&g.token);
    v.extend_from_slice(&g.id);
    v.extend_from_slice(&g.port.to_be_bytes());
}

pub fn read_grant(b: &mut &[u8]) -> Option<Grant> {
    Some(Grant {
        token: take(b)?,
        id: take(b)?,
        port: u16::from_be_bytes(take(b)?),
    })
}

impl Hello {
    pub fn write(&self) -> Vec<u8> {
        let mut v = head(HELLO);
        v.push(VERSION);
        v.extend_from_slice(&self.nonce);
        v.extend_from_slice(&self.cookie);
        let none = Grant {
            token: [0; 16],
            id: [0; 8],
            port: 0,
        };
        put_grant(&mut v, self.resume.as_ref().unwrap_or(&none));
        v.resize(HELLO_LEN, 0);
        v
    }

    /// Err: a version this relay does not speak.
    pub fn read(whole_len: usize, mut b: &[u8]) -> Option<Result<Hello, u8>> {
        if whole_len < HELLO_LEN {
            return None;
        }
        let [version] = take(&mut b)?;
        if version != VERSION {
            return Some(Err(version));
        }
        let (nonce, cookie) = (take(&mut b)?, take(&mut b)?);
        let g = read_grant(&mut b)?;
        Some(Ok(Hello {
            nonce,
            cookie,
            resume: (g.port != 0).then_some(g),
        }))
    }
}

pub fn opened(g: &Grant) -> Vec<u8> {
    let mut v = head(OPENED);
    put_grant(&mut v, g);
    v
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
        let g = Grant {
            token: [7; 16],
            id: [3; 8],
            port: 27100,
        };
        for resume in [None, Some(g)] {
            let h = Hello {
                nonce: [1; 8],
                cookie: [2; 16],
                resume,
            };
            let w = h.write();
            assert_eq!(w.len(), HELLO_LEN);
            assert!(opened(&g).len() <= w.len());
            assert_eq!(Hello::read(w.len(), kind(&w).unwrap().1), Some(Ok(h)));
            assert_eq!(Hello::read(30, &w[3..30]), None);
        }
        for a in ["1.2.3.4:5", "[2001:db8::1]:65535"] {
            let a: SocketAddr = a.parse().unwrap();
            let mut v = Vec::new();
            put_addr(&mut v, a);
            assert_eq!(read_addr(&mut &v[..]), Some(a));
        }
    }
}
