//! Signing in: a QR code the Steam mobile app scans (`Authentication.BeginAuthSessionViaQR`)
//! or, on a phone that has nothing to scan its own screen with, the account's name and password
//! (`password`), then a logon with the refresh token it gives. The token is kept to log on
//! again; a password never is.

use crate::cm::{Cm, PROTOCOL_VERSION, emsg};
use crate::proto::{Msg, Writer};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `EAuthTokenPlatformType::SteamClient`: a token a CM logon accepts.
pub(crate) const PLATFORM_STEAM_CLIENT: u64 = 1;
/// `EOSType::Windows10`: what the logon says it runs on (OMSI's depots are Windows ones).
const OS_TYPE: i32 = 16;

/// A sign-in waiting to be approved.
#[derive(Debug, Clone)]
pub struct Login {
    pub(crate) client_id: u64,
    pub(crate) request_id: Vec<u8>,
    /// What the QR code encodes (`https://s.team/q/...`); it changes now and then. Empty for a
    /// sign-in with a password.
    pub url: String,
    /// How often Steam wants to be asked.
    pub interval: Duration,
}

/// A finished sign-in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub account_name: String,
    pub refresh_token: String,
    /// The logon id this install uses (`obfuscated_private_ip`): two sessions of one account
    /// with the same id throw each other off, so it is not the one of the Steam client.
    pub login_id: u32,
}

pub enum Poll {
    /// Not scanned or not confirmed yet; `true` when the QR code changed (redraw it).
    Waiting(bool),
    /// Scanned on the phone, waiting for "Approve".
    Scanned,
    Done(Account),
}

pub(crate) fn device_details(device: &str) -> Writer {
    let mut w = Writer::new();
    w.str(1, device)
        .uint(2, PLATFORM_STEAM_CLIENT)
        .int32(3, OS_TYPE);
    w
}

/// Starts a QR sign-in; `device` is the name the Steam app shows ("openOMSI on ...").
pub fn begin_qr(cm: &mut Cm, device: &str) -> Result<Login> {
    let details = device_details(device);
    let mut req = Writer::new();
    // (CAuthentication_BeginAuthSessionViaQR_Request: 1 device_friendly_name, 2 platform_type,
    // 3 device_details, 4 website_id)
    req.str(1, device)
        .uint(2, PLATFORM_STEAM_CLIENT)
        .msg(3, &details)
        .str(4, "Client");
    let body = cm.service("Authentication.BeginAuthSessionViaQR#1", &req, false)?;
    let r = Msg::parse(&body)?;
    let login = Login {
        client_id: r.u64(1),
        url: r.str(2),
        request_id: r.bytes(3).to_vec(),
        interval: poll_interval(r.f32(4)),
    };
    if login.url.is_empty() || login.request_id.is_empty() {
        bail!("Steam gave no QR code");
    }
    Ok(login)
}

pub(crate) fn poll_interval(secs: f32) -> Duration {
    Duration::from_secs_f32(secs.clamp(1.0, 10.0))
}

/// Asks once whether the sign-in has been approved.
pub fn poll(cm: &mut Cm, login: &mut Login) -> Result<Poll> {
    let mut req = Writer::new();
    req.uint(1, login.client_id).bytes(2, &login.request_id);
    let body = cm.service("Authentication.PollAuthSessionStatus#1", &req, false)?;
    let r = Msg::parse(&body)?;
    // (1 new_client_id, 2 new_challenge_url, 3 refresh_token, 4 access_token,
    // 5 had_remote_interaction, 6 account_name)
    let mut changed = false;
    if r.u64(1) != 0 {
        login.client_id = r.u64(1);
    }
    if !r.str(2).is_empty() && r.str(2) != login.url {
        login.url = r.str(2);
        changed = true;
    }
    let refresh = r.str(3);
    if !refresh.is_empty() {
        return Ok(Poll::Done(Account {
            account_name: r.str(6),
            refresh_token: refresh,
            login_id: new_login_id(),
        }));
    }
    Ok(if r.bool(5) {
        Poll::Scanned
    } else {
        Poll::Waiting(changed)
    })
}

fn new_login_id() -> u32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    // any value but the Steam client's own (its machine's address, obfuscated)
    (t.subsec_nanos() ^ (t.as_secs() as u32).rotate_left(13) ^ std::process::id()) | 1
}

/// The SteamID a refresh token belongs to (its JWT's `sub`).
pub fn token_steamid(token: &str) -> Result<u64> {
    let payload = token
        .split('.')
        .nth(1)
        .ok_or_else(|| anyhow!("the saved Steam token is not a JWT"))?;
    let raw =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('='))?;
    let v: serde_json::Value = serde_json::from_slice(&raw)?;
    v["sub"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow!("the saved Steam token names no account"))
}

fn logon_body(cm: &Cm) -> Writer {
    let mut w = Writer::new();
    // (CMsgClientLogon: 1 protocol_version, 3 cell_id, 6 client_language, 7 client_os_type)
    w.uint(1, PROTOCOL_VERSION as u64)
        .uint(3, cm.cell_id as u64)
        .str(6, "english")
        .int32(7, OS_TYPE);
    w
}

/// Logs on with a saved sign-in.
pub fn logon(cm: &mut Cm, account: &Account) -> Result<()> {
    cm.steamid = token_steamid(&account.refresh_token)?;
    let mut ip = Writer::new();
    ip.fixed32(1, account.login_id);
    let mut w = logon_body(cm);
    // (11 obfuscated_private_ip, 50 account_name, 108 access_token: the refresh token)
    w.msg(11, &ip)
        .str(50, &account.account_name)
        .str(108, &account.refresh_token);
    finish_logon(cm, &w)
}

/// Logs on anonymously: enough for public app data and the depots anyone may download
/// (used to test the download path without an account).
pub fn logon_anonymous(cm: &mut Cm) -> Result<()> {
    // an AnonUser SteamID of the public universe
    cm.steamid = (1u64 << 56) | (10u64 << 52);
    let w = logon_body(cm);
    finish_logon(cm, &w)
}

fn finish_logon(cm: &mut Cm, body: &Writer) -> Result<()> {
    cm.send(emsg::CLIENT_LOGON, None, None, &body.0)?;
    let p = cm.wait_for(crate::cm::TIMEOUT, |p| {
        p.emsg == emsg::CLIENT_LOG_ON_RESPONSE
    })?;
    let r = p.msg()?;
    let result = r.i32_or(1, 2);
    if result != 1 {
        bail!(LogonError(result));
    }
    cm.steamid = p.steamid;
    cm.session = p.session;
    if r.u32(7) != 0 {
        cm.cell_id = r.u32(7);
    }
    cm.set_heartbeat(Duration::from_secs(r.u32(2).clamp(5, 60) as u64));
    Ok(())
}

/// A refused logon; `expired()` means the saved token needs a new sign-in.
#[derive(Debug)]
pub struct LogonError(pub i32);

impl LogonError {
    pub fn expired(&self) -> bool {
        // InvalidPassword, AccessDenied, Revoked, Expired
        matches!(self.0, 5 | 15 | 26 | 27)
    }
}

impl std::fmt::Display for LogonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Steam refused the logon ({})",
            crate::eresult_name(self.0)
        )
    }
}

impl std::error::Error for LogonError {}

/// Where the sign-in is kept by default: `~/.openomsi/steam.json`.
pub fn default_account_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".openomsi").join("steam.json")
}

pub fn load_account(path: &Path) -> Result<Option<Account>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(
            serde_json::from_slice(&b).with_context(|| format!("reading {}", path.display()))?,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Saves the sign-in, readable by the player only (it logs on as them).
pub fn save_account(path: &Path, account: &Account) -> Result<()> {
    save_private(path, account)
}

/// Saves `value` as JSON, readable by the player only.
pub fn save_private(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&tmp)?;
        std::io::Write::write_all(&mut f, &serde_json::to_vec_pretty(value)?)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steamid_from_token() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"iss":"steam","sub":"76561197960287930","aud":["client"]}"#);
        assert_eq!(
            token_steamid(&format!("eyJhbGciOiJFZERTQSJ9.{payload}.sig")).unwrap(),
            76561197960287930
        );
    }
}
