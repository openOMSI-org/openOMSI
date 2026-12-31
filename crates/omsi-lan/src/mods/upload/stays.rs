//! A joining player's game says that its bus stays with it (`STAYS`): its author has not allowed
//! it to be passed on, or its player shares nothing. The others get another bus in its place at
//! once, where they waited for one that never came. A server of a version before the request
//! does not know it, and the others wait there as before.

use super::*;
use crate::mods::failure;

/// Said again this long after the last time (a server that was started anew does not know it),
/// and after a time it did not get through.
const AGAIN: Duration = Duration::from_secs(300);
const AFTER_A_FAILURE: Duration = Duration::from_secs(15);

/// What was said last: which bus, in which session, and when to look at it again.
struct Told {
    what: Option<(String, u64)>,
    due: Instant,
    /// Asked every frame: looked at once a second.
    looked: Instant,
}

static TOLD: Mutex<Option<Told>> = Mutex::new(None);

/// `r`: what became of sending our bus. When it was not taken, for a reason the next try most
/// likely finds again, the host is told that nothing comes.
pub(super) fn tell_unless_sent(
    r: &Result<usize, failure::Failure>,
    bus: &str,
    paint: &str,
    host: SocketAddr,
    session: u64,
) {
    let comes = |e: &failure::Failure| e.unreached() || e.host_says(failure::says::WAITS);
    if r.as_ref().is_err_and(|e| !comes(e)) {
        tell(bus, paint, host, session);
    }
}

/// Once a frame while our bus is not sent: the host is told, once its fingerprint is known.
pub(super) fn tell(bus: &str, paint: &str, host: SocketAddr, session: u64) {
    let now = Instant::now();
    let mut guard = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = guard.as_mut() {
        if now.duration_since(t.looked) < Duration::from_secs(1) {
            return;
        }
        t.looked = now;
    }
    let fp = own_fingerprint(bus, paint).0;
    if fp.is_empty() {
        return;
    }
    let what = Some((fp.clone(), session));
    if guard
        .as_ref()
        .is_some_and(|t| t.what == what && now < t.due)
    {
        return;
    }
    *guard = Some(Told {
        what,
        due: now + AGAIN,
        looked: now,
    });
    drop(guard);
    let bus = bus.to_string();
    let _ = std::thread::Builder::new()
        .name("lan-bus-stays".into())
        .spawn(move || match say(host, session, &fp) {
            Ok(()) => log::info!("uploads: the server knows that {bus} is not sent"),
            Err(e) if e.older_host() => {}
            Err(e) => {
                log::info!("uploads: {bus} is not sent, the server could not be told: {e}");
                let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(t) = told.as_mut() {
                    t.due = Instant::now() + AFTER_A_FAILURE;
                }
            }
        });
}

pub(super) fn say(host: SocketAddr, session: u64, fp: &str) -> Result<(), failure::Failure> {
    let (_raw, mut out, mut input) = failure::open(host, session)?;
    writeln!(out, "STAYS {fp}")
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())?;
    failure::reply(&mut input)?;
    let _ = writeln!(out, "BYE").and_then(|_| out.flush());
    Ok(())
}
