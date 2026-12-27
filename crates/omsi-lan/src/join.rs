//! Initial join and the Auto selector's already-discovered WebSocket fallback.

use omsi_net::{LanSession, Pose, WorldInfo};
use std::time::{Duration, Instant};

fn wait_for_welcome(session: &mut LanSession, planned: &Pose, wait: Duration) {
    let started = Instant::now();
    while started.elapsed() < wait && !session.connected && session.rejected.is_none() {
        session.tick(0.02, planned);
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// How long the addresses of `target` are waited for: a code that hides its host's leads to
/// the tunnel at once, but for a game on this computer.
pub(crate) fn answer_wait(target: &str, wait: Duration) -> Duration {
    let hidden = omsi_net::SessionCode::decode(target).is_ok_and(|code| code.hides_address());
    if hidden { Duration::from_secs(1) } else { wait }
}

/// An explicit UDP selection passes no fallback. Never switch transport after a
/// welcome or a server rejection, and never rediscover a gateway during this join.
pub(crate) fn connect(
    target: &str,
    direct: &str,
    fallback: Option<&str>,
    name: &str,
    world: WorldInfo,
    planned: &Pose,
    wait: Duration,
) -> Result<LanSession, String> {
    let initial =
        LanSession::join(direct, name, world.clone(), Duration::from_secs(3)).map(|mut session| {
            wait_for_welcome(&mut session, planned, wait);
            session
        });
    let needs_fallback = match &initial {
        Ok(session) => {
            !session.connected && session.welcome.is_none() && session.turned_away.is_none()
        }
        Err(_) => true,
    };
    let Some(gateway) =
        fallback.filter(|_| needs_fallback && omsi_net::ws::ws_url(target).is_none())
    else {
        return initial;
    };
    let Some(url) = omsi_net::ws::ws_url(gateway) else {
        log::warn!("LAN: invalid WebSocket fallback gateway '{gateway}'");
        return initial;
    };
    log::info!("LAN: UDP did not answer; trying the discovered gateway {gateway}");
    match crate::gateway::ws_join_target(&url)
        .and_then(|local| LanSession::join(&local, name, world, Duration::from_secs(3)))
    {
        Ok(mut session) => {
            wait_for_welcome(&mut session, planned, wait);
            Ok(session)
        }
        Err(error) => {
            log::warn!("LAN: the discovered gateway {gateway} did not answer: {error}");
            initial
        }
    }
}

/// Leave enough time for the host's supported publication/recovery windows and one relay
/// lookup, including its timeout. Without a signed end-of-session signal an absent or
/// stale announcement cannot distinguish a dead session from a recovering live one.
const DISCOVERY_SLACK: Duration = omsi_net::tunnel::timing::LOOKUP_TIMEOUT
    .saturating_add(omsi_net::tunnel::timing::LOOKUP_EVERY_MAX);
const TUNNEL_MISSING_WAIT: Duration =
    omsi_net::tunnel::timing::FIRST_POST_WITHIN.saturating_add(DISCOVERY_SLACK);
const TUNNEL_REPLACED_WAIT: Duration =
    omsi_net::tunnel::timing::RECOVERED_WITHIN.saturating_add(DISCOVERY_SLACK);
/// Quick tries of one address: a failure may be this side's network for a moment, not the
/// tunnel. After those it is only tried once every `ADDRESS_REST`, in case it recovers while
/// the host (which still sees it work) has no reason to replace it.
const ADDRESS_TRIES: u32 = 4;
const ADDRESS_REST: Duration = Duration::from_secs(20);
/// The pause before an address that failed is tried again: doubled per failure, capped.
const ADDRESS_COOLDOWN: Duration = Duration::from_secs(3);
const ADDRESS_COOLDOWN_MAX: Duration = Duration::from_secs(30);
/// The first pause between lookups on the relay (doubled up to `timing::LOOKUP_EVERY_MAX`).
const LOOKUP_FIRST: Duration = Duration::from_secs(2);

/// An address the host posted, newest first, and how it fared.
struct Address {
    url: String,
    failures: u32,
    /// When it may be tried again (time spent looking).
    retry_at: Duration,
}

fn cooldown(failures: u32) -> Duration {
    if failures >= ADDRESS_TRIES {
        return ADDRESS_REST;
    }
    ADDRESS_COOLDOWN
        .saturating_mul(1 << failures.saturating_sub(1).min(8))
        .min(ADDRESS_COOLDOWN_MAX)
}

/// A session at `addr` (a host on openOMSI's relay) when it answers over UDP within 4 s;
/// `session`: the code's, when there is one.
pub(crate) fn over_udp(
    addr: &str,
    name: &str,
    world: omsi_net::WorldInfo,
    planned: &omsi_net::Pose,
    session: Option<u64>,
) -> Option<omsi_net::LanSession> {
    let wait = Duration::from_secs(4);
    let mut s = omsi_net::LanSession::join(addr, name, world, wait).ok()?;
    if let Some(session) = session {
        s = s.of_session(session);
    }
    let started = Instant::now();
    while started.elapsed() < wait && s.welcome.is_none() && s.rejected.is_none() {
        s.tick(0.02, planned);
        std::thread::sleep(Duration::from_millis(20));
    }
    (s.welcome.is_some() || s.rejected.is_some()).then_some(s)
}

/// Joining game: in through the host's tunnel. `lookup` gives the host's newest signed post
/// (`omsi_net::bridge::lookup_tunnel`), `connect` joins through an address.
///
/// An address that fails is tried again after a cooldown that doubles (3 s, 6 s, 12 s), then
/// every `ADDRESS_REST`: a moment without network here does not rule out a tunnel that works,
/// and a few handshakes a minute at most go to Cloudflare. Meanwhile the relay is asked again (every 2 s at first, then every 8 s) and a newer
/// address goes first.
///
/// `pause` waits (the game keeps its UDP session going meanwhile; a test counts) and says
/// whether to go on: false once the host answered another way. A zero wait polls without
/// sleeping, including before each network operation. The error of the last try, or why
/// there was nothing to try.
pub(crate) fn through_tunnel<T>(
    lookup: impl FnMut() -> Option<String>,
    connect: impl FnMut(&str) -> Result<T, String>,
    pause: impl FnMut(Duration) -> bool,
) -> Result<T, String> {
    let started = Instant::now();
    through_tunnel_with_clock(lookup, connect, pause, || started.elapsed())
}

fn discovery_deadline(known: &[Address]) -> Duration {
    if known.is_empty() {
        TUNNEL_MISSING_WAIT
    } else {
        TUNNEL_REPLACED_WAIT
    }
}

fn through_tunnel_with_clock<T>(
    mut lookup: impl FnMut() -> Option<String>,
    mut connect: impl FnMut(&str) -> Result<T, String>,
    mut pause: impl FnMut(Duration) -> bool,
    now: impl Fn() -> Duration,
) -> Result<T, String> {
    let mut known: Vec<Address> = Vec::new();
    let mut next_lookup = Duration::ZERO;
    let mut lookup_wait = LOOKUP_FIRST;
    let mut last = String::from("the host has posted no tunnel");
    loop {
        // Poll UDP even when a cached address is ready on every pass.
        if !pause(Duration::ZERO) {
            return Err("the host answered another way".into());
        }
        let spent = now();
        let deadline = discovery_deadline(&known);
        if spent >= deadline {
            return Err(last);
        }
        if spent >= next_lookup {
            let found = lookup();
            let spent = now();
            if spent >= deadline {
                return Err(last);
            }
            next_lookup = spent + lookup_wait;
            lookup_wait = (lookup_wait * 2).min(omsi_net::tunnel::timing::LOOKUP_EVERY_MAX);
            if let Some(url) = found {
                // (the newest first: a replacement goes before the address it replaced)
                match known.iter().position(|a| a.url == url) {
                    Some(0) => {}
                    Some(i) => {
                        let a = known.remove(i);
                        known.insert(0, a);
                    }
                    None => known.insert(
                        0,
                        Address {
                            url,
                            failures: 0,
                            retry_at: Duration::ZERO,
                        },
                    ),
                }
            }
        }
        // Lookup may have taken a while; tick UDP again before starting a connection.
        if !pause(Duration::ZERO) {
            return Err("the host answered another way".into());
        }
        let spent = now();
        let deadline = discovery_deadline(&known);
        if spent >= deadline {
            return Err(last);
        }
        if let Some(a) = known.iter_mut().find(|a| a.retry_at <= spent) {
            log::info!("LAN: through the host's tunnel {}", a.url);
            let r = connect(&a.url);
            let spent = now();
            match r {
                Ok(v) => return Ok(v),
                Err(e) => {
                    a.failures += 1;
                    a.retry_at = spent + cooldown(a.failures);
                    log::warn!(
                        "LAN: the tunnel {} did not answer (try {}): {e}",
                        a.url,
                        a.failures
                    );
                    last = format!("the host's tunnel did not answer: {e}");
                }
            }
            continue;
        }
        // (until the next lookup, or the next address that may be tried again)
        let mut until = next_lookup.min(deadline);
        for a in &known {
            until = until.min(a.retry_at);
        }
        let wait = until
            .saturating_sub(spent)
            .max(Duration::from_millis(500))
            .min(deadline.saturating_sub(spent));
        log::debug!(
            "LAN: waiting {:.1} s for the host's tunnel",
            wait.as_secs_f32()
        );
        if !pause(wait) {
            return Err("the host answered another way".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
    use std::sync::atomic::Ordering;

    /// `through_tunnel` on a fake clock (the pauses): the relay's answer and each try's
    /// result as functions of the time spent; what was tried, when, and the lookups.
    struct Scripted {
        now: std::cell::Cell<Duration>,
        lookups: std::cell::Cell<usize>,
        tries: std::cell::RefCell<Vec<(String, Duration)>>,
    }

    impl Scripted {
        fn new() -> Scripted {
            Scripted {
                now: Default::default(),
                lookups: Default::default(),
                tries: Default::default(),
            }
        }

        fn run(
            &self,
            post: impl Fn(Duration) -> Option<&'static str>,
            answers: impl Fn(&str, Duration, usize) -> bool,
        ) -> Result<String, String> {
            through_tunnel_with_clock(
                || {
                    self.lookups.set(self.lookups.get() + 1);
                    post(self.now.get()).map(String::from)
                },
                |url| {
                    let n = self.tries.borrow().iter().filter(|(u, _)| u == url).count();
                    self.tries
                        .borrow_mut()
                        .push((url.to_string(), self.now.get()));
                    if answers(url, self.now.get(), n) {
                        Ok(url.to_string())
                    } else {
                        Err("connection reset".into())
                    }
                },
                |d| {
                    self.now.set(self.now.get() + d);
                    true
                },
                || self.now.get(),
            )
        }

        fn tries_of(&self, url: &str) -> Vec<Duration> {
            let t = self.tries.borrow();
            t.iter()
                .filter(|(u, _)| u == url)
                .map(|(_, at)| *at)
                .collect()
        }
    }

    /// `a >= b`, allowing a small tolerance for the scripted timing assertions.
    fn at_least(a: Duration, b: Duration) -> bool {
        a + Duration::from_millis(50) >= b
    }

    const A: &str = "https://first-words.trycloudflare.com";
    const B: &str = "https://second-words.trycloudflare.com";

    #[test]
    fn a_brief_failure_here_does_not_rule_out_a_working_tunnel() {
        // this side's network drops the first two tries; the tunnel itself is fine
        let s = Scripted::new();
        let r = s.run(|_| Some(A), |_, _, n| n >= 2);
        assert_eq!(r.as_deref(), Ok(A));
        let at = s.tries_of(A);
        assert_eq!(at.len(), 3, "tried again, not blacklisted");
        // (a growing pause between the tries: 3 s, then 6 s)
        assert!(at_least(at[1] - at[0], Duration::from_secs(3)));
        assert!(at_least(at[2] - at[1], Duration::from_secs(6)));
        assert!(at[2] < Duration::from_secs(15));
    }

    #[test]
    fn a_failing_address_is_tried_a_bounded_number_of_times_then_rests() {
        // the host never replaces a dead tunnel: few tries, few lookups, then the deadline
        let s = Scripted::new();
        let r = s.run(|_| Some(A), |_, _, _| false);
        assert!(r.unwrap_err().contains("did not answer"));
        // (Cloudflare: 4 quick tries, 3 s, 6 s and 12 s apart, then every `ADDRESS_REST`)
        let at = s.tries_of(A);
        let quick = ADDRESS_TRIES as usize;
        let most = quick + (TUNNEL_REPLACED_WAIT.as_secs() / ADDRESS_REST.as_secs()) as usize;
        assert!(at.len() > quick && at.len() <= most, "{} tries", at.len());
        for (i, w) in at.windows(2).enumerate() {
            let pause = if i + 1 < quick {
                cooldown(i as u32 + 1)
            } else {
                ADDRESS_REST
            };
            assert!(at_least(w[1] - w[0], pause), "try {i}: {:?}", w[1] - w[0]);
        }
        let gave_up = s.now.get();
        assert!(at_least(gave_up, TUNNEL_REPLACED_WAIT));
        assert!(gave_up < TUNNEL_REPLACED_WAIT + Duration::from_secs(10));
        // (the relay: every 8 s once the first pauses doubled up; not a request storm)
        let most = 4 + TUNNEL_REPLACED_WAIT.as_secs() as usize / 8;
        assert!(s.lookups.get() <= most, "{} lookups", s.lookups.get());
    }

    #[test]
    fn an_address_that_stopped_answering_for_a_while_is_taken_once_it_recovers() {
        // A drops out for 40 s (longer than the quick tries); the host, whose checks still
        // pass, keeps it; once A answers again the joining game gets in
        let s = Scripted::new();
        let r = s.run(|_| Some(A), |_, t, _| t >= Duration::from_secs(40));
        assert_eq!(r.as_deref(), Ok(A));
        assert!(s.now.get() <= Duration::from_secs(40) + ADDRESS_REST);
    }

    #[test]
    fn a_replacement_is_taken_while_the_old_address_cools_down() {
        // A is dead; the host posts B after 40 s; B goes first as soon as it is seen
        let s = Scripted::new();
        let r = s.run(
            |t| Some(if t >= Duration::from_secs(40) { B } else { A }),
            |url, _, _| url == B,
        );
        assert_eq!(r.as_deref(), Ok(B));
        let b = s.tries_of(B);
        assert_eq!(b.len(), 1);
        assert!(b[0] < Duration::from_secs(40) + omsi_net::tunnel::timing::LOOKUP_EVERY_MAX);
        assert!(s.tries_of(A).len() <= ADDRESS_TRIES as usize + 1);
    }

    #[test]
    fn an_address_that_failed_recovers_when_the_replacement_does_not_answer() {
        // A failed once (a moment without network); B, posted a moment later, does not
        // answer; A works again: it is not given up for good
        let s = Scripted::new();
        let r = s.run(
            |t| Some(if t >= Duration::from_secs(1) { B } else { A }),
            |url, _, n| url == A && n >= 1,
        );
        assert_eq!(r.as_deref(), Ok(A));
        assert!(!s.tries_of(B).is_empty());
        assert_eq!(s.tries_of(A).len(), 2);
    }

    #[test]
    fn delayed_first_publication_and_recovery_are_still_found() {
        use omsi_net::tunnel::timing::{FIRST_POST_WITHIN, RECOVERED_WITHIN};

        let s = Scripted::new();
        let r = s.run(|t| (t >= FIRST_POST_WITHIN).then_some(A), |_, _, _| true);
        assert_eq!(r.as_deref(), Ok(A));

        let s = Scripted::new();
        let r = s.run(
            |t| Some(if t >= RECOVERED_WITHIN { B } else { A }),
            |url, _, _| url == B,
        );
        assert_eq!(r.as_deref(), Ok(B));

        // An abandoned session still has a finite deadline; direct UDP may
        // interrupt discovery earlier (covered by the cancellation tests).
        let s = Scripted::new();
        assert!(s.run(|_| None, |_, _, _| true).is_err());
        assert_eq!(s.now.get(), TUNNEL_MISSING_WAIT);
        let s = Scripted::new();
        assert!(s.run(|_| Some(A), |_, _, _| false).is_err());
        assert_eq!(s.now.get(), TUNNEL_REPLACED_WAIT);
    }

    #[test]
    fn the_wait_for_a_tunnel_ends_when_the_host_answers_another_way() {
        let mut pauses = 0;
        let r: Result<(), String> = through_tunnel(
            || None,
            |_| unreachable!(),
            |wait| {
                if !wait.is_zero() {
                    pauses += 1;
                }
                pauses < 2
            },
        );
        assert_eq!(pauses, 2);
        assert!(r.unwrap_err().contains("another way"));
    }

    #[test]
    fn slow_retries_cannot_run_past_the_deadline_with_addresses_ready() {
        use std::cell::Cell;

        let now = Cell::new(Duration::ZERO);
        let lookups = Cell::new(0);
        let attempts = Cell::new(0);
        let delay = omsi_net::tunnel::timing::LOOKUP_EVERY_MAX + Duration::from_secs(1);
        let r: Result<(), String> = through_tunnel_with_clock(
            || {
                assert!(now.get() < TUNNEL_REPLACED_WAIT, "late lookup");
                let n = lookups.get();
                lookups.set(n + 1);
                now.set(now.get() + Duration::from_secs(1));
                // Several replacements, then cycle through the known addresses.
                Some(format!("https://tunnel-{}.trycloudflare.com", n % 16))
            },
            |_| {
                assert!(now.get() < TUNNEL_REPLACED_WAIT, "late connection");
                attempts.set(attempts.get() + 1);
                now.set(now.get() + delay);
                Err("connection reset".into())
            },
            |wait| {
                now.set(now.get() + wait);
                true
            },
            || now.get(),
        );
        assert!(r.unwrap_err().contains("did not answer"));
        assert!(attempts.get() > 1);
        assert!(now.get() >= TUNNEL_REPLACED_WAIT);
        assert!(now.get() < TUNNEL_REPLACED_WAIT + delay + Duration::from_secs(1));
    }

    #[test]
    fn a_lookup_that_exhausts_the_discovery_budget_cannot_start_a_connection() {
        use std::cell::Cell;

        let now = Cell::new(Duration::ZERO);
        let r: Result<(), String> = through_tunnel_with_clock(
            || {
                now.set(TUNNEL_MISSING_WAIT);
                Some(A.into())
            },
            |_| panic!("connection started after the discovery deadline"),
            |_| true,
            || now.get(),
        );
        assert!(r.is_err());
    }

    #[test]
    fn udp_can_interrupt_retries_even_without_a_scheduled_pause() {
        use std::cell::Cell;

        let now = Cell::new(Duration::ZERO);
        let lookups = Cell::new(0);
        let attempts = Cell::new(0);
        let r: Result<(), String> = through_tunnel_with_clock(
            || {
                lookups.set(lookups.get() + 1);
                Some(A.into())
            },
            |_| {
                attempts.set(attempts.get() + 1);
                now.set(now.get() + omsi_net::tunnel::timing::LOOKUP_EVERY_MAX);
                Err("connection reset".into())
            },
            |wait| {
                assert!(wait.is_zero(), "UDP should be polled before waiting");
                attempts.get() == 0
            },
            || now.get(),
        );
        assert_eq!(lookups.get(), 1);
        assert_eq!(attempts.get(), 1);
        assert!(r.unwrap_err().contains("another way"));
    }

    #[test]
    fn udp_answer_during_lookup_prevents_a_tunnel_connection() {
        use std::cell::Cell;

        let answered = Cell::new(false);
        let r: Result<(), String> = through_tunnel_with_clock(
            || {
                answered.set(true);
                Some(A.into())
            },
            |_| panic!("UDP already answered"),
            |_| !answered.get(),
            || Duration::ZERO,
        );
        assert!(r.unwrap_err().contains("another way"));
    }

    #[test]
    fn only_an_unanswered_auto_join_uses_the_discovered_gateway() {
        let world = WorldInfo::default();
        let planned = Pose::default();
        let mut host = LanSession::host(0, "host", world.clone(), false).unwrap();
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, host.local_addr().unwrap().port()));
        let gateway =
            omsi_net::ws::WsGateway::start("127.0.0.1:0".parse().unwrap(), at, Default::default())
                .unwrap();
        let fallback = format!("http://{}", gateway.addr);
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            while matches!(
                stopped.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ) {
                host.tick(0.01, &Pose::default());
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let silent_at = silent.local_addr().unwrap().to_string();

        // Explicit UDP has no fallback even though a working gateway exists.
        let forced = connect(
            &silent_at,
            &silent_at,
            None,
            "forced",
            world.clone(),
            &planned,
            Duration::from_millis(100),
        )
        .unwrap();
        assert!(!forced.connected);
        assert_eq!(gateway.connected.load(Ordering::Relaxed), 0);

        // A web target has already become a local UDP bridge. Even if it is
        // unanswered and a fallback was supplied, never switch gateways.
        let web = connect(
            &fallback,
            &silent_at,
            Some(&fallback),
            "web",
            world.clone(),
            &planned,
            Duration::from_millis(100),
        )
        .unwrap();
        assert!(!web.connected);
        assert_eq!(gateway.connected.load(Ordering::Relaxed), 0);

        // A successful UDP join does not open a WebSocket.
        let direct = connect(
            &at.to_string(),
            &at.to_string(),
            Some(&fallback),
            "direct",
            world.clone(),
            &planned,
            Duration::from_secs(2),
        )
        .unwrap();
        assert!(direct.connected);
        assert_eq!(gateway.connected.load(Ordering::Relaxed), 0);

        // An explicit refusal is final, even when WS could reach another server.
        let refusing = UdpSocket::bind("127.0.0.1:0").unwrap();
        refusing
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let refusing_at = refusing.local_addr().unwrap().to_string();
        let refusal = std::thread::spawn(move || {
            let (_, from) = refusing.recv_from(&mut [0u8; 4096]).unwrap();
            refusing
                .send_to(
                    format!("REJECT|{}|server full", omsi_net::PROTOCOL - 1).as_bytes(),
                    from,
                )
                .unwrap();
        });
        let rejected = connect(
            &refusing_at,
            &refusing_at,
            Some(&fallback),
            "rejected",
            world.clone(),
            &planned,
            Duration::from_secs(2),
        )
        .unwrap();
        refusal.join().unwrap();
        assert_eq!(rejected.turned_away.as_deref(), Some("server full"));
        assert_eq!(gateway.connected.load(Ordering::Relaxed), 0);

        // Use the exact gateway on its arbitrary port, rather than deriving a
        // gateway address from the silent UDP endpoint.
        let fallback_join = connect(
            &silent_at,
            &silent_at,
            Some(&fallback),
            "auto",
            world,
            &planned,
            Duration::from_secs(2),
        )
        .unwrap();
        assert!(fallback_join.connected);
        assert_eq!(gateway.connected.load(Ordering::Relaxed), 1);
        drop(fallback_join);
        crate::gateway::close_public_gateway();
        drop(stop);
        worker.join().unwrap();
    }
}
