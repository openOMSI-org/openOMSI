//! WebView2 runtimes older than the SDK the launcher is built with (#5088).
//!
//! An environment asks for the SDK's own runtime version at least, and Windows then refuses
//! the window on an installed runtime that is older - so every update of the web view crates
//! asked players who keep an older WebView2 to update it. The window needs nothing that new:
//! where the installed runtime is older, it gets an environment that asks for that version.

/// What wry gives an environment of its own (the window's options do not reach this one).
#[cfg(windows)]
const ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";

/// The version to ask for instead of `wanted`, the SDK's: the `installed` one when it is older.
/// None: the SDK's will do (or the installed one is not a version at all).
#[cfg_attr(not(windows), allow(dead_code))]
fn older(installed: &str, wanted: &str) -> Option<String> {
    // ("144.0.3719.82", with the channel's name behind it for a preview)
    let parts = |v: &str| -> Option<Vec<u32>> {
        let number = v.split_whitespace().next()?;
        number.split('.').map(|p| p.parse().ok()).collect()
    };
    let (have, want) = (parts(installed)?, parts(wanted)?);
    (have < want).then(|| installed.to_string())
}

/// An environment for an older installed runtime, with its profile in `data` and the browser
/// arguments `args` (None: the usual ones). None when the installed runtime is new enough, or
/// refuses this too: the window is then opened the usual way.
#[cfg(windows)]
pub fn environment(
    data: &std::path::Path,
    args: Option<&str>,
) -> Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString,
        ICoreWebView2EnvironmentOptions,
    };
    use webview2_com::{
        CoTaskMemPWSTR, CoreWebView2EnvironmentOptions,
        CreateCoreWebView2EnvironmentCompletedHandler,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    let mut found = PWSTR::null();
    // SAFETY: the string is allocated by the call and freed by `CoTaskMemPWSTR`
    unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut found) }.ok()?;
    let installed = CoTaskMemPWSTR::from(found).to_string();
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: the options are this thread's own until they are handed over below
    let version = unsafe { older(&installed, options.target_compatible_browser_version()) }?;
    omsi_launcher_lib::log_to_file(&format!(
        "webview: WebView2 {version} is older than the launcher was built for, using it as it is"
    ));
    unsafe {
        options.set_target_compatible_browser_version(version);
        options.set_additional_browser_arguments(args.unwrap_or(ARGS).to_string());
    }
    let data = HSTRING::from(data);
    let (tx, rx) = std::sync::mpsc::channel();
    let made = CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &data,
                &ICoreWebView2EnvironmentOptions::from(options),
                &handler,
            )
            .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error, environment| {
            error?;
            let _ = tx.send(environment);
            Ok(())
        }),
    );
    if let Err(e) = made {
        omsi_launcher_lib::log_to_file(&format!("webview: no environment for it: {e:?}"));
        return None;
    }
    rx.try_recv().ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::older;

    #[test]
    fn only_an_older_runtime_is_asked_for_by_its_own_version() {
        let sdk = "145.0.3800.47";
        for old in [
            "144.0.3719.82",
            "145.0.3800.46",
            "109.0.1518.140",
            "99.0.1.0",
        ] {
            assert_eq!(older(old, sdk).as_deref(), Some(old));
        }
        for new in ["145.0.3800.47", "145.0.3800.100", "146.0.1.0", "1000.0.0.0"] {
            assert_eq!(older(new, sdk), None, "{new}");
        }
        assert_eq!(
            older("144.0.3719.82 beta", sdk).as_deref(),
            Some("144.0.3719.82 beta")
        );
        assert_eq!(older("", sdk), None);
        assert_eq!(older("unknown", sdk), None);
    }
}
