//! A local TCP port whose connections go over WebSockets to a host's `…/tcp` (its mods,
//! fetched through its tunnel or web port when its TCP port is out of reach).
//!
//! Each connection asks its `TcpRoute` where to go at that moment: a host's tunnel is
//! replaced with a new address now and then, and the mods' later connections (a bus, a
//! repaint, a retry) follow it without a new session. A connection that cannot be opened
//! asks the route again, told the address failed, and tries the new one once.

use super::{pump_tcp, stream_config};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Where a connection goes now (`wss://…/tcp`); its argument: the address it gave last did
/// not answer (find out again). None: nowhere known.
pub type TcpRoute = Arc<dyn Fn(bool) -> Option<String> + Send + Sync>;

/// `tcp_forward_route` to one fixed `url`.
pub fn tcp_forward(url: &str) -> std::io::Result<SocketAddr> {
    let url = url.to_string();
    tcp_forward_route(Arc::new(move |_| Some(url.clone())))
}

/// A local TCP port whose connections go over WebSockets to where `route` says at the time.
pub fn tcp_forward_route(route: TcpRoute) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    std::thread::Builder::new()
        .name("ws tcp forward".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let route = route.clone();
                std::thread::spawn(move || {
                    if let Err(e) = forward(&route, conn) {
                        log::warn!("ws tcp forward: {e}");
                    }
                });
            }
        })?;
    Ok(addr)
}

/// One connection: opened where the route says, else where it says after that failed.
fn forward(route: &TcpRoute, conn: TcpStream) -> Result<(), String> {
    let first = route(false).ok_or("no address to reach the host at")?;
    let mut ws = match open(&first) {
        Ok(ws) => ws,
        Err(e) => {
            let next = route(true).filter(|u| *u != first).ok_or(e)?;
            log::info!("ws tcp forward: the host is reached at {next} now");
            open(&next)?
        }
    };
    pump_tcp(&mut ws, conn, &AtomicBool::new(false))
}

type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

fn open(url: &str) -> Result<Ws, String> {
    let (mut ws, _) = tungstenite::client::connect_with_config(url, Some(stream_config()), 3)
        .map_err(|e| format!("{url}: {e}"))?;
    match ws.get_mut() {
        tungstenite::stream::MaybeTlsStream::Plain(s) => {
            s.set_read_timeout(Some(Duration::from_millis(5)))
        }
        tungstenite::stream::MaybeTlsStream::Rustls(s) => {
            s.get_mut().set_read_timeout(Some(Duration::from_millis(5)))
        }
        _ => Ok(()),
    }
    .map_err(|e| e.to_string())?;
    Ok(ws)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::Mutex;

    /// A gateway whose `/tcp` reaches a TCP echo server, at its `ws://…/tcp`.
    fn echo_gateway() -> (crate::ws::WsGateway, String) {
        let echo = TcpListener::bind("127.0.0.1:0").unwrap();
        let echo_addr = echo.local_addr().unwrap();
        std::thread::spawn(move || {
            for c in echo.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut c = c;
                    let mut b = [0u8; 64];
                    while let Ok(n) = c.read(&mut b) {
                        if n == 0 || c.write_all(&b[..n]).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        let g = crate::ws::WsGateway::start(
            "127.0.0.1:0".parse().unwrap(),
            echo_addr,
            Default::default(),
        )
        .unwrap();
        let url = format!("ws://{}/tcp", g.addr);
        (g, url)
    }

    fn round_trip(local: SocketAddr, text: &[u8]) -> Vec<u8> {
        let mut c = TcpStream::connect(local).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        c.write_all(text).unwrap();
        let mut got = vec![0u8; text.len()];
        c.read_exact(&mut got).unwrap();
        got
    }

    #[test]
    fn later_connections_follow_the_hosts_new_address() {
        let (first_gateway, first) = echo_gateway();
        let (_second_gateway, second) = echo_gateway();
        let now = Arc::new(Mutex::new(first.clone()));
        let asked_again = Arc::new(Mutex::new(Vec::new()));
        let (n, a) = (now.clone(), asked_again.clone());
        let local = tcp_forward_route(Arc::new(move |failed| {
            a.lock().unwrap().push(failed);
            Some(n.lock().unwrap().clone())
        }))
        .unwrap();
        assert_eq!(round_trip(local, b"one"), b"one");
        // the tunnel is replaced: the session's route says so, the same local port follows
        *now.lock().unwrap() = second.clone();
        drop(first_gateway);
        assert_eq!(round_trip(local, b"two"), b"two");
        assert_eq!(*asked_again.lock().unwrap(), [false, false]);
    }

    #[test]
    fn a_dead_address_is_asked_again_once() {
        let (_gateway, live) = echo_gateway();
        let dead = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("ws://{}/tcp", l.local_addr().unwrap())
        };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let a = asked.clone();
        let local = tcp_forward_route(Arc::new(move |failed| {
            a.lock().unwrap().push(failed);
            Some(if failed { live.clone() } else { dead.clone() })
        }))
        .unwrap();
        assert_eq!(round_trip(local, b"mods"), b"mods");
        assert_eq!(*asked.lock().unwrap(), [false, true]);
    }
}
