use super::*;
use omsi_net::tunnel::timing;
use std::collections::VecDeque;

/// A scripted cloudflared, relay and outside check, on a fake clock.
#[derive(Default)]
struct Fake {
    cancelled: bool,
    /// What each `start` does: Err(why), or Ok with the tunnel it gives.
    starts: VecDeque<Result<FakeTunnel, String>>,
    tunnel: Option<FakeTunnel>,
    /// The same for `start_backup` (refused once they run out), and when it was asked.
    backups: VecDeque<Result<FakeTunnel, String>>,
    backups_asked: Vec<Instant>,
    started: Vec<Transport>,
    stopped: usize,
    /// The outside check's answers in turn (Ok once they run out).
    probes: VecDeque<Result<(), ProbeError>>,
    probed: Vec<String>,
    /// The relay's answers in turn (accepted once they run out).
    publishes: VecDeque<bool>,
    published: Vec<String>,
    official: bool,
    announced: Vec<String>,
    shown: Vec<TunnelStatus>,
    /// The fake clock, and how long each `start` takes on it (cloudflared's download).
    clock: Option<Instant>,
    start_takes: Duration,
}

#[derive(Clone, Default)]
struct FakeTunnel {
    url: Option<String>,
    connected: bool,
    alive: bool,
    fault: Option<TunnelFault>,
}

fn tunnel(url: &str) -> FakeTunnel {
    FakeTunnel {
        url: Some(url.into()),
        connected: true,
        alive: true,
        fault: None,
    }
}

impl Env for Fake {
    fn cancelled(&self) -> bool {
        self.cancelled
    }
    fn start(&mut self, transport: Transport) -> Result<(), String> {
        self.started.push(transport);
        self.clock = self.clock.map(|c| c + self.start_takes);
        let t = self.starts.pop_front().unwrap_or(Err("no more".into()))?;
        self.tunnel = Some(t);
        Ok(())
    }
    fn start_backup(&mut self, _: Transport) -> Result<(), String> {
        self.backups_asked.push(self.now());
        let t = self.backups.pop_front().unwrap_or(Err("refused".into()))?;
        self.tunnel = Some(t);
        Ok(())
    }
    fn stop(&mut self) {
        self.stopped += 1;
        self.tunnel = None;
    }
    fn alive(&mut self) -> Option<bool> {
        Some(self.tunnel.as_ref().is_some_and(|t| t.alive))
    }
    fn url(&self) -> Option<String> {
        self.tunnel.as_ref()?.url.clone()
    }
    fn connected(&self) -> bool {
        self.tunnel.as_ref().is_some_and(|t| t.connected)
    }
    fn fault(&self) -> Option<TunnelFault> {
        self.tunnel.as_ref()?.fault
    }
    fn probe(&mut self, url: &str) -> Result<(), ProbeError> {
        self.probed.push(url.into());
        self.probes.pop_front().unwrap_or(Ok(()))
    }
    fn publish(&mut self, url: &str) -> bool {
        self.published.push(url.into());
        self.publishes.pop_front().unwrap_or(true)
    }
    fn announce_official(&mut self, url: &str) -> Option<bool> {
        self.official.then(|| {
            self.announced.push(url.into());
            true
        })
    }
    fn show(&mut self, status: &TunnelStatus) {
        self.shown.push(status.clone());
    }
    fn jitter_seed(&mut self) -> u64 {
        0
    }
    fn now(&self) -> Instant {
        self.clock.expect("the fake clock")
    }
}

/// Run the supervisor a second at a time for `secs` seconds from `*now`.
fn run(s: &mut Supervisor, env: &mut Fake, now: &mut Instant, secs: u64) -> bool {
    for _ in 0..secs {
        env.clock = Some(*now);
        if !s.step(env, *now) {
            return false;
        }
        // (a step that blocked moved the clock on)
        *now = env.clock.unwrap().max(*now) + Duration::from_secs(1);
    }
    true
}

const A: &str = "https://first-words.trycloudflare.com";
const B: &str = "https://second-words.trycloudflare.com";

#[test]
fn a_checked_tunnel_is_published_once_and_kept() {
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 10);
    assert_eq!(s.status().phase, Some(TunnelPhase::Online));
    assert_eq!(s.status().public.as_deref(), Some(A));
    assert_eq!(env.published, [A]);
    // (checked every minute, not every second; posted again only after half an hour)
    run(&mut s, &mut env, &mut now, 600);
    assert!(env.probed.len() <= 12, "{} checks", env.probed.len());
    assert_eq!(env.published, [A]);
    assert_eq!(env.started.len(), 1);
}

#[test]
fn nothing_is_published_before_cloudflared_reaches_the_edge() {
    let mut t = tunnel(A);
    t.connected = false;
    let mut env = Fake {
        starts: [Ok(t)].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 20);
    assert_eq!(s.status().phase, Some(TunnelPhase::Verifying));
    assert_eq!(s.status().public, None);
    assert!(env.published.is_empty() && env.probed.is_empty());
    env.tunnel.as_mut().unwrap().connected = true;
    run(&mut s, &mut env, &mut now, 5);
    assert_eq!(s.status().public.as_deref(), Some(A));
    assert_eq!(env.published, [A]);
}

#[test]
fn a_failed_post_is_retried_soon_and_not_in_a_storm() {
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        publishes: [false, false].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 20);
    assert_eq!(env.published.len(), 1);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(env.published.len(), 2);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(env.published.len(), 3);
    // (accepted: the next one only after half an hour)
    run(&mut s, &mut env, &mut now, 600);
    assert_eq!(env.published.len(), 3);
}

#[test]
fn a_dead_cloudflared_is_replaced_and_its_address_cleared_at_once() {
    let mut env = Fake {
        starts: [Ok(tunnel(A)), Ok(tunnel(B))].into(),
        official: true,
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 10);
    assert_eq!(s.status().public.as_deref(), Some(A));
    env.tunnel.as_mut().unwrap().alive = false;
    run(&mut s, &mut env, &mut now, 1);
    assert_eq!(s.status().phase, Some(TunnelPhase::Recovering));
    assert_eq!(s.status().public, None, "a dead address is not shown");
    assert_eq!(env.stopped, 1);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(s.status().phase, Some(TunnelPhase::Online));
    assert_eq!(s.status().public.as_deref(), Some(B));
    // (the new address goes out at once, to the relay and the official topic)
    assert_eq!(env.published, [A, B]);
    assert_eq!(env.announced, [A, B]);
}

#[test]
fn a_tunnel_that_never_connects_is_retried_over_http2() {
    let mut stalled = tunnel(A);
    stalled.connected = false;
    stalled.fault = Some(TunnelFault::Quic);
    let mut env = Fake {
        starts: [Ok(stalled), Ok(tunnel(B))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 61);
    assert_eq!(s.status().phase, Some(TunnelPhase::Recovering));
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(env.started, [Transport::Auto, Transport::Http2]);
    assert_eq!(s.status().public.as_deref(), Some(B));
    assert!(!env.published.contains(&A.to_string()));
}

#[test]
fn no_address_from_cloudflared_is_a_restart() {
    let mut silent = tunnel(A);
    silent.url = None;
    let mut env = Fake {
        starts: [Ok(silent), Ok(tunnel(B))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 44);
    assert_eq!(env.stopped, 0);
    run(&mut s, &mut env, &mut now, 2);
    assert_eq!(env.stopped, 1);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(s.status().public.as_deref(), Some(B));
}

#[test]
fn a_tunnel_this_network_cannot_check_is_published_all_the_same() {
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        probes: std::iter::repeat_n(Err(ProbeError::Dns), 100).collect(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(s.status().public, None);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(s.status().phase, Some(TunnelPhase::Unverified));
    assert_eq!(s.status().public.as_deref(), Some(A));
    assert_eq!(env.published, [A]);
    // (never verified: not restarted over its checks - no restart storm on such a network)
    run(&mut s, &mut env, &mut now, 1800);
    assert_eq!(env.started.len(), 1);
    assert_eq!(env.stopped, 0);
    assert!(env.probed.len() < 50, "{} checks", env.probed.len());
}

#[test]
fn a_verified_tunnel_is_replaced_after_failed_checks_in_a_row_only() {
    let mut env = Fake {
        starts: [Ok(tunnel(A)), Ok(tunnel(B))].into(),
        // first check fine; then 502, fine again (one failure is forgiven), then 3 x 502
        probes: [
            Ok(()),
            Err(ProbeError::Http(502)),
            Ok(()),
            Err(ProbeError::Http(502)),
            Err(ProbeError::Http(530)),
            Err(ProbeError::Http(502)),
        ]
        .into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    // checks at 3 s, 63 s (502), then sooner: 78 s (fine), 138 s, 153 s, 168 s
    run(&mut s, &mut env, &mut now, 10);
    run(&mut s, &mut env, &mut now, 120);
    assert_eq!(env.stopped, 0, "two failures are not three in a row");
    assert_eq!(s.status().public.as_deref(), Some(A));
    assert_eq!(env.probed.len(), 3);
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(env.stopped, 1);
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(s.status().public.as_deref(), Some(B));
}

#[test]
fn failed_starts_back_off_up_to_a_cap() {
    let mut env = Fake::default(); // (every start fails)
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 3600);
    // 10, 20, 40, 80, 160, 300, 300 ... s: about 15 in an hour, not 3600
    assert!(
        (10..=20).contains(&env.started.len()),
        "{} starts",
        env.started.len()
    );
    assert_eq!(s.status().phase, Some(TunnelPhase::Unavailable));
}

#[test]
fn backoff_doubles_spreads_and_respects_cloudflares_rate_limit() {
    assert_eq!(backoff(1, false, 0), Duration::from_secs(8));
    assert_eq!(backoff(1, false, 2000), Duration::from_secs(10));
    assert_eq!(backoff(1, false, 4000), Duration::from_secs(12));
    assert_eq!(backoff(2, false, 4000), Duration::from_secs(20));
    assert_eq!(backoff(30, false, 60_000), Duration::from_secs(300));
    assert!(backoff(1, true, 0) >= Duration::from_secs(96));
    for seed in [0, 1, 7, u64::MAX] {
        let d = backoff(9, true, seed);
        assert!(d >= Duration::from_secs(240) && d <= Duration::from_secs(360));
    }
}

#[test]
fn a_rate_limited_start_waits_longer() {
    let mut limited = tunnel(A);
    limited.url = None;
    limited.alive = false;
    limited.fault = Some(TunnelFault::RateLimited);
    let mut env = Fake {
        starts: [Ok(limited), Ok(tunnel(B))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 90);
    assert_eq!(env.started.len(), 1);
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(env.started.len(), 2);
}

#[test]
fn a_cancelled_session_stops_the_worker() {
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 5);
    env.cancelled = true;
    assert!(!s.step(&mut env, now));
    // (nothing more is posted for a session that ended)
    let posts = env.published.len();
    assert!(!run(&mut s, &mut env, &mut now, 100));
    assert_eq!(env.published.len(), posts);
}

#[test]
fn tunnel_announcements_retry_failures_without_waiting_for_refresh() {
    let now = Instant::now();
    let url = "https://example.trycloudflare.com";
    for refresh in [Duration::from_secs(300), Duration::from_secs(1800)] {
        let failed = (url.to_owned(), now, false);
        let accepted = (url.to_owned(), now, true);
        let due = |last, at| announcement_due(last, url, refresh, at);
        assert!(due(None, now));
        assert!(!due(Some(&failed), now + Duration::from_secs(29)));
        assert!(due(Some(&failed), now + Duration::from_secs(30)));
        assert!(!due(Some(&accepted), now + Duration::from_secs(30)));
        assert!(due(Some(&accepted), now + refresh));
        assert!(announcement_due(
            Some(&accepted),
            "https://replacement.trycloudflare.com",
            refresh,
            now,
        ));
    }
}

#[test]
fn a_slow_cloudflared_download_does_not_count_against_the_new_tunnel() {
    // the first start fetches cloudflared for two minutes; its address comes 30 s later
    let mut late = tunnel(A);
    late.url = None;
    late.connected = false;
    let mut env = Fake {
        starts: [Ok(late)].into(),
        start_takes: Duration::from_secs(120),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 30);
    assert_eq!(env.stopped, 0, "the download is not the tunnel's time");
    let t = env.tunnel.as_mut().unwrap();
    t.url = Some(A.into());
    t.connected = true;
    run(&mut s, &mut env, &mut now, 10);
    assert_eq!(env.started.len(), 1);
    assert_eq!(s.status().phase, Some(TunnelPhase::Online));
    assert_eq!(env.published, [A]);
    // (the windows still hold from cloudflared's start: silent for 45 s, it is replaced)
    let mut env = Fake {
        starts: [Ok(FakeTunnel {
            url: None,
            ..tunnel(A)
        })]
        .into(),
        start_takes: Duration::from_secs(120),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 44);
    assert_eq!(env.stopped, 0);
    run(&mut s, &mut env, &mut now, 3);
    assert_eq!(env.stopped, 1);
}

#[test]
fn internet_is_ready_only_when_checked_and_posted() {
    // checked, but the relay refuses the post twice
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        publishes: [false, false, false].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 10);
    assert_eq!(s.status().phase, Some(TunnelPhase::Online));
    assert!(!s.status().internet_ready(), "not on the relay");
    assert_eq!(s.status().problem.as_deref(), Some(NOT_POSTED));
    // (posts fail at 3, 33 and 63 s; the check that passes at 63 s does not hide that)
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(env.probed.len(), 2);
    assert!(!s.status().internet_ready());
    assert_eq!(s.status().problem.as_deref(), Some(NOT_POSTED));
    run(&mut s, &mut env, &mut now, 30);
    assert!(s.status().internet_ready());
    assert_eq!(s.status().problem, None);
    assert_eq!(env.shown.last(), Some(s.status()), "the session shows it");

    // posted, but never checked from outside: not confirmed
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        probes: std::iter::repeat_n(Err(ProbeError::Dns), 100).collect(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(s.status().phase, Some(TunnelPhase::Unverified));
    assert!(s.status().published);
    assert!(!s.status().internet_ready());

    // a replaced tunnel is not ready until its new address is posted
    let mut env = Fake {
        starts: [Ok(tunnel(A)), Ok(tunnel(B))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 10);
    assert!(s.status().internet_ready());
    env.tunnel.as_mut().unwrap().alive = false;
    run(&mut s, &mut env, &mut now, 1);
    assert!(!s.status().internet_ready());
    assert!(!s.status().published);
}

#[test]
fn a_dead_tunnel_is_replaced_within_the_window_joining_games_wait() {
    use omsi_net::tunnel::timing::RECOVERED_WITHIN;
    // checked once, then nothing but 502: noticed, replaced and posted in time
    let mut env = Fake {
        starts: [Ok(tunnel(A)), Ok(tunnel(B))].into(),
        probes: std::iter::once(Ok(()))
            .chain(std::iter::repeat_n(Err(ProbeError::Http(502)), 3))
            .collect(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 10);
    let died = now;
    while !env.published.contains(&B.to_string()) {
        assert!(
            now.duration_since(died) <= RECOVERED_WITHIN,
            "not within {RECOVERED_WITHIN:?}"
        );
        run(&mut s, &mut env, &mut now, 1);
    }
}

#[test]
fn the_slowest_first_post_lands_within_the_window_joining_games_wait() {
    // cloudflared reaches the edge just before the connect deadline; this network cannot
    // check it; the relay turns the first two posts down: still out within the window
    // `timing::FIRST_POST_WITHIN` that joining games wait for (with a lookup on top)
    let mut t = tunnel(A);
    t.connected = false;
    let mut env = Fake {
        starts: [Ok(t)].into(),
        probes: std::iter::repeat_n(Err(ProbeError::Dns), 100).collect(),
        publishes: [false, false].into(),
        ..Default::default()
    };
    let start = Instant::now();
    let mut now = start;
    let mut s = Supervisor::new(now);
    let late = timing::CONNECT_TIMEOUT.as_secs() - 2;
    run(&mut s, &mut env, &mut now, late);
    assert!(env.probed.is_empty() && env.started.len() == 1);
    env.tunnel.as_mut().unwrap().connected = true;
    let mut accepted = None;
    while now - start < timing::FIRST_POST_WITHIN + Duration::from_secs(60) {
        run(&mut s, &mut env, &mut now, 1);
        if env.published.len() == 3 {
            accepted = Some(now - start);
            break;
        }
    }
    let accepted = accepted.expect("the third post");
    assert_eq!(env.started.len(), 1, "not restarted meanwhile");
    assert!(accepted <= timing::FIRST_POST_WITHIN, "{accepted:?}");
    assert!(s.status().internet_ready() || s.status().phase == Some(TunnelPhase::Unverified));
}

const C: &str = "https://p-0123456789abcdef.openomsi.net";

#[test]
fn a_tunnel_that_runs_but_never_answers_gives_way_to_a_backup() {
    let mut env = Fake {
        starts: [Ok(tunnel(A))].into(),
        backups: [Err("busy".into()), Ok(tunnel(C))].into(),
        ..Default::default()
    };
    let start = Instant::now();
    let mut now = start;
    let mut s = Supervisor::new(now);
    env.probes = std::iter::repeat_n(Err(ProbeError::Http(530)), 100).collect();
    run(&mut s, &mut env, &mut now, 60);
    // refused: the quick one stays, in case only this network cannot check it
    assert_eq!(env.backups_asked.len(), 1);
    assert_eq!(s.status().public.as_deref(), Some(A));
    assert_eq!(s.status().phase, Some(TunnelPhase::Unverified));
    run(&mut s, &mut env, &mut now, 500);
    assert_eq!(env.backups_asked.len(), 1, "not asked again before 10 min");
    env.probes.clear();
    env.probes = std::iter::repeat_n(Err(ProbeError::Http(530)), 2).collect();
    while env.backups_asked.len() < 2 && now - start < Duration::from_secs(700) {
        env.probes.push_front(Err(ProbeError::Http(530)));
        run(&mut s, &mut env, &mut now, 1);
    }
    assert_eq!(env.backups_asked.len(), 2);
    assert_eq!(
        s.status().public,
        None,
        "the address that went is not shown"
    );
    env.probes.clear();
    run(&mut s, &mut env, &mut now, 10);
    assert_eq!(s.status().phase, Some(TunnelPhase::Online));
    assert_eq!(env.published, [A, C]);
    assert!(s.status().internet_ready());
    run(&mut s, &mut env, &mut now, 3600);
    assert_eq!((env.started.len(), env.backups_asked.len()), (1, 2));
}

#[test]
fn a_backup_is_asked_for_when_no_quick_tunnel_is_given() {
    let dead = FakeTunnel {
        url: None,
        alive: false,
        ..tunnel(A)
    };
    let mut env = Fake {
        starts: [Ok(dead.clone()), Ok(dead), Ok(tunnel(B))].into(),
        backups: [Ok(tunnel(C))].into(),
        ..Default::default()
    };
    let mut now = Instant::now();
    let mut s = Supervisor::new(now);
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(env.started.len(), 2);
    assert_eq!(env.published, [C]);
    // it ends: a quick one again, the service was asked a moment ago
    env.tunnel.as_mut().unwrap().alive = false;
    run(&mut s, &mut env, &mut now, 60);
    assert_eq!(env.published, [C, B]);
    assert_eq!(env.backups_asked.len(), 1);
}
