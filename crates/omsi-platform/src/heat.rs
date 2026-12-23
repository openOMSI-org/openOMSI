//! How hot a phone is, and the frame limit that lets it cool down.

use std::sync::Mutex;
use std::time::Instant;

/// `AThermal_getCurrentThermalStatus` (Android 11 and later, looked up at run time: the app
/// runs from Android 8).
#[cfg(target_os = "android")]
pub fn status() -> &'static str {
    use std::ffi::c_void;
    type Acquire = unsafe extern "C" fn() -> *mut c_void;
    type Status = unsafe extern "C" fn(*mut c_void) -> i32;
    static MANAGER: std::sync::OnceLock<Option<(usize, Status)>> = std::sync::OnceLock::new();
    // SAFETY: both symbols have these signatures in the NDK, and the manager is never freed
    let found = MANAGER.get_or_init(|| unsafe {
        let lib = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW);
        if lib.is_null() {
            return None;
        }
        let acquire = libc::dlsym(lib, c"AThermal_acquireManager".as_ptr());
        let status = libc::dlsym(lib, c"AThermal_getCurrentThermalStatus".as_ptr());
        if acquire.is_null() || status.is_null() {
            return None;
        }
        let manager = std::mem::transmute::<*mut c_void, Acquire>(acquire)();
        let status = std::mem::transmute::<*mut c_void, Status>(status);
        (!manager.is_null()).then_some((manager as usize, status))
    });
    let Some((manager, status)) = *found else {
        return "unknown";
    };
    // SAFETY: the manager came from `AThermal_acquireManager`
    match unsafe { status(manager as *mut c_void) } {
        0 => "none",
        1 => "light",
        2 => "moderate",
        3 => "severe",
        4 => "critical",
        5 => "emergency",
        6 => "shutdown",
        _ => "unknown",
    }
}

/// The frame limit `asked` for (0, or 1000 and more: none), lower while the phone is hot by
/// `read`, asked every five seconds.
pub fn frame_limit(asked: u32, read: impl FnOnce() -> &'static str) -> u32 {
    static STATE: Mutex<Option<(Instant, &'static str)>> = Mutex::new(None);
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.is_none_or(|(at, _)| at.elapsed().as_secs() >= 5) {
        let now = read();
        if state.map(|s| hot(s.1)).unwrap_or(false) != hot(now) {
            log::info!("the phone's heat is \"{now}\": the frame limit follows");
        }
        *state = Some((Instant::now(), now));
    }
    limit_in(asked, state.map_or("", |s| s.1))
}

/// A state in which Android ("severe") or iOS ("serious") slows the chip down.
fn hot(state: &str) -> bool {
    matches!(
        state,
        "severe" | "serious" | "critical" | "emergency" | "shutdown"
    )
}

fn limit_in(asked: u32, state: &str) -> u32 {
    if hot(state) && !(1..=30).contains(&asked) {
        30
    } else {
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::limit_in;

    #[test]
    fn only_a_hot_phone_draws_fewer_frames() {
        for cool in ["none", "moderate", "nominal", "fair", "unknown", ""] {
            assert_eq!(limit_in(60, cool), 60);
            assert_eq!(limit_in(0, cool), 0);
        }
        for hot in ["severe", "serious", "critical"] {
            assert_eq!(limit_in(60, hot), 30);
            assert_eq!(limit_in(0, hot), 30);
            assert_eq!(limit_in(1000, hot), 30);
            assert_eq!(limit_in(24, hot), 24);
        }
    }
}
