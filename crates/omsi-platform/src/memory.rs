//! What the machine has and gives back: its physical memory, and freed heap pages returned to
//! the system.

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
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: a MEMORYSTATUSEX with its length set, as the call wants it
        unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
        (m.ullTotalPhys > 0).then_some(m.ullTotalPhys)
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
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: a MEMORYSTATUSEX with its length set, as the call wants it
        unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
        Some(m.ullAvailPhys)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", windows)))]
    {
        None
    }
}

/// Android is about to end apps for want of memory: since Android 14 it no longer says so.
/// At most once a minute, the time what was given up needs to show.
pub fn short_of_memory() -> bool {
    static TOLD: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if !cfg!(target_os = "android") || told.is_some_and(|t| t.elapsed().as_secs() < 60) {
        return false;
    }
    let (Some(free), Some(all)) = (available_memory(), physical_memory()) else {
        return false;
    };
    let short = nearly_full(free, all);
    if short {
        *told = Some(std::time::Instant::now());
    }
    short
}

fn nearly_full(available: u64, physical: u64) -> bool {
    available < physical / 12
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
