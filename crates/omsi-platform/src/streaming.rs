//! Whether a streaming program runs on this computer. The names stay here: nothing is sent,
//! logged or kept.

const PROGRAMS: [&str; 6] = [
    "obs",
    "obs32",
    "obs64",
    "streamlabs desktop",
    // (Streamlabs Desktop kept this name on Windows)
    "streamlabs obs",
    "tiktok live studio",
];

pub fn program_running() -> bool {
    process_names().iter().any(|n| is_streaming(n))
}

fn is_streaming(process: &str) -> bool {
    let name = process.trim().to_ascii_lowercase();
    PROGRAMS.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

#[cfg(windows)]
fn process_names() -> Vec<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut names = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(list, &mut e).is_ok();
        while more {
            let end = e.szExeFile.iter().position(|c| *c == 0);
            let name = &e.szExeFile[..end.unwrap_or(e.szExeFile.len())];
            names.push(String::from_utf16_lossy(name));
            more = Process32NextW(list, &mut e).is_ok();
        }
        let _ = CloseHandle(list);
    }
    names
}

#[cfg(target_os = "linux")]
fn process_names() -> Vec<String> {
    let Ok(list) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    list.flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .collect()
}

/// Empty in the App Store's sandbox, which hides the other programs.
#[cfg(target_os = "macos")]
fn process_names() -> Vec<String> {
    let mut pids = vec![0i32; 8192];
    let bytes = (pids.len() * size_of::<i32>()) as i32;
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(n.max(0) as usize);
    pids.into_iter()
        .map(|pid| {
            let mut name = [0u8; 256];
            let n = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32) };
            String::from_utf8_lossy(&name[..n.max(0) as usize]).into_owned()
        })
        .collect()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn process_names() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_programs_are_told_by_their_name() {
        for name in [
            "obs64.exe",
            "obs\n",
            "OBS",
            "Streamlabs OBS.exe",
            "TikTok LIVE Studio.exe",
        ] {
            assert!(is_streaming(name), "{name}");
        }
        for name in ["", "obsidian.exe", "obs-browser-page.exe", "openomsi.exe"] {
            assert!(!is_streaming(name), "{name}");
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn this_test_is_among_the_programs_running() {
        let me = std::env::current_exe().unwrap();
        // (Linux keeps 15 letters of a name)
        let me: String = me
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .chars()
            .take(15)
            .collect();
        assert!(process_names().iter().any(|n| n.starts_with(&me)), "{me}");
    }
}
