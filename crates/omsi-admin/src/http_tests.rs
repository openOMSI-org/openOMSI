use super::*;
use crate::audit::Audit;
use crate::auth::{Auth, AuthCfg, Passwords};
use crate::hub::{BanView, Outcome, Snapshot, Status};
use crate::players::{Player, PlayerState};

fn hub() -> Hub {
    let h = Hub::new(
        Auth::new(
            Passwords {
                admin: "admin secret".into(),
                moderator: "mod secret".into(),
                dispatcher: "desk secret".into(),
            },
            AuthCfg::default(),
        ),
        Audit::new(None, 0),
    );
    let p = |id: u32, conn: u64, name: &str| Player {
        id,
        conn,
        name: name.into(),
        state: PlayerState::Driving,
        vehicle: "Vehicles/A/a.bus".into(),
        line: String::new(),
        tour: String::new(),
        aboard: None,
        online_secs: 60,
        voice_muted: false,
        ping_ms: None,
        admin: None,
    };
    h.publish(Snapshot {
        players: vec![p(2, 5, "Pichau"), p(3, 6, "pichau_fan"), p(4, 7, "Joao")],
        at: Some(Instant::now()),
        ..Default::default()
    });
    h
}

const HERE: &str = "127.0.0.1:50000";

struct R {
    method: &'static str,
    path: String,
    query: String,
    headers: String,
    body: Vec<u8>,
    peer: SocketAddr,
}

impl R {
    fn get(path: &str) -> R {
        let (p, q) = path.split_once('?').unwrap_or((path, ""));
        R {
            method: "GET",
            path: p.into(),
            query: q.into(),
            headers: "Host: 127.0.0.1:27025\r\n".into(),
            body: Vec::new(),
            peer: HERE.parse().unwrap(),
        }
    }
    fn post(path: &str, body: Value) -> R {
        R {
            method: "POST",
            path: path.into(),
            query: String::new(),
            headers: "Host: 127.0.0.1:27025\r\nContent-Type: application/json\r\n".into(),
            body: body.to_string().into_bytes(),
            peer: HERE.parse().unwrap(),
        }
    }
    fn with(mut self, h: &str) -> R {
        self.headers.push_str(h);
        self.headers.push_str("\r\n");
        self
    }
    fn token(self, t: &str) -> R {
        self.with(&format!("Authorization: Bearer {t}"))
    }
    fn from(mut self, peer: &str) -> R {
        self.peer = peer.parse().unwrap();
        self
    }
    fn send(&self, hub: &Hub, cfg: &WebCfg) -> (String, Value) {
        let req = Request {
            method: self.method,
            path: &self.path,
            query: &self.query,
            headers: &self.headers,
            body: &self.body,
            peer: Some(self.peer),
        };
        let r = handle(hub, cfg, &req).expect("an administration page");
        assert!(
            !r.headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("Access-Control-Allow-Origin"))
        );
        (
            r.status.to_string(),
            serde_json::from_slice(&r.body).unwrap_or(Value::Null),
        )
    }
}

fn login(hub: &Hub, cfg: &WebCfg, pw: &str) -> String {
    let (st, v) = R::post("/api/admin/login", json!({ "password": pw })).send(hub, cfg);
    assert_eq!(st, "200 OK", "{v}");
    v["token"].as_str().unwrap().to_string()
}

#[test]
fn nothing_without_a_session() {
    let (h, cfg) = (hub(), WebCfg::default());
    for path in [
        "/api/admin/state",
        "/api/admin/players",
        "/api/admin/events",
        "/api/admin/chat",
        "/api/admin/session",
        "/api/admin/ops/1",
    ] {
        assert_eq!(R::get(path).send(&h, &cfg).0, "401 Unauthorized", "{path}");
        assert_eq!(
            R::get(path).token("not-a-token").send(&h, &cfg).0,
            "401 Unauthorized",
            "{path}"
        );
    }
    assert_eq!(
        R::post("/api/admin/ops", json!({"op": "say", "text": "x"}))
            .send(&h, &cfg)
            .0,
        "401 Unauthorized"
    );
    // the password is no token, and a token in the address is no session
    assert_eq!(
        R::get("/api/admin/state")
            .token("admin secret")
            .send(&h, &cfg)
            .0,
        "401 Unauthorized"
    );
    let t = login(&h, &cfg, "admin secret");
    assert_eq!(
        R::get(&format!("/api/admin/state?token={t}"))
            .send(&h, &cfg)
            .0,
        "401 Unauthorized"
    );
    assert_eq!(
        R::get("/api/admin/state").token(&t).send(&h, &cfg).0,
        "200 OK"
    );
    // not the administration's
    assert!(
        handle(
            &h,
            &cfg,
            &Request {
                method: "GET",
                path: "/status",
                query: "",
                headers: "",
                body: &[],
                peer: Some(HERE.parse().unwrap())
            }
        )
        .is_none()
    );
}

#[test]
fn a_login_its_lock_and_its_end() {
    let (h, cfg) = (hub(), WebCfg::default());
    for _ in 0..5 {
        assert_eq!(
            R::post("/api/admin/login", json!({ "password": "nope" }))
                .send(&h, &cfg)
                .0,
            "401 Unauthorized"
        );
    }
    let (st, v) = R::post("/api/admin/login", json!({ "password": "admin secret" })).send(&h, &cfg);
    assert_eq!(st, "429 Too Many Requests");
    assert!(v["retry_after"].as_u64().unwrap() > 0);
    // (the lock is per source: another way in still works - here a remote one through the proxy)
    let remote = WebCfg {
        mode: WebMode::Remote,
        ..WebCfg::default()
    };
    let (st, v) = R::post("/api/admin/login", json!({ "password": "mod secret" }))
        .with("X-Forwarded-Proto: https")
        .with("X-Forwarded-For: 203.0.113.9")
        .send(&h, &remote);
    assert_eq!(st, "200 OK", "{v}");
    assert_eq!(v["session"]["role"], "moderator");
    assert!(
        v["session"]["actor"]
            .as_str()
            .unwrap()
            .contains("203.0.113.9")
    );
    let t = v["token"].as_str().unwrap().to_string();
    assert_eq!(
        R::post("/api/admin/logout", json!({}))
            .token(&t)
            .with("X-Forwarded-Proto: https")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &remote)
            .0,
        "200 OK"
    );
    assert_eq!(
        R::get("/api/admin/session")
            .token(&t)
            .with("X-Forwarded-Proto: https")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &remote)
            .0,
        "401 Unauthorized"
    );
    // the log has the logins and the refusals, and no password
    let audit = h.audit_since(0, 100);
    assert!(
        audit
            .iter()
            .any(|e| e.action == "login" && e.result == "refused")
    );
    assert!(audit.iter().any(|e| e.action == "logout"));
    assert!(!format!("{audit:?}").contains("secret"));
}

/// The default: this machine only, never through a tunnel or a proxy on it.
#[test]
fn local_by_default() {
    let (h, cfg) = (hub(), WebCfg::default());
    assert_eq!(
        R::post("/api/admin/login", json!({ "password": "admin secret" }))
            .from("192.0.2.7:4000")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    for proxy in [
        "CF-Connecting-IP: 203.0.113.9",
        "X-Forwarded-For: 203.0.113.9",
        "X-Real-IP: 203.0.113.9",
        "Forwarded: for=203.0.113.9",
        "X-Forwarded-Proto: https",
    ] {
        assert_eq!(
            R::post("/api/admin/login", json!({ "password": "admin secret" }))
                .with(proxy)
                .send(&h, &cfg)
                .0,
            "403 Forbidden",
            "{proxy}"
        );
    }
    let off = WebCfg {
        mode: WebMode::Off,
        ..WebCfg::default()
    };
    assert_eq!(
        R::post("/api/admin/login", json!({ "password": "admin secret" }))
            .send(&h, &off)
            .0,
        "404 Not Found"
    );
}

/// Remote: HTTPS through a trusted proxy only; its word about the source believed of it alone.
#[test]
fn remote_through_the_trusted_proxy_over_https() {
    let h = hub();
    let cfg = WebCfg {
        mode: WebMode::Remote,
        forwarding_proxies: vec!["10.0.0.1".parse().unwrap()],
        ..WebCfg::default()
    };
    let pw = json!({ "password": "admin secret" });
    // not the proxy (even saying https), or the proxy without https
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("192.0.2.7:1")
            .with("X-Forwarded-Proto: https")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: http")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    // this machine directly, still
    assert_eq!(
        R::post("/api/admin/login", pw.clone()).send(&h, &cfg).0,
        "200 OK"
    );
    // the proxy, over https (Cloudflare's way of saying so too), saying whose request it is
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: https")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &cfg)
            .0,
        "200 OK"
    );
    // (Cloudflare's `CF-Visitor` from Cloudflare only: behind Caddy or nginx it is the
    // client's own)
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("CF-Visitor: {\"scheme\":\"https\"}")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: http")
            .with("CF-Visitor: {\"scheme\":\"https\"}")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    let cf = WebCfg {
        proxy_header: ProxyHeader::CfConnectingIp,
        ..cfg.clone()
    };
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("CF-Visitor: {\"scheme\":\"https\"}")
            .with("CF-Connecting-IP: 203.0.113.9")
            .send(&h, &cf)
            .0,
        "200 OK"
    );
    // the proxy's word on the scheme is its own last one: a client's "https" before a
    // proxy that adds "http" is plain HTTP
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: https")
            .with("X-Forwarded-Proto: http")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    assert_eq!(
        R::post("/api/admin/login", pw.clone())
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: https, http")
            .with("X-Forwarded-For: 203.0.113.9")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
    // a proxy that does not say whose: turned away (not taken for the proxy itself)
    assert_eq!(
        R::post("/api/admin/login", pw)
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: https")
            .send(&h, &cfg)
            .0,
        "403 Forbidden"
    );
}

/// Only the header the proxy writes names the source: what the client sends through it
/// (a CF-Connecting-IP behind Caddy, the first X-Forwarded-For addresses) is not believed -
/// a new one on each try would get around the lock and lie in the records.
#[test]
fn the_source_is_the_proxys_word_alone() {
    let h = hub();
    let cfg = WebCfg {
        mode: WebMode::Remote,
        forwarding_proxies: vec!["10.0.0.1".parse().unwrap()],
        ..WebCfg::default()
    };
    let wrong = |n: u8| {
        R::post("/api/admin/login", json!({ "password": "nope" }))
            .from("10.0.0.1:1")
            .with("X-Forwarded-Proto: https")
            .with(&format!("CF-Connecting-IP: 198.51.100.{n}"))
            .with(&format!("X-Forwarded-For: 198.51.100.{n}, 203.0.113.9"))
    };
    for n in 0..5 {
        assert_eq!(wrong(n).send(&h, &cfg).0, "401 Unauthorized");
    }
    // (all from 203.0.113.9, whatever else they said: locked)
    assert_eq!(wrong(9).send(&h, &cfg).0, "429 Too Many Requests");
    assert!(
        h.audit_since(0, 100)
            .iter()
            .all(|e| e.actor.contains("203.0.113.9")),
        "{:?}",
        h.audit_since(0, 100)
    );
    // a proxy set to write X-Real-IP (or CF-Connecting-IP) is believed of that one
    let real = WebCfg {
        proxy_header: ProxyHeader::RealIp,
        ..cfg.clone()
    };
    let (st, v) = R::post("/api/admin/login", json!({ "password": "admin secret" }))
        .from("10.0.0.1:1")
        .with("X-Forwarded-Proto: https")
        .with("X-Forwarded-For: 203.0.113.9")
        .with("X-Real-IP: 192.0.2.44")
        .send(&h, &real);
    assert_eq!(st, "200 OK", "{v}");
    assert!(
        v["session"]["actor"]
            .as_str()
            .unwrap()
            .contains("192.0.2.44"),
        "{v}"
    );
    assert_eq!(
        ProxyHeader::parse("CF-Connecting-IP"),
        Some(ProxyHeader::CfConnectingIp)
    );
    assert_eq!(ProxyHeader::parse(""), Some(ProxyHeader::ForwardedFor));
    assert_eq!(ProxyHeader::parse("forwarded"), None);
}

/// Through the proxy no request comes from this machine: one that says so (a TCP tunnel,
/// a proxy that adds no address, the client writing the headers) is refused, so a new
/// loopback address on each try neither has its own count nor slips past the lock for
/// everybody - which keeps applying to all but this machine's own direct requests.
#[test]
fn a_proxy_cannot_say_this_machine() {
    let h = hub();
    let cfg = WebCfg {
        mode: WebMode::Remote,
        ..WebCfg::default()
    };
    let pw = |p: &str| {
        R::post("/api/admin/login", json!({ "password": p })).with("X-Forwarded-Proto: https")
    };
    for said in [
        "127.0.0.1",
        "127.9.8.7",
        "::1",
        "0.0.0.0",
        "::ffff:127.0.0.1",
        "::ffff:0.0.0.0",
    ] {
        assert_eq!(
            pw("admin secret")
                .with(&format!("X-Forwarded-For: {said}"))
                .send(&h, &cfg)
                .0,
            "403 Forbidden",
            "{said}"
        );
    }
    // thirty wrong passwords from afar lock the door for everybody through the proxy ...
    for n in 0..30 {
        let _ = pw("nope")
            .with(&format!("X-Forwarded-For: 198.51.100.{n}"))
            .send(&h, &cfg);
    }
    assert_eq!(
        pw("admin secret")
            .with("X-Forwarded-For: 203.0.113.50")
            .send(&h, &cfg)
            .0,
        "429 Too Many Requests"
    );
    // ... and leave the operator's own direct login alone
    assert_eq!(
        R::post("/api/admin/login", json!({ "password": "admin secret" }))
            .send(&h, &cfg)
            .0,
        "200 OK"
    );
}

/// A body that could not be read (cut, too long, not JSON, no password) is answered 400
/// and is no wrong password: it locks nothing and is not noted as one.
#[test]
fn an_unreadable_login_is_no_guess() {
    let h = hub();
    let cfg = WebCfg::default();
    let mut cut = R::post("/api/admin/login", json!({}));
    cut.body = b"{\"password\": \"admin sec".to_vec();
    for _ in 0..10 {
        assert_eq!(cut.send(&h, &cfg).0, "400 Bad Request");
        assert_eq!(
            R::post("/api/admin/login", json!({})).send(&h, &cfg).0,
            "400 Bad Request"
        );
        assert_eq!(
            R::post("/api/admin/login", json!({ "password": 7 }))
                .send(&h, &cfg)
                .0,
            "400 Bad Request"
        );
    }
    assert!(
        h.audit_since(0, 100).is_empty(),
        "{:?}",
        h.audit_since(0, 100)
    );
    assert_eq!(
        R::post("/api/admin/login", json!({ "password": "admin secret" }))
            .send(&h, &cfg)
            .0,
        "200 OK"
    );
}

/// The admins' addresses are for the admins: a moderator's events name the sessions
/// without them.
#[test]
fn a_moderator_sees_no_admin_address() {
    let h = hub();
    let cfg = WebCfg {
        mode: WebMode::Remote,
        ..WebCfg::default()
    };
    let (_, v) = R::post("/api/admin/login", json!({ "password": "admin secret" }))
        .with("X-Forwarded-Proto: https")
        .with("X-Forwarded-For: 203.0.113.9")
        .send(&h, &cfg);
    assert!(
        v["session"]["actor"]
            .as_str()
            .unwrap()
            .contains("203.0.113.9"),
        "{v}"
    );
    let m = login(&h, &cfg, "mod secret");
    let a = login(&h, &cfg, "admin secret");
    let text = |t: &str| {
        R::get("/api/admin/events")
            .token(t)
            .send(&h, &cfg)
            .1
            .to_string()
    };
    assert!(!text(&m).contains("203.0.113.9"), "{}", text(&m));
    assert!(text(&a).contains("203.0.113.9"), "{}", text(&a));
    // nor does one operation's record, asked for by its number
    let (st, v) = R::post("/api/admin/ops", json!({"op": "clock", "seconds": 30600}))
        .token(&a)
        .send(&h, &cfg);
    assert_eq!(st, "202 Accepted", "{v}");
    let op = |t: &str| {
        R::get(&format!("/api/admin/ops/{}", v["op"]["id"]))
            .token(t)
            .send(&h, &cfg)
            .1
    };
    let admin_label = op(&a)["op"]["actor"].as_str().unwrap().to_string();
    assert!(
        admin_label.contains('('),
        "the admin sees the address: {admin_label}"
    );
    let seen = op(&m)["op"]["actor"].as_str().unwrap().to_string();
    assert_eq!(seen, without_address(&admin_label), "a moderator does not");
}

#[test]
fn a_moderator_sees_who_banned_without_the_address() {
    let (h, cfg) = (hub(), WebCfg::default());
    let by = "admin (203.0.113.9)";
    h.publish(Snapshot {
        bans: vec![BanView {
            id: "b1".into(),
            name: "Pichau".into(),
            reason: String::new(),
            by: by.into(),
            at: 1,
            until: None,
            scope: "session".into(),
        }],
        ..Default::default()
    });
    let seen = |password: &str| {
        let t = login(&h, &cfg, password);
        let (_, v) = R::get("/api/admin/bans").token(&t).send(&h, &cfg);
        v["bans"][0]["by"].as_str().unwrap().to_string()
    };
    assert_eq!(seen("admin secret"), by);
    assert_eq!(seen("mod secret"), without_address(by));
    assert!(!without_address(by).contains("203.0.113.9"));
}

/// A page of another site whose name was turned to this machine (DNS rebinding) still
/// names that site: this machine's own names only.
#[test]
fn this_machine_by_its_own_names() {
    let (h, cfg) = (hub(), WebCfg::default());
    let pw = || R::post("/api/admin/login", json!({ "password": "admin secret" }));
    let as_host = |host: &str| {
        let mut r = pw();
        r.headers = r
            .headers
            .replace("Host: 127.0.0.1:27025", &format!("Host: {host}"));
        r
    };
    for host in [
        "127.0.0.1:27025",
        "localhost:27025",
        "LOCALHOST",
        "[::1]:27025",
        "127.0.0.1",
    ] {
        assert_eq!(as_host(host).send(&h, &cfg).0, "200 OK", "{host}");
    }
    for host in [
        "evil.example:27025",
        "127.0.0.1.evil.example",
        "",
        "localhost.evil.example:27025",
    ] {
        assert_eq!(as_host(host).send(&h, &cfg).0, "403 Forbidden", "{host}");
    }
}

/// Knocking on a lock is noted once, not each time: a flood of logins does not push the
/// real history out of the audit log.
#[test]
fn a_lock_is_noted_once() {
    let (h, cfg) = (hub(), WebCfg::default());
    for _ in 0..200 {
        let _ = R::post("/api/admin/login", json!({ "password": "nope" })).send(&h, &cfg);
    }
    let refused = h
        .audit_since(0, 1000)
        .into_iter()
        .filter(|e| e.action == "login" && e.result == "refused")
        .count();
    // (the 5 wrong passwords, then the lock once)
    assert_eq!(refused, 6);
}

/// A page of another site cannot act: JSON only, and its origin refused.
#[test]
fn no_request_from_another_sites_page() {
    let (h, cfg) = (hub(), WebCfg::default());
    let t = login(&h, &cfg, "admin secret");
    let say = || R::post("/api/admin/ops", json!({"op": "say", "text": "hi"})).token(&t);
    assert_eq!(
        say().with("Origin: https://evil.example").send(&h, &cfg).0,
        "403 Forbidden"
    );
    assert_eq!(
        say()
            .with("Origin: http://127.0.0.1:27025")
            .send(&h, &cfg)
            .0,
        "202 Accepted"
    );
    let mut form = say();
    form.headers = form
        .headers
        .replace("application/json", "application/x-www-form-urlencoded");
    assert_eq!(form.send(&h, &cfg).0, "415 Unsupported Media Type");
    let allowed = WebCfg {
        origins: vec!["https://admin.example.org/".into()],
        ..WebCfg::default()
    };
    assert_eq!(
        say()
            .with("Origin: https://admin.example.org")
            .send(&h, &allowed)
            .0,
        "202 Accepted"
    );
}

/// The role decides on the server, whatever a page shows or sends; an operation is checked
/// and queued, and its record tells what became of it.
#[test]
fn operations_by_role_and_their_records() {
    let (h, cfg) = (hub(), WebCfg::default());
    let m = login(&h, &cfg, "mod secret");
    let (st, v) = R::post("/api/admin/ops", json!({"op": "clock", "seconds": 30600}))
        .token(&m)
        .send(&h, &cfg);
    assert_eq!(st, "403 Forbidden", "{v}");
    // a role in the request is nothing
    let (st, _) = R::post(
        "/api/admin/ops",
        json!({"op": "clock", "seconds": 30600, "role": "admin"}),
    )
    .token(&m)
    .send(&h, &cfg);
    assert_eq!(st, "403 Forbidden");
    let (st, _) = R::post("/api/admin/ops", json!({"op": "promote"}))
        .token(&m)
        .send(&h, &cfg);
    assert_eq!(st, "400 Bad Request");
    assert!(h.take(10).is_empty());
    let (st, v) = R::post(
        "/api/admin/ops",
        json!({"op": "kick", "target": {"id": 2, "conn": 5}, "reason": "<b>spam</b>"}),
    )
    .token(&m)
    .send(&h, &cfg);
    assert_eq!(st, "202 Accepted");
    assert_eq!(v["op"]["status"], "queued");
    assert_eq!(v["op"]["target_name"], "Pichau (#2)");
    let id = v["op"]["id"].as_u64().unwrap();
    // the loop takes it and says what became of it
    let job = h.take(10).remove(0);
    assert_eq!(job.id, id);
    h.finish(
        job.id,
        &job.actor,
        &Outcome::applied("Pichau (#2) sent away"),
    );
    let (st, v) = R::get(&format!("/api/admin/ops/{id}"))
        .token(&m)
        .send(&h, &cfg);
    assert_eq!(
        (st.as_str(), v["op"]["status"].as_str()),
        ("200 OK", Some(Status::Applied.name()))
    );
    let (_, ev) = R::get("/api/admin/events").token(&m).send(&h, &cfg);
    assert!(
        ev["ops"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["id"] == id && o["status"] == "applied")
    );
    assert_eq!(
        R::get("/api/admin/ops/999").token(&m).send(&h, &cfg).0,
        "404 Not Found"
    );
}

/// A dispatcher gives duties and talks, each noted; the players, the bans and the world
/// are not theirs to touch.
#[test]
fn a_dispatcher_gives_a_duty_and_sends_nobody_away() {
    let (h, cfg) = (hub(), WebCfg::default());
    let m = login(&h, &cfg, "mod secret");
    let d = login(&h, &cfg, "desk secret");
    let ask = |t: &str, body: Value| R::post("/api/admin/ops", body).token(t).send(&h, &cfg);
    let who = json!({"id": 2, "conn": 5});
    for body in [
        json!({"op": "kick", "target": who}),
        json!({"op": "ban", "target": who}),
        json!({"op": "hwban", "target": who}),
        json!({"op": "unban", "id": "0badf00d"}),
        json!({"op": "clock", "seconds": 30600}),
        json!({"op": "traffic", "clear": true}),
    ] {
        assert_eq!(ask(&d, body.clone()).0, "403 Forbidden", "{body}");
    }
    assert!(h.take(10).is_empty());
    for body in [
        json!({"op": "duty", "target": who, "line": "12", "tour": "A", "trip": 1}),
        json!({"op": "duty_off", "target": who}),
        json!({"op": "tell", "target": who, "text": "Wait at the terminus"}),
        json!({"op": "say", "text": "Line 12 is diverted"}),
    ] {
        assert_eq!(ask(&d, body.clone()).0, "202 Accepted", "{body}");
    }
    assert_eq!(h.take(10).len(), 4);
    let audit = h.audit_since(0, 100);
    let noted = |action: &str, result: &str| {
        audit.iter().any(|e| {
            e.action == action
                && e.result == result
                && e.role == Some(Role::Dispatcher)
                && e.target == "Pichau (#2)"
        })
    };
    assert!(
        noted("duty", "queued") && noted("kick", "refused"),
        "{audit:?}"
    );

    assert_eq!(
        ask(&m, json!({"op": "kick", "target": who})).0,
        "202 Accepted"
    );
    let get = |t: &str, path: &str| R::get(path).token(t).send(&h, &cfg);
    assert_eq!(get(&d, "/api/admin/players").1["total"], 3);
    assert_eq!(get(&d, "/api/admin/bans").0, "403 Forbidden");
    assert_eq!(get(&m, "/api/admin/bans").0, "200 OK");
    // (the mods players sent are an admin's to judge)
    assert_eq!(get(&m, "/api/admin/mods").0, "403 Forbidden");
    let (_, ev) = get(&d, "/api/admin/events");
    let ops = ev["ops"].as_array().unwrap();
    assert_eq!(ops.len(), 4, "{ev}");
    assert!(ops.iter().all(|o| o["op"] != "kick"));
    assert_eq!(ev["audit"], json!([]));
    let (_, ev) = get(&m, "/api/admin/events");
    let kick = ev["ops"].as_array().unwrap().last().unwrap()["id"].clone();
    let record = format!("/api/admin/ops/{kick}");
    assert_eq!(get(&d, &record).0, "404 Not Found");
    assert_eq!(get(&m, &record).0, "200 OK");
}

/// The admins' list needs no share_positions, gives no position or address, and searches.
#[test]
fn the_players_for_the_admins() {
    let (h, cfg) = (hub(), WebCfg::default());
    let t = login(&h, &cfg, "mod secret");
    let (st, v) = R::get("/api/admin/players?q=PICHAU")
        .token(&t)
        .send(&h, &cfg);
    assert_eq!(st, "200 OK");
    let names: Vec<&str> = v["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Pichau", "pichau_fan"]);
    assert_eq!(v["total"], 3);
    let p = &v["players"][0];
    assert_eq!((p["id"].as_u64(), p["conn"].as_u64()), (Some(2), Some(5)));
    assert!(p.get("x").is_none() && p.get("addr").is_none() && p.get("ip").is_none());
    let (_, v) = R::get("/api/admin/players?q=pichau%5Ffan")
        .token(&t)
        .send(&h, &cfg);
    assert_eq!(v["players"].as_array().unwrap().len(), 1);
    let (_, v) = R::get("/api/admin/players?q=.%2A").token(&t).send(&h, &cfg);
    assert_eq!(v["players"].as_array().unwrap().len(), 0);
}

/// The panel's files where the API may be reached, with a policy that lets them load
/// nothing else; nowhere else.
#[test]
fn the_panels_files() {
    let (h, cfg) = (hub(), WebCfg::default());
    for (path, kind) in [
        ("/admin/", "text/html"),
        ("/admin/index.html", "text/html"),
        ("/admin/panel.js", "text/javascript"),
        ("/admin/panel.css", "text/css"),
    ] {
        let r = handle(
            &h,
            &cfg,
            &Request {
                method: "GET",
                path,
                query: "",
                headers: "Host: 127.0.0.1:27025",
                body: &[],
                peer: Some(HERE.parse().unwrap()),
            },
        )
        .unwrap();
        assert_eq!(r.status, "200 OK", "{path}");
        assert!(r.content_type.starts_with(kind), "{path}");
        assert!(
            r.headers
                .iter()
                .any(|(k, v)| *k == "Content-Security-Policy"
                    && v.contains("script-src 'self'")
                    && !v.contains("unsafe")),
            "{path}"
        );
    }
    let page = handle(
        &h,
        &cfg,
        &Request {
            method: "GET",
            path: "/admin/",
            query: "",
            headers: "Host: 127.0.0.1:27025",
            body: &[],
            peer: Some(HERE.parse().unwrap()),
        },
    )
    .unwrap();
    let html = String::from_utf8(page.body).unwrap();
    // no inline script (the policy would refuse it), no password in the page
    assert!(!html.contains("<script>") && html.contains("src=\"panel.js\""));
    assert_eq!(
        handle(
            &h,
            &cfg,
            &Request {
                method: "GET",
                path: "/admin/../server.cfg",
                query: "",
                headers: "Host: 127.0.0.1:27025",
                body: &[],
                peer: Some(HERE.parse().unwrap())
            }
        )
        .unwrap()
        .status,
        "404 Not Found"
    );
    assert_eq!(
        handle(
            &h,
            &cfg,
            &Request {
                method: "GET",
                path: "/admin/",
                query: "",
                headers: "Host: 127.0.0.1:27025\r\nX-Forwarded-For: 203.0.113.9",
                body: &[],
                peer: Some(HERE.parse().unwrap())
            }
        )
        .unwrap()
        .status,
        "403 Forbidden"
    );
    assert_eq!(
        handle(
            &h,
            &cfg,
            &Request {
                method: "GET",
                path: "/admin/",
                query: "",
                headers: "Host: 127.0.0.1:27025",
                body: &[],
                peer: Some("192.0.2.4:1".parse().unwrap())
            }
        )
        .unwrap()
        .status,
        "403 Forbidden"
    );
    // (and only by this machine's own names)
    assert_eq!(
        handle(
            &h,
            &cfg,
            &Request {
                method: "GET",
                path: "/admin/",
                query: "",
                headers: "Host: rebound.example:27025",
                body: &[],
                peer: Some(HERE.parse().unwrap())
            }
        )
        .unwrap()
        .status,
        "403 Forbidden"
    );
}

#[test]
fn a_query_value_is_decoded() {
    assert_eq!(url_decode("a+b%20c%2Fd"), "a b c/d");
    assert_eq!(url_decode("100%"), "100%");
    assert_eq!(url_decode("%zz%4"), "%zz%4");
    assert_eq!(url_decode("%C3%A9"), "é");
}
