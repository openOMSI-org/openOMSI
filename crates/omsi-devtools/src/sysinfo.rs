//! What the game runs on and what it is: the build, the system, the machine, its processor,
//! memory, disk, graphics card and screen. What the system has to be asked for (a program
//! run, a file read) is gathered on a thread of its own once; the game adds what it knows
//! (its version and commit, the graphics card it opened, the window's screen).

use std::sync::{Arc, Mutex};

/// (section, name, value), in the order they were found.
pub type Facts = Vec<(String, String, String)>;

#[derive(Clone, Default)]
pub struct SysInfo {
    facts: Arc<Mutex<Facts>>,
}

impl SysInfo {
    /// Starts gathering (a thread asks the system).
    pub fn new() -> SysInfo {
        let s = SysInfo::default();
        let out = s.facts.clone();
        let spawned = std::thread::Builder::new()
            .name("devtools sysinfo".into())
            .spawn(move || {
                let mut found = Vec::new();
                gather(&mut |sec: &str, k: &str, v: String| {
                    found.push((sec.to_string(), k.to_string(), v))
                });
                let mut f = out.lock().unwrap_or_else(|e| e.into_inner());
                for x in found {
                    put(&mut f, x.0, x.1, x.2);
                }
            });
        if let Err(e) = spawned {
            log::warn!("devtools: system information: {e}");
        }
        s
    }

    /// A fact of the game's (replaces one of the same section and name).
    pub fn set(&self, section: &str, name: &str, value: impl Into<String>) {
        let mut f = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        put(&mut f, section.into(), name.into(), value.into());
    }

    pub fn facts(&self) -> Facts {
        let f = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        let order = [
            "Build", "System", "Device", "CPU", "Memory", "GPU", "Display", "Disk", "Process",
        ];
        let mut out = f.clone();
        out.sort_by_key(|(s, _, _)| order.iter().position(|o| o == s).unwrap_or(order.len()));
        out
    }

    /// Everything as text (for the clipboard and bug reports).
    pub fn text(&self) -> String {
        let mut out = String::new();
        let mut last = String::new();
        for (s, k, v) in self.facts() {
            if s != last {
                out.push_str(&format!("[{s}]\n"));
                last = s.clone();
            }
            out.push_str(&format!("{k}: {v}\n"));
        }
        out
    }
}

fn put(f: &mut Facts, s: String, k: String, v: String) {
    match f.iter_mut().find(|x| x.0 == s && x.1 == k) {
        Some(x) => x.2 = v,
        None => f.push((s, k, v)),
    }
}

fn gather(add: &mut dyn FnMut(&str, &str, String)) {
    add(
        "Build",
        "Target",
        format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
    );
    add(
        "Build",
        "Profile",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
        .into(),
    );
    add("Build", "Crate version", env!("CARGO_PKG_VERSION").into());
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    add("CPU", "Threads", threads.to_string());
    add("Process", "Id", std::process::id().to_string());
    if let Ok(exe) = std::env::current_exe() {
        add("Process", "Program", exe.display().to_string());
    }
    if let Ok(d) = std::env::current_dir() {
        add("Process", "Working folder", d.display().to_string());
    }
    kernel(add);
    platform(add);
    disk(add);
}

#[cfg(unix)]
fn kernel(add: &mut dyn FnMut(&str, &str, String)) {
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut u) } == 0 {
        let s = |a: &[libc::c_char]| {
            let b: Vec<u8> = a
                .iter()
                .take_while(|c| **c != 0)
                .map(|c| *c as u8)
                .collect();
            String::from_utf8_lossy(&b).into_owned()
        };
        add(
            "System",
            "Kernel",
            format!("{} {}", s(&u.sysname), s(&u.release)),
        );
        add("Device", "Host", s(&u.nodename));
    }
}

#[cfg(not(unix))]
fn kernel(_: &mut dyn FnMut(&str, &str, String)) {}

#[cfg(target_os = "macos")]
fn sysctl(name: &str) -> Option<Vec<u8>> {
    let c = std::ffi::CString::new(name).ok()?;
    let mut len: libc::size_t = 0;
    let r = unsafe {
        libc::sysctlbyname(
            c.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 || len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    let r = unsafe {
        libc::sysctlbyname(
            c.as_ptr(),
            buf.as_mut_ptr() as *mut libc::c_void,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0).then(|| {
        buf.truncate(len);
        buf
    })
}

#[cfg(target_os = "macos")]
fn sysctl_text(name: &str) -> Option<String> {
    let b = sysctl(name)?;
    let s = String::from_utf8_lossy(&b)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(target_os = "macos")]
fn sysctl_u64(name: &str) -> Option<u64> {
    let b = sysctl(name)?;
    match b.len() {
        8 => Some(u64::from_ne_bytes(b.try_into().ok()?)),
        4 => Some(u32::from_ne_bytes(b.try_into().ok()?) as u64),
        _ => None,
    }
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
}

#[cfg(target_os = "macos")]
fn platform(add: &mut dyn FnMut(&str, &str, String)) {
    if let Some(v) = run("sw_vers", &["-productVersion"]) {
        let build = run("sw_vers", &["-buildVersion"]).unwrap_or_default();
        add(
            "System",
            "OS",
            format!("macOS {} ({})", v.trim(), build.trim()),
        );
    }
    if let Some(m) = sysctl_text("hw.model") {
        add("Device", "Model id", m);
    }
    // (the marketing name, as About This Mac has it)
    if let Some(t) = run(
        "system_profiler",
        &["SPHardwareDataType", "-detailLevel", "mini"],
    ) {
        for l in t.lines().map(str::trim) {
            for (k, name) in [
                ("Model Name:", "Model"),
                ("Chip:", "Chip"),
                ("Model Number:", "Model number"),
            ] {
                if let Some(v) = l.strip_prefix(k) {
                    add("Device", name, v.trim().to_string());
                }
            }
        }
    }
    if let Some(c) = sysctl_text("machdep.cpu.brand_string") {
        add("CPU", "Name", c);
    }
    if let Some(p) = sysctl_u64("hw.physicalcpu") {
        add("CPU", "Cores", p.to_string());
    }
    if let (Some(pc), Some(ec)) = (
        sysctl_u64("hw.perflevel0.physicalcpu"),
        sysctl_u64("hw.perflevel1.physicalcpu"),
    ) {
        add(
            "CPU",
            "Performance / efficiency cores",
            format!("{pc} / {ec}"),
        );
    }
    if let Some(m) = sysctl_u64("hw.memsize") {
        add("Memory", "Installed", gb(m));
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn platform(add: &mut dyn FnMut(&str, &str, String)) {
    if let Ok(s) = std::fs::read_to_string("/etc/os-release") {
        if let Some(l) = s.lines().find(|l| l.starts_with("PRETTY_NAME=")) {
            add(
                "System",
                "OS",
                l.trim_start_matches("PRETTY_NAME=")
                    .trim_matches('"')
                    .to_string(),
            );
        }
    }
    let read = |p: &str| {
        std::fs::read_to_string(p)
            .ok()
            .map(|s| s.trim().to_string())
    };
    let vendor = read("/sys/devices/virtual/dmi/id/sys_vendor").unwrap_or_default();
    if let Some(m) = read("/sys/devices/virtual/dmi/id/product_name") {
        add(
            "Device",
            "Model",
            format!("{vendor} {m}").trim().to_string(),
        );
    }
    if let Ok(c) = std::fs::read_to_string("/proc/cpuinfo") {
        if let Some(l) = c
            .lines()
            .find(|l| l.starts_with("model name") || l.starts_with("Hardware"))
        {
            add(
                "CPU",
                "Name",
                l.split(':').nth(1).unwrap_or("").trim().to_string(),
            );
        }
    }
    if let Ok(m) = std::fs::read_to_string("/proc/meminfo") {
        if let Some(kb) = m
            .lines()
            .find(|l| l.starts_with("MemTotal:"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
        {
            add("Memory", "Installed", gb(kb * 1024));
        }
    }
}

#[cfg(windows)]
fn platform(add: &mut dyn FnMut(&str, &str, String)) {
    if let Ok(c) = std::env::var("PROCESSOR_IDENTIFIER") {
        add("CPU", "Name", c);
    }
    let ps = |q: &str| run("powershell", &["-NoProfile", "-Command", q]);
    if let Some(t) = ps(
        "(Get-CimInstance Win32_OperatingSystem).Caption + ' ' + (Get-CimInstance Win32_OperatingSystem).Version",
    ) {
        add("System", "OS", t.trim().to_string());
    }
    if let Some(t) = ps(
        "$c=Get-CimInstance Win32_ComputerSystem; $c.Manufacturer + ' ' + $c.Model + '|' + $c.TotalPhysicalMemory",
    ) {
        let (model, mem) = t.trim().split_once('|').unwrap_or((t.trim(), ""));
        add("Device", "Model", model.to_string());
        if let Ok(b) = mem.trim().parse::<u64>() {
            add("Memory", "Installed", gb(b));
        }
    }
    if let Some(t) = ps("(Get-CimInstance Win32_Processor | Select-Object -First 1).Name") {
        add("CPU", "Name", t.trim().to_string());
    }
    if let Some(t) = ps(
        "Get-PhysicalDisk | ForEach-Object { $_.FriendlyName + ' (' + $_.MediaType + ', ' + [math]::Round($_.Size/1GB) + ' GB)' }",
    ) {
        for (k, l) in t.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            add("Disk", &format!("Drive {k}"), l.trim().to_string());
        }
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "android",
    windows
)))]
fn platform(_: &mut dyn FnMut(&str, &str, String)) {}

#[cfg(unix)]
fn disk(add: &mut dyn FnMut(&str, &str, String)) {
    let home = std::env::var_os("HOME").unwrap_or_else(|| "/".into());
    if let Ok(c) = std::ffi::CString::new(home.to_string_lossy().as_bytes()) {
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0 {
            let unit = s.f_frsize as u64;
            add(
                "Disk",
                "Home volume",
                format!(
                    "{} free of {}",
                    gb(s.f_bavail as u64 * unit),
                    gb(s.f_blocks as u64 * unit)
                ),
            );
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(t) = run("diskutil", &["info", "/"]) {
        for l in t.lines().map(str::trim) {
            for (k, name) in [
                ("Device / Media Name:", "Device"),
                ("Solid State:", "Solid state"),
                ("Protocol:", "Protocol"),
                ("File System Personality:", "File system"),
            ] {
                if let Some(v) = l.strip_prefix(k) {
                    add("Disk", name, v.trim().to_string());
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(dir) = std::fs::read_dir("/sys/block") {
        for e in dir.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("loop") || n.starts_with("ram") || n.starts_with("zram") {
                continue;
            }
            let p = e.path();
            let model = std::fs::read_to_string(p.join("device/model")).unwrap_or_default();
            let rot = std::fs::read_to_string(p.join("queue/rotational")).unwrap_or_default();
            let kind = if rot.trim() == "0" {
                "solid state"
            } else {
                "rotating"
            };
            add("Disk", &n, format!("{} ({kind})", model.trim()));
        }
    }
}

#[cfg(not(unix))]
fn disk(_: &mut dyn FnMut(&str, &str, String)) {}
