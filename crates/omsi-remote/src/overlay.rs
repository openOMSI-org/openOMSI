//! The stream overlay: a page for OBS and the like with figures of the drive, and the page
//! that sets it up. Served to this computer only, and nothing it is sent reaches the game.

mod feed;
mod server;
mod texts;

pub use feed::{Panels, State, Stop, Trip};
pub use texts::TEXTS;

use crate::lock;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PUBLISH_EVERY: f32 = 0.2;
const JOINING: Duration = Duration::from_secs(12);
const FAILED_AGAIN: Duration = Duration::from_secs(3);

struct Running {
    shared: Arc<server::Shared>,
    port: u16,
}

#[derive(Default)]
pub struct Overlay {
    running: Option<Running>,
    failed: Option<(u16, Instant)>,
    lang: String,
    wait: f32,
    last: State,
    online_since: Option<Instant>,
    alerted: Vec<(&'static str, Instant)>,
}

impl Overlay {
    pub fn switch(&mut self, wanted: bool, port: u16, dir: impl FnOnce() -> Option<PathBuf>) {
        if self
            .running
            .as_ref()
            .is_some_and(|r| !wanted || r.port != port)
        {
            *self = Self::default();
        }
        let failed_lately = self
            .failed
            .is_some_and(|(p, at)| p == port && at.elapsed() < FAILED_AGAIN);
        if !wanted {
            self.failed = None;
        }
        if !wanted || self.running.is_some() || failed_lately {
            return;
        }
        let Some(dir) = dir() else { return };
        match server::start(port, dir.join("overlay.json")) {
            Ok((shared, port)) => {
                log::info!("stream overlay: listening on port {port}");
                *self = Self {
                    running: Some(Running { shared, port }),
                    ..Self::default()
                };
            }
            Err(e) => {
                if self.failed.is_none() {
                    log::warn!("stream overlay: port {port}: {e}");
                }
                self.failed = Some((port, Instant::now()));
            }
        }
    }

    pub fn failed(&self) -> bool {
        self.failed.is_some()
    }

    /// The address of the page that sets the overlay up.
    pub fn address(&self) -> Option<String> {
        let port = self.running.as_ref()?.port;
        Some(format!("http://127.0.0.1:{port}/"))
    }

    /// How many streaming programs show the overlay now.
    pub fn linked(&self) -> usize {
        self.running
            .as_ref()
            .map_or(0, |r| lock(&r.shared.feed).linked)
    }

    /// The language the pages have to be told the texts of again.
    pub fn wants_texts(&self, lang: &str) -> bool {
        self.running.is_some() && self.lang != lang
    }

    pub fn set_texts(&mut self, lang: &str, texts: impl Iterator<Item = (&'static str, String)>) {
        let Some(r) = &self.running else { return };
        let texts: serde_json::Map<String, Value> = texts
            .map(|(k, v)| (k.to_string(), Value::String(v)))
            .collect();
        r.shared
            .set("texts", json!({ "lang": lang, "texts": texts }));
        self.lang = lang.to_string();
    }

    /// Whether a page is open and is to hear of the game this frame.
    pub fn due(&mut self, dt: f32) -> bool {
        let Some(r) = &self.running else { return false };
        self.wait -= dt;
        if self.wait > 0.0 || lock(&r.shared.feed).clients == 0 {
            return false;
        }
        self.wait = PUBLISH_EVERY;
        true
    }

    pub fn publish(&mut self, now: State) {
        let Some(r) = &self.running else { return };
        r.shared.set("trip", now.trip_message());
        r.shared.set("state", now.message());
        self.online_since = match now.players {
            Some(_) => self.online_since.or_else(|| Some(Instant::now())),
            None => None,
        };
        // (the players already there come in one by one after we join)
        let settled = self.online_since.is_some_and(|t| t.elapsed() > JOINING);
        let news = feed::news(&self.last, &now, settled);
        self.last = now;
        for (kind, values) in news {
            self.alert(kind, values);
        }
    }

    pub fn alert(&mut self, kind: &'static str, values: Value) {
        let Some(r) = &self.running else { return };
        let now = Instant::now();
        let quiet = self
            .alerted
            .iter()
            .any(|(k, at)| feed::silences(k, kind, now.duration_since(*at)));
        // a bus scraping along a wall reports a crash every frame: it stays one
        if !quiet || kind == "crash" {
            self.alerted.retain(|(k, _)| *k != kind);
            self.alerted.push((kind, now));
        }
        if !quiet {
            r.shared.alert(json!({ "kind": kind, "values": values }));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

#[cfg(test)]
mod tests;
