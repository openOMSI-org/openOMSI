//! `OPENOMSI-K7M4P2`: the short code of a hosted session, and `OPENOMSI-K7M4` of one hosted in
//! streamer mode. A service (`services/tunnels`) keeps which session it stands for, and no address.

use crate::{DEFAULT_PORT, PROTOCOL, SessionCode, session_hex, tunnel::ask_service};
use serde::Deserialize;
use std::net::Ipv4Addr;

pub const PREFIX: &str = "OPENOMSI-";
/// In streamer mode; the code of any other session leads to its host's address in the end, and
/// is too long to be found by trying.
const HIDDEN: usize = 4;
const OPEN: usize = 6;
/// What the service draws from (`services/tunnels/codes.js`).
const ALPHABET: &str = "CDFHJKMNPQRTVWXY23456789";

/// The code in `text`, prefix and all, as the service knows it (`K7M4`).
fn parse(text: &str) -> Option<String> {
    let t = text.trim().to_ascii_uppercase();
    let code = t.strip_prefix(PREFIX)?.trim();
    // (a digit and a letter, as every code has: `openomsi-test` is a computer's name)
    (matches!(code.len(), HIDDEN | OPEN)
        && code.bytes().all(|b| b.is_ascii_alphanumeric())
        && code.bytes().any(|b| b.is_ascii_digit())
        && code.bytes().any(|b| b.is_ascii_alphabetic()))
    .then(|| code.to_string())
}

pub fn is_short_code(text: &str) -> bool {
    parse(text).is_some()
}

/// A code typed without its prefix (`k7m4`) with it; any other text as it is.
pub fn completed(text: &str) -> String {
    let code = text.trim().to_ascii_uppercase();
    let whole = format!("{PREFIX}{code}");
    // (not the name of a computer, `pc01`)
    if is_short_code(&whole) && code.chars().all(|c| ALPHABET.contains(c)) {
        whole
    } else {
        text.trim().to_string()
    }
}

/// The session code (`OMSI-…`) that the short code `text` stands for. Its address is this
/// computer's for a host that hides its own, else `0.0.0.0`: the rendezvous tells it.
pub fn resolve(text: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Found {
        session: String,
        protocol: u8,
    }
    let code = parse(text).ok_or("this is not a short code")?;
    let body = serde_json::json!({ "code": code }).to_string();
    let answer = ask_service("/v1/code/find", &body).map_err(|e| {
        match *e {
            ureq::Error::Status(404, _) => {
                "No game has this code now. Check it, or wait until the host's game shows a new one."
            }
            ureq::Error::Status(429, _) => "Too many wrong codes. Try again in ten minutes.",
            _ => "The code could not be looked up. Check your internet connection and try again.",
        }
        .to_string()
    })?;
    let found: Found = serde_json::from_reader(answer.into_reader())
        .map_err(|e| format!("the code service's answer: {e}"))?;
    let session = crate::parse_session_hex(&found.session).ok_or("the code names no session")?;
    Ok(session_code(&code, found.protocol, session).encode())
}

fn session_code(short: &str, protocol: u8, session: u64) -> SessionCode {
    let ip = if short.len() == HIDDEN {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    SessionCode::single(protocol, ip, DEFAULT_PORT, session)
}

/// A short code this host holds, and the key that proves it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Held {
    code: String,
    key: String,
}

impl Held {
    /// A code for `session`, or `own` for longer (a new one when the service forgot it).
    pub fn hold(session: u64, hidden: bool, own: Option<&Held>) -> Result<Held, String> {
        let body = serde_json::json!({
            "session": session_hex(session),
            "protocol": PROTOCOL,
            "open": !hidden,
            "code": own.map(|o| &o.code),
            "key": own.map(|o| &o.key),
        });
        let answer = ask_service("/v1/code/hold", &body.to_string()).map_err(|e| match *e {
            ureq::Error::Status(status, _) => format!("the service answered HTTP {status}"),
            ureq::Error::Transport(t) => format!("no service ({})", t.kind()),
        })?;
        serde_json::from_reader::<_, Held>(answer.into_reader())
            .ok()
            .filter(|held| is_short_code(&held.text()))
            .ok_or_else(|| "the service's answer is not a code".into())
    }

    pub fn text(&self) -> String {
        format!("{PREFIX}{}", self.code)
    }

    /// The session ended: nobody finds it by this code any more.
    pub fn give_back(&self) {
        let body = serde_json::json!({ "code": self.code, "key": self.key }).to_string();
        let _ = ask_service("/v1/code/drop", &body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_code_is_read_as_viewers_type_it() {
        for t in ["OPENOMSI-K7M4", " openomsi-k7m4 ", "OpenOMSI-K7m4"] {
            assert_eq!(parse(t).as_deref(), Some("K7M4"), "{t}");
        }
        for t in [
            "K7M4",
            "openomsi",
            "openomsi-test",
            "openomsi-2024",
            "openomsi-k7m",
            "openomsi-k7m44",
            "openomsi-k7m4p22",
            "openomsi-k7.4",
            "OMSI-K7M4",
        ] {
            assert_eq!(parse(t), None, "{t}");
        }
        assert_eq!(parse("openomsi-k7m4p2").as_deref(), Some("K7M4P2"));
        assert_eq!(completed(" k7m4 "), "OPENOMSI-K7M4");
        assert_eq!(completed("k7m4p2"), "OPENOMSI-K7M4P2");
        for t in [
            "27015",
            "test",
            "pc01",
            "host12",
            "192.168.1.20",
            "OPENOMSI-K7M4",
            "",
        ] {
            assert_eq!(completed(t), t);
        }
    }

    #[test]
    fn only_an_open_session_is_looked_for_at_the_rendezvous() {
        let read = |short| SessionCode::decode(&session_code(short, 20, 7).encode()).unwrap();
        assert!(read("K7M4").hides_address());
        let open = read("K7M4P2");
        assert!(!open.hides_address() && open.addrs().is_empty());
        assert_eq!(open.session, 7);
    }

    #[test]
    fn a_short_code_is_neither_a_long_one_nor_the_official_server() {
        assert!(!crate::looks_like_code("OPENOMSI-K7M4"));
        assert!(!crate::official::is_alias("OPENOMSI-K7M4"));
        assert!(crate::ws::ws_url("OPENOMSI-K7M4").is_none());
        assert!(crate::describe_join("openomsi-k7m4").is_ok());
    }
}
