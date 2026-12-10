//! Mobile thermal guard, adapted from Wesley5432/RotaSim commit 852f25e4 (AGPL-3.0-only).
//!
//! A phone drawing a city at full speed heats up within minutes; then the system throttles
//! its processor and graphics chip hard, the frame rate falls apart and the phone gets too
//! hot to hold. Android (`PowerManager`'s thermal status and headroom) and iOS
//! (`NSProcessInfo.thermalState`) say how hot the device is. As it warms, the game asks
//! less of it in steps - a lower frame limit, a smaller 3D picture - before the system has
//! to, and gives it back once the device has been cooler for a while. Battery saver and Low
//! Power Mode count as warm. `OMSI_NO_THERMAL_GUARD=1` turns it off.

// (on a computer the readings of the phones go unused, but for the tests)
#![cfg_attr(
    not(any(target_os = "android", target_os = "ios")),
    allow(dead_code)
)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How hot the device is, as far as the game cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Heat {
    #[default]
    Cool,
    Warm,
    Hot,
    Severe,
    Critical,
}

/// What the game asks of the device at a heat: the most frames a second and the size of
/// the 3D picture (a share of the window).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub fps: u32,
    pub scale: f32,
}

impl Heat {
    /// The limits at this heat; none when cool.
    pub fn limits(self) -> Option<Limits> {
        let (fps, scale) = match self {
            Heat::Cool => return None,
            Heat::Warm => (50, 0.85),
            Heat::Hot => (40, 0.7),
            Heat::Severe => (30, 0.6),
            Heat::Critical => (24, 0.5),
        };
        Some(Limits { fps, scale })
    }

    fn down(self) -> Heat {
        match self {
            Heat::Cool | Heat::Warm => Heat::Cool,
            Heat::Hot => Heat::Warm,
            Heat::Severe => Heat::Hot,
            Heat::Critical => Heat::Severe,
        }
    }

    /// Android's reading: its thermal status (0 none, 1 light, 2 moderate, 3 severe, 4
    /// critical and up) and its headroom, how near it is to throttling hard in 10 s (1 =
    /// there): one near it counts a step hotter before the system says so.
    pub fn of_android(status: i32, headroom: Option<f32>) -> Heat {
        let by_status = match status {
            i32::MIN..=0 => Heat::Cool,
            1 => Heat::Warm,
            2 => Heat::Hot,
            3 => Heat::Severe,
            _ => Heat::Critical,
        };
        let by_headroom = match headroom {
            Some(h) if h >= 0.95 => Heat::Hot,
            Some(h) if h >= 0.8 => Heat::Warm,
            _ => Heat::Cool,
        };
        by_status.max(by_headroom)
    }

    /// iOS's reading: `thermalState` (0 nominal, 1 fair, 2 serious, 3 critical) and Low
    /// Power Mode.
    pub fn of_ios(state: isize, low_power: bool) -> Heat {
        let by_state = match state {
            isize::MIN..=0 => Heat::Cool,
            1 => Heat::Warm,
            2 => Heat::Severe,
            _ => Heat::Critical,
        };
        let by_power = if low_power { Heat::Warm } else { Heat::Cool };
        by_state.max(by_power)
    }
}

/// How long (s) the device must read cooler before the game asks a step more of it again.
pub const COOL_DOWN: f64 = 30.0;

/// The heat the game works at: up as soon as the device reads hotter, down one step once it
/// has read cooler for `COOL_DOWN` (a step at a time: cooled by the lighter load, it would
/// heat straight up again at the full one).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guard {
    pub heat: Heat,
    cooler_since: Option<f64>,
}

impl Guard {
    /// The device read `read` at `now` (s): the heat to work at.
    pub fn update(&mut self, read: Heat, now: f64) -> Heat {
        if read > self.heat {
            self.heat = read;
            self.cooler_since = None;
        } else if read < self.heat {
            let since = *self.cooler_since.get_or_insert(now);
            if now - since >= COOL_DOWN {
                self.heat = self.heat.down().max(read);
                // (still cooler than that: the wait for the next step starts now)
                self.cooler_since = (read < self.heat).then_some(now);
            }
        } else {
            self.cooler_since = None;
        }
        self.heat
    }
}

/// Read the device's thermal state; None means no reliable reading.
fn read() -> Option<Heat> {
    #[cfg(target_os = "android")]
    {
        crate::android::thermal().map(|(s, h)| Heat::of_android(s, h))
    }
    #[cfg(target_os = "ios")]
    {
        crate::ios::thermal().map(|(s, low)| Heat::of_ios(s, low))
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        Some(Heat::Cool)
    }
}

/// How often the device is asked (a call into Java or Objective-C).
const POLL: Duration = Duration::from_secs(10);

struct State {
    start: Instant,
    asked: Option<Instant>,
    guard: Guard,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The heat the game works at now (asked of the device every `POLL`).
pub fn heat() -> Heat {
    if !cfg!(any(target_os = "android", target_os = "ios"))
        || omsi_cfg::flags::OMSI_NO_THERMAL_GUARD.is_set()
    {
        return Heat::Cool;
    }
    let now = Instant::now();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = state.get_or_insert_with(|| State {
        start: now,
        asked: None,
        guard: Guard::default(),
    });
    if s.asked.is_none_or(|t| now.duration_since(t) >= POLL) {
        s.asked = Some(now);
        let Some(read) = read() else {
            // Missing readings must not be treated as evidence that a hot device cooled.
            s.guard.cooler_since = None;
            return s.guard.heat;
        };
        let before = s.guard.heat;
        let at = now.duration_since(s.start).as_secs_f64();
        let heat = s.guard.update(read, at);
        if heat != before {
            log::info!(
                "thermal guard: the device reads {read:?}: working at {heat:?} ({:?})",
                heat.limits()
            );
        }
    }
    s.guard.heat
}

/// The limits the device's heat sets now, if any.
pub fn limits() -> Option<Limits> {
    heat().limits()
}

/// Apply the thermal FPS ceiling after the normal limiter (0 = unlimited).
pub fn cap_fps(requested: u32, cooling: Option<Limits>) -> u32 {
    match cooling {
        Some(l) if requested == 0 => l.fps,
        Some(l) => requested.min(l.fps),
        None => requested,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_systems_readings_are_heats() {
        assert_eq!(Heat::of_android(0, None), Heat::Cool);
        assert_eq!(Heat::of_android(2, None), Heat::Hot);
        assert_eq!(Heat::of_android(6, None), Heat::Critical);
        // near throttling before the status says so
        assert_eq!(Heat::of_android(0, Some(0.85)), Heat::Warm);
        assert_eq!(Heat::of_android(1, Some(0.97)), Heat::Hot);
        assert_eq!(Heat::of_ios(0, false), Heat::Cool);
        assert_eq!(Heat::of_ios(0, true), Heat::Warm, "Low Power Mode");
        assert_eq!(Heat::of_ios(2, false), Heat::Severe);
        assert_eq!(Heat::of_ios(3, true), Heat::Critical);
    }

    #[test]
    fn thermal_cap_never_raises_a_requested_frame_rate() {
        let warm = Heat::Warm.limits();
        assert_eq!(cap_fps(0, warm), 50);
        assert_eq!(cap_fps(60, warm), 50);
        assert_eq!(cap_fps(30, warm), 30);
        assert_eq!(cap_fps(0, None), 0);
        assert_eq!(cap_fps(30, None), 30);
    }

    #[test]
    fn hotter_asks_less() {
        assert_eq!(Heat::Cool.limits(), None);
        let mut last = Limits {
            fps: 1000,
            scale: 1.0,
        };
        for h in [Heat::Warm, Heat::Hot, Heat::Severe, Heat::Critical] {
            let l = h.limits().unwrap();
            assert!(l.fps < last.fps && l.scale < last.scale, "{h:?}");
            last = l;
        }
    }

    #[test]
    fn up_at_once_down_a_step_after_cooling_down() {
        let mut g = Guard::default();
        assert_eq!(g.update(Heat::Severe, 0.0), Heat::Severe);
        // cooler, not for long enough
        assert_eq!(g.update(Heat::Cool, 1.0), Heat::Severe);
        assert_eq!(g.update(Heat::Cool, 20.0), Heat::Severe);
        // a hot reading starts the wait over
        assert_eq!(g.update(Heat::Severe, 25.0), Heat::Severe);
        assert_eq!(g.update(Heat::Cool, 26.0), Heat::Severe);
        assert_eq!(
            g.update(Heat::Cool, 26.0 + COOL_DOWN),
            Heat::Hot,
            "one step"
        );
        assert_eq!(g.update(Heat::Cool, 27.0 + COOL_DOWN), Heat::Hot);
        assert_eq!(g.update(Heat::Cool, 27.0 + 2.0 * COOL_DOWN), Heat::Warm);
        assert_eq!(g.update(Heat::Cool, 27.0 + 3.0 * COOL_DOWN), Heat::Cool);
        // and straight up again
        assert_eq!(g.update(Heat::Critical, 200.0), Heat::Critical);
    }
}
