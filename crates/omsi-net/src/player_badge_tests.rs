use super::*;

fn pair() -> Ed25519KeyPair {
    let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(der.as_ref()).unwrap()
}

#[test]
fn official_player_proof_is_bound_to_the_observer_session_name_and_challenge() {
    let member = pair();
    let unrelated = pair();
    let keys = [member.public_key().as_ref().try_into().unwrap()];
    let nonce = [42; 16];
    let msg = challenge_text(&[1; 32], 7, 2, 3, "Isaac", &nonce);
    let sig: [u8; 64] = member.sign(&msg).as_ref().try_into().unwrap();
    assert!(verifies(&keys, &msg, &sig));
    assert!(!verifies(&[], &msg, &sig));
    let other_sig = unrelated.sign(&msg).as_ref().try_into().unwrap();
    assert!(!verifies(&keys, &msg, &other_sig));
    for changed in [
        challenge_text(&[2; 32], 7, 2, 3, "Isaac", &nonce),
        challenge_text(&[1; 32], 8, 2, 3, "Isaac", &nonce),
        challenge_text(&[1; 32], 7, 4, 3, "Isaac", &nonce),
        challenge_text(&[1; 32], 7, 2, 4, "Isaac", &nonce),
        challenge_text(&[1; 32], 7, 2, 3, "Impostor", &nonce),
        challenge_text(&[1; 32], 7, 2, 3, "Isaac", &[43; 16]),
    ] {
        assert!(!verifies(&keys, &changed, &sig));
    }
}

#[test]
fn a_relayed_or_fabricated_welcome_cannot_authorize_another_endpoint() {
    let host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
    let key = host.badges.host_key.as_ref().unwrap();
    let endpoint = SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
    let attacker: SocketAddr = "203.0.113.99:9000".parse().unwrap();
    let secret = [3; 16];
    assert!(host.badge_owns_endpoint(endpoint));
    assert!(!host.badge_owns_endpoint(attacker));
    let session = host.session;
    assert_ne!(key.public(), host.host_key.as_ref().unwrap().public());
    let hidden = welcome_seal(key, 0, 3, 123, &secret, endpoint);
    let (public, sig) = hidden.split_once('|').unwrap();
    assert_eq!(
        welcome_key(0, 3, 123, &secret, endpoint, public, sig)
            .unwrap()
            .as_slice(),
        key.public()
    );
    let seal = welcome_seal(key, session, 3, 123, &secret, endpoint);
    let (public, sig) = seal.split_once('|').unwrap();
    assert!(welcome_key(session, 3, 123, &secret, endpoint, public, sig).is_some());
    assert!(welcome_key(session, 3, 123, &secret, attacker, public, sig).is_none());
    assert!(welcome_key(session, 4, 123, &secret, endpoint, public, sig).is_none());
    assert!(welcome_key(session, 3, 124, &secret, endpoint, public, sig).is_none());
    assert!(welcome_key(session, 3, 123, &[5; 16], endpoint, public, sig).is_none());
    assert!(welcome_key(session, 3, 123, &secret, endpoint, public, "").is_none());
    let other = hostkey::HostKey::generate().unwrap();
    let forged = welcome_seal(&other, session, 3, 123, &secret, attacker);
    let (public, sig) = forged.split_once('|').unwrap();
    let forged_key = welcome_key(session, 3, 123, &secret, attacker, public, sig).unwrap();
    assert_ne!(forged_key.as_slice(), key.public());
    assert!(
        host.badge_host_seal(session, 3, 123, &secret, attacker, endpoint)
            .is_none()
    );
    assert!(
        host.badge_host_seal(session, 3, 123, &secret, endpoint, attacker)
            .is_none()
    );
}

#[test]
fn unsigned_welcome_does_not_turn_an_official_into_a_signing_oracle() {
    let addr: SocketAddr = "127.0.0.1:9999".parse().unwrap();
    let mut official =
        LanSession::join_addr(vec![addr], None, "official", WorldInfo::default()).unwrap();
    official.badges.signer = Some(pair());
    official
        .peers
        .insert(2, Peer::new(None, Pose::placeholder(2, "viewer", "")));
    official.my_id = 3;
    official.session = 7;
    official.connected = true;
    official.rebind_secret = Some([4; 16]);
    official.badge_welcome(&[], addr);
    assert!(official.badge_command(2, &format!("{CHALLENGE}{}", hex(&[8; 16]))));
    assert!(official.badges.responses.is_empty());
    assert!(official.badge_context().is_none());
}

#[test]
fn simultaneous_challenges_are_queued_and_paced() {
    let mut host = LanSession::host(0, "official", WorldInfo::default(), true).unwrap();
    host.badges.signer = Some(pair());
    for id in [2, 3] {
        host.peers
            .insert(id, Peer::new(None, Pose::placeholder(id, "viewer", "")));
        assert!(host.badge_command(id, &format!("{CHALLENGE}{}", hex(&[id as u8; 16]))));
    }
    assert_eq!(host.badges.responses.len(), 2);
    assert!(
        host.badges
            .advertised
            .values()
            .all(|(_, _, challenged)| *challenged)
    );
    host.tick_badges();
    assert_eq!(host.badges.responses.len(), 1);
    host.tick_badges();
    assert_eq!(host.badges.responses.len(), 1);
    host.badges.next_response = Instant::now();
    host.tick_badges();
    assert!(host.badges.responses.is_empty());
}

#[test]
fn verified_badge_works_between_clients_through_a_relay_host() {
    badge_between_clients(false);
}

#[test]
fn verified_badge_works_through_websocket_gateway() {
    badge_between_clients(true);
}

fn badge_between_clients(websocket: bool) {
    let world = WorldInfo::default();
    let mut host = LanSession::host(0, "host", world.clone(), true).unwrap();
    let addr = SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
    let gateway = websocket.then(|| {
        ws::WsGateway::start(
            "127.0.0.1:0".parse().unwrap(),
            addr,
            ws::ServerInfo::default(),
        )
        .unwrap()
    });
    let bridge = || {
        gateway
            .as_ref()
            .map(|gateway| ws::WsClient::connect(&format!("ws://{}/ws", gateway.addr)).unwrap())
    };
    let official_bridge = bridge();
    let viewer_bridge = bridge();
    let mut official = LanSession::join_addr(
        vec![official_bridge.as_ref().map_or(addr, |b| b.local)],
        None,
        "official",
        world.clone(),
    )
    .unwrap();
    let mut viewer = LanSession::join_addr(
        vec![viewer_bridge.as_ref().map_or(addr, |b| b.local)],
        None,
        "viewer",
        world,
    )
    .unwrap();
    let key = pair();
    let public = key.public_key().as_ref().try_into().unwrap();
    host.badges.keys.clear(); // no local credential or badge requests on the host
    host.badges.signer = None;
    official.badges.keys = vec![public];
    official.badges.signer = None;
    viewer.badges.keys = vec![public];
    viewer.badges.signer = None;
    // Both ends have exchanged INFO before announcing a credential.
    for _ in 0..800 {
        host.tick(0.05, &Pose::default());
        official.tick(0.05, &Pose::default());
        viewer.tick(0.05, &Pose::default());
        if official
            .peers()
            .any(|p| p.has_info && p.pose.id == viewer.my_id)
            && viewer
                .peers()
                .any(|p| p.has_info && p.pose.id == official.my_id)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        official
            .peers()
            .any(|p| p.has_info && p.pose.id == viewer.my_id)
    );
    assert!(
        viewer
            .peers()
            .any(|p| p.has_info && p.pose.id == official.my_id)
    );
    official.badges.signer = Some(key);
    for _ in 0..1000 {
        host.tick(0.05, &Pose::default());
        official.tick(0.05, &Pose::default());
        viewer.tick(0.05, &Pose::default());
        if viewer.official_player(official.my_id, "official") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(viewer.official_player(official.my_id, "official"));
    assert!(!viewer.official_player(official.my_id, "impostor"));
    assert!(!viewer.official_player(host.my_id, "host"));
    let id = official.my_id;
    drop(official);
    for _ in 0..200 {
        host.tick(0.05, &Pose::default());
        viewer.tick(0.05, &Pose::default());
        if !viewer.official_player(id, "official") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!viewer.official_player(id, "official"));
}

#[test]
fn public_roster_has_only_unique_valid_keys() {
    let keys = public_keys();
    assert_eq!(
        keys.len(),
        include_str!("official_player_keys.txt")
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .count()
    );
    assert_eq!(
        keys.iter().collect::<std::collections::HashSet<_>>().len(),
        keys.len()
    );
}

#[test]
fn a_welcome_is_signed_only_for_a_game_that_sent_its_nonce() {
    let mut host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
    host.plain = true;
    let port = host.local_addr().unwrap().port();
    let mut fields = |nonce: &str| {
        let s = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        let hello = format!(
            "HELLO|{PROTOCOL}|-|p||m|1989-05-30|32400|||{nonce}|||||badge-v2|127.0.0.1:{port}"
        );
        let mut buf = [0; 1500];
        for _ in 0..50 {
            s.send_to(hello.as_bytes(), ("127.0.0.1", port)).unwrap();
            host.tick(0.02, &Pose::default());
            while let Ok((n, _)) = s.recv_from(&mut buf) {
                if buf[..n].starts_with(b"WELCOME|") {
                    return String::from_utf8_lossy(&buf[..n]).split('|').count();
                }
            }
        }
        panic!("no welcome");
    };
    assert_eq!(fields("0000000000000005"), 15);
    assert_eq!(fields(""), 13);
}
