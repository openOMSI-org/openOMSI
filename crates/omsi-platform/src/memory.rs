//! What the machine has and gives back: its physical memory, and freed heap pages returned to
//! the system.

use std::time::{Duration, Instant};

/// Bytes of memory the machine has.
pub fn physical_memory() -> Option<u64> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        unsafe extern "C" {
            fn sysctlbyname(
                name: *const std::ffi::c_char,
                oldp: *mut std::ffi::c_void,
                oldlenp: *mut usize,
                newp: *mut std::ffi::c_void,
                newlen: usize,
            ) -> i32;
        }
        let mut v: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        // SAFETY: a u64 buffer of the size given, a nul-terminated name
        let r = unsafe {
            sysctlbyname(
                c"hw.memsize".as_ptr(),
                &mut v as *mut u64 as *mut std::ffi::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        (r == 0 && v > 0).then_some(v)
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // MemTotal in kB
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb * 1024)
    }
    #[cfg(windows)]
    {
        let all = windows_memory()?.ullTotalPhys;
        (all > 0).then_some(all)
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "linux",
        target_os = "android",
        windows
    )))]
    {
        None
    }
}

/// Bytes of memory the system can give programs now without swapping (Linux and Android:
/// `MemAvailable`; Windows: the physical memory available). None where it is not known.
pub fn available_memory() -> Option<u64> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        kb_field(&text, "MemAvailable:").map(|kb| kb * 1024)
    }
    #[cfg(windows)]
    {
        windows_memory().map(|m| m.ullAvailPhys)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", windows)))]
    {
        None
    }
}

#[cfg(windows)]
fn windows_memory() -> Option<windows::Win32::System::SystemInformation::MEMORYSTATUSEX> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a MEMORYSTATUSEX with its length set, as the call wants it
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m)
}

/// Bytes Windows still grants this process, RAM and page file together: past it an allocation
/// fails, and the game ends with it, however much RAM is free. None elsewhere.
pub fn grantable_memory() -> Option<u64> {
    #[cfg(windows)]
    {
        windows_memory().map(|m| m.ullAvailPageFile)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

static SHORTAGE: std::sync::Mutex<Shortage> = std::sync::Mutex::new(Shortage::NONE);

/// Android is about to end apps for want of memory (since Android 14 it no longer says so), or
/// Windows to refuse the game's next allocation.
/// At most once a minute, the time what was given up needs to show, and no more once giving up
/// did not help.
pub fn short_of_memory() -> bool {
    let (free, lasts) = match cfg!(target_os = "android") {
        true => (available_memory(), Duration::ZERO),
        // (a page file that grows by itself ends a shortage within seconds)
        false => (grantable_memory(), Duration::from_secs(4)),
    };
    let (Some(free), Some(all)) = (free, physical_memory()) else {
        return false;
    };
    let mut shortage = SHORTAGE.lock().unwrap_or_else(|e| e.into_inner());
    shortage.reading(Instant::now(), free, all, lasts)
}

/// Whether what was given up in a shortage may come back: on Windows, where another program can
/// cause one. Once only: a second shortage is the game's own.
pub fn memory_is_back() -> bool {
    let mut shortage = SHORTAGE.lock().unwrap_or_else(|e| e.into_inner());
    cfg!(windows) && shortage.over(Instant::now())
}

struct Shortage {
    since: Option<Instant>,
    read: Option<Instant>,
    /// When memory was given up last, and what was free then.
    told: Option<(Instant, u64)>,
    /// What was given up has not come back.
    held: bool,
    clear_since: Option<Instant>,
    given_back: bool,
}

impl Shortage {
    const NONE: Shortage = Shortage {
        since: None,
        read: None,
        told: None,
        held: false,
        clear_since: None,
        given_back: false,
    };
    const CLEAR: Duration = Duration::from_secs(120);
    /// Nobody read for longer (the game was in the background): what was before is old.
    const OLD: Duration = Duration::from_secs(15);

    fn reading(&mut self, now: Instant, free: u64, all: u64, lasts: Duration) -> bool {
        if self.read.replace(now).is_some_and(|t| now - t > Self::OLD) {
            (self.since, self.clear_since) = (None, None);
        }
        if !recovered(free, all) {
            self.clear_since = None;
        } else {
            self.told = None;
            if self.held {
                self.clear_since.get_or_insert(now);
            }
        }
        if !nearly_full(free, all) {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let last = self.told.map(|(at, free)| ((now - at).as_secs(), free));
        let tell = now - since >= lasts && give_up_more(last, free, all);
        if tell {
            self.told = Some((now, free));
            self.held = true;
        }
        tell
    }

    fn over(&mut self, now: Instant) -> bool {
        let over = !self.given_back && self.clear_since.is_some_and(|t| now - t >= Self::CLEAR);
        self.given_back |= over;
        self.held &= !over;
        over
    }
}

/// `last`: the seconds since memory was given up, and what was free then.
fn give_up_more(last: Option<(u64, u64)>, free: u64, physical: u64) -> bool {
    nearly_full(free, physical)
        && last.is_none_or(|(ago, then)| ago >= 60 && free > then + physical / 100)
}

/// Well clear of [`nearly_full`]: the next shortage is a new one.
fn recovered(available: u64, physical: u64) -> bool {
    available > 2 * little(physical)
}

pub fn nearly_full(available: u64, physical: u64) -> bool {
    available < little(physical)
}

fn little(physical: u64) -> u64 {
    let most = if cfg!(windows) {
        1_500_000_000
    } else {
        u64::MAX / 2
    };
    (physical / 12).min(most)
}

/// Bytes of memory this process holds in RAM (its resident set, `VmRSS`). Linux and Android
/// only; None elsewhere.
pub fn process_memory() -> Option<u64> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        kb_field(&text, "VmRSS:").map(|kb| kb * 1024)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        None
    }
}

/// The kB value of the `key` line of a `/proc` file (`MemAvailable:   123456 kB`).
#[cfg_attr(
    not(any(target_os = "linux", target_os = "android", test)),
    allow(dead_code)
)]
fn kb_field(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with(key))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// Give the heap's free pages back to the system, on a thread of its own (the allocator
/// keeps what was freed for later, and it counts as the game's memory until then).
pub fn release_free_memory() {
    #[cfg(target_os = "android")]
    {
        unsafe extern "C" {
            fn mallopt(option: i32, value: i32) -> i32;
        }
        let _ = std::thread::Builder::new()
            .name("heap relief".into())
            .spawn(|| {
                // SAFETY: M_PURGE (-101, Android 9 on) only returns free pages
                unsafe { mallopt(-101, 0) };
            });
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
        }
        let _ = std::thread::Builder::new()
            .name("heap relief".into())
            .spawn(|| {
                let t = std::time::Instant::now();
                // SAFETY: a null zone asks every malloc zone; the call only returns free pages
                let freed = unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
                if omsi_cfg::flags::OMSI_PROFILE.is_set() {
                    log::info!(
                        "heap: {:.0} MB of free pages given back in {:.0} ms",
                        freed as f64 / 1e6,
                        t.elapsed().as_secs_f64() * 1000.0
                    );
                }
            });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_phone_with_a_quarter_free_is_not_short() {
        let gb = 1 << 30;
        assert!(!super::nearly_full(gb * 3 / 2, 6 * gb));
        assert!(super::nearly_full(gb / 3, 6 * gb));
        assert!(super::recovered(gb * 3 / 2, 6 * gb));
        assert!(!super::recovered(gb * 3 / 4, 6 * gb), "barely better");
    }

    #[test]
    fn a_shortage_counts_when_it_lasts_and_what_it_took_comes_back_once() {
        use super::{Duration, Instant, Shortage};
        let gb = 1 << 30;
        let (low, high, lasts) = (gb, 6 * gb, Duration::from_secs(4));
        let mut s = Shortage::NONE;
        let start = Instant::now();
        let mut time = 0;
        let mut read = |s: &mut Shortage, free, secs: u64| {
            let mut told = false;
            for _ in 0..secs / 5 {
                time += 5;
                told |= s.reading(start + Duration::from_secs(time), free, 16 * gb, lasts);
            }
            (told, s.over(start + Duration::from_secs(time)))
        };
        assert_eq!(read(&mut s, low, 5), (false, false), "one reading");
        assert_eq!(read(&mut s, high, 300), (false, false), "over by itself");
        assert_eq!(read(&mut s, low, 10), (true, false), "it lasts");
        assert_eq!(read(&mut s, high, 60), (false, false));
        assert_eq!(read(&mut s, 2 * gb, 5), (false, false), "a dip");
        assert_eq!(read(&mut s, high, 60), (false, false));
        assert_eq!(read(&mut s, high, 70), (false, true), "clear long enough");
        assert_eq!(read(&mut s, high, 5), (false, false), "once");
        assert_eq!(read(&mut s, low, 10), (true, false));
        assert_eq!(read(&mut s, high, 300), (false, false), "not again");
    }

    #[test]
    fn a_reading_from_before_the_background_does_not_count() {
        use super::{Duration, Instant, Shortage};
        let gb = 1 << 30;
        let mut s = Shortage::NONE;
        let start = Instant::now();
        let mut low = |secs| {
            let now = start + Duration::from_secs(secs);
            s.reading(now, gb, 16 * gb, Duration::from_secs(4))
        };
        assert!(!low(0));
        assert!(!low(600));
        assert!(low(605));
    }

    #[cfg(windows)]
    #[test]
    fn a_big_windows_pc_with_two_gigabytes_left_is_not_short() {
        let gb = 1 << 30;
        assert!(!super::nearly_full(2 * gb, 64 * gb));
        assert!(super::nearly_full(gb, 64 * gb));
        assert!(super::recovered(3 * gb, 64 * gb));
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_what_it_still_grants() {
        let all = super::physical_memory().unwrap();
        assert!(super::available_memory().is_some_and(|free| free > 0 && free <= all));
        assert!(super::grantable_memory().is_some_and(|free| free > 0));
    }

    #[test]
    fn a_phone_another_app_fills_is_asked_for_memory_once() {
        let mb = 1u64 << 20;
        let more = |last, free| super::give_up_more(last, free * mb, 6000 * mb);
        assert!(more(None, 300));
        assert!(!more(Some((59, 300 * mb)), 450), "too early to tell");
        assert!(more(Some((60, 300 * mb)), 450), "it helped, and not enough");
        assert!(!more(Some((600, 300 * mb)), 310), "it did not help");
        assert!(!more(None, 1500));
    }

    #[test]
    fn proc_fields_are_read_in_kb() {
        let meminfo =
            "MemTotal:       32768000 kB\nMemFree:  100 kB\nMemAvailable:    2048000 kB\n";
        assert_eq!(super::kb_field(meminfo, "MemAvailable:"), Some(2_048_000));
        assert_eq!(super::kb_field(meminfo, "MemTotal:"), Some(32_768_000));
        assert_eq!(
            super::kb_field("VmRSS:\t  51200 kB\n", "VmRSS:"),
            Some(51_200)
        );
        assert_eq!(super::kb_field(meminfo, "VmRSS:"), None);
    }
}
