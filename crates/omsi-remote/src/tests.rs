use super::*;
use crate::layouts::{Scope, Store, file_name};
use crate::pairing::{Devices, Pairing};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let d = std::env::temp_dir().join(format!("omsi-remote-{name}-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn layout(theme: &str) -> Value {
    json!({ "v": 1, "theme": theme, "pages": [{ "name": "P", "widgets": [] }] })
}

#[test]
fn commands_are_read_and_odd_names_refused() {
    let c = |v: Value| json::command(&v);
    assert_eq!(
        c(json!({ "t": "act", "name": "door_1", "down": true })),
        Some(Command::Action {
            name: "door_1".into(),
            down: true
        })
    );
    assert_eq!(
        c(json!({ "t": "act", "name": "door 1", "down": true })),
        None
    );
    assert_eq!(
        c(json!({ "t": "act", "name": "x".repeat(65), "down": true })),
        None
    );
    assert_eq!(c(json!({ "t": "act", "name": "horn" })), None);
    assert_eq!(
        c(json!({ "t": "indicator", "value": 3 })),
        Some(Command::Indicator(3))
    );
    assert_eq!(c(json!({ "t": "indicator", "value": 4 })), None);
    assert_eq!(
        c(json!({ "t": "route", "index": 2 })),
        Some(Command::Route(2))
    );
    assert_eq!(c(json!({ "t": "route", "index": -1 })), None);
    assert_eq!(
        c(json!({ "t": "line", "line": " 32E " })),
        Some(Command::Line("32E".into()))
    );
    assert_eq!(c(json!({ "t": "line", "line": "" })), None);
    assert_eq!(
        c(json!({ "t": "game", "name": "view_set_outside" })),
        Some(Command::Game("view_set_outside".into()))
    );
    assert_eq!(c(json!({ "t": "nope" })), None);
    assert_eq!(
        json::drive(&json!({ "s": 0.25, "g": 2.0, "b": -1.0 })),
        Some((0.25, 1.0, 0.0, false))
    );
    assert_eq!(
        json::drive(&json!({ "s": -0.5, "g": 0.0, "b": 0.0, "h": 1 })),
        Some((-0.5, 0.0, 0.0, true))
    );
    assert_eq!(
        json::drive(&json!({ "s": "left", "g": 0.0, "b": 0.0 })),
        None
    );
    assert_eq!(json::drive(&json!({ "s": 0.0, "g": 0.0 })), None);
}

#[test]
fn a_device_gets_only_the_parts_that_changed() {
    let a = json!({ "vehicle": { "motion": { "speedKmh": 10 }, "doors": { "anyOpen": false } }, "env": { "t": 1 }, "paused": false });
    let full: Value = serde_json::from_str(&json::state_delta(None, &a).unwrap()).unwrap();
    assert_eq!(full["full"], true);
    assert_eq!(full["vehicle"]["doors"]["anyOpen"], false);
    assert!(json::state_delta(Some(&a), &a).is_none());
    let mut b = a.clone();
    b["vehicle"]["motion"]["speedKmh"] = json!(12);
    let d: Value = serde_json::from_str(&json::state_delta(Some(&a), &b).unwrap()).unwrap();
    assert_eq!(d["vehicle"]["motion"]["speedKmh"], 12);
    assert!(d["vehicle"].get("doors").is_none());
    assert!(d.get("env").is_none() && d.get("full").is_none());
    let mut c = b.clone();
    c["vehicle"] = Value::Null;
    let d: Value = serde_json::from_str(&json::state_delta(Some(&b), &c).unwrap()).unwrap();
    assert_eq!(
        (d["full"].clone(), d["vehicle"].clone()),
        (json!(true), Value::Null)
    );
}

#[test]
fn vehicle_keys_become_safe_file_names() {
    assert_eq!(
        file_name("MAN_SD202/SD202 Hamburg.bus"),
        "MAN_SD202_SD202_Hamburg.bus.json"
    );
    assert_eq!(file_name("../../etc/passwd"), "_.._etc_passwd.json");
    assert_eq!(file_name("_all"), "vehicle.json");
    assert_eq!(file_name(""), "vehicle.json");
    assert!(!file_name("a/../../b").contains('/'));
}

#[test]
fn the_vehicles_own_layout_beats_the_mods_and_the_common_one() {
    let dir = temp_dir("layouts");
    let folder = dir.join("Vehicles").join("Bus");
    std::fs::create_dir_all(&folder).unwrap();
    let store = Store::new(dir.join("layouts"));
    assert!(store.resolve("Bus/a.bus", &folder).is_none());
    assert!(store.save("Bus/a.bus", Scope::All, &layout("all")));
    assert_eq!(store.resolve("Bus/a.bus", &folder).unwrap().0, Scope::All);
    std::fs::write(folder.join("remote.json"), layout("mod").to_string()).unwrap();
    assert_eq!(store.resolve("Bus/a.bus", &folder).unwrap().0, Scope::Mod);
    assert!(store.save("Bus/a.bus", Scope::Vehicle, &layout("mine")));
    let (scope, l) = store.resolve("Bus/a.bus", &folder).unwrap();
    assert_eq!((scope, l["theme"].as_str()), (Scope::Vehicle, Some("mine")));
    assert_eq!(store.resolve("Bus/b.bus", &folder).unwrap().0, Scope::Mod);
    store.reset("Bus/a.bus", Scope::Vehicle);
    assert_eq!(store.resolve("Bus/a.bus", &folder).unwrap().0, Scope::Mod);
    assert!(!store.save("Bus/a.bus", Scope::Vehicle, &json!({ "v": 2, "pages": [] })));
    assert!(store.save(
        "Bus/a.bus",
        Scope::Vehicle,
        &json!({ "v": 1, "pages": [{ "widgets": [] }], "theme": "x".repeat(300_000) })
    ));
    assert!(
        store
            .resolve("Bus/a.bus", &folder)
            .unwrap()
            .1
            .get("theme")
            .is_none()
    );
}

#[test]
fn a_layout_is_cleaned_before_it_is_kept_or_sent() {
    let bad = json!({
        "v": 1,
        "accent": "url(http://evil/beacon)",
        "pages": [
            {},
            { "name": "A", "grid": { "l": ["x", 1], "p": [99, -3] }, "widgets": [
                { "kind": "button", "pos": { "l": [0, 0, 1, 1e8], "p": ["a"] }, "color": "red; background:url(x)", "lampColor": "#3ddc5c", "dp": 900, "label": "ok", "real": false },
                { "label": "no kind" }
            ] }
        ]
    });
    let c = crate::layouts::clean(&bad).unwrap();
    assert!(c.get("accent").is_none());
    assert_eq!(c["pages"].as_array().unwrap().len(), 1);
    let page = &c["pages"][0];
    assert!(page["grid"].get("l").is_none());
    assert_eq!(page["grid"]["p"], json!([16, 1]));
    let w = &page["widgets"].as_array().unwrap();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0]["pos"]["l"], json!([0, 0, 1, 16]));
    assert!(w[0]["pos"].get("p").is_none());
    assert!(w[0].get("color").is_none() && w[0].get("dp").is_none());
    assert_eq!(w[0]["lampColor"], "#3ddc5c");
    assert_eq!(w[0]["real"], false);
}

#[test]
fn pairing_needs_the_code_and_closes_after_five_wrong_ones() {
    let dir = temp_dir("pairing");
    let path = dir.join("devices.txt");
    let mut d = Devices::load(path.clone());
    assert!(!d.knows("whatever"));
    let (a, b): (std::net::IpAddr, std::net::IpAddr) = (
        "192.168.1.20".parse().unwrap(),
        "192.168.1.30".parse().unwrap(),
    );
    let token = match d.pair("123456", " 123456 ", "iPad", a) {
        Pairing::Paired(t) => t,
        _ => panic!("the right code pairs"),
    };
    assert!(d.knows(&token));
    assert!(Devices::load(path.clone()).knows(&token));
    for _ in 0..5 {
        assert!(matches!(
            d.pair("123456", "000000", "", a),
            Pairing::Wrong { renew: false }
        ));
    }
    assert!(matches!(d.pair("123456", "123456", "", a), Pairing::Locked));
    assert!(matches!(
        d.pair("123456", "123456", "", b),
        Pairing::Paired(_)
    ));
    for k in 0..55 {
        let ip = std::net::IpAddr::from([10, 0, 0, k]);
        assert!(
            matches!(d.pair("123456", "000000", "", ip), Pairing::Wrong { renew } if renew == (k == 24 || k == 54))
        );
    }
    assert!(matches!(
        d.pair("123456", "123456", "", b),
        Pairing::Paired(_)
    ));
    d.forget_all();
    assert!(!Devices::load(path).knows(&token));
}

#[test]
fn codes_have_six_digits() {
    for _ in 0..50 {
        let p = pairing::new_pin();
        assert_eq!(p.len(), 6);
        assert!(p.bytes().all(|c| c.is_ascii_digit()));
    }
}

#[test]
fn the_page_its_files_and_the_icons_are_served() {
    assert_eq!(server::route("/").0, "200 OK");
    assert_eq!(server::route("/?x=1").0, "200 OK");
    assert_eq!(server::route("/app.js").1, "text/javascript; charset=utf-8");
    assert_eq!(server::route("/icons/door_front.svg").1, "image/svg+xml");
    assert_eq!(server::route("/icons/stop_request.svg").0, "200 OK");
    assert_eq!(server::route("/icons/../../Cargo.toml").0, "404 Not Found");
    assert_eq!(server::route("/nothing").0, "404 Not Found");
    let list: Vec<String> = serde_json::from_slice(&server::route("/icons.json").2).unwrap();
    assert!(list.iter().any(|n| n == "door_front"));
}

#[test]
fn every_text_of_the_page_is_listed_for_translation() {
    let page = [
        include_str!("../page/index.html"),
        include_str!("../page/app.js"),
        include_str!("../page/widgets.js"),
        include_str!("../page/editor.js"),
        include_str!("../page/drive.js"),
    ]
    .concat();
    for t in TEXTS {
        assert!(
            page.contains(&format!("\"{t}\"")),
            "{t} is no longer on the page"
        );
    }
}

struct Client(tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>);

impl Client {
    fn open(port: u16) -> Client {
        let (ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/ws")).unwrap();
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_ref() {
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        }
        Client(ws)
    }

    fn send(&mut self, v: Value) {
        self.0
            .send(tungstenite::Message::Text(v.to_string().into()))
            .unwrap();
    }

    fn next(&mut self, t: &str) -> Value {
        loop {
            if let tungstenite::Message::Text(m) = self.0.read().unwrap() {
                let v: Value = serde_json::from_str(&m).unwrap();
                if v["t"] == t {
                    return v;
                }
            }
        }
    }
}

fn wait_for(remote: &Remote, n: usize) -> Vec<Command> {
    let since = Instant::now();
    let mut got = Vec::new();
    while got.len() < n && since.elapsed() < Duration::from_secs(5) {
        got.extend(remote.take_commands());
        std::thread::sleep(Duration::from_millis(10));
    }
    got
}

#[test]
fn a_device_pairs_drives_and_lets_go_of_what_it_held() {
    let dir = temp_dir("session");
    let mut remote = Remote::start(0, dir.clone()).unwrap();
    remote.set_texts("fr", &[("Doors", "Portes".into()), ("Horn", "Horn".into())]);
    remote.set_vehicle(Some(Vehicle {
        key: "Bus/a.bus".into(),
        name: "Bus A".into(),
        folder: dir.join("none"),
        actions: vec!["horn".into()],
        aliases: Vec::new(),
        depot: None,
        doors: Vec::new(),
    }));
    remote.set_state(None, &omsi_sim::vehicle_api::ApiValue::Null, false);

    let mut c = Client::open(remote.port());
    c.send(json!({ "t": "pair", "pin": remote.pin(), "name": "test" }));
    assert_eq!(c.next("denied")["reason"], "closed");
    remote.set_pairing(true);
    c.send(json!({ "t": "pair", "pin": "999999x" }));
    assert_eq!(c.next("denied")["reason"], "pin");
    let pin = remote.pin();
    c.send(json!({ "t": "pair", "pin": pin, "name": "test" }));
    let token = c.next("paired")["token"].as_str().unwrap().to_string();
    assert_ne!(remote.pin(), pin);
    assert!(remote.take_paired());
    assert!(!remote.take_paired());
    let texts = c.next("texts");
    assert_eq!(texts["lang"], "fr");
    assert_eq!(texts["texts"]["Doors"], "Portes");
    assert!(texts["texts"].get("Horn").is_none());
    let v = c.next("vehicle");
    assert_eq!(v["name"], "Bus A");
    assert!(v["layout"].is_null());
    c.next("state");

    c.send(json!({ "t": "act", "name": "horn", "down": true }));
    c.send(json!({ "t": "indicator", "value": 1 }));
    assert_eq!(
        wait_for(&remote, 2),
        vec![
            Command::Action {
                name: "horn".into(),
                down: true
            },
            Command::Indicator(1)
        ]
    );

    c.send(json!({ "t": "drive", "s": -2.0, "g": 0.5, "b": 0.0 }));
    c.send(json!({ "t": "ping", "id": 7 }));
    assert_eq!(c.next("pong")["id"], 7);
    let d = remote.drive().unwrap();
    assert_eq!((d.steering, d.throttle, d.brake), (-1.0, 0.5, 0.0));
    std::thread::sleep(Duration::from_millis(300));
    let d = remote.drive().unwrap();
    assert_eq!((d.steering, d.throttle, d.brake), (-1.0, 0.0, 0.0));
    std::thread::sleep(Duration::from_millis(1300));
    assert!(remote.drive().is_none());
    c.send(json!({ "t": "layout.save", "scope": "vehicle", "layout": layout("cockpit") }));
    assert_eq!(c.next("layout.done")["ok"], true);
    let v = c.next("vehicle");
    assert_eq!(v["layout"]["scope"], "vehicle");
    assert_eq!(v["layout"]["data"]["theme"], "cockpit");

    drop(c);
    assert_eq!(
        wait_for(&remote, 1),
        vec![Command::Action {
            name: "horn".into(),
            down: false
        }]
    );

    let mut again = Client::open(remote.port());
    again.send(json!({ "t": "hello", "token": token }));
    assert_eq!(again.next("vehicle")["layout"]["data"]["theme"], "cockpit");

    let mut held = Client::open(remote.port());
    held.send(json!({ "t": "hello", "token": token }));
    held.next("vehicle");
    held.send(json!({ "t": "act", "name": "kw_m_enginestart", "down": true }));
    assert_eq!(
        wait_for(&remote, 1),
        vec![Command::Action {
            name: "kw_m_enginestart".into(),
            down: true
        }]
    );
    assert_eq!(remote.release_all(), vec!["kw_m_enginestart".to_string()]);
    remote.forget_devices();
    assert_eq!(held.next("denied")["reason"], "token");

    let mut stranger = Client::open(remote.port());
    stranger.send(json!({ "t": "hello", "token": "0".repeat(64) }));
    assert_eq!(stranger.next("denied")["reason"], "token");
    stranger.send(json!({ "t": "act", "name": "horn", "down": true }));
    stranger.send(json!({ "t": "drive", "s": 1.0, "g": 1.0, "b": 0.0 }));
    std::thread::sleep(Duration::from_millis(200));
    assert!(remote.take_commands().is_empty());
    assert!(remote.drive().is_none());
}

#[test]
fn the_pairing_address_fits_a_qr_code() {
    let url = pairing_url("192.168.1.20", 8642, "012345");
    assert_eq!(url, "http://192.168.1.20:8642/#pin=012345");
    let (n, cells) = qr(&url).unwrap();
    assert_eq!(cells.len(), n * n);
    assert!((21..=41).contains(&n));
}

#[test]
fn map_messages_carry_rounded_points() {
    let roads =
        crate::nav::roads_message([100.0, 200.0], &[(vec![[1.234, -5.678], [2.0, 3.0]], 7.25)]);
    let v: Value = serde_json::from_str(&roads).unwrap();
    assert_eq!(v["roads"][0]["p"], json!([1.2, -5.7, 2.0, 3.0]));
    let info = crate::nav::NavInfo {
        anchor: [0.0, 0.0],
        route: vec![[0.0, 0.0], [10.0, 0.0]],
        turn: Some(crate::nav::Turn {
            direction: 1,
            angle: 88.0,
            metres: 120.4,
            street: Some("Hauptstr.".into()),
        }),
        stop: None,
        stops: vec![[5.0, 1.0]],
        street: None,
        limit: Some(50.0),
        on_route: true,
    };
    let v: Value = serde_json::from_str(&crate::nav::nav_message(&info)).unwrap();
    assert_eq!(v["turn"]["m"], 120.4);
    assert_eq!(v["turn"]["street"], "Hauptstr.");
    assert_eq!(v["stops"], json!([5.0, 1.0]));
}

#[test]
fn the_socket_is_only_opened_by_a_page_reached_by_its_address() {
    for host in [
        "192.168.1.20:8642",
        "127.0.0.1",
        "[fe80::1]:8642",
        "[::1]",
        "localhost:8642",
        "my-pc.local:8642",
        "DESKTOP-ABC:8642",
        "pc.home.arpa",
    ] {
        assert!(crate::session::local_host(host), "{host}");
    }
    for host in [
        "evil.example:8642",
        "evil.example",
        "192.168.1.20.evil.example:8642",
        "",
    ] {
        assert!(!crate::session::local_host(host), "{host}");
    }
}

#[test]
fn all_doors_opens_every_door_or_closes_only_the_open_ones() {
    let t = |v: &[&[&str]]| -> Vec<Vec<String>> {
        v.iter()
            .map(|g| g.iter().map(|s| s.to_string()).collect())
            .collect()
    };
    let two = t(&[&["bus_doorfront0"], &["bus_doorfront1"]]);
    assert_eq!(
        crate::cockpit::all_doors(&two, &[false, false]),
        ["bus_doorfront0", "bus_doorfront1"]
    );
    assert_eq!(
        crate::cockpit::all_doors(&two, &[false, true]),
        ["bus_doorfront1"]
    );
    let articulated = t(&[
        &["bus_doorfront0"],
        &["bus_doorfront1"],
        &["bus_doorfront2"],
        &["bus_dooraft"],
    ]);
    assert_eq!(
        crate::cockpit::all_doors(&articulated, &[false; 4]),
        ["bus_doorfront0", "bus_doorfront1", "bus_doorfront2"]
    );
    assert_eq!(
        crate::cockpit::all_doors(&articulated, &[true, false, false, true]),
        ["bus_doorfront0"]
    );
}

#[test]
fn only_devices_of_the_home_network_are_let_in() {
    use crate::server::nearby;
    for ip in [
        "127.0.0.1",
        "192.168.1.20",
        "10.0.0.5",
        "172.20.1.1",
        "169.254.3.4",
        "100.101.102.103",
        "::1",
        "fe80::1",
        "fd12::5",
        "::ffff:192.168.0.9",
    ] {
        assert!(nearby(ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        "8.8.8.8",
        "172.32.0.1",
        "100.128.0.1",
        "2001:db8::1",
        "::ffff:1.1.1.1",
    ] {
        assert!(!nearby(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn unpaired_sockets_have_few_slots_per_address() {
    use crate::server::{admit_unpaired, leave_unpaired};
    let slots = std::sync::Mutex::new(std::collections::HashMap::new());
    let a: std::net::IpAddr = "192.168.1.20".parse().unwrap();
    assert!((0..3).all(|_| admit_unpaired(&slots, a, false)));
    assert!(!admit_unpaired(&slots, a, false));
    leave_unpaired(&slots, a);
    assert!(admit_unpaired(&slots, a, false));
    let others: Vec<std::net::IpAddr> = (1..=4)
        .map(|k| std::net::IpAddr::from([192, 168, 2, k]))
        .collect();
    assert!(
        others
            .iter()
            .all(|ip| (0..3).all(|_| admit_unpaired(&slots, *ip, false)))
    );
    assert!(admit_unpaired(
        &slots,
        "192.168.2.9".parse().unwrap(),
        false
    ));
    let phone: std::net::IpAddr = "192.168.3.1".parse().unwrap();
    assert!(
        !admit_unpaired(&slots, phone, false),
        "sixteen unpaired sockets in all"
    );
    assert!(
        admit_unpaired(&slots, phone, true),
        "a device paired before still gets in"
    );
}

include!("../../../tools/test-support/original_root.rs");

fn door_buttons_hold(bus: &str) -> (Vec<Vec<usize>>, Vec<(Vec<String>, Vec<usize>)>) {
    let root = original_root();
    let ty = std::sync::Arc::new(omsi_sim::VehicleType::load(&root, &root.join(bus)).unwrap());
    let ways = crate::doorways(&ty);
    let tried = crate::tried_doors(ty, &ways);
    assert!(!tried.is_empty(), "{bus}: no door button found");
    for (k, (names, leaves)) in tried.iter().enumerate() {
        assert!(!leaves.is_empty(), "{bus}: {names:?} opens nothing");
        assert!(
            tried[..k]
                .iter()
                .all(|(_, l)| !l.iter().any(|x| leaves.contains(x))),
            "{bus}: {names:?} opens another button's door"
        );
    }
    (ways, tried)
}

#[test]
#[ignore]
fn each_door_button_opens_its_own_door_on_a_solo_and_an_articulated_bus() {
    let (ways, tried) = door_buttons_hold("Vehicles/MAN_NL_NG/MAN_EN92_main.bus");
    assert!(ways.len() >= 2 && tried.len() >= 2, "{ways:?} {tried:?}");
    let (_, tried) = door_buttons_hold("Vehicles/MAN_NL_NG/MAN_GN92_main.bus");
    let root = original_root();
    let trail =
        omsi_sim::VehicleType::load(&root, &root.join("Vehicles/MAN_NL_NG/MAN_GN92_trail.bus"))
            .unwrap();
    assert!(
        !crate::doorways(&trail).is_empty(),
        "the rear section has doorways of its own"
    );
    assert!(tried.len() >= 2, "{tried:?}");
}

#[test]
fn the_command_queue_is_bounded_merges_states_and_always_takes_releases() {
    let mut q = crate::queue::Queue::default();
    assert!(
        q.push(Command::Route(1))
            && q.push(Command::Route(2))
            && q.push(Command::Indicator(1))
            && q.push(Command::Indicator(0))
    );
    assert_eq!(
        q.take(usize::MAX),
        vec![Command::Route(2), Command::Indicator(0)]
    );
    assert!(
        q.push(Command::Line("A".into()))
            && q.push(Command::ClearLine)
            && q.push(Command::Line("B".into()))
    );
    assert_eq!(
        q.take(usize::MAX),
        vec![
            Command::Line("A".into()),
            Command::ClearLine,
            Command::Line("B".into())
        ]
    );
    assert!((0..crate::queue::MAX_QUEUED).all(|_| q.push(Command::StartUp)));
    assert!(!q.push(Command::StartUp));
    assert!(!q.push(Command::Action {
        name: "horn".into(),
        down: true
    }));
    assert!(q.push(Command::Action {
        name: "horn".into(),
        down: false
    }));
    assert_eq!(
        q.take(crate::queue::PER_FRAME).len(),
        crate::queue::PER_FRAME
    );
    assert_eq!(
        q.len(),
        crate::queue::MAX_QUEUED + 1 - crate::queue::PER_FRAME
    );
}

fn paired(remote: &Remote, name: &str) -> Client {
    remote.set_pairing(true);
    let mut c = Client::open(remote.port());
    c.send(json!({ "t": "pair", "pin": remote.pin(), "name": name }));
    c.next("paired");
    c.next("vehicle");
    c
}

#[test]
fn a_flood_of_commands_stays_bounded_and_still_lets_go_of_what_it_held() {
    let dir = temp_dir("flood");
    let remote = Remote::start(0, dir.clone()).unwrap();
    remote.set_vehicle(Some(Vehicle {
        key: "Bus/a.bus".into(),
        name: "Bus A".into(),
        folder: dir.join("none"),
        actions: vec!["horn".into()],
        aliases: Vec::new(),
        depot: None,
        doors: Vec::new(),
    }));
    let mut c = paired(&remote, "flood");
    c.send(json!({ "t": "act", "name": "horn", "down": true }));
    assert_eq!(
        wait_for(&remote, 1),
        vec![Command::Action {
            name: "horn".into(),
            down: true
        }]
    );
    for _ in 0..5000 {
        if c.0
            .send(tungstenite::Message::Text(
                json!({ "t": "startup" }).to_string().into(),
            ))
            .is_err()
        {
            break;
        }
    }
    let since = Instant::now();
    while !lock(&remote.shared.held).is_empty() && since.elapsed() < Duration::from_secs(5) {
        assert!(lock(&remote.shared.commands).len() <= crate::queue::MAX_QUEUED + 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        lock(&remote.shared.held).is_empty(),
        "the flooding device was let go"
    );
    assert!(remote.take_commands().len() <= crate::queue::PER_FRAME);
    let rest = remote.take_all_commands();
    assert!(rest.len() <= crate::queue::MAX_QUEUED + 1);
    assert_eq!(
        rest.last(),
        Some(&Command::Action {
            name: "horn".into(),
            down: false
        })
    );
}

#[test]
fn refused_presses_over_many_reconnects_leave_no_releases_and_held_ones_still_let_go() {
    let dir = temp_dir("reconnect");
    let remote = Remote::start(0, dir.clone()).unwrap();
    remote.set_vehicle(Some(Vehicle {
        key: "Bus/a.bus".into(),
        name: "Bus A".into(),
        folder: dir.join("none"),
        actions: vec!["horn".into()],
        aliases: Vec::new(),
        depot: None,
        doors: Vec::new(),
    }));
    remote.set_pairing(true);
    let mut c = Client::open(remote.port());
    c.send(json!({ "t": "pair", "pin": remote.pin(), "name": "holder" }));
    let token = c.next("paired")["token"].as_str().unwrap().to_string();
    c.send(json!({ "t": "act", "name": "horn", "down": true }));
    c.send(json!({ "t": "act", "name": "wiper", "down": true }));
    assert_eq!(wait_for(&remote, 2).len(), 2);
    assert!((0..crate::queue::MAX_QUEUED).all(|_| remote.shared.send(Command::StartUp)));
    for k in 0..40 {
        let mut d = Client::open(remote.port());
        d.send(json!({ "t": "hello", "token": token }));
        d.send(json!({ "t": "act", "name": format!("key{k}"), "down": true }));
        while d.0.read().is_ok() {}
        assert_eq!(
            lock(&remote.shared.commands).len(),
            crate::queue::MAX_QUEUED,
            "a refused press queues no release"
        );
    }
    c.send(json!({ "t": "act", "name": "wiper", "down": false }));
    c.send(json!({ "t": "ping", "id": 1 }));
    c.next("pong");
    assert!(remote.shared.send(Command::Action {
        name: "wiper".into(),
        down: false
    }));
    assert_eq!(
        lock(&remote.shared.commands).len(),
        crate::queue::MAX_QUEUED + 1,
        "a second release of the same key is merged"
    );
    drop(c);
    let since = Instant::now();
    while !lock(&remote.shared.held).is_empty() && since.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    remote.release_held();
    let rest = remote.take_all_commands();
    let releases: Vec<_> = rest
        .iter()
        .filter(|c| !matches!(c, Command::StartUp))
        .cloned()
        .collect();
    assert_eq!(rest.len(), crate::queue::MAX_QUEUED + releases.len());
    assert_eq!(releases.len(), 2, "{releases:?}");
    assert!(
        ["horn", "wiper"]
            .iter()
            .all(|n| releases.contains(&Command::Action {
                name: (*n).into(),
                down: false
            })),
        "{releases:?}"
    );
}

#[test]
fn forgetting_the_devices_and_stopping_act_at_once_under_a_stream_of_commands() {
    let dir = temp_dir("stream");
    let remote = Remote::start(0, dir.clone()).unwrap();
    remote.set_vehicle(Some(Vehicle {
        key: "Bus/a.bus".into(),
        name: "Bus A".into(),
        folder: dir.join("none"),
        actions: Vec::new(),
        aliases: Vec::new(),
        depot: None,
        doors: Vec::new(),
    }));
    let mut c = paired(&remote, "stream");
    for k in 0..5000 {
        c.send(json!({ "t": "route", "index": k % 7 }));
    }
    assert!(
        lock(&remote.shared.commands).len() <= 1,
        "routes are merged"
    );
    let since = Instant::now();
    remote.forget_devices();
    assert_eq!(c.next("denied")["reason"], "token");
    assert!(since.elapsed() < Duration::from_secs(2));

    let mut d = paired(&remote, "stream again");
    for k in 0..5000 {
        d.send(json!({ "t": "route", "index": k % 7 }));
    }
    let since = Instant::now();
    drop(remote);
    loop {
        match d.0.read() {
            Ok(tungstenite::Message::Close(_)) | Err(_) => break,
            Ok(_) => assert!(
                since.elapsed() < Duration::from_secs(2),
                "the session ends when the game stops"
            ),
        }
    }
    assert!(since.elapsed() < Duration::from_secs(2));
}

#[test]
fn the_phone_wheel_steers_once_touched_and_gives_way_to_a_local_device() {
    use crate::cockpit::phone_steers;
    assert!(
        phone_steers(false, true, true),
        "a finger on the phone wheel wins, even over a USB wheel"
    );
    assert!(
        !phone_steers(false, false, false),
        "an untouched phone wheel does nothing"
    );
    assert!(
        phone_steers(true, false, false),
        "let go with no local device, it keeps its angle"
    );
    assert!(
        !phone_steers(true, false, true),
        "let go, a USB wheel, pad or steering key takes over"
    );
    assert!(
        !phone_steers(false, false, false),
        "and the phone waits to be touched again"
    );
}

#[test]
fn a_stale_drive_message_no_longer_holds_the_wheel() {
    let dir = temp_dir("stale");
    let remote = Remote::start(0, dir).unwrap();
    *lock(&remote.shared.drive) = Some(Drive {
        session: 1,
        at: Instant::now() - Duration::from_millis(400),
        steering: 0.5,
        throttle: 1.0,
        brake: 0.0,
        held: true,
    });
    let d = remote.drive().unwrap();
    assert_eq!((d.held, d.throttle, d.steering), (false, 0.0, 0.5));
}

#[test]
fn the_game_map_picture_goes_only_to_devices_that_ask_for_it() {
    let dir = temp_dir("picture");
    let remote = Remote::start(0, dir).unwrap();
    remote.set_pairing(true);
    let mut asks = paired(&remote, "asks");
    let mut quiet = paired(&remote, "quiet");
    assert_eq!(remote.map_wanted(), None);
    asks.send(json!({ "t": "map.view", "w": 300, "h": 200 }));
    quiet.send(json!({ "t": "map.view", "w": 100000, "h": 50 }));
    let since = Instant::now();
    while remote.map_wanted().is_none() && since.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(remote.map_wanted(), Some((300, 200)));
    remote.set_map_picture(4, 2, 16, true, vec![200; 16 * 2]);
    let jpeg = loop {
        if let tungstenite::Message::Binary(b) = asks.0.read().unwrap() {
            break b;
        }
    };
    assert_eq!(&jpeg[..2], &[0xff, 0xd8]);
    let img = image::load_from_memory(&jpeg).unwrap();
    assert_eq!((img.width(), img.height()), (4, 2));
    quiet.send(json!({ "t": "ping", "id": 1 }));
    loop {
        match quiet.0.read().unwrap() {
            tungstenite::Message::Binary(_) => panic!("a device that did not ask got the picture"),
            tungstenite::Message::Text(m) if m.contains("pong") => break,
            _ => {}
        }
    }
    asks.send(json!({ "t": "map.view", "w": 0, "h": 0 }));
    let since = Instant::now();
    while remote.map_wanted().is_some() && since.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(remote.map_wanted(), None);
    assert!(crate::picture::encode(4, 2, &[0; 5]).is_none());
}

#[test]
fn the_map_picture_drops_row_padding_and_reorders_bgra() {
    let data = [
        1, 2, 3, 9, 4, 5, 6, 9, 0, 0, 0, 0, 7, 8, 9, 9, 10, 11, 12, 9,
    ];
    assert_eq!(
        crate::picture::rgb_rows(&data, 12, 2, 2, true),
        Some(vec![3, 2, 1, 6, 5, 4, 9, 8, 7, 12, 11, 10])
    );
    assert_eq!(
        crate::picture::rgb_rows(&data, 12, 2, 2, false),
        Some(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
    );
    assert_eq!(crate::picture::rgb_rows(&data, 12, 2, 3, true), None);
    assert_eq!(crate::picture::rgb_rows(&data, 4, 2, 2, true), None);
}

#[test]
fn a_stalled_map_picture_does_not_hold_back_driving() {
    let remote = Remote::start(0, temp_dir("stalled")).unwrap();
    let mut c = paired(&remote, "slow");
    c.send(json!({ "t": "map.view", "w": 1024, "h": 1024 }));
    let mut seed = 1u32;
    let mut noise = || {
        (0..1024 * 1024 * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect::<Vec<u8>>()
    };
    let mut worst = Duration::ZERO;
    for i in 1..=12 {
        remote.set_map_picture(1024, 1024, 1024 * 4, false, noise());
        std::thread::sleep(Duration::from_millis(100));
        let steer = i as f32 / 20.0;
        let since = Instant::now();
        c.send(json!({ "t": "drive", "s": steer, "g": 0.0, "b": 0.0 }));
        while remote.drive().is_none_or(|d| d.steering != steer)
            && since.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        worst = worst.max(since.elapsed());
    }
    assert!(
        worst < Duration::from_millis(250),
        "steering waited {worst:?} behind the map picture"
    );
}

#[test]
fn firewall_scripts_carry_the_path_only_as_hex() {
    let exe = "C:\\Users\\Jean\u{2019}s O'Neil\\openomsi.exe";
    let hex: String = exe.encode_utf16().map(|u| format!("{u:04x}")).collect();
    for script in [
        crate::firewall::check_script(exe, "192.168.1.20", 8642),
        crate::firewall::allow_script(exe, 8642),
    ] {
        assert!(script.contains(&hex), "{script}");
        assert!(
            !script.contains('\u{2019}') && !script.contains("O'Neil") && !script.contains('"'),
            "{script}"
        );
    }
    let check = crate::firewall::check_script(exe, "192.168.1.20", 8642);
    assert!(
        check.contains("$ip = '192.168.1.20'")
            && check.contains("(covers $af[$_.InstanceID].LocalAddress)"),
        "{check}"
    );
    let allow = crate::firewall::allow_script(exe, 8642);
    assert!(
        allow.contains("-Protocol TCP -LocalPort 8642 -RemoteAddress LocalSubnet")
            && allow.contains("TCP Query User{*"),
        "{allow}"
    );
}

#[test]
fn touches_on_the_vehicles_screen_are_read_and_drags_coalesce() {
    let read = |s: &str| json::command(&serde_json::from_str(s).unwrap());
    let at = |u, touch| Command::Screen { u, v: 0.5, touch };
    assert_eq!(
        read(r#"{"t":"screen","k":"down","u":0.25,"v":0.5}"#),
        Some(at(0.25, Touch::Down))
    );
    assert_eq!(read(r#"{"t":"screen","k":"down","u":1.5,"v":0.5}"#), None);
    assert_eq!(read(r#"{"t":"screen","k":"hover","u":0.5,"v":0.5}"#), None);
    let mut q = queue::Queue::default();
    for c in [
        at(0.1, Touch::Down),
        at(0.2, Touch::Move),
        at(0.3, Touch::Move),
        at(0.3, Touch::Up),
    ] {
        q.push(c);
    }
    assert_eq!(
        q.take(9),
        vec![
            at(0.1, Touch::Down),
            at(0.3, Touch::Move),
            at(0.3, Touch::Up)
        ]
    );
}
