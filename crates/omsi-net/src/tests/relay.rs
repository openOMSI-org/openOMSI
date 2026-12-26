//! What the host passes on between the players (`bundle`).

use super::*;

/// Everything `s` has been sent.
pub(super) fn drain(s: &UdpSocket) -> Vec<Vec<u8>> {
    let mut buf = [0u8; 1500];
    std::iter::from_fn(|| s.recv_from(&mut buf).ok().map(|(n, _)| buf[..n].to_vec())).collect()
}

/// The datagrams `s` was sent, those of a bundle one by one.
pub(super) fn heard(s: &UdpSocket) -> Vec<Vec<u8>> {
    drain(s)
        .into_iter()
        .flat_map(|d| match d[0] {
            bundle::MAGIC => bundle::datagrams(&d).map(<[u8]>::to_vec).collect(),
            _ => vec![d],
        })
        .collect()
}

/// A socket joins `host` by hand, as a game that reads bundles: its id, and the secret its
/// variables are bound to.
pub(super) fn join(s: &UdpSocket, host: &mut LanSession, nonce: u64) -> (u32, [u8; 16]) {
    join_reading(s, host, nonce, bundle::BUNDLE_V1)
}

fn join_reading(s: &UdpSocket, host: &mut LanSession, nonce: u64, reads: &str) -> (u32, [u8; 16]) {
    let hello = format!("HELLO|{PROTOCOL}|-|p||m|1989-05-30|32400|||{nonce:016x}|||||{reads}");
    let mut buf = [0u8; 1500];
    for _ in 0..40 {
        s.send_to(hello.as_bytes(), to_client(host)).unwrap();
        host.tick(0.02, &Pose::default());
        while let Ok((n, _)) = s.recv_from(&mut buf) {
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let parts: Vec<&str> = text.split('|').collect();
            if parts[0] == "WELCOME" {
                let secret = admission::parse_secret(field(&parts, 11)).expect("a secret");
                return (parts[2].parse().unwrap(), secret);
            }
        }
    }
    panic!("not welcomed");
}

pub(super) fn state(id: u32, x: f64, seq: u16) -> Vec<u8> {
    let mut p = pose(x);
    p.id = id;
    wire::encode_state(&p, PROTOCOL as u8, seq)
}

#[test]
fn what_players_send_within_a_step_reaches_the_others_in_one_datagram_and_in_order() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    host.plain = true;
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, host.local_addr().unwrap().port()));
    let (a, b, c) = (raw(), raw(), raw());
    let [ia, ib, _] = [(&a, 1), (&b, 2), (&c, 3)].map(|(s, nonce)| join(s, &mut host, nonce).0);
    let none = Pose::default();
    host.tick(0.001, &none);
    drain(&b);
    drain(&c);

    let (of_a, of_b, bye) = (state(ia, 10.0, 1), state(ib, 20.0, 1), format!("BYE|{ia}"));
    a.send_to(&of_a, at).unwrap();
    b.send_to(&of_b, at).unwrap();
    a.send_to(bye.as_bytes(), at).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    host.tick(0.001, &none);
    let to_c = drain(&c);
    let bundle = to_c
        .iter()
        .find(|d| d[0] == bundle::MAGIC)
        .expect("a bundle");
    assert_eq!(
        bundle::datagrams(bundle).collect::<Vec<_>>(),
        [&of_a[..], &of_b[..], bye.as_bytes()],
        "all of it, the goodbye after the state of who left"
    );
    assert!(!to_c.contains(&of_a) && !to_c.contains(&of_b));
    let to_b = drain(&b);
    let bundle = to_b
        .iter()
        .find(|d| d[0] == bundle::MAGIC)
        .expect("a bundle");
    assert_eq!(
        bundle::datagrams(bundle).collect::<Vec<_>>(),
        [&of_a[..], bye.as_bytes()],
        "not what it sent itself"
    );

    // one datagram alone goes as it always did
    let of_b = state(ib, 21.0, 2);
    b.send_to(&of_b, at).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    host.tick(0.001, &none);
    let to_c = drain(&c);
    assert!(to_c.contains(&of_b), "{to_c:?}");
    assert!(to_c.iter().all(|d| d[0] != bundle::MAGIC));
}

#[test]
fn a_game_that_does_not_ask_for_bundles_gets_each_datagram_on_its_own() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    host.plain = true;
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, host.local_addr().unwrap().port()));
    let (a, b, old) = (raw(), raw(), raw());
    let [ia, ib] = [(&a, 1), (&b, 2)].map(|(s, nonce)| join(s, &mut host, nonce).0);
    join_reading(&old, &mut host, 3, "-");
    let none = Pose::default();
    host.tick(0.001, &none);
    drain(&old);
    let (of_a, of_b) = (state(ia, 10.0, 1), state(ib, 20.0, 1));
    a.send_to(&of_a, at).unwrap();
    b.send_to(&of_b, at).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    host.tick(0.001, &none);
    let got = drain(&old);
    assert!(got.contains(&of_a) && got.contains(&of_b), "{got:?}");
    assert!(got.iter().all(|d| d[0] != bundle::MAGIC));
}

#[test]
fn a_client_takes_a_bundle_apart_and_only_its_hosts() {
    let host = raw();
    let mut c = LanSession::join(
        &host.local_addr().unwrap().port().to_string(),
        "c",
        world("m"),
        Duration::from_secs(1),
    )
    .unwrap();
    c.plain = true;
    let mut buf = [0u8; 1500];
    let none = Pose::default();
    for _ in 0..40 {
        c.tick(1.0, &none);
        if host.recv_from(&mut buf).is_ok() {
            break;
        }
    }
    host.send_to(welcome_msg(5).as_bytes(), to_client(&c))
        .unwrap();
    std::thread::sleep(Duration::from_millis(20));
    c.tick(0.001, &none);
    assert!(c.connected);

    let mut bundle = Vec::new();
    for d in [state_of(7, 70.0), state_of(8, 80.0)] {
        assert!(bundle::push(&mut bundle, &[&d]));
    }
    raw().send_to(&bundle, to_client(&c)).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    c.tick(0.001, &none);
    assert_eq!(c.peer_count(), 0, "a stranger's bundle");
    host.send_to(&bundle, to_client(&c)).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    c.tick(0.001, &none);
    let mut seen: Vec<i64> = c.peers().map(|p| p.pose.x.round() as i64).collect();
    seen.sort_unstable();
    assert_eq!(seen, [70, 80]);
}

#[cfg(unix)]
#[test]
fn a_host_waiting_for_its_step_passes_on_and_tells_who_left_at_the_next() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    host.plain = true;
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, host.local_addr().unwrap().port()));
    let (a, b) = (raw(), raw());
    let [ia, _] = [(&a, 1), (&b, 2)].map(|(s, nonce)| join(s, &mut host, nonce).0);
    let none = Pose::default();
    host.tick(0.001, &none);
    drain(&b);

    let (of_a, bye) = (state(ia, 10.0, 1), format!("BYE|{ia}"));
    a.send_to(&of_a, at).unwrap();
    a.send_to(bye.as_bytes(), at).unwrap();
    let began = Instant::now();
    host.sleep(Duration::from_millis(60));
    let slept = began.elapsed();
    assert!(
        slept >= Duration::from_millis(60) && slept < Duration::from_millis(200),
        "{slept:?}"
    );
    let to_b = drain(&b);
    assert!(
        to_b.iter()
            .any(|d| bundle::datagrams(d).eq([&of_a[..], bye.as_bytes()])),
        "{to_b:?}"
    );
    assert_eq!(host.tick(0.001, &none), [ia]);
    assert!(host.tick(0.001, &none).is_empty());
}

#[test]
fn a_host_passes_on_between_the_parts_of_its_step() {
    let mut host = LanSession::host(0, "host", world("m"), true).unwrap();
    host.plain = true;
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, host.local_addr().unwrap().port()));
    let (a, b) = (raw(), raw());
    let [ia, _] = [(&a, 1), (&b, 2)].map(|(s, nonce)| join(s, &mut host, nonce).0);
    let none = Pose::default();
    host.tick(0.001, &none);
    drain(&b);

    let (of_a, bye) = (state(ia, 10.0, 1), format!("BYE|{ia}"));
    a.send_to(&of_a, at).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    host.pass_on();
    assert!(heard(&b).contains(&of_a));
    a.send_to(bye.as_bytes(), at).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    host.pass_on();
    assert_eq!(host.tick(0.001, &none), [ia], "who left meanwhile");
}
