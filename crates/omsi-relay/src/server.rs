use crate::auth::{self, Checker, Pair};
use crate::proto::{self, *};
use ring::hmac;
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{sleep, timeout};

const HOST_TIMEOUT: Duration = Duration::from_secs(45);
const PEER_TIMEOUT: Duration = Duration::from_secs(120);
const STREAM_IDLE: Duration = Duration::from_secs(300);
/// `RELAY|<32 hex digits>`: a new address sends it back before it takes a player's place.
const CHALLENGE: &[u8] = b"RELAY|";
const CHALLENGE_LEN: usize = 38;
const IP_UDP: usize = 28;
/// A session is taken back at most this often; its host asks again every second.
const RESUME_EVERY: Duration = Duration::from_millis(500);
/// Connections to the stream port that one source may have open before they say whose they are.
const UNKNOWN_PER_SOURCE: usize = 64;
/// How many times what one source may hold all sources of an IPv6 /56 may hold together.
const SOURCES_PER_HOME: usize = 2;

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: IpAddr,
    pub control: u16,
    pub http: SocketAddr,
    pub ports: std::ops::RangeInclusive<u16>,
    pub state: Option<PathBuf>,
    pub sessions_per_source: usize,
    pub peers: usize,
    pub peers_per_source: usize,
    pub streams: usize,
    pub streams_per_source: usize,
    /// Bytes a second of one session: the game's datagrams, and its files.
    pub game_rate: u64,
    pub file_rate: u64,
    /// Bytes a month, in and out together; no new session past 90 % of it.
    pub monthly: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            listen: Ipv6Addr::UNSPECIFIED.into(),
            control: 27000,
            http: ([127, 0, 0, 1], 8080).into(),
            ports: 27100..=27599,
            state: None,
            sessions_per_source: 4,
            peers: 80,
            peers_per_source: 8,
            streams: 64,
            streams_per_source: 16,
            game_rate: 12_000_000,
            file_rate: 3_000_000,
            monthly: 10_000_000_000_000,
        }
    }
}

struct Bucket {
    level: f64,
    at: Instant,
    rate: f64,
}

impl Bucket {
    fn new(rate: u64) -> Mutex<Bucket> {
        Mutex::new(Bucket {
            level: rate as f64,
            at: Instant::now(),
            rate: rate as f64,
        })
    }

    fn fill(&mut self) {
        let now = Instant::now();
        let gained = now.duration_since(self.at).as_secs_f64() * self.rate;
        self.level = (self.level + gained).min(self.rate);
        self.at = now;
    }

    /// A datagram: goes now or is dropped.
    fn pass(&mut self, n: usize) -> bool {
        self.fill();
        let ok = self.level >= n as f64;
        if ok {
            self.level -= n as f64;
        }
        ok
    }

    /// A stream: how long to wait after `n` bytes.
    fn owe(&mut self, n: usize) -> Duration {
        self.fill();
        self.level -= n as f64;
        Duration::from_secs_f64((-self.level).max(0.0) / self.rate)
    }
}

struct Peer {
    addr: SocketAddr,
    seen: Instant,
}

#[derive(Default)]
struct Peers {
    ids: HashMap<SocketAddr, u16>,
    list: HashMap<u16, Peer>,
    next: u16,
}

/// The host's part of a session, made anew each time it takes the session back.
struct Control {
    checker: Checker,
    turn: u32,
    asked: Instant,
    /// The answer to its HELLO, for when it was lost.
    opened: Vec<u8>,
}

struct Session {
    grant: Grant,
    control: Mutex<Control>,
    owner: IpAddr,
    started: Instant,
    udp: UdpSocket,
    host: Mutex<(SocketAddr, Instant)>,
    peers: Mutex<Peers>,
    waiting: Mutex<HashMap<u64, oneshot::Sender<TcpStream>>>,
    streams: Arc<Semaphore>,
    sources: Held,
    game: Mutex<Bucket>,
    files: Mutex<Bucket>,
    bytes: AtomicU64,
    tasks: Mutex<Vec<AbortHandle>>,
    /// Closed with the session: ends its web connections, which are not among `tasks`.
    alive: Semaphore,
}

pub struct Relay {
    cfg: Config,
    secret: hmac::Key,
    control: UdpSocket,
    sessions: Mutex<HashMap<Id, Arc<Session>>>,
    next_port: AtomicU16,
    used: AtomicU64,
    month: Mutex<u32>,
    dropped: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// An address as one source: an IPv6 home has a whole /64.
fn source(a: SocketAddr) -> IpAddr {
    match a.ip().to_canonical() {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() & (!0u128 << 64)).into(),
        v4 => v4,
    }
}

/// What an IPv6 customer often has, 256 sources; an IPv4 address is itself.
fn home(source: IpAddr) -> IpAddr {
    match source {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() & (!0u128 << 72)).into(),
        v4 => v4,
    }
}

/// Whether `from` may hold no more beside what the sources `held` hold.
fn holds_enough(held: impl Iterator<Item = IpAddr>, from: IpAddr, most: usize) -> bool {
    let (mut own, mut near) = (0, 0);
    for a in held {
        own += usize::from(a == from);
        near += usize::from(home(a) == home(from));
    }
    own >= most || near >= most * SOURCES_PER_HOME
}

fn unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Year and month (UTC) as one number, from the days since 1970 (Hinnant's civil calendar).
fn month_of(secs: u64) -> u32 {
    let z = (secs / 86400) as i64 + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mp = (5 * (doe - (365 * yoe + yoe / 4 - yoe / 100)) + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + z.div_euclid(146_097) * 400 + i64::from(m <= 2);
    (y * 100 + m) as u32
}

fn udp_socket(ip: IpAddr, port: u16) -> io::Result<UdpSocket> {
    use socket2::{Domain, Socket, Type};
    let addr = SocketAddr::new(ip, port);
    let s = Socket::new(Domain::for_address(addr), Type::DGRAM, None)?;
    if addr.is_ipv6() {
        s.set_only_v6(false)?;
    }
    let _ = s.set_recv_buffer_size(4 << 20);
    let _ = s.set_send_buffer_size(4 << 20);
    s.set_nonblocking(true)?;
    s.bind(&addr.into())?;
    UdpSocket::from_std(s.into())
}

/// A new key for the host's datagrams, and the session's key encrypted for the host alone.
fn control(h: &Hello, g: &Grant) -> Option<Control> {
    let pair = Pair::new()?;
    let public = pair.public;
    let sealed = pair.seal(&h.public, &g.key, &Opened::about(&g.id, g.port))?;
    let opened = Opened {
        id: g.id,
        port: g.port,
        public,
        sealed,
    };
    Some(Control {
        checker: Checker::new(auth::control_key(&g.key, &h.nonce, &h.public, &public)),
        turn: h.resume.map_or(0, |r| r.turn),
        asked: Instant::now(),
        opened: opened.write(),
    })
}

impl Relay {
    pub fn bind(cfg: Config) -> io::Result<Arc<Relay>> {
        let mut secret = proto::random::<32>();
        let (mut used, mut month) = (0, month_of(unix()));
        if let Some(dir) = &cfg.state {
            std::fs::create_dir_all(dir)?;
            let p = dir.join("secret");
            match std::fs::read(&p)
                .ok()
                .and_then(|b| <[u8; 32]>::try_from(b).ok())
            {
                Some(s) => secret = s,
                None => {
                    use std::os::unix::fs::OpenOptionsExt;
                    let mut o = std::fs::OpenOptions::new();
                    let mut f = o
                        .write(true)
                        .create(true)
                        .truncate(true)
                        .mode(0o600)
                        .open(&p)?;
                    io::Write::write_all(&mut f, &secret)?;
                }
            }
            if let Ok(t) = std::fs::read_to_string(dir.join("traffic")) {
                let mut it = t.split_whitespace();
                if let (Some(m), Some(u)) = (
                    it.next().and_then(|v| v.parse().ok()),
                    it.next().and_then(|v| v.parse().ok()),
                ) {
                    (month, used) = (m, u);
                }
            }
        }
        Ok(Arc::new(Relay {
            control: udp_socket(cfg.listen, cfg.control)?,
            next_port: AtomicU16::new(*cfg.ports.start()),
            cfg,
            secret: auth::hmac_key(&secret),
            sessions: Default::default(),
            used: AtomicU64::new(used),
            month: Mutex::new(month),
            dropped: AtomicU64::new(0),
        }))
    }

    pub fn control_addr(&self) -> io::Result<SocketAddr> {
        self.control.local_addr()
    }

    pub async fn run(self: Arc<Self>) -> io::Result<()> {
        let port = self.control.local_addr()?.port();
        let streams = TcpListener::bind((self.cfg.listen, port)).await?;
        let http = TcpListener::bind(self.cfg.http).await?;
        let mut all = JoinSet::new();
        all.spawn(self.clone().control_loop());
        all.spawn(self.clone().stream_loop(streams));
        all.spawn(self.clone().http_loop(http));
        all.spawn(self.clone().housekeeping());
        match all.join_next().await {
            Some(Ok(r)) => r,
            Some(Err(e)) => Err(io::Error::other(e)),
            None => Ok(()),
        }
    }

    pub fn save(&self) {
        if let Some(dir) = &self.cfg.state {
            let text = format!("{} {}", *lock(&self.month), self.used.load(Relaxed));
            let tmp = dir.join("traffic.new");
            let done = std::fs::write(&tmp, text)
                .and_then(|()| std::fs::rename(&tmp, dir.join("traffic")));
            if let Err(e) = done {
                eprintln!("the traffic count was not saved: {e}");
            }
        }
    }

    fn mac<const N: usize>(&self, parts: &[&[u8]]) -> [u8; N] {
        auth::mac(&self.secret, parts)
    }

    fn cookie(&self, from: SocketAddr, nonce: &[u8; 8], epoch: u64) -> [u8; 16] {
        self.mac(&[
            b"cookie",
            from.to_string().as_bytes(),
            nonce,
            &epoch.to_be_bytes(),
        ])
    }

    fn challenge(&self, s: &Session, from: SocketAddr, epoch: u64) -> Vec<u8> {
        let mac: [u8; 16] = self.mac(&[
            b"player",
            &s.grant.id,
            from.to_string().as_bytes(),
            &epoch.to_be_bytes(),
        ]);
        [CHALLENGE, hex(&mac).as_bytes()].concat()
    }

    fn key(&self, id: &Id, port: u16) -> Key {
        self.mac(&[b"key", id, &port.to_be_bytes()])
    }

    fn count(&self, s: &Session, n: usize) {
        s.bytes.fetch_add(n as u64, Relaxed);
        self.used.fetch_add(2 * n as u64, Relaxed);
    }

    fn session(&self, id: &Id) -> Option<Arc<Session>> {
        lock(&self.sessions).get(id).cloned()
    }

    async fn control_loop(self: Arc<Self>) -> io::Result<()> {
        let mut buf = [0u8; 2048];
        loop {
            // (Linux reports an earlier send's ICMP error here: not this socket's end)
            let Ok((n, from)) = self.control.recv_from(&mut buf).await else {
                continue;
            };
            let Some((kind, mut b)) = proto::kind(&buf[..n]) else {
                continue;
            };
            if kind == HELLO {
                self.hello(n, b, from).await;
                continue;
            }
            let Some(id) = take(&mut b) else {
                continue;
            };
            // (a host at a new address proves it with a HELLO: what it signed could be sent on
            // by somebody else)
            let s = self.session(&id).filter(|s| lock(&s.host).0 == from);
            let Some(s) = s else {
                if matches!(kind, KEEPALIVE | HOST_DATA) {
                    let _ = self.control.try_send_to(&head(GONE), from);
                }
                continue;
            };
            let Some(mut b) = lock(&s.control).checker.check(kind, b) else {
                continue;
            };
            lock(&s.host).1 = Instant::now();
            match kind {
                KEEPALIVE => {
                    let _ = self.control.try_send_to(&head(ALIVE), from);
                }
                HOST_DATA => {
                    let Some(id) = take(&mut b).map(u16::from_be_bytes) else {
                        continue;
                    };
                    let to = lock(&s.peers).list.get(&id).map(|p| p.addr);
                    if let Some(to) = to
                        && b.len() <= MAX_PAYLOAD
                    {
                        self.pass(&s, &s.udp, b, to);
                    }
                }
                WHO => {
                    if let Some(id) = take(&mut b).map(u16::from_be_bytes) {
                        self.tell_peer(&s, id);
                    }
                }
                CLOSE => self.close(&s, "closed by its host"),
                _ => {}
            }
        }
    }

    fn pass(&self, s: &Session, socket: &UdpSocket, d: &[u8], to: SocketAddr) {
        let n = d.len() + IP_UDP;
        if lock(&s.game).pass(n) && socket.try_send_to(d, to).is_ok() {
            self.count(s, n);
        } else {
            self.dropped.fetch_add(1, Relaxed);
        }
    }

    fn tell_peer(&self, s: &Session, id: u16) {
        let Some(addr) = lock(&s.peers).list.get(&id).map(|p| p.addr) else {
            return;
        };
        let mut v = head(PEER);
        v.extend_from_slice(&id.to_be_bytes());
        put_addr(&mut v, addr);
        let _ = self.control.try_send_to(&v, lock(&s.host).0);
    }

    async fn hello(self: &Arc<Self>, len: usize, b: &[u8], from: SocketAddr) {
        let refuse = |why: u8| {
            let mut v = head(REFUSED);
            v.push(why);
            let _ = self.control.try_send_to(&v, from);
        };
        let h = match Hello::read(len, b) {
            Some(Ok(h)) => h,
            Some(Err(_)) => return refuse(4),
            None => return,
        };
        let epoch = unix() / 30;
        let known = [epoch, epoch.saturating_sub(1)]
            .iter()
            .any(|e| self.cookie(from, &h.nonce, *e) == h.cookie);
        if !known {
            let mut v = head(COOKIE);
            v.extend_from_slice(&self.cookie(from, &h.nonce, epoch));
            let _ = self.control.try_send_to(&v, from);
            return;
        }
        let resume = h.resume.filter(|r| {
            let key = self.key(&r.id, r.port);
            self.cfg.ports.contains(&r.port)
                && auth::same(&h.proof(&key, &r.id, r.port, r.turn), &r.proof)
        });
        // (the id comes from the question: asked again, its answer lost, it is the same session)
        let id = resume.map_or_else(
            || self.mac(&[b"id", from.to_string().as_bytes(), &h.nonce]),
            |r| r.id,
        );
        if let Some(s) = self.session(&id) {
            let mut c = lock(&s.control);
            if let Some(r) = resume {
                if r.turn > c.turn {
                    if c.asked.elapsed() < RESUME_EVERY {
                        return;
                    }
                    c.asked = Instant::now();
                    let Some(new) = control(&h, &s.grant) else {
                        return;
                    };
                    *c = new;
                } else if r.turn < c.turn {
                    return;
                }
                *lock(&s.host) = (from, Instant::now());
            }
            let _ = self.control.try_send_to(&c.opened, from);
            return;
        }
        let owner = source(from);
        let enough = holds_enough(
            lock(&self.sessions).values().map(|s| s.owner),
            owner,
            self.cfg.sessions_per_source,
        );
        if enough {
            return refuse(2);
        }
        if resume.is_none() && self.used.load(Relaxed) > self.cfg.monthly / 10 * 9 {
            return refuse(3);
        }
        match self.open(&h, id, resume.map(|r| r.port), owner, from).await {
            Some(s) => {
                eprintln!("session {} open on port {}", hex(&id[..3]), s.grant.port);
                let _ = self.control.try_send_to(&lock(&s.control).opened, from);
            }
            None => refuse(1),
        }
    }

    async fn open(
        self: &Arc<Self>,
        h: &Hello,
        id: Id,
        wanted: Option<u16>,
        owner: IpAddr,
        host: SocketAddr,
    ) -> Option<Arc<Session>> {
        let (first, count) = (*self.cfg.ports.start(), self.cfg.ports.len() as u16);
        let tries = if wanted.is_some() { 1 } else { count };
        for _ in 0..tries {
            // (round the whole range: a port just given back is the last to be used again)
            let port = wanted.unwrap_or_else(|| {
                first + (self.next_port.fetch_add(1, Relaxed).wrapping_sub(first)) % count
            });
            let Ok(udp) = udp_socket(self.cfg.listen, port) else {
                continue;
            };
            let Ok(tcp) = TcpListener::bind((self.cfg.listen, port)).await else {
                continue;
            };
            let grant = Grant {
                key: self.key(&id, port),
                id,
                port,
            };
            let s = Arc::new(Session {
                grant,
                control: Mutex::new(control(h, &grant)?),
                owner,
                started: Instant::now(),
                udp,
                host: Mutex::new((host, Instant::now())),
                // (not from 0: after a restart the agent still has players under their old ids)
                peers: Mutex::new(Peers {
                    next: u16::from_be_bytes(proto::random()),
                    ..Peers::default()
                }),
                waiting: Default::default(),
                streams: Arc::new(Semaphore::new(self.cfg.streams)),
                sources: Default::default(),
                game: Bucket::new(self.cfg.game_rate),
                files: Bucket::new(self.cfg.file_rate),
                bytes: AtomicU64::new(0),
                tasks: Default::default(),
                alive: Semaphore::new(0),
            });
            lock(&self.sessions).insert(id, s.clone());
            let a = tokio::spawn(self.clone().peer_loop(s.clone())).abort_handle();
            let b = tokio::spawn(self.clone().file_loop(s.clone(), tcp)).abort_handle();
            lock(&s.tasks).extend([a, b]);
            return Some(s);
        }
        None
    }

    fn close(&self, s: &Session, why: &str) {
        lock(&self.sessions).remove(&s.grant.id);
        for t in lock(&s.tasks).drain(..) {
            t.abort();
        }
        s.alive.close();
        eprintln!(
            "session {} {why}: {} s, {} MB",
            hex(&s.grant.id[..3]),
            s.started.elapsed().as_secs(),
            s.bytes.load(Relaxed) / 1_000_000
        );
    }

    /// The players' datagrams on a session's port.
    async fn peer_loop(self: Arc<Self>, s: Arc<Session>) {
        let mut buf = [0u8; 2048];
        let mut out = Vec::with_capacity(MAX_PAYLOAD + 5);
        loop {
            let Ok((n, from)) = s.udp.recv_from(&mut buf).await else {
                continue;
            };
            if n == 0 || n > MAX_PAYLOAD {
                continue;
            }
            let (id, new) = {
                let mut p = lock(&s.peers);
                match p.ids.get(&from).copied() {
                    Some(id) => {
                        if let Some(peer) = p.list.get_mut(&id) {
                            peer.seen = Instant::now();
                        }
                        (id, false)
                    }
                    None => {
                        let here = p.ids.keys().map(|a| source(*a));
                        if p.list.len() >= self.cfg.peers
                            || holds_enough(here, source(from), self.cfg.peers_per_source)
                        {
                            continue;
                        }
                        let d = &buf[..n];
                        let epoch = unix() / 30;
                        if !d.starts_with(CHALLENGE) {
                            // (a sealed one: a player from before a restart, or whose address changed)
                            let game = d.starts_with(b"HELLO|") || d[0] == 0xEC;
                            // (never longer than what asked for it: no amplifier)
                            if game && n >= CHALLENGE_LEN {
                                let c = self.challenge(&s, from, epoch);
                                if s.udp.try_send_to(&c, from).is_ok() {
                                    self.count(&s, c.len() + IP_UDP);
                                }
                            }
                            continue;
                        }
                        if ![epoch, epoch.saturating_sub(1)]
                            .iter()
                            .any(|e| self.challenge(&s, from, *e) == d)
                        {
                            continue;
                        }
                        while p.list.contains_key(&p.next) {
                            p.next = p.next.wrapping_add(1);
                        }
                        let id = p.next;
                        p.next = p.next.wrapping_add(1);
                        p.ids.insert(from, id);
                        p.list.insert(
                            id,
                            Peer {
                                addr: from,
                                seen: Instant::now(),
                            },
                        );
                        (id, true)
                    }
                }
            };
            if new {
                self.tell_peer(&s, id);
            }
            if buf[..n].starts_with(CHALLENGE) {
                continue;
            }
            out.clear();
            out.extend_from_slice(&[b'o', b'R', PEER_DATA]);
            out.extend_from_slice(&id.to_be_bytes());
            out.extend_from_slice(&buf[..n]);
            let host = lock(&s.host).0;
            self.pass(&s, &self.control, &out, host);
        }
    }

    /// Connections to a session's port: the host's mods and the players' buses, nothing else.
    async fn file_loop(self: Arc<Self>, s: Arc<Session>, tcp: TcpListener) {
        let mut all = JoinSet::new();
        loop {
            tokio::select! {
                c = tcp.accept() => {
                    let Ok((c, from)) = c else {
                        sleep(Duration::from_millis(100)).await;
                        continue;
                    };
                    let Some(place) = StreamPlace::take(&s, source(from), self.cfg.streams_per_source) else {
                        continue;
                    };
                    let (me, s) = (self.clone(), s.clone());
                    all.spawn(async move {
                        let _place = place;
                        if timeout(Duration::from_secs(10), asks_for_mods(&c)).await == Ok(true)
                            && let Some(host) = me.ask_stream(&s, KIND_MODS).await
                        {
                            me.join(&s, c, host, true).await;
                        }
                    });
                }
                Some(_) = all.join_next() => {}
            }
        }
    }

    /// Have the host open a connection to us for one player's, and wait for it.
    async fn ask_stream(&self, s: &Session, kind: u8) -> Option<TcpStream> {
        let id = u64::from_be_bytes(proto::random());
        let (tx, mut rx) = oneshot::channel();
        lock(&s.waiting).insert(id, tx);
        let mut v = head(STREAM);
        v.push(kind);
        v.extend_from_slice(&id.to_be_bytes());
        for _ in 0..12 {
            let host = lock(&s.host).0;
            let _ = self.control.try_send_to(&v, host);
            if let Ok(r) = timeout(Duration::from_millis(500), &mut rx).await {
                return r.ok();
            }
        }
        lock(&s.waiting).remove(&id);
        None
    }

    async fn stream_loop(self: Arc<Self>, tcp: TcpListener) -> io::Result<()> {
        let places = Arc::new(Semaphore::new(512));
        let sources = Held::default();
        loop {
            let Ok((mut c, from)) = tcp.accept().await else {
                sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Some(from) = SourcePlace::take(&sources, source(from), UNKNOWN_PER_SOURCE) else {
                continue;
            };
            let Ok(place) = places.clone().try_acquire_owned() else {
                continue;
            };
            let me = self.clone();
            tokio::spawn(async move {
                let _places = (place, from);
                let mut b = [0u8; 36];
                if !matches!(
                    timeout(Duration::from_secs(5), c.read_exact(&mut b)).await,
                    Ok(Ok(_))
                ) {
                    return;
                }
                let mut r = &b[..];
                if take::<4>(&mut r) != Some(*STREAM_MAGIC) {
                    return;
                }
                let (Some(session), Some(id), Some(tag)) = (
                    take(&mut r),
                    take(&mut r).map(u64::from_be_bytes),
                    take::<16>(&mut r),
                ) else {
                    return;
                };
                if let Some(tx) = me
                    .session(&session)
                    .filter(|s| {
                        auth::same(&auth::stream_tag(&lock(&s.control).checker.key, id), &tag)
                    })
                    .and_then(|s| lock(&s.waiting).remove(&id))
                {
                    let _ = tx.send(c);
                }
            });
        }
    }

    async fn join(&self, s: &Session, a: TcpStream, b: TcpStream, file: bool) {
        let _ = (a.set_nodelay(true), b.set_nodelay(true));
        let ((ar, aw), (br, bw)) = (a.into_split(), b.into_split());
        let bucket = if file { &s.files } else { &s.game };
        tokio::join!(self.copy(s, bucket, ar, bw), self.copy(s, bucket, br, aw));
    }

    async fn copy(
        &self,
        s: &Session,
        bucket: &Mutex<Bucket>,
        mut r: tokio::net::tcp::OwnedReadHalf,
        mut w: tokio::net::tcp::OwnedWriteHalf,
    ) {
        let mut buf = vec![0u8; 16 << 10];
        while let Ok(Ok(n)) = timeout(STREAM_IDLE, r.read(&mut buf)).await {
            if n == 0
                || !matches!(
                    timeout(STREAM_IDLE, w.write_all(&buf[..n])).await,
                    Ok(Ok(()))
                )
            {
                break;
            }
            self.count(s, n + n / 25);
            let wait = lock(bucket).owe(n);
            if !wait.is_zero() {
                sleep(wait).await;
            }
        }
        let _ = w.shutdown().await;
    }

    async fn http_loop(self: Arc<Self>, tcp: TcpListener) -> io::Result<()> {
        loop {
            let Ok((c, _)) = tcp.accept().await else {
                sleep(Duration::from_millis(100)).await;
                continue;
            };
            let me = self.clone();
            tokio::spawn(async move { me.http(c).await });
        }
    }

    /// `/s/<session>/ws` and the other pages of a game's own web gateway, behind the TLS proxy.
    async fn http(&self, mut c: TcpStream) {
        let mut head = Vec::new();
        let whole = timeout(Duration::from_secs(10), async {
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                if head.len() > 16 << 10 || !matches!(c.read_buf(&mut head).await, Ok(1..)) {
                    return false;
                }
            }
            true
        })
        .await;
        if whole != Ok(true) {
            return;
        }
        let end = head.iter().position(|b| *b == b'\r').unwrap_or(0);
        let line = String::from_utf8_lossy(&head[..end]).into_owned();
        let mut words = line.split(' ');
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        if path == "/healthz" {
            let ok = self.used.load(Relaxed) <= self.cfg.monthly / 10 * 9;
            let (status, body) = if ok {
                ("200 OK", "ok\n")
            } else {
                ("503 Service Unavailable", "quota\n")
            };
            return answer(c, status, "text/plain", body).await;
        }
        if path == "/stats" {
            return answer(c, "200 OK", "application/json", &self.stats()).await;
        }
        let found = path
            .strip_prefix("/s/")
            .and_then(|p| p.split_once('/'))
            .and_then(|(id, page)| {
                // (`<session>-<port>`: the port is for the joining game, `agent::udp_of`)
                let id = id.split('-').next().unwrap_or(id);
                let known = ["ws", "tcp", "status", "icon.png", "players", "buses"].contains(&page);
                let s = lock(&self.sessions)
                    .values()
                    .find(|s| hex(&s.grant.id) == id)
                    .cloned();
                s.filter(|_| known && method == "GET").map(|s| (s, page))
            });
        let Some((s, page)) = found else {
            return answer(c, "404 Not Found", "text/plain", "no such session\n").await;
        };
        let forwarded = String::from_utf8_lossy(&head)
            .lines()
            .filter_map(|l| l.split_once(':'))
            .rfind(|(k, _)| k.eq_ignore_ascii_case("x-forwarded-for"))
            .and_then(|(_, v)| v.rsplit(',').next()?.trim().parse::<IpAddr>().ok());
        let from = source(SocketAddr::new(
            forwarded.unwrap_or(Ipv6Addr::LOCALHOST.into()),
            0,
        ));
        let Some(_place) = StreamPlace::take(&s, from, self.cfg.streams_per_source) else {
            return answer(c, "503 Service Unavailable", "text/plain", "busy\n").await;
        };
        let rest = passed_on(&head[end..], forwarded);
        tokio::select! {
            _ = s.alive.acquire() => {}
            () = self.web(&s, c, page, &rest) => {}
        }
    }

    async fn web(&self, s: &Session, c: TcpStream, page: &str, rest: &[u8]) {
        let Some(mut host) = self.ask_stream(s, KIND_WEB).await else {
            return answer(
                c,
                "502 Bad Gateway",
                "text/plain",
                "the host does not answer\n",
            )
            .await;
        };
        let first = format!("GET /{page} HTTP/1.1");
        if host.write_all(first.as_bytes()).await.is_ok() && host.write_all(rest).await.is_ok() {
            self.join(s, c, host, page == "tcp").await;
        }
    }

    fn stats(&self) -> String {
        let all: Vec<_> = lock(&self.sessions).values().cloned().collect();
        let peers: usize = all.iter().map(|s| lock(&s.peers).list.len()).sum();
        format!(
            "{{\"sessions\":{},\"players\":{peers},\"month\":{},\"month_bytes\":{},\"month_limit\":{},\"dropped\":{}}}\n",
            all.len(),
            *lock(&self.month),
            self.used.load(Relaxed),
            self.cfg.monthly,
            self.dropped.load(Relaxed)
        )
    }

    async fn housekeeping(self: Arc<Self>) -> io::Result<()> {
        let mut ticks = 0u32;
        loop {
            sleep(Duration::from_secs(5)).await;
            let all: Vec<_> = lock(&self.sessions).values().cloned().collect();
            for s in all {
                if lock(&s.host).1.elapsed() > HOST_TIMEOUT {
                    self.close(&s, "lost its host");
                    continue;
                }
                let mut p = lock(&s.peers);
                p.list.retain(|_, peer| peer.seen.elapsed() < PEER_TIMEOUT);
                let Peers { ids, list, .. } = &mut *p;
                ids.retain(|_, id| list.contains_key(id));
            }
            let now = month_of(unix());
            if std::mem::replace(&mut *lock(&self.month), now) != now {
                self.used.store(0, Relaxed);
            }
            ticks += 1;
            if ticks.is_multiple_of(12) {
                self.save();
            }
        }
    }
}

/// A web request's `rest` after its first line, as the host gets it: who asks is what our proxy
/// said, not what the client wrote.
fn passed_on(rest: &[u8], from: Option<IpAddr>) -> Vec<u8> {
    const SAYS_WHO: [&str; 4] = [
        "x-forwarded-for",
        "x-real-ip",
        "forwarded",
        "cf-connecting-ip",
    ];
    let end = rest.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0);
    let from = from.map_or("unknown".into(), |ip| ip.to_string());
    let mut out = format!("\r\nX-Forwarded-For: {from}\r\n").into_bytes();
    for line in rest[..end].split(|b| *b == b'\n').skip(1) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let name = line.split(|b| *b == b':').next().unwrap_or_default();
        let name = String::from_utf8_lossy(name).trim().to_ascii_lowercase();
        if !SAYS_WHO.contains(&name.as_str()) {
            out.extend_from_slice(line);
            out.extend_from_slice(b"\r\n");
        }
    }
    out.extend_from_slice(&rest[(end + 2).min(rest.len())..]);
    out
}

type Held = Arc<Mutex<HashMap<IpAddr, usize>>>;

/// One of the places a source may hold.
struct SourcePlace {
    all: Held,
    from: IpAddr,
}

impl SourcePlace {
    fn take(all: &Held, from: IpAddr, most: usize) -> Option<SourcePlace> {
        let mut held = lock(all);
        let each = held.iter().flat_map(|(a, n)| std::iter::repeat_n(*a, *n));
        if holds_enough(each, from, most) {
            return None;
        }
        *held.entry(from).or_default() += 1;
        Some(SourcePlace {
            all: all.clone(),
            from,
        })
    }
}

impl Drop for SourcePlace {
    fn drop(&mut self) {
        let mut all = lock(&self.all);
        if let Some(n) = all.get_mut(&self.from) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.from);
            }
        }
    }
}

/// One of a session's places for a stream, and one of its source's.
struct StreamPlace {
    _source: SourcePlace,
    _place: OwnedSemaphorePermit,
}

impl StreamPlace {
    fn take(s: &Session, from: IpAddr, most: usize) -> Option<StreamPlace> {
        let place = s.streams.clone().try_acquire_owned().ok()?;
        Some(StreamPlace {
            _source: SourcePlace::take(&s.sources, from, most)?,
            _place: place,
        })
    }
}

async fn asks_for_mods(c: &TcpStream) -> bool {
    const ASK: &[u8] = b"OMSIMODS/";
    let mut b = [0u8; ASK.len()];
    loop {
        match c.peek(&mut b).await {
            Ok(n) if n > 0 && b[..n] == ASK[..n] => {
                if n == ASK.len() {
                    return true;
                }
                sleep(Duration::from_millis(20)).await;
            }
            _ => return false,
        }
    }
}

async fn answer(mut c: TcpStream, status: &str, kind: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = c.write_all(head.as_bytes()).await;
    let _ = c.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months() {
        assert_eq!(month_of(0), 197_001);
        assert_eq!(month_of(951_782_400), 200_002); // 29 February 2000
        assert_eq!(month_of(1_798_761_599), 202_612);
        assert_eq!(month_of(1_798_761_600), 202_701);
    }

    #[test]
    fn a_bucket_drops_datagrams_and_delays_streams() {
        let b = Bucket::new(1000);
        let mut b = lock(&b);
        assert!(b.pass(900) && !b.pass(900));
        assert!(b.owe(2000) > Duration::from_millis(1500));
    }

    #[test]
    fn an_ipv6_home_is_one_source() {
        let s = |a: &str| source(a.parse().unwrap());
        assert_eq!(s("[2001:db8::1]:1"), s("[2001:db8::ffff]:2"));
        assert_ne!(s("[2001:db8::1]:1"), s("[2001:db8:0:1::1]:1"));
        assert_eq!(s("[::ffff:1.2.3.4]:1"), s("1.2.3.4:9"));
    }

    #[test]
    fn a_home_of_many_ipv6_networks_holds_twice_what_one_does() {
        let net = |n: u16| IpAddr::from([0x2001, 0xdb8, 0, n, 0, 0, 0, 0]);
        let held = Held::default();
        let take = |from| SourcePlace::take(&held, from, 2);
        let mut all: Vec<_> = [1, 1, 2, 3].map(|n| take(net(n)).unwrap()).into();
        assert!(take(net(1)).is_none() && take(net(4)).is_none());
        let next_home = take(net(0x100)).expect("another /56");
        drop((all.pop(), next_home));
        assert!(take(net(1)).is_none() && take(net(4)).is_some());
        drop(all);
        assert!(lock(&held).is_empty());
        let v4 = |n: u8| IpAddr::from([203, 0, 113, n]);
        let all: Vec<_> = (0..9).map(|n| take(v4(n)).unwrap()).collect();
        assert_eq!(all.len(), 9);
    }

    #[test]
    fn a_web_request_says_who_asks_once() {
        let rest = b"\r\nHost: x\r\nCF-Connecting-IP: 198.51.100.1\r\nforwarded : for=1\r\nX-Real-IP: 2\r\nX-Forwarded-For: 198.51.100.1, 203.0.113.9\r\nUpgrade: websocket\r\n\r\nmore";
        let got = passed_on(rest, Some([203, 0, 113, 9].into()));
        assert_eq!(
            String::from_utf8(got).unwrap(),
            "\r\nX-Forwarded-For: 203.0.113.9\r\nHost: x\r\nUpgrade: websocket\r\n\r\nmore"
        );
        assert_eq!(
            passed_on(b"\r\n\r\n", None),
            b"\r\nX-Forwarded-For: unknown\r\n\r\n"
        );
    }

    #[tokio::test]
    async fn a_session_is_taken_back_at_most_every_half_second() {
        let any = SocketAddr::from(([127, 0, 0, 1], 0));
        let relay = Relay::bind(Config {
            listen: any.ip(),
            control: 0,
            ports: 41600..=41609,
            ..Config::default()
        })
        .unwrap();
        let host = UdpSocket::bind(any).await.unwrap();
        let from = host.local_addr().unwrap();
        let nonce = [7; 8];
        let ask = |turn: Option<(Grant, u32)>| {
            let mut h = Hello {
                nonce,
                cookie: relay.cookie(from, &nonce, unix() / 30),
                public: Pair::new().unwrap().public,
                resume: None,
            };
            if let Some((g, turn)) = turn {
                let proof = h.proof(&g.key, &g.id, g.port, turn);
                h.resume = Some(Resume {
                    id: g.id,
                    port: g.port,
                    turn,
                    proof,
                });
            }
            h.write()
        };
        relay.hello(HELLO_LEN, &ask(None)[3..], from).await;
        let s = lock(&relay.sessions).values().next().unwrap().clone();
        let turn = || lock(&s.control).turn;
        relay
            .hello(HELLO_LEN, &ask(Some((s.grant, 1)))[3..], from)
            .await;
        assert_eq!(turn(), 0, "too soon");
        sleep(RESUME_EVERY).await;
        relay
            .hello(HELLO_LEN, &ask(Some((s.grant, 1)))[3..], from)
            .await;
        assert_eq!(turn(), 1);
        relay
            .hello(HELLO_LEN, &ask(Some((s.grant, 2)))[3..], from)
            .await;
        assert_eq!(turn(), 1, "too soon again");
    }
}
