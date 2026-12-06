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
        ..Default::default()
    };
    (serve_with_accept(listener, key, &source, accept), address)
}

#[test]
fn dropping_room_server_releases_its_listening_port() {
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

/// Loopback protocol regression: a valid secure session must reject a selected
/// bus outside the dedicated server's fleet. Ordinary LIST remains available,
/// but the client's selected path must not silently substitute it for LISTBUS.
#[test]
fn selected_bus_request_is_rejected_without_an_authorized_fleet() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    let source = ModSource {
        root: std::env::temp_dir().join("openomsi-no-test-content"),
        map: String::new(),
        bus: None,
        weather: None,
        ..Default::default()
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

#[test]
fn disabled_host_sharing_keeps_map_identity_but_offers_no_content() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let key = Arc::new(omsi_net::hostkey::HostKey::generate().unwrap());
    let session = key.session();
    let source = ModSource {
        root: std::env::temp_dir().join("openomsi-no-test-content"),
        map: "maps/Test/global.cfg".into(),
        bus: Some("Vehicles/Test/test.bus".into()),
        no_share_maps: true,
        no_share_buses: true,
        ..Default::default()
    };
    let server = serve(listener, key, &source).expect("local test server starts");
    let mut client = open_waiting(address, session, Duration::from_secs(10))
        .expect("client establishes an authenticated channel");
    let manifest = request_mod_manifest(&mut client, "LIST").unwrap();
    assert_eq!(manifest.map, "maps/Test/global.cfg");
    assert!(manifest.bus.is_empty());
    assert!(manifest.entries.is_empty());

    let bus = server_fleet::hex_text("Vehicles/Test/test.bus");
    let error = request_mod_manifest(&mut client, &format!("LISTBUS {bus} -"))
        .expect_err("disabled bus sharing must refuse selected packages");
    assert!(error.contains(failure::says::NO_SUCH_BUS));
    drop(client);
    drop(server);
}
