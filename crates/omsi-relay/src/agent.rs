//! The host's side: keeps a session on the relay and gives every player that comes through it a
//! socket of its own on 127.0.0.1, so the game sees them as players at different addresses.

use crate::auth::{self, Pair, Signer};
use crate::proto::{self, *};
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const KEEPALIVE_EVERY: Duration = Duration::from_secs(2);
const LOST_AFTER: Duration = Duration::from_secs(12);
const PEER_IDLE: Duration = Duration::from_secs(150);

/// How long a session may be without its relay before `Agent::state` says so.
const GIVEN_UP: Duration = Duration::from_secs(30);

/// Told of each player's own socket on 127.0.0.1 and its address on the internet; what it
/// returns is kept until the player is gone.
pub type Meet = Arc<dyn Fn(SocketAddr, IpAddr) -> Box<dyn Any + Send> + Send + Sync>;

#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub game: SocketAddr,
    pub mods: SocketAddr,
    pub web: SocketAddr,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Connecting,
    Open {
        port: u16,
        id: String,
    },
    Refused(&'static str),
}

/// The web address of a session, which also says its port (`udp_of`).
pub fn web_address(relay: &str, id: &str, port: u16) -> String {
    format!("https://{relay}/s/{id}-{port}")
}

/// `host:port` where the game's own datagrams go, from a session's web address.
pub fn udp_of(url: &str) -> Option<String> {
    let (host, path) = url.strip_prefix("https://")?.split_once("/s/")?;
    let (id, port) = path.split('/').next()?.split_once('-')?;
    let whole = id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let port: u16 = port.parse().ok()?;
    (whole && port != 0 && !host.contains([':', '/', '@'])).then(|| format!("{host}:{port}"))
}

pub struct Agent {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct Player {
    addr: SocketAddr,
    socket: Arc<UdpSocket>,
    /// The player's number on the relay, new after the relay restarted.
    id: Arc<Mutex<(u16, Instant)>>,
    gone: Arc<AtomicBool>,
    _met: Box<dyn Any + Send>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.gone.store(true, Relaxed);
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Agent {
    pub fn start(relay: SocketAddr, local: Local, meet: Meet) -> io::Result<Agent> {
        let any = if relay.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let socket = UdpSocket::bind(any)?;
        socket.connect(relay)?;
        socket.set_read_timeout(Some(Duration::from_millis(200)))?;
        let (state, stop) = (
            Arc::new(Mutex::new(State::default())),
            Arc::new(AtomicBool::new(false)),
        );
        let run = Run {
            relay,
            local,
            meet,
            socket: Arc::new(socket),
            state: state.clone(),
            stop: stop.clone(),
            grant: None,
            turn: 0,
            signer: Default::default(),
            players: HashMap::new(),
            streams: HashSet::new(),
        };
        let thread = std::thread::Builder::new()
            .name("relay".into())
            .spawn(move || run.run())?;
        Ok(Agent {
            state,
            stop,
            thread: Some(thread),
        })
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

struct Run {
    relay: SocketAddr,
    local: Local,
    meet: Meet,
    socket: Arc<UdpSocket>,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    grant: Option<Grant>,
    /// How often the session was taken back.
    turn: u32,
    signer: Arc<Mutex<Option<Signer>>>,
    players: HashMap<u16, Player>,
    streams: HashSet<u64>,
}

impl Run {
    fn set(&self, s: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    fn sign(&self, kind: u8, body: &[u8]) {
        signed(&self.signer, &self.socket, kind, body);
    }

    /// The HELLO for a session: the one it had, or a new one.
    fn hello(&mut self) -> Asking {
        let hello = Hello {
            nonce: proto::random(),
            cookie: [0; 16],
            public: [0; 32],
            resume: None,
        };
        let mut a = Asking {
            hello,
            pair: Pair::new(),
        };
        a.hello.public = a.pair.as_ref().map_or([0; 32], |p| p.public);
        if let Some(g) = self.grant {
            self.turn += 1;
            a.hello.resume = Some(Resume {
                id: g.id,
                port: g.port,
                turn: self.turn,
                proof: [0; 16],
            });
        }
        self.prove(&mut a.hello);
        a
    }

    fn prove(&self, h: &mut Hello) {
        if let (Some(g), Some(r)) = (&self.grant, h.resume) {
            let proof = h.proof(&g.key, &r.id, r.port, r.turn);
            h.resume = Some(Resume { proof, ..r });
        }
    }

    /// The relay's answer, if it is one to our HELLO.
    fn opened(&mut self, a: &mut Asking, o: &Opened) -> Option<Grant> {
        let about = Opened::about(&o.id, o.port);
        let key = a.pair.take()?.open(&o.public, &o.sealed, &about)?;
        let g = Grant {
            key,
            id: o.id,
            port: o.port,
        };
        if a.hello.resume.is_some() && self.grant != Some(g) {
            return None;
        }
        let key = auth::control_key(&g.key, &a.hello.nonce, &a.hello.public, &o.public);
        *self.signer.lock().unwrap_or_else(|e| e.into_inner()) = Some(Signer::new(g.id, key));
        Some(g)
    }

    fn run(mut self) {
        let mut buf = [0u8; 2048];
        let mut asking = self.hello();
        let (mut open, mut heard) = (false, Instant::now());
        let mut next = Instant::now();
        while !self.stop.load(Relaxed) {
            let now = Instant::now();
            if open && heard.elapsed() > LOST_AFTER {
                open = false;
                asking = self.hello();
                next = now;
            }
            if !open && self.grant.is_some() && heard.elapsed() > GIVEN_UP {
                self.set(State::Connecting);
            }
            if now >= next {
                if open {
                    self.sign(KEEPALIVE, &[]);
                    next = now + KEEPALIVE_EVERY;
                    self.players
                        .retain(|_, p| p.id.lock().is_ok_and(|i| i.1.elapsed() < PEER_IDLE));
                } else {
                    let _ = self.socket.send(&asking.hello.write());
                    next = now + Duration::from_secs(1);
                }
            }
            let n = match self.socket.recv(&mut buf) {
                Ok(n) => n,
                // (a restarting relay's closed port comes back as an error at once)
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset
                    ) =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                    // (asked again soon: its GONE is what brings the session back)
                    next = next.min(Instant::now() + Duration::from_millis(250));
                    continue;
                }
                Err(_) => continue,
            };
            let Some((kind, mut b)) = proto::kind(&buf[..n]) else {
                continue;
            };
            match kind {
                COOKIE if !open => {
                    if let Some(c) = take(&mut b)
                        && c != asking.hello.cookie
                    {
                        asking.hello.cookie = c;
                        self.prove(&mut asking.hello);
                        next = Instant::now();
                    }
                }
                OPENED if !open => {
                    let Some(o) = Opened::read(&mut b) else {
                        continue;
                    };
                    let Some(g) = self.opened(&mut asking, &o) else {
                        // (its key pair is used up)
                        asking = self.hello();
                        continue;
                    };
                    (open, heard, next) = (true, Instant::now(), Instant::now() + KEEPALIVE_EVERY);
                    self.grant = Some(g);
                    self.set(State::Open {
                        port: g.port,
                        id: hex(&g.id),
                    });
                }
                REFUSED if !open => {
                    self.set(State::Refused(match b.first() {
                        Some(1) => "the relay is full",
                        Some(2) => "too many sessions from this address",
                        Some(3) => "the relay's traffic for this month is used up",
                        Some(4) => "the relay speaks another version",
                        _ => "refused",
                    }));
                    // (its old port may be another's by now)
                    self.grant = None;
                    self.turn = 0;
                    asking = self.hello();
                    next = Instant::now() + Duration::from_secs(60);
                }
                GONE if open => heard = Instant::now() - LOST_AFTER * 2,
                ALIVE => heard = Instant::now(),
                PEER => {
                    if let (Some(id), Some(a)) =
                        (take(&mut b).map(u16::from_be_bytes), read_addr(&mut b))
                    {
                        self.player(id, a);
                    }
                }
                PEER_DATA => {
                    let Some(id) = take(&mut b).map(u16::from_be_bytes) else {
                        continue;
                    };
                    match self.players.get(&id) {
                        Some(p) => {
                            if let Ok(mut i) = p.id.lock() {
                                i.1 = Instant::now();
                            }
                            let _ = p.socket.send(b);
                        }
                        None => {
                            self.sign(WHO, &id.to_be_bytes());
                        }
                    }
                }
                STREAM => {
                    let (Some([kind]), Some(id)) =
                        (take(&mut b), take(&mut b).map(u64::from_be_bytes))
                    else {
                        continue;
                    };
                    if self.streams.len() > 4096 {
                        self.streams.clear();
                    }
                    let ask = self
                        .signer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                        .map(|s| {
                            let tag = auth::stream_tag(&s.key, id);
                            [&STREAM_MAGIC[..], &s.id, &id.to_be_bytes(), &tag].concat()
                        });
                    if self.streams.insert(id)
                        && let Some(ask) = ask
                    {
                        let to = if kind == KIND_WEB {
                            self.local.web
                        } else {
                            self.local.mods
                        };
                        let relay = self.relay;
                        let _ = std::thread::Builder::new()
                            .name("relay stream".into())
                            .spawn(move || stream(relay, &ask, to));
                    }
                }
                _ => {}
            }
        }
        if open {
            self.sign(CLOSE, &[]);
        }
    }

    fn player(&mut self, id: u16, addr: SocketAddr) {
        if self.players.get(&id).is_some_and(|p| p.addr == addr) {
            return;
        }
        let before = self
            .players
            .iter()
            .find(|(_, p)| p.addr == addr)
            .map(|(k, _)| *k);
        if let Some(p) = before.and_then(|k| self.players.remove(&k)) {
            if let Ok(mut i) = p.id.lock() {
                *i = (id, Instant::now());
            }
            self.players.insert(id, p);
            return;
        }
        if let Err(e) = self.new_player(id, addr) {
            eprintln!("relay: no socket for a player: {e}");
        }
    }

    fn new_player(&mut self, id: u16, addr: SocketAddr) -> io::Result<()> {
        let socket = UdpSocket::bind("127.0.0.1:0")?;
        socket.connect(self.local.game)?;
        socket.set_read_timeout(Some(Duration::from_secs(1)))?;
        let at = socket.local_addr()?;
        let p = Player {
            addr,
            socket: Arc::new(socket),
            id: Arc::new(Mutex::new((id, Instant::now()))),
            gone: Default::default(),
            _met: (self.meet)(at, addr.ip()),
        };
        let (from, to, id_now, gone, signer) = (
            p.socket.clone(),
            self.socket.clone(),
            p.id.clone(),
            p.gone.clone(),
            self.signer.clone(),
        );
        std::thread::Builder::new()
            .name("relay player".into())
            .spawn(move || {
                let mut buf = [0u8; 2048];
                let mut out = Vec::with_capacity(MAX_PAYLOAD + 2);
                while !gone.load(Relaxed) {
                    let Ok(n) = from.recv(&mut buf) else { continue };
                    out.clear();
                    out.extend_from_slice(
                        &id_now
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .0
                            .to_be_bytes(),
                    );
                    out.extend_from_slice(&buf[..n]);
                    signed(&signer, &to, HOST_DATA, &out);
                }
            })?;
        self.players.insert(id, p);
        Ok(())
    }
}

/// A HELLO under way, and the key pair its answer is read with.
struct Asking {
    hello: Hello,
    pair: Option<Pair>,
}

fn signed(by: &Mutex<Option<Signer>>, to: &UdpSocket, kind: u8, body: &[u8]) {
    let mut s = by.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = s.as_mut() {
        let _ = to.send(&s.datagram(kind, body));
    }
}

fn stream(relay: SocketAddr, ask: &[u8], to: SocketAddr) {
    let wait = Duration::from_secs(5);
    let Ok(local) = TcpStream::connect_timeout(&to, wait) else {
        return;
    };
    let Ok(mut far) = TcpStream::connect_timeout(&relay, wait) else {
        return;
    };
    let _ = (local.set_nodelay(true), far.set_nodelay(true));
    if far.write_all(ask).is_err() {
        return;
    }
    let (Ok(mut a), Ok(mut b)) = (local.try_clone(), far.try_clone()) else {
        return;
    };
    let (mut local, mut far) = (local, far);
    let up = std::thread::spawn(move || {
        let _ = io::copy(&mut a, &mut b);
        let _ = b.shutdown(Shutdown::Write);
    });
    let _ = io::copy(&mut far, &mut local);
    let _ = local.shutdown(Shutdown::Write);
    let _ = up.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_web_address_says_where_the_datagrams_go() {
        let url = web_address("relay.openomsi.net", "0123456789abcdef", 27100);
        let udp = Some("relay.openomsi.net:27100".to_string());
        assert_eq!(udp_of(&url), udp);
        assert_eq!(udp_of(&format!("{url}/ws")), udp);
        for no in [
            "https://p-1.openomsi.net",
            "https://a.trycloudflare.com/s/x-1",
            "https://h/s/0123456789abcdef-0",
            "https://h:1/s/0123456789abcdef-5",
        ] {
            assert_eq!(udp_of(no), None, "{no}");
        }
    }
}
