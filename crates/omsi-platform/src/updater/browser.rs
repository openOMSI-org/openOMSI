//! Web pages in the system's browser.

/// The command that opens a web page with its whole address.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn browser(url: &str) -> std::process::Command {
    let mut c = std::process::Command::new(if cfg!(windows) {
        "rundll32"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    if cfg!(windows) {
        c.arg("url.dll,FileProtocolHandler");
    }
    c.arg(url);
    c
}

/// Open a web page in the system's browser.
pub fn open_url(url: &str) {
    #[cfg(target_os = "android")]
    let _ = crate::android::hooks().map(|h| (h.open_url)(url));
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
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
}
