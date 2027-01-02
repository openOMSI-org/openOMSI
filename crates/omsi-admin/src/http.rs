//! The administration's web API and who may reach it (see SERVER.md, "The web panel and the
//! API"): `POST /api/admin/login` for a token, then with `Authorization: Bearer <token>` the
//! session, the server's state, its players, the operations and what became of them. The
//! web gateway's threads answer from the hub alone: they read what the server's loop
//! published and queue requests for it, and never touch the session or the world.
//!
//! Who may reach it (`WebCfg`): by default only this machine, directly - not through a tunnel
//! or a proxy on it, the server's own Cloudflare tunnel included. `admin_web = remote` opens it
//! to the proxies the operator names (`admin_trusted_proxies`, this machine by default), and
//! only for requests they say came over HTTPS; the address they say the request came from is
//! believed of them alone. No cookie is used (so no other site's page can act with an admin's
//! session); a request that changes something must be JSON and, when the browser names its
//! origin, from the server's own address or one of `admin_web_origins`. No answer carries
//! `Access-Control-Allow-Origin`: another site's page cannot read it.

use crate::audit::without_address;
use crate::auth::{LoginError, SessionInfo};
use crate::hub::{Actor, Hub, Origin};
use crate::op::Op;
use crate::perm::{Perm, Role};
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

/// Who may reach the panel and the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebMode {
    /// Nobody: they answer 404.
    Off,
    /// This machine, directly (the default).
    Local,
    /// This machine, and HTTPS through the trusted proxies.
    Remote,
}

impl WebMode {
    pub fn parse(s: &str) -> Option<WebMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "0" | "no" => Some(WebMode::Off),
            "" | "local" => Some(WebMode::Local),
            "remote" => Some(WebMode::Remote),
            _ => None,
        }
    }
}

/// The header in which the trusted proxy puts the client's address (`admin_proxy_header`):
/// only that one is believed - the others may be the client's own, passed through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyHeader {
    /// `X-Forwarded-For`, its last address (the one the proxy added): Caddy, nginx, Cloudflare.
    ForwardedFor,
    /// `X-Real-IP`, for a proxy set to write it.
    RealIp,
    /// `CF-Connecting-IP`: Cloudflare (its tunnel too).
    CfConnectingIp,
}

impl ProxyHeader {
    pub fn parse(s: &str) -> Option<ProxyHeader> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "x-forwarded-for" => Some(ProxyHeader::ForwardedFor),
            "x-real-ip" => Some(ProxyHeader::RealIp),
            "cf-connecting-ip" => Some(ProxyHeader::CfConnectingIp),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WebCfg {
    pub mode: WebMode,
    /// The origins (`https://admin.example.org`) a page may act from besides the server's own.
    pub origins: Vec<String>,
    /// The proxies whose word about a request's source and scheme is believed.
    pub forwarding_proxies: Vec<IpAddr>,
    /// Where they say it.
    pub proxy_header: ProxyHeader,
    /// The highest traffic density (for the operations' checks).
    pub traffic_max: usize,
}

impl Default for WebCfg {
    fn default() -> WebCfg {
        WebCfg {
            mode: WebMode::Local,
            origins: Vec::new(),
            forwarding_proxies: vec![
                IpAddr::from([127, 0, 0, 1]),
                IpAddr::from(std::net::Ipv6Addr::LOCALHOST),
            ],
            proxy_header: ProxyHeader::ForwardedFor,
            traffic_max: 120,
        }
    }
}

/// A request as the gateway read it.
pub struct Request<'a> {
    pub method: &'a str,
    /// The path without the query.
    pub path: &'a str,
    pub query: &'a str,
    /// The header lines (`Name: value`, one a line).
    pub headers: &'a str,
    pub body: &'a [u8],
    /// The TCP peer.
    pub peer: Option<SocketAddr>,
}

impl Request<'_> {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.lines().find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.trim().eq_ignore_ascii_case(name))
                .map(|(_, v)| v.trim())
        })
    }

    /// A header's last line (a proxy adds its own after the client's).
    fn last_header(&self, name: &str) -> Option<&str> {
        self.headers
            .lines()
            .filter_map(|l| {
                l.split_once(':')
                    .filter(|(k, _)| k.trim().eq_ignore_ascii_case(name))
                    .map(|(_, v)| v.trim())
            })
            .last()
    }

    fn param(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| {
            kv.split_once('=')
                .filter(|(k, _)| *k == name)
                .map(|(_, v)| url_decode(v))
        })
    }
}

/// `%xx` and `+` of a query value (a broken escape kept as it is).
fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hexv = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match (hexv(b[i + 1]), hexv(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// An answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    /// Besides the gateway's own (`Cache-Control: no-store`, `Connection: close`).
    pub headers: Vec<(&'static str, String)>,
}

/// The headers every answer of the administration carries.
fn guarded(mut r: Response) -> Response {
    r.headers.push(("X-Content-Type-Options", "nosniff".into()));
    r.headers.push(("Referrer-Policy", "no-referrer".into()));
    r.headers.push(("X-Frame-Options", "DENY".into()));
    r
}

fn json_answer(status: &'static str, v: Value) -> Response {
    guarded(Response {
        status,
        content_type: "application/json",
        body: v.to_string().into_bytes(),
        headers: Vec::new(),
    })
}

fn error(status: &'static str, msg: impl Into<String>) -> Response {
    json_answer(status, json!({ "error": msg.into() }))
}

/// Where a request may come from, and from whom it says it comes: the source to count wrong
/// passwords by and to name in the records, and whether it came straight from this machine
/// (its own peer, through no proxy) - or the answer that turns it away.
fn admitted(req: &Request, cfg: &WebCfg) -> Result<(IpAddr, bool), Response> {
    let Some(peer) = req.peer else {
        return Err(error("403 Forbidden", "no peer address"));
    };
    let proxied = [
        "cf-connecting-ip",
        "cf-ray",
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "x-forwarded-proto",
    ]
    .iter()
    .any(|h| req.header(h).is_some());
    match cfg.mode {
        WebMode::Off => Err(error(
            "404 Not Found",
            "the web administration is off on this server (admin_web = off)",
        )),
        // (a page of another site whose name was turned to this machine - DNS rebinding -
        // still names its own site)
        _ if peer.ip().is_loopback()
            && !proxied
            && !local_host(req.header("host").unwrap_or("")) =>
        {
            Err(error(
                "403 Forbidden",
                "reach the administration as 127.0.0.1 or localhost on this machine",
            ))
        }
        _ if peer.ip().is_loopback() && !proxied => Ok((peer.ip(), true)),
        WebMode::Local => Err(error(
            "403 Forbidden",
            "the administration is reached from the server's own machine only (admin_web = local), not through a tunnel or a proxy",
        )),
        WebMode::Remote => {
            if !cfg.forwarding_proxies.contains(&peer.ip()) {
                return Err(error(
                    "403 Forbidden",
                    "only through the HTTPS proxy the server trusts (admin_trusted_proxies)",
                ));
            }
            // (the proxy's own word, as for the address: the last line, its last value - a proxy
            // that adds to the client's header puts its own after it)
            // (`CF-Visitor` only from Cloudflare: behind another proxy it is the client's own)
            let https = req
                .last_header("x-forwarded-proto")
                .and_then(|v| v.rsplit(',').next())
                .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
                || (cfg.proxy_header == ProxyHeader::CfConnectingIp
                    && req
                        .last_header("cf-visitor")
                        .is_some_and(|v| v.replace(' ', "").contains("\"scheme\":\"https\"")));
            if !https {
                return Err(error(
                    "403 Forbidden",
                    "the administration is reached over HTTPS only",
                ));
            }
            // (only the header the proxy writes: another one may be the client's own)
            let said = match cfg.proxy_header {
                ProxyHeader::ForwardedFor => req
                    .last_header("x-forwarded-for")
                    .and_then(|v| v.rsplit(',').next()),
                ProxyHeader::RealIp => req.last_header("x-real-ip"),
                ProxyHeader::CfConnectingIp => req.last_header("cf-connecting-ip"),
            };
            // (`::ffff:127.0.0.1` is 127.0.0.1)
            let said = said
                .and_then(|v| v.trim().parse::<IpAddr>().ok())
                .map(|ip| ip.to_canonical())
                .ok_or_else(|| {
                    error(
                        "403 Forbidden",
                        "the proxy did not say whose request it is (admin_proxy_header)",
                    )
                })?;
            // (this machine comes straight, never through the proxy: a proxy saying so passes
            // on what its client wrote - a tunnel below HTTP, a proxy that adds no address)
            if said.is_loopback() || said.is_unspecified() {
                return Err(error(
                    "403 Forbidden",
                    "a request through the proxy that says it comes from this machine",
                ));
            }
            Ok((said, false))
        }
    }
}

/// The machine's own names, with or without a port.
fn local_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    let name = if h.starts_with('[') {
        h.split(']')
            .next()
            .map(|n| format!("{n}]"))
            .unwrap_or_default()
    } else {
        h.split(':').next().unwrap_or("").to_string()
    };
    matches!(name.as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

/// A request that changes something comes from a page of the server's own address (or one
/// allowed), as JSON - which a page of another site cannot send without asking first.
fn same_origin(req: &Request, cfg: &WebCfg) -> Result<(), Response> {
    let json_body = req
        .header("content-type")
        .is_some_and(|c| c.to_ascii_lowercase().starts_with("application/json"));
    if !json_body {
        return Err(error(
            "415 Unsupported Media Type",
            "send JSON (Content-Type: application/json)",
        ));
    }
    let Some(origin) = req.header("origin") else {
        return Ok(());
    };
    let host = req
        .header("x-forwarded-host")
        .filter(|_| cfg.mode == WebMode::Remote)
        .or_else(|| req.header("host"))
        .unwrap_or("");
    let own = ["http://", "https://"]
        .iter()
        .any(|s| origin.eq_ignore_ascii_case(&format!("{s}{host}")));
    if own
        || cfg
            .origins
            .iter()
            .any(|o| o.trim_end_matches('/').eq_ignore_ascii_case(origin))
    {
        Ok(())
    } else {
        Err(error("403 Forbidden", "a request from another site's page"))
    }
}

fn bearer<'a>(req: &'a Request) -> Option<&'a str> {
    let h = req.header("authorization")?;
    let (scheme, token) = h.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// The session of the request's token, or the answer that turns it away.
fn session(hub: &Hub, req: &Request) -> Result<SessionInfo, Response> {
    let token = bearer(req).ok_or_else(|| error("401 Unauthorized", "log in first"))?;
    hub.auth()
        .check(token, Instant::now())
        .ok_or_else(|| error("401 Unauthorized", "the session has ended: log in again"))
}

fn age_ms(at: Option<Instant>) -> Value {
    at.map(|t| json!(t.elapsed().as_millis() as u64))
        .unwrap_or(Value::Null)
}

/// The panel's files (`panel/`): a page, its script and its style - nothing secret, and only
/// where the API may be reached.
const PANEL: [(&str, &str, &str); 3] = [
    (
        "/admin/",
        "text/html; charset=utf-8",
        include_str!("../panel/index.html"),
    ),
    (
        "/admin/panel.js",
        "text/javascript; charset=utf-8",
        include_str!("../panel/panel.js"),
    ),
    (
        "/admin/panel.css",
        "text/css; charset=utf-8",
        include_str!("../panel/panel.css"),
    ),
];

/// The panel's page may load its own script and style and talk to its own server, nothing
/// else: no inline script, no other site, no frame around it.
const PANEL_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

fn panel_file(req: &Request) -> Option<Response> {
    let path = if req.path == "/admin/index.html" {
        "/admin/"
    } else {
        req.path
    };
    let (_, ctype, text) = PANEL.iter().find(|(p, _, _)| *p == path)?;
    let mut r = guarded(Response {
        status: "200 OK",
        content_type: ctype,
        body: text.as_bytes().to_vec(),
        headers: Vec::new(),
    });
    r.headers
        .push(("Content-Security-Policy", PANEL_CSP.into()));
    Some(r)
}

/// Answer an administration request (None: a path that is not the administration's).
pub fn handle(hub: &Hub, cfg: &WebCfg, req: &Request) -> Option<Response> {
    let panel = req.path.starts_with("/admin/");
    if !req.path.starts_with("/api/admin/") && req.path != "/api/admin" && !panel {
        return None;
    }
    let (source, direct) = match admitted(req, cfg) {
        Ok(s) => s,
        Err(r) => return Some(r),
    };
    if panel {
        return Some(match (req.method, panel_file(req)) {
            ("GET", Some(r)) => r,
            ("GET", None) => error("404 Not Found", "no such file"),
            _ => error("405 Method Not Allowed", "GET"),
        });
    }
    let post = req.method == "POST";
    if post {
        if let Err(r) = same_origin(req, cfg) {
            return Some(r);
        }
    }
    let body: Value = if post {
        serde_json::from_slice(req.body).unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    Some(match (req.method, req.path) {
        ("POST", "/api/admin/login") => login(hub, source, direct, &body),
        ("POST", "/api/admin/logout") => {
            if let Some(t) = bearer(req) {
                let info = hub.auth().check(t, Instant::now());
                if hub.auth().logout(t) {
                    hub.note(
                        &info.as_ref().map(|i| i.actor.clone()).unwrap_or_default(),
                        info.map(|i| i.role),
                        "logout",
                        "ok",
                        "",
                    );
                }
            }
            json_answer("200 OK", json!({ "ok": true }))
        }
        ("GET", path) => match session(hub, req) {
            Err(r) => r,
            Ok(s) => get(hub, req, &s, path),
        },
        ("POST", "/api/admin/ops") => match session(hub, req) {
            Err(r) => r,
            Ok(s) => submit(hub, cfg, &s, &body),
        },
        ("POST", "/api/admin/profiler") => match session(hub, req) {
            Err(r) => r,
            Ok(s) => {
                let action = body
                    .get("action")
                    .and_then(Value::as_str)
                    .and_then(crate::hub::ProfileAction::parse);
                match action {
                    None => error("400 Bad Request", "action must be start, stop or reset"),
                    Some(action) => {
                        let actor = Actor {
                            label: s.actor,
                            role: s.role,
                            origin: Origin::Web,
                        };
                        match hub.submit_profile(actor, action) {
                            Ok(()) => json_answer(
                                "202 Accepted",
                                json!({ "queued": true, "action": action.name() }),
                            ),
                            Err(e) if e.contains("only an administrator") => {
                                error("403 Forbidden", e)
                            }
                            Err(e) => error("503 Service Unavailable", e),
                        }
                    }
                }
            }
        },
        ("POST", _) => error("404 Not Found", "no such request"),
        _ => error("405 Method Not Allowed", "GET or POST"),
    })
}

fn login(hub: &Hub, source: IpAddr, direct: bool, body: &Value) -> Response {
    // (a body that could not be read - cut, too long, not JSON - is no guess at the password)
    let Some(password) = body
        .get("password")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
    else {
        return error(
            "400 Bad Request",
            "send the password as JSON: {\"password\": \"…\"}",
        );
    };
    let r = hub
        .auth()
        .login_from(password, source, direct, Instant::now());
    match r {
        Ok((token, info)) => {
            hub.note(&info.actor, Some(info.role), "login", "ok", "web");
            json_answer("200 OK", json!({ "token": token, "session": info }))
        }
        Err(e) => {
            // (a wrong password noted each, a lock once: knocking on it fills nothing; no
            // password set, nothing to note)
            if matches!(
                e,
                LoginError::Wrong | LoginError::Full | LoginError::Locked { first: true, .. }
            ) {
                hub.note(
                    &format!("web ({source})"),
                    None,
                    "login",
                    "refused",
                    &e.message(),
                );
            }
            match e {
                LoginError::Disabled => error("404 Not Found", e.message()),
                LoginError::Locked { wait, .. } => json_answer(
                    "429 Too Many Requests",
                    json!({ "error": e.message(), "retry_after": wait }),
                ),
                LoginError::Wrong => error("401 Unauthorized", e.message()),
                LoginError::Full => error("503 Service Unavailable", e.message()),
            }
        }
    }
}

fn get(hub: &Hub, req: &Request, s: &SessionInfo, path: &str) -> Response {
    let snap = hub.snapshot();
    match path {
        "/api/admin/session" => json_answer("200 OK", json!({ "session": s })),
        "/api/admin/state" => json_answer(
            "200 OK",
            json!({ "session": s, "server": snap.server, "age_ms": age_ms(snap.at) }),
        ),
        "/api/admin/bans" if !s.role.allows(Perm::Moderate) => error(
            "403 Forbidden",
            format!("a {} may not see the bans", s.role.name()),
        ),
        "/api/admin/bans" => {
            let mut bans = snap.bans.clone();
            // (the admins' addresses for the admins only, as in the events)
            if s.role != Role::Admin {
                bans.iter_mut().for_each(|b| b.by = without_address(&b.by));
            }
            json_answer("200 OK", json!({ "bans": bans, "age_ms": age_ms(snap.at) }))
        }
        "/api/admin/mods" if !s.role.allows(Perm::World) => error(
            "403 Forbidden",
            format!("a {} may not see the mods", s.role.name()),
        ),
        "/api/admin/mods" => json_answer(
            "200 OK",
            json!({ "mods": snap.mods, "age_ms": age_ms(snap.at) }),
        ),
        "/api/admin/players" => {
            let q = req.param("q").unwrap_or_default();
            let found: Vec<&crate::players::Player> = crate::players::search(&snap.players, &q);
            json_answer(
                "200 OK",
                json!({ "players": found, "total": snap.players.len(), "age_ms": age_ms(snap.at) }),
            )
        }
        "/api/admin/chat" => {
            let after = req.param("after").and_then(|v| v.parse().ok()).unwrap_or(0);
            json_answer("200 OK", json!({ "chat": hub.chat_since(after) }))
        }
        "/api/admin/events" => {
            let after = req.param("after").and_then(|v| v.parse().ok()).unwrap_or(0);
            let audit_after = req
                .param("audit_after")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let (mut ops, mut audit) = (hub.recent(50), hub.audit_since(audit_after, 100));
            // (a dispatcher sees what became of their own requests, not the moderation)
            if !s.role.allows(Perm::Moderate) {
                ops.retain(|o| o.actor == s.actor);
                audit.clear();
            }
            // (the admins' addresses for the admins only)
            if s.role != Role::Admin {
                ops.iter_mut()
                    .for_each(|o| o.actor = without_address(&o.actor));
                audit
                    .iter_mut()
                    .for_each(|e| e.actor = without_address(&e.actor));
            }
            json_answer(
                "200 OK",
                json!({ "ops": ops, "audit": audit, "after": after }),
            )
        }
        p if p.starts_with("/api/admin/ops/") => match p["/api/admin/ops/".len()..]
            .parse::<u64>()
            .ok()
            .and_then(|id| hub.record(id))
            .filter(|r| s.role.allows(Perm::Moderate) || r.actor == s.actor)
        {
            Some(mut r) => {
                // (the admins' addresses for the admins only, as in the events)
                if s.role != Role::Admin {
                    r.actor = without_address(&r.actor);
                }
                json_answer("200 OK", json!({ "op": r }))
            }
            None => error(
                "404 Not Found",
                "no such operation (or no longer kept: see the audit log)",
            ),
        },
        _ => error("404 Not Found", "no such request"),
    }
}

fn submit(hub: &Hub, cfg: &WebCfg, s: &SessionInfo, body: &Value) -> Response {
    let op = match Op::from_json(body, cfg.traffic_max) {
        Ok(op) => op,
        Err(e) => return error("400 Bad Request", e),
    };
    // (the role is the session's, never the request's)
    let actor = Actor {
        label: s.actor.clone(),
        role: s.role,
        origin: Origin::Web,
    };
    match hub.submit(actor, op) {
        Ok(rec) => json_answer("202 Accepted", json!({ "op": rec })),
        Err(e) if e.contains("may not") => error("403 Forbidden", e),
        Err(e) => error("503 Service Unavailable", e),
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
