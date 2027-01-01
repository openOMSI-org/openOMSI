use super::*;
use crate::ws::{ServerInfo, WsGateway};
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn gateway() -> (WsGateway, UdpSocket) {
    let session = UdpSocket::bind("127.0.0.1:0").unwrap();
    session
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let gw = WsGateway::start(
        "127.0.0.1:0".parse().unwrap(),
        session.local_addr().unwrap(),
        ServerInfo::default(),
    )
    .unwrap();
    (gw, session)
}

/// A WebSocket as a tunnel passes it on for `headers`.
fn websocket(gw: &WsGateway, headers: &[(&'static str, &str)]) -> Result<Ws, String> {
    let mut r = format!("ws://{}/ws", gw.addr)
        .into_client_request()
        .unwrap();
    for (k, v) in headers {
        r.headers_mut().insert(*k, v.parse().unwrap());
    }
    tungstenite::connect(r)
        .map(|x| x.0)
        .map_err(|e| e.to_string())
}

fn ask(gw: &WsGateway, request: &str) -> String {
    let mut c = TcpStream::connect(gw.addr).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    c.write_all(request.as_bytes()).unwrap();
    let mut said = String::new();
    let _ = c.read_to_string(&mut said);
    said
}

#[test]
fn this_machine_is_answered_while_players_hold_every_ordinary_place() {
    let (gw, _session) = gateway();
    let _held: Vec<Ws> = (0..MAX_ORDINARY - LOCAL_PLACES)
        .map(|i| websocket(&gw, &[("x-forwarded-for", &format!("203.0.113.{i}"))]).unwrap())
        .collect();
    let far = ask(
        &gw,
        "GET /status HTTP/1.1\r\nHost: x\r\nX-Forwarded-For: 203.0.113.99\r\n\r\n",
    );
    assert!(far.starts_with("HTTP/1.1 503"), "{far}");
    let status = ask(&gw, "GET /status HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    let admin = ask(&gw, "GET /api/admin/state HTTP/1.1\r\nHost: x\r\n\r\n");
    assert!(admin.starts_with("HTTP/1.1 404"), "{admin}");
    let text = "say\r\nX-Forwarded-For: 203.0.113.99\r\n";
    let body = ask(
        &gw,
        &format!(
            "POST /admin HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{text}",
            text.len()
        ),
    );
    assert!(
        body.starts_with("HTTP/1.1 404"),
        "a body is no head: {body}"
    );
}

#[test]
fn only_so_many_of_one_address_wait_to_join() {
    let (gw, _session) = gateway();
    let mut waiting: Vec<Ws> = (0..WAITING_PER_SOURCE + 1)
        .map(|_| websocket(&gw, &[("x-forwarded-for", "203.0.113.50")]).unwrap())
        .collect();
    std::thread::sleep(JOIN_TIME + Duration::from_secs(1));
    let ended = waiting
        .iter_mut()
        .filter_map(|ws| {
            if let MaybeTlsStream::Plain(s) = ws.get_mut() {
                s.set_read_timeout(Some(Duration::from_millis(300)))
                    .unwrap();
            }
            matches!(ws.read(), Ok(Message::Close(_))).then_some(())
        })
        .count();
    assert_eq!(ended, 1);
}

#[test]
fn a_player_does_not_count_as_waiting() {
    let admission = Admission::default();
    let ip: IpAddr = [203, 0, 113, 51].into();
    let at = |port| SocketAddr::from(([127, 0, 0, 1], port));
    let mut all: Vec<Newcomer> = (1..=WAITING_PER_SOURCE as u16 + 2)
        .map(|port| Newcomer::new(at(port), ip, &admission))
        .collect();
    assert!(all.iter_mut().all(Newcomer::may_stay), "time to join");
    player_joined(at(1));
    std::thread::sleep(JOIN_TIME);
    let stay: Vec<bool> = all.iter_mut().map(Newcomer::may_stay).collect();
    assert!(stay[..=WAITING_PER_SOURCE].iter().all(|s| *s), "{stay:?}");
    assert!(!stay[WAITING_PER_SOURCE + 1], "{stay:?}");
    player_joined(at(2));
    std::thread::sleep(Duration::from_millis(1100));
    assert!(all[1].may_stay());
    assert!(all[WAITING_PER_SOURCE + 1].may_stay(), "its turn now");
}

#[test]
fn a_websockets_address_is_read_from_the_whole_head_or_it_is_refused() {
    let (gw, session) = gateway();
    let pad = "a".repeat(9000);
    let mut ws = websocket(&gw, &[("x-pad", &pad), ("x-forwarded-for", "203.0.113.52")]).unwrap();
    ws.send(Message::Binary(b"HELLO".to_vec().into())).unwrap();
    let (_, from) = session.recv_from(&mut [0; 64]).unwrap();
    assert_eq!(crate::source_ip(from), Some([203, 0, 113, 52].into()));

    let pad = "a".repeat(crate::ws_http::HEAD_MAX);
    let refused = websocket(&gw, &[("x-pad", &pad), ("x-forwarded-for", "203.0.113.53")]);
    assert!(refused.unwrap_err().contains("431"));
}
