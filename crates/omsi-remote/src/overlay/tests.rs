use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

const PAGES: [&str; 3] = [
    include_str!("../../overlay/studio.html"),
    include_str!("../../overlay/studio.js"),
    include_str!("../../overlay/overlay.js"),
];

fn started(name: &str) -> (Overlay, u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("omsi-overlay-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut o = Overlay::default();
    o.switch(true, 0, || Some(dir.clone()));
    let port = o.running.as_ref().unwrap().port;
    (o, port, dir)
}

fn ask(port: u16, request: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}

fn post(port: u16, path: &str, origin: &str, ctype: &str, body: &str) -> String {
    ask(
        port,
        &format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    )
}

struct Listener(TcpStream, String);

impl Listener {
    fn open(port: u16, query: &str) -> Self {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            s,
            "GET /events{query} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"
        )
        .unwrap();
        Self(s, String::new())
    }

    fn until(&mut self, wanted: &str) -> &str {
        let since = Instant::now();
        while !self.1.contains(wanted) {
            assert!(
                since.elapsed() < Duration::from_secs(8),
                "{wanted} never came: {}",
                self.1
            );
            let mut buf = [0u8; 4096];
            let n = self.0.read(&mut buf).unwrap();
            self.1.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        &self.1
    }
}

fn driving() -> State {
    let stop = |name: &str| Stop {
        name: name.into(),
        time: "14:43".into(),
    };
    State {
        bus: Some("Bus".into()),
        served: (2, 2),
        trip: Some(Trip {
            key: "a".into(),
            line: "92".into(),
            stops: vec![stop("First"), stop("Second"), stop("Third")],
            next: 1,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn the_pages_are_served_to_this_computer_by_its_own_address_only() {
    let (_o, port, _) = started("pages");
    let get = |path: &str, host: &str| {
        ask(
            port,
            &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n"),
        )
    };
    let own = format!("127.0.0.1:{port}");
    for path in [
        "/",
        "/landscape?layer-name=openOMSI",
        "/framed",
        "/vertical",
        "/overlay.js",
        "/motion.js",
        "/demo.js",
        "/live.js",
        "/studio.js",
        "/studio.css",
        "/overlay.css",
        "/logo.svg",
    ] {
        assert!(get(path, &own).starts_with("HTTP/1.1 200 OK"), "{path}");
    }
    assert!(get("/nothing", &own).starts_with("HTTP/1.1 404"));
    assert!(get("/", &format!("evil.example:{port}")).starts_with("HTTP/1.1 403"));
    assert!(get("/events", "evil.example").starts_with("HTTP/1.1 403"));
}

#[test]
fn another_site_is_not_counted_as_an_overlay() {
    let (o, port, _) = started("foreign");
    let events = |more: &str| {
        format!("GET /events?overlay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{more}\r\n\r\n")
    };
    for more in [
        "Origin: https://evil.example",
        "Origin: null",
        "Origin: http://127.0.0.1:1",
        "Sec-Fetch-Site: cross-site",
        "Sec-Fetch-Site: same-site",
    ] {
        let said = ask(port, &events(more));
        assert!(said.starts_with("HTTP/1.1 403"), "{more}: {said}");
    }
    assert_eq!(o.linked(), 0);
    let mut own = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let more = format!("Origin: http://127.0.0.1:{port}\r\nSec-Fetch-Site: same-origin");
    own.write_all(events(&more).as_bytes()).unwrap();
    Listener(own, String::new()).until("event: linked\ndata: 1");
}

#[test]
fn settings_are_kept_and_reach_the_overlays_but_not_from_another_site() {
    let (mut o, port, dir) = started("settings");
    let own = format!("http://127.0.0.1:{port}");
    let json = "application/json";
    let mut overlay = Listener::open(port, "?overlay");
    overlay.until("event: settings\ndata: {}");
    for (origin, ctype, body, status) in [
        ("https://evil.example", json, "{}", "403"),
        (own.as_str(), "text/plain", "{}", "403"),
        (own.as_str(), json, "[1]", "400"),
        (own.as_str(), json, "{\"seconds\":7}", "204"),
    ] {
        let said = post(port, "/settings", origin, ctype, body);
        assert!(said.starts_with(&format!("HTTP/1.1 {status}")), "{said}");
    }
    overlay.until("event: settings\ndata: {\"seconds\":7}");
    let kept = std::fs::read_to_string(dir.join("overlay.json")).unwrap();
    assert_eq!(kept, "{\"seconds\":7}");

    let huge = format!("{{\"a\":\"{}\"}}", "x".repeat(70_000));
    let refused = ask(
        port,
        &format!(
            "POST /settings HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {own}\r\nContent-Type: {json}\r\nContent-Length: {}\r\n\r\n",
            huge.len()
        ),
    );
    assert!(refused.starts_with("HTTP/1.1 413"), "{refused}");

    assert_eq!(o.linked(), 1);
    o.switch(false, 0, || None);
    assert!(o.address().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_overlay_hears_of_the_drive_and_of_what_happens() {
    let (mut o, port, dir) = started("feed");
    assert!(!o.due(1.0), "nobody listens");
    let mut overlay = Listener::open(port, "?overlay");
    overlay.until("event: linked\ndata: 1");
    assert!(o.due(1.0));
    assert!(!o.due(0.05), "a fifth of a second between two");
    o.publish(driving());
    overlay.until("\"line\":\"92\"");
    let mut later = driving();
    later.served = (3, 3);
    later.trip.as_mut().unwrap().next = 2;
    o.publish(later);
    overlay.until("{\"kind\":\"ontime\",\"values\":{\"stop\":\"Second\"}}");
    post(
        port,
        "/alert",
        &format!("http://127.0.0.1:{port}"),
        "application/json",
        "{\"kind\":\"crash\"}",
    );
    overlay.until("\"test\":true");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_scrape_is_one_crash_and_its_jolt_no_hard_braking() {
    let (mut o, _, dir) = started("scrape");
    let sent = |o: &Overlay| lock(&o.running.as_ref().unwrap().shared.feed).alerted();
    for _ in 0..50 {
        o.alert("crash", json!({}));
        o.alert("brake", json!({}));
    }
    assert_eq!(sent(&o), 1);
    o.alert("done", json!({}));
    assert_eq!(sent(&o), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_late_stop_or_players_already_there_are_no_news() {
    let before = driving();
    let mut late = driving();
    late.served = (3, 2);
    assert!(feed::news(&before, &late, true).is_empty());
    let with = |n| State {
        players: Some(n),
        ..driving()
    };
    assert!(feed::news(&with(1), &with(3), false).is_empty());
    assert_eq!(
        feed::news(&with(1), &with(2), true),
        [("player", json!({ "players": "2" }))]
    );
    assert!(feed::news(&before, &with(2), true).is_empty());
}

#[test]
fn every_text_of_the_pages_is_listed_for_translation() {
    let pages = PAGES.concat();
    for t in TEXTS {
        assert!(
            ['"', '\'']
                .iter()
                .any(|q| pages.contains(&format!("{q}{t}{q}"))),
            "{t} is no longer on the pages"
        );
    }
    for (start, end) in [("tr('", '\''), ("tr(\"", '"'), ("data-t=\"", '"')] {
        for rest in pages.split(start).skip(1) {
            let t = rest.split(end).next().unwrap();
            assert!(TEXTS.contains(&t), "{t} is not listed");
        }
    }
}
