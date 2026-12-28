//! How long the way to a player takes beyond what it takes at best: what a line that is being
//! filled shows first. A datagram of the table is answered at once, so the answers tell; what
//! passes in between is the way there and back and a frame at each end.

use std::collections::VecDeque;

/// The last answers looked at (s), and how many it takes: a frame that took long delays one or
/// two, a line that is full delays them all.
const RECENT: f64 = 0.7;
const ENOUGH: usize = 3;
/// The best way is looked for anew after this long (s): a way may change.
const BEST_FOR: f64 = 60.0;
/// A player who has not answered for this long (s) is not counted at all (away, loading).
const SILENT: f64 = 10.0;
/// Unanswered for longer than this (s), the wait itself tells how long the way takes.
const WAITED: f64 = 3.0;
/// How much one answer counts towards the ping.
const EVEN: f64 = 0.15;

#[derive(Debug, Clone, Default)]
pub struct Trip {
    recent: VecDeque<(f64, f64)>,
    /// The fastest way (s) of the stretch of time before this one, and of this one.
    best: Option<(f64, f64)>,
    since: f64,
    heard: Option<f64>,
    /// How long the way takes, evened out over about a second.
    calm: Option<f64>,
}

impl Trip {
    /// An answer came at `now` to what went out at `sent` (s, one clock).
    pub fn answered(&mut self, sent: f64, now: f64) {
        let took = (now - sent).max(0.0);
        self.best = Some(match self.best {
            Some((_, this)) if now - self.since >= BEST_FOR => {
                self.since = now;
                (this, took)
            }
            Some((before, this)) => (before, this.min(took)),
            None => {
                self.since = now;
                (took, took)
            }
        });
        self.heard = Some(now);
        self.calm = Some(self.calm.map_or(took, |c| c + (took - c) * EVEN));
        self.recent.push_back((now, took));
        self.forget(now);
    }

    fn forget(&mut self, now: f64) {
        while self.recent.front().is_some_and(|(t, _)| now - t > RECENT) {
            self.recent.pop_front();
        }
    }

    /// Whether the player answers at all.
    pub fn known(&self, now: f64) -> bool {
        self.heard.is_some_and(|t| now - t < SILENT)
    }

    /// How long the way there and back takes (s).
    pub fn ping(&self, now: f64) -> Option<f64> {
        let waited = now - self.heard?;
        let calm = self.calm?;
        Some(if waited > WAITED {
            waited.max(calm)
        } else {
            calm
        })
    }

    /// How much longer than at best the way takes now (s); `None` while too little is heard.
    pub fn extra(&mut self, now: f64) -> Option<f64> {
        self.forget(now);
        let (before, this) = self.best?;
        if self.recent.len() < ENOUGH {
            return None;
        }
        let now_takes = self.recent.iter().map(|r| r.1).fold(f64::MAX, f64::min);
        Some((now_takes - before.min(this)).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_line_shows_and_a_single_long_frame_does_not() {
        let mut t = Trip::default();
        assert_eq!((t.known(0.0), t.extra(0.0)), (false, None));
        let mut now = 0.0;
        let mut answer = |t: &mut Trip, took: f64| {
            now += 0.1;
            t.answered(now - took, now);
            now
        };
        for _ in 0..20 {
            answer(&mut t, 0.05);
        }
        // one answer held up by a long frame
        let at = answer(&mut t, 0.9);
        assert!(t.extra(at).unwrap() < 0.01);
        assert!(t.ping(at).unwrap() < 0.2);
        // all of them late
        for _ in 0..8 {
            answer(&mut t, 0.25);
        }
        let at = answer(&mut t, 0.25);
        assert!((t.extra(at).unwrap() - 0.2).abs() < 0.01);
        // silence says nothing, and in the end the player is not counted
        assert_eq!(t.extra(at + 2.0), None);
        assert!((t.ping(at + 2.0).unwrap() - 0.25).abs() < 0.03);
        assert_eq!(t.ping(at + 5.0), Some(5.0));
        assert!(t.known(at + 2.0) && !t.known(at + 11.0));
    }
}
