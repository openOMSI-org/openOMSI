//! OMSI 2 from the player's own Steam account.
//!
//! Native authentication and content downloads are available for legitimately owned content.
//!
//! The launcher shows a QR code, the player scans it with the Steam mobile app and approves,
//! and the OMSI 2 they own (the base game and the DLC on their account) is downloaded from
//! Steam's content servers into the openOMSI content folder. It is what Steam itself does
//! for the Windows client, done natively: no Steam client, no Windows. A phone cannot scan its
//! own screen, so there the player signs in with the account's name and password ([`password`]).
//!
//! The steps, each in its own module:
//!
//! 1. [`cm`] - a WebSocket to a Steam connection manager.
//! 2. [`auth`] - the QR sign-in (`Authentication.BeginAuthSessionViaQR`), then a logon with
//!    the refresh token it gives (kept for the next time).
//! 3. [`apps`] - the account's licences, the apps and depots in them (PICS), the depots of
//!    OMSI 2 and its DLC, their keys and the manifest request codes.
//! 4. [`download`] - the manifests and chunks from the content servers, decrypted with the
//!    depot keys and written into the folder; what is already there is checked, not fetched.
//!
//! Nothing is sent anywhere but Valve's own servers.

pub mod apps;
pub mod auth;
pub mod cm;
pub mod content;
pub mod download;
pub mod kv;
pub mod password;
pub mod proto;

pub use apps::Depot;
pub use auth::{Account, Login, Poll};
pub use cm::Cm;
pub use download::{Cdn, DepotJob, Progress, Report};

use anyhow::{Result, bail};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// OMSI 2's Steam app.
pub const OMSI2_APP: u32 = 252530;

/// Maintainer-controlled availability switch. Set to false in a reviewed change if
/// Valve requests suspension or a security issue requires it. No user override.
pub const CONTENT_DOWNLOADS_ENABLED: bool = true;
pub const CONTENT_DOWNLOADS_DISABLED_REASON: &str = "Steam content downloads are temporarily disabled pending Valve authorization. Import an existing legitimate OMSI 2 installation instead.";

/// Reject native Steam network activity before opening a connection or starting a job.
pub fn ensure_content_downloads_enabled() -> Result<()> {
    check_content_downloads_enabled(CONTENT_DOWNLOADS_ENABLED)
}

fn check_content_downloads_enabled(enabled: bool) -> Result<()> {
    if !enabled {
        bail!(CONTENT_DOWNLOADS_DISABLED_REASON);
    }
    Ok(())
}

/// What to download by default: every owned depot that is not a language depot, and the
/// language depots of `language` (Steam's names: "english", "german", ...).
pub fn default_selection(depots: &[Depot], language: &str) -> Vec<Depot> {
    depots
        .iter()
        .filter(|d| {
            d.owned
                && d.language
                    .as_deref()
                    .is_none_or(|l| l.eq_ignore_ascii_case(language))
        })
        .cloned()
        .collect()
}

/// What to download: the owned depots of the base game and of the DLC in `dlc`, every
/// non-language depot and the language depots of `language`.
pub fn selection(depots: &[Depot], language: &str, dlc: &[u32]) -> Vec<Depot> {
    default_selection(depots, language)
        .into_iter()
        .filter(|d| d.dlc_app.is_none_or(|a| dlc.contains(&a)))
        .collect()
}

/// What happens during a QR sign-in, for whoever shows it.
pub enum LoginEvent<'a> {
    /// A code to show (the first, or a new one that replaces the one shown: Steam only
    /// takes the newest).
    Code(&'a str),
    /// The Steam app has scanned the code and asks the player to approve.
    Scanned,
    /// Steam took the password; the ways it lets the player confirm (none: it asks nothing).
    Guard(&'a [password::Guard]),
    /// Steam did not take the Steam Guard code.
    WrongCode,
}

/// How long a sign-in may wait for the player.
const LOGIN_TIME: Duration = Duration::from_secs(15 * 60);

/// The whole QR sign-in: shows codes through `on` until the player approves in the Steam
/// app, for up to 15 minutes or until `cancel` is set. An expired sign-in takes a new code.
pub fn qr_login(
    device: &str,
    cancel: &AtomicBool,
    mut on: impl FnMut(LoginEvent),
) -> Result<Account> {
    let started = Instant::now();
    loop {
        let mut cm = Cm::connect()?;
        let mut login = auth::begin_qr(&mut cm, device)?;
        on(LoginEvent::Code(&login.url));
        match wait_approval(cm, &mut login, started, cancel, |_, _| Ok(()), &mut on) {
            Err(e) if e.is::<cm::ServiceError>() => {}
            r => return r,
        }
    }
}

/// The whole sign-in with a name and a password: `on` says how Steam wants it confirmed,
/// `code` gives the Steam Guard code once the player has typed one.
pub fn password_login(
    device: &str,
    name: &str,
    password: &str,
    cancel: &AtomicBool,
    mut code: impl FnMut() -> Option<String>,
    mut on: impl FnMut(LoginEvent),
) -> Result<Account> {
    let started = Instant::now();
    let mut cm = Cm::connect()?;
    let (mut login, guard) =
        password::begin(&mut cm, device, name, password).map_err(password::begin_error)?;
    on(LoginEvent::Guard(&guard.ways));
    // (kept until Steam has answered: the connection may go away in between)
    let mut typed: Option<String> = None;
    let send = |cm: &mut Cm, login: &Login| {
        typed = typed.take().or_else(&mut code);
        if let Some(c) = &typed {
            if !guard.send_code(cm, login, c)? {
                on(LoginEvent::WrongCode);
            }
            typed = None;
        }
        Ok(())
    };
    wait_approval(cm, &mut login, started, cancel, send, |_| {}).map_err(password::wait_error)
}

/// Asks Steam about a sign-in until it is approved; `each` runs about once a second.
///
/// Steam drops a connection that is not logged on after a minute, and a phone drops it while
/// the player is in the Steam app, but the sign-in lives on at Steam: a new connection asks
/// about the same one. Only an answer of Steam ends it.
fn wait_approval(
    mut cm: Cm,
    login: &mut Login,
    started: Instant,
    cancel: &AtomicBool,
    mut each: impl FnMut(&mut Cm, &Login) -> Result<()>,
    mut on: impl FnMut(LoginEvent),
) -> Result<Account> {
    let mut scanned = false;
    let mut next = Instant::now() + login.interval;
    loop {
        if cancel.load(Ordering::Relaxed) {
            cm.close();
            bail!("the sign-in was cancelled");
        }
        if started.elapsed() > LOGIN_TIME {
            bail!("no sign-in in 15 minutes");
        }
        let left = next.saturating_duration_since(Instant::now());
        let step = cm
            .idle(left.min(Duration::from_secs(1)))
            .and_then(|_| each(&mut cm, login));
        if step.is_ok() && Instant::now() < next {
            continue;
        }
        next = Instant::now() + login.interval;
        match step.and_then(|_| auth::poll(&mut cm, login)) {
            Ok(Poll::Waiting(true)) if !scanned => on(LoginEvent::Code(&login.url)),
            Ok(Poll::Waiting(_)) => {}
            Ok(Poll::Scanned) => {
                if !scanned {
                    on(LoginEvent::Scanned);
                }
                scanned = true;
            }
            Ok(Poll::Done(a)) => {
                cm.close();
                return Ok(a);
            }
            Err(e) if cm::lost(&e) => match Cm::connect() {
                Ok(c) => {
                    cm = c;
                    next = Instant::now();
                }
                Err(_) => std::thread::sleep(Duration::from_secs(1)),
            },
            Err(e) => return Err(e),
        }
    }
}

/// A QR code as an SVG picture (black on white, with its quiet zone).
pub fn qr_svg(text: &str) -> Result<String> {
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let n = qr.size();
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-4 -4 {0} {0}\" shape-rendering=\"crispEdges\"><rect x=\"-4\" y=\"-4\" width=\"{0}\" height=\"{0}\" fill=\"#fff\"/><path fill=\"#000\" d=\"",
        n + 8
    );
    for y in 0..n {
        for x in 0..n {
            if qr.get_module(x, y) {
                out.push_str(&format!("M{x},{y}h1v1h-1z"));
            }
        }
    }
    out.push_str("\"/></svg>");
    Ok(out)
}

/// A Steam `EResult` by name, for messages.
pub fn eresult_name(r: i32) -> String {
    let name = match r {
        1 => "OK",
        2 => "Fail",
        3 => "NoConnection",
        5 => "InvalidPassword",
        6 => "LoggedInElsewhere",
        8 => "InvalidParam",
        9 => "FileNotFound",
        10 => "Busy",
        15 => "AccessDenied",
        16 => "Timeout",
        20 => "ServiceUnavailable",
        26 => "Revoked",
        27 => "Expired",
        34 => "LogonSessionReplaced",
        84 => "RateLimitExceeded",
        _ => return format!("EResult {r}"),
    };
    format!("{name}, {r}")
}

/// A logged-on session: what the launcher holds between the sign-in and the download.
pub struct Session {
    pub cm: Cm,
    pub owned: apps::Owned,
}

impl Session {
    /// Logs on with a saved sign-in.
    pub fn logon(account: &Account) -> Result<Self> {
        let mut cm = Cm::connect()?;
        auth::logon(&mut cm, account)?;
        Self::after_logon(cm)
    }

    /// Logs on anonymously (public data and free depots only).
    pub fn anonymous() -> Result<Self> {
        let mut cm = Cm::connect()?;
        auth::logon_anonymous(&mut cm)?;
        // (no licence list comes for an anonymous logon: it has package 17906, Steam's one
        // for anonymous downloads)
        let owned = apps::owned(
            &mut cm,
            &[apps::License {
                package_id: 17906,
                access_token: 0,
            }],
        )?;
        Ok(Self { cm, owned })
    }

    fn after_logon(mut cm: Cm) -> Result<Self> {
        let licenses = apps::licenses(&mut cm)?;
        let owned = apps::owned(&mut cm, &licenses)?;
        Ok(Self { cm, owned })
    }

    /// The depots of an app and its DLC (owned or not, see `Depot::owned`).
    pub fn depots(&mut self, app_id: u32) -> Result<Vec<Depot>> {
        apps::depots(&mut self.cm, app_id, &self.owned)
    }

    /// Fetches the keys and manifests of the chosen depots and the list of content servers:
    /// everything the download needs, which then runs without the connection.
    pub fn prepare(&mut self, depots: &[Depot]) -> Result<(Cdn, Vec<DepotJob>)> {
        let cdn = Cdn::new(download::content_servers(&mut self.cm)?);
        let mut jobs = Vec::new();
        for d in depots {
            let key = apps::depot_key(&mut self.cm, d.app_id, d.depot_id)?;
            let code = apps::manifest_request_code(&mut self.cm, d.app_id, d.depot_id, d.manifest)?;
            let manifest = cdn.manifest(d.depot_id, d.manifest, code, &key)?;
            jobs.push(DepotJob {
                depot_id: d.depot_id,
                manifest,
                key,
            });
        }
        Ok((cdn, jobs))
    }
}

#[cfg(test)]
mod suspension_tests {
    #[test]
    fn availability_guard_accepts_enabled_and_rejects_disabled() {
        assert!(super::check_content_downloads_enabled(true).is_ok());
        let error = super::check_content_downloads_enabled(false).unwrap_err();
        assert_eq!(error.to_string(), super::CONTENT_DOWNLOADS_DISABLED_REASON);
    }

    #[test]
    fn native_client_rejects_connections_before_network_io_when_suspended() {
        if super::CONTENT_DOWNLOADS_ENABLED {
            return;
        }
        let error = match super::Cm::connect() {
            Ok(_) => panic!("suspended native client opened a connection"),
            Err(error) => error,
        };
        assert_eq!(error.to_string(), super::CONTENT_DOWNLOADS_DISABLED_REASON);
    }
}
