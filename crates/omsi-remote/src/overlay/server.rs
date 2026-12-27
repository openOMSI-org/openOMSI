use crate::lock;
use crate::server::{csp, head, header};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const MAX_CONNECTIONS: usize = 32;
const MAX_SETTINGS: usize = 64 * 1024;
const MAX_ALERTS: usize = 16;
const HEARTBEAT: Duration = Duration::from_secs(1);
const TIMEOUT: Duration = Duration::from_secs(5);

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

static FILES: &[(&str, &str, &[u8])] = &[
    ("/", HTML, include_bytes!("../../overlay/studio.html")),
    (
        "/studio.css",
        CSS,
        include_bytes!("../../overlay/studio.css"),
    ),
    ("/studio.js", JS, include_bytes!("../../overlay/studio.js")),
    ("/demo.js", JS, include_bytes!("../../overlay/demo.js")),
    ("/landscape", HTML, LIVE),
    ("/framed", HTML, LIVE),
    ("/vertical", HTML, LIVE),
    (
        "/overlay.css",
        CSS,
        include_bytes!("../../overlay/overlay.css"),
    ),
    (
        "/overlay.js",
        JS,
        include_bytes!("../../overlay/overlay.js"),
    ),
    ("/motion.js", JS, include_bytes!("../../overlay/motion.js")),
    ("/live.js", JS, include_bytes!("../../overlay/live.js")),
    (
        "/logo.svg",
        "image/svg+xml",
        include_bytes!("../../../../assets/logos/openomsi-wordmark-light.svg"),
    ),
    (
        "/icon.png",
        "image/png",
        include_bytes!("../../../../assets/icons/app/openomsi-256.png"),
    ),
    (
        "/inter.woff2",
        "font/woff2",
        include_bytes!("../../../../launcher/ui/fonts/InterVariable.woff2"),
    ),
];
static LIVE: &[u8] = include_bytes!("../../overlay/live.html");

#[derive(Default)]
pub(super) struct Feed {
    channels: Vec<(&'static str, Arc<String>, u64)>,
    alerts: std::collections::VecDeque<(u64, Arc<String>)>,
    alerted: u64,
    pub clients: usize,
    pub linked: usize,
}

#[cfg(test)]
impl Feed {
    pub fn alerted(&self) -> u64 {
        self.alerted
    }
}

pub(super) struct Shared {
    pub feed: Mutex<Feed>,
    changed: Condvar,
    stopped: AtomicBool,
    open: AtomicUsize,
    path: PathBuf,
}

impl Shared {
    pub fn set(&self, channel: &'static str, value: Value) {
        let message = value.to_string();
        let mut f = lock(&self.feed);
        match f.channels.iter_mut().find(|c| c.0 == channel) {
            Some(c) if *c.1 == message => return,
            Some(c) => {
                c.1 = Arc::new(message);
                c.2 += 1;
            }
            None => f.channels.push((channel, Arc::new(message), 1)),
        }
        self.changed.notify_all();
    }

    pub fn alert(&self, value: Value) {
        let mut f = lock(&self.feed);
        f.alerted += 1;
        let n = f.alerted;
        f.alerts.push_back((n, Arc::new(value.to_string())));
        if f.alerts.len() > MAX_ALERTS {
            f.alerts.pop_front();
        }
        self.changed.notify_all();
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.changed.notify_all();
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn come_and_go(&self, overlay: bool, come: bool) {
        let linked = {
            let mut f = lock(&self.feed);
            let step = |n: usize| if come { n + 1 } else { n.saturating_sub(1) };
            f.clients = step(f.clients);
            if overlay {
                f.linked = step(f.linked);
            }
            f.linked
        };
        self.set("linked", json!(linked));
    }
}

fn read_settings(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .filter(|b| b.len() <= MAX_SETTINGS)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write_settings(path: &Path, settings: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, settings.to_string())?;
    std::fs::rename(&part, path)
}

pub(super) fn start(port: u16, path: PathBuf) -> std::io::Result<(Arc<Shared>, u16)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let shared = Arc::new(Shared {
        feed: Mutex::default(),
        changed: Condvar::new(),
        stopped: AtomicBool::new(false),
        open: AtomicUsize::new(0),
        path,
    });
    shared.set("settings", read_settings(&shared.path));
    let own = shared.clone();
    std::thread::Builder::new()
        .name("stream overlay".into())
        .spawn(move || accept(&listener, &own, port))?;
    Ok((shared, port))
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>, port: u16) {
    while !shared.stopped() {
        match listener.accept() {
            Ok((stream, _)) => {
                if shared.open.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    shared.open.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let client = shared.clone();
                let spawned = std::thread::Builder::new()
                    .name("stream overlay client".into())
                    .spawn(move || {
                        if let Err(e) = serve(stream, &client, port) {
                            log::debug!("stream overlay: {e}");
                        }
                        client.open.fetch_sub(1, Ordering::Relaxed);
                    });
                if spawned.is_err() {
                    shared.open.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40))
            }
            Err(e) => {
                log::warn!("stream overlay: {e}");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

fn answer(s: &mut TcpStream, status: &str, ctype: &str, host: &str, body: &[u8]) -> Sent {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {}\r\nConnection: close\r\n\r\n",
        body.len(),
        csp(host)
    );
    s.write_all(head.as_bytes())
        .and_then(|()| s.write_all(body))
        .map_err(|e| e.to_string())
}

type Sent = Result<(), String>;

fn serve(mut s: TcpStream, shared: &Shared, port: u16) -> Sent {
    s.set_nonblocking(false).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    let _ = s.set_nodelay(true);
    let (req, size) = head(&s)?;
    s.read_exact(&mut vec![0u8; size])
        .map_err(|e| e.to_string())?;
    let mut words = req.split_whitespace();
    let method = words.next().unwrap_or("");
    let target = words.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let host = header(&req, "host").unwrap_or("");
    let refuse = |s: &mut TcpStream, status: &str| answer(s, status, "text/plain", "", b"");
    // (another name for this address: a web page that wants in, DNS rebinding)
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return refuse(&mut s, "403 Forbidden");
    }
    let origin = header(&req, "origin").map(|o| o.strip_prefix("http://") == Some(host));
    // (not every request of another site carries an Origin: an image does not)
    let foreign = origin == Some(false)
        || header(&req, "sec-fetch-site").is_some_and(|site| site != "same-origin");
    match (method, path) {
        ("GET", "/events") if foreign => refuse(&mut s, "403 Forbidden"),
        ("GET", "/events") => events(s, shared, query == "overlay"),
        ("GET" | "HEAD", _) => match FILES.iter().find(|f| f.0 == path) {
            Some((_, ctype, body)) => {
                let body = if method == "GET" { *body } else { &[] };
                answer(&mut s, "200 OK", ctype, host, body)
            }
            None => refuse(&mut s, "404 Not Found"),
        },
        ("POST", "/settings" | "/alert") => {
            let json = header(&req, "content-type") == Some("application/json");
            if origin != Some(true) || !json {
                return refuse(&mut s, "403 Forbidden");
            }
            let length = header(&req, "content-length").and_then(|n| n.parse::<usize>().ok());
            let Some(length) = length.filter(|n| *n <= MAX_SETTINGS) else {
                return refuse(&mut s, "413 Content Too Large");
            };
            let mut body = vec![0u8; length];
            s.read_exact(&mut body).map_err(|e| e.to_string())?;
            let sent = serde_json::from_slice::<Value>(&body)
                .ok()
                .filter(Value::is_object);
            let Some(sent) = sent else {
                return refuse(&mut s, "400 Bad Request");
            };
            if path == "/alert" {
                shared.alert(json!({ "kind": sent["kind"], "test": true }));
                return refuse(&mut s, "204 No Content");
            }
            let kept = write_settings(&shared.path, &sent);
            shared.set("settings", sent);
            match kept {
                Ok(()) => refuse(&mut s, "204 No Content"),
                Err(e) => {
                    log::warn!("stream overlay: the settings are not saved: {e}");
                    refuse(&mut s, "500 Internal Server Error")
                }
            }
        }
        _ => refuse(&mut s, "405 Method Not Allowed"),
    }
}

fn events(mut s: TcpStream, shared: &Shared, overlay: bool) -> Sent {
    s.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\nretry: 1000\n\n",
    )
    .map_err(|e| e.to_string())?;
    shared.come_and_go(overlay, true);
    let sent = pump(&mut s, shared);
    shared.come_and_go(overlay, false);
    sent
}

fn pump(s: &mut TcpStream, shared: &Shared) -> Sent {
    let mut seen: Vec<(&'static str, u64)> = Vec::new();
    let mut alerted = lock(&shared.feed).alerted;
    let mut out = String::new();
    while !shared.stopped() {
        out.clear();
        {
            let mut f = lock(&shared.feed);
            let news =
                f.alerted > alerted || f.channels.iter().any(|c| !seen.contains(&(c.0, c.2)));
            if !news {
                f = shared
                    .changed
                    .wait_timeout(f, HEARTBEAT)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            for (name, message, n) in &f.channels {
                if !seen.contains(&(*name, *n)) {
                    seen.retain(|c| c.0 != *name);
                    seen.push((name, *n));
                    out.push_str(&format!("event: {name}\ndata: {message}\n\n"));
                }
            }
            for (_, message) in f.alerts.iter().filter(|a| a.0 > alerted) {
                out.push_str(&format!("event: alert\ndata: {message}\n\n"));
            }
            alerted = f.alerted;
        }
        if out.is_empty() {
            out.push_str(":\n\n");
        }
        s.write_all(out.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
