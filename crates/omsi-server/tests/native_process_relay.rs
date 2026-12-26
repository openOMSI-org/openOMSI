//! Exercise the actual renderer-free executable with two independent LAN
//! clients over UDP. Unlike in-process HostTransport tests, this catches
//! bootstrap, socket lifetime and cross-process protocol regressions.
//! Synthetic fixture only: it does not prove bus-script/gameplay parity.

mod ports;

use omsi_net::{LanSession, Pose, WorldInfo};
use ports::free_port;
use std::fs;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().expect("file parent")).unwrap();
    fs::write(path, content).unwrap();
}

/// The files and folders the server looks for before it starts (a complete original OMSI 2,
/// `omsi_cfg::ORIGINAL_ESSENTIALS`), made empty: the fixture is synthetic content.
fn stub_original(root: &Path) {
    for rel in omsi_cfg::ORIGINAL_ESSENTIALS {
        let path = root.join(rel);
        if rel.contains('.') {
            write(&path, "");
        } else {
            fs::create_dir_all(&path).unwrap();
        }
    }
}

struct FixtureProcess {
    root: PathBuf,
    process: Child,
    web_port: u16,
}

impl Drop for FixtureProcess {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        if std::thread::panicking() {
            let log = fs::read_to_string(self.root.join("headless.log")).unwrap_or_default();
            eprintln!("the server's log:\n{log}");
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn start_fixture(max_players: usize) -> (FixtureProcess, SocketAddr) {
    start_fixture_mode(max_players, false)
}

fn start_fixture_mode(max_players: usize, simulation: bool) -> (FixtureProcess, SocketAddr) {
    start_fixture_with_chrono(max_players, simulation, false)
}

fn start_fixture_with_chrono(
    max_players: usize,
    simulation: bool,
    chrono: bool,
) -> (FixtureProcess, SocketAddr) {
    // (counted: on Windows two tests that start together read the same time off the clock)
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "openomsi-native-udp-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    stub_original(&root);
    let map = root.join("Maps/Fixture");
    write(
        &map.join("global.cfg"),
        "[name]\nHeadless Fixture\n[map]\n0\n0\ntile_0_0.map\n",
    );
    write(
        &map.join("tile_0_0.map"),
        "[version]\n10\n[spline]\n0\nSplines/smoke.sli\n101\n-1\n10\n0\n10\n0\n40\n0\n0\n0\n0\n0\n0\n",
    );
    write(
        &root.join("Splines/smoke.sli"),
        "[length]\n40\n[texture]\nroad.bmp\n[profile]\n0\n[profilepnt]\n-1.5\n0\n0\n1\n[profilepnt]\n1.5\n0\n1\n1\n[path]\n0\n0\n0\n3\n0\n",
    );
    if chrono {
        write(
            &map.join("Chrono/NextDay/Chrono.cfg"),
            "[startdate]\n19890531\n",
        );
    }
    let port = free_port();
    let web_port = free_port();
    let cfg = root.join("server-test.cfg");
    let passengers = u8::from(simulation);
    let time = if chrono { "23:59" } else { "09:00" };
    let time_speed = if chrono { 12 } else { 1 };
    write(
        &cfg,
        &format!(
            "name = Native UDP Test\nmap = Maps/Fixture/global.cfg\ndate = 1989-05-30\ntime = {time}\ntime_speed = {time_speed}\ntraffic = 0\ntimetable = 0\npassengers = {passengers}\nport = {port}\nweb_port = {web_port}\nmax_players = {max_players}\ntunnel = 0\npublic_server = 0\npublic_address = off\nreal_time = 0\nmetar_sync = 0\naccept_uploads = 0\nshare_maps = 0\nparked_buses = 0\nvoice = 0\nadmin_web = off\n"
        ),
    );
    let process = spawn_fixture(&root, simulation);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    (
        FixtureProcess {
            root,
            process,
            web_port,
        },
        addr,
    )
}

fn spawn_fixture(root: &Path, simulation: bool) -> Child {
    Command::new(env!("CARGO_BIN_EXE_openomsi-server"))
        .arg(root)
        .arg(root.join("server-test.cfg"))
        .arg(if simulation {
            "--experimental-simulation"
        } else {
            "--experimental-free-roam"
        })
        .arg("--ticks")
        .arg("1800")
        .env("OMSI_NO_BRIDGE", "1")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            fs::File::create(root.join("headless.log")).expect("fixture log"),
        ))
        .spawn()
        .expect("start actual native headless server")
}

fn driver(name: &str, x: f64) -> Pose {
    Pose {
        name: name.into(),
        bus: format!("Vehicles/{name}.bus"),
        flags: omsi_net::FLAG_VEHICLE,
        x,
        y: 10.0,
        ..Default::default()
    }
}

#[test]
fn chrono_midnight_rebuild_keeps_two_connected_clients_and_manifest() {
    let (mut server, addr) = start_fixture_with_chrono(2, true, true);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 23.0 * 3600.0 + 59.0 * 60.0,
        ..Default::default()
    };
    let mut alpha = LanSession::join_addr(vec![addr], None, "alpha", world.clone()).unwrap();
    let mut beta = LanSession::join_addr(vec![addr], None, "beta", world.clone()).unwrap();
    let pa = driver("alpha", 101.0);
    let pb = driver("beta", 202.0);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut joined_before = false;
    let mut migrated = false;
    let mut relayed_after = false;

    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native host exited during Chrono midnight: {status}");
        }
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if alpha.connected && beta.connected && !migrated {
            joined_before = true;
        }
        let log = fs::read_to_string(server.root.join("headless.log")).unwrap_or_default();
        if log.contains("native Chrono: installed date 19890531") {
            migrated = true;
        }
        if migrated
            && alpha.connected
            && beta.connected
            && alpha.peers().any(|p| p.has_info && p.pose.name == "beta")
            && beta.peers().any(|p| p.has_info && p.pose.name == "alpha")
        {
            relayed_after = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        joined_before,
        "the two clients must connect before midnight"
    );
    assert!(
        migrated,
        "Chrono.cfg transition must rebuild CPU map on May 31"
    );
    assert!(
        relayed_after,
        "connected clients must still exchange poses after the Chrono swap"
    );

    let mut installed_map = world.map;
    let report = omsi_lan::mods::fetch_selected(
        &server.root,
        &mut installed_map,
        addr,
        alpha.session,
        None,
        None,
        &mut |_, _, _| {},
    )
    .expect("authenticated mod manifest must survive automatic Chrono");
    assert_eq!(report.fetched, 0);
    assert_eq!(report.bytes, 0);
    alpha.leave();
    beta.leave();
}

#[test]
fn udp_and_websocket_clients_automatically_reconnect_after_a_full_process_restart() {
    let (mut server, addr) = start_fixture_mode(2, true);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut alpha = LanSession::join_addr(vec![addr], None, "alpha", world.clone()).unwrap();
    let ws_url = format!("ws://127.0.0.1:{}/ws", server.web_port);
    let deadline = Instant::now() + Duration::from_secs(5);
    let bridge = loop {
        match omsi_net::ws::WsClient::connect(&ws_url) {
            Ok(bridge) => break bridge,
            Err(error) => {
                assert!(
                    Instant::now() < deadline,
                    "starting headless gateway: {error}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };
    let mut beta = LanSession::join_addr(vec![bridge.local], None, "beta", world).unwrap();
    let pa = driver("alpha", 101.0);
    let pb = driver("beta", 202.0);
    let mut session = 0;
    let mut reconnects = 0;
    for generation in 0..=1 {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            assert!(
                Instant::now() < deadline,
                "players did not establish generation {generation}"
            );
            assert!(
                server.process.try_wait().unwrap().is_none(),
                "headless host exited"
            );
            alpha.tick(0.05, &pa);
            beta.tick(0.05, &pb);
            let current = bridge.reconnects();
            if current != reconnects {
                reconnects = current;
                beta.rehello();
            }
            if alpha.connected
                && beta.connected
                && alpha.session == beta.session
                && alpha.session != session
                && alpha.peers().any(|p| p.has_pose && p.pose.name == "beta")
                && beta.peers().any(|p| p.has_pose && p.pose.name == "alpha")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(reconnects == 0, generation == 0);
        session = alpha.session;
        if generation == 0 {
            server
                .process
                .stdin
                .as_mut()
                .unwrap()
                .write_all(b"stop\n")
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                alpha.tick(0.05, &pa);
                beta.tick(0.05, &pb);
                if let Some(status) = server.process.try_wait().unwrap() {
                    assert!(status.success(), "native server failed to stop: {status}");
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "native server did not handle stop"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            server.process = spawn_fixture(&server.root, true);
        }
    }
}

#[test]
fn native_restart_rebuilds_the_cpu_world_without_disconnecting_lan_clients() {
    let (mut server, addr) = start_fixture_mode(2, true);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut alpha = LanSession::join_addr(vec![addr], None, "alpha", world.clone()).unwrap();
    let mut beta = LanSession::join_addr(vec![addr], None, "beta", world.clone()).unwrap();
    let pa = driver("alpha", 101.0);
    let pb = driver("beta", 202.0);
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut joined = false;
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native host stopped before initial join: {status}");
        }
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if alpha.connected && beta.connected {
            joined = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(joined, "both clients must join before restarting");
    let path = server.root.join("server-test.cfg");
    let current = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        current.replace("passengers = 1", "passengers = 0\nai_max_humans = 2000"),
    )
    .unwrap();
    server
        .process
        .stdin
        .as_mut()
        .expect("local console pipe")
        .write_all(b"/restart\n")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut restarted = false;
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native host exited during in-session restart: {status}");
        }
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if fs::read_to_string(server.root.join("headless.log"))
            .unwrap_or_default()
            .contains("/restart completed")
        {
            restarted = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        restarted,
        "console restart was not consumed by the CPU tick"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut relayed = false;
    while Instant::now() < deadline {
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if alpha.connected
            && beta.connected
            && alpha.peers().any(|p| p.has_info && p.pose.name == "beta")
            && beta.peers().any(|p| p.has_info && p.pose.name == "alpha")
        {
            relayed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        relayed,
        "restart must preserve joined clients and pose relay"
    );
    let mut installed_map = world.map;
    let report = omsi_lan::mods::fetch_selected(
        &server.root,
        &mut installed_map,
        addr,
        alpha.session,
        None,
        None,
        &mut |_, _, _| {},
    )
    .expect("authenticated TCP manifest must survive CPU restart");
    assert_eq!(report.fetched, 0);
    assert_eq!(report.bytes, 0);
    alpha.leave();
    beta.leave();
}

/// Through the server's own loop: nothing in it may take a game's command away unread.
#[test]
fn a_dedicated_server_receives_what_a_game_sends() {
    let (mut server, addr) = start_fixture_mode(2, true);
    let mut game = LanSession::join_addr(vec![addr], None, "alpha", WorldInfo::default()).unwrap();
    let started = Instant::now();
    let mut asked = 0;
    let mut answer = None;
    while answer.is_none() && started.elapsed() < Duration::from_secs(20) {
        assert!(server.process.try_wait().unwrap().is_none());
        game.tick(0.05, &Pose::default());
        // (once a second: a datagram may be lost)
        if game.connected && started.elapsed().as_secs() >= asked {
            game.command(1, "speed-limit?");
            asked = started.elapsed().as_secs() + 1;
        }
        let heard = game.take_commands().into_iter().map(|(_, text)| text);
        answer = heard.into_iter().find(|t| t.starts_with("speed-limit "));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(game.connected, "the game never got in");
    assert_eq!(answer.as_deref(), Some("speed-limit 0"));
}

#[test]
fn native_binary_relays_two_clients_without_a_host_vehicle() {
    let (mut server, addr) = start_fixture(2);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut alpha = LanSession::join_addr(vec![addr], None, "alpha", world.clone()).unwrap();
    let mut beta = LanSession::join_addr(vec![addr], None, "beta", world.clone()).unwrap();
    let pa = driver("alpha", 101.0);
    let pb = driver("beta", 202.0);
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut relayed = false;
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native server exited before relay handshake: {status}");
        }
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if alpha.connected
            && beta.connected
            && alpha
                .peers()
                .any(|p| p.has_info && p.has_pose && p.pose.name == "beta")
            && beta
                .peers()
                .any(|p| p.has_info && p.has_pose && p.pose.name == "alpha")
        {
            relayed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        relayed,
        "two LAN sessions did not exchange real poses via the separate native process"
    );
    // The graphical join also uses an authenticated TCP manifest AFTER
    // WELCOME, even with local map and vehicle files. UDP-only relay tests
    // could pass while real games blocked forever on this missing service.
    let mut installed_map = world.map.clone();
    let report = omsi_lan::mods::fetch_selected(
        &server.root,
        &mut installed_map,
        addr,
        alpha.session,
        None,
        None,
        &mut |_, _, _| {},
    )
    .expect("native host must answer an authenticated empty mod manifest");
    assert_eq!(
        report.fetched, 0,
        "test server must not share private files"
    );
    assert_eq!(report.bytes, 0);
    assert_eq!(installed_map, world.map);
    // The dedicated process never publishes a player-controlled bus of its
    // own; each client should see only the other connected driver.
    assert_eq!(
        alpha.peers().filter(|p| p.has_info && p.has_pose).count(),
        1
    );
    assert_eq!(beta.peers().filter(|p| p.has_info && p.has_pose).count(), 1);
    // A departed client must free the configured slot in the actual binary,
    // and no stale vehicle may survive into the next driver's session.
    beta.leave();
    drop(beta);
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut cleared = false;
    while Instant::now() < deadline {
        alpha.tick(0.05, &pa);
        if !alpha.peers().any(|p| p.pose.name == "beta") {
            cleared = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(cleared, "native process retained a departed driver");
    let mut charlie = LanSession::join_addr(vec![addr], None, "charlie", world).unwrap();
    let pc = driver("charlie", 303.0);
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut replaced = false;
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native server exited before reconnect: {status}");
        }
        alpha.tick(0.05, &pa);
        charlie.tick(0.05, &pc);
        if charlie.connected
            && alpha
                .peers()
                .any(|p| p.has_info && p.has_pose && p.pose.name == "charlie")
            && charlie
                .peers()
                .any(|p| p.has_info && p.has_pose && p.pose.name == "alpha")
        {
            replaced = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        replaced,
        "native process did not reuse the released player slot"
    );
    assert!(!alpha.peers().any(|p| p.pose.name == "beta"));
    alpha.leave();
    charlie.leave();
}

#[test]
fn native_binary_relays_three_drivers_and_updated_vehicle_state() {
    let (mut server, addr) = start_fixture(3);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut alpha = LanSession::join_addr(vec![addr], None, "alpha", world.clone()).unwrap();
    let mut beta = LanSession::join_addr(vec![addr], None, "beta", world.clone()).unwrap();

    let mut pa = driver("alpha", 101.0);
    pa.paint = "Test blue".into();
    pa.line = "76".into();
    pa.destination = "Grundorf".into();
    pa.doors = vec![1.0, 0.0];
    let pb = driver("beta", 202.0);
    let pc = driver("charlie", 303.0);

    let sees = |client: &LanSession, name: &str, x: f64| {
        client.peers().any(|peer| {
            peer.has_info
                && peer.has_pose
                && peer.pose.name == name
                && (peer.pose.x - x).abs() < 0.5
        })
    };

    // Connect the first two drivers before a late third client joins. This
    // covers the snapshot path used when players join an ongoing session.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut pair_ready = false;
    while Instant::now() < deadline {
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if alpha.connected
            && beta.connected
            && sees(&alpha, "beta", 202.0)
            && sees(&beta, "alpha", 101.0)
        {
            pair_ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        pair_ready,
        "native host did not connect the first two drivers"
    );
    let mut charlie = LanSession::join_addr(vec![addr], None, "charlie", world).unwrap();

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut exchanged = false;
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native server exited before three-client exchange: {status}");
        }
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        charlie.tick(0.05, &pc);
        if alpha.connected
            && beta.connected
            && charlie.connected
            && sees(&alpha, "beta", 202.0)
            && sees(&alpha, "charlie", 303.0)
            && sees(&beta, "alpha", 101.0)
            && sees(&beta, "charlie", 303.0)
            && sees(&charlie, "alpha", 101.0)
            && sees(&charlie, "beta", 202.0)
        {
            exchanged = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        exchanged,
        "three independent clients must see both remote drivers through the native executable"
    );
    for client in [&alpha, &beta, &charlie] {
        assert_eq!(
            client.peers().filter(|p| p.has_info && p.has_pose).count(),
            2,
            "the dedicated host must not inject a phantom fourth vehicle"
        );
    }

    // Changing a driven bus is more than a static handshake: test both the
    // high-frequency pose/door state and the slower INFO metadata path.
    pa.x = 151.0;
    pa.doors = vec![0.0, 1.0];
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut updated = false;
    while Instant::now() < deadline {
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        charlie.tick(0.05, &pc);
        let has_updated_bus = |client: &LanSession| {
            client.peers().any(|peer| {
                peer.has_info
                    && peer.has_pose
                    && peer.pose.name == "alpha"
                    && peer.pose.paint == "Test blue"
                    && peer.pose.line == "76"
                    && peer.pose.destination == "Grundorf"
                    && (peer.pose.x - 151.0).abs() < 0.5
                    && peer.pose.doors.len() == 2
                    && peer.pose.doors[1] > 0.9
            })
        };
        if has_updated_bus(&beta) && has_updated_bus(&charlie) {
            updated = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        updated,
        "native host must relay live movement, door state, paint and destination to both observers"
    );

    alpha.leave();
    beta.leave();
    charlie.leave();
}

#[test]
fn simulated_native_host_relays_client_owned_passengers_end_to_end() {
    use omsi_net::world::{self, Activity, Desc, PersonPlace, PersonState, WorldFrame};

    let (mut server, addr) = start_fixture_mode(2, true);
    let info = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut alpha = LanSession::join_addr(vec![addr], None, "alpha", info.clone()).unwrap();
    let mut beta = LanSession::join_addr(vec![addr], None, "beta", info).unwrap();
    let pa = driver("alpha", 10.0);
    let pb = driver("beta", 12.0);
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("experimental server exited before clients joined: {status}");
        }
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if alpha.connected && beta.connected {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        alpha.connected && beta.connected,
        "two clients must join simulation mode"
    );

    let person = PersonState {
        id: 7,
        activity: Activity::Walk,
        place: PersonPlace::Foot {
            x: 11.0,
            y: 10.0,
            z: 0.0,
            heading: 0.0,
            speed: 1.0,
            waiting: None,
        },
    };
    // (what tells people of one figure apart goes on to the others too)
    let wheelchair = omsi_net::world::Look {
        carries: 10,
        clothes: 0,
    };
    let mut relayed_id = None;
    let mut described = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut n = 0;
    while Instant::now() < deadline {
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        if n % 10 == 0 {
            alpha.send_desc_up(&Desc::Person {
                id: person.id,
                file: "Humans/Example.hum".into(),
                look: Some(wheelchair),
            });
        }
        alpha.send_world_up(&WorldFrame {
            people: vec![person],
            ..Default::default()
        });
        for desc in beta.take_descs() {
            let Desc::Person { id, file, look } = desc;
            if id >= 0xC0_0000 && file == "Humans/Example.hum" && look == Some(wheelchair) {
                described = true;
            }
        }
        for (_, frame) in beta.take_world() {
            if let Some(state) = frame.people.into_iter().find(|p| p.id >= 0xC0_0000) {
                assert_eq!(state.activity, Activity::Walk);
                assert!(state.id <= world::MAX_ID);
                relayed_id = Some(state.id);
            }
        }
        if relayed_id.is_some() && described {
            break;
        }
        n += 1;
        std::thread::sleep(Duration::from_millis(10));
    }
    let id = relayed_id.expect("another client must receive relayed rider through the executable");
    assert!(described, "receiver must also get the model description");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut removed = false;
    while Instant::now() < deadline {
        alpha.tick(0.05, &pa);
        beta.tick(0.05, &pb);
        alpha.send_world_up(&WorldFrame {
            gone: vec![(true, person.id)],
            ..Default::default()
        });
        for (_, frame) in beta.take_world() {
            if frame.gone.contains(&(true, id)) {
                removed = true;
                break;
            }
        }
        if removed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        removed,
        "removing a client-owned rider must reach the other client"
    );
    alpha.leave();
    beta.leave();
}

/// The measure before the relay changes: what the dedicated server sends and receives with
/// 2, 4, 8 and 16 drivers who move, near one another and far apart (`cargo test -p
/// omsi-server --test native_process_relay -- --ignored --nocapture relay_traffic`). The
/// server's own counts come from its log (OMSI_NET_STATS), the clients' from their sessions.
#[test]
#[ignore = "a measurement: prints the relay's traffic, takes about a minute"]
fn relay_traffic_by_player_count() {
    for spread in [50.0, 5_000.0] {
        for players in [2usize, 4, 8, 16] {
            let (mut server, addr) = start_fixture(players);
            let world = WorldInfo {
                map: "Maps/Fixture/global.cfg".into(),
                date: "1989-05-30".into(),
                time: 9.0 * 3600.0,
                ..Default::default()
            };
            let mut clients: Vec<(LanSession, Pose)> = (0..players)
                .map(|i| {
                    let name = format!("p{i}");
                    let session =
                        LanSession::join_addr(vec![addr], None, &name, world.clone()).unwrap();
                    (session, driver(&name, i as f64 * spread))
                })
                .collect();
            // everyone in and seeing everyone else
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                for (s, p) in clients.iter_mut() {
                    s.tick(0.05, p);
                }
                let all = clients.iter().all(|(s, _)| {
                    s.connected
                        && s.peers().filter(|p| p.has_info && p.has_pose).count() + 1 >= players
                });
                if all {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            for (s, _) in &clients {
                let _ = s.take_traffic_stats();
            }
            // ten seconds of driving at 10 m/s, 20 frames a second
            let start = Instant::now();
            let mut frame = Instant::now();
            while start.elapsed() < Duration::from_secs(10) {
                if let Some(status) = server.process.try_wait().unwrap() {
                    panic!("native server exited during the measure: {status}");
                }
                let dt = frame.elapsed().as_secs_f32();
                frame = Instant::now();
                for (s, p) in clients.iter_mut() {
                    p.x += 10.0 * dt as f64;
                    s.tick(dt, p);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let elapsed = start.elapsed();
            let mut down = 0u64;
            let mut up = 0u64;
            for (s, _) in &clients {
                let t = s.take_traffic_stats();
                down += omsi_net::traffic_stats::TrafficStats::total(&t.received).bytes;
                up += omsi_net::traffic_stats::TrafficStats::total(&t.sent).bytes;
            }
            let secs = elapsed.as_secs_f64();
            println!(
                "relay {players:2} players {spread:5.0} m apart: each client sends {:.1} KB/s and receives {:.1} KB/s; the server sends {:.1} KB/s in all",
                up as f64 / players as f64 / secs / 1000.0,
                down as f64 / players as f64 / secs / 1000.0,
                down as f64 / secs / 1000.0,
            );
            let log = fs::read_to_string(server.root.join("headless.log")).unwrap_or_default();
            if let Some(line) = log.lines().filter(|l| l.contains("LAN traffic")).last() {
                println!(
                    "  server: {}",
                    line.split("LAN traffic, ").nth(1).unwrap_or(line)
                );
            }
            for (s, _) in clients.iter_mut() {
                s.leave();
            }
        }
    }
}

/// The relay by interest (`omsi_net::interest`) on the real server: a driver 5 km away gets
/// the other two's states a few times a second, the two side by side get each other's at the
/// rate they come - and everyone still sees everyone.
#[test]
fn a_far_driver_gets_fewer_states_and_still_sees_everyone() {
    let (mut server, addr) = start_fixture(3);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut clients: Vec<(LanSession, Pose)> = [("near1", 0.0), ("near2", 30.0), ("far", 5_000.0)]
        .into_iter()
        .map(|(name, x)| {
            let s = LanSession::join_addr(vec![addr], None, name, world.clone()).unwrap();
            (s, driver(name, x))
        })
        .collect();
    let everyone = |clients: &[(LanSession, Pose)]| {
        clients.iter().all(|(s, _)| {
            s.connected && s.peers().filter(|p| p.has_info && p.has_pose).count() == 2
        })
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline && !everyone(&clients) {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native server exited: {status}");
        }
        for (s, p) in clients.iter_mut() {
            s.tick(0.05, p);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(everyone(&clients), "all three must see the other two");
    let before: Vec<u64> = clients.iter().map(|(s, _)| s.states_in()).collect();
    let start = Instant::now();
    let mut frame = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        let dt = frame.elapsed().as_secs_f32();
        frame = Instant::now();
        for (s, p) in clients.iter_mut() {
            p.x += 5.0 * dt as f64;
            s.tick(dt, p);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let near = clients[0].0.states_in() - before[0];
    let far = clients[2].0.states_in() - before[2];
    assert!(
        near > 40,
        "the near driver gets the states of the other two ({near})"
    );
    assert!(
        (far as f64) < near as f64 * 0.6,
        "the far driver gets fewer: far {far}, near {near}"
    );
    assert!(everyone(&clients), "and still sees both");
    for (s, _) in clients.iter_mut() {
        s.leave();
    }
}

/// Batches (`omsi_net::interest::BATCH_V1`) only for the games that ask for them: a game that
/// does not (an older version, or OMSI_NO_STATE_BATCH) gets every state on its own and never
/// a batch, the others get theirs packed - and all eight see all the others move.
#[test]
fn batches_go_only_to_the_games_that_ask_and_everyone_keeps_moving() {
    let players = 8;
    let (mut server, addr) = start_fixture(players);
    let world = WorldInfo {
        map: "Maps/Fixture/global.cfg".into(),
        date: "1989-05-30".into(),
        time: 9.0 * 3600.0,
        ..Default::default()
    };
    let mut clients: Vec<(LanSession, Pose)> = (0..players)
        .map(|i| {
            let name = format!("p{i}");
            let mut s = LanSession::join_addr(vec![addr], None, &name, world.clone()).unwrap();
            // the first plays an older game
            s.set_reads_batches(i != 0);
            (s, driver(&name, i as f64 * 20.0))
        })
        .collect();
    let everyone = |clients: &[(LanSession, Pose)]| {
        clients.iter().all(|(s, _)| {
            s.connected && s.peers().filter(|p| p.has_info && p.has_pose).count() == players - 1
        })
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline && !everyone(&clients) {
        if let Some(status) = server.process.try_wait().unwrap() {
            panic!("native server exited: {status}");
        }
        for (s, p) in clients.iter_mut() {
            s.tick(0.05, p);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(everyone(&clients), "all eight must see the other seven");
    let before: Vec<u64> = clients.iter().map(|(s, _)| s.states_in()).collect();
    for (s, _) in &clients {
        let _ = s.take_traffic_stats();
    }
    let start = Instant::now();
    let mut frame = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        let dt = frame.elapsed().as_secs_f32();
        frame = Instant::now();
        for (s, p) in clients.iter_mut() {
            p.x += 5.0 * dt as f64;
            s.tick(dt, p);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let batches = |s: &LanSession| {
        s.take_traffic_stats()
            .received
            .iter()
            .filter(|(k, _)| k.name() == "state-batch")
            .map(|(_, c)| c.packets)
            .sum::<u64>()
    };
    assert_eq!(
        batches(&clients[0].0),
        0,
        "the older game never gets a batch"
    );
    let packed: u64 = clients[1..].iter().map(|(s, _)| batches(s)).sum();
    assert!(packed > 0, "the others get batches");
    for (i, (s, _)) in clients.iter().enumerate() {
        let got = s.states_in() - before[i];
        // seven players at up to 20 states a second for 4 s: well over a hundred each
        assert!(got > 100, "player {i} took only {got} states");
    }
    assert!(everyone(&clients), "and still sees everyone");
    for (s, _) in clients.iter_mut() {
        s.leave();
    }
}
