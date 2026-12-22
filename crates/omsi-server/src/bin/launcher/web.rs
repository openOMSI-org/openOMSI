//! The launcher's panel: the server's whole panel, served on this machine only (127.0.0.1)
//! for the openOMSI Server app's window (`--app`) or the browser (`--web`): its state,
//! players and their moderation (kick, ban, unban, a message to all), clock and weather
//! (through the server's own administration, see `server_api`), its settings and its log.
//! Every call to its API carries the token the page was given, so another site open in the
//! same browser cannot start, stop or reconfigure the server.

use crate::cfg_edit;
use crate::server_api::{self, ServerApi};
use crate::settings::Settings;
use crate::supervisor::Supervisor;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;

const PAGE: &str = include_str!("ui.html");
/// A request body larger than this is refused (the page sends a few keys).
const MAX_BODY: usize = 64 << 10;

pub struct Web {
    pub sup: Supervisor,
    pub settings: std::sync::Mutex<Settings>,
    pub token: String,
    pub api: std::sync::Mutex<ServerApi>,
}

impl Web {
    /// Serve until the process ends.
    pub fn serve(self: std::sync::Arc<Self>, listener: TcpListener) {
        for stream in listener.incoming().flatten() {
            let me = self.clone();
            std::thread::spawn(move || {
                let _ = me.answer(stream);
            });
        }
    }

    fn answer(&self, mut stream: TcpStream) -> std::io::Result<()> {
        stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut first = String::new();
        reader.read_line(&mut first)?;
        let mut parts = first.split_whitespace();
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let (mut length, mut token, mut host_ok) = (0usize, String::new(), false);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            let (k, v) = line.split_once(':').unwrap_or((&line, ""));
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = v.parse().unwrap_or(0),
                "x-token" => token = v.to_string(),
                // (a page of another site reaching 127.0.0.1 through a name of its own)
                "host" => host_ok = v.starts_with("127.0.0.1:") || v.starts_with("localhost:"),
                _ => {}
            }
        }
        if !host_ok {
            return respond(&mut stream, 403, "text/plain", b"forbidden");
        }
        if length > MAX_BODY {
            return respond(&mut stream, 413, "text/plain", b"too large");
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let path = target.split('?').next().unwrap_or("");
        if method == "GET" && path == "/" {
            let page = PAGE.replace("__TOKEN__", &self.token);
            return respond(
                &mut stream,
                200,
                "text/html; charset=utf-8",
                page.as_bytes(),
            );
        }
        if !path.starts_with("/api/") {
            return respond(&mut stream, 404, "text/plain", b"not found");
        }
        if token != self.token {
            return respond(&mut stream, 403, "text/plain", b"bad token");
        }
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let out = match (method, path) {
            ("GET", "/api/state") => Ok(self.state()),
            ("POST", "/api/start") => self.start(),
            ("POST", "/api/stop") => {
                self.sup.stop();
                Ok(json!({}))
            }
            ("POST", "/api/restart") => {
                self.sup.restart();
                Ok(json!({}))
            }
            ("POST", "/api/settings") => self.save_settings(&body),
            ("POST", "/api/server-cfg") => self.save_server_cfg(&body),
            ("GET", "/api/live") => Ok(self.live()),
            ("GET", "/api/weathers") => Ok(json!({
                "weathers": server_api::weathers(&self.settings().root)
            })),
            ("POST", "/api/op") => self.op(&body),
            _ => Err("unknown call".to_string()),
        };
        let (code, value) = match out {
            Ok(v) => (200, v),
            Err(e) => (400, json!({ "error": e })),
        };
        respond(
            &mut stream,
            code,
            "application/json",
            value.to_string().as_bytes(),
        )
    }

    fn settings(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn state(&self) -> Value {
        let s = self.settings();
        let text = std::fs::read_to_string(&s.config).unwrap_or_default();
        let mut cfg = serde_json::Map::new();
        for key in cfg_edit::KEYS {
            let v = cfg_edit::get(&text, key);
            if *key == "admin_password" {
                // (never shown: only whether one is set)
                let set = v.is_some_and(|p| !p.is_empty());
                cfg.insert("admin_password_set".into(), json!(set));
            } else {
                cfg.insert((*key).into(), json!(v));
            }
        }
        json!({
            "status": self.sup.status().to_json(),
            "settings": {
                "root": s.root.display().to_string(),
                "config": s.config.display().to_string(),
                "restart": s.restart,
                "max_restarts": s.max_restarts,
                "root_ok": crate::is_omsi_root(&s.root),
                "root_missing": crate::missing_original(&s.root),
            },
            "server_cfg": cfg,
            "server_cfg_exists": s.config.is_file(),
            "maps": crate::installed_maps(&s.root),
            "version": option_env!("OPENOMSI_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
            "lines": self.sup.lines(),
        })
    }

    /// The running server's state and players, as its administration tells them.
    fn live(&self) -> Value {
        if !self.sup.status().running {
            return json!({ "running": false });
        }
        let text = std::fs::read_to_string(self.settings().config).unwrap_or_default();
        let reach = server_api::reach_of(&text);
        let mut api = self.api.lock().unwrap_or_else(|e| e.into_inner());
        match api.get(&reach, "/api/admin/state").and_then(|state| {
            let players = api.get(&reach, "/api/admin/players")?;
            let bans = api.get(&reach, "/api/admin/bans")?;
            Ok(json!({
                "running": true,
                "server": state["server"],
                "players": players["players"],
                "bans": bans["bans"],
            }))
        }) {
            Ok(v) => v,
            Err(e) => json!({ "running": true, "error": e }),
        }
    }

    /// One of the panel's operations (`server_api::PANEL_OPS`) to the running server.
    fn op(&self, body: &Value) -> Result<Value, String> {
        let name = body["op"].as_str().unwrap_or_default();
        if !server_api::PANEL_OPS.contains(&name) {
            return Err(format!("{name:?} is not sent from here"));
        }
        let text = std::fs::read_to_string(self.settings().config).unwrap_or_default();
        let reach = server_api::reach_of(&text);
        self.api
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .post(&reach, "/api/admin/ops", body)
    }

    fn start(&self) -> Result<Value, String> {
        let s = self.settings();
        if !crate::is_omsi_root(&s.root) {
            return Err(format!(
                "choose the folder of a complete original OMSI 2 first (missing: {})",
                crate::missing_original(&s.root).join(", ")
            ));
        }
        self.sup.set_plan(s.plan(false));
        self.sup.start();
        Ok(json!({}))
    }

    fn save_settings(&self, body: &Value) -> Result<Value, String> {
        let mut s = self.settings();
        if let Some(r) = body.get("root").and_then(Value::as_str) {
            s.root = r.trim().into();
        }
        if let Some(c) = body.get("config").and_then(Value::as_str)
            && !c.trim().is_empty()
        {
            s.config = c.trim().into();
        }
        if let Some(r) = body.get("restart").and_then(Value::as_bool) {
            s.restart = r;
        }
        if let Some(m) = body.get("max_restarts").and_then(Value::as_u64) {
            s.max_restarts = m.clamp(1, 60) as u32;
        }
        s.save().map_err(|e| e.to_string())?;
        self.sup.set_plan(s.plan(false));
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = s;
        Ok(json!({}))
    }

    fn save_server_cfg(&self, body: &Value) -> Result<Value, String> {
        let s = self.settings();
        let Some(obj) = body.as_object() else {
            return Err("expected an object".into());
        };
        let mut text = std::fs::read_to_string(&s.config)
            .unwrap_or_else(|_| omsi_lan::server_cfg::DEFAULT_CFG.to_string());
        for (k, v) in obj {
            if !cfg_edit::KEYS.contains(&k.as_str()) {
                return Err(format!("{k} is not changed from here"));
            }
            let value = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => (if *b { "1" } else { "0" }).to_string(),
                Value::Number(n) => n.to_string(),
                _ => return Err(format!("{k}: unsupported value")),
            };
            if k == "admin_password" && !value.is_empty() && value.chars().count() < 12 {
                return Err("the admin password needs at least 12 characters".into());
            }
            text = cfg_edit::set(&text, k, &value);
        }
        write_atomic(&s.config, &text).map_err(|e| e.to_string())?;
        Ok(json!({ "restart_needed": self.sup.status().running }))
    }
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("cfg.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

fn respond(stream: &mut TcpStream, code: u16, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}
