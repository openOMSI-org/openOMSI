//! The friends list (`services/friends`): signing in on Steam's own page in the browser, and a
//! connection of the launcher's own that says what this player does and hears what friends do.
//! The game takes no part in it: what it does is read from its status file.

use omsi_launcher_lib as core;
use omsi_steam::{Cm, OMSI2_APP, apps, auth};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Error, Message};

type Answer = Result<Value, String>;

const SERVICE: &str = "https://friends.openomsi.org";
const SIGN_IN_TIME: Duration = Duration::from_secs(10 * 60);
const PING_EVERY: Duration = Duration::from_secs(120);
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// A connection that did not even answer the last ping is dead.
const SILENT: Duration = Duration::from_secs(150);
const LONGEST_WAIT: Duration = Duration::from_secs(400);
const TICKET_TIME: Duration = Duration::from_secs(30);
const START_STEAM: &str = "Start Steam with the same account, then check again.";
const SIGN_IN_STEAM: &str = "Sign in to Steam under Setup with the same account, then check again.";
const NO_SERVICE: &str = "The friends service does not answer. Try again later.";

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    /// Empty when nobody is signed in: the choice below stays.
    token: String,
    /// Friends may join the sessions this player hosts: off until the player says so, since an
    /// ordinary code leads to their address.
    join: bool,
}

#[derive(Default)]
struct State {
    /// The browser's address, while it asks for the sign-in.
    waiting: Option<String>,
    cancel: Arc<AtomicBool>,
    error: Option<String>,
    checking: bool,
    /// Why the badge was not given.
    unproven: Option<String>,
    connected: bool,
    /// The last try to connect failed.
    lost: bool,
    list: Option<Value>,
    /// How many requests the service refused, and why it did the last one.
    refused: (u32, String),
    live: Option<mpsc::Sender<String>>,
    /// Counts the connections: a thread that was left behind changes nothing any more.
    turn: u32,
}

impl State {
    fn leave(&mut self) {
        self.turn += 1;
        (self.live, self.list) = (None, None);
        (self.connected, self.lost) = (false, false);
    }

    /// The seats of the friends who play, as far as they are known now.
    fn seats(&self) -> Vec<&str> {
        self.list
            .iter()
            .filter(|_| self.connected)
            .filter_map(|l| l["friends"].as_array())
            .flatten()
            .filter_map(|f| f["online"]["seat"].as_str())
            .collect()
    }

    /// For the games to mark the friends.
    fn tell_games(&self) {
        let seats = self.seats();
        if let Some(file) = omsi_net::friend_seat::file() {
            if !seats.is_empty() || file.exists() {
                let _ = auth::save_private(&file, &seats);
            }
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(held.get_or_insert_with(State::default))
}

fn path() -> PathBuf {
    core::data_dir().join("friends.json")
}

fn stored() -> Option<Saved> {
    serde_json::from_slice(&std::fs::read(path()).ok()?).ok()
}

fn saved() -> Option<Saved> {
    stored().filter(|s| !s.token.is_empty())
}

/// The sign-in, for the service that keeps the companies: it asks this one who it belongs to.
pub(crate) fn token() -> Option<String> {
    saved().map(|s| s.token)
}

fn save(saved: &Saved) -> Result<(), String> {
    auth::save_private(&path(), saved).map_err(crate::err)
}

fn base() -> String {
    let url = omsi_cfg::flags::OMSI_FRIENDS_URL
        .live_var()
        .unwrap_or_else(|_| SERVICE.to_string());
    url.trim_end_matches('/').to_string()
}

pub fn answer(cmd: &str, args: &Value) -> Answer {
    match cmd {
        "status" => {}
        "sign_in" => sign_in(crate::arg(args, "name")?)?,
        "cancel" => with(|s| s.cancel.store(true, Ordering::Relaxed)),
        "say" => {
            let text = crate::arg::<Value>(args, "message")?.to_string();
            with(|s| s.live.as_ref().filter(|_| s.connected)?.send(text).ok()).ok_or(NO_SERVICE)?;
        }
        "join" => {
            let mut s = saved().ok_or("Sign in again.")?;
            s.join = crate::arg(args, "on")?;
            save(&s)?;
        }
        "verify" => verify(),
        "retry" => with(|s| {
            // (an empty message only ends the wait)
            if let Some(live) = s.live.as_ref().filter(|_| !s.connected) {
                let _ = live.send(String::new());
            }
        }),
        "sign_out" => {
            // (without the service the token is forgotten here all the same)
            let _ = saved().map(|s| post("sign-out", &json!({}), Some(&s.token)));
            forget()?;
        }
        "delete" => {
            let s = saved().ok_or("Sign in again.")?;
            post("delete", &json!({}), Some(&s.token))?;
            forget()?;
        }
        _ => return Err(format!("unknown command friends_{cmd}")),
    }
    let account = saved();
    if let Some(s) = &account {
        connect(&s.token);
    }
    Ok(with(|s| {
        json!({
            "signed_in": account.is_some(),
            "join": account.is_some_and(|a| a.join),
            "waiting": s.waiting,
            "error": s.error,
            "checking": s.checking,
            "unproven": s.unproven,
            "connected": s.connected,
            "lost": s.lost,
            "list": s.list,
            "refused": s.refused.0,
            "why": s.refused.1,
        })
    }))
}

/// The launcher ends: the games mark nobody any more.
pub fn end() {
    with(|s| {
        s.leave();
        s.tell_games();
    });
}

fn forget() -> Result<(), String> {
    if let Some(s) = saved() {
        save(&Saved {
            token: String::new(),
            ..s
        })?;
    }
    with(|s| {
        s.leave();
        s.tell_games();
        s.unproven = None;
    });
    Ok(())
}

fn post(what: &str, body: &Value, token: Option<&str>) -> Result<Value, String> {
    let mut ask = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent("openOMSI")
        .build()
        .post(&format!("{}/v1/{what}", base()));
    if let Some(token) = token {
        ask = ask.set("Authorization", &format!("Bearer {token}"));
    }
    let read = |r: ureq::Response| {
        let mut text = String::new();
        let _ = r.into_reader().take(4096).read_to_string(&mut text);
        serde_json::from_str::<Value>(&text).unwrap_or(Value::Null)
    };
    match ask.send_string(&body.to_string()) {
        Ok(r) => Ok(read(r)),
        Err(ureq::Error::Status(_, r)) => {
            let why = read(r)["error"].as_str().map(core::i18n::tr);
            Err(why.unwrap_or_else(|| core::i18n::tr(NO_SERVICE)))
        }
        Err(_) => Err(core::i18n::tr(NO_SERVICE)),
    }
}

// --- signing in --------------------------------------------------------------------------

/// Opens Steam's sign-in page. The browser comes back to a port of this computer with a code
/// that is worth something only together with `verifier`, which never leaves the launcher.
fn sign_in(name: String) -> Result<(), String> {
    use base64::Engine;
    use sha2::Digest;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(crate::err)?;
    listener.set_nonblocking(true).map_err(crate::err)?;
    let port = listener.local_addr().map_err(crate::err)?.port();
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(crate::err)?;
    let code = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let verifier = code.encode(random);
    let challenge = code.encode(sha2::Sha256::digest(&verifier));
    let url = format!("{}/steam?port={port}&challenge={challenge}", base());
    let cancel = with(|s| {
        s.cancel.store(true, Ordering::Relaxed);
        s.cancel = Arc::default();
        s.waiting = Some(url.clone());
        s.error = None;
        s.cancel.clone()
    });
    // (on iOS the app shows the page itself: behind a browser it would sleep and miss the code)
    if !cfg!(target_os = "ios") {
        omsi_platform::updater::open_url(&url);
    }
    std::thread::Builder::new()
        .name("friends sign-in".into())
        .spawn(move || {
            let done = wait_code(&listener, &challenge, &cancel).and_then(|code| {
                let body = json!({ "code": code, "verifier": verifier, "name": name });
                let answer = post("sign-in", &body, None)?;
                let token = answer["token"].as_str().ok_or(NO_SERVICE)?;
                save(&Saved {
                    token: token.to_string(),
                    join: stored().is_some_and(|s| s.join),
                })?;
                with(State::leave);
                Ok(())
            });
            // (another sign-in was begun, or this one given up)
            if cancel.load(Ordering::Relaxed) && done.is_err() {
                return with(|s| {
                    if Arc::ptr_eq(&s.cancel, &cancel) {
                        s.waiting = None;
                    }
                });
            }
            with(|s| {
                s.waiting = None;
                s.error = done.clone().err();
            });
            if done.is_ok() {
                verify();
            }
        })
        .map_err(crate::err)?;
    Ok(())
}

fn wait_code(
    listener: &TcpListener,
    challenge: &str,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let end = Instant::now() + SIGN_IN_TIME;
    while Instant::now() < end && !cancel.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(code) = take_code(stream, challenge) {
                    return Ok(code);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    Err(core::i18n::tr("Nobody signed in. Try again."))
}

fn take_code(mut stream: TcpStream, challenge: &str) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut head = Vec::new();
    let mut part = [0u8; 1024];
    while head.len() < 16 * 1024 && !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut part) {
            Ok(n) if n > 0 => head.extend_from_slice(&part[..n]),
            _ => break,
        }
    }
    let code = code_in(&String::from_utf8_lossy(&head), challenge);
    let (status, text) = match code {
        Some(_) => (
            "200 OK",
            core::i18n::tr("Close this page and go back to openOMSI."),
        ),
        None => ("404 Not Found", String::new()),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    code
}

/// (another page of the browser may knock too, but does not know the challenge)
fn code_in(request: &str, challenge: &str) -> Option<String> {
    let asked = request.strip_prefix("GET /?code=")?.split(' ').next()?;
    let (code, of) = asked.split_once("&challenge=")?;
    (of == challenge && code.len() == 64 && code.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| code.to_string())
}

// --- owning OMSI 2 -------------------------------------------------------------------------

/// Asks for the badge: with a ticket of the Steam account the launcher downloads with, else of
/// the Steam program on this computer. It has to be the account the player signed in with.
fn verify() {
    let Some(account) = saved() else { return };
    if with(|s| std::mem::replace(&mut s.checking, true)) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("friends badge".into())
        .spawn(move || {
            let mut why = None;
            for ticket in [ticket_of_account, ticket_of_steam] {
                let shown =
                    ticket().map(|t| post("owner", &json!({ "ticket": t }), Some(&account.token)));
                match shown {
                    Ok(Ok(_)) => {
                        why = None;
                        break;
                    }
                    Ok(Err(e)) => why = Some(e),
                    Err(e) => core::log_to_file(&format!("friends: no ownership ticket: {e}")),
                }
                why.get_or_insert_with(|| {
                    // (elsewhere the game has no Steam library)
                    let steam = cfg!(target_os = "macos")
                        || cfg!(all(
                            any(windows, target_os = "linux"),
                            target_arch = "x86_64"
                        ));
                    core::i18n::tr(if steam { START_STEAM } else { SIGN_IN_STEAM })
                });
            }
            with(|s| (s.checking, s.unproven) = (false, why));
        });
    if spawned.is_err() {
        with(|s| s.checking = false);
    }
}

fn ticket_of_account() -> Result<String, String> {
    let mut account = auth::load_account(&core::data_dir().join("steam.json"))
        .map_err(crate::err)?
        .ok_or("not signed in for downloads")?;
    // (with the same id it would throw off a download that runs)
    account.login_id = account.login_id.wrapping_add(2);
    let mut cm = Cm::connect().map_err(crate::err)?;
    let ticket =
        auth::logon(&mut cm, &account).and_then(|_| apps::ownership_ticket(&mut cm, OMSI2_APP));
    cm.close();
    Ok(ticket
        .map_err(crate::err)?
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn ticket_of_steam() -> Result<String, String> {
    let mut game = crate::game_command("--steam-ticket")?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(crate::err)?;
    let mut stdout = game.stdout.take().ok_or("no output")?;
    let (say, said) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        let _ = say.send(out);
    });
    let out = said.recv_timeout(TICKET_TIME);
    let _ = game.kill();
    let _ = game.wait();
    String::from_utf8_lossy(&out.map_err(|_| "the game did not answer")?)
        .lines()
        .map(str::trim)
        .rfind(|l| l.len() > 300 && l.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_string)
        .ok_or_else(|| "the game gave none".to_string())
}

// --- the connection ------------------------------------------------------------------------

enum End {
    /// The service does not know the token any more.
    SignedOut,
    /// The player signed out here.
    Left,
    Lost,
}

fn connect(token: &str) {
    let (say, said) = mpsc::channel();
    let started = with(|s| {
        let new = s.live.is_none();
        if new {
            s.live = Some(say);
        }
        new.then_some(s.turn)
    });
    let Some(turn) = started else { return };
    let token = token.to_string();
    let spawned = std::thread::Builder::new()
        .name("friends".into())
        .spawn(move || {
            let mut wait = Duration::from_secs(5);
            loop {
                let began = Instant::now();
                match talk(&token, &said, turn) {
                    End::Left => return,
                    End::SignedOut => {
                        // (another window may have signed out, or in again, in the same file)
                        if saved().is_some_and(|s| s.token == token) && forget().is_err() {
                            return;
                        }
                        return mine(turn, State::leave);
                    }
                    End::Lost => {}
                }
                mine(turn, |s| {
                    (s.connected, s.lost) = (false, true);
                    s.tell_games();
                });
                if began.elapsed() > Duration::from_secs(60) {
                    wait = Duration::from_secs(5);
                }
                // (after a restart of the service everybody comes back: not all together)
                let share = 0.5 + f64::from(getrandom::u32().unwrap_or(0)) / f64::from(u32::MAX);
                if !rest(&said, wait.mul_f64(share)) {
                    return;
                }
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        });
    if spawned.is_err() {
        mine(turn, State::leave);
    }
}

fn mine(turn: u32, f: impl FnOnce(&mut State)) {
    with(|s| {
        if s.turn == turn {
            f(s);
        }
    });
}

/// Waits, less long when the player looks; false when they signed out meanwhile. What was asked without a connection is dropped.
fn rest(said: &mpsc::Receiver<String>, time: Duration) -> bool {
    let end = Instant::now() + time;
    loop {
        match said.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(text) if text.is_empty() => return true,
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => return true,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

fn talk(token: &str, said: &mpsc::Receiver<String>, turn: u32) -> End {
    let (mut ws, sock) = match open(token) {
        Ok(open) => open,
        Err(end) => return end,
    };
    let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
    let mut told =
        json!({ "do": "status", "playing": false, "map": "", "join": null, "seat": null });
    let (mut pinged, mut heard) = (Instant::now(), Instant::now());
    let mut looked: Option<Instant> = None;
    loop {
        // (a message lost to a timeout on Windows ends in an error here, and the next
        // connection starts with the whole list)
        let read = ws.read();
        if read.is_ok() {
            heard = Instant::now();
        }
        match read {
            Ok(Message::Text(text)) if text.as_str() == "pong" => {}
            Ok(Message::Text(text)) => mine(turn, |s| {
                hear(s, &text);
                s.tell_games();
            }),
            Ok(Message::Close(frame)) => {
                let out = frame.is_some_and(|f| u16::from(f.code) == 4001);
                return if out { End::SignedOut } else { End::Lost };
            }
            Ok(_) => {}
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return End::Lost,
        }
        if heard.elapsed() > SILENT {
            return End::Lost;
        }
        let mut out = Vec::new();
        loop {
            match said.try_recv() {
                Ok(text) if text.is_empty() => {}
                Ok(text) => out.push(text),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    return End::Left;
                }
            }
        }
        if looked.is_none_or(|l| l.elapsed() >= LOOK_EVERY) {
            looked = Some(Instant::now());
            let mut games = core::instances::list();
            games.extend(core::instances::here());
            let now = status(&games, saved().is_some_and(|s| s.join));
            if now != told {
                out.push(now.to_string());
                told = now;
            }
        }
        if pinged.elapsed() >= PING_EVERY {
            pinged = Instant::now();
            out.push("ping".into());
        }
        for text in out {
            if ws.send(Message::text(text)).is_err() {
                return End::Lost;
            }
        }
    }
}

type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

fn open(token: &str) -> Result<(Ws, TcpStream), End> {
    let lost = |_| End::Lost;
    let url = format!("{}/v1/live", base().replacen("http", "ws", 1));
    let mut request = url.into_client_request().map_err(|_| End::Lost)?;
    let bearer = format!("Bearer {token}")
        .parse()
        .map_err(|_| End::SignedOut)?;
    request.headers_mut().insert("Authorization", bearer);
    let uri = request.uri();
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let addresses = (uri.host().unwrap_or_default(), port)
        .to_socket_addrs()
        .map_err(lost)?;
    let tcp = addresses
        .into_iter()
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(10)).ok())
        .ok_or(End::Lost)?;
    tcp.set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(lost)?;
    let sock = tcp.try_clone().map_err(lost)?;
    match tungstenite::client_tls(request, tcp) {
        Ok((ws, _)) => Ok((ws, sock)),
        Err(tungstenite::HandshakeError::Failure(Error::Http(r))) if r.status() == 401 => {
            Err(End::SignedOut)
        }
        Err(_) => Err(End::Lost),
    }
}

fn hear(s: &mut State, text: &str) {
    let news = match serde_json::from_str::<Value>(text) {
        Ok(news) => news,
        Err(e) => return core::log_to_file(&format!("friends: a message cannot be read: {e}")),
    };
    if let Some(list) = news.get("list") {
        s.list = Some(list.clone());
        (s.connected, s.lost) = (true, false);
    } else if let Some(why) = news["refused"].as_str() {
        s.refused = (s.refused.0 + 1, core::i18n::tr(why));
    } else if let Some(friends) = s.list.as_mut().and_then(|l| l["friends"].as_array_mut()) {
        for f in friends.iter_mut().filter(|f| f["id"] == news["friend"]) {
            f["online"] = news["online"].clone();
        }
    }
}

/// What friends see of the games that run: the map's folder, and the short code of a session
/// this player hosts, if they allow it: an ordinary one leads to their address.
fn status(games: &[core::instances::Instance], join: bool) -> Value {
    let hosted = |g: &core::instances::Instance| {
        let lan = g.lan_status.as_ref()?;
        let code = lan["code"].as_str()?;
        (lan["role"] == "host" && omsi_net::short_code::is_short_code(code))
            .then(|| code.to_string())
    };
    let mut running = games.iter().filter(|g| g.running);
    let game = running
        .clone()
        .find(|g| hosted(g).is_some())
        .or_else(|| running.next());
    let map = game.map(|g| g.map.replace('\\', "/"));
    json!({
        "do": "status",
        "playing": game.is_some(),
        "map": map.as_deref().and_then(|m| m.rsplit('/').nth(1)).unwrap_or(""),
        "join": game.and_then(hosted).filter(|_| join),
        "seat": game.and_then(|g| g.lan_status.as_ref()?["seat"].as_str()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sign_in_code_is_taken_from_the_browser() {
        let code = "0123456789abcdef".repeat(4);
        assert_eq!(
            code_in(
                &format!("GET /?code={code}&challenge=abc HTTP/1.1\r\n"),
                "abc"
            ),
            Some(code.clone())
        );
        for bad in [
            "GET /favicon.ico HTTP/1.1".to_string(),
            "GET /?code=abc&challenge=abc HTTP/1.1".to_string(),
            format!("GET /?code={code} HTTP/1.1"),
            format!("GET /?code={code}&challenge=other HTTP/1.1"),
            format!("POST /?code={code}&challenge=abc HTTP/1.1"),
            String::new(),
        ] {
            assert_eq!(code_in(&bad, "abc"), None, "{bad}");
        }
    }

    #[test]
    fn friends_see_the_map_and_a_short_code_only() {
        let game = |running, role: &str, code: &str| core::instances::Instance {
            running,
            map: "maps\\Grundorf\\global.cfg".into(),
            lan_status: Some(
                json!({ "role": role, "code": code, "address": "192.0.2.1:27015", "seat": "ab" }),
            ),
            ..Default::default()
        };
        let said = |games: &[_], join| status(games, join);
        let hosts = game(true, "host", "OPENOMSI-K7M4P2");
        let full = json!({ "do": "status", "playing": true, "map": "Grundorf", "join": "OPENOMSI-K7M4P2", "seat": "ab" });
        assert_eq!(said(&[game(true, "client", ""), hosts.clone()], true), full);
        assert_eq!(said(&[hosts], false)["join"], Value::Null);
        assert_eq!(
            said(&[game(true, "host", "OMSI-ABCDEFGH")], true)["join"],
            Value::Null
        );
        assert_eq!(
            said(&[game(true, "client", "OPENOMSI-K7M4P2")], true)["join"],
            Value::Null
        );
        assert_eq!(
            said(&[game(false, "host", "OPENOMSI-K7M4P2")], true)["playing"],
            false
        );
    }

    #[test]
    fn a_connection_left_behind_changes_nothing() {
        with(|s| s.connected = true);
        let turn = with(|s| s.turn);
        with(State::leave);
        mine(turn, |s| s.connected = true);
        assert!(!with(|s| s.connected));
        mine(turn + 1, |s| s.connected = true);
        assert!(with(|s| s.connected));
    }

    #[test]
    fn news_of_a_friend_go_into_the_list() {
        let mut s = State::default();
        hear(&mut s, r#"{"friend":"a","online":null}"#);
        assert!(s.list.is_none());
        hear(
            &mut s,
            r#"{"list":{"friends":[{"id":"a","online":null},{"id":"b","online":null}]}}"#,
        );
        hear(&mut s, r#"{"friend":"b","online":{"playing":true}}"#);
        let list = s.list.as_ref().unwrap();
        assert_eq!(list["friends"][0]["online"], Value::Null);
        assert_eq!(list["friends"][1]["online"]["playing"], true);
        hear(
            &mut s,
            r#"{"friend":"a","online":{"playing":true,"seat":"ab"}}"#,
        );
        assert_eq!(s.seats(), ["ab"]);
        s.connected = false;
        assert!(s.seats().is_empty());
        hear(&mut s, r#"{"refused":"x"}"#);
        assert_eq!(s.refused, (1, "x".to_string()));
    }
}
