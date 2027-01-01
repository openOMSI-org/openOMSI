//! Reserve the host's state and content transports before announcing the session.

use super::{LanSession, PORT_RANGE, PROTOCOL, Role, WorldInfo, bridge, hostkey, local_addrs};
use std::io::{self, Read};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows;

pub(super) fn bind(port: u16) -> io::Result<(UdpSocket, Option<TcpListener>)> {
    if omsi_cfg::flags::OMSI_NO_LAN_MODS.is_set() {
        return Ok((udp_socket(port)?, None));
    }
    // Let TCP choose an ephemeral port first; Windows excludes different ranges
    // for each transport. The same chosen port must still be reserved for UDP.
    let listener = tcp_listener(port)
        .map_err(|e| io::Error::new(e.kind(), format!("TCP port {port}: {e}")))?;
    let port = listener.local_addr()?.port();
    let udp =
        udp_socket(port).map_err(|e| io::Error::new(e.kind(), format!("UDP port {port}: {e}")))?;
    verify_loopback(&listener).map_err(probe_error)?;
    Ok((udp, Some(listener)))
}

/// The host's receive queue: a full session sends thousands of datagrams a second, and the
/// system default (64 KiB on Windows) overflows within a frame, dropping them unseen.
const UDP_RECEIVE_BUFFER: usize = 8 << 20;
const UDP_SEND_BUFFER: usize = 2 << 20;

fn udp_socket(port: u16) -> io::Result<UdpSocket> {
    let socket = bind_udp(port)?;
    // A system that grants less still hosts: only a refusal outright is logged.
    match buffers::grow(&socket, UDP_RECEIVE_BUFFER, UDP_SEND_BUFFER) {
        Ok((receive, send)) => log::info!(
            "LAN host UDP buffers: receive {} KiB, send {} KiB",
            receive >> 10,
            send >> 10
        ),
        Err(e) => log::warn!("LAN host UDP buffers left at the system default: {e}"),
    }
    Ok(socket)
}

#[cfg(not(windows))]
fn bind_udp(port: u16) -> io::Result<UdpSocket> {
    UdpSocket::bind(("0.0.0.0", port))
}

#[cfg(windows)]
fn bind_udp(port: u16) -> io::Result<UdpSocket> {
    windows::udp_socket(port)
}

#[cfg(unix)]
mod buffers {
    use std::io;
    use std::net::UdpSocket;
    use std::os::fd::AsRawFd;

    /// Ask for both sizes and report what the system actually granted.
    pub(super) fn grow(
        socket: &UdpSocket,
        receive: usize,
        send: usize,
    ) -> io::Result<(usize, usize)> {
        set(socket, libc::SO_RCVBUF, receive)?;
        set(socket, libc::SO_SNDBUF, send)?;
        Ok((get(socket, libc::SO_RCVBUF)?, get(socket, libc::SO_SNDBUF)?))
    }

    fn set(socket: &UdpSocket, option: libc::c_int, size: usize) -> io::Result<()> {
        let value = libc::c_int::try_from(size).unwrap_or(libc::c_int::MAX);
        let r = unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                (&value as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if r == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub(super) fn get(socket: &UdpSocket, option: libc::c_int) -> io::Result<usize> {
        let mut value: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        let r = unsafe {
            libc::getsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                (&mut value as *mut libc::c_int).cast(),
                &mut len,
            )
        };
        if r == 0 {
            Ok(value.max(0) as usize)
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(windows)]
mod buffers {
    pub(super) use super::windows::grow_buffers as grow;
}

#[cfg(not(windows))]
fn tcp_listener(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind(("0.0.0.0", port))
}

#[cfg(windows)]
fn tcp_listener(port: u16) -> io::Result<TcpListener> {
    windows::tcp_listener(port)
}

/// A wildcard bind alone can succeed while a more specific listener receives loopback.
/// Check the gateway's actual destination, without sending a protocol to another service.
fn verify_loopback(listener: &TcpListener) -> io::Result<()> {
    let port = listener.local_addr()?.port();
    let target = SocketAddr::from(([127, 0, 0, 1], port));
    let probe = TcpStream::connect_timeout(&target, Duration::from_millis(250))?;
    let source = probe.local_addr()?;
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        match listener.accept() {
            Ok((stream, peer)) if peer == source => {
                // Close the probe first so the host port does not enter TIME_WAIT.
                probe.shutdown(Shutdown::Write)?;
                let _ = await_probe_close(stream);
                listener.set_nonblocking(false)?;
                return Ok(());
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("TCP {target} does not reach this session's listener"),
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn await_probe_close(mut stream: TcpStream) -> io::Result<usize> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    stream.read(&mut [0])
}

// A refused connection or failed handshake means this candidate did not reach
// our listener. Retry another port, but do not hide socket resource exhaustion.
fn probe_error(error: io::Error) -> io::Error {
    match error.kind() {
        io::ErrorKind::ConnectionRefused
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::NotConnected
        | io::ErrorKind::TimedOut
        | io::ErrorKind::WouldBlock
        | io::ErrorKind::UnexpectedEof
        | io::ErrorKind::BrokenPipe => io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("TCP loopback probe failed: {error}"),
        ),
        _ => error,
    }
}

// TCP and UDP have separate exclusions. Repeated bind(0) can keep choosing
// adjacent TCP ports inside one UDP exclusion, so spread retries across the
// dynamic range instead of exhausting the retry budget in the same block.
fn candidate(port: u16, offset: u16, seed: u16) -> Option<u16> {
    if port != 0 {
        return port.checked_add(offset);
    }
    if offset == 0 {
        return Some(0);
    }
    let stride = (16384 / PORT_RANGE) | 1;
    Some(49152 + seed.wrapping_add(offset.wrapping_mul(stride)) % 16384)
}

/// A place to host from, kept ready before there is a session: its key and its ports.
pub struct HostSeat {
    key: std::sync::Arc<hostkey::HostKey>,
    socket: UdpSocket,
    listener: Option<TcpListener>,
    hidden: bool,
}

impl HostSeat {
    /// On any free port. Nothing is announced before a session starts on it.
    pub fn reserve() -> io::Result<HostSeat> {
        Self::on_port(0, true, false)
    }

    /// The code of the session that will start here.
    pub fn code(&self) -> Option<super::SessionCode> {
        Some(super::SessionCode {
            protocol: PROTOCOL as u8,
            ips: super::code_ipv4s(),
            port: self.socket.local_addr().ok()?.port(),
            session: self.key.session(),
        })
    }

    /// Whether a game asked to come in since the last call, though nobody hosts here yet.
    pub fn knocked(&self) -> bool {
        let ask = format!("HELLO|{PROTOCOL}|KEYS|").into_bytes();
        let mut start = vec![0; ask.len()];
        let mut came = false;
        // (all that waits, so that nothing old is left for the next call; more is a flood)
        for _ in 0..10_000 {
            start.fill(0);
            match self.socket.recv_from(&mut start) {
                Ok(_) => {}
                // (Windows: longer than the buffer, which is filled all the same)
                Err(e) if e.raw_os_error() == Some(10040) => {}
                Err(_) => break,
            }
            came |= start == ask;
        }
        came
    }

    fn on_port(port: u16, try_next: bool, hidden: bool) -> io::Result<HostSeat> {
        let mut last_err = None;
        let tries = if try_next || port == 0 { PORT_RANGE } else { 1 };
        let seed = super::random_session_id() as u16;
        for offset in 0..tries {
            let Some(candidate) = candidate(port, offset, seed) else {
                break;
            };
            match bind(candidate) {
                Ok((socket, listener)) => {
                    let p = socket.local_addr()?.port();
                    socket.set_nonblocking(true)?;
                    socket.set_broadcast(true)?;
                    let key = std::sync::Arc::new(
                        hostkey::HostKey::generate()
                            .ok_or_else(|| std::io::Error::other("no key for the session"))?,
                    );
                    if port != 0 && p != port {
                        log::info!("LAN: UDP/TCP port {port} is unavailable; using {p}");
                    }
                    return Ok(HostSeat {
                        key,
                        socket,
                        listener,
                        hidden,
                    });
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
                    ) =>
                {
                    log::info!("LAN: cannot reserve host port {candidate}: {e}");
                    last_err = Some(e);
                }
                Err(e) => return Err(e),
            }
        }
        Err(last_err.unwrap_or_else(|| std::io::Error::other("no host port available")))
    }
}

impl LanSession {
    /// Host on a port reserved for both UDP state and TCP content transfers.
    /// With `try_next`, a bounded range is tried when either transport is occupied.
    pub fn host(
        port: u16,
        name: &str,
        world: WorldInfo,
        try_next: bool,
    ) -> std::io::Result<LanSession> {
        Self::host_with(port, name, world, try_next, false)
    }

    /// As `host`, in streamer mode: no address of this computer goes into the code or to the
    /// rendezvous, and the others come in through the tunnel.
    pub fn host_hidden(
        port: u16,
        name: &str,
        world: WorldInfo,
        try_next: bool,
    ) -> std::io::Result<LanSession> {
        Self::host_with(port, name, world, try_next, true)
    }

    fn host_with(
        port: u16,
        name: &str,
        world: WorldInfo,
        try_next: bool,
        hidden: bool,
    ) -> std::io::Result<LanSession> {
        let seat = HostSeat::on_port(port, try_next, hidden)?;
        Ok(Self::host_on(seat, name, world))
    }

    /// Host on a place kept ready.
    pub fn host_on(seat: HostSeat, name: &str, world: WorldInfo) -> LanSession {
        let HostSeat {
            key,
            socket,
            listener,
            hidden,
        } = seat;
        let p = socket.local_addr().map_or(0, |a| a.port());
        let mut s = LanSession::new(socket, Role::Host, name, world);
        s.host_mods = listener;
        s.session = key.session();
        s.hidden = hidden;
        if !hidden {
            s.bridge = bridge::Bridge::start(true, s.session, Some(key.clone()), local_addrs(p), p);
        }
        s.host_key = Some(key);
        // Logs are shared in support bundles: keep join codes and session
        // identity in the multiplayer UI, not in persistent diagnostics.
        log::info!("LAN: hosting on UDP/TCP port {p} (protocol {PROTOCOL})");
        s
    }

    /// A client that has not heard its host for `HOST_MISSED`, or lost it.
    pub fn host_missed(&self) -> bool {
        self.host_lost()
            || self.role == Role::Client
                && self.welcome.is_some()
                && self.turned_away.is_none()
                && self.host_seen.elapsed() >= super::HOST_MISSED
    }

    /// How fast a host's clock runs, unless it is the real one.
    pub fn set_clock_speed(&mut self, real: bool, chosen: f64) {
        self.clock_speed = if real { 1.0 } else { chosen.clamp(1.0, 30.0) };
    }

    /// A client nobody has answered yet.
    pub fn host_silent(&self) -> bool {
        self.role == Role::Client && self.welcome.is_none() && self.turned_away.is_none()
    }

    /// A client whose host left, or stayed silent for `HOST_GRACE` more (not one that was sent away).
    pub fn host_lost(&self) -> bool {
        self.role == Role::Client
            && !self.connected
            && self.welcome.is_some()
            && self
                .lost_at
                .is_some_and(|at| self.host_said_bye || at.elapsed() >= super::HOST_GRACE)
            && self.turned_away.is_none()
    }

    /// Transfer the reserved TCP listener without releasing its port between services.
    pub fn take_mods_listener(&mut self) -> Option<std::net::TcpListener> {
        self.host_mods.take()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn host_udp_socket_asks_for_a_larger_receive_queue() {
        let default = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let before = super::buffers::get(&default, libc::SO_RCVBUF).unwrap();
        let (receive, send) =
            super::buffers::grow(&default, super::UDP_RECEIVE_BUFFER, super::UDP_SEND_BUFFER)
                .unwrap();
        // Linux caps the request at rmem_max but still grants more than its default.
        assert!(receive > before, "receive {receive} <= default {before}");
        assert!(send > 0);
    }

    use super::*;

    #[test]
    fn a_probe_that_closes_late_is_awaited() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let probe = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stream = loop {
            if let Ok((stream, _)) = listener.accept() {
                break stream;
            }
        };
        let closer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            probe.shutdown(Shutdown::Write).unwrap();
            probe
        });
        assert_eq!(await_probe_close(stream).unwrap(), 0);
        closer.join().unwrap();
    }

    #[test]
    fn loopback_connection_failures_allow_the_next_candidate() {
        for kind in [
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::NotConnected,
            io::ErrorKind::TimedOut,
            io::ErrorKind::WouldBlock,
            io::ErrorKind::UnexpectedEof,
            io::ErrorKind::BrokenPipe,
        ] {
            assert_eq!(
                probe_error(io::Error::from(kind)).kind(),
                io::ErrorKind::AddrInUse
            );
        }
        for kind in [io::ErrorKind::OutOfMemory, io::ErrorKind::Other] {
            assert_eq!(probe_error(io::Error::from(kind)).kind(), kind);
        }
    }

    #[test]
    fn ephemeral_retries_spread_beyond_one_exclusion_block() {
        for seed in [0, 55230, u16::MAX] {
            assert_eq!(candidate(0, 0, seed), Some(0));
            let ports: Vec<_> = (1..PORT_RANGE)
                .map(|offset| candidate(0, offset, seed).unwrap())
                .collect();
            assert!(ports.iter().all(|&port| port >= 49152));
            assert!(ports.windows(2).all(|p| p[0].abs_diff(p[1]) > 1000));
            let unique: std::collections::BTreeSet<_> = ports.iter().collect();
            assert_eq!(unique.len(), ports.len());
        }
        assert_eq!(candidate(27015, 1, 0), Some(27016));
        assert_eq!(candidate(u16::MAX, 0, 0), Some(u16::MAX));
        assert_eq!(candidate(u16::MAX, 1, 0), None);
    }
}
