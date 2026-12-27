use super::{flush_ws, read};
use std::io::ErrorKind;
use std::net::UdpSocket;
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

pub(super) fn close<S: read::Tcp>(ws: &mut WebSocket<S>, udp: &UdpSocket, buf: &mut [u8]) {
    // the goodbye may reach this socket some milliseconds after the game sent it
    let late = Instant::now() + Duration::from_millis(50);
    loop {
        match udp.recv_from(buf) {
            Ok((n, _)) => {
                let _ = ws.send(Message::Binary(buf[..n].to_vec().into()));
            }
            Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < late => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => break,
        }
    }
    let _ = flush_ws(ws);
    let _ = ws.close(None);
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        match read::next(ws) {
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                let _ = flush_ws(ws);
            }
            Err(_) => break,
        }
    }
}
