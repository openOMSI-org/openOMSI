use super::*;

fn at(port: u16) -> SocketAddr {
    SocketAddr::from(([198, 51, 100, 7], port))
}

fn agree(c: &mut Secure, h: &mut Secure, key: &HostKey) {
    let ask = c.ask(at(1)).unwrap();
    let parts: Vec<&str> = ask.split('|').collect();
    let answer = h.on_keys(&parts, ask.len(), at(2), key).unwrap();
    assert!(answer.len() <= ask.len(), "no amplifier");
    let parts: Vec<&str> = answer.split('|').collect();
    assert!(c.on_keyed(&parts, at(1), Some(key.session())));
}

fn pair() -> (Secure, Secure, HostKey) {
    let (mut c, mut h) = (Secure::new(), Secure::new());
    let key = HostKey::generate().unwrap();
    agree(&mut c, &mut h, &key);
    (c, h, key)
}

#[test]
fn both_ways_and_nothing_readable() {
    let (mut c, mut h, _) = pair();
    assert!(h.seal(b"early", at(2)).is_none(), "not before the client");
    let d = c.seal(b"HELLO|a secret name", at(1)).unwrap();
    assert_eq!(d.len(), 19 + OVERHEAD);
    assert!(!d.windows(6).any(|w| w == b"secret"));
    assert_eq!(h.open(&d, at(2)).unwrap(), b"HELLO|a secret name");
    let d = h.seal(b"WELCOME", at(2)).unwrap();
    assert_eq!(c.open(&d, at(1)).unwrap(), b"WELCOME");
}

#[test]
fn changed_repeated_and_foreign_datagrams_are_dropped() {
    let (mut c, mut h, _) = pair();
    let d = c.seal(b"state", at(1)).unwrap();
    for i in 0..d.len() {
        let mut bad = d.clone();
        bad[i] ^= 1;
        assert!(h.open(&bad, at(2)).is_none(), "byte {i}");
    }
    assert!(h.open(&d[..8], at(2)).is_none());
    assert!(h.open(&d, at(3)).is_none(), "another address");
    assert!(h.open(&d, at(2)).is_some());
    assert!(h.open(&d, at(2)).is_none(), "a repeat");
    let own = h.seal(b"x", at(2)).unwrap();
    assert!(h.open(&own, at(2)).is_none(), "sent back to its sender");
}

#[test]
fn late_datagrams_pass_once() {
    let (mut c, mut h, _) = pair();
    let all: Vec<_> = (0..3000).map(|_| c.seal(b"s", at(1)).unwrap()).collect();
    for i in (0..900).rev() {
        assert!(h.open(&all[i], at(2)).is_some(), "{i}");
    }
    for d in &all[..900] {
        assert!(h.open(d, at(2)).is_none());
    }
    assert!(h.open(&all[2999], at(2)).is_some());
    assert!(h.open(&all[2100], at(2)).is_some());
    assert!(h.open(&all[2100], at(2)).is_none());
    assert!(h.open(&all[1500], at(2)).is_none(), "too old");
}

#[test]
fn another_host_cannot_stand_in() {
    let (real, false_one) = (HostKey::generate().unwrap(), HostKey::generate().unwrap());
    let (mut c, mut h) = (Secure::new(), Secure::new());
    let ask = c.ask(at(1)).unwrap();
    let parts: Vec<&str> = ask.split('|').collect();
    let answer = h.on_keys(&parts, ask.len(), at(2), &false_one).unwrap();
    let mut parts: Vec<&str> = answer.split('|').collect();
    assert!(!c.on_keyed(&parts, at(1), Some(real.session())));
    let public = hex(real.public());
    parts[4] = &public;
    assert!(!c.on_keyed(&parts, at(1), Some(real.session())));
    assert!(c.seal(b"x", at(1)).is_none());
}

#[test]
fn a_forged_ask_does_not_cut_a_player_off() {
    let (mut c, mut h, key) = pair();
    let d = c.seal(b"a", at(1)).unwrap();
    assert!(h.open(&d, at(2)).is_some());
    let ask = Secure::new().ask(at(1)).unwrap();
    let parts: Vec<&str> = ask.split('|').collect();
    assert!(h.on_keys(&parts, ask.len(), at(2), &key).is_some());
    let d = c.seal(b"b", at(1)).unwrap();
    assert_eq!(h.open(&d, at(2)).unwrap(), b"b");
    let d = h.seal(b"c", at(2)).unwrap();
    assert_eq!(c.open(&d, at(1)).unwrap(), b"c");
    agree(&mut c, &mut h, &key);
    let d = c.seal(b"d", at(1)).unwrap();
    assert_eq!(h.open(&d, at(2)).unwrap(), b"d", "new keys take over");
}

#[test]
fn asks_are_limited_and_not_too_short() {
    let key = HostKey::generate().unwrap();
    let mut h = Secure::new();
    let mut answered = 0;
    for _ in 0..50 {
        let ask = Secure::new().ask(at(1)).unwrap();
        let parts: Vec<&str> = ask.split('|').collect();
        assert!(h.on_keys(&parts, ASK_LEN - 1, at(2), &key).is_none());
        answered += h.on_keys(&parts, ask.len(), at(2), &key).is_some() as u32;
    }
    assert!(answered < 50 && answered >= AGREEMENTS_PER_SOURCE);
}

#[test]
fn a_flood_of_old_hellos_leaves_room_for_the_others() {
    let mut h = Secure::new();
    let from = |i: u32| SocketAddr::from((std::net::Ipv4Addr::from(0xC633_6400 + i), 1));
    let answered = (0..1000).filter(|_| h.may_refuse(from(1))).count() as u32;
    assert!((1..=2 * REFUSALS_PER_SOURCE).contains(&answered));
    assert!(h.may_refuse(from(2)), "another address");
    let answered = (0..1000).filter(|i| h.may_refuse(from(3 + i))).count() as u32;
    assert!((1..=2 * REFUSALS).contains(&answered), "{answered}");
    h.refused.0 = Instant::now() - Duration::from_secs(2);
    assert!(h.may_refuse(from(1)), "again in the next second");
}
