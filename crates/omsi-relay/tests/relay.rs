#![cfg(all(unix, feature = "server"))]

use omsi_relay::agent::{Agent, Local, Meet, State};
use omsi_relay::server::{Config, Relay};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn nobody() -> Meet {
    Arc::new(|_, _| Box::new(()))
}

/// Below the ports the system hands out itself, which a test beside this one could get first.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let first = 20000 + (std::process::id() % 1000) as u16 * 10;
    loop {
        let port = first + NEXT.fetch_add(1, Relaxed);
        let at = ("127.0.0.1", port);
        if UdpSocket::bind(at).is_ok() && TcpListener::bind(at).is_ok() {
            return port;
        }
    }
}

fn config(first: u16) -> Config {
    Config {
        listen: [127, 0, 0, 1].into(),
        control: free_port(),
        http: ([127, 0, 0, 1], free_port()).into(),
        ports: first..=first + 9,
        ..Config::default()
    }
}

fn start(cfg: Config) -> tokio::runtime::Runtime {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let relay = rt.block_on(async { Relay::bind(cfg) }).unwrap();
    rt.spawn(relay.run());
    rt
}

/// A game that echoes: its datagrams, its mods port, and its web gateway's request head.
fn game() -> (Local, Arc<Mutex<HashSet<SocketAddr>>>) {
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let game = udp.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(HashSet::new()));
    let s = seen.clone();
    std::thread::spawn(move || {
        let mut b = [0; 2048];
        while let Ok((n, from)) = udp.recv_from(&mut b) {
            s.lock().unwrap().insert(from);
            udp.send_to(&b[..n], from).unwrap();
        }
    });
    let serve = |web: bool| {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut b = [0; 4096];
                    let mut asked = Vec::new();
                    while let Ok(n @ 1..) = c.read(&mut b) {
                        if !web {
                            let _ = c.write_all(&b[..n]);
                            continue;
                        }
                        asked.extend_from_slice(&b[..n]);
                        if asked.ends_with(b"\r\n\r\n") {
                            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                            let _ = c.write_all(&asked);
                            break;
                        }
                    }
                });
            }
        });
        a
    };
    (
        Local {
            game,
            mods: serve(false),
            web: serve(true),
        },
        seen,
    )
}

fn opened(a: &Agent) -> (u16, String) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if let State::Open { port, id } = a.state() {
            return (port, id);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("no session: {:?}", a.state());
}

fn player(port: u16) -> UdpSocket {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_millis(400)))
        .unwrap();
    s
}

fn hello(who: char) -> Vec<u8> {
    format!("HELLO|{who}{:0<60}", "").into_bytes()
}

/// Sends as a game does, the relay's challenge answered.
fn echo(s: &UdpSocket, d: &[u8], tries: u32) -> bool {
    let mut b = [0; 2048];
    (0..tries).any(|_| {
        let _ = s.send(d);
        match s.recv(&mut b) {
            Ok(n) if b[..n].starts_with(b"RELAY|") => {
                let _ = s.send(&b[..n]);
                std::thread::sleep(Duration::from_millis(20));
                false
            }
            Ok(n) => b[..n] == *d,
            // (Linux says "refused" at once while nobody has the port)
            Err(_) => {
                std::thread::sleep(Duration::from_millis(100));
                false
            }
        }
    })
}

fn get(http: SocketAddr, path: &str, extra: &str) -> String {
    let mut c = TcpStream::connect(http).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    write!(c, "GET {path} HTTP/1.1\r\nHost: relay\r\n{extra}\r\n").unwrap();
    let mut s = String::new();
    let _ = c.read_to_string(&mut s);
    s
}

#[test]
fn players_files_and_web_reach_the_host() {
    let cfg = config(41000);
    let (control, http) = (cfg.control, cfg.http);
    let _rt = start(cfg);
    let (local, seen) = game();
    let agent = Agent::start(([127, 0, 0, 1], control).into(), local, nobody()).unwrap();
    let (port, id) = opened(&agent);

    let (a, b) = (player(port), player(port));
    assert!(!echo(&a, &[9; 60], 3), "not the game's");
    assert!(echo(&a, &hello('a'), 5) && echo(&b, &hello('b'), 5));
    assert!(echo(&a, &[9; 1425], 3), "the game's largest datagram");
    assert!(!echo(&a, &[9; 1426], 1));
    assert_eq!(
        seen.lock().unwrap().len(),
        2,
        "each player has its own address"
    );

    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    let ask = [b"OMSIMODS/3 ".to_vec(), vec![7; 300_000]].concat();
    let mut w = c.try_clone().unwrap();
    let sent = ask.clone();
    std::thread::spawn(move || w.write_all(&sent).unwrap());
    let mut back = vec![0; ask.len()];
    c.read_exact(&mut back).unwrap();
    assert!(back == ask);

    let mut junk = TcpStream::connect(("127.0.0.1", port)).unwrap();
    junk.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    junk.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    assert!(
        matches!(junk.read(&mut [0; 9]), Ok(0) | Err(_)),
        "nothing but the game's files"
    );

    let r = get(
        http,
        &format!("/s/{id}-{port}/status"),
        "X-Forwarded-For: 203.0.113.9\r\n",
    );
    assert!(
        r.contains("GET /status HTTP/1.1") && r.contains("X-Forwarded-For: 203.0.113.9"),
        "{r}"
    );
    let r = get(
        http,
        &format!("/s/{id}/status"),
        "CF-Connecting-IP: 198.51.100.1\r\nX-Forwarded-For: 198.51.100.1, 203.0.113.9\r\n",
    );
    assert!(
        r.contains("X-Forwarded-For: 203.0.113.9") && !r.contains("198.51.100.1"),
        "the host learns the address our proxy saw: {r}"
    );
    assert!(get(http, &format!("/s/{id}/admin"), "").contains("404"));
    assert!(get(http, "/s/0000000000000000/status", "").contains("404"));
    assert!(get(http, "/stats", "").contains("\"sessions\":1,\"players\":2"));

    let mut held = TcpStream::connect(http).unwrap();
    held.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    write!(held, "GET /s/{id}/ws HTTP/1.1\r\n\r\n").unwrap();
    assert!(matches!(held.read(&mut [0; 9]), Ok(1..)));

    drop(agent);
    std::thread::sleep(Duration::from_millis(200));
    assert!(get(http, "/stats", "").contains("\"sessions\":0"));
    assert!(
        UdpSocket::bind(("127.0.0.1", port)).is_ok(),
        "an open web connection does not keep the port of a closed session"
    );
}

#[test]
fn greetings_that_answer_no_challenge_take_no_place() {
    let cfg = Config {
        peers: 2,
        peers_per_source: 2,
        ..config(41400)
    };
    let (control, http) = (cfg.control, cfg.http);
    let _rt = start(cfg);
    let (local, seen) = game();
    let agent = Agent::start(([127, 0, 0, 1], control).into(), local, nobody()).unwrap();
    let (port, _) = opened(&agent);

    let forged: Vec<_> = (0..10).map(|_| player(port)).collect();
    let mut b = [0; 2048];
    for s in &forged {
        s.send(&hello('x')).unwrap();
        let n = s.recv(&mut b).expect("a challenge");
        assert!(b[..n].starts_with(b"RELAY|") && n <= hello('x').len());
    }
    // (another address's challenge is worth nothing)
    let n = {
        forged[0].send(&hello('x')).unwrap();
        forged[0].recv(&mut b).unwrap()
    };
    forged[1].send(&b[..n]).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(get(http, "/stats", "").contains("\"players\":0"));
    assert!(seen.lock().unwrap().is_empty(), "the host heard of nobody");

    assert!(echo(&player(port), &hello('a'), 5));
}

#[test]
fn a_restarted_relay_keeps_its_players() {
    let dir = std::env::temp_dir().join(format!("omsi-relay-{}", std::process::id()));
    let cfg = Config {
        state: Some(dir.clone()),
        ..config(41100)
    };
    let rt = start(cfg.clone());
    let (local, seen) = game();
    let agent = Agent::start(([127, 0, 0, 1], cfg.control).into(), local, nobody()).unwrap();
    let before = opened(&agent);
    let (a, b) = (player(before.0), player(before.0));
    assert!(echo(&a, &hello('a'), 5) && echo(&b, &hello('b'), 5));

    rt.shutdown_timeout(Duration::from_secs(2));
    let _rt = start(cfg);
    let playing = [0xEC; 60];
    assert!(
        echo(&b, &playing, 40) && echo(&a, &playing, 40),
        "go on without a new HELLO"
    );
    assert_eq!(opened(&agent), before);
    assert_eq!(seen.lock().unwrap().len(), 2, "the game saw nobody new");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn one_source_opens_only_so_many() {
    let cfg = Config {
        sessions_per_source: 1,
        ..config(41200)
    };
    let control = SocketAddr::from(([127, 0, 0, 1], cfg.control));
    let _rt = start(cfg);
    let (local, _) = game();
    let first = Agent::start(control, local, nobody()).unwrap();
    opened(&first);
    let second = Agent::start(control, local, nobody()).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(matches!(second.state(), State::Refused(_)));
}

/// Between a host and the relay: passes everything on and keeps a copy of what the host sent.
/// `moved` gives the host another address towards the relay, as a router does.
struct Wire {
    addr: SocketAddr,
    heard: Arc<Mutex<Vec<Vec<u8>>>>,
    moved: Arc<Mutex<Option<UdpSocket>>>,
}

fn wire(relay: SocketAddr) -> Wire {
    let near = UdpSocket::bind("127.0.0.1:0").unwrap();
    let new_far = move || {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        s.connect(relay).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        s
    };
    near.set_read_timeout(Some(Duration::from_millis(5)))
        .unwrap();
    let w = Wire {
        addr: near.local_addr().unwrap(),
        heard: Default::default(),
        moved: Default::default(),
    };
    let (heard, moved) = (w.heard.clone(), w.moved.clone());
    std::thread::spawn(move || {
        let (mut far, mut host, mut b) = (new_far(), None, [0; 2048]);
        loop {
            if let Some(s) = moved.lock().unwrap().take() {
                s.connect(relay).unwrap();
                s.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
                far = s;
            }
            if let Ok((n, from)) = near.recv_from(&mut b) {
                host = Some(from);
                heard.lock().unwrap().push(b[..n].to_vec());
                let _ = far.send(&b[..n]);
            }
            if let (Ok(n), Some(h)) = (far.recv(&mut b), host) {
                let _ = near.send_to(&b[..n], h);
            }
        }
    });
    w
}

#[test]
fn what_a_host_sent_steers_nothing_from_another_address() {
    let cfg = config(41500);
    let (relay, http) = (SocketAddr::from(([127, 0, 0, 1], cfg.control)), cfg.http);
    let _rt = start(cfg);
    let (local, seen) = game();
    let wire = wire(relay);
    let agent = Agent::start(wire.addr, local, nobody()).unwrap();
    let before = opened(&agent);
    let a = player(before.0);
    assert!(echo(&a, &hello('a'), 8));

    let copies = wire.heard.lock().unwrap().clone();
    let spy = UdpSocket::bind("127.0.0.1:0").unwrap();
    spy.connect(relay).unwrap();
    spy.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let mut b = [0; 2048];
    for d in &copies {
        spy.send(d).unwrap();
        // (a CLOSE, and a keepalive with the next counter, made from the copy)
        for kind in [4, 6] {
            let mut forged = d.clone();
            forged[2] = kind;
            forged[16.min(d.len() - 1)] ^= 0x40;
            spy.send(&forged).unwrap();
        }
    }
    while let Ok(n) = spy.recv(&mut b) {
        assert!(
            matches!(b[2], 2 | 13) && n < 30,
            "only a cookie or that the session is not its own"
        );
    }
    assert!(echo(&a, &[0xEC; 60], 3), "the host is where it was");
    let _ = a.send(&[0xEC; 60]);
    assert!(spy.recv(&mut b).is_err(), "nothing reaches the spy");
    assert!(get(http, "/stats", "").contains("\"sessions\":1"));

    *wire.moved.lock().unwrap() = Some(UdpSocket::bind("127.0.0.1:0").unwrap());
    assert!(echo(&a, &[0xEC; 60], 15), "the host itself may move");
    assert_eq!(opened(&agent), before);
    assert_eq!(seen.lock().unwrap().len(), 1);
}

// (only Linux has all of 127.0.0.0/8 without being told)
#[cfg(target_os = "linux")]
#[test]
fn idle_connections_of_one_address_leave_the_stream_port_to_the_hosts() {
    let cfg = config(41700);
    let control = SocketAddr::from(([127, 0, 0, 1], cfg.control));
    let _rt = start(cfg);
    let (local, _) = game();
    let agent = Agent::start(control, local, nobody()).unwrap();
    let (port, _) = opened(&agent);

    let _idle: Vec<_> = (0..520)
        .map(|_| {
            let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None);
            let s = s.unwrap();
            s.bind(&SocketAddr::from(([127, 0, 0, 2], 0)).into())
                .unwrap();
            s.connect(&control.into()).unwrap();
            s
        })
        .collect();
    std::thread::sleep(Duration::from_millis(200));
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    c.write_all(b"OMSIMODS/3 list").unwrap();
    let mut back = [0; 15];
    c.read_exact(&mut back).unwrap();
    assert_eq!(&back, b"OMSIMODS/3 list");
}
