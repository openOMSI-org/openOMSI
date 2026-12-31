use super::*;
use clap::Parser;

/// A client in line for the room, and the code of the session it is in.
fn heir() -> (App, omsi_net::SessionCode) {
    let mut app = crate::assemble_app(Args::parse_from(["openomsi"]), Default::default());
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
