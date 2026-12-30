//! The running server's administration, reached by the launcher on this machine: the
//! server's own web API (`omsi-admin`, `admin_web = local` by default) at
//! `127.0.0.1:<web_port>`, logged in with the admin password of `server.cfg`. The panel
//! reads the server's state, players and bans through it and sends the operations it offers
//! (the clock, the weather and the moderation), so that there is one page for all of it.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// The operations the panel may send (`omsi_admin::Op`'s names).
pub const PANEL_OPS: &[&str] = &[
    "clock", "weather", "kick", "ban", "hwban", "unban", "mod", "say", "tell",
];

#[derive(Default)]
pub struct ServerApi {
    token: Option<String>,
    /// A password the server refused: not tried again until server.cfg has another (each
    /// try is noted in the server's log, and a few lock the logins for a while).
    refused: Option<String>,
}

/// Where the server listens and its admin password, from `server.cfg`'s text.
pub struct Reach {
    pub web_port: u16,
    pub password: String,
}

impl ServerApi {
    /// `GET path` as an admin (logging in first, and again once when the session expired).
    pub fn get(&mut self, reach: &Reach, path: &str) -> Result<Value, String> {
        self.call(reach, "GET", path, None)
    }

    /// `POST path` with `body` as an admin.
    pub fn post(&mut self, reach: &Reach, path: &str, body: &Value) -> Result<Value, String> {
        self.call(reach, "POST", path, Some(body))
    }

    fn call(
        &mut self,
        reach: &Reach,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        if reach.password.is_empty() {
            return Err(
                "no admin password in server.cfg: set one to control the server from here".into(),
            );
        }
        if self.refused.as_deref() == Some(reach.password.as_str()) {
            return Err("the server refused the admin password of server.cfg".into());
        }
        for _ in 0..2 {
            let token = match &self.token {
                Some(t) => t.clone(),
                None => {
                    let (code, v) = request(
                        reach.web_port,
                        "POST",
                        "/api/admin/login",
                        None,
                        Some(&json!({ "password": reach.password })),
                    )?;
                    if code == 401 {
                        self.refused = Some(reach.password.clone());
                    }
                    let t = v["token"]
                        .as_str()
                        .filter(|_| code == 200)
                        .ok_or_else(|| error_of(&v, code))?
                        .to_string();
                    self.token = Some(t.clone());
                    t
                }
            };
            let (code, v) = request(reach.web_port, method, path, Some(&token), body)?;
            if code == 401 {
                self.token = None;
                continue;
            }
            return if (200..300).contains(&code) {
                Ok(v)
            } else {
                Err(error_of(&v, code))
            };
        }
        Err("the server did not take the admin session".into())
    }
}

fn error_of(v: &Value, code: u16) -> String {
    v["error"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("the server answered {code}"))
}

/// One HTTP/1.1 request to `127.0.0.1:port` (the answer's status and JSON body).
fn request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<(u16, Value), String> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|_| "the server is not answering yet".to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let body = body.map(Value::to_string).unwrap_or_default();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes())
        .and_then(|_| s.write_all(body.as_bytes()))
        .map_err(|e| e.to_string())?;
    let mut answer = Vec::new();
    s.take(4 << 20)
        .read_to_end(&mut answer)
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&answer);
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let code = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let chunked = head.lines().any(|l| {
        l.to_ascii_lowercase()
            .starts_with("transfer-encoding: chunked")
    });
    let json_text = if chunked {
        unchunk(rest)
    } else {
        rest.to_string()
    };
    Ok((
        code,
        serde_json::from_str(&json_text).unwrap_or(Value::Null),
    ))
}

fn unchunk(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some((size, after)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.trim(), 16) else {
            break;
        };
        if n == 0 || after.len() < n {
            break;
        }
        out.push_str(&after[..n]);
        rest = after[n..].trim_start_matches("\r\n");
    }
    out
}

/// Where the server is reached, from `server.cfg`'s text.
pub fn reach_of(cfg: &str) -> Reach {
    Reach {
        web_port: omsi_server::cfg_edit::get(cfg, "web_port")
            .and_then(|v| v.parse().ok())
            .unwrap_or(27025),
        password: omsi_server::cfg_edit::get(cfg, "admin_password").unwrap_or_default(),
    }
}

/// The weather files of the OMSI 2 folder, as an op names them (`Weather/<file>.owt`).
pub fn weathers(root: &std::path::Path) -> Vec<String> {
    let mut list: Vec<String> = std::fs::read_dir(root.join("Weather"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_ascii_lowercase().ends_with(".owt"))
        .map(|n| format!("Weather/{n}"))
        .collect();
    list.sort_unstable_by_key(|n| n.to_ascii_lowercase());
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunked_answer_is_put_back_together() {
        assert_eq!(
            unchunk("4\r\n{\"a\"\r\n4\r\n:1}\n\r\n0\r\n\r\n"),
            "{\"a\":1}\n"
        );
    }

    #[test]
    fn the_server_is_reached_at_its_web_port_with_its_admin_password() {
        let r = reach_of("web_port = 28000\nadmin_password = twelve chars!\n");
        assert_eq!((r.web_port, r.password.as_str()), (28000, "twelve chars!"));
        assert_eq!(reach_of("").web_port, 27025);
    }

    #[test]
    fn without_a_password_nothing_is_asked() {
        let reach = Reach {
            web_port: 1,
            password: String::new(),
        };
        assert!(
            ServerApi::default()
                .get(&reach, "/api/admin/state")
                .is_err()
        );
    }
}
