//! The short code of a hosted session (`omsi_net::short_code`): asked for at once, or in streamer
//! mode when the tunnel works, held while the session runs, given back with it.

use crate::gateway::{internet_ready, own_path, path_ended, tunnel_url};
use omsi_net::{LanSession, Role, short_code::Held};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const HOLD_EVERY: Duration = Duration::from_secs(5 * 60);
const AGAIN: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ShortCode {
    #[default]
    None,
    Held(Held),
    /// The service does not answer: the long code is given.
    Failed,
}

/// The code others join this host's session with; in streamer mode once there is a short one.
pub fn join_code(lan: &LanSession) -> Option<String> {
    let long = lan.code()?.encode();
    code_of(&crate::gateway::short_code(), long, lan.hidden)
}

/// The long code beside the short one: a game older than the short codes joins with nothing else.
/// Not in streamer mode, where the launcher may be on the stream.
pub(crate) fn long_code(lan: &LanSession) -> Option<String> {
    let long = lan.code().filter(|_| !lan.hidden)?.encode();
    matches!(crate::gateway::short_code(), ShortCode::Held(_)).then_some(long)
}

fn code_of(short: &ShortCode, long: String, hidden: bool) -> Option<String> {
    match short {
        ShortCode::Held(held) => Some(held.text()),
        ShortCode::None if hidden => None,
        _ => Some(long),
    }
}

/// The code that may be shown to everybody: a stream's viewers can join with it, and it tells
/// nobody where the host is.
pub fn public_code(lan: &LanSession) -> Option<String> {
    match crate::gateway::short_code() {
        ShortCode::Held(held) if lan.role == Role::Host && lan.hidden && internet_ready() => {
            Some(held.text())
        }
        _ => None,
    }
}

pub(crate) fn keep(lan: &LanSession) {
    // (without the rendezvous nobody could be led to the host by a short code)
    if omsi_cfg::flags::OMSI_NO_BRIDGE.is_set() {
        return;
    }
    let Some(ended) = path_ended() else {
        return;
    };
    let (session, hidden) = (lan.session, lan.hidden);
    let _ = std::thread::Builder::new()
        .name("short code".into())
        .spawn(move || {
            let mut next = Instant::now();
            while !ended.load(Ordering::Relaxed) {
                if Instant::now() >= next && (!hidden || tunnel_url().is_some()) {
                    next = Instant::now() + renew(session, hidden, &ended);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
}

/// Hold the code (for longer), and say when to do it again.
fn renew(session: u64, hidden: bool, ended: &Arc<AtomicBool>) -> Duration {
    let own = match crate::gateway::short_code() {
        ShortCode::Held(held) => Some(held),
        _ => None,
    };
    match Held::hold(session, hidden, own.as_ref()) {
        Ok(held) => {
            let kept = own_path(ended, |path| path.short = ShortCode::Held(held.clone()));
            if kept.is_none() {
                held.give_back();
            }
            HOLD_EVERY
        }
        Err(e) => {
            log::warn!("LAN: no short code: {e}");
            if own.is_none() {
                own_path(ended, |path| path.short = ShortCode::Failed);
            }
            AGAIN
        }
    }
}

static GIVING_BACK: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// In a thread of its own: the game does not stand still when the player changes rooms.
pub(crate) fn give_back(held: Held) {
    let thread = std::thread::Builder::new()
        .name("short code".into())
        .spawn(move || held.give_back());
    if let (Ok(thread), Ok(mut last)) = (thread, GIVING_BACK.lock()) {
        *last = Some(thread);
    }
}

/// At the end of the game, which would cut the thread off.
pub fn wait_given_back() {
    let last = GIVING_BACK.lock().ok().and_then(|mut last| last.take());
    if let Some(thread) = last {
        let _ = thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_net::{SessionCode, WorldInfo};

    #[test]
    fn a_streamer_s_session_tells_no_address() {
        let host = LanSession::host_hidden(0, "host", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap();
        assert!(code.hides_address());
        assert_eq!(SessionCode::decode(&code.encode()).unwrap(), code);
        // (nothing to give before the service has answered)
        assert_eq!(join_code(&host), None);
        assert_eq!(public_code(&host), None);
        assert_eq!(long_code(&host), None);
        let hud = crate::game::hud_lines(&host, &|t| t.to_string()).join("\n");
        assert!(!hud.contains("OMSI-"), "{hud}");

        let open = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        assert_eq!(join_code(&open), open.code().map(|c| c.encode()));
        assert_eq!(public_code(&open), None);
    }

    #[test]
    fn the_long_code_is_given_only_when_there_is_no_short_one() {
        let held: Held = serde_json::from_str(r#"{"code":"K7M4","key":"k"}"#).unwrap();
        let long = || "OMSI-LONG".to_string();
        let given = |short: &ShortCode, hidden| code_of(short, long(), hidden);
        assert_eq!(given(&ShortCode::None, true), None);
        assert_eq!(given(&ShortCode::None, false), Some(long()));
        assert_eq!(given(&ShortCode::Failed, true), Some(long()));
        for hidden in [true, false] {
            let given = given(&ShortCode::Held(held.clone()), hidden);
            assert_eq!(given.as_deref(), Some("OPENOMSI-K7M4"));
        }
    }
}
