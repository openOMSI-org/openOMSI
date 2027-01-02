use super::*;
use clap::Parser;

// (boxed as in the game: it is too large to be handed on by value in a test thread's 2 MB)
fn app() -> Box<App> {
    Box::new(crate::assemble_app(
        Args::parse_from(["openomsi"]),
        Default::default(),
    ))
}

/// A client in line for the room, and the code of the session it is in.
fn heir() -> (Box<App>, omsi_net::SessionCode) {
    let mut app = app();
    let host = omsi_net::LanSession::host(0, "host", Default::default(), true).unwrap();
    let code = host.code().unwrap();
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], code.port));
    let mut lan =
        omsi_net::LanSession::join_addr(vec![at], Some(code.session), "client", Default::default())
            .unwrap();
    let heirs = &mut app.net.succession.heirs;
    assert!(heirs.on_command(&mut lan, 1, "heir?", Some(2)));
    assert!(heirs.on_command(&mut lan, 1, "heir-world 25 0 1 1", Some(2)));
    app.net.lan = Some(lan);
    app.args.lan_join = Some(code.encode());
    (app, code)
}

#[test]
fn a_client_in_streamer_mode_does_not_host() {
    let (mut app, code) = heir();
    app.settings.streamer_mode = true;
    app.take_over_room();
    let lan = app.net.lan.as_ref().unwrap();
    assert_eq!((lan.role, lan.session), (Role::Client, code.session));
    assert!(app.args.lan_host.is_none());
}

#[test]
fn a_client_that_was_never_in_line_goes_on_with_what_it_has() {
    let (mut app, code) = heir();
    app.net.succession = Default::default();
    app.settings.streamer_mode = false;
    app.args.traffic = 12;
    app.take_over_room();
    let lan = app.net.lan.as_ref().unwrap();
    assert_eq!(lan.role, Role::Host);
    assert_ne!(lan.session, code.session);
    assert_eq!(app.args.traffic, 12);
}

#[test]
fn a_client_hosts_the_room_with_what_the_host_simulated() {
    let (mut app, code) = heir();
    app.settings.streamer_mode = false;
    app.take_over_room();
    let lan = app.net.lan.as_ref().unwrap();
    assert_eq!(lan.role, Role::Host);
    assert_ne!(lan.session, code.session);
    assert_eq!(app.args.lan_host, lan.local_addr().map(|a| a.port()));
    assert!(app.args.lan_join.is_none());
    assert_eq!(app.args.traffic, 25);
    assert!(app.args.passengers && !app.args.schedule);
}

#[test]
fn the_timetable_buses_on_their_way_go_on_with_the_room() {
    // (a test's own thread has 2 MB of stack, the game's has 8)
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(timetable_buses_go_on)
        .unwrap()
        .join()
        .unwrap();
}

fn timetable_buses_go_on() {
    let (mut app, code) = heir();
    let root = std::env::temp_dir().join(format!("openomsi-heir-{}", code.session));
    let map = root.join("maps/test/global.cfg");
    let write = |path: &std::path::Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(&map, "[name]\nHeir\n");
    let timetable = map.with_file_name("TTData");
    let trip = "[trip]\n\nWest\n5\n[profile]\nNormal\n10\n";
    write(&timetable.join("A.ttp"), trip);
    let tour = "[newtour]\n1\nBuses\n1023\n[addtrip]\nA\n0\n720\n";
    write(&timetable.join("5.ttl"), tour);
    let world = World::open(&root, &map, 20261031).unwrap();
    let mut traffic = traffic::Traffic::new(&root, &world, 0).unwrap();
    let now = 725.0 * 60.0;
    traffic.day_time = now;
    app.session.traffic = Some(traffic);
    app.session.schedule = Some(schedule::Schedule::new(&root, &world, &app.clock));
    let (lan, heirs) = (app.net.lan.as_mut().unwrap(), &mut app.net.succession.heirs);
    assert!(heirs.on_command(lan, 1, "heir-world 25 1 1 1", Some(2)));
    app.settings.streamer_mode = false;
    app.take_over_room();
    let session = &mut app.session;
    let (own, traffic) = (session.schedule.as_mut(), session.traffic.as_mut());
    let (own, traffic) = (own.unwrap(), traffic.unwrap());
    own.tick_due(&world, traffic, now, 2.5);
    assert_eq!(own.next_pending(), Some(0));
    drop((app, world));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_host_that_goes_back_to_the_companys_room_keeps_its_drive() {
    let mut app = app();
    let own = omsi_net::LanSession::host(0, "own", Default::default(), false).unwrap();
    let left = own.session;
    app.net.lan = Some(own);
    app.args.depot = Some("bus-7".into());
    app.session.career.metres = 4200.0;
    app.session.depot_base.began = 9;
    let mut host = omsi_net::LanSession::host(0, "theirs", Default::default(), false).unwrap();
    let _mods = lan::share_mods(&mut app.args.lan_config(), &mut host);
    let theirs = host.session;
    let address = format!("127.0.0.1:{}", host.local_addr().unwrap().port());
    let (stop, done) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        while let Err(TryRecvError::Empty) = done.try_recv() {
            host.tick(0.01, &Default::default());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    });
    let (tx, rx) = std::sync::mpsc::channel();
    app.net.succession.back = Some((left ^ 1, std::sync::mpsc::channel().1));
    app.go_back();
    assert!(
        app.net.succession.back.is_none(),
        "the way out of another room"
    );
    app.net.succession.back = Some((left, rx));
    app.go_back();
    assert_eq!(app.net.lan.as_ref().unwrap().role, Role::Host, "not yet");
    let room = PreparedJoin::connect(&address, "me", Default::default(), &Default::default());
    tx.send(Ok(room.unwrap())).unwrap();
    app.go_back();
    let end = Instant::now() + std::time::Duration::from_secs(5);
    while app.net.lan.as_ref().is_none_or(|l| l.session != theirs) {
        assert!(Instant::now() < end, "no change: {:?}", app.service_msg);
        app.tick_room_switch(0.02);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    drop(stop);
    worker.join().unwrap();
    assert_eq!(app.net.lan.as_ref().unwrap().role, Role::Client);
    assert_eq!(app.args.depot.as_deref(), Some("bus-7"));
    assert_eq!(
        (app.session.career.metres, app.session.depot_base.began),
        (4200.0, 9)
    );
}
