//! Reading a WebSocket a few milliseconds at a time.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_millis(5);

pub(super) trait Tcp: Read + Write {
    fn tcp(&self) -> Option<&TcpStream>;
}

impl Tcp for TcpStream {
    fn tcp(&self) -> Option<&TcpStream> {
        Some(self)
    }
}

impl Tcp for MaybeTlsStream<TcpStream> {
    fn tcp(&self) -> Option<&TcpStream> {
        match self {
            MaybeTlsStream::Plain(s) => Some(s),
            MaybeTlsStream::Rustls(s) => Some(s.get_ref()),
            _ => None,
        }
    }
}

/// Makes `ws` ready for `next`.
pub(super) fn prepare<S: Tcp>(ws: &WebSocket<S>) -> std::io::Result<()> {
    let wait = (!cfg!(windows)).then_some(WAIT);
    ws.get_ref()
        .tcp()
        .map_or(Ok(()), |s| s.set_read_timeout(wait))
}

/// The next message; `WouldBlock` or `TimedOut` when none came within `WAIT`.
#[cfg(not(windows))]
pub(super) fn next<S: Tcp>(ws: &mut WebSocket<S>) -> tungstenite::Result<Message> {
    ws.read()
}

/// The next message; `WouldBlock` when none came within `WAIT`. Not with a read timeout:
/// Windows loses what arrives at the moment the timeout ends the read.
#[cfg(windows)]
pub(super) fn next<S: Tcp>(ws: &mut WebSocket<S>) -> tungstenite::Result<Message> {
    let blocking = |ws: &WebSocket<S>, on: bool| {
        ws.get_ref()
            .tcp()
            .map_or(Ok(()), |s| s.set_nonblocking(!on))
    };
    blocking(ws, false)?;
    let mut message = ws.read();
    if matches!(&message, Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock)
        && ws.get_ref().tcp().is_some_and(readable)
    {
        message = ws.read();
    }
    blocking(ws, true)?;
    message
}

#[cfg(windows)]
fn readable(tcp: &TcpStream) -> bool {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{POLLRDNORM, SOCKET, WSAPOLLFD, WSAPoll};
    let mut fd = WSAPOLLFD {
        fd: SOCKET(tcp.as_raw_socket() as _),
        events: POLLRDNORM,
        revents: Default::default(),
    };
    // SAFETY: `fd` is one valid `WSAPOLLFD` for the length of the call.
    unsafe { WSAPoll(&mut fd, 1, WAIT.as_millis() as i32) > 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tungstenite::protocol::Role;

    fn pair() -> (WebSocket<TcpStream>, WebSocket<TcpStream>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        near.set_nodelay(true).unwrap();
        let far = listener.accept().unwrap().0;
        (
            WebSocket::from_raw_socket(near, Role::Client, None),
            WebSocket::from_raw_socket(far, Role::Server, None),
        )
    }

    #[test]
    fn messages_that_come_as_the_wait_ends_are_all_read() {
        const MESSAGES: u32 = 600;
        let readers: Vec<_> = (0..8u32)
            .map(|n| {
                let (mut near, mut far) = pair();
                std::thread::spawn(move || {
                    for i in 0..MESSAGES {
                        near.send(Message::Binary(i.to_le_bytes().to_vec().into()))
                            .unwrap();
                        let pause = 500 + (i * 7919 + n * 613) % 12_000;
                        let until = Instant::now() + Duration::from_micros(pause.into());
                        while Instant::now() < until {
                            std::thread::yield_now();
                        }
                    }
                    let _ = near.close(None);
                    while near.read().is_ok() {}
                });
                std::thread::spawn(move || {
                    prepare(&far).unwrap();
                    let mut expected = 0u32;
                    loop {
                        match next(&mut far) {
                            Ok(Message::Binary(d)) => {
                                assert_eq!(d[..], expected.to_le_bytes());
                                expected += 1;
                            }
                            Ok(_) => break,
                            Err(tungstenite::Error::Io(e))
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                ) => {}
                            Err(e) => panic!("after {expected} messages: {e}"),
                        }
                    }
                    assert_eq!(expected, MESSAGES);
                })
            })
            .collect();
        for reader in readers {
            reader.join().unwrap();
        }
    }

    #[test]
    fn a_goodbye_that_comes_a_moment_late_still_leaves() {
        let (mut near, mut far) = pair();
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        udp.set_nonblocking(true).unwrap();
        let bridge = udp.local_addr().unwrap();
        let closing = std::thread::spawn(move || {
            prepare(&near).unwrap();
            super::super::bridge_close::close(&mut near, &udp, &mut [0u8; 2048]);
        });
        std::thread::sleep(Duration::from_millis(10));
        let game = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        game.send_to(b"BYE|2", bridge).unwrap();
        assert_eq!(
            far.read().unwrap(),
            Message::Binary(b"BYE|2".to_vec().into())
        );
        while far.read().is_ok() {}
        closing.join().unwrap();
    }
}
