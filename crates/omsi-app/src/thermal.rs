//! Mobile thermal guard, adapted from Wesley5432/RotaSim commit 852f25e4 (AGPL-3.0-only); its
//! policy (the heats, their limits and the hysteresis) is the `omsi-thermal` crate.
//!
//! A phone drawing a city at full speed heats up within minutes; then the system throttles
//! its processor and graphics chip hard, the frame rate falls apart and the phone gets too
//! hot to hold. Android (`PowerManager`'s thermal status and headroom) and iOS
//! (`NSProcessInfo.thermalState`) say how hot the device is. As it warms, the game asks
//! less of it in steps - a lower frame limit, a smaller 3D picture - before the system has
//! to, and gives it back once the device has been cooler for a while. Battery saver and Low
//! Power Mode count as warm. `OMSI_NO_THERMAL_GUARD=1` turns it off.

// (on a computer the readings of the phones go unused)
#![cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]

use std::sync::Mutex;
use std::time::{Duration, Instant};

use omsi_thermal::Guard;
pub use omsi_thermal::{Heat, Limits, cap_fps};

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
            s.guard.reading_lost();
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
