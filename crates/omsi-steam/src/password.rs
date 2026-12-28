//! Signing in with the account's name and password (`BeginAuthSessionViaCredentials`), as the
//! Steam client does: the password goes to Steam alone, encrypted for it, and is not kept.
//! Then Steam Guard: approving in the Steam app, or a code.

use crate::auth::{Login, device_details, poll_interval};
use crate::cm::{Cm, ServiceError};
use crate::proto::{Msg, Writer};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use num_bigint::BigUint;

const REFUSED: &str = "Steam does not accept this name and password.";
const TOO_MANY: &str = "Too many tries. Wait a while, then try again.";
const OVER: &str = "Steam refused this sign-in or it has expired. Start again.";

/// A way Steam Guard lets the player confirm a sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// "Approve" in the Steam app.
    App,
    /// The code the Steam app shows.
    AppCode,
    EmailCode,
    /// A link in an e-mail.
    EmailLink,
}

impl Guard {
    /// From an `EAuthSessionGuardType`.
    fn from_type(t: u32) -> Option<Self> {
        Some(match t {
            2 => Self::EmailCode,
            3 => Self::AppCode,
            4 => Self::App,
            5 => Self::EmailLink,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::AppCode => "app_code",
            Self::EmailCode => "email_code",
            Self::EmailLink => "email_link",
        }
    }
}

/// What Steam Guard asks for a sign-in.
#[derive(Debug)]
pub struct Confirmation {
    steamid: u64,
    pub ways: Vec<Guard>,
}

pub fn begin(
    cm: &mut Cm,
    device: &str,
    name: &str,
    password: &str,
) -> Result<(Login, Confirmation)> {
    let (name, password) = (&as_steam_reads(name), &as_steam_reads(password));
    // (Steam's page keeps the first 64)
    let password = &password[..password.len().min(64)];
    if name.is_empty() || password.is_empty() {
        bail!(REFUSED);
    }
    let mut req = Writer::new();
    req.str(1, name);
    let body = cm.service("Authentication.GetPasswordRSAPublicKey#1", &req, false)?;
    // (1 publickey_mod, 2 publickey_exp, both hexadecimal, 3 timestamp)
    let key = Msg::parse(&body)?;
    let secret = encrypt(password, &key.str(1), &key.str(2))?;

    let body = cm.service(
        "Authentication.BeginAuthSessionViaCredentials#1",
        &request(device, name, &secret, key.u64(3)),
        false,
    )?;
    parse_begin(&body)
}

/// Steam's own sign-in page drops the letters outside ASCII, so a right password sent with them is refused.
fn as_steam_reads(text: &str) -> String {
    text.chars().filter(char::is_ascii).collect()
}

fn request(device: &str, name: &str, secret: &str, timestamp: u64) -> Writer {
    let mut w = Writer::new();
    // (2 account_name, 3 encrypted_password, 4 encryption_timestamp, 7 persistence: persistent,
    // 8 website_id, 9 device_details)
    w.str(2, name)
        .str(3, secret)
        .uint(4, timestamp)
        .uint(7, 1)
        .str(8, "Client")
        .msg(9, &device_details(device));
    w
}

fn parse_begin(body: &[u8]) -> Result<(Login, Confirmation)> {
    // (1 client_id, 2 request_id, 3 interval, 4 allowed_confirmations, 5 steamid)
    let r = Msg::parse(body)?;
    let login = Login {
        client_id: r.u64(1),
        request_id: r.bytes(2).to_vec(),
        url: String::new(),
        interval: poll_interval(r.f32(3)),
    };
    if login.request_id.is_empty() {
        bail!("Steam started no sign-in");
    }
    let ways = r
        .msgs(4)?
        .iter()
        .filter_map(|m| Guard::from_type(m.u32(1)))
        .collect();
    Ok((
        login,
        Confirmation {
            steamid: r.u64(5),
            ways,
        },
    ))
}

impl Confirmation {
    /// Sends the code the player typed; `false` when it is not the right one.
    pub fn send_code(&self, cm: &mut Cm, login: &Login, code: &str) -> Result<bool> {
        let code_type = if self.ways.contains(&Guard::AppCode) {
            3
        } else {
            2
        };
        let mut req = Writer::new();
        req.uint(1, login.client_id)
            .fixed64(2, self.steamid)
            .str(3, code)
            .uint(4, code_type);
        match cm.service(
            "Authentication.UpdateAuthSessionWithSteamGuardCode#1",
            &req,
            false,
        ) {
            Ok(_) => Ok(true),
            Err(e) => match eresult(&e) {
                // DuplicateRequest: approved in the app meanwhile
                Some(29) => Ok(true),
                // InvalidLoginAuthCode, TwoFactorCodeMismatch
                Some(65 | 88) => Ok(false),
                _ => Err(e),
            },
        }
    }
}

fn eresult(e: &anyhow::Error) -> Option<i32> {
    e.downcast_ref::<ServiceError>().map(|s| s.eresult)
}

/// Why Steam did not start the sign-in, for the player.
pub(crate) fn begin_error(e: anyhow::Error) -> anyhow::Error {
    match eresult(&e) {
        Some(5) => anyhow!(REFUSED),
        // RateLimitExceeded, AccountLoginDeniedThrottle
        Some(84 | 87) => anyhow!(TOO_MANY),
        _ => e,
    }
}

/// Why a sign-in Steam had started came to nothing, for the player.
pub(crate) fn wait_error(e: anyhow::Error) -> anyhow::Error {
    match eresult(&e) {
        Some(84 | 87) => anyhow!(TOO_MANY),
        Some(_) => anyhow!(OVER),
        None => e,
    }
}

/// The password for Steam's key: RSA with PKCS#1 v1.5 padding, in base64.
fn encrypt(password: &str, modulus: &str, exponent: &str) -> Result<String> {
    let number = |hex: &str| {
        BigUint::parse_bytes(hex.as_bytes(), 16).context("Steam sent no key for the password")
    };
    let (n, e) = (number(modulus)?, number(exponent)?);
    let len = n.bits().div_ceil(8) as usize;
    let text = password.as_bytes();
    if text.len() + 11 > len {
        bail!(REFUSED);
    }
    // 00 02 <random bytes, none of them 0> 00 <text>
    let mut block = vec![0; len];
    block[1] = 2;
    let end = len - text.len();
    for b in &mut block[2..end - 1] {
        while *b == 0 {
            getrandom::fill(std::slice::from_mut(b)).map_err(|e| anyhow!("{e}"))?;
        }
    }
    block[end..].copy_from_slice(text);
    let c = BigUint::from_bytes_be(&block).modpow(&e, &n).to_bytes_be();
    let mut out = vec![0; len - c.len()];
    out.extend_from_slice(&c);
    Ok(base64::engine::general_purpose::STANDARD.encode(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    // a key made for this test alone
    const N: &str = "a97db4bff0f8af9a1f7b903c5a14252266f9bac1166636d63bae495d078e2fbb65d1cad9acf029701cb122d101e97f52036dfc627ef9e6c02ce14394fd40dde6702edcf4a0e5065ca07ed9886f208eb0a21f84aee09040a7e288f01670c2a68cb710b69e98098260b14a2311b5069d223793b727f729d6554a1414a733abbdbd";
    const D: &str = "99f75590df4829ccea3887082c140cbfb9a7b61cdd4a311a5fd0ad58531ab90595330500c476ce4dc7e2a9ec0fbe9b2857713c4a056ae25144f3c53ebce88629ea7d80a86b7253bfc2c0acb13989145b23aa45bc9083a5e0984f1410f6973cc4b33c96c090e7b262628a2052d8fb79a1a2ddf0e340905ced74bbeb5d6fc7ad49";

    #[test]
    fn steam_can_read_the_password() {
        let hex = |s: &str| BigUint::parse_bytes(s.as_bytes(), 16).unwrap();
        for _ in 0..20 {
            let c = base64::engine::general_purpose::STANDARD
                .decode(encrypt("password 1", N, "010001").unwrap())
                .unwrap();
            assert_eq!(c.len(), 128);
            // (the leading 0 of the block is not in the number)
            let block = BigUint::from_bytes_be(&c)
                .modpow(&hex(D), &hex(N))
                .to_bytes_be();
            assert_eq!((block.len(), block[0]), (127, 2));
            let zero = block.iter().position(|b| *b == 0).unwrap();
            assert_eq!(&block[zero + 1..], "password 1".as_bytes());
        }
        assert!(encrypt(&"x".repeat(118), N, "010001").is_err());
        assert!(encrypt("x", "", "").is_err());
    }

    #[test]
    fn drops_the_letters_steam_drops() {
        assert_eq!(as_steam_reads("pässwörd 1€"), "psswrd 1");
    }

    #[test]
    fn reads_what_steam_guard_asks() {
        let way = |t| {
            let mut w = Writer::new();
            w.uint(1, t);
            w
        };
        let mut w = Writer::new();
        w.uint(1, 7)
            .bytes(2, b"id")
            .fixed32(3, 5f32.to_bits())
            .msg(4, &way(4))
            .msg(4, &way(3))
            .msg(4, &way(6))
            .uint(5, 76561197960287930);
        let (login, c) = parse_begin(&w.0).unwrap();
        assert_eq!(login.client_id, 7);
        assert_eq!(login.interval.as_secs(), 5);
        assert_eq!(c.steamid, 76561197960287930);
        assert_eq!(c.ways, [Guard::App, Guard::AppCode]);
        assert!(parse_begin(&[]).is_err());
    }

    #[test]
    fn tells_a_wrong_password_from_an_expired_sign_in() {
        let e = |eresult| {
            anyhow!(ServiceError {
                method: String::new(),
                eresult,
                detail: String::new()
            })
        };
        assert_eq!(begin_error(e(5)).to_string(), REFUSED);
        assert_eq!(begin_error(e(84)).to_string(), TOO_MANY);
        assert_eq!(wait_error(e(27)).to_string(), OVER);
        assert_eq!(wait_error(anyhow!("cancelled")).to_string(), "cancelled");
    }
}
