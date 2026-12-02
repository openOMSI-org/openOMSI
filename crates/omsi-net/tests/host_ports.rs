use omsi_net::{LanSession, WorldInfo};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::net::{TcpListener, UdpSocket};
use std::sync::{Mutex, MutexGuard};

// Every test here picks ports from the same dynamic range, and several assert
// that a port is free again right after a session released it. Run them one at
// a time: a parallel test can otherwise take that port in between and turn the
// assertion into a random failure.
static PORT_TEST_LOCK: Mutex<()> = Mutex::new(());

fn port_test_guard() -> MutexGuard<'static, ()> {
    PORT_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn host(port: u16, try_next: bool) -> std::io::Result<LanSession> {
    LanSession::host(port, "port-test", WorldInfo::default(), try_next)
}

fn both_transports(address: &str) -> (TcpListener, UdpSocket) {
    let seed = RandomState::new().hash_one(0u8) as u16;
    for i in 0..256u16 {
        let port = 49152 + seed.wrapping_add(i.wrapping_mul(997)) % 16384;
        if let (Ok(tcp), Ok(udp)) = (
            TcpListener::bind(("127.0.0.1", port)),
            UdpSocket::bind((address, port)),
        ) {
            return (tcp, udp);
        }
    }
    panic!("no port available for both transports");
}

fn tcp_conflict() -> TcpListener {
    both_transports("0.0.0.0").0
}

fn udp_conflict(address: &str) -> UdpSocket {
    both_transports(address).1
}

#[test]
fn host_rejects_a_tcp_only_conflict() {
    let _guard = port_test_guard();
    let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = occupied.local_addr().unwrap().port();
    assert!(
        host(port, false).is_err(),
        "TCP is occupied even though UDP is free"
    );
}

#[test]
fn host_skips_a_tcp_only_conflict() {
    let _guard = port_test_guard();
    let occupied = tcp_conflict();
    let port = occupied.local_addr().unwrap().port();
    let session = host(port, true).unwrap();
    assert_ne!(session.local_addr().unwrap().port(), port);
}

#[test]
fn host_reserves_tcp_until_the_session_ends() {
    let _guard = port_test_guard();
    let session = host(0, false).unwrap();
    let port = session.local_addr().unwrap().port();
    assert!(
        TcpListener::bind(("127.0.0.1", port)).is_err(),
        "another service must not take the reserved TCP port"
    );
    drop(session);
    assert!(
        TcpListener::bind(("127.0.0.1", port)).is_ok(),
        "ending the session releases its reservation"
    );
}

#[test]
fn host_releases_udp_when_tcp_cannot_be_reserved() {
    let _guard = port_test_guard();
    let occupied = tcp_conflict();
    let port = occupied.local_addr().unwrap().port();
    let session = host(port, false);
    assert!(session.is_err());
    assert!(UdpSocket::bind(("0.0.0.0", port)).is_ok());
}

#[test]
fn host_skips_a_udp_only_conflict() {
    let _guard = port_test_guard();
    let occupied = udp_conflict("0.0.0.0");
    let port = occupied.local_addr().unwrap().port();
    let session = host(port, true).unwrap();
    assert_ne!(session.local_addr().unwrap().port(), port);
    assert_eq!(
        session.code().unwrap().port,
        session.local_addr().unwrap().port()
    );
}

#[test]
fn reserved_listener_is_transferred_without_rebinding() {
    let _guard = port_test_guard();
    let mut session = host(0, false).unwrap();
    let port = session.local_addr().unwrap().port();
    let listener = session.take_mods_listener().unwrap();
    assert!(session.take_mods_listener().is_none());
    drop(session);
    assert!(TcpListener::bind(("127.0.0.1", port)).is_err());
    let probe = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (_, peer) = listener.accept().unwrap();
    assert_eq!(peer, probe.local_addr().unwrap());
}

#[test]
fn host_fails_when_the_candidate_range_is_occupied() {
    let _guard = port_test_guard();
    for _ in 0..32 {
        let first = tcp_conflict();
        let port = first.local_addr().unwrap().port();
        if port.checked_add(omsi_net::PORT_RANGE).is_none() {
            continue;
        }
        let mut occupied = vec![first];
        for offset in 1..omsi_net::PORT_RANGE {
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", port + offset)) {
                occupied.push(listener);
            } else {
                break;
            }
        }
        if occupied.len() == usize::from(omsi_net::PORT_RANGE) {
            assert!(
                host(port, true).is_err(),
                "do not announce a partially usable session"
            );
            // The full candidate range is reserved by our TCP listeners.
            // A UDP rebind here would race with unrelated parallel tests
            // (and services on the CI runner), even though this host never
            // acquired the initial TCP port. Transport cleanup is covered
            // by host_releases_udp_when_tcp_cannot_be_reserved.
            return;
        }
    }
    panic!("could not reserve a test range");
}

#[test]
fn highest_port_is_checked_without_wrapping() {
    let _guard = port_test_guard();
    let _occupied = TcpListener::bind(("127.0.0.1", u16::MAX)).ok();
    assert!(host(u16::MAX, true).is_err());
}

#[test]
fn simultaneous_hosts_keep_distinct_reserved_ports() {
    let _guard = port_test_guard();
    let first = host(0, false).unwrap();
    let first_port = first.local_addr().unwrap().port();
    let second = host(first_port, true).unwrap();
    let second_port = second.local_addr().unwrap().port();
    assert_ne!(first_port, second_port);
    assert!(TcpListener::bind(("127.0.0.1", first_port)).is_err());
    assert!(TcpListener::bind(("127.0.0.1", second_port)).is_err());
}

#[test]
fn explicitly_disabled_transfers_keep_udp_only_hosting() {
    let _guard = port_test_guard();
    const CHILD: &str = "PORT_RESERVATION_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let occupied = tcp_conflict();
        let port = occupied.local_addr().unwrap().port();
        let mut session = host(port, false).unwrap();
        assert_eq!(session.local_addr().unwrap().port(), port);
        assert!(session.take_mods_listener().is_none());
        return;
    }
    // Isolate the startup-only flag from the rest of this test process.
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "explicitly_disabled_transfers_keep_udp_only_hosting",
        ])
        .env(CHILD, "1")
        .env("OMSI_NO_LAN_MODS", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn host_rejects_a_udp_loopback_conflict() {
    let _guard = port_test_guard();
    let occupied = udp_conflict("127.0.0.1");
    let port = occupied.local_addr().unwrap().port();
    assert!(
        host(port, false).is_err(),
        "a wildcard UDP bind must not hide another loopback owner"
    );
}

#[test]
fn host_releases_tcp_when_udp_cannot_be_reserved() {
    let _guard = port_test_guard();
    let occupied = udp_conflict("0.0.0.0");
    let port = occupied.local_addr().unwrap().port();
    assert!(host(port, false).is_err());
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
}
