//! The launcher's panel: the server's whole panel, served on this machine only (127.0.0.1)
//! for the openOMSI Server app's window (`--app`) or the browser (`--web`): its state,
//! players and their moderation (kick, ban, unban, a message to all), clock and weather
//! (through the server's own administration, see `server_api`), its settings and its log.
//! Every call to its API carries the token the page was given, so another site open in the
//! same browser cannot start, stop or reconfigure the server.

use crate::server_api::{self, ServerApi};
use crate::settings::Settings;
use crate::supervisor::Supervisor;
use omsi_server::cfg_edit;
use omsi_server::settings::{self, Applies};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;

const PAGE: &str = include_str!("ui.html");
const STYLE: &str = include_str!("ui.css");
const SCRIPT: &str = include_str!("ui.js");
/// A request body larger than this is refused (the server's icon is the largest one).
const MAX_BODY: usize = 256 << 10;
/// The picture players see beside the server's name (`ServerCfg::load`).
const ICON: &str = "server-icon.png";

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
            // (the page holds the token: not for another user of this computer)
            if target.split_once("?key=").map(|t| t.1) != Some(self.token.as_str()) {
                let text = b"Open the whole address the launcher printed, with its key.";
                return respond(&mut stream, 403, "text/plain", text);
            }
            let page = PAGE.replace("__TOKEN__", &self.token);
            return respond(
                &mut stream,
                200,
                "text/html; charset=utf-8",
                page.as_bytes(),
            );
        }
        // (nothing of this server's: any page may read them)
        if let ("GET", Some((kind, text))) = (
            method,
            match path {
                "/ui.css" => Some(("text/css; charset=utf-8", STYLE)),
                "/ui.js" => Some(("text/javascript; charset=utf-8", SCRIPT)),
                _ => None,
            },
        ) {
            return respond(&mut stream, 200, kind, text.as_bytes());
        }
        if !path.starts_with("/api/") {
            return respond(&mut stream, 404, "text/plain", b"not found");
        }
        if token != self.token {
            return respond(&mut stream, 403, "text/plain", b"bad token");
        }
        if (method, path) == ("GET", "/api/icon") {
            return match std::fs::read(self.icon_file()) {
                Ok(b) => respond(&mut stream, 200, "image/png", &b),
                Err(_) => respond(&mut stream, 404, "text/plain", b"no icon"),
            };
        }
        let bytes = body;
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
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
            ("GET", "/api/catalog") => Ok(catalog()),
            ("GET", "/api/vehicles") => Ok(json!({ "vehicles": vehicles(&self.settings().root) })),
            ("POST", "/api/find-root") => omsi_cfg::install_search::find_original_install(&[])
                .map(|p| json!({ "root": p.display().to_string() }))
                .ok_or_else(|| "OMSI 2 was not found on this computer".to_string()),
            ("POST", "/api/icon") => self.save_icon(&bytes),
            ("POST", "/api/command") => self.command(body["line"].as_str().unwrap_or_default()),
            ("GET", "/api/live") => Ok(self.live()),
            ("GET", "/api/weathers") => Ok(json!({
                "weathers": server_api::weathers(&self.settings().root)
            })),
            ("POST", "/api/op") => self.op(&body),
            ("GET", "/api/said") => self.said(target.split_once("after=").map_or("", |t| t.1)),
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
        let read = self.cfg_text();
        let text = read.as_deref().unwrap_or_default();
        let mut cfg = serde_json::Map::new();
        for setting in settings::all() {
            let v = setting.value_in(text);
            if setting.is_password() {
                // (never shown: only whether one is set)
                cfg.insert(format!("{}_set", setting.key), json!(!v.is_empty()));
            } else {
                cfg.insert(setting.key.clone(), json!(v));
            }
        }
        // (what the running server does not have yet; the live ones it takes at once)
        let waiting: Vec<Value> = self
            .sup
            .started_with()
            .filter(|_| read.is_ok())
            .map(|old| settings::changed(&old, text))
            .unwrap_or_default()
            .iter()
            .filter(|c| c.applies != Applies::Live)
            .map(|c| json!({ "key": c.key, "world": c.applies == Applies::World }))
            .collect();
        let mut status = self.sup.status().to_json();
        if let Some(e) = s.unread.as_ref().or(read.as_ref().err()) {
            status["note"] = json!(e);
        }
        json!({
            "status": status,
            "settings": {
                "root": s.root.display().to_string(),
                "config": s.config.display().to_string(),
                "restart": s.restart,
                "max_restarts": s.max_restarts,
                "root_ok": crate::is_omsi_root(&s.root),
                "root_missing": crate::missing_original(&s.root),
            },
            "server_cfg": cfg,
            "waiting": waiting,
            "has_icon": self.icon_file().is_file(),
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
            let mods = api.get(&reach, "/api/admin/mods")?;
            Ok(json!({
                "running": true,
                "server": state["server"],
                "players": players["players"],
                "bans": bans["bans"],
                "mods": mods["mods"],
            }))
        }) {
            Ok(v) => v,
            Err(e) => json!({ "running": true, "error": e }),
        }
    }

    /// The chat after line `after` and what the admins did, newest last.
    fn said(&self, after: &str) -> Result<Value, String> {
        let after: u64 = after.parse().unwrap_or(0);
        let text = std::fs::read_to_string(self.settings().config).unwrap_or_default();
        let reach = server_api::reach_of(&text);
        let mut api = self.api.lock().unwrap_or_else(|e| e.into_inner());
        let chat = api.get(&reach, &format!("/api/admin/chat?after={after}"))?;
        let done = api.get(&reach, "/api/admin/events")?;
        Ok(json!({ "chat": chat["chat"], "ops": done["ops"] }))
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

    /// `server.cfg` as it is, or as a new one would be.
    fn cfg_text(&self) -> Result<String, String> {
        cfg_edit::read_or(&self.settings().config, omsi_lan::server_cfg::DEFAULT_CFG)
    }

    fn save_server_cfg(&self, body: &Value) -> Result<Value, String> {
        let s = self.settings();
        let Some(obj) = body.as_object() else {
            return Err("expected an object".into());
        };
        let old = self.cfg_text()?;
        let text = with_values(&old, obj)?;
        cfg_edit::write(&s.config, &text).map_err(|e| e.to_string())?;
        let live: Vec<&str> = settings::changed(&old, &text)
            .iter()
            .filter(|c| c.applies == Applies::Live)
            .map(|c| c.key.as_str())
            .collect();
        if !live.is_empty() && self.sup.status().running {
            self.sup.command("reload")?;
            self.sup.took_over(&live, &text);
        }
        Ok(json!({ "live": live }))
    }

    /// A line for the server's console; `restart` also has the world take its settings over.
    fn command(&self, line: &str) -> Result<Value, String> {
        let line = line.trim();
        if line.is_empty() || line.len() > 500 || line.chars().any(char::is_control) {
            return Err("one command, please".into());
        }
        self.sup.command(line)?;
        if line.trim_start_matches('/').eq_ignore_ascii_case("restart") {
            let world: Vec<&str> = settings::all()
                .iter()
                .filter(|s| s.applies != Applies::Restart)
                .map(|s| s.key.as_str())
                .collect();
            if let Ok(text) = self.cfg_text() {
                self.sup.took_over(&world, &text);
            }
        }
        Ok(json!({}))
    }

    fn icon_file(&self) -> std::path::PathBuf {
        self.settings().config.with_file_name(ICON)
    }

    /// The picture players see, as the server takes it: a PNG under 256 KB; none: the
    /// server's own is taken again.
    fn save_icon(&self, png: &[u8]) -> Result<Value, String> {
        let file = self.icon_file();
        if png.is_empty() {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(json!({})),
            };
        }
        if !png.starts_with(b"\x89PNG") {
            return Err("the picture has to be a PNG file".into());
        }
        std::fs::write(&file, png).map_err(|e| e.to_string())?;
        Ok(json!({}))
    }
}

/// The settings, with the values a new `server.cfg` has.
fn catalog() -> Value {
    let mut v: Value = serde_json::from_str(settings::CATALOG).unwrap_or_default();
    for s in v["settings"].as_array_mut().into_iter().flatten() {
        let key = s["key"].as_str().unwrap_or_default().to_string();
        s["default"] = json!(settings::default_of(&key));
    }
    v
}

/// `text` with the values of `obj`, each checked; the error names the key (`key: why`).
fn with_values(text: &str, obj: &serde_json::Map<String, Value>) -> Result<String, String> {
    let mut text = text.to_string();
    // (in one order, whatever order the page or the JSON library has them in)
    let mut values: Vec<_> = obj.iter().collect();
    values.sort_by_key(|(k, _)| *k);
    for (k, v) in values {
        let s = settings::find(k).ok_or_else(|| format!("{k} is not changed from here"))?;
        let value = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => (if *b { "1" } else { "0" }).to_string(),
            Value::Number(n) => n.to_string(),
            _ => return Err(format!("{k}: unsupported value")),
        };
        let value = s.check(&value).map_err(|e| format!("{k}: {e}"))?;
        text = cfg_edit::set(&text, &s.key, &value);
    }
    settings::check_together(&text)?;
    Ok(text)
}

/// The buses of the OMSI 2 folder (and the content folder), as `vehicles` names them.
fn vehicles(root: &Path) -> Vec<String> {
    let mut list = Vec::new();
    for base in [Some(root.to_path_buf()), omsi_cfg::content_dir()]
        .into_iter()
        .flatten()
    {
        let folders = std::fs::read_dir(base.join("Vehicles"));
        for folder in folders.into_iter().flatten().flatten() {
            let name = folder.file_name().to_string_lossy().into_owned();
            let files = std::fs::read_dir(folder.path());
            for f in files.into_iter().flatten().flatten() {
                let file = f.file_name().to_string_lossy().into_owned();
                if file.to_ascii_lowercase().ends_with(".bus") {
                    list.push(format!("Vehicles/{name}/{file}"));
                }
            }
        }
    }
    list.sort_unstable_by_key(|v| v.to_ascii_lowercase());
    list.dedup();
    list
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
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; img-src 'self' blob:; base-uri 'none'; form-action 'none'\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_changes_only_settings_and_only_to_what_they_take() {
        let change = |v: Value| with_values("name = A\n", v.as_object().unwrap());
        assert_eq!(
            change(json!({ "name": "B", "tunnel": false, "traffic": 12 })).unwrap(),
            "name = B\ntraffic = 12\ntunnel = 0\n"
        );
        assert!(
            change(json!({ "max_players": "900" }))
                .unwrap_err()
                .starts_with("max_players: ")
        );
        assert!(change(json!({ "rm": "x" })).is_err());
        assert!(change(json!({ "motd": "a\nport = 1" })).is_err());
    }

    #[test]
    fn a_server_cfg_that_cannot_be_read_is_told_and_left_as_it_is() {
        let dir = std::env::temp_dir().join(format!("omsi-panel-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.cfg");
        let mine = b"name = Stra\xdfe\nadmin_password = a long secret\n";
        std::fs::write(&file, mine).unwrap();
        let web = Web {
            sup: Supervisor::new(Default::default()),
            settings: std::sync::Mutex::new(Settings::load(&dir)),
            token: String::new(),
            api: Default::default(),
        };
        assert!(web.save_server_cfg(&json!({ "name": "B" })).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), mine);
        let note = web.state()["status"]["note"].to_string();
        assert!(note.contains("cannot be read"), "{note}");
        std::fs::write(dir.join("launcher.cfg"), mine).unwrap();
        assert!(Settings::load(&dir).save().is_err());
        assert_eq!(std::fs::read(dir.join("launcher.cfg")).unwrap(), mine);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_page_and_its_token_need_the_key_of_the_address() {
        let web = std::sync::Arc::new(Web {
            sup: Supervisor::new(Default::default()),
            settings: std::sync::Mutex::new(Settings::load(Path::new("no such folder"))),
            token: "k3y".into(),
            api: Default::default(),
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let at = listener.local_addr().unwrap();
        std::thread::spawn(move || web.serve(listener));
        let get = |target: &str| {
            let mut s = TcpStream::connect(at).unwrap();
            write!(s, "GET {target} HTTP/1.1\r\nHost: {at}\r\n\r\n").unwrap();
            let mut answer = String::new();
            s.read_to_string(&mut answer).unwrap();
            answer
        };
        assert!(get("/?key=k3y").contains("content=\"k3y\""));
        for target in ["/", "/?key=", "/?key=other"] {
            let answer = get(target);
            assert!(answer.starts_with("HTTP/1.1 403") && !answer.contains("k3y"));
        }
    }

    /// A second function of a name quietly takes the first one's place.
    #[test]
    fn no_two_functions_of_the_page_share_a_name() {
        let mut names: Vec<&str> = SCRIPT
            .lines()
            .filter_map(|l| {
                let l = l.strip_prefix("async ").unwrap_or(l);
                l.strip_prefix("function ")?.split('(').next()
            })
            .collect();
        names.sort_unstable();
        let all = names.len();
        names.dedup();
        assert!(all > 20 && names.len() == all, "{names:?}");
    }

    #[test]
    fn the_page_has_every_kind_of_field_the_catalog_uses() {
        let c = catalog();
        for s in c["settings"].as_array().unwrap() {
            let kind = s["kind"].as_str().unwrap();
            assert!(
                SCRIPT.contains(&format!("{kind}:")),
                "{kind} has no field in ui.js"
            );
            assert!(s["default"].is_string());
        }
    }
}
