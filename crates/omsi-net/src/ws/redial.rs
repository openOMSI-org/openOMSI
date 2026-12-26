//! Where a joining game's WebSocket connects again after a break. A quick tunnel's address
//! changes when the host's cloudflared is replaced (the old name answers nothing but
//! Cloudflare's errors): after a few failed tries the host's newest address is asked for -
//! a host-signed, fresh post on the relay, or the official server's signed one - and used
//! instead. The game's session and its admission are those of the UDP session it carries:
//! nothing about them changes with the address.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The host's current address (`https://…` or `wss://…`), from a signed source; None when
/// it cannot be told now.
pub type Refresh = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// Failed tries in a row before the address is asked for.
const TRIES_BEFORE_REFRESH: u32 = 3;
/// The address is not asked for more often than this (the relay is shared).
const REFRESH_EVERY: Duration = Duration::from_secs(20);

pub(crate) struct Redial {
    url: Arc<Mutex<String>>,
    refresh: Option<Refresh>,
    failures: u32,
    asked: Option<Instant>,
}

impl Redial {
    pub(crate) fn new(url: Arc<Mutex<String>>, refresh: Option<Refresh>) -> Redial {
        Redial {
            url,
            refresh,
            failures: 0,
            asked: None,
        }
    }

    /// The address to connect to now.
    pub(crate) fn url(&self) -> String {
        self.url.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn connected(&mut self) {
        self.failures = 0;
    }

    /// A try failed at `now`: after a few, the host's newest address is asked for (not more
    /// often than `REFRESH_EVERY`) and taken when it is another WebSocket address.
    pub(crate) fn failed(&mut self, now: Instant) {
        self.failures += 1;
        let Some(refresh) = self.refresh.as_ref() else {
            return;
        };
        if self.failures < TRIES_BEFORE_REFRESH
            || self
                .asked
                .is_some_and(|t| now.saturating_duration_since(t) < REFRESH_EVERY)
        {
            return;
        }
        self.asked = Some(now);
        let Some(next) = refresh().and_then(|u| super::ws_url(&u)) else {
            return;
        };
        let mut url = self.url.lock().unwrap_or_else(|e| e.into_inner());
        if *url != next {
            log::info!("ws client: the host is reached at {next} now");
            *url = next;
            self.failures = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_rotated_tunnel_is_found_again_without_flooding_the_relay() {
        let asked = Arc::new(AtomicUsize::new(0));
        let a = asked.clone();
        let refresh: Refresh = Arc::new(move || {
            a.fetch_add(1, Ordering::Relaxed);
            Some("https://second-words.trycloudflare.com".into())
        });
        let url = Arc::new(Mutex::new(
            "wss://first-words.trycloudflare.com/ws".to_string(),
        ));
        let mut r = Redial::new(url.clone(), Some(refresh));
        let t0 = Instant::now();
        r.failed(t0);
        r.failed(t0);
        assert_eq!(
            asked.load(Ordering::Relaxed),
            0,
            "a short break keeps the address"
        );
        r.failed(t0);
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert_eq!(r.url(), "wss://second-words.trycloudflare.com/ws");
        let shared = url.lock().unwrap().clone();
        assert_eq!(shared, r.url(), "shared with the client");
        for i in 0..10 {
            r.failed(t0 + Duration::from_secs(i));
        }
        assert_eq!(asked.load(Ordering::Relaxed), 1, "at most every 20 s");
        r.failed(t0 + Duration::from_secs(21));
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn without_a_source_or_an_answer_the_address_stays() {
        let url = Arc::new(Mutex::new("wss://server.example.org/ws".to_string()));
        let mut r = Redial::new(url.clone(), None);
        for _ in 0..10 {
            r.failed(Instant::now());
        }
        assert_eq!(r.url(), "wss://server.example.org/ws");
        let mut r = Redial::new(url, Some(Arc::new(|| None)));
        for _ in 0..10 {
            r.failed(Instant::now());
        }
        assert_eq!(r.url(), "wss://server.example.org/ws");
        // (an answer that is no WebSocket address is not taken)
        let mut r = Redial::new(
            Arc::new(Mutex::new("wss://a.trycloudflare.com/ws".into())),
            Some(Arc::new(|| Some("ftp://elsewhere".into()))),
        );
        for _ in 0..5 {
            r.failed(Instant::now());
        }
        assert_eq!(r.url(), "wss://a.trycloudflare.com/ws");
    }
}
