#![cfg(unix)]
//! A hosted session joined through openOMSI's relay, over UDP and over its web address.

use omsi_net::ws::{WsClient, WsGateway, ws_url};
use omsi_net::{LanSession, Pose, WorldInfo};
use omsi_relay::agent::{Agent, Local, State};
use omsi_relay::server::{Config, Relay};
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Below the ports the system hands out itself, which something else could get first.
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

fn joins(host: &mut LanSession, at: &str, session: u64, wait: Duration) -> bool {
    let mut c = LanSession::join(at, "Guest", WorldInfo::default(), wait)
        .unwrap()
        .of_session(session);
    let t = Instant::now();
    while t.elapsed() < wait && c.welcome.is_none() {
        host.tick(0.02, &Pose::default());
        c.tick(0.02, &Pose::default());
        std::thread::sleep(Duration::from_millis(20));
    }
    c.welcome.is_some()
}

#[test]
fn a_session_is_joined_through_the_relay() {
    let local = |port| SocketAddr::from(([127, 0, 0, 1], port));
    let cfg = Config {
        listen: [127, 0, 0, 1].into(),
        control: free_port(),
        http: local(free_port()),
        ports: 41300..=41309,
        ..Config::default()
    };
    let (control, http) = (local(cfg.control), cfg.http);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let relay = rt.block_on(async { Relay::bind(cfg) }).unwrap();
    rt.spawn(relay.run());

    let mut host = LanSession::host(free_port(), "Host", WorldInfo::default(), false).unwrap();
    let game = local(host.local_addr().unwrap().port());
    let web = WsGateway::start(local(0), game, Default::default()).unwrap();
    let met = Arc::new(Mutex::new(Vec::new()));
    let m = met.clone();
    let agent = Agent::start(
        control,
        Local {
            game,
            mods: game,
            web: web.addr,
        },
        Arc::new(move |at, _| {
            m.lock().unwrap().push(at);
            Box::new(())
        }),
    )
    .unwrap();
    let t = Instant::now();
    let (port, id) = loop {
        if let State::Open { port, id } = agent.state() {
            break (port, id);
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no session");
        std::thread::sleep(Duration::from_millis(20));
    };

    let (id_of_host, wait) = (host.session, Duration::from_secs(10));
    let at = local(port).to_string();
    assert!(joins(&mut host, &at, id_of_host, wait), "over UDP");
    assert_eq!(met.lock().unwrap().len(), 1);
    let short = Duration::from_secs(2);
    assert!(
        !joins(&mut host, &at, id_of_host ^ 1, short),
        "not the code's host"
    );

    let url = ws_url(&format!("http://{http}/s/{id}-{port}")).unwrap();
    let ws = WsClient::connect(&url).unwrap();
    let at = ws.local.to_string();
    assert!(joins(&mut host, &at, id_of_host, wait), "over a WebSocket");
    assert!(
        !joins(&mut host, &at, id_of_host ^ 1, short),
        "not the code's host"
    );
}

/// The relay a dedicated server's `server.cfg` names (`relay`): the session is open there at
/// the address it says; without one that answers there is no such tunnel (a Cloudflare one is
/// started instead).
#[test]
fn a_dedicated_servers_session_is_on_the_relay_it_names() {
    use omsi_net::tunnel::{Tunnel, use_relay};
    let local = |port| SocketAddr::from(([127, 0, 0, 1], port));
    let cfg = Config {
        listen: [127, 0, 0, 1].into(),
        control: free_port(),
        http: local(free_port()),
        ports: 41310..=41319,
        ..Config::default()
    };
    let (control, http) = (cfg.control, cfg.http);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let relay = rt.block_on(async { Relay::bind(cfg) }).unwrap();
    rt.spawn(relay.run());
    let mut host = LanSession::host(free_port(), "Server", WorldInfo::default(), false).unwrap();
    let game = local(host.local_addr().unwrap().port());
    let web = WsGateway::start(local(0), game, Default::default()).unwrap();

    use_relay(None);
    assert!(Tunnel::start_relay(game.port(), web.addr.port()).is_err());
    use_relay(Some(format!("127.0.0.1:{control}")));
    let tunnel = Tunnel::start_relay(game.port(), web.addr.port()).unwrap();
    let url = tunnel.url.lock().unwrap().clone().expect("its address");
    let (_, session) = url.split_once("/s/").expect("a session's address");
    let (_, port) = session.rsplit_once('-').expect("its port");

    let (id, wait) = (host.session, Duration::from_secs(10));
    let udp = local(port.parse().unwrap()).to_string();
    assert!(joins(&mut host, &udp, id, wait), "over UDP");
    let url = ws_url(&format!("http://{http}/s/{session}")).unwrap();
    let ws = WsClient::connect(&url).unwrap();
    let ws = ws.local.to_string();
    assert!(joins(&mut host, &ws, id, wait), "over a WebSocket");
    use_relay(None);
}
