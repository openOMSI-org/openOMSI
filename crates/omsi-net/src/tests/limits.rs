//! What one address or one player may take of a session, and whose a gateway's socket is.

use super::*;
use crate::join_queue::{JOINS_A_MINUTE, LOADING_MOST, MAX_JOINING_PER_SOURCE, RETIRED_NONCES};
use crate::ws::GatewayClient;

fn host() -> LanSession {
    let mut host = LanSession::host(0, "host", world("m"), false).unwrap();
    host.plain = true;
    host
}

fn hello(name: &str, nonce: u64) -> String {
    format!("HELLO|{PROTOCOL}|-|{name}||m|1989-05-30|32400|||{nonce:016x}||||wait-v1")
}

fn say_hello(host: &mut LanSession, from: SocketAddr, name: &str, nonce: u64) {
    let text = hello(name, nonce);
    host.on_hello(&text.split('|').collect::<Vec<_>>(), from);
}

fn at(ip: [u8; 4], port: u16) -> SocketAddr {
    SocketAddr::from((ip, port))
}

fn id_of(host: &LanSession, nonce: u64) -> Option<u32> {
    let mut peers = host.peers.iter();
    peers.find(|(_, p)| p.nonce == Some(nonce)).map(|x| *x.0)
}

#[test]
fn one_address_leaves_loading_slots_to_the_others() {
    let mut host = host();
    let school = |n: u16| at([203, 0, 113, 5], 1000 + n);
    for n in 0..20 {
        say_hello(&mut host, school(n), "pupil", n as u64);
    }
    assert_eq!(host.peer_count(), MAX_JOINING_PER_SOURCE);
    for n in 0..2 {
        say_hello(&mut host, at([198, 51, 100, n], 1), "else", 100 + n as u64);
        assert!(id_of(&host, 100 + n as u64).is_some(), "past the queue");
    }
    // each that is in the world lets the next of the same address in, in turn
    for n in 0..14 {
        host.peers
            .get_mut(&id_of(&host, n).unwrap())
            .unwrap()
            .has_pose = true;
        say_hello(&mut host, school(19), "pupil", 19);
        say_hello(&mut host, school(6 + n as u16), "pupil", 6 + n);
        assert!(id_of(&host, 6 + n).is_some(), "{n}");
    }
    assert_eq!(host.peer_count(), 22);
}

#[test]
fn players_behind_the_gateway_are_told_apart_by_their_own_address() {
    let mut host = host();
    let socket = |n: u16| at([127, 0, 0, 1], 52000 + n);
    let _known: Vec<_> = (0..8)
        .map(|n| GatewayClient::register(socket(n), [198, 51, 100, n as u8].into()))
        .collect();
    for n in 0..8 {
        say_hello(&mut host, socket(n), "p", n as u64);
    }
    assert_eq!(host.peer_count(), MAX_JOINING);
    // the waiting line too: 40 addresses behind one gateway all find a place in it
    let _more: Vec<_> = (100..140)
        .map(|n| GatewayClient::register(socket(n), [203, 0, 113, n as u8].into()))
        .collect();
    for n in 100..140 {
        say_hello(&mut host, socket(n), "p", n as u64);
    }
    assert_eq!(host.waiting_joins.len(), 40);
}

#[test]
fn a_player_without_a_vehicle_gives_the_loading_slot_back_in_time() {
    let mut host = host();
    for n in 0..MAX_JOINING as u16 {
        say_hello(&mut host, at([127, 0, 0, 1], 53000 + n), "p", n as u64);
    }
    for p in host.peers.values_mut() {
        p.joined = Instant::now() - LOADING_MOST - Duration::from_secs(1);
    }
    say_hello(&mut host, at([127, 0, 0, 1], 53100), "next", 99);
    assert!(id_of(&host, 99).is_some());
    assert_eq!(host.peer_count(), MAX_JOINING + 1, "nobody is sent away");
}

#[test]
fn one_address_brings_so_many_players_a_minute_and_then_waits() {
    let mut host = host();
    let mut gone = Vec::new();
    let from = |n: u64| at([203, 0, 113, 5], 1000 + n as u16);
    for n in 0..200 {
        say_hello(&mut host, from(n), "p", n);
        if let Some(id) = id_of(&host, n) {
            let bye = format!("BYE|{id}");
            host.on_bye(&["BYE", &id.to_string()], from(n), &bye, &mut gone);
        }
    }
    assert_eq!(gone.len(), JOINS_A_MINUTE as usize);
    say_hello(&mut host, at([203, 0, 113, 6], 1), "else", 999);
    assert!(id_of(&host, 999).is_some(), "another address");
    host.joins.0 = Instant::now() - Duration::from_secs(61);
    say_hello(&mut host, from(0), "p", 1000);
    assert!(id_of(&host, 1000).is_some(), "the next minute");
}

#[test]
fn a_game_restarted_on_its_socket_again_and_again_leaves_few_nonces() {
    let mut host = host();
    let from = at([203, 0, 113, 5], 1000);
    say_hello(&mut host, from, "p", 1);
    let id = id_of(&host, 1).unwrap();
    for nonce in 2..1000 {
        host.joins.1.clear();
        host.peers.get_mut(&id).unwrap().hellos = Bucket::new(MESSAGE_RATE.1);
        say_hello(&mut host, from, "p", nonce);
    }
    assert_eq!(host.peers[&id].nonce, Some(999));
    assert_eq!(host.retired_nonces.len(), RETIRED_NONCES);
    say_hello(&mut host, from, "p", 998);
    assert_eq!(host.peers[&id].nonce, Some(999), "a late hello");
}

#[test]
fn hellos_past_the_message_rate_do_not_keep_a_player() {
    let mut host = host();
    let from = at([203, 0, 113, 5], 1000);
    for _ in 0..100 {
        say_hello(&mut host, from, "p", 1);
    }
    let long_ago = Instant::now() - Duration::from_secs(10);
    let p = host.peers.values_mut().next().unwrap();
    p.last_seen = long_ago;
    say_hello(&mut host, from, "p", 1);
    assert_eq!(host.peers.values().next().unwrap().last_seen, long_ago);
}

#[test]
fn a_gateways_socket_given_to_another_player_is_not_the_first_ones() {
    let mut host = host();
    let socket = raw();
    let from = socket.local_addr().unwrap();
    let knock = |s: &UdpSocket, host: &mut LanSession, name: &str, nonce: u64| {
        s.send_to(hello(name, nonce).as_bytes(), to_client(host))
            .unwrap();
        pump(&mut [&mut *host], &[pose(0.0)], 40, |s| {
            id_of(s[0], nonce).is_some()
        });
        id_of(host, nonce).expect("let in")
    };
    let first = {
        let _known = GatewayClient::register(from, [198, 51, 100, 1].into());
        knock(&socket, &mut host, "first", 0xA)
    };
    let conn = host.peers[&first].conn;
    let _known = GatewayClient::register(from, [198, 51, 100, 2].into());
    let second = knock(&socket, &mut host, "second", 0xB);
    assert_ne!(second, first);
    assert_eq!(host.peer_count(), 1);
    // the first comes back from a new socket with its number, as a new connection
    let back = raw();
    let _back = GatewayClient::register(back.local_addr().unwrap(), [198, 51, 100, 1].into());
    assert_eq!(knock(&back, &mut host, "first", 0xA), first);
    assert_ne!(host.peers[&first].conn, conn);
}

#[test]
fn new_keys_from_a_gateways_socket_count_from_the_next_hello() {
    let mut host = host();
    let from = at([127, 0, 0, 1], 54001);
    say_hello(&mut host, from, "p", 1);
    let id = id_of(&host, 1).unwrap();
    let heard = |host: &mut LanSession| {
        host.checked_peer(id, from, MESSAGE_RATE, PeerTraffic::Message)
            .is_some()
    };
    host.on_new_keys(from);
    assert!(heard(&mut host), "its own socket");
    let _known = GatewayClient::register(from, [198, 51, 100, 1].into());
    host.on_new_keys(from);
    assert!(!heard(&mut host));
    say_hello(&mut host, from, "p", 1);
    assert!(heard(&mut host));
    assert_eq!(id_of(&host, 1), Some(id));
}

#[test]
fn a_player_whose_hello_was_lost_after_new_keys_is_asked_again() {
    let mut host = host();
    let socket = raw();
    socket.set_nonblocking(true).unwrap();
    let from = socket.local_addr().unwrap();
    let _known = GatewayClient::register(from, [198, 51, 100, 1].into());
    say_hello(&mut host, from, "p", 1);
    let id = id_of(&host, 1).unwrap();
    let asked = || {
        std::thread::sleep(Duration::from_millis(20));
        let mut buf = [0; 2048];
        let mut n = 0;
        while let Ok((len, _)) = socket.recv_from(&mut buf) {
            n += usize::from(buf[..len].starts_with(b"CHALLENGE|"));
        }
        n
    };
    let heard = |host: &mut LanSession| {
        host.checked_peer(id, from, MESSAGE_RATE, PeerTraffic::Message)
            .is_some()
    };
    host.on_new_keys(from);
    assert_eq!(asked(), 1, "the one that is lost");
    assert!(!heard(&mut host));
    assert_eq!(asked(), 0, "not for each datagram");
    let peer = host.peers.get_mut(&id).unwrap();
    peer.unproven = Some(Instant::now() - Duration::from_secs(1));
    assert!(!heard(&mut host) && !heard(&mut host));
    assert_eq!(asked(), 1);
    say_hello(&mut host, from, "p", 1);
    assert!(heard(&mut host));
}

#[test]
fn players_past_the_end_of_the_line_wait_too() {
    let mut host = host();
    let school = |n: u16| at([127, 0, 0, 1], 41000 + n);
    let _known: Vec<_> = (0..60)
        .map(|n| GatewayClient::register(school(n), [203, 0, 113, 5].into()))
        .collect();
    let last = raw();
    last.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let from = last.local_addr().unwrap();
    let _last = GatewayClient::register(from, [203, 0, 113, 5].into());
    for n in 0..60 {
        say_hello(&mut host, school(n), "pupil", n as u64);
    }
    say_hello(&mut host, from, "last", 99);
    let mut buf = [0; 2048];
    let len = last.recv_from(&mut buf).unwrap().0;
    assert!(buf[..len].starts_with(b"WAIT|"));
    assert_eq!(host.peers.len(), MAX_JOINING_PER_SOURCE);
    assert_eq!(host.waiting_joins.len(), 32);
}

#[test]
fn a_ban_holds_the_address_of_a_player_whose_connection_has_just_ended() {
    let mut host = host();
    let from = at([127, 0, 0, 1], 54101);
    let known = GatewayClient::register(from, [198, 51, 100, 9].into());
    say_hello(&mut host, from, "p", 1);
    drop(known);
    host.kick(id_of(&host, 1).unwrap(), "rude", true);
    assert_eq!(host.banned[0].ip, Some([198, 51, 100, 9].into()));
    let again = at([127, 0, 0, 1], 54102);
    let _known = GatewayClient::register(again, [198, 51, 100, 9].into());
    say_hello(&mut host, again, "p", 2);
    assert_eq!(host.peer_count(), 0);
}

#[test]
fn a_search_is_answered_and_a_stream_of_them_only_so_often() {
    let mut s = secure::Secure::new();
    let from = |n: u8| at([192, 168, 1, n], 4000);
    let answered = |s: &mut secure::Secure, n| (0..100).filter(|_| s.may_be_found(from(n))).count();
    assert_eq!(answered(&mut s, 1), 20);
    assert_eq!(answered(&mut s, 2), 20, "another game");
    let all: usize = (3..60).map(|n| answered(&mut s, n)).sum();
    assert_eq!(all, 160);
}

#[test]
fn a_players_name_does_not_begin_as_the_hosts_own_lines() {
    let named = admission::player_name;
    for name in ["Anna", "*Star*", "Adminja", "Private Bus", "Żółw 12", "*"] {
        assert_eq!(named(name), name);
    }
    assert_eq!(named("* the host sent you away"), "the host sent you away");
    assert_eq!(named("* * x"), "x");
    for name in [
        "Admin (private)",
        "* admin  (PRIVATE)",
        "Admin (private): go",
    ] {
        assert_eq!(named(name), "");
    }
    let speaker = |id, name: &str| admission::speaker(id, name.into());
    assert_eq!(speaker(1, "Admin (private)"), "Admin (private)");
    assert_eq!(speaker(7, "Admin (private)"), "player 7");
    assert_eq!(speaker(7, "Anna"), "Anna");
    let mut host = host();
    let from = at([203, 0, 113, 5], 1000);
    say_hello(&mut host, from, "Admin (private)", 1);
    let id = id_of(&host, 1).unwrap();
    assert_eq!(host.peers[&id].pose.name, "Driver");
    let mut info = pose(1.0);
    info.id = id;
    for (sent, shown) in [("Anna", "Anna"), ("Admin (private)", "Anna")] {
        info.name = sent.into();
        host.on_info(&info.encode_info().split('|').collect::<Vec<_>>(), from);
        assert_eq!(host.peers[&id].pose.name, shown);
    }
}

#[test]
fn what_a_player_sent_for_the_hosts_bus_goes_when_they_leave() {
    let mut host = host();
    let from = at([203, 0, 113, 5], 1000);
    say_hello(&mut host, from, "p", 1);
    let id = id_of(&host, 1).unwrap();
    let waiting = vars::VarsIn {
        id,
        ..Default::default()
    };
    host.vars_in.push(waiting.clone(), 1);
    host.cars_in.push(waiting, 1);
    let bye = format!("BYE|{id}");
    let mut gone = Vec::new();
    host.on_bye(&["BYE", &id.to_string()], from, &bye, &mut gone);
    assert!(host.take_vars().is_empty() && host.take_car_vars().is_empty());
}
