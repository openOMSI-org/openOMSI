use super::*;

fn hosting() -> (Option<Server>, SocketAddr) {
    hosting_with_accept(TcpListener::accept)
}

fn hosting_with_accept(
    accept: impl FnMut(&TcpListener) -> std::io::Result<(TcpStream, SocketAddr)> + Send + 'static,
) -> (Option<Server>, SocketAddr) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let source = ModSource {
        root: std::env::temp_dir().join("openomsi-no-test-content"),
        map: String::new(),
        bus: None,
        weather: None,
        passed_on: false,
    };
    (serve_with_accept(listener, key, &source, accept), address)
}

#[test]
fn dropping_room_server_releases_its_listening_port() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (server, address) = hosting();
    drop(server);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if TcpListener::bind(address).is_ok() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the old room still serves its TCP port"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn dropping_room_server_disconnects_existing_file_clients() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (server, address) = hosting();
    let mut client = TcpStream::connect(address).unwrap();
    client
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while server
        .as_ref()
        .unwrap()
        .state
        .connections
        .lock()
        .unwrap()
        .is_empty()
    {
        assert!(Instant::now() < deadline, "file client was not accepted");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(server);
    match client.read(&mut [0]) {
        Ok(0) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) => {}
        result => panic!("the old room kept a file connection alive: {result:?}"),
    }
}

#[test]
fn accept_errors_back_off_and_keep_the_room_server_alive() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    use std::io::{Error, ErrorKind};

    let mut errors = [
        Error::from(ErrorKind::ConnectionAborted),
        Error::from(ErrorKind::ConnectionReset),
        Error::from(ErrorKind::Interrupted),
        Error::other("temporary file handle exhaustion"),
    ]
    .into_iter();
    let mut failed_at: Option<Instant> = None;
    let (server, address) = hosting_with_accept(move |listener| {
        if let Some(at) = failed_at.take() {
            assert!(
                at.elapsed() >= Duration::from_millis(20),
                "each failed accept must back off before retrying"
            );
        }
        match errors.next() {
            Some(error) => {
                failed_at = Some(Instant::now());
                Err(error)
            }
            None => listener.accept(),
        }
    });
    let server = server.unwrap();
    let _client = TcpStream::connect(address).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.state.connections.lock().unwrap().is_empty() {
        assert!(
            !server.worker.as_ref().unwrap().is_finished(),
            "the room server stopped after a transient accept error"
        );
        assert!(
            Instant::now() < deadline,
            "the room server did not accept a new client"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn one_address_leaves_the_last_places_to_the_others() {
    let at = |ip: &str, port: usize| SocketAddr::new(ip.parse().unwrap(), port as u16);
    let school = "198.51.100.7";
    let mut open: Vec<SocketAddr> = Vec::new();
    while has_place(open.iter(), at(school, 1000 + open.len())) {
        open.push(at(school, 1000 + open.len()));
    }
    assert_eq!(open.len(), MAX_CONNECTIONS - LAST_PLACES);
    // the others, and the relay's streams, come in until every place is taken
    for n in 0..LAST_PLACES {
        let from = if n % 2 == 0 {
            at("203.0.113.9", 2000 + n)
        } else {
            at("127.0.0.1", 2000 + n)
        };
        assert!(has_place(open.iter(), from), "place {n}");
        open.push(from);
    }
    assert!(!has_place(open.iter(), at("203.0.113.9", 3000)));
    // one IPv6 line is one address, whichever of its own it uses
    let mut open: Vec<_> = (0..MAX_CONNECTIONS - LAST_PLACES)
        .map(|n| at(&format!("2001:db8:1:2::{n:x}"), 1000))
        .collect();
    assert!(!has_place(open.iter(), at("2001:db8:1:2:ffff::1", 1000)));
    assert!(has_place(open.iter(), at("2001:db8:1:3::1", 1000)));
    open.truncate(MAX_CONNECTIONS - LAST_PLACES - 1);
    assert!(has_place(open.iter(), at("2001:db8:1:2:ffff::1", 1000)));
}

#[test]
fn what_is_read_has_to_be_here_by_its_deadline() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut input, time) = Timed::greeting(listener.accept().unwrap().0);
    // a byte now and then keeps no connection open past it
    std::thread::spawn(move || {
        while sender.write_all(b"x").is_ok() {
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    time.within(Duration::from_millis(300));
    let started = Instant::now();
    let mut buf = [0];
    let end = loop {
        match input.read(&mut buf) {
            Ok(_) => assert!(started.elapsed() < Duration::from_secs(5), "never ends"),
            Err(e) => break e,
        }
    };
    assert!(
        matches!(
            end.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ),
        "{end}"
    );
    // the next request has its own time
    time.line();
    assert!(input.read(&mut buf).is_ok());
}

/// Loopback protocol regression: a valid secure session must reject a selected
/// bus outside the dedicated server's fleet. Ordinary LIST remains available,
/// but the client's selected path must not silently substitute it for LISTBUS.
#[test]
fn selected_bus_request_is_rejected_without_an_authorized_fleet() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    let source = ModSource {
        root: std::env::temp_dir().join("openomsi-no-test-content"),
        map: String::new(),
        bus: None,
        weather: None,
        passed_on: false,
    };
    let server = serve_with_accept(listener, key, &source, TcpListener::accept)
        .expect("local test server starts");
    let mut client = open_waiting(address, session, Duration::from_secs(10))
        .expect("client establishes an authenticated channel");
    let bus = server_fleet::hex_text("Vehicles/Unauthorized/test.bus");
    let error = request_mod_manifest(&mut client, &format!("LISTBUS {bus} -"))
        .expect_err("server must not provide a downloadable unauthorized bus");
    assert!(
        error.contains("fleet not configured")
            || error.contains("not in the dedicated server's vehicles list"),
        "unexpected rejection: {error}"
    );
    let ordinary =
        request_mod_manifest(&mut client, "LIST").expect("ordinary map-only LIST still works");
    assert!(
        ordinary.bus.is_empty(),
        "LIST must not smuggle a selected bus"
    );
    drop(client);
    drop(server);
}
