//! The host's Cloudflare quick tunnel kept up for the whole session: started (cloudflared
//! fetched first when needed), checked from outside, published once it carries this session,
//! and replaced - with a new address, published at once - when cloudflared ends, never
//! connects or stops answering. The session code, the UDP session and its direct addresses
//! never change with it; the tunnel is only the way in for players nothing else reaches.
//!
//! The decisions are in `Supervisor`, driven by `step` with the time passed in, against an
//! `Env` that does the work (cloudflared, HTTP, the relay): the tests drive it with a fake
//! clock and a scripted Env. Quick tunnels stay best-effort: Cloudflare promises nothing.

pub use omsi_net::tunnel::ProbeError;
use omsi_net::tunnel::{Transport, TunnelFault};
use std::time::{Duration, Instant};

use omsi_net::tunnel::timing::{
    BACKOFF_BASE, CONNECT_TIMEOUT, FAILS_TO_RESTART, PROBE_EVERY, REPROBE_AFTER_FAILURE,
    RETRY_PUBLISH, URL_TIMEOUT, VERIFY_WINDOW,
};
const BACKOFF_CAP: Duration = Duration::from_secs(300);
/// Cloudflare refused another quick tunnel (HTTP 429): not asked again sooner than this.
const RATE_LIMIT_PAUSE: Duration = Duration::from_secs(120);
/// Every request counts against the backup service's daily limit: not asked again sooner.
const ASK_BACKUP_EVERY: Duration = Duration::from_secs(600);
/// Failed tunnels in a row before the backup service is asked instead.
const FAILS_TO_BACKUP: u32 = 2;
/// A tunnel up this long clears the failures before it.
const STABLE_AFTER: Duration = Duration::from_secs(600);
/// The relay keeps a post for hours; a joining game takes the latest.
const REPOST_EVERY: Duration = Duration::from_secs(1800);
/// The official server's post is taken for 40 minutes (`omsi_net::official`).
const OFFICIAL_EVERY: Duration = Duration::from_secs(300);

/// Where the way in from the internet is, for the log and the launcher's status file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelPhase {
    /// cloudflared is being fetched or started; nothing published yet.
    Starting,
    /// cloudflared has an address and is being checked from outside.
    Verifying,
    /// Published, and it answered from outside as this session.
    Online,
    /// Published without an answer from outside (this network may not reach its own tunnel).
    Unverified,
    /// The tunnel failed; a new one is on its way. LAN and direct players are unaffected.
    Recovering,
    /// No tunnel could be started (no cloudflared); tried again later.
    Unavailable,
}

impl TunnelPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            TunnelPhase::Starting => "starting",
            TunnelPhase::Verifying => "verifying",
            TunnelPhase::Online => "online",
            TunnelPhase::Unverified => "unverified",
            TunnelPhase::Recovering => "recovering",
            TunnelPhase::Unavailable => "unavailable",
        }
    }
}

/// What the session shows of its tunnel: the phase, the address published (only one that
/// is meant to work: a dead one is cleared at once) and the last problem, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TunnelStatus {
    pub phase: Option<TunnelPhase>,
    pub public: Option<String>,
    /// The relay took `public` (a joining game can find it by the code).
    pub published: bool,
    pub problem: Option<String>,
}

impl TunnelStatus {
    /// Friends can join from anywhere: the tunnel answered from outside as this session
    /// and its address is on the relay. Not while it is unverified, starting, recovering,
    /// or its post failed.
    pub fn internet_ready(&self) -> bool {
        self.phase == Some(TunnelPhase::Online) && self.public.is_some() && self.published
    }
}

/// The problem shown while the relay does not take the address.
const NOT_POSTED: &str = "the relay did not take the tunnel's address; tried again soon";

/// The work the supervisor asks for. Every call may block (cloudflared's download, HTTP).
pub trait Env {
    /// The session this worker serves has ended or was replaced: stop.
    fn cancelled(&self) -> bool;
    /// Start a tunnel and make it the session's (only while the session is still ours).
    fn start(&mut self, transport: Transport) -> Result<(), String>;
    /// The same with a named tunnel of the backup service; the one before stays if it fails.
    fn start_backup(&mut self, transport: Transport) -> Result<(), String>;
    /// Stop the session's tunnel (cloudflared ends with it).
    fn stop(&mut self);
    /// Whether the tunnel's cloudflared still runs. None: the session is no longer ours.
    fn alive(&mut self) -> Option<bool>;
    fn url(&self) -> Option<String>;
    fn connected(&self) -> bool;
    fn fault(&self) -> Option<TunnelFault>;
    /// Ask the session's `/status` through `url`, from outside.
    fn probe(&mut self, url: &str) -> Result<(), ProbeError>;
    /// Post `url` under the session's topic (signed); whether the relay took it.
    fn publish(&mut self, url: &str) -> bool;
    /// The official server's post of `url`: None when this is not the official server.
    fn announce_official(&mut self, url: &str) -> Option<bool>;
    fn show(&mut self, status: &TunnelStatus);
    /// A number for spreading restarts apart (a test's fixed one).
    fn jitter_seed(&mut self) -> u64;
    /// The time now: `start` may take minutes (cloudflared's download), and a tunnel's
    /// windows count from when it was started, not from when that was asked.
    fn now(&self) -> Instant;
}

/// Whether a post of `url` is due: never posted, another address, or its interval passed -
/// a failed post after `RETRY_PUBLISH` (a failure must not wait the whole interval, nor be
/// retried in a storm).
pub(crate) fn announcement_due(
    last: Option<&(String, Instant, bool)>,
    url: &str,
    refresh: Duration,
    now: Instant,
) -> bool {
    last.is_none_or(|(previous, at, accepted)| {
        previous != url
            || now.saturating_duration_since(*at) >= if *accepted { refresh } else { RETRY_PUBLISH }
    })
}

/// The pause after `failures` failed tunnels in a row, spread by up to a fifth either way.
pub(crate) fn backoff(failures: u32, rate_limited: bool, seed: u64) -> Duration {
    let doubled = BACKOFF_BASE.saturating_mul(1u32 << failures.saturating_sub(1).min(8));
    let mut d = doubled.min(BACKOFF_CAP);
    if rate_limited {
        d = d.max(RATE_LIMIT_PAUSE);
    }
    // (±20 %: hosts that lost their tunnels together do not all ask again in the same second)
    let spread = d.as_millis() as u64 / 5;
    let offset = if spread == 0 {
        0
    } else {
        seed % (2 * spread + 1)
    };
    (d + Duration::from_millis(offset)).saturating_sub(Duration::from_millis(spread))
}

/// The other transport than `t`, for a tunnel that never reached the edge.
fn other(t: Transport) -> Transport {
    match t {
        Transport::Auto => Transport::Http2,
        Transport::Http2 => Transport::Auto,
    }
}

/// One tunnel's life, from its start.
struct Current {
    backup: bool,
    started: Instant,
    connected_at: Option<Instant>,
    /// It answered from outside as this session at least once.
    verified: bool,
    probe_failures: u32,
    next_probe: Instant,
    probe_wait: Duration,
    online_since: Option<Instant>,
}

impl Current {
    fn new(started: Instant, backup: bool) -> Current {
        Current {
            backup,
            started,
            connected_at: None,
            verified: false,
            probe_failures: 0,
            next_probe: started,
            probe_wait: Duration::from_secs(3),
            online_since: None,
        }
    }
}

pub struct Supervisor {
    status: TunnelStatus,
    transport: Transport,
    current: Option<Current>,
    /// Tunnels in a row that failed.
    failures: u32,
    next_start: Instant,
    last_error: Option<String>,
    /// When the backup service was asked last.
    backup_asked: Option<Instant>,
    posted: Option<(String, Instant, bool)>,
    announced: Option<(String, Instant, bool)>,
}

impl Supervisor {
    pub fn new(now: Instant) -> Supervisor {
        Supervisor {
            status: TunnelStatus {
                phase: Some(TunnelPhase::Starting),
                ..Default::default()
            },
            transport: Transport::Auto,
            current: None,
            failures: 0,
            next_start: now,
            last_error: None,
            backup_asked: None,
            posted: None,
            announced: None,
        }
    }

    pub fn status(&self) -> &TunnelStatus {
        &self.status
    }

    fn set(&mut self, env: &mut impl Env, phase: TunnelPhase, public: Option<String>) {
        let next = TunnelStatus {
            phase: Some(phase),
            published: self.status.published && public == self.status.public,
            public,
            problem: self.status.problem.clone(),
        };
        if next.phase != self.status.phase {
            log::info!("tunnel: {}", phase.as_str());
        }
        if next != self.status {
            self.status = next;
            env.show(&self.status);
        }
    }

    fn problem(&mut self, env: &mut impl Env, why: String) {
        if self.status.problem.as_deref() != Some(why.as_str()) {
            self.status.problem = Some(why);
            env.show(&self.status);
        }
    }

    /// The tunnel failed (`why`): stopped, its address no longer shown, a new one after the
    /// backoff. `switch`: the next one tries the other transport.
    fn fail(&mut self, env: &mut impl Env, now: Instant, why: String, switch: bool) {
        log::warn!("tunnel: {why}; a new tunnel follows");
        let stable = self
            .current
            .as_ref()
            .and_then(|c| c.online_since)
            .is_some_and(|t| now.saturating_duration_since(t) >= STABLE_AFTER);
        let rate_limited = env.fault() == Some(TunnelFault::RateLimited);
        env.stop();
        self.current = None;
        self.failures = if stable { 1 } else { self.failures + 1 };
        if switch {
            self.transport = other(self.transport);
        }
        self.next_start = now + backoff(self.failures, rate_limited, env.jitter_seed());
        self.problem(env, why);
        self.set(env, TunnelPhase::Recovering, None);
    }

    /// Ask the backup service, if it is time to; whether its tunnel is the session's now.
    fn try_backup(&mut self, env: &mut impl Env, now: Instant) -> bool {
        if self
            .backup_asked
            .is_some_and(|t| now.saturating_duration_since(t) < ASK_BACKUP_EVERY)
        {
            return false;
        }
        log::warn!("tunnel: the quick tunnels do not work; asking for a backup");
        self.backup_asked = Some(now);
        match env.start_backup(self.transport) {
            Ok(()) => {
                self.current = Some(Current::new(env.now().max(now), true));
                self.set(env, TunnelPhase::Recovering, None);
                true
            }
            Err(e) => {
                log::warn!("tunnel: no backup ({e})");
                false
            }
        }
    }

    /// One look at the tunnel; false once the session is gone (the worker ends).
    pub fn step(&mut self, env: &mut impl Env, now: Instant) -> bool {
        if env.cancelled() {
            return false;
        }
        if self.current.is_none() {
            if now < self.next_start {
                return true;
            }
            if self.failures >= FAILS_TO_BACKUP && self.try_backup(env, now) {
                return true;
            }
            if env.cancelled() {
                return false;
            }
            match env.start(self.transport) {
                Ok(()) => {
                    // (the windows begin once cloudflared runs: a download before counts not)
                    let started = env.now().max(now);
                    self.current = Some(Current::new(started, false));
                    let phase = if self.status.phase == Some(TunnelPhase::Recovering) {
                        TunnelPhase::Recovering
                    } else {
                        TunnelPhase::Starting
                    };
                    self.set(env, phase, None);
                }
                Err(e) => {
                    if env.cancelled() {
                        return false;
                    }
                    if self.last_error.as_deref() != Some(e.as_str()) {
                        log::warn!(
                            "tunnel: none started ({e}); LAN and direct players are unaffected, tried again later"
                        );
                        self.last_error = Some(e.clone());
                    }
                    self.failures += 1;
                    self.next_start = now + backoff(self.failures, false, env.jitter_seed());
                    self.problem(env, e);
                    self.set(env, TunnelPhase::Unavailable, None);
                }
            }
            return true;
        }
        match env.alive() {
            None => return false,
            Some(false) => {
                let why = match env.fault() {
                    Some(f) => format!("cloudflared ended ({})", f.as_str()),
                    None => "cloudflared ended".into(),
                };
                self.fail(env, now, why, false);
                return true;
            }
            Some(true) => {}
        }
        let Some(url) = env.url() else {
            let started = self.current.as_ref().map_or(now, |c| c.started);
            if now.saturating_duration_since(started) >= URL_TIMEOUT {
                self.fail(env, now, "cloudflared gave no address".into(), false);
            }
            return true;
        };
        let cur = self.current.as_mut().expect("a current tunnel");
        if cur.connected_at.is_none() {
            if env.connected() {
                cur.connected_at = Some(now);
                // (a brand-new name takes a moment to resolve; asked too early, the answer
                // "no such name" is kept by resolvers for a while)
                cur.next_probe = now + Duration::from_secs(3);
            } else {
                if now.saturating_duration_since(cur.started) >= CONNECT_TIMEOUT {
                    self.fail(
                        env,
                        now,
                        "cloudflared did not connect to Cloudflare".into(),
                        true,
                    );
                    return true;
                }
                if self.status.phase != Some(TunnelPhase::Recovering) {
                    self.set(env, TunnelPhase::Verifying, None);
                }
                return true;
            }
        }
        if now >= cur.next_probe {
            let result = env.probe(&url);
            if env.cancelled() {
                return false;
            }
            let cur = self.current.as_mut().expect("a current tunnel");
            match result {
                Ok(()) => {
                    cur.probe_failures = 0;
                    cur.verified = true;
                    cur.online_since.get_or_insert(now);
                    cur.next_probe = now + PROBE_EVERY;
                    // (a failed post stays shown until a post succeeds)
                    if self.status.problem.as_deref() != Some(NOT_POSTED) {
                        self.status.problem = None;
                    }
                    self.set(env, TunnelPhase::Online, Some(url.clone()));
                }
                Err(e) => {
                    cur.probe_failures += 1;
                    let verified = cur.verified;
                    let in_window = !verified
                        && now.saturating_duration_since(cur.connected_at.unwrap_or(now))
                            < VERIFY_WINDOW;
                    if in_window {
                        cur.next_probe = now + cur.probe_wait;
                        cur.probe_wait = (cur.probe_wait * 2).min(Duration::from_secs(10));
                    } else if verified {
                        // (a tunnel that answered before: the next checks come sooner, so
                        // a dead one is replaced within `timing::RECOVERED_WITHIN`)
                        cur.next_probe = now + REPROBE_AFTER_FAILURE;
                    } else {
                        cur.next_probe = now + PROBE_EVERY;
                    }
                    log::info!("tunnel: check {}: {e}", cur.probe_failures);
                    if verified && cur.probe_failures >= FAILS_TO_RESTART {
                        self.fail(
                            env,
                            now,
                            format!("the tunnel stopped answering ({e})"),
                            false,
                        );
                        return true;
                    }
                    self.problem(env, e.to_string());
                    if !verified && !in_window {
                        // (published all the same: the check may be what fails here)
                        self.set(env, TunnelPhase::Unverified, Some(url.clone()));
                    } else if !verified {
                        self.set(env, TunnelPhase::Verifying, None);
                    }
                    // (a tunnel that answered before stays published while it may recover)
                }
            }
        }
        if let Some(c) = &self.current {
            if c.online_since
                .is_some_and(|t| now.saturating_duration_since(t) >= STABLE_AFTER)
            {
                self.failures = 0;
            }
        }
        self.post(env, now);
        // (it runs but never answered: the host's network cannot check it, or Cloudflare's
        // quick tunnels are down, where another one would not answer either)
        if self.status.phase == Some(TunnelPhase::Unverified)
            && self.current.as_ref().is_some_and(|c| !c.backup)
        {
            self.try_backup(env, now);
        }
        true
    }

    /// The published address to the relay (and the official topic): at once when it is new,
    /// again before the relay forgets it, a failed post after `RETRY_PUBLISH`.
    fn post(&mut self, env: &mut impl Env, now: Instant) {
        let Some(url) = self.status.public.clone() else {
            return;
        };
        if announcement_due(self.posted.as_ref(), &url, REPOST_EVERY, now) {
            let ok = env.publish(&url);
            self.posted = Some((url.clone(), now, ok));
            if ok != self.status.published {
                self.status.published = ok;
                if ok && self.status.problem.as_deref() == Some(NOT_POSTED) {
                    self.status.problem = None;
                }
                env.show(&self.status);
            }
            if !ok {
                self.problem(env, NOT_POSTED.into());
            }
        }
        if announcement_due(self.announced.as_ref(), &url, OFFICIAL_EVERY, now) {
            if let Some(ok) = env.announce_official(&url) {
                self.announced = Some((url, now, ok));
            }
        }
    }
}

#[cfg(test)]
mod tests;
