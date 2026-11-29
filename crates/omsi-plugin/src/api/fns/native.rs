//! Full access (`native` permission): the whole file system (`fs.*`), any network address
//! (`net.*`: TCP clients and servers, UDP, two-way WebSockets), HTTP(S) requests (`http.*`),
//! commands, the environment and the system (`system.*`).
//!
//! Only a plugin the player gave full access reaches these (see
//! [`crate::native`]). Everything that waits on the network or a program runs on a thread of
//! its own, so the game never waits: a call returns a handle at once, and what happens comes
//! back through `poll` or, when a function was given, as a call of it in the plugin's next
//! frame. The `*_sync` style calls (`http.fetch`, `system.exec`) wait, which a trusted plugin may.

use super::{def, o, p};
use crate::api::{ApiError, ApiFn, Args, Ctx, Value};
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, UNIX_EPOCH};

const NEW: &str = "unreleased";

// ---------------------------------------------------------------- the plugin's handles

/// What happened on a socket, from its thread.
enum Ev {
    Open,
    Data(Vec<u8>, Option<SocketAddr>),
    Text(String),
    Accepted(TcpStream, SocketAddr),
    Closed(String),
}

/// What a socket's thread and the plugin share.
struct Shared {
    q: Mutex<VecDeque<Ev>>,
    state: Mutex<&'static str>,
    stop: AtomicBool,
}

impl Shared {
    fn new(state: &'static str) -> Arc<Shared> {
        Arc::new(Shared {
            q: Mutex::new(VecDeque::new()),
            state: Mutex::new(state),
            stop: AtomicBool::new(false),
        })
    }
    fn push(&self, e: Ev) {
        self.q
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(e);
    }
    fn set(&self, s: &'static str) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }
    fn get(&self) -> &'static str {
        *self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

enum Out {
    Tcp(Arc<Mutex<Option<TcpStream>>>),
    Udp(Arc<UdpSocket>),
    Ws(mpsc::Sender<WsOut>),
    None,
}

enum WsOut {
    Text(String),
    Binary(Vec<u8>),
}

struct Sock {
    kind: &'static str,
    shared: Arc<Shared>,
    out: Out,
    local: Option<SocketAddr>,
    peer: Option<SocketAddr>,
    /// The function that hears its events (else they wait for `net.poll`).
    cb: Option<u64>,
}

/// A request or command on its thread; its result once it came.
struct Job {
    rx: mpsc::Receiver<Value>,
    cb: Option<u64>,
    done: Option<Value>,
}

/// A plugin's sockets, requests and commands.
#[derive(Default)]
pub struct NativeIo {
    next: u64,
    socks: BTreeMap<u64, Sock>,
    jobs: BTreeMap<u64, Job>,
}

impl NativeIo {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn add_sock(&mut self, s: Sock) -> u64 {
        let id = self.id();
        self.socks.insert(id, s);
        id
    }

    fn add_job(&mut self, rx: mpsc::Receiver<Value>, cb: Option<u64>) -> u64 {
        let id = self.id();
        self.jobs.insert(id, Job { rx, cb, done: None });
        id
    }

    /// The events of socket `id` that came, as the plugin sees them (accepted connections
    /// become handles here).
    fn drain(&mut self, id: u64) -> Vec<Value> {
        let Some(s) = self.socks.get(&id) else {
            return Vec::new();
        };
        let evs: Vec<Ev> = s
            .shared
            .q
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        let mut out = Vec::new();
        for e in evs {
            out.push(match e {
                Ev::Open => Value::map([("type", "open".into())]),
                Ev::Data(d, from) => {
                    let mut m = vec![("type", "data".into()), ("data", data_value(d))];
                    if let Some(a) = from {
                        m.push(("host", a.ip().to_string().into()));
                        m.push(("port", (a.port() as i64).into()));
                    }
                    super::rec(m)
                }
                Ev::Text(t) => Value::map([("type", "data".into()), ("data", t.into())]),
                Ev::Closed(why) => Value::map([("type", "closed".into()), ("reason", why.into())]),
                Ev::Accepted(stream, addr) => {
                    let h = tcp_from_stream(self, stream, Some(addr));
                    Value::map([
                        ("type", "accept".into()),
                        ("handle", (h as i64).into()),
                        ("host", addr.ip().to_string().into()),
                        ("port", (addr.port() as i64).into()),
                    ])
                }
            });
        }
        out
    }

    fn close(&mut self, id: u64) -> Option<u64> {
        let s = self.socks.remove(&id)?;
        s.shared.stop.store(true, Ordering::Release);
        s.shared.set("closed");
        if let Out::Tcp(t) = &s.out
            && let Some(t) = t.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        {
            let _ = t.shutdown(std::net::Shutdown::Both);
        }
        s.cb
    }

    /// Everything stops: the plugin went.
    pub fn close_all(&mut self) {
        let ids: Vec<u64> = self.socks.keys().copied().collect();
        for id in ids {
            self.close(id);
        }
        self.jobs.clear();
    }
}

/// Bytes as a text when they are one, else as bytes (a Lua string either way).
fn data_value(d: Vec<u8>) -> Value {
    match String::from_utf8(d) {
        Ok(s) => Value::Str(s),
        Err(e) => Value::Bytes(e.into_bytes()),
    }
}

fn bytes(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::Bytes(b) => Some(b.clone()),
        Value::Nil => None,
        v => v.to_text().map(String::into_bytes),
    }
}

/// The callbacks with something for them, called in the plugin's frame: false when the
/// plugin was switched off on the way.
pub(crate) fn deliver(ctx: &mut Ctx<'_>) -> bool {
    if !ctx.state().native {
        return true;
    }
    let mut calls: Vec<(u64, Value, bool)> = Vec::new();
    {
        let io = &mut ctx.state().native_io;
        let listened: Vec<(u64, u64)> = io
            .socks
            .iter()
            .filter_map(|(id, s)| s.cb.map(|cb| (*id, cb)))
            .collect();
        for (id, cb) in listened {
            for e in io.drain(id) {
                let mut e = e;
                // (an `accept` names the new connection `handle`, its server `listener`)
                if let Value::Map(m) = &mut e {
                    let key = if m.iter().any(|(k, _)| k == "handle") {
                        "listener"
                    } else {
                        "handle"
                    };
                    m.push((key.into(), (id as i64).into()));
                }
                calls.push((cb, e, false));
            }
        }
        let mut finished = Vec::new();
        for (id, j) in io.jobs.iter_mut() {
            if j.done.is_none()
                && let Ok(v) = j.rx.try_recv()
            {
                j.done = Some(v);
            }
            if let (Some(cb), Some(_)) = (j.cb, &j.done) {
                finished.push((*id, cb));
            }
        }
        for (id, cb) in finished {
            if let Some(j) = io.jobs.remove(&id) {
                calls.push((cb, j.done.unwrap_or_default(), true));
            }
        }
    }
    for (cb, v, release) in calls {
        let r = ctx.invoke(cb, vec![v]);
        if release {
            ctx.release(cb);
        }
        if let Err(e) = r {
            let (io, s) = ctx.both();
            s.record_error(io, &e);
            if s.disabled {
                return false;
            }
        }
    }
    true
}

fn opt_cb(a: &Args, i: usize) -> Result<Option<u64>, ApiError> {
    match a.get(i) {
        Value::Nil => Ok(None),
        _ => a.callback(i).map(Some),
    }
}

fn keep(c: &mut Ctx<'_>, cb: Option<u64>) {
    if let Some(cb) = cb {
        c.retain(cb);
    }
}

fn handle(a: &Args, i: usize) -> Result<u64, ApiError> {
    let h = a.int(i)?;
    u64::try_from(h).map_err(|_| ApiError(format!("omsi.{}: no handle {h}", a.f.name)))
}

fn or_reason(r: Result<Value, String>) -> Value {
    match r {
        Ok(v) => v,
        Err(why) => Value::List(vec![Value::Nil, Value::Str(why)]),
    }
}

fn done(r: Result<(), String>) -> Value {
    super::core::ok_or_reason(r)
}

// ---------------------------------------------------------------- sockets

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name(format!("plugin-{name}"))
        .spawn(f);
}

fn resolve(host: &str, port: u16) -> Result<SocketAddr, String> {
    (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("{host}:{port}: {e}"))?
        .next()
        .ok_or_else(|| format!("{host}: no address"))
}

/// The reading half of a TCP connection.
fn tcp_reader(mut stream: TcpStream, shared: Arc<Shared>) {
    let mut buf = vec![0u8; 64 << 10];
    loop {
        if shared.stopped() {
            return;
        }
        match stream.read(&mut buf) {
            Ok(0) => {
                shared.set("closed");
                shared.push(Ev::Closed("closed by the other side".into()));
                return;
            }
            Ok(n) => shared.push(Ev::Data(buf[..n].to_vec(), None)),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                if !shared.stopped() {
                    shared.set("closed");
                    shared.push(Ev::Closed(e.to_string()));
                }
                return;
            }
        }
    }
}

fn tcp_from_stream(io: &mut NativeIo, stream: TcpStream, peer: Option<SocketAddr>) -> u64 {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let shared = Shared::new("open");
    let local = stream.local_addr().ok();
    let reader = stream.try_clone();
    let out = Arc::new(Mutex::new(Some(stream)));
    if let Ok(r) = reader {
        let sh = shared.clone();
        spawn("tcp", move || tcp_reader(r, sh));
    }
    io.add_sock(Sock {
        kind: "tcp",
        shared,
        out: Out::Tcp(out),
        local,
        peer,
        cb: None,
    })
}

fn tcp_connect(c: &mut Ctx<'_>, host: String, port: u16, timeout: f64, cb: Option<u64>) -> u64 {
    let shared = Shared::new("connecting");
    let slot: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
    let (sh, sl) = (shared.clone(), slot.clone());
    spawn("tcp", move || {
        let r = resolve(&host, port).and_then(|a| {
            TcpStream::connect_timeout(&a, Duration::from_secs_f64(timeout.max(0.1)))
                .map_err(|e| format!("{host}:{port}: {e}"))
        });
        match r {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                let reader = s.try_clone();
                *sl.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
                if sh.stopped() {
                    return;
                }
                sh.set("open");
                sh.push(Ev::Open);
                match reader {
                    Ok(r) => tcp_reader(r, sh),
                    Err(e) => sh.push(Ev::Closed(e.to_string())),
                }
            }
            Err(e) => {
                sh.set("failed");
                sh.push(Ev::Closed(e));
            }
        }
    });
    keep(c, cb);
    c.state().native_io.add_sock(Sock {
        kind: "tcp",
        shared,
        out: Out::Tcp(slot),
        local: None,
        peer: None,
        cb,
    })
}

fn tcp_listen(c: &mut Ctx<'_>, host: &str, port: u16, cb: Option<u64>) -> Result<u64, String> {
    let l = TcpListener::bind((host, port)).map_err(|e| format!("{host}:{port}: {e}"))?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let local = l.local_addr().ok();
    let shared = Shared::new("listening");
    let sh = shared.clone();
    spawn("tcp-listen", move || {
        loop {
            if sh.stopped() {
                return;
            }
            match l.accept() {
                Ok((s, a)) => sh.push(Ev::Accepted(s, a)),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => {
                    sh.set("failed");
                    sh.push(Ev::Closed(e.to_string()));
                    return;
                }
            }
        }
    });
    keep(c, cb);
    Ok(c.state().native_io.add_sock(Sock {
        kind: "listener",
        shared,
        out: Out::None,
        local,
        peer: None,
        cb,
    }))
}

fn udp_open(c: &mut Ctx<'_>, host: &str, port: u16, cb: Option<u64>) -> Result<u64, String> {
    let s = UdpSocket::bind((host, port)).map_err(|e| format!("{host}:{port}: {e}"))?;
    let _ = s.set_broadcast(true);
    s.set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|e| e.to_string())?;
    let local = s.local_addr().ok();
    let s = Arc::new(s);
    let shared = Shared::new("open");
    let (sh, rs) = (shared.clone(), s.clone());
    spawn("udp", move || {
        let mut buf = vec![0u8; 65536];
        loop {
            if sh.stopped() {
                return;
            }
            match rs.recv_from(&mut buf) {
                Ok((n, from)) => sh.push(Ev::Data(buf[..n].to_vec(), Some(from))),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                            // (Windows: an earlier datagram was refused)
                            | std::io::ErrorKind::ConnectionReset
                    ) => {}
                Err(e) => {
                    sh.set("closed");
                    sh.push(Ev::Closed(e.to_string()));
                    return;
                }
            }
        }
    });
    keep(c, cb);
    Ok(c.state().native_io.add_sock(Sock {
        kind: "udp",
        shared,
        out: Out::Udp(s),
        local,
        peer: None,
        cb,
    }))
}

fn ws_connect(
    c: &mut Ctx<'_>,
    url: String,
    headers: Vec<(String, String)>,
    cb: Option<u64>,
) -> u64 {
    let shared = Shared::new("connecting");
    let (tx, rx) = mpsc::channel::<WsOut>();
    let sh = shared.clone();
    spawn("ws", move || {
        use tungstenite::client::IntoClientRequest;
        use tungstenite::stream::MaybeTlsStream;
        use tungstenite::{Error, Message};
        let req = url
            .as_str()
            .into_client_request()
            .map_err(|e| e.to_string());
        let req = req.and_then(|mut r| {
            for (k, v) in headers {
                let name = tungstenite::http::HeaderName::from_bytes(k.as_bytes())
                    .map_err(|e| e.to_string())?;
                let val =
                    tungstenite::http::HeaderValue::from_str(&v).map_err(|e| e.to_string())?;
                r.headers_mut().insert(name, val);
            }
            Ok(r)
        });
        let mut ws = match req.and_then(|r| tungstenite::connect(r).map_err(|e| e.to_string())) {
            Ok((ws, _)) => ws,
            Err(e) => {
                sh.set("failed");
                sh.push(Ev::Closed(format!("{url}: {e}")));
                return;
            }
        };
        let t = Some(Duration::from_millis(10));
        let _ = match ws.get_mut() {
            MaybeTlsStream::Plain(s) => s.set_read_timeout(t),
            MaybeTlsStream::Rustls(s) => s.get_mut().set_read_timeout(t),
            _ => Ok(()),
        };
        sh.set("open");
        sh.push(Ev::Open);
        loop {
            if sh.stopped() {
                let _ = ws.close(None);
                let _ = ws.flush();
                return;
            }
            while let Ok(m) = rx.try_recv() {
                let m = match m {
                    WsOut::Text(t) => Message::text(t),
                    WsOut::Binary(b) => Message::binary(b),
                };
                if let Err(e) = ws.send(m) {
                    sh.set("closed");
                    sh.push(Ev::Closed(e.to_string()));
                    return;
                }
            }
            match ws.read() {
                Ok(Message::Text(t)) => sh.push(Ev::Text(t.to_string())),
                Ok(Message::Binary(b)) => sh.push(Ev::Data(b.to_vec(), None)),
                Ok(Message::Close(f)) => {
                    sh.set("closed");
                    sh.push(Ev::Closed(
                        f.map(|f| f.reason.to_string())
                            .unwrap_or_else(|| "closed by the server".into()),
                    ));
                    return;
                }
                Ok(_) => {}
                Err(Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => {
                    sh.set("closed");
                    sh.push(Ev::Closed(e.to_string()));
                    return;
                }
            }
        }
    });
    keep(c, cb);
    c.state().native_io.add_sock(Sock {
        kind: "websocket",
        shared,
        out: Out::Ws(tx),
        local: None,
        peer: None,
        cb,
    })
}

fn send(c: &mut Ctx<'_>, h: u64, data: Vec<u8>, to: Option<(String, u16)>) -> Result<(), String> {
    let s = c
        .state()
        .native_io
        .socks
        .get(&h)
        .ok_or_else(|| format!("no handle {h}"))?;
    match &s.out {
        Out::Tcp(t) => {
            let mut g = t.lock().unwrap_or_else(|e| e.into_inner());
            let t = g.as_mut().ok_or("not connected yet")?;
            t.write_all(&data).map_err(|e| e.to_string())
        }
        Out::Udp(u) => {
            let (host, port) = to.ok_or("a UDP send needs the host and the port")?;
            let a = resolve(&host, port)?;
            u.send_to(&data, a).map(|_| ()).map_err(|e| e.to_string())
        }
        Out::Ws(tx) => {
            if s.shared.get() == "closed" || s.shared.get() == "failed" {
                return Err("the connection is closed".into());
            }
            let m = match String::from_utf8(data) {
                Ok(t) => WsOut::Text(t),
                Err(e) => WsOut::Binary(e.into_bytes()),
            };
            tx.send(m)
                .map_err(|_| "the connection is closed".to_string())
        }
        Out::None => Err("a listener sends nothing: send on the accepted handles".into()),
    }
}

fn port(a: &Args, i: usize) -> Result<u16, ApiError> {
    let n = a.int(i)?;
    u16::try_from(n).map_err(|_| ApiError(format!("omsi.{}: port {n} is not 0-65535", a.f.name)))
}

fn opt_port(a: &Args, i: usize) -> Result<Option<u16>, ApiError> {
    match a.get(i) {
        Value::Nil => Ok(None),
        _ => port(a, i).map(Some),
    }
}

fn addr_fields(m: &mut Vec<(&'static str, Value)>, prefix: &'static str, a: Option<SocketAddr>) {
    if let Some(a) = a {
        let (h, p) = match prefix {
            "local" => ("local_host", "local_port"),
            _ => ("peer_host", "peer_port"),
        };
        m.push((h, a.ip().to_string().into()));
        m.push((p, (a.port() as i64).into()));
    }
}

// ---------------------------------------------------------------- HTTP

struct HttpReq {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: f64,
}

fn http_req(v: &Value) -> Result<HttpReq, String> {
    if let Some(url) = v.to_text() {
        return Ok(HttpReq {
            url,
            method: "GET".into(),
            headers: Vec::new(),
            body: None,
            timeout: 30.0,
        });
    }
    let url = v
        .get("url")
        .and_then(Value::to_text)
        .ok_or("the request needs a url")?;
    let method = v
        .get("method")
        .and_then(Value::to_text)
        .unwrap_or_else(|| "GET".into())
        .to_ascii_uppercase();
    let headers = match v.get("headers") {
        Some(Value::Map(m)) => m
            .iter()
            .filter_map(|(k, v)| v.to_text().map(|v| (k.clone(), v)))
            .collect(),
        _ => Vec::new(),
    };
    let body = v.get("body").and_then(bytes);
    let timeout = v.get("timeout").and_then(Value::as_f64).unwrap_or(30.0);
    Ok(HttpReq {
        url,
        method,
        headers,
        body,
        timeout,
    })
}

/// One HTTP request, waiting for its answer: `{status, ok, headers, body}`, or
/// `{error}` when there was none.
fn http_run(r: HttpReq) -> Value {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs_f64(r.timeout.max(0.1)))
        .redirects(8)
        .build();
    let mut req = agent.request(&r.method, &r.url);
    for (k, v) in &r.headers {
        req = req.set(k, v);
    }
    let res = match r.body {
        Some(b) => req.send_bytes(&b),
        None => req.call(),
    };
    let resp = match res {
        Ok(resp) => resp,
        Err(ureq::Error::Status(_, resp)) => resp,
        Err(e) => return Value::map([("ok", false.into()), ("error", e.to_string().into())]),
    };
    let status = resp.status() as i64;
    let headers: Vec<(String, Value)> = resp
        .headers_names()
        .into_iter()
        .filter_map(|n| {
            resp.header(&n)
                .map(|v| (n.clone(), Value::Str(v.to_string())))
        })
        .collect();
    let url = resp.get_url().to_string();
    let mut body = Vec::new();
    if let Err(e) = resp.into_reader().read_to_end(&mut body) {
        return Value::map([("ok", false.into()), ("error", e.to_string().into())]);
    }
    Value::map([
        ("ok", ((200..300).contains(&status)).into()),
        ("status", status.into()),
        ("url", url.into()),
        ("headers", Value::Map(headers)),
        ("body", data_value(body)),
    ])
}

// ---------------------------------------------------------------- commands

struct Cmd {
    program: String,
    args: Vec<String>,
    shell: bool,
    cwd: Option<PathBuf>,
    env: Vec<(String, String)>,
    input: Option<Vec<u8>>,
}

fn cmd_of(c: &mut Ctx<'_>, a: &Args) -> Result<Cmd, ApiError> {
    let program = a.str(0)?;
    let opts = a.opt_table(1)?.cloned().unwrap_or(Value::Nil);
    let args: Vec<String> = opts
        .get("args")
        .map(|v| v.items().iter().filter_map(Value::to_text).collect())
        .unwrap_or_default();
    let shell = opts
        .get("shell")
        .map(Value::truthy)
        .unwrap_or(opts.get("args").is_none());
    let cwd = opts
        .get("cwd")
        .and_then(Value::to_text)
        .map(|p| resolve_path(c, &p));
    let env = match opts.get("env") {
        Some(Value::Map(m)) => m
            .iter()
            .filter_map(|(k, v)| v.to_text().map(|v| (k.clone(), v)))
            .collect(),
        _ => Vec::new(),
    };
    let input = opts.get("input").and_then(bytes);
    Ok(Cmd {
        program,
        args,
        shell,
        cwd,
        env,
        input,
    })
}

fn command(cmd: &Cmd) -> std::process::Command {
    let mut p = if cmd.shell {
        #[cfg(windows)]
        {
            let mut p = std::process::Command::new("cmd");
            p.arg("/C").arg(&cmd.program);
            p
        }
        #[cfg(not(windows))]
        {
            let mut p = std::process::Command::new("sh");
            p.arg("-c").arg(&cmd.program);
            p
        }
    } else {
        std::process::Command::new(&cmd.program)
    };
    p.args(&cmd.args);
    if let Some(d) = &cmd.cwd {
        p.current_dir(d);
    }
    for (k, v) in &cmd.env {
        p.env(k, v);
    }
    p
}

/// Runs a command to its end: `{code, ok, stdout, stderr}`, or `{error}`.
fn cmd_run(cmd: Cmd) -> Value {
    use std::process::Stdio;
    let mut p = command(&cmd);
    p.stdin(if cmd.input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = match p.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Value::map([
                ("ok", false.into()),
                ("error", format!("{}: {e}", cmd.program).into()),
            ]);
        }
    };
    if let (Some(input), Some(mut stdin)) = (cmd.input, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    match child.wait_with_output() {
        Ok(o) => Value::map([
            ("ok", o.status.success().into()),
            ("code", Value::opt(o.status.code().map(|c| c as i64))),
            ("stdout", data_value(o.stdout)),
            ("stderr", data_value(o.stderr)),
        ]),
        Err(e) => Value::map([("ok", false.into()), ("error", e.to_string().into())]),
    }
}

// ---------------------------------------------------------------- files

/// A path as the plugin wrote it: absolute as it is, `~` the home folder, anything else
/// from the plugin's own folder (its data folder when it has none).
fn resolve_path(c: &mut Ctx<'_>, p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/").or_else(|| (p == "~").then_some(""))
        && let Some(home) = home()
    {
        return home.join(rest);
    }
    let path = Path::new(p);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let s = c.state();
    s.folder
        .clone()
        .unwrap_or_else(|| s.data_dir.clone())
        .join(path)
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn secs(t: std::io::Result<std::time::SystemTime>) -> Value {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(Value::Nil, |d| Value::Num(d.as_secs_f64()))
}

fn stat(path: &Path) -> Result<Value, String> {
    let m = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Value::map([
        ("dir", m.is_dir().into()),
        ("file", m.is_file().into()),
        ("size", (m.len() as i64).into()),
        ("modified", secs(m.modified())),
        ("created", secs(m.created())),
        ("readonly", m.permissions().readonly().into()),
        (
            "link",
            std::fs::symlink_metadata(path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
                .into(),
        ),
    ]))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_dir(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from, to).map(|_| ())
    }
}

fn os_name() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "linux"
    }
}

fn str_list(v: &Value) -> Vec<(String, String)> {
    match v {
        Value::Map(m) => m
            .iter()
            .filter_map(|(k, v)| v.to_text().map(|v| (k.clone(), v)))
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) static FNS: &[ApiFn] = &[
    // ------------------------------------------------------------ fs
    def!(
        "fs.read",
        "system",
        [p("path", "string")],
        "the file's content, or nil and the reason",
        "Reads any file of the computer. A relative path is from the plugin's own folder, `~/` the home folder. Binary files come back whole (a Lua string; `{\"$b64\": ...}` in JSON).",
        NEW,
        Native,
        true,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            Ok::<_, ApiError>(or_reason(
                std::fs::read(&path)
                    .map(data_value)
                    .map_err(|e| format!("{}: {e}", path.display())),
            ))
        }
    ),
    def!(
        "fs.write",
        "system",
        [
            p("path", "string"),
            p("data", "string"),
            o("append", "bool")
        ],
        "true, or false and the reason",
        "Writes (or with `append` adds to) any file of the computer; its folders are made.",
        NEW,
        Native,
        true,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            let data = bytes(a.get(1)).unwrap_or_default();
            let append = a.flag(2, false);
            Ok::<_, ApiError>(done(
                (|| {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    if append {
                        std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&path)?
                            .write_all(&data)
                    } else {
                        std::fs::write(&path, &data)
                    }
                })()
                .map_err(|e: std::io::Error| format!("{}: {e}", path.display())),
            ))
        }
    ),
    def!(
        "fs.list",
        "system",
        [p("path", "string")],
        "a list of `{name, path, dir, size, modified}`, or nil and the reason",
        "The entries of any folder, sorted by name.",
        NEW,
        Native,
        true,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            Ok::<_, ApiError>(or_reason((|| {
                let mut v: Vec<(String, Value)> = Vec::new();
                for e in std::fs::read_dir(&path).map_err(|e| format!("{}: {e}", path.display()))? {
                    let Ok(e) = e else { continue };
                    let name = e.file_name().to_string_lossy().into_owned();
                    let m = e.metadata().ok();
                    v.push((
                        name.clone(),
                        Value::map([
                            ("name", name.into()),
                            ("path", e.path().to_string_lossy().into_owned().into()),
                            ("dir", m.as_ref().is_some_and(|m| m.is_dir()).into()),
                            ("size", (m.as_ref().map_or(0, |m| m.len()) as i64).into()),
                            ("modified", m.map_or(Value::Nil, |m| secs(m.modified()))),
                        ]),
                    ));
                }
                v.sort_by(|a, b| a.0.cmp(&b.0));
                Ok(Value::List(vec![Value::List(
                    v.into_iter().map(|(_, v)| v).collect(),
                )]))
            })()))
        }
    ),
    def!(
        "fs.stat",
        "system",
        [p("path", "string")],
        "`{dir, file, size, modified, created, readonly, link}`, or nil and the reason",
        "What is at `path` (times in seconds since 1970).",
        NEW,
        Native,
        true,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            Ok::<_, ApiError>(or_reason(stat(&path).map(|v| Value::List(vec![v]))))
        }
    ),
    def!(
        "fs.exists",
        "system",
        [p("path", "string")],
        "boolean",
        "Whether anything is at `path`.",
        NEW,
        Native,
        false,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            path.exists()
        }
    ),
    def!(
        "fs.mkdir",
        "system",
        [p("path", "string")],
        "true, or false and the reason",
        "Makes a folder and the folders above it.",
        NEW,
        Native,
        true,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            Ok::<_, ApiError>(done(
                std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display())),
            ))
        }
    ),
    def!(
        "fs.remove",
        "system",
        [p("path", "string"), o("recursive", "bool")],
        "true, or false and the reason",
        "Deletes a file or an empty folder; with `recursive`, a folder and everything in it.",
        NEW,
        Native,
        true,
        |c, a| {
            let path = resolve_path(c, &a.str(0)?);
            let recursive = a.flag(1, false);
            Ok::<_, ApiError>(done(
                (if path.is_dir() {
                    if recursive {
                        std::fs::remove_dir_all(&path)
                    } else {
                        std::fs::remove_dir(&path)
                    }
                } else {
                    std::fs::remove_file(&path)
                })
                .map_err(|e| format!("{}: {e}", path.display())),
            ))
        }
    ),
    def!(
        "fs.rename",
        "system",
        [p("from", "string"), p("to", "string")],
        "true, or false and the reason",
        "Moves or renames a file or folder.",
        NEW,
        Native,
        true,
        |c, a| {
            let (from, to) = (resolve_path(c, &a.str(0)?), resolve_path(c, &a.str(1)?));
            Ok::<_, ApiError>(done(
                std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", from.display())),
            ))
        }
    ),
    def!(
        "fs.copy",
        "system",
        [p("from", "string"), p("to", "string")],
        "true, or false and the reason",
        "Copies a file, or a folder with everything in it.",
        NEW,
        Native,
        true,
        |c, a| {
            let (from, to) = (resolve_path(c, &a.str(0)?), resolve_path(c, &a.str(1)?));
            Ok::<_, ApiError>(done(
                copy_dir(&from, &to).map_err(|e| format!("{}: {e}", from.display())),
            ))
        }
    ),
    def!(
        "fs.paths",
        "system",
        [],
        "`{plugin, data, game, home, temp, exe}`",
        "Where things are: the plugin's own folder, its data folder, the game's working folder, the home folder, the temporary folder and the game's program.",
        NEW,
        Native,
        false,
        |c, a| {
            let s = c.state();
            let path = |p: Option<PathBuf>| Value::opt(p.map(|p| p.to_string_lossy().into_owned()));
            Value::map([
                ("plugin", path(s.folder.clone())),
                ("data", path(Some(s.data_dir.clone()))),
                ("game", path(std::env::current_dir().ok())),
                ("home", path(home())),
                ("temp", path(Some(std::env::temp_dir()))),
                ("exe", path(std::env::current_exe().ok())),
            ])
        }
    ),
    // ------------------------------------------------------------ net
    def!(
        "net.tcp",
        "system",
        [
            p("host", "string"),
            p("port", "integer"),
            o("on_event", "function"),
            o("timeout", "number")
        ],
        "a handle",
        "Opens a TCP connection to any host. It connects on its own thread: events (`open`, `data`, `closed`) come to `on_event(event)` in the next frames, or wait for `net.poll`. Send with `net.send`.",
        NEW,
        Native,
        false,
        |c, a| {
            let (host, port, cb) = (a.str(0)?, port(&a, 1)?, opt_cb(&a, 2)?);
            let timeout = a.opt_num(3)?.unwrap_or(10.0);
            tcp_connect(c, host, port, timeout, cb) as i64
        }
    ),
    def!(
        "net.listen",
        "system",
        [
            p("port", "integer"),
            o("on_event", "function"),
            o("host", "string")
        ],
        "a handle, or nil and the reason",
        "A TCP server on `port` (0: any free one, see `net.info`), on every address unless `host` names one. Each connection that comes is an `accept` event with its own `handle`, which then has its own `data` and `closed` events.",
        NEW,
        Native,
        true,
        |c, a| {
            let (port, cb) = (port(&a, 0)?, opt_cb(&a, 1)?);
            let host = a.opt_str(2)?.unwrap_or_else(|| "0.0.0.0".into());
            Ok::<_, ApiError>(or_reason(
                tcp_listen(c, &host, port, cb).map(|h| Value::List(vec![(h as i64).into()])),
            ))
        }
    ),
    def!(
        "net.udp",
        "system",
        [
            o("port", "integer"),
            o("on_event", "function"),
            o("host", "string")
        ],
        "a handle, or nil and the reason",
        "A UDP socket bound to `port` (default any free one), able to send to and hear from any address, broadcast too. Each datagram is a `data` event with the sender's `host` and `port`.",
        NEW,
        Native,
        true,
        |c, a| {
            let (port, cb) = (opt_port(&a, 0)?.unwrap_or(0), opt_cb(&a, 1)?);
            let host = a.opt_str(2)?.unwrap_or_else(|| "0.0.0.0".into());
            Ok::<_, ApiError>(or_reason(
                udp_open(c, &host, port, cb).map(|h| Value::List(vec![(h as i64).into()])),
            ))
        }
    ),
    def!(
        "net.websocket",
        "system",
        [
            p("url", "string"),
            o("on_event", "function"),
            o("headers", "table")
        ],
        "a handle",
        "A two-way WebSocket connection to any `ws://` or `wss://` address, with extra request `headers` if given. Text messages are `data` events with a text, binary ones with bytes; `net.send` sends a text (or bytes, which go as a binary message).",
        NEW,
        Native,
        false,
        |c, a| {
            let (url, cb) = (a.str(0)?, opt_cb(&a, 1)?);
            let headers = str_list(a.get(2));
            ws_connect(c, url, headers, cb) as i64
        }
    ),
    def!(
        "net.send",
        "system",
        [
            p("handle", "integer"),
            p("data", "string"),
            o("host", "string"),
            o("port", "integer")
        ],
        "true, or false and the reason",
        "Sends `data` on a connection; a UDP socket sends one datagram to `host`:`port`.",
        NEW,
        Native,
        true,
        |c, a| {
            let h = handle(&a, 0)?;
            let data = bytes(a.get(1)).unwrap_or_default();
            let to = match (a.opt_str(2)?, opt_port(&a, 3)?) {
                (Some(h), Some(p)) => Some((h, p)),
                _ => None,
            };
            Ok::<_, ApiError>(done(send(c, h, data, to)))
        }
    ),
    def!(
        "net.poll",
        "system",
        [p("handle", "integer")],
        "a list of events",
        "Takes the events of a connection that came since the last call, oldest first: `{type = \"open\"}`, `{type = \"data\", data, host, port}`, `{type = \"accept\", handle, host, port}` (the new connection's handle), `{type = \"closed\", reason}`. A connection with an `on_event` function gets them there instead, with `handle` (and, for `accept`, `listener`) naming where they came from.",
        NEW,
        Native,
        false,
        |c, a| {
            let h = handle(&a, 0)?;
            Value::List(c.state().native_io.drain(h))
        }
    ),
    def!(
        "net.info",
        "system",
        [p("handle", "integer")],
        "`{kind, state, local_host, local_port, peer_host, peer_port}` or nil",
        "What a connection is (`tcp`, `listener`, `udp`, `websocket`) and does (`connecting`, `open`, `listening`, `closed`, `failed`), and its addresses.",
        NEW,
        Native,
        false,
        |c, a| {
            let h = handle(&a, 0)?;
            c.state().native_io.socks.get(&h).map(|s| {
                let mut m = vec![("kind", s.kind.into()), ("state", s.shared.get().into())];
                let local = s.local.or_else(|| match &s.out {
                    Out::Tcp(t) => t
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().and_then(|t| t.local_addr().ok())),
                    _ => None,
                });
                let peer = s.peer.or_else(|| match &s.out {
                    Out::Tcp(t) => t
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().and_then(|t| t.peer_addr().ok())),
                    _ => None,
                });
                addr_fields(&mut m, "local", local);
                addr_fields(&mut m, "peer", peer);
                super::rec(m)
            })
        }
    ),
    def!(
        "net.close",
        "system",
        [p("handle", "integer")],
        "boolean",
        "Closes a connection, server or socket.",
        NEW,
        Native,
        false,
        |c, a| {
            let h = handle(&a, 0)?;
            let had = c.state().native_io.socks.contains_key(&h);
            if let Some(cb) = c.state().native_io.close(h) {
                c.release(cb);
            }
            had
        }
    ),
    def!(
        "net.lookup",
        "system",
        [p("host", "string")],
        "a list of addresses, or nil and the reason",
        "The IP addresses of a host name (this waits for the answer).",
        NEW,
        Native,
        true,
        |c, a| {
            let host = a.str(0)?;
            Ok::<_, ApiError>(or_reason(
                (host.as_str(), 0)
                    .to_socket_addrs()
                    .map(|i| {
                        let mut v: Vec<String> = i.map(|a| a.ip().to_string()).collect();
                        v.dedup();
                        Value::List(vec![Value::List(v.into_iter().map(Value::from).collect())])
                    })
                    .map_err(|e| format!("{host}: {e}")),
            ))
        }
    ),
    // ------------------------------------------------------------ http
    def!(
        "http.request",
        "system",
        [p("request", "any"), o("on_done", "function")],
        "a handle",
        "An HTTP(S) request on its own thread: `request` is a URL or `{url, method, headers, body, timeout}`. The answer `{ok, status, url, headers, body}` (or `{ok = false, error}`) comes to `on_done(answer)` in a later frame, or from `http.poll(handle)`.",
        NEW,
        Native,
        false,
        |c, a| {
            let req =
                http_req(a.get(0)).map_err(|e| ApiError(format!("omsi.http.request: {e}")))?;
            let cb = opt_cb(&a, 1)?;
            let (tx, rx) = mpsc::channel();
            spawn("http", move || {
                let _ = tx.send(http_run(req));
            });
            keep(c, cb);
            c.state().native_io.add_job(rx, cb) as i64
        }
    ),
    def!(
        "http.poll",
        "system",
        [p("handle", "integer")],
        "the answer, or nil while it has not come",
        "The answer of an `http.request` or `system.spawn` without a function. Once given, the handle is forgotten.",
        NEW,
        Native,
        false,
        |c, a| {
            let h = handle(&a, 0)?;
            poll_job(c, h)
        }
    ),
    def!(
        "http.fetch",
        "system",
        [p("request", "any")],
        "`{ok, status, url, headers, body}` or `{ok = false, error}`",
        "As `http.request`, but waits for the answer (the game waits too: keep it for loading, or short requests).",
        NEW,
        Native,
        false,
        |c, a| {
            let req = http_req(a.get(0)).map_err(|e| ApiError(format!("omsi.http.fetch: {e}")))?;
            http_run(req)
        }
    ),
    // ------------------------------------------------------------ sys
    def!(
        "system.exec",
        "system",
        [p("command", "string"), o("options", "table")],
        "`{ok, code, stdout, stderr}` or `{ok = false, error}`",
        "Runs a command and waits for it: through the shell (`sh -c`, `cmd /C`), or with `options.args` the program itself with those arguments. Options: `args`, `shell`, `cwd`, `env` (a table of variables), `input` (its standard input).",
        NEW,
        Native,
        false,
        |c, a| {
            let cmd = cmd_of(c, &a)?;
            cmd_run(cmd)
        }
    ),
    def!(
        "system.spawn",
        "system",
        [
            p("command", "string"),
            o("options", "table"),
            o("on_done", "function")
        ],
        "a handle",
        "As `system.exec`, on its own thread: the result comes to `on_done(result)` in a later frame, or from `http.poll(handle)`. With `options.detach` the program is only started and left to run; the result is then `{ok, pid}` at once.",
        NEW,
        Native,
        false,
        |c, a| {
            let cmd = cmd_of(c, &a)?;
            let detach = a.get(1).get("detach").is_some_and(Value::truthy);
            let cb = opt_cb(&a, 2)?;
            let (tx, rx) = mpsc::channel();
            if detach {
                let mut p = command(&cmd);
                p.stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let _ = tx.send(match p.spawn() {
                    Ok(child) => {
                        Value::map([("ok", true.into()), ("pid", (child.id() as i64).into())])
                    }
                    Err(e) => Value::map([("ok", false.into()), ("error", e.to_string().into())]),
                });
            } else {
                spawn("cmd", move || {
                    let _ = tx.send(cmd_run(cmd));
                });
            }
            keep(c, cb);
            c.state().native_io.add_job(rx, cb) as i64
        }
    ),
    def!(
        "system.open",
        "system",
        [p("target", "string")],
        "true, or false and the reason",
        "Opens a file, folder or web address with the system's own program for it (the browser, the file manager).",
        NEW,
        Native,
        true,
        |c, a| {
            let t = a.str(0)?;
            let t = if t.contains("://") {
                t
            } else {
                resolve_path(c, &t).to_string_lossy().into_owned()
            };
            #[cfg(windows)]
            let r = std::process::Command::new("cmd")
                .args(["/C", "start", "", &t])
                .spawn();
            #[cfg(target_os = "macos")]
            let r = std::process::Command::new("open").arg(&t).spawn();
            #[cfg(all(not(windows), not(target_os = "macos")))]
            let r = std::process::Command::new("xdg-open").arg(&t).spawn();
            Ok::<_, ApiError>(done(r.map(|_| ()).map_err(|e| e.to_string())))
        }
    ),
    def!(
        "system.getenv",
        "system",
        [p("name", "string")],
        "string or nil",
        "An environment variable of the game.",
        NEW,
        Native,
        false,
        |c, a| std::env::var(a.str(0)?).ok()
    ),
    def!(
        "system.setenv",
        "system",
        [p("name", "string"), o("value", "string")],
        "true",
        "Sets an environment variable of the game (nil removes it); programs it starts afterwards inherit it.",
        NEW,
        Native,
        false,
        |c, a| {
            let name = a.str(0)?;
            // SAFETY: the game reads its environment on the main thread at start; a plugin
            // that changes it later takes on what that means for its own helpers
            unsafe {
                match a.opt_str(1)? {
                    Some(v) => std::env::set_var(&name, v),
                    None => std::env::remove_var(&name),
                }
            }
            Ok::<_, ApiError>(true)
        }
    ),
    def!(
        "system.env",
        "system",
        [],
        "table",
        "All environment variables of the game.",
        NEW,
        Native,
        false,
        |c, a| {
            let mut v: Vec<(String, Value)> =
                std::env::vars().map(|(k, v)| (k, Value::Str(v))).collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Map(v)
        }
    ),
    def!(
        "system.info",
        "system",
        [],
        "`{os, arch, family, pid, cpus, hostname}`",
        "The system the game runs on.",
        NEW,
        Native,
        false,
        |c, a| {
            Value::map([
                ("os", os_name().into()),
                ("arch", std::env::consts::ARCH.into()),
                ("family", std::env::consts::FAMILY.into()),
                ("pid", (std::process::id() as i64).into()),
                (
                    "cpus",
                    (std::thread::available_parallelism().map_or(1, |n| n.get()) as i64).into(),
                ),
                (
                    "hostname",
                    Value::opt(
                        std::env::var("COMPUTERNAME")
                            .or_else(|_| std::env::var("HOSTNAME"))
                            .ok(),
                    ),
                ),
            ])
        }
    ),
    def!(
        "system.time",
        "system",
        [],
        "number",
        "The wall clock: seconds since 1970, to the microsecond (the game's `util.now` is the game's time).",
        NEW,
        Native,
        false,
        |c, a| {
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64())
        }
    ),
    def!(
        "system.sleep",
        "system",
        [p("seconds", "number")],
        "nil",
        "Waits, and the game with it (at most 10 s). For a helper thread's pace, not the frame's.",
        NEW,
        Native,
        false,
        |c, a| {
            let s = a.num(0)?.clamp(0.0, 10.0);
            std::thread::sleep(Duration::from_secs_f64(s));
            Ok::<_, ApiError>(())
        }
    ),
];

fn poll_job(c: &mut Ctx<'_>, h: u64) -> Value {
    let io = &mut c.state().native_io;
    let Some(j) = io.jobs.get_mut(&h) else {
        return Value::Nil;
    };
    if j.done.is_none() {
        match j.rx.try_recv() {
            Ok(v) => j.done = Some(v),
            Err(mpsc::TryRecvError::Empty) => return Value::Nil,
            Err(mpsc::TryRecvError::Disconnected) => {
                j.done = Some(Value::map([("ok", false.into()), ("error", "lost".into())]))
            }
        }
    }
    io.jobs.remove(&h).and_then(|j| j.done).unwrap_or_default()
}
