//! Asking a server's web pages and opening a WebSocket to it. A server on the internet may send
//! us on to another address of the internet, not to one of this machine or its network.

use std::io::{Error, ErrorKind, Read, Result as IoResult};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::OnceLock;
use std::time::Duration;
use tungstenite::WebSocket;
use tungstenite::http::Uri;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;

/// The longest status read: 256 buses with 128 paints each, the most a server announces, are
/// about 1 MB.
const STATUS_MAX: u64 = 4 << 20;
const REDIRECTS: usize = 3;

fn of_the_internet(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => crate::bridge::public_ipv4(ip),
        IpAddr::V6(ip) => match ip.segments() {
            // (an IPv4 address as a network without IPv4 writes it, RFC 6052)
            [0x64, 0xff9b, 0, 0, 0, 0, a, b] => {
                crate::bridge::public_ipv4((u32::from(a) << 16 | u32::from(b)).into())
            }
            s => s[0] & 0xe000 == 0x2000,
        },
    }
}

/// The addresses of one question and its redirects: whether the first was of the internet.
#[derive(Default)]
struct Hops(OnceLock<bool>);

impl Hops {
    fn resolve(&self, netloc: &str) -> IoResult<Vec<SocketAddr>> {
        let mut found: Vec<_> = netloc.to_socket_addrs()?.collect();
        let public = |a: &SocketAddr| of_the_internet(a.ip());
        match self.0.get() {
            None => {
                let _ = self.0.set(found.iter().all(public));
            }
            Some(true) => found.retain(public),
            Some(false) => {}
        }
        if found.is_empty() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "sent on to an address that is not of the internet",
            ));
        }
        Ok(found)
    }

    /// Whether a WebSocket to `url` may be sent on to `next`.
    fn follow(&self, url: &str, next: &str) -> Result<(), String> {
        for u in [url, next] {
            let uri: Uri = u.parse().map_err(|e| format!("{u}: {e}"))?;
            let host = uri.host().ok_or("a redirect without a host")?;
            let port = uri
                .port_u16()
                .unwrap_or(if uri.scheme_str() == Some("wss") {
                    443
                } else {
                    80
                });
            self.resolve(&format!("{host}:{port}"))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn agent_of(hops: Hops, timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(timeout)
        .user_agent("openOMSI")
        .resolver(move |netloc: &str| hops.resolve(netloc))
        .build()
}

/// Asks one server, whatever its ports and pages.
pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    agent_of(Hops::default(), timeout)
}

/// A status answer's text.
pub(crate) fn text(answer: ureq::Response) -> IoResult<String> {
    let mut body = Vec::new();
    answer
        .into_reader()
        .take(STATUS_MAX + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 > STATUS_MAX {
        return Err(Error::new(ErrorKind::InvalidData, "the answer is too long"));
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

pub(super) fn websocket(
    url: &str,
    config: WebSocketConfig,
) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let hops = Hops::default();
    let mut at = url.to_string();
    for _ in 0..=REDIRECTS {
        let answer = match tungstenite::client::connect_with_config(&at, Some(config), 0) {
            Err(tungstenite::Error::Http(r)) if r.status().is_redirection() => r,
            other => return other.map(|x| x.0).map_err(|e| e.to_string()),
        };
        let next = answer
            .headers()
            .get("Location")
            .and_then(|l| l.to_str().ok())
            .ok_or("a redirect without an address")?;
        hops.follow(&at, next)?;
        at = next.to_string();
    }
    Err("too many redirects".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// Answers each connection's request with the next of `answers`.
    fn server(answers: Vec<String>) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for a in answers {
                let (mut c, _) = l.accept().unwrap();
                let _ = c.read(&mut [0; 2048]);
                let _ = c.write_all(a.as_bytes());
            }
        });
        at
    }

    fn sent_on(to: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn page(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_server_on_the_internet_sends_us_on_to_the_internet_only() {
        let far = Hops::default();
        far.resolve("1.1.1.1:443").unwrap();
        far.resolve("9.9.9.9:80").unwrap();
        for near in [
            "127.0.0.1:80",
            "192.168.1.1:80",
            "100.64.0.1:80",
            "[::1]:80",
            "[fd00::1]:80",
            "[::ffff:10.0.0.1]:80",
            "[64:ff9b::a00:1]:80",
        ] {
            assert!(far.resolve(near).is_err(), "{near}");
        }
        far.resolve("[64:ff9b::101:101]:80").unwrap();
        let near = Hops::default();
        near.resolve("192.168.1.9:27025").unwrap();
        near.resolve("192.168.1.1:443").unwrap();
        near.resolve("1.1.1.1:443").unwrap();

        let follow = |a: &str, b: &str| Hops::default().follow(a, b);
        assert!(follow("wss://1.1.1.1/ws", "ws://127.0.0.1:9/ws").is_err());
        assert!(follow("ws://1.1.1.1/ws", "wss://9.9.9.9/ws").is_ok());
        assert!(follow("ws://192.168.1.9/ws", "wss://192.168.1.1/ws").is_ok());
    }

    #[test]
    fn a_status_question_goes_by_that_rule() {
        let ask = |hops: Hops| {
            let end = server(vec![page("here")]);
            let first = server(vec![sent_on(&format!("http://{end}/status"))]);
            let agent = agent_of(hops, Duration::from_secs(5));
            agent
                .get(&format!("http://{first}/status"))
                .call()
                .map_err(|e| e.to_string())
                .and_then(|r| text(r).map_err(|e| e.to_string()))
        };
        assert_eq!(ask(Hops::default()).as_deref(), Ok("here"));
        let far = Hops::default();
        far.resolve("1.1.1.1:443").unwrap();
        assert!(ask(far).is_err());
    }

    #[test]
    fn a_websocket_is_still_sent_on_within_a_network() {
        let gw = crate::ws::WsGateway::start(
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:9".parse().unwrap(),
            Default::default(),
        )
        .unwrap();
        let first = server(vec![sent_on(&format!("ws://{}/ws", gw.addr))]);
        websocket(&format!("ws://{first}/ws"), WebSocketConfig::default()).unwrap();
    }

    #[test]
    fn a_status_answer_holds_at_most_four_mebibytes() {
        let ask = |len: usize| {
            let at = server(vec![page(&"a".repeat(len))]);
            let r = agent(Duration::from_secs(20))
                .get(&format!("http://{at}/status"))
                .call()
                .unwrap();
            text(r).map(|t| t.len()).map_err(|e| e.kind())
        };
        assert_eq!(ask(STATUS_MAX as usize), Ok(STATUS_MAX as usize));
        assert_eq!(ask(STATUS_MAX as usize + 1), Err(ErrorKind::InvalidData));
    }
}
