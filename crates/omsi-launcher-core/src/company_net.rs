//! The companies' network side: a company *open* on its owner's computer (a socket on this
//! machine, a tunnel in front of it, a beat to the address service every minute) and a player
//! *asking in* with an invitation code. What is said and checked in either is
//! `omsi_company::join`; this only holds the sockets, the clock and the threads.
//!
//! Nothing here trusts the address service: it only says where to knock, and what answers is
//! held to the invitation code and the owner's signatures by the joiner.

use anyhow::{Result, anyhow, bail};
use omsi_company::join::{Decision, Hello, Host, Joiner, REQUEST_TTL, Reply};
use omsi_company::{http, invite, keys};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The address service (`services/companies`).
const SERVICE: &str = "https://companies.openomsi.org";

/// The service in use: `OPENOMSI_COMPANIES_SERVICE` for one of your own.
pub fn service() -> String {
    std::env::var("OPENOMSI_COMPANIES_SERVICE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| s.starts_with("https://") || s.starts_with("http://127.0.0.1"))
        .unwrap_or_else(|| SERVICE.to_string())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// An address the service may give: a plain `https` host name, no credentials, no port, no
/// path (what a tunnel is). The service is not believed, and an address is knocked at only
/// when it looks like one.
pub fn tunnel_address(a: &str) -> bool {
    let Some(host) = a.strip_prefix("https://") else {
        return false;
    };
    let host = host.trim_end_matches('/');
    !host.is_empty()
        && a.len() <= 120
        && host.contains('.')
        && !host.contains(['/', '@', ':', '?', '#'])
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && !host.starts_with(['-', '.'])
        && !host.ends_with(['-', '.'])
        && !host.split('.').any(|p| p.is_empty())
        && !host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !host.ends_with(".local")
        && !host.ends_with(".internal")
        && !host.ends_with(".localhost")
        && host != "localhost"
}

/// One request; the status and the body (at most 512 KB of it). No redirect is followed.
fn request(method: &str, url: &str, body: Option<&str>) -> Result<(u16, String)> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .redirects(0)
        .build();
    let r = agent
        .request(method, url)
        .set("Content-Type", "application/json");
    let result = match body {
        Some(b) => r.send_string(b),
        None => r.call(),
    };
    let (status, response) = match result {
        Ok(r) => (r.status(), r),
        Err(ureq::Error::Status(s, r)) => (s, r),
        Err(_) => bail!("The company could not be reached"),
    };
    let mut text = String::new();
    response
        .into_reader()
        .take(512 * 1024)
        .read_to_string(&mut text)
        .map_err(|_| anyhow!("The company could not be reached"))?;
    Ok((status, text))
}

// --- a company open on its owner's computer ----------------------------------------------

#[derive(Clone, Default)]
struct State {
    /// `starting`, `online` or `offline`.
    phase: &'static str,
    url: String,
    error: String,
}

struct Open {
    id: String,
    host: Arc<Mutex<Host>>,
    code: Arc<Mutex<String>>,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
}

static OPEN: Mutex<Vec<Open>> = Mutex::new(Vec::new());

fn open_list() -> std::sync::MutexGuard<'static, Vec<Open>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_open(id: &str) -> bool {
    open_list().iter().any(|o| o.id == id)
}

/// The company the host changed while taking people in (or out), kept in the file.
fn persist(host: &Arc<Mutex<Host>>) {
    let changed = host
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take_changed();
    if let Some(c) = changed {
        let _ = crate::company::update(|s| s.keep_signed(c));
    }
}

/// One connection: the request read (in ten seconds at most), answered, closed.
fn serve(mut sock: TcpStream, host: &Arc<Mutex<Host>>) {
    let _ = sock.set_nonblocking(false);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    let answer = loop {
        match http::parse(&buf) {
            http::Parse::Done { method, path, body } => {
                let (status, text) = host.lock().unwrap_or_else(|e| e.into_inner()).handle(
                    &method,
                    &path,
                    &body,
                    now(),
                );
                break http::response(status, &text);
            }
            http::Parse::Bad(status) => break http::refusal(status),
            http::Parse::More => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || sock.set_read_timeout(Some(left)).is_err() {
            return;
        }
        match sock.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let _ = sock.write_all(&answer);
    let _ = sock.flush();
    persist(host);
}

fn accept_loop(listener: TcpListener, host: Arc<Mutex<Host>>, stop: Arc<AtomicBool>) {
    let busy = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((sock, _)) => {
                // (a few at once: the door is for people asking in, not for a crowd)
                if busy.load(Ordering::Relaxed) >= 16 {
                    continue;
                }
                busy.fetch_add(1, Ordering::Relaxed);
                let host = host.clone();
                let busy = busy.clone();
                let spawned = std::thread::Builder::new()
                    .name("company door".into())
                    .spawn({
                        let busy = busy.clone();
                        move || {
                            serve(sock, &host);
                            busy.fetch_sub(1, Ordering::Relaxed);
                        }
                    });
                if spawned.is_err() {
                    busy.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(_) => sleep_ms(100),
        }
    }
}

fn register(hash: &str, key: &keys::Key, address: &str) -> Result<()> {
    let ts = now();
    let sig = key.sign("register.v1", format!("{hash}|{address}|{ts}").as_bytes());
    let body =
        json!({ "hash": hash, "key": key.public(), "address": address, "ts": ts, "sig": sig });
    let (status, _) = request(
        "POST",
        &format!("{}/v1/register", service()),
        Some(&body.to_string()),
    )
    .map_err(|_| anyhow!("The address service could not be reached"))?;
    match status {
        200 => Ok(()),
        409 => bail!("This invitation code is taken by another company"),
        429 => bail!("The address service is busy: trying again"),
        400 => bail!("The address service refused this computer's clock or address"),
        _ => bail!("The address service refused the registration"),
    }
}

fn unlist(hash: &str, key: &keys::Key) {
    let ts = now();
    let sig = key.sign("unlist.v1", format!("{hash}|{ts}").as_bytes());
    let body = json!({ "hash": hash, "key": key.public(), "ts": ts, "sig": sig });
    let _ = request(
        "POST",
        &format!("{}/v1/unlist", service()),
        Some(&body.to_string()),
    );
}

/// The tunnel, the beat and, at the end, the withdrawal from the service.
fn net_loop(
    port: u16,
    seed: String,
    code: Arc<Mutex<String>>,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
) {
    let set = |phase: &'static str, url: &str, error: &str| {
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        s.phase = phase;
        s.url = url.to_string();
        s.error = error.to_string();
    };
    let Some(key) = keys::Key::from_hex(&seed) else {
        set("offline", "", "This company has no key yet");
        return;
    };
    let hash_now = || invite::hash(&code.lock().unwrap_or_else(|e| e.into_inner()));
    let mut registered = hash_now();
    while !stop.load(Ordering::Relaxed) {
        set("starting", "", "");
        let Some(mut tunnel) = omsi_net::tunnel::Tunnel::start_as(port, "cloudflared-company.pid")
        else {
            set("offline", "", "The tunnel could not be started");
            for _ in 0..300 {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                sleep_ms(100);
            }
            continue;
        };
        let mut url = None;
        for _ in 0..600 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            url = tunnel.wait_url(Duration::from_millis(100));
            if url.is_some() {
                break;
            }
        }
        let Some(url) = url else {
            if !stop.load(Ordering::Relaxed) {
                set("offline", "", "The tunnel could not be started");
            }
            continue;
        };
        // beats while the tunnel lives
        let mut next_beat = Instant::now();
        while !stop.load(Ordering::Relaxed) && tunnel.alive() {
            if Instant::now() >= next_beat {
                let hash = hash_now();
                if hash != registered {
                    unlist(&registered, &key);
                    registered = hash.clone();
                }
                match register(&hash, &key, &url) {
                    Ok(()) => set("online", &url, ""),
                    Err(e) => set("offline", &url, &e.to_string()),
                }
                next_beat = Instant::now() + Duration::from_secs(60);
            }
            sleep_ms(200);
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        set("offline", "", "The tunnel stopped: starting it again");
    }
    unlist(&registered, &key);
}

/// Opens company `id`: makes its key and invitation code if it has none, listens on this
/// computer and starts the tunnel and the beat. The company is reachable once its state says
/// `online` (see [`status`]).
pub fn open(id: &str) -> Result<()> {
    if is_open(id) {
        return Ok(());
    }
    let (company, seed, code) = crate::company::update(|s| {
        s.ensure_secret(
            id,
            omsi_net::secure_random::<32>(),
            omsi_net::secure_random::<10>(),
        )?;
        let company = s
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow!("This company is not there any more"))?;
        let secret = s
            .secret(id)
            .ok_or_else(|| anyhow!("This company has no key yet"))?;
        Ok((company, secret.seed.clone(), secret.code.clone()))
    })?;
    let key = keys::Key::from_hex(&seed).ok_or_else(|| anyhow!("This company has no key yet"))?;
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|_| anyhow!("This computer could not open the company"))?;
    listener
        .set_nonblocking(true)
        .map_err(|_| anyhow!("This computer could not open the company"))?;
    let port = listener
        .local_addr()
        .map_err(|_| anyhow!("This computer could not open the company"))?
        .port();
    let host = Arc::new(Mutex::new(Host::new(
        key,
        company,
        &code,
        Box::new(omsi_net::secure_random::<16>),
    )));
    let code = Arc::new(Mutex::new(code));
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(State {
        phase: "starting",
        ..Default::default()
    }));
    {
        let (host, stop) = (host.clone(), stop.clone());
        std::thread::Builder::new()
            .name("company accept".into())
            .spawn(move || accept_loop(listener, host, stop))
            .map_err(|_| anyhow!("This computer could not open the company"))?;
    }
    {
        let (code, state, stop) = (code.clone(), state.clone(), stop.clone());
        std::thread::Builder::new()
            .name("company net".into())
            .spawn(move || net_loop(port, seed, code, state, stop))
            .map_err(|_| anyhow!("This computer could not open the company"))?;
    }
    open_list().push(Open {
        id: id.to_string(),
        host,
        code,
        stop,
        state,
    });
    Ok(())
}

/// Closes company `id`: the door shuts, the tunnel stops and the service forgets the code.
pub fn close(id: &str) {
    let mut list = open_list();
    if let Some(at) = list.iter().position(|o| o.id == id) {
        let o = list.remove(at);
        o.stop.store(true, Ordering::Relaxed);
    }
}

/// Every company that is open: its state and who waits at its door.
pub fn status() -> Value {
    let list = open_list();
    let t = now();
    Value::Array(
        list.iter()
            .map(|o| {
                let st = o.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let mut host = o.host.lock().unwrap_or_else(|e| e.into_inner());
                let waiting: Vec<Value> = host
                    .waiting(t)
                    .into_iter()
                    .map(|w| json!({ "ticket": w.ticket, "name": w.name, "who": w.who, "since": w.since }))
                    .collect();
                json!({
                    "id": o.id,
                    "phase": st.phase,
                    "error": st.error,
                    "waiting": waiting,
                    "members": host.company().members.len(),
                })
            })
            .collect(),
    )
}

/// The owner's answer to one who waits at the door of company `id`.
pub fn decide(id: &str, ticket: &str, accept: bool) -> Result<()> {
    let host = {
        let list = open_list();
        list.iter()
            .find(|o| o.id == id)
            .map(|o| o.host.clone())
            .ok_or_else(|| anyhow!("This company is not open"))?
    };
    let d = if accept {
        Decision::Accept
    } else {
        Decision::Deny
    };
    host.lock()
        .unwrap_or_else(|e| e.into_inner())
        .decide(ticket, d, now())
        .map_err(|e| anyhow!(e))?;
    persist(&host);
    Ok(())
}

/// The company as the owner has just changed it in the file, for an open company to give
/// out from now on.
pub fn refresh(id: &str) {
    let host = open_list()
        .iter()
        .find(|o| o.id == id)
        .map(|o| o.host.clone());
    let Some(host) = host else { return };
    if let Ok(store) = crate::company::load() {
        if let Some(c) = store.get(id) {
            host.lock()
                .unwrap_or_else(|e| e.into_inner())
                .update_company(c.clone());
        }
    }
}

/// Takes a member out of company `id` (open or not); whether there was one.
pub fn remove_member(id: &str, key: &str) -> Result<bool> {
    let host = open_list()
        .iter()
        .find(|o| o.id == id)
        .map(|o| o.host.clone());
    match host {
        Some(host) => {
            let removed = host
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove_member(key);
            persist(&host);
            Ok(removed)
        }
        None => crate::company::update(|s| s.remove_member(id, key)),
    }
}

/// Another invitation code for company `id`; an open company gives out the new one from now
/// on and the old one stops working at the service within a minute.
pub fn new_code(id: &str) -> Result<String> {
    let code = crate::company::update(|s| s.rotate_code(id, omsi_net::secure_random::<10>()))?;
    let found = open_list()
        .iter()
        .find(|o| o.id == id)
        .map(|o| (o.host.clone(), o.code.clone()));
    if let Some((host, shared)) = found {
        host.lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_code(&code);
        *shared.lock().unwrap_or_else(|e| e.into_inner()) = code.clone();
    }
    Ok(code)
}

// --- a player asking in --------------------------------------------------------------------

#[derive(Clone, Default)]
struct JobState {
    /// `finding`, `asking`, `waiting`, `joined`, `denied` or `failed`.
    phase: &'static str,
    company: String,
    message: String,
    id: String,
}

struct Job {
    state: Mutex<JobState>,
    cancel: AtomicBool,
}

static JOBS: Mutex<Vec<(u64, Arc<Job>)>> = Mutex::new(Vec::new());

fn jobs() -> std::sync::MutexGuard<'static, Vec<(u64, Arc<Job>)>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

fn refusal_text(code: &str) -> &'static str {
    match code {
        "busy" => "The company's door is busy: try again in a few minutes",
        "blocked" => "The owner turned you down too many times: try again later",
        "expired" => "The request took too long: try again",
        "name" => "Your name is not allowed: choose another",
        "owner" => "You are the owner of this company",
        "full" => "The company has too many members",
        "version" => "This company runs another version of openOMSI",
        _ => "The company's answer could not be trusted",
    }
}

impl Job {
    fn set(&self, f: impl FnOnce(&mut JobState)) {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()));
    }

    fn fail(&self, message: &str) {
        self.set(|s| {
            s.phase = "failed";
            s.message = message.to_string();
        });
    }
}

/// Asks company `code` to take this player in as `name`. Returns the job to follow with
/// [`join_status`].
pub fn join_start(code: &str, name: &str) -> Result<u64> {
    let Some(code) = invite::parse(code) else {
        bail!("This is not an invitation code");
    };
    let id = u64::from_le_bytes(omsi_net::secure_random::<8>());
    let job = Arc::new(Job {
        state: Mutex::new(JobState {
            phase: "finding",
            ..Default::default()
        }),
        cancel: AtomicBool::new(false),
    });
    jobs().push((id, job.clone()));
    let name = name.to_string();
    std::thread::Builder::new()
        .name("company join".into())
        .spawn(move || run_join(&job, &code, &name))
        .map_err(|_| anyhow!("This computer could not ask the company"))?;
    Ok(id)
}

pub fn join_status(job: u64) -> Result<Value> {
    let found = jobs()
        .iter()
        .find(|(i, _)| *i == job)
        .map(|(_, j)| j.clone());
    let j = found.ok_or_else(|| anyhow!("This request is not there any more"))?;
    let s = j.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(json!({ "phase": s.phase, "company": s.company, "message": s.message, "id": s.id }))
}

pub fn join_cancel(job: u64) {
    let mut list = jobs();
    if let Some(at) = list.iter().position(|(i, _)| *i == job) {
        list[at].1.cancel.store(true, Ordering::Relaxed);
        list.remove(at);
    }
}

/// Asks the owner of joined company `id` for their newer copy again, with the code and the name
/// it came in with; the job to follow (as `join_start`'s).
pub fn member_refresh(id: &str) -> Result<u64> {
    let store = crate::company::load()?;
    let Some((code, name)) = store.invite_of(id) else {
        bail!(
            "This computer does not have the invitation code of this company: ask in again with it"
        );
    };
    join_start(&code, &name)
}

fn run_join(job: &Job, code: &str, name: &str) {
    if let Err(e) = try_join(job, code, name) {
        if !job.cancel.load(Ordering::Relaxed) {
            job.fail(&e.to_string());
        }
    }
}

fn try_join(job: &Job, code: &str, name: &str) -> Result<()> {
    let key = crate::company::update(|s| Ok(s.member_key(omsi_net::secure_random::<32>())))?;
    // where the owner is
    let hash = invite::hash(code);
    let (status, text) = request("GET", &format!("{}/v1/resolve/{hash}", service()), None)
        .map_err(|_| anyhow!("The address service could not be reached"))?;
    if status == 404 {
        bail!("No company is open with this code: the owner must open it first");
    }
    if status != 200 {
        bail!("The address service could not be reached");
    }
    let address = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.get("address").and_then(Value::as_str).map(str::to_string))
        .filter(|a| tunnel_address(a))
        .ok_or_else(|| anyhow!("The address service could not be reached"))?;
    let address = address.trim_end_matches('/').to_string();
    // who is there
    job.set(|s| s.phase = "asking");
    let joiner = Joiner::new(key, name, omsi_net::secure_random::<16>(), code);
    let (status, text) = request(
        "POST",
        &format!("{address}/hello"),
        Some(&joiner.hello_body()),
    )?;
    if status != 200 {
        bail!("The company did not answer: its owner may have closed it");
    }
    let hello: Hello = joiner.check_hello(&text, None).map_err(|e| anyhow!(e))?;
    job.set(|s| s.company = hello.name.clone());
    let (_, text) = request(
        "POST",
        &format!("{address}/join"),
        Some(&joiner.join_body(&hello)),
    )?;
    let mut reply = joiner.read(&text, &hello.owner, &hello.company);
    let mut ticket = String::new();
    let started = Instant::now();
    let mut failures = 0;
    loop {
        match reply {
            Reply::Granted(g) => {
                let (company, membership) = *g;
                let id = crate::company::update(|s| {
                    let id = s.keep_joined(company, membership)?;
                    s.remember_invite(&id, code);
                    Ok(id)
                })?;
                job.set(|s| {
                    s.phase = "joined";
                    s.id = id;
                });
                return Ok(());
            }
            Reply::Denied => {
                job.set(|s| s.phase = "denied");
                return Ok(());
            }
            Reply::Refused(code) => bail!(refusal_text(&code)),
            Reply::Pending(t) => {
                if !t.is_empty() {
                    ticket = t;
                }
                job.set(|s| s.phase = "waiting");
            }
        }
        if job.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(REQUEST_TTL) {
            bail!("The request took too long: try again");
        }
        for _ in 0..30 {
            if job.cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            sleep_ms(100);
        }
        reply = match request(
            "POST",
            &format!("{address}/poll"),
            Some(&Joiner::poll_body(&ticket)),
        ) {
            Ok((_, text)) => {
                failures = 0;
                joiner.read(&text, &hello.owner, &hello.company)
            }
            Err(_) => {
                failures += 1;
                if failures > 5 {
                    bail!("The company did not answer: its owner may have closed it");
                }
                Reply::Pending(String::new())
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_host_names_are_knocked_at() {
        assert!(tunnel_address("https://quiet-river.trycloudflare.com"));
        assert!(tunnel_address("https://quiet-river.trycloudflare.com/"));
        for bad in [
            "http://a.example.org",
            "https://127.0.0.1",
            "https://10.0.0.1",
            "https://localhost",
            "https://a.local",
            "https://a.internal",
            "https://a.example.org:8443",
            "https://user@a.example.org",
            "https://a.example.org/path",
            "https://a.example.org?x=1",
            "https://nodots",
            "https://",
            "https://-a.example.org",
            "https://a..example.org",
            "https://a b.example.org",
            "ftp://a.example.org",
            "",
        ] {
            assert!(!tunnel_address(bad), "{bad}");
        }
    }

    #[test]
    fn the_service_can_be_chosen_only_by_https_or_local_address() {
        // (not set: the default; the environment is not touched by this test)
        assert!(service().starts_with("https://") || service().starts_with("http://127.0.0.1"));
    }

    #[test]
    fn every_refusal_has_a_text() {
        for code in [
            "busy", "blocked", "expired", "name", "owner", "full", "version", "bad", "x",
        ] {
            assert!(!refusal_text(code).is_empty());
        }
    }
}
