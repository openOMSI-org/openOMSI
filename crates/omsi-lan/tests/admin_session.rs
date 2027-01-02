//! The administration over a real session (UDP on this machine): a server as the dedicated
//! one runs it, players who join it, an admin and a moderator who prove their passwords the
//! way the game does, and what reaches whom.

mod common;
use common::*;
use omsi_admin::{Actor, Op, Origin, Role, Status, Target};
use omsi_net::LanSession;
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

/// The order's case: search `pichau`, pick the right connection, send it away - nobody else,
/// and the admin hears what became of it.
#[test]
fn an_admin_finds_and_sends_away_the_player_picked_and_nobody_else() {
    let port = 28760;
    let mut s = Server::new(port);
    let mut admin = Player::join(&mut s, port, "Chefe");
    let mut pichau = Player::join(&mut s, port, "Pichau");
    let mut fan = Player::join(&mut s, port, "pichau_fan");
    let mut other = Player::join(&mut s, port, "Joao");
    assert_eq!(
        login(
            &mut s,
            &mut admin,
            &mut [&mut pichau, &mut fan, &mut other],
            "admin secret"
        ),
        "admin-ok admin"
    );
    // the search: both names that hold it, the exact one first, nobody else
    admin.heard.clear();
    admin.lan.command(1, "admin-list PICHAU");
    assert!(until(
        &mut s,
        &mut [&mut admin, &mut pichau, &mut fan, &mut other],
        |_, ps| ps[0].heard.iter().any(|h| h.starts_with("admin-end"))
    ));
    let found = listed(&admin);
    assert_eq!(
        found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        vec!["Pichau", "pichau_fan"]
    );
    let target = found[0].clone();
    assert_eq!(target.id, pichau.lan.my_id);
    // sent away by number and connection, with a reason
    admin.heard.clear();
    admin.lan.command(
        1,
        &format!("admin kick {}#{} spam no chat", target.id, target.conn),
    );
    assert!(until(
        &mut s,
        &mut [&mut admin, &mut pichau, &mut fan, &mut other],
        |_, ps| !results(ps[0]).is_empty() && ps[1].lan.turned_away.is_some()
    ));
    assert_eq!(pichau.lan.turned_away.as_deref(), Some("spam no chat"));
    let r = results(&admin);
    assert_eq!(r[0].0, Status::Applied, "{r:?}");
    assert!(r[0].1.contains("Pichau (#"), "{r:?}");
    // nobody else
    for _ in 0..20 {
        fan.step();
        other.step();
        s.step();
    }
    assert!(fan.lan.connected && fan.lan.turned_away.is_none());
    assert!(other.lan.connected && other.lan.turned_away.is_none());
    assert!(s.lan.peers().any(|p| p.pose.name == "pichau_fan"));
    assert!(!s.lan.peers().any(|p| p.pose.name == "Pichau"));
    // the audit log says who did what to whom
    let audit = s.hub.audit_since(0, 100);
    assert!(
        audit.iter().any(|e| e.action == "kick"
            && e.result == "applied"
            && e.actor.contains("Chefe")
            && e.target.contains("Pichau")),
        "{audit:?}"
    );
}

/// A choice made before a player left and came back is not them any more; a player who left
/// is not found; a number that is somebody else's connection now is refused.
#[test]
fn an_old_choice_reaches_nobody() {
    let port = 28770;
    let mut s = Server::new(port);
    let mut admin = Player::join(&mut s, port, "Chefe");
    let mut p = Player::join(&mut s, port, "Pichau");
    assert_eq!(
        login(&mut s, &mut admin, &mut [&mut p], "admin secret"),
        "admin-ok admin"
    );
    let (id, conn) = s
        .lan
        .peers()
        .find(|x| x.pose.name == "Pichau")
        .map(|x| (x.pose.id, x.conn))
        .unwrap();
    // gone and back: the same number on a new connection
    p.lan.leave();
    assert!(until(&mut s, &mut [&mut admin], |s, _| !s
        .lan
        .peers()
        .any(|x| x.pose.id == id)));
    assert!(p.lan.reconnect());
    assert!(until(&mut s, &mut [&mut admin, &mut p], |_, ps| ps[1]
        .lan
        .connected));
    let now = s
        .lan
        .peers()
        .find(|x| x.pose.id == id)
        .map(|x| x.conn)
        .unwrap();
    assert_ne!(now, conn);
    admin.heard.clear();
    admin
        .lan
        .command(1, &format!("admin kick {id}#{conn} old choice"));
    assert!(until(&mut s, &mut [&mut admin, &mut p], |_, ps| !results(
        ps[0]
    )
    .is_empty()));
    let r = results(&admin);
    assert_eq!(r[0].0, Status::Rejected, "{r:?}");
    assert!(r[0].1.contains("another connection"), "{r:?}");
    assert!(p.lan.connected && p.lan.turned_away.is_none());
    // a number nobody has
    admin.heard.clear();
    admin.lan.command(1, "admin kick 999#1");
    assert!(until(&mut s, &mut [&mut admin, &mut p], |_, ps| !results(
        ps[0]
    )
    .is_empty()));
    assert_eq!(results(&admin)[0].0, Status::Rejected);
    // the older menu's line (no connection) still works
    admin.heard.clear();
    admin.lan.command(1, &format!("admin kick {id}"));
    assert!(until(&mut s, &mut [&mut admin, &mut p], |_, ps| !results(
        ps[0]
    )
    .is_empty()));
    assert_eq!(results(&admin)[0].0, Status::Applied);
}

/// `line` sent by `who`; the server's answer.
fn ask(
    s: &mut Server,
    who: &mut Player,
    others: &mut [&mut Player],
    line: &str,
) -> (Status, String) {
    who.heard.clear();
    who.lan.command(1, line);
    let mut all: Vec<&mut Player> = vec![who];
    all.extend(others.iter_mut().map(|x| &mut **x));
    assert!(
        until(s, &mut all, |_, ps| !results(ps[0]).is_empty()),
        "{line}"
    );
    results(all[0]).remove(0)
}

/// The role decides on the server, whatever the menu showed: a moderator moderates and leaves
/// the world (and the admins) alone; a player who gave no password is told so; a wrong
/// password gives nothing.
#[test]
fn each_role_does_what_it_may() {
    let port = 28780;
    let mut s = Server::new(port);
    let mut admin = Player::join(&mut s, port, "Chefe");
    let mut moderator = Player::join(&mut s, port, "Mod");
    let mut nobody = Player::join(&mut s, port, "Curioso");
    assert_eq!(
        login(
            &mut s,
            &mut admin,
            &mut [&mut moderator, &mut nobody],
            "admin secret"
        ),
        "admin-ok admin"
    );
    assert_eq!(
        login(
            &mut s,
            &mut moderator,
            &mut [&mut admin, &mut nobody],
            "mod secret"
        ),
        "admin-ok moderator"
    );
    assert_eq!(
        login(
            &mut s,
            &mut nobody,
            &mut [&mut admin, &mut moderator],
            "guess"
        ),
        "admin-no"
    );
    // the world: the admin's alone
    let (st, why) = ask(
        &mut s,
        &mut moderator,
        &mut [&mut admin, &mut nobody],
        "admin clock 30600",
    );
    assert_eq!(st, Status::Rejected);
    assert!(why.contains("moderator"), "{why}");
    assert_eq!(
        ask(
            &mut s,
            &mut moderator,
            &mut [&mut admin, &mut nobody],
            "admin passengers 2"
        )
        .0,
        Status::Rejected
    );
    assert_eq!(
        ask(
            &mut s,
            &mut admin,
            &mut [&mut moderator, &mut nobody],
            "admin passengers 2"
        )
        .0,
        Status::Applied
    );
    // moderation: the moderator's too, but not against an admin
    assert_eq!(
        ask(
            &mut s,
            &mut moderator,
            &mut [&mut admin, &mut nobody],
            "admin say hello"
        )
        .0,
        Status::Applied
    );
    let admin_id = admin.lan.my_id;
    let (st, why) = ask(
        &mut s,
        &mut moderator,
        &mut [&mut admin, &mut nobody],
        &format!("admin kick {admin_id}"),
    );
    assert_eq!(st, Status::Rejected, "{why}");
    assert!(admin.lan.connected);
    // no password given: nothing, and told so
    let (st, why) = ask(
        &mut s,
        &mut nobody,
        &mut [&mut admin, &mut moderator],
        &format!("admin kick {admin_id}"),
    );
    assert_eq!(st, Status::Rejected);
    assert!(why.contains("/admin"), "{why}");
    nobody.heard.clear();
    nobody.lan.command(1, "admin-list");
    let mut all = [&mut nobody, &mut admin, &mut moderator];
    until(&mut s, &mut all, |_, ps| {
        ps[0].heard.iter().any(|h| h.starts_with("admin-"))
    });
    assert!(listed(&nobody).is_empty());
    // a command that is not one, and a text with markup and separators: one value, no command
    let (st, _) = ask(
        &mut s,
        &mut admin,
        &mut [&mut moderator, &mut nobody],
        "admin dance",
    );
    assert_eq!(st, Status::Rejected);
    let (st, _) = ask(
        &mut s,
        &mut admin,
        &mut [&mut moderator, &mut nobody],
        "admin say <b>hi</b>; kick 2 | kick 3",
    );
    assert_eq!(st, Status::Applied);
    assert!(moderator.lan.connected && nobody.lan.connected);
    // logging out ends the rights at once
    let (st, _) = ask(
        &mut s,
        &mut moderator,
        &mut [&mut admin, &mut nobody],
        "admin-logout",
    );
    assert_eq!(st, Status::Applied);
    let (st, why) = ask(
        &mut s,
        &mut moderator,
        &mut [&mut admin, &mut nobody],
        "admin say still here?",
    );
    assert_eq!(st, Status::Rejected, "{why}");
}

/// A duty from the web panel reaches the game of the player picked, as the game reads it; one
/// that would be cut on its way is refused, and the game's answer is in the request's record.
#[test]
fn a_dispatchers_duty_reaches_the_player_picked() {
    let port = 28785;
    let mut s = Server::new(port);
    let mut driver = Player::join(&mut s, port, "Driver");
    let mut other = Player::join(&mut s, port, "Other");
    let id = driver.lan.my_id;
    let conn = s.lan.peers().find(|p| p.pose.id == id).unwrap().conn;
    let target = Target { id, conn };
    let mut ask = |line: &str| {
        let desk = Actor {
            label: "web#1".into(),
            role: Role::Dispatcher,
            origin: Origin::Web,
        };
        let duty = Op::Duty {
            target,
            line: line.into(),
            tour: "ZOB 1".into(),
            trip: 2,
            stop: 7,
        };
        let record = s.hub.submit(desk, duty).unwrap().id;
        until(&mut s, &mut [&mut driver, &mut other], |s, ps| {
            let status = s.hub.record(record).unwrap().status;
            status == Status::Rejected || (status == Status::Pending && !ps[0].heard.is_empty())
        });
        s.hub.record(record).unwrap()
    };
    let refused = ask("99");
    let long = ask(&"x".repeat(150));
    assert_eq!(long.status, Status::Rejected, "{}", long.message);
    let taken = ask("12");
    assert!(until(&mut s, &mut [&mut driver, &mut other], |_, ps| {
        ps[0].heard.len() == 2
    }));
    assert_eq!(driver.heard, ["duty 99 ZOB%201 2 7", "duty 12 ZOB%201 2 7"]);
    assert!(other.heard.is_empty());
    // another player's word counts for nothing; the driver's settles each request in order
    let status = |s: &Server, id: u64| s.hub.record(id).unwrap().status;
    other.lan.command(1, "duty-no not mine");
    for _ in 0..20 {
        other.step();
        s.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(status(&s, refused.id), Status::Pending);
    driver.lan.command(1, "duty-no unknown tour or trip");
    assert!(until(&mut s, &mut [&mut driver, &mut other], |s, _| {
        status(s, refused.id) == Status::Rejected
    }));
    let why = s.hub.record(refused.id).unwrap().message;
    assert!(why.ends_with("unknown tour or trip"), "{why}");
    assert_eq!(status(&s, taken.id), Status::Pending);
    driver.lan.command(1, "duty-ok 12 ZOB%201 2 7");
    assert!(until(&mut s, &mut [&mut driver, &mut other], |s, _| {
        status(s, taken.id) == Status::Applied
    }));
    let audit = s.hub.audit_since(0, 100);
    assert!(
        audit
            .iter()
            .any(|e| e.action == "duty" && e.result == "rejected" && e.actor.contains("Driver")),
        "{audit:?}"
    );
    assert!(audit.iter().all(|e| !e.detail.contains("not mine")));
}

/// A player who moves their own bus over and over is noted once, and still moved each time; an
/// admin's moves are all noted.
#[test]
fn a_players_moves_are_noted_once_and_an_admins_each() {
    let port = 28768;
    omsi_lan::admin::allow_player_teleport(true);
    let mut s = Server::new(port);
    let mut player = Player::join(&mut s, port, "Ann");
    let move_on = |s: &mut Server, player: &mut Player| {
        player.heard.clear();
        for n in 0..5 {
            player.lan.command(1, &format!("tp-request {n} 2 3 90"));
        }
        assert!(until(s, &mut [player], |_, ps| {
            let moved = ps[0].heard.iter().filter(|h| h.starts_with("teleport "));
            moved.count() == 5
        }));
        let all = s.hub.audit_since(0, 100);
        all.iter().filter(|e| e.action == "self-teleport").count()
    };
    assert_eq!(move_on(&mut s, &mut player), 1);
    assert_eq!(move_on(&mut s, &mut player), 1);
    login(&mut s, &mut player, &mut [], "admin secret");
    assert_eq!(move_on(&mut s, &mut player), 6);
    omsi_lan::admin::allow_player_teleport(false);
}

/// What comes to `front` from any game goes on to the server from `back`, and its answers to
/// the game heard last: two games one after the other, seen by the server at one address.
fn carry(front: &UdpSocket, back: &UdpSocket, server: SocketAddr, game: &mut Option<SocketAddr>) {
    let mut buf = [0u8; 2048];
    while let Ok((n, from)) = front.recv_from(&mut buf) {
        *game = Some(from);
        back.send_to(&buf[..n], server).unwrap();
    }
    while let Ok((n, _)) = back.recv_from(&mut buf) {
        front.send_to(&buf[..n], game.unwrap()).unwrap();
    }
}

/// The rights end with the connection that gave the password: another game at the same address
/// has the number, not the role.
#[test]
fn another_game_at_an_admins_address_is_no_admin() {
    let mut s = Server::new(28795);
    let server = SocketAddr::from(([127, 0, 0, 1], 28795));
    let [front, back] = [(); 2].map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
    front.set_nonblocking(true).unwrap();
    back.set_nonblocking(true).unwrap();
    let at = front.local_addr().unwrap().to_string();
    let mut game = None;
    let mut steps = |s: &mut Server, p: &mut Player, done: &dyn Fn(&Player) -> bool| {
        for _ in 0..500 {
            p.step();
            carry(&front, &back, server, &mut game);
            s.step();
            std::thread::sleep(Duration::from_millis(5));
            carry(&front, &back, server, &mut game);
            if done(p) {
                return;
            }
        }
        panic!("{:?}", p.heard);
    };
    let join = |name: &str| Player {
        lan: LanSession::join(&at, name, world(), Duration::from_secs(5)).unwrap(),
        heard: Vec::new(),
    };
    let heard = |what: &'static str| move |p: &Player| p.heard.iter().any(|h| h.starts_with(what));
    let mut admin = join("Admin");
    steps(&mut s, &mut admin, &|p| p.lan.connected);
    admin.lan.command(1, "auth?");
    steps(&mut s, &mut admin, &heard("admin-challenge "));
    let challenge = admin.heard.pop().unwrap();
    let challenge = challenge.strip_prefix("admin-challenge ").unwrap();
    let proof = omsi_lan::admin::answer(challenge, "admin secret").unwrap();
    admin.lan.command(1, &format!("auth {proof}"));
    steps(&mut s, &mut admin, &heard("admin-ok"));
    let id = admin.lan.my_id;
    assert!(s.adm.admins.contains_key(&id));
    // (the first one is not ticked again: its line was cut, without a goodbye)
    let mut other = join("Other");
    steps(&mut s, &mut other, &|p| p.lan.connected);
    steps(&mut s, &mut other, &|_| true);
    assert_eq!(other.lan.my_id, id);
    assert!(!s.adm.admins.contains_key(&id));
}
