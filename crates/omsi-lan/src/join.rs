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

/// How long a joining game keeps looking for the host's tunnel when it has posted none yet:
/// as long as the host may take from cloudflared's start to its first post (it checks the
/// tunnel from outside before it posts it).
const TUNNEL_MISSING_WAIT: Duration = omsi_net::tunnel::timing::FIRST_POST_WITHIN;
/// How long it waits for the replacement of a tunnel that does not answer: as long as the
/// host may take to notice it, start another and post it.
const TUNNEL_REPLACED_WAIT: Duration = omsi_net::tunnel::timing::RECOVERED_WITHIN;

/// Joining game: in through the host's tunnel. `lookup` gives the host's newest signed post
/// (`omsi_net::bridge::lookup_tunnel`), `connect` joins through an address. An address that
/// did not answer is not tried again; while there is none or only a dead one, the relay is
/// asked again with a growing pause, within the host's own windows (`tunnel::timing`).
/// `pause` waits (the game keeps its UDP session going meanwhile; a test counts) and says
/// whether to go on: false once the host answered another way. The error of the last try,
/// or why there was nothing to try.
pub(crate) fn through_tunnel<T>(
    mut lookup: impl FnMut() -> Option<String>,
    mut connect: impl FnMut(&str) -> Result<T, String>,
    mut pause: impl FnMut(Duration) -> bool,
) -> Result<T, String> {
    let mut dead: Vec<String> = Vec::new();
    let mut spent = Duration::ZERO;
    let mut wait = Duration::from_secs(2);
    let mut last = String::from("the host has posted no tunnel");
    loop {
        let t = Instant::now();
        let found = lookup();
        spent += t.elapsed();
        match found {
            Some(url) if !dead.contains(&url) => {
                log::info!("LAN: through the host's tunnel {url}");
                let t = Instant::now();
                let r = connect(&url);
                spent += t.elapsed();
                match r {
                    Ok(v) => return Ok(v),
                    Err(e) => {
                        log::warn!("LAN: the tunnel {url} did not answer: {e}");
                        last = format!("the host's tunnel did not answer: {e}");
                        dead.push(url);
                    }
                }
            }
            Some(_) => {}
            None if dead.is_empty() && spent >= TUNNEL_MISSING_WAIT => return Err(last),
            None => {}
        }
        if spent >= TUNNEL_REPLACED_WAIT {
            return Err(last);
        }
        log::info!(
            "LAN: waiting {:.0} s for the host's tunnel{}",
            wait.as_secs_f32(),
            if dead.is_empty() {
                ""
            } else {
                " to be replaced"
            }
        );
        if !pause(wait) {
            return Err("the host answered another way".into());
        }
        spent += wait;
        wait = (wait * 2).min(Duration::from_secs(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
    use std::sync::atomic::Ordering;

    #[test]
    fn a_joining_game_waits_as_long_as_the_host_may_take() {
        use omsi_net::tunnel::timing::*;
        // (a host checks its new tunnel for up to VERIFY_WINDOW after up to CONNECT_TIMEOUT
        // before it posts it; a joining game that gave up sooner missed it)
        assert!(TUNNEL_MISSING_WAIT >= CONNECT_TIMEOUT + VERIFY_WINDOW);
        assert!(TUNNEL_REPLACED_WAIT >= TUNNEL_MISSING_WAIT + BACKOFF_BASE);
        assert!(
            TUNNEL_REPLACED_WAIT >= PROBE_EVERY + REPROBE_AFTER_FAILURE * (FAILS_TO_RESTART - 1)
        );
        // a replacement posted late in the host's window is still found
        let found_after = FIRST_POST_WITHIN - Duration::from_secs(5);
        let slept = std::cell::Cell::new(Duration::ZERO);
        let mut tried = Vec::new();
        let r = through_tunnel(
            || {
                Some(
                    if slept.get() >= found_after {
                        "https://new.trycloudflare.com"
                    } else {
                        "https://old.trycloudflare.com"
                    }
                    .to_string(),
                )
            },
            |u| {
                tried.push(u.to_string());
                if u.contains("old") {
                    Err("HTTP 530".into())
                } else {
                    Ok(())
                }
            },
            |d| {
                slept.set(slept.get() + d);
                true
            },
        );
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(tried.len(), 2);
    }

    #[test]
    fn the_wait_for_a_tunnel_ends_when_the_host_answers_another_way() {
        let mut pauses = 0;
        let r: Result<(), String> = through_tunnel(
            || None,
            |_| unreachable!(),
            |_| {
                pauses += 1;
                pauses < 2
            },
        );
        assert_eq!(pauses, 2);
        assert!(r.unwrap_err().contains("another way"));
    }

    #[test]
    fn a_dead_tunnel_is_not_retried_and_its_replacement_is_taken() {
        // the relay: the old address twice (the host is still replacing it), then the new
        let mut posts = vec![
            Some("https://b.trycloudflare.com"),
            Some("https://a.trycloudflare.com"),
            Some("https://a.trycloudflare.com"),
        ];
        let mut tried = Vec::new();
        let mut slept = Duration::ZERO;
        let r = through_tunnel(
            || posts.pop().flatten().map(String::from),
            |u| {
                tried.push(u.to_string());
                if u.starts_with("https://a.") {
                    Err("HTTP 530".into())
                } else {
                    Ok(u.to_string())
                }
            },
            |d| {
                slept += d;
                true
            },
        );
        assert_eq!(r.as_deref(), Ok("https://b.trycloudflare.com"));
        assert_eq!(
            tried,
            ["https://a.trycloudflare.com", "https://b.trycloudflare.com"]
        );
        assert!(slept <= Duration::from_secs(10), "{slept:?}");
    }

    #[test]
    fn a_missing_tunnel_is_waited_for_a_while_only() {
        let mut asked = 0;
        let mut slept = Duration::ZERO;
        let r: Result<(), String> = through_tunnel(
            || {
                asked += 1;
                None
            },
            |_| unreachable!(),
            |d| {
                slept += d;
                true
            },
        );
        assert!(r.is_err());
        assert!(
            slept >= TUNNEL_MISSING_WAIT && slept < TUNNEL_REPLACED_WAIT,
            "{slept:?}"
        );
        // (not a relay storm: a lookup every 8 s at most once it has waited a little)
        assert!(
            asked <= 3 + TUNNEL_MISSING_WAIT.as_secs() as usize / 8,
            "{asked} lookups"
        );
        // (posted late: taken)
        let mut n = 0;
        let r = through_tunnel(
            || {
                n += 1;
                (n == 3).then(|| "https://late.trycloudflare.com".to_string())
            },
            |u| Ok(u.to_string()),
            |_| true,
        );
        assert_eq!(r.as_deref(), Ok("https://late.trycloudflare.com"));
    }

    #[test]
    fn a_tunnel_never_replaced_ends_within_the_deadline() {
        let mut tried = 0;
        let mut slept = Duration::ZERO;
        let r: Result<(), String> = through_tunnel(
            || Some("https://a.trycloudflare.com".into()),
            |_| {
                tried += 1;
                Err("HTTP 502".into())
            },
            |d| {
                slept += d;
                true
            },
        );
        assert_eq!(tried, 1, "a dead address is tried once");
        assert!(r.unwrap_err().contains("HTTP 502"));
        assert!(
            slept >= TUNNEL_REPLACED_WAIT && slept <= TUNNEL_REPLACED_WAIT + Duration::from_secs(8)
        );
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
                    format!("REJECT|{}|server full", omsi_net::PROTOCOL).as_bytes(),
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
