//! Web pages in the system's browser.

/// The command that opens a web page with its whole address.
#[cfg(windows)]
pub fn browser(url: &str) -> std::process::Command {
    let mut c = std::process::Command::new("rundll32");
    c.arg("url.dll,FileProtocolHandler").arg(url);
    c
}

/// Open a web page in the system's browser.
pub fn open_url(url: &str) {
    #[cfg(target_os = "android")]
    let _ = crate::android::hooks().map(|h| (h.open_url)(url));
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = browser(url).spawn();
    #[cfg(target_os = "ios")]
    {
        // (the Swift app's UIApplication.open, linked into the same program, see omsi-app's
        // `apple.rs`)
        unsafe extern "C" {
            fn openomsi_swift_open_url(url: *const std::ffi::c_char);
        }
        if let Ok(u) = std::ffi::CString::new(url) {
            // SAFETY: a nul-terminated string the call only reads
            unsafe { openomsi_swift_open_url(u.as_ptr()) }
        }
    }
    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}
