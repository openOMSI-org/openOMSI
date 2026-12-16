use super::join::*;
use super::*;
use serde_json::{Value, json};

fn key(n: u8) -> keys::Key {
    keys::Key::from_seed([n; 32])
}

fn counter(start: u8) -> Random {
    let mut n = start;
    Box::new(move || {
        n = n.wrapping_add(1);
        [n; 16]
    })
}

/// A signed company of owner key 1, and its store.
fn owned() -> (Store, String) {
    let mut s = Store::default();
    let id = s.create("Grand Paris Bus").unwrap();
    s.ensure_secret(&id, [1; 32], [9; 10]).unwrap();
    (s, id)
}

fn code() -> String {
    invite::code_from([9; 10])
}

fn host_of(s: &Store, id: &str) -> Host {
    Host::new(
        s.key_of(id).unwrap(),
        s.get(id).unwrap().clone(),
        &s.secret(id).unwrap().code,
        counter(100),
    )
}

/// The conversation of one joiner (key `n`, called `name`) with `host`, up to the answer of
/// `/join`; the owner key the joiner trusts is `owner`.
fn ask(host: &mut Host, n: u8, name: &str, owner: &str, now: u64) -> (Joiner, Hello, Reply) {
    let j = Joiner::new(key(n), name, [n; 16], &code());
    let (code, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), now);
    assert_eq!(code, 200, "{body}");
    let hello = j.check_hello(&body, Some(owner)).unwrap();
    let (_, body) = host.handle("POST", "/join", j.join_body(&hello).as_bytes(), now);
    let reply = j.read(&body, owner, &hello.company);
    (j, hello, reply)
}

fn poll(host: &mut Host, j: &Joiner, hello: &Hello, owner: &str, ticket: &str, now: u64) -> Reply {
    let (_, body) = host.handle("POST", "/poll", Joiner::poll_body(ticket).as_bytes(), now);
    j.read(&body, owner, &hello.company)
}

#[test]
fn signatures_are_for_one_key_and_one_purpose() {
    let (a, b) = (key(1), key(2));
    let sig = a.sign("company.v1", b"text");
    assert!(keys::verify(&a.public(), "company.v1", b"text", &sig));
    assert!(!keys::verify(&b.public(), "company.v1", b"text", &sig));
    assert!(!keys::verify(&a.public(), "membership.v1", b"text", &sig));
    assert!(!keys::verify(&a.public(), "company.v1", b"texT", &sig));
    assert!(!keys::verify(
        &a.public(),
        "company.v1",
        b"text",
        &sig.replace(&sig[..2], "00")
    ));
    assert!(!keys::verify("zz", "company.v1", b"text", &sig));
    assert!(!keys::verify(&a.public(), "company.v1", b"text", "abcd"));
    assert_eq!(a.public().len(), 64);
    assert_eq!(sig.len(), 128);
    assert_eq!(
        keys::Key::from_hex(&a.seed_hex()).unwrap().public(),
        a.public()
    );
    assert!(keys::Key::from_hex("12").is_none());
    assert!(keys::public_ok(&a.public()));
    assert!(!keys::public_ok(&"0".repeat(63)));
    assert_ne!(keys::member_id(&a.public()), keys::member_id(&b.public()));
    // (the debug text never holds the seed)
    assert!(!format!("{a:?}").contains(&a.seed_hex()));
}

#[test]
fn a_signature_made_by_the_service_side_language_is_checked_the_same() {
    // the vector the address service's tests use (services/companies/logic.test.mjs): key
    // seed 01 x 32, purpose "register.v1", message "hello"
    let k = key(1);
    assert_eq!(
        k.public(),
        "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c"
    );
    let sig = k.sign("register.v1", b"hello");
    assert!(keys::verify(&k.public(), "register.v1", b"hello", &sig));
    println!("VECTOR {sig}");
}

#[test]
fn invitation_codes_read_and_hash() {
    let code = invite::code_from([0; 10]);
    assert_eq!(code, "EMP-AAAA-AAAA-AAAA-AAAA");
    let code = invite::code_from([255; 10]);
    assert_eq!(code, "EMP-9999-9999-9999-9999");
    let code = invite::code_from([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(invite::parse(&code).as_deref(), Some(code.as_str()));
    assert_eq!(
        invite::parse(&code.to_lowercase()).as_deref(),
        Some(code.as_str())
    );
    assert_eq!(
        invite::parse(&code.replace('-', " ")).as_deref(),
        Some(code.as_str())
    );
    assert_eq!(
        invite::parse(&code.replace('-', "")).as_deref(),
        Some(code.as_str())
    );
    assert!(invite::parse("EMP-AAAA-AAAA-AAAA").is_none());
    assert!(invite::parse("OMSI-AAAA-AAAA-AAAA-AAAA").is_none());
    assert!(invite::parse("EMP-AAAA-AAAA-AAAA-AAAI").is_none());
    assert!(invite::parse("").is_none());
    assert_eq!(invite::hash(&code).len(), 64);
    assert_ne!(invite::hash(&code), invite::hash("EMP-AAAA-AAAA-AAAA-AAAA"));
    // (different bytes, different codes)
    assert_ne!(invite::code_from([1; 10]), invite::code_from([2; 10]));
}

#[test]
fn a_company_is_signed_and_a_change_breaks_it() {
    let (mut s, id) = owned();
    let c = s.get(&id).unwrap().clone();
    assert_eq!(c.revision, 1);
    assert_eq!(c.owner, key(1).public());
    assert!(c.verify_seal());
    for edit in [
        |c: &mut Company| c.name = "Other".into(),
        |c: &mut Company| c.revision += 1,
        |c: &mut Company| {
            c.fleet.push(FleetEntry {
                bus: "a.bus".into(),
                ..Default::default()
            })
        },
        |c: &mut Company| c.owner = key(2).public(),
        |c: &mut Company| {
            c.members.push(Member {
                key: key(2).public(),
                ..Default::default()
            })
        },
    ] {
        let mut x = c.clone();
        edit(&mut x);
        assert!(!x.verify_seal());
    }
    // (what is local to this computer is not signed)
    let mut x = c.clone();
    x.invite_mode = InviteMode::Open;
    x.updated += 5;
    assert!(x.verify_seal());
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"name": "New name"}))
        .unwrap();
    assert!(!s.get(&id).unwrap().verify_seal());
    s.touch(&id).unwrap();
    assert!(s.get(&id).unwrap().verify_seal());
    assert_eq!(s.get(&id).unwrap().revision, 2);
}

#[test]
fn a_company_never_opened_stays_unsigned_through_changes() {
    let mut s = Store::default();
    let id = s.create("A").unwrap();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"description": "d"}))
        .unwrap();
    s.touch(&id).unwrap();
    assert_eq!(s.get(&id).unwrap().revision, 0);
    assert!(!s.get(&id).unwrap().verify_seal());
    assert!(s.seal(&id).is_err());
    assert!(s.rotate_code(&id, [1; 10]).is_err());
}

#[test]
fn the_key_and_the_code_are_made_once() {
    let (mut s, id) = owned();
    let code = s.secret(&id).unwrap().code.clone();
    let seed = s.secret(&id).unwrap().seed.clone();
    s.ensure_secret(&id, [7; 32], [7; 10]).unwrap();
    assert_eq!(s.secret(&id).unwrap().code, code);
    assert_eq!(s.secret(&id).unwrap().seed, seed);
    let new = s.rotate_code(&id, [3; 10]).unwrap();
    assert_ne!(new, code);
    assert_eq!(s.secret(&id).unwrap().code, new);
    assert!(s.remove(&id));
    assert!(s.secret(&id).is_none());
}

#[test]
fn keys_stay_out_of_what_the_page_and_the_exports_hold() {
    let (s, id) = owned();
    let page = serde_json::to_string(&s.companies).unwrap();
    assert!(!page.contains(&s.secret(&id).unwrap().seed));
    assert!(!page.contains(&s.secret(&id).unwrap().code));
    let file = s.get(&id).unwrap().export().unwrap();
    assert!(!file.contains(&s.secret(&id).unwrap().seed));
    assert!(!file.contains(&key(1).public()));
}

#[test]
fn an_import_is_a_company_of_its_own_without_the_people() {
    let (mut s, id) = owned();
    let mut host = host_of(&s, &id);
    host.handle("POST", "/hello", b"{}", 0);
    let c = s.get_mut(&id).unwrap();
    c.members.push(Member {
        key: key(2).public(),
        name: "Bob".into(),
        ..Default::default()
    });
    s.seal(&id).unwrap();
    let text = s.get(&id).unwrap().export().unwrap();
    let new = s.import(&text).unwrap();
    let n = s.get(&new).unwrap();
    assert!(n.members.is_empty());
    assert!(n.owner.is_empty() && n.signature.is_empty());
    assert_eq!(n.revision, 0);
    assert!(s.secret(&new).is_none());
    assert!(n.is_own());
}

#[test]
fn a_hand_made_signature_does_not_pass() {
    let mut s = Store::default();
    let id = s.create("A").unwrap();
    let c = s.get_mut(&id).unwrap();
    assert!(c.apply(&json!({"owner": "x"})).is_ok());
    c.owner = "zz".into();
    assert!(c.sanitize().is_err());
    c.owner = key(1).public();
    c.signature = "0".repeat(128);
    assert!(!c.verify_seal());
    c.signature = "xyz".into();
    assert!(c.sanitize().is_err());
}

#[test]
fn the_owner_approves_and_the_joiner_takes_the_company_home() {
    let (mut s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let (j, hello, reply) = ask(&mut host, 2, "Bob", &owner, 1000);
    assert_eq!(hello.name, "Grand Paris Bus");
    assert_eq!(hello.mode, InviteMode::Approve);
    let Reply::Pending(ticket) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!(
        poll(&mut host, &j, &hello, &owner, &ticket, 1001),
        Reply::Pending(String::new())
    );
    let w = host.waiting(1002);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].name, "Bob");
    assert_eq!(w[0].who, keys::member_id(&key(2).public()));
    host.decide(&ticket, Decision::Accept, 1003).unwrap();
    let Reply::Granted(g) = poll(&mut host, &j, &hello, &owner, &ticket, 1004) else {
        panic!()
    };
    let (company, membership) = *g;
    assert_eq!(company.members.len(), 1);
    assert_eq!(company.members[0].name, "Bob");
    assert_eq!(company.revision, 2);
    assert_eq!(membership.member, key(2).public());
    // the owner's computer keeps the new company
    let changed = host.take_changed().unwrap();
    assert!(host.take_changed().is_none());
    s.keep_signed(changed).unwrap();
    assert_eq!(s.get(&id).unwrap().members.len(), 1);
    // the member's computer keeps it joined
    let mut theirs = Store::default();
    let joined = theirs.keep_joined(company, membership).unwrap();
    let c = theirs.get(&joined).unwrap();
    assert!(!c.is_own());
    assert!(c.apply_check());
    // the ticket is spent
    assert_eq!(
        poll(&mut host, &j, &hello, &owner, &ticket, 1005),
        Reply::Refused("expired".into())
    );
}

trait OwnCheck {
    fn apply_check(&self) -> bool;
}
impl OwnCheck for Company {
    fn apply_check(&self) -> bool {
        let mut c = self.clone();
        c.apply(&json!({"name": "x"})).is_err() && c.set_logo(None).is_err() && c.export().is_err()
    }
}

#[test]
fn a_refusal_is_told_and_three_of_them_close_the_door() {
    let (s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    for round in 0..REFUSALS_MAX as u64 {
        let (j, hello, reply) = ask(&mut host, 2, "Bob", &owner, 1000 + round);
        let Reply::Pending(t) = reply else {
            panic!("{reply:?}")
        };
        host.decide(&t, Decision::Deny, 1000 + round).unwrap();
        assert_eq!(
            poll(&mut host, &j, &hello, &owner, &t, 1001 + round),
            Reply::Denied
        );
    }
    let (_, _, reply) = ask(&mut host, 2, "Bob", &owner, 1010);
    assert_eq!(reply, Reply::Refused("blocked".into()));
    // somebody else is not blocked
    let (_, _, reply) = ask(&mut host, 3, "Carol", &owner, 1010);
    assert!(matches!(reply, Reply::Pending(_)));
    // and the block ends
    let (_, _, reply) = ask(&mut host, 2, "Bob", &owner, 1010 + BLOCK_SECS + 1);
    assert!(matches!(reply, Reply::Pending(_)));
    assert!(host.take_changed().is_none());
}

#[test]
fn an_open_company_lets_whoever_has_the_code_in() {
    let (mut s, id) = owned();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"invite_mode": "open"}))
        .unwrap();
    s.touch(&id).unwrap();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let (_, hello, reply) = ask(&mut host, 2, "Bob", &owner, 1000);
    assert_eq!(hello.mode, InviteMode::Open);
    let Reply::Granted(g) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!(g.0.members.len(), 1);
    assert_eq!(g.0.invite_mode, InviteMode::Approve);
    assert!(host.take_changed().is_some());
    // asking again gives the certificate again, no second member
    let (_, _, again) = ask(&mut host, 2, "Bob", &owner, 1100);
    let Reply::Granted(g) = again else { panic!() };
    assert_eq!(g.0.members.len(), 1);
}

#[test]
fn a_host_that_is_not_the_owner_is_found_out() {
    let (s, id) = owned();
    let mut host = host_of(&s, &id);
    let j = Joiner::new(key(2), "Bob", [2; 16], &code());
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 0);
    assert!(j.check_hello(&body, None).is_ok());
    // the player has been in this company: another owner's key is none
    assert!(j.check_hello(&body, Some(&key(9).public())).is_err());
    assert!(j.check_hello(&body, Some(&key(1).public())).is_ok());
    // a host that does not know the code (the address service's stand-in) does not pass
    let stranger = Joiner::new(key(2), "Bob", [2; 16], &invite::code_from([4; 10]));
    assert!(stranger.check_hello(&body, None).is_err());
    // an old hello answered to another nonce does not pass
    let other = Joiner::new(key(2), "Bob", [3; 16], &code());
    assert!(other.check_hello(&body, None).is_err());
    // a hello with a changed company name does not pass its own signature
    let mut v: Value = serde_json::from_str(&body).unwrap();
    v["company"] = json!("other");
    assert!(j.check_hello(&v.to_string(), None).is_err());
    // a hello that names a key that did not sign it
    let mut v: Value = serde_json::from_str(&body).unwrap();
    v["owner"] = json!(key(9).public());
    assert!(j.check_hello(&v.to_string(), None).is_err());
    assert!(j.check_hello("{}", None).is_err());
    assert!(j.check_hello("nonsense", None).is_err());
}

#[test]
fn a_grant_that_is_not_the_owners_is_refused() {
    let (s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let (j, hello, _) = ask(&mut host, 2, "Bob", &owner, 1000);
    let good = {
        let (mut s2, id2) = (s.clone(), id.clone());
        let mut h2 = host_of(&s2, &id2);
        s2.get_mut(&id2)
            .unwrap()
            .apply(&json!({"invite_mode": "open"}))
            .unwrap();
        h2.update_company(s2.get(&id2).unwrap().clone());
        let mut h2 = Host::new(
            key(1),
            {
                let mut c = s2.get(&id2).unwrap().clone();
                c.invite_mode = InviteMode::Open;
                c
            },
            &code(),
            counter(50),
        );
        let (_, _, r) = ask(&mut h2, 2, "Bob", &owner, 5);
        let Reply::Granted(g) = r else {
            panic!("{r:?}")
        };
        *g
    };
    let text = |c: &Company, m: &Membership| {
        json!({"status": "granted", "company": c, "membership": m}).to_string()
    };
    let (c, m) = good;
    assert!(matches!(
        j.read(&text(&c, &m), &owner, &hello.company),
        Reply::Granted(_)
    ));
    // another company id
    assert_eq!(
        j.read(&text(&c, &m), &owner, "other"),
        Reply::Refused("bad".into())
    );
    // not the owner the joiner trusts
    assert_eq!(
        j.read(&text(&c, &m), &key(9).public(), &hello.company),
        Reply::Refused("bad".into())
    );
    // a company changed after signing
    let mut c2 = c.clone();
    c2.name = "Evil".into();
    assert_eq!(
        j.read(&text(&c2, &m), &owner, &hello.company),
        Reply::Refused("bad".into())
    );
    // a certificate of somebody else
    let mut m2 = m.clone();
    m2.member = key(5).public();
    assert_eq!(
        j.read(&text(&c, &m2), &owner, &hello.company),
        Reply::Refused("bad".into())
    );
    // a certificate signed by another key
    let forged = Membership::issue(&key(9), &c.id, &key(2).public(), "Bob", Role::Driver, 1);
    assert_eq!(
        j.read(&text(&c, &forged), &owner, &hello.company),
        Reply::Refused("bad".into())
    );
    // not even JSON, an error code, an unknown one
    assert_eq!(
        j.read("x", &owner, &hello.company),
        Reply::Refused("bad".into())
    );
    assert_eq!(
        j.read(r#"{"error":"busy"}"#, &owner, &hello.company),
        Reply::Refused("busy".into())
    );
    assert_eq!(
        j.read(r#"{"error":"<script>"}"#, &owner, &hello.company),
        Reply::Refused("bad".into())
    );
    assert_eq!(
        j.read(
            r#"{"status":"pending","ticket":"zz"}"#,
            &owner,
            &hello.company
        ),
        Reply::Refused("bad".into())
    );
}

#[test]
fn a_challenge_answers_once_and_expires() {
    let (s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let j = Joiner::new(key(2), "Bob", [2; 16], &code());
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 1000);
    let hello = j.check_hello(&body, Some(&owner)).unwrap();
    let join = j.join_body(&hello);
    let (code, _) = host.handle("POST", "/join", join.as_bytes(), 1000);
    assert_eq!(code, 200);
    // the same answer again is a challenge already used
    let (code, body) = host.handle("POST", "/join", join.as_bytes(), 1001);
    assert_eq!((code, body.as_str()), (410, r#"{"error":"expired"}"#));
    // a challenge that waited too long
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 2000);
    let hello = j.check_hello(&body, Some(&owner)).unwrap();
    let (code, _) = host.handle(
        "POST",
        "/join",
        j.join_body(&hello).as_bytes(),
        2000 + CHALLENGE_TTL + 1,
    );
    assert_eq!(code, 410);
}

#[test]
fn a_join_must_be_signed_by_the_key_it_names() {
    let (s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let j = Joiner::new(key(2), "Bob", [2; 16], &code());
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 0);
    let hello = j.check_hello(&body, Some(&owner)).unwrap();
    let mut v: Value = serde_json::from_str(&j.join_body(&hello)).unwrap();
    // a name changed after signing
    v["name"] = json!("Mallory");
    let (code, _) = host.handle("POST", "/join", v.to_string().as_bytes(), 0);
    assert_eq!(code, 400);
    // a key that is not the signer's
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 0);
    let hello = j.check_hello(&body, Some(&owner)).unwrap();
    let mut v: Value = serde_json::from_str(&j.join_body(&hello)).unwrap();
    v["key"] = json!(key(5).public());
    let (code, _) = host.handle("POST", "/join", v.to_string().as_bytes(), 0);
    assert_eq!(code, 400);
    assert!(host.waiting(0).is_empty());
}

#[test]
fn the_owner_cannot_ask_in_and_names_are_cleaned() {
    let (s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let (_, _, reply) = ask(&mut host, 1, "Me", &owner, 0);
    assert_eq!(reply, Reply::Refused("owner".into()));
    let (_, _, reply) = ask(&mut host, 2, "   ", &owner, 0);
    assert_eq!(reply, Reply::Refused("name".into()));
    let (_, _, reply) = ask(&mut host, 3, &"x".repeat(MEMBER_NAME_MAX + 1), &owner, 0);
    assert_eq!(reply, Reply::Refused("name".into()));
    let (_, _, reply) = ask(&mut host, 4, "Eve\u{202e}x", &owner, 0);
    assert!(matches!(reply, Reply::Pending(_)));
    assert_eq!(host.waiting(0)[0].name, "Evex");
}

#[test]
fn the_door_holds_only_so_many_waiting() {
    let (s, id) = owned();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    for n in 0..PENDING_MAX as u8 {
        let (_, _, r) = ask(&mut host, 10 + n, "P", &owner, 0);
        assert!(matches!(r, Reply::Pending(_)));
    }
    let (_, _, r) = ask(&mut host, 99, "Late", &owner, 0);
    assert_eq!(r, Reply::Refused("busy".into()));
    // the same one asking twice has one place
    let (_, _, r) = ask(&mut host, 10, "P", &owner, 1);
    assert!(matches!(r, Reply::Pending(_)));
    assert_eq!(host.waiting(1).len(), PENDING_MAX);
    // they wait only so long
    assert!(host.waiting(REQUEST_TTL + 5).is_empty());
}

#[test]
fn challenges_are_not_handed_out_without_end() {
    let (s, id) = owned();
    let mut host = host_of(&s, &id);
    let body = Joiner::new(key(2), "B", [2; 16], &code()).hello_body();
    for _ in 0..CHALLENGES_MAX {
        assert_eq!(host.handle("POST", "/hello", body.as_bytes(), 0).0, 200);
    }
    assert_eq!(host.handle("POST", "/hello", body.as_bytes(), 0).0, 429);
    assert_eq!(
        host.handle("POST", "/hello", body.as_bytes(), CHALLENGE_TTL + 1)
            .0,
        200
    );
}

#[test]
fn the_host_turns_away_what_is_not_a_request() {
    let (s, id) = owned();
    let mut host = host_of(&s, &id);
    assert_eq!(host.handle("GET", "/", b"", 0).0, 200);
    assert_eq!(host.handle("GET", "/hello", b"", 0).0, 405);
    assert_eq!(host.handle("POST", "/nothing", b"{\"v\":1}", 0).0, 404);
    assert_eq!(host.handle("POST", "/hello", b"not json", 0).0, 400);
    assert_eq!(
        host.handle("POST", "/hello", &vec![b' '; BODY_MAX + 1], 0)
            .0,
        413
    );
    assert_eq!(
        host.handle(
            "POST",
            "/hello",
            br#"{"v":2,"nonce":"00000000000000000000000000000000"}"#,
            0
        )
        .0,
        400
    );
    assert_eq!(
        host.handle("POST", "/hello", br#"{"v":1,"nonce":"zz"}"#, 0)
            .0,
        400
    );
    assert_eq!(
        host.handle("POST", "/poll", br#"{"v":1,"ticket":"00"}"#, 0)
            .0,
        410
    );
}

#[test]
fn a_member_is_taken_out_and_the_company_signed_again() {
    let (mut s, id) = owned();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"invite_mode": "open"}))
        .unwrap();
    s.touch(&id).unwrap();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    ask(&mut host, 2, "Bob", &owner, 0);
    host.take_changed();
    let before = host.company().revision;
    assert!(host.remove_member(&key(2).public()));
    assert!(!host.remove_member(&key(2).public()));
    assert_eq!(host.company().revision, before + 1);
    assert!(host.company().verify_seal());
    assert!(host.company().members.is_empty());
    assert!(host.take_changed().is_some());
}

#[test]
fn the_stored_company_is_replaced_only_by_the_owners_newer_one() {
    let (mut s, id) = owned();
    let old = s.get(&id).unwrap().clone();
    let mut newer = old.clone();
    newer.name = "Newer".into();
    newer.seal(&s.key_of(&id).unwrap());
    s.keep_signed(newer.clone()).unwrap();
    assert_eq!(s.get(&id).unwrap().name, "Newer");
    // an older revision does not come back
    assert!(s.keep_signed(old).is_err());
    // one signed by another key does not
    let mut evil = newer.clone();
    evil.seal(&key(9));
    assert!(s.keep_signed(evil).is_err());
    // an unsigned change does not
    let mut unsigned = newer;
    unsigned.name = "x".into();
    assert!(s.keep_signed(unsigned).is_err());
}

#[test]
fn a_joined_company_needs_the_owners_signatures_and_keeps_the_newer() {
    let (mut s, id) = owned();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"invite_mode": "open"}))
        .unwrap();
    s.touch(&id).unwrap();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let (_, _, r) = ask(&mut host, 2, "Bob", &owner, 0);
    let Reply::Granted(g) = r else { panic!() };
    let (c, m) = *g;
    let mut theirs = Store::default();
    let mut tampered = c.clone();
    tampered.name = "Evil".into();
    assert!(theirs.keep_joined(tampered, m.clone()).is_err());
    let mut other = m.clone();
    other.company = "x".into();
    assert!(theirs.keep_joined(c.clone(), other).is_err());
    let joined = theirs.keep_joined(c.clone(), m.clone()).unwrap();
    assert_eq!(
        theirs
            .get(&joined)
            .unwrap()
            .membership
            .as_ref()
            .unwrap()
            .member,
        key(2).public()
    );
    // the same again replaces; an older one does not
    theirs.keep_joined(c.clone(), m.clone()).unwrap();
    let mut older = c.clone();
    older.revision = 0;
    assert!(theirs.keep_joined(older, m.clone()).is_err());
    // a company that is the player's own is never taken over
    assert!(s.keep_joined(c, m).is_err());
    // it survives the file: the certificate holds after being read back
    let p = std::env::temp_dir().join(format!("omsi-company-{}-joined", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    let file = p.join("companies.json");
    save_to(&file, &theirs).unwrap();
    let back = load_from(&file).unwrap();
    assert!(back.get(&joined).unwrap().membership.is_some());
    assert!(back.get(&joined).unwrap().verify_seal());
}

#[test]
fn http_requests_are_read_and_answers_written() {
    use super::http::{self, Parse};
    let body = br#"{"v":1,"nonce":"00"}"#;
    let req = format!(
        "POST /hello?x=1 HTTP/1.1\r\nHost: a.trycloudflare.com\r\nContent-Type: application/json\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    let mut all = req.clone().into_bytes();
    // not all of it yet: the head, then part of the body
    assert_eq!(http::parse(&all[..10]), Parse::More);
    assert_eq!(http::parse(&all), Parse::More);
    all.extend_from_slice(&body[..5]);
    assert_eq!(http::parse(&all), Parse::More);
    all.extend_from_slice(&body[5..]);
    // (more bytes than the length says are not read)
    all.extend_from_slice(b"EXTRA");
    let Parse::Done {
        method,
        path,
        body: got,
    } = http::parse(&all)
    else {
        panic!()
    };
    assert_eq!((method.as_str(), path.as_str()), ("POST", "/hello"));
    assert_eq!(got, body);
    // a request with no body
    let Parse::Done { method, body, .. } = http::parse(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n") else {
        panic!()
    };
    assert_eq!(method, "GET");
    assert!(body.is_empty());
    // what is turned away
    assert_eq!(http::parse(b"GET /\r\n\r\n"), Parse::Bad(400));
    assert_eq!(http::parse(b"GET / FTP/1\r\n\r\n"), Parse::Bad(400));
    assert_eq!(http::parse(b"GET x HTTP/1.1\r\n\r\n"), Parse::Bad(400));
    assert_eq!(
        http::parse(b"GET / HTTP/1.1 extra\r\n\r\n"),
        Parse::Bad(400)
    );
    assert_eq!(
        http::parse(b"GET / HTTP/1.1\r\nbroken header\r\n\r\n"),
        Parse::Bad(400)
    );
    assert_eq!(
        http::parse(b"POST / HTTP/1.1\r\nContent-Length: x\r\n\r\n"),
        Parse::Bad(400)
    );
    assert_eq!(
        http::parse(b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"),
        Parse::Bad(501)
    );
    let big = format!(
        "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        BODY_MAX + 1
    );
    assert_eq!(http::parse(big.as_bytes()), Parse::Bad(413));
    assert_eq!(
        http::parse(&vec![b'a'; http::HEAD_MAX + 1]),
        Parse::Bad(431)
    );
    assert_eq!(
        http::parse(b"GET / HTTP/1.1\r\n\xff\xfe\r\n\r\n"),
        Parse::Bad(400)
    );
    let out = String::from_utf8(http::response(200, "{}")).unwrap();
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(out.contains("Content-Length: 2\r\n"));
    assert!(out.ends_with("\r\n\r\n{}"));
    assert!(
        String::from_utf8(http::refusal(413))
            .unwrap()
            .contains("413 Payload Too Large")
    );
}

#[test]
fn the_players_own_key_is_made_once() {
    let mut s = Store::default();
    let a = s.member_key([5; 32]);
    let b = s.member_key([6; 32]);
    assert_eq!(a.public(), b.public());
    // the page never holds it
    let page = serde_json::to_string(&s.companies).unwrap();
    assert!(!page.contains(&s.member_seed));
    let mut other = Store::default();
    assert_ne!(other.member_key([6; 32]).public(), a.public());
}

#[test]
fn a_host_proves_the_code_again_after_it_changes() {
    let (s, id) = owned();
    let mut host = host_of(&s, &id);
    let j = Joiner::new(key(2), "Bob", [2; 16], &code());
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 0);
    assert!(j.check_hello(&body, None).is_ok());
    host.set_code(&invite::code_from([4; 10]));
    let (_, body) = host.handle("POST", "/hello", j.hello_body().as_bytes(), 0);
    assert!(j.check_hello(&body, None).is_err());
    let new = Joiner::new(key(2), "Bob", [2; 16], &invite::code_from([4; 10]));
    assert!(new.check_hello(&body, None).is_ok());
}

#[test]
fn a_member_is_taken_out_of_a_closed_company_and_a_stranger_cannot_replace_it() {
    let (mut s, id) = owned();
    s.get_mut(&id).unwrap().members.push(Member {
        key: key(2).public(),
        name: "Bob".into(),
        ..Default::default()
    });
    s.seal(&id).unwrap();
    let rev = s.get(&id).unwrap().revision;
    assert!(s.remove_member(&id, &key(2).public()).unwrap());
    assert!(!s.remove_member(&id, &key(2).public()).unwrap());
    assert_eq!(s.get(&id).unwrap().revision, rev + 1);
    assert!(s.get(&id).unwrap().verify_seal());
    assert!(s.remove_member("nothing", "x").is_err());
    // a company of the same id signed by another owner does not replace a joined one
    let owner = s.get(&id).unwrap().owner.clone();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"invite_mode": "open"}))
        .unwrap();
    let mut host = host_of(&s, &id);
    let (_, _, r) = ask(&mut host, 2, "Bob", &owner, 0);
    let Reply::Granted(g) = r else { panic!() };
    let (c, m) = *g;
    let mut theirs = Store::default();
    theirs.keep_joined(c.clone(), m).unwrap();
    let mut forged = c.clone();
    forged.name = "Forged".into();
    forged.revision = 99;
    forged.seal(&key(9));
    let m2 = Membership::issue(
        &key(9),
        &forged.id,
        &key(2).public(),
        "Bob",
        Role::Driver,
        1,
    );
    assert!(theirs.keep_joined(forged, m2).is_err());
    assert_eq!(theirs.get(&c.id).unwrap().name, "Grand Paris Bus");
}

#[test]
fn the_owner_gives_a_member_a_line_and_a_bus() {
    let (mut s, id) = owned();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({
            "fleet": [{"bus": "Vehicles/a/a.bus", "paint": "Red", "number": "7"}],
            "lines": [{"map": "maps/Grundorf", "line": "42", "days": 31, "start": 360, "end": 1320}],
            "invite_mode": "open"
        }))
        .unwrap();
    s.touch(&id).unwrap();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    ask(&mut host, 2, "Bob", &owner, 0);
    s.keep_signed(host.take_changed().unwrap()).unwrap();
    let bob = key(2).public();
    let (line, bus) = {
        let c = s.get(&id).unwrap();
        (c.lines[0].id.clone(), c.fleet[0].id.clone())
    };
    let before = s.get(&id).unwrap().revision;
    s.assign(&id, &bob, &line, &bus).unwrap();
    let c = s.get(&id).unwrap();
    assert_eq!(c.revision, before + 1);
    assert!(c.verify_seal());
    let given = c.given_to(&bob);
    assert_eq!(given.line.unwrap().line, "42");
    assert_eq!(given.bus.unwrap().number, "7");
    // somebody who is not a member was given nothing
    let none = c.given_to(&key(9).public());
    assert!(none.line.is_none() && none.bus.is_none());
    // refused: another company's ids, a stranger, an unknown line
    assert!(s.assign(&id, &bob, "nope", "").is_err());
    assert!(s.assign(&id, &bob, "", "nope").is_err());
    assert!(s.assign(&id, &key(9).public(), &line, &bus).is_err());
    assert!(s.assign("nothing", &bob, "", "").is_err());
    // taken back
    s.assign(&id, &bob, "", "").unwrap();
    assert!(s.get(&id).unwrap().given_to(&bob).bus.is_none());
    // a line taken out of the company leaves the member with none of it
    s.assign(&id, &bob, &line, "").unwrap();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"lines": []}))
        .unwrap();
    assert!(s.get(&id).unwrap().given_to(&bob).line.is_none());
}

#[test]
fn a_company_signed_before_assignments_still_holds() {
    let (mut s, id) = owned();
    s.get_mut(&id).unwrap().members.push(Member {
        key: key(2).public(),
        name: "Bob".into(),
        ..Default::default()
    });
    s.seal(&id).unwrap();
    // (an empty assignment is not written: the signed text is what it was)
    let text = serde_json::to_string(&s.get(&id).unwrap().members).unwrap();
    assert!(!text.contains("assignment"));
    assert!(s.get(&id).unwrap().verify_seal());
}

#[test]
fn a_joined_company_cannot_be_given_assignments() {
    let (mut s, id) = owned();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({"invite_mode": "open"}))
        .unwrap();
    s.touch(&id).unwrap();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    let (_, _, r) = ask(&mut host, 2, "Bob", &owner, 0);
    let Reply::Granted(g) = r else { panic!() };
    let (c, m) = *g;
    let mut theirs = Store::default();
    let joined = theirs.keep_joined(c, m).unwrap();
    assert!(theirs.assign(&joined, &key(2).public(), "", "").is_err());
}

/// An owned open company with Bob (key 2) let in, given line "42" and bus "7"; returns the
/// store, the company's id and the company as the owner signed it.
fn staffed() -> (Store, String, Company) {
    let (mut s, id) = owned();
    s.get_mut(&id)
        .unwrap()
        .apply(&json!({
            "fleet": [{"bus": "Vehicles/a/a.bus", "paint": "Red", "number": "7"}],
            "lines": [{"map": "maps/Grundorf", "line": "42", "days": 31, "start": 360, "end": 1320}],
            "invite_mode": "open"
        }))
        .unwrap();
    s.touch(&id).unwrap();
    let owner = s.get(&id).unwrap().owner.clone();
    let mut host = host_of(&s, &id);
    ask(&mut host, 2, "Bob", &owner, 0);
    s.keep_signed(host.take_changed().unwrap()).unwrap();
    let (line, bus) = {
        let c = s.get(&id).unwrap();
        (c.lines[0].id.clone(), c.fleet[0].id.clone())
    };
    s.assign(&id, &key(2).public(), &line, &bus).unwrap();
    let c = s.get(&id).unwrap().clone();
    (s, id, c)
}

fn say(o: Outcome) -> String {
    match o {
        Outcome::Say(t) => t,
        other => panic!("{other:?}"),
    }
}

/// Walks the player through the door as a real game would; returns what the host answered.
fn walk(gate: &mut gate::Gate, k: &keys::Key, company: &str, peer: u32, now: u64) -> Outcome {
    let pass = gate::Pass { company, key: k };
    let asked = say(gate.command(peer, &pass.hello(), now, [7; 16]));
    let [a, b] = pass.answer(&asked, peer).expect("an answer");
    assert!(a.len() <= 160 && b.len() <= 160);
    assert_eq!(gate.command(peer, &a, now, [0; 16]), gate::Outcome::Quiet);
    gate.command(peer, &b, now, [0; 16])
}

use super::gate::{self, Outcome};

#[test]
fn a_member_proves_their_key_and_is_given_what_the_company_says() {
    let (_, id, c) = staffed();
    let mut gate = gate::Gate::new(c).expect("signed");
    let out = walk(&mut gate, &key(2), &id, 5, 100);
    let Outcome::In(text, a) = out else {
        panic!("{out:?}")
    };
    assert_eq!(text, "company-ok Bob");
    assert!(!a.owner);
    assert!(!a.line.is_empty() && !a.bus.is_empty());
    let g = gate.given(5).unwrap();
    assert_eq!(g.line.unwrap().line, "42");
    assert_eq!(g.bus.unwrap().number, "7");
    // gone with the player
    gate.left(5);
    assert!(gate.admitted(5).is_none());
}

#[test]
fn the_owner_is_let_in_with_nothing_given() {
    let (s, id, c) = staffed();
    let owner = s.key_of(&id).unwrap();
    let mut gate = gate::Gate::new(c).unwrap();
    let Outcome::In(_, a) = walk(&mut gate, &owner, &id, 3, 0) else {
        panic!()
    };
    assert!(a.owner && a.line.is_empty() && a.bus.is_empty());
}

#[test]
fn strangers_and_other_companies_are_turned_away() {
    let (_, id, c) = staffed();
    let mut gate = gate::Gate::new(c).unwrap();
    // a key the company does not list
    let pass = gate::Pass {
        company: &id,
        key: &key(9),
    };
    assert!(say(gate.command(4, &pass.hello(), 0, [1; 16])).starts_with("company-no"));
    // another company's id
    let pass = gate::Pass {
        company: "other",
        key: &key(2),
    };
    assert!(say(gate.command(4, &pass.hello(), 0, [1; 16])).starts_with("company-no"));
    // not a key at all, and words that are not the door's
    assert!(
        say(gate.command(4, &format!("company-hi {id} nope"), 0, [1; 16]))
            .starts_with("company-no")
    );
    assert_eq!(gate.command(4, "chat hello", 0, [1; 16]), Outcome::Quiet);
    assert!(gate.admitted(4).is_none());
}

#[test]
fn an_answer_is_for_one_seat_one_asking_and_one_key() {
    let (_, id, c) = staffed();
    let mut gate = gate::Gate::new(c).unwrap();
    let k = key(2);
    let pass = gate::Pass {
        company: &id,
        key: &k,
    };
    let asked = say(gate.command(5, &pass.hello(), 0, [7; 16]));
    // the answer was made for seat 6: a player at seat 5 cannot use it
    let [a, b] = pass.answer(&asked, 6).unwrap();
    gate.command(5, &a, 0, [0; 16]);
    assert!(say(gate.command(5, &b, 0, [0; 16])).starts_with("company-no"));
    assert!(gate.admitted(5).is_none());
    // a signature of another key over the right words
    let asked = say(gate.command(5, &pass.hello(), 0, [8; 16]));
    let thief = gate::Pass {
        company: &id,
        key: &key(9),
    };
    let [a, b] = thief.answer(&asked, 5).unwrap();
    gate.command(5, &a, 0, [0; 16]);
    assert!(say(gate.command(5, &b, 0, [0; 16])).starts_with("company-no"));
    // the answer to the old asking does not pass the new one
    let first = say(gate.command(5, &pass.hello(), 0, [1; 16]));
    let old = pass.answer(&first, 5).unwrap();
    let _second = say(gate.command(5, &pass.hello(), 0, [2; 16]));
    gate.command(5, &old[0], 0, [0; 16]);
    assert!(say(gate.command(5, &old[1], 0, [0; 16])).starts_with("company-no"));
    // an answer with nobody asking, a second half alone, and one that came too late
    assert!(
        say(gate.command(
            6,
            "company-sig 1 ".to_string().as_str().trim_end(),
            0,
            [0; 16]
        ))
        .starts_with("company-no")
    );
    let asked = say(gate.command(7, &pass.hello(), 0, [3; 16]));
    let [a, b] = pass.answer(&asked, 7).unwrap();
    gate.command(7, &a, gate::ASK_TTL + 5, [0; 16]);
    assert!(say(gate.command(7, &b, gate::ASK_TTL + 5, [0; 16])).starts_with("company-no"));
}

#[test]
fn the_pass_does_not_answer_what_the_host_did_not_ask() {
    let k = key(2);
    let pass = gate::Pass {
        company: "c",
        key: &k,
    };
    assert!(pass.answer("company-ask zz", 1).is_none());
    assert!(pass.answer("company-ask 00", 1).is_none());
    assert!(pass.answer("hello", 1).is_none());
    assert!(pass.hello().len() <= 160);
}

#[test]
fn a_member_taken_out_leaves_and_a_changed_assignment_is_given_again() {
    let (mut s, id, c) = staffed();
    let mut gate = gate::Gate::new(c).unwrap();
    walk(&mut gate, &key(2), &id, 5, 0);
    // the owner takes the bus away: the next company says none
    s.assign(&id, &key(2).public(), "", "").unwrap();
    let gone = gate.update(s.get(&id).unwrap().clone());
    assert!(gone.is_empty());
    assert!(gate.admitted(5).unwrap().bus.is_empty());
    // the owner takes the member out: the door sends them away
    s.remove_member(&id, &key(2).public()).unwrap();
    let gone = gate.update(s.get(&id).unwrap().clone());
    assert_eq!(gone, vec![5]);
    assert!(gate.admitted(5).is_none());
    // a company that is not the owner's (or is another) is not taken
    let mut forged = s.get(&id).unwrap().clone();
    forged.name = "Other".into();
    assert!(gate.update(forged).is_empty());
    assert_eq!(gate.company().name, s.get(&id).unwrap().name);
}

#[test]
fn a_gate_needs_a_company_signed_by_its_owner() {
    let (_, _, mut c) = staffed();
    c.name = "Changed after signing".into();
    assert!(gate::Gate::new(c).is_none());
    let (mut s, _) = owned();
    let id = s.create("Never opened").unwrap();
    assert!(gate::Gate::new(s.get(&id).unwrap().clone()).is_none());
}

#[test]
fn a_member_keeps_the_code_they_came_in_with_to_ask_again() {
    let (s, id, c) = staffed();
    let m = Membership::issue(
        &s.key_of(&id).unwrap(),
        &id,
        &key(2).public(),
        "Bob",
        Role::Driver,
        1,
    );
    let mut theirs = Store::default();
    let joined = theirs.keep_joined(c, m).unwrap();
    assert!(theirs.invite_of(&joined).is_none());
    theirs.remember_invite(&joined, "EMP-AAAA-BBBB-CCCC-DDDD");
    let (code, name) = theirs.invite_of(&joined).unwrap();
    assert_eq!(
        (code.as_str(), name.as_str()),
        ("EMP-AAAA-BBBB-CCCC-DDDD", "Bob")
    );
    // one code a company; a company that is not one joined keeps none; leaving forgets it
    theirs.remember_invite(&joined, "EMP-ZZZZ-BBBB-CCCC-DDDD");
    assert_eq!(theirs.invites.len(), 1);
    theirs.remember_invite("nothing", "EMP-AAAA-BBBB-CCCC-DDDD");
    assert_eq!(theirs.invites.len(), 1);
    assert!(theirs.remove(&joined));
    assert!(theirs.invites.is_empty());
    // the code stays out of a debug print
    let shown = format!(
        "{:?}",
        Invite {
            id: "x".into(),
            code: "secret".into()
        }
    );
    assert!(!shown.contains("secret"));
}

#[test]
fn a_shift_is_kept_signed_and_told_in_words() {
    let (mut s, id, _) = staffed();
    let bob = key(2).public();
    let before = s.get(&id).unwrap().revision;
    // Monday to Friday, 06:00 to 14:00
    s.set_shift(&id, &bob, 0b0011111, 360, 840).unwrap();
    let c = s.get(&id).unwrap();
    assert_eq!(c.revision, before + 1);
    assert!(c.verify_seal());
    let a = &c.members.iter().find(|m| m.key == bob).unwrap().assignment;
    let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    assert_eq!(a.shift_text(&names), "Mon-Fri 06:00-14:00");
    // the line and the bus given before stay
    assert!(!a.line.is_empty() && !a.bus.is_empty());
    // days that are not in a row are listed; none is no shift
    s.set_shift(&id, &bob, 0b1010001, 0, 1439).unwrap();
    let a = &s.get(&id).unwrap().members[0].assignment;
    assert_eq!(a.shift_text(&names), "Mon, Fri, Sun 00:00-23:59");
    s.set_shift(&id, &bob, 0, 300, 400).unwrap();
    let a = &s.get(&id).unwrap().members[0].assignment;
    assert_eq!((a.days, a.start, a.end), (0, 0, 0));
    assert_eq!(a.shift_text(&names), "");
    // minutes past the day are cut; a stranger and a joined company are refused
    s.set_shift(&id, &bob, 1, 5000, 9000).unwrap();
    assert_eq!(s.get(&id).unwrap().members[0].assignment.end, 1439);
    assert!(s.set_shift(&id, &key(9).public(), 1, 0, 60).is_err());
    assert!(s.set_shift("nothing", &bob, 1, 0, 60).is_err());
}

#[test]
fn a_company_signed_without_shifts_still_holds_after_they_were_added() {
    let (mut s, id, _) = staffed();
    let text = serde_json::to_string(&s.get(&id).unwrap().members).unwrap();
    // (a shift not given is not written, so what was signed before is what is signed now)
    assert!(!text.contains("\"days\"") && !text.contains("\"start\""));
    s.set_shift(&id, &key(2).public(), 1, 60, 120).unwrap();
    let text = serde_json::to_string(&s.get(&id).unwrap().members).unwrap();
    assert!(text.contains("\"days\":1"));
}

#[test]
fn a_host_writes_down_what_it_saw_of_its_members() {
    let (mut s, id, _) = staffed();
    let bob = key(2).public();
    s.record_visit(&id, &bob, true, 0, 1000);
    s.record_visit(&id, &bob, false, 600, 1600);
    s.record_visit(&id, &bob, true, 0, 5000);
    s.record_visit(&id, &bob, false, 60, 5060);
    let v = s.visits_of(&id);
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].sessions, v[0].seconds, v[0].last), (2, 660, 5060));
    // the owner, a stranger and a company that is not here are not written down
    let owner = s.get(&id).unwrap().owner.clone();
    s.record_visit(&id, &owner, true, 5, 1);
    s.record_visit(&id, &key(9).public(), true, 5, 1);
    s.record_visit("nothing", &bob, true, 5, 1);
    assert_eq!(s.visits_of(&id).len(), 1);
    // it never reaches the page's company, the export or the signed text
    let text = serde_json::to_string(&s.get(&id).unwrap()).unwrap();
    assert!(!text.contains("seconds") && !text.contains("sessions"));
    // taking the company away takes what was seen of it
    assert!(s.remove(&id));
    assert!(s.history.is_empty());
}

#[test]
fn a_member_is_welcomed_with_what_the_owner_gave_them() {
    let (mut s, id, _) = staffed();
    let bob = key(2).public();
    s.set_shift(&id, &bob, 0b0011111, 360, 840).unwrap();
    let c = s.get(&id).unwrap();
    let text = gate::welcome(c, &bob).unwrap();
    assert!(text.starts_with("Grand Paris Bus: line 42"), "{text}");
    assert!(text.contains("bus a.bus #7") && text.contains("shift Mon-Fri 06:00-14:00"));
    assert!(text.chars().count() <= 120);
    // nobody who is not a member, and a member given nothing, is told anything
    assert!(gate::welcome(c, &key(9).public()).is_none());
    s.assign(&id, &bob, "", "").unwrap();
    s.set_shift(&id, &bob, 0, 0, 0).unwrap();
    assert!(gate::welcome(s.get(&id).unwrap(), &bob).is_none());
}

#[test]
fn visits_are_written_into_the_file() {
    let dir = std::env::temp_dir().join(format!("omsi-company-visits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("companies.json");
    let (s, id, _) = staffed();
    save_to(&path, &s).unwrap();
    let bob = key(2).public();
    record_visits_in(&path, &id, &[(bob.clone(), true, 0)]).unwrap();
    record_visits_in(&path, &id, &[(bob.clone(), false, 90)]).unwrap();
    let back = load_from(&path).unwrap();
    let v = back.visits_of(&id);
    assert_eq!((v[0].sessions, v[0].seconds), (1, 90));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn launcher_edits_and_host_visits_from_two_processes_are_preserved() {
    const WORKER: &str = "OMSI_COMPANY_CONCURRENT_WORKER";
    if let Ok(spec) = std::env::var(WORKER) {
        let (kind, path, id) = serde_json::from_str::<(String, String, String)>(&spec).unwrap();
        let path = std::path::Path::new(&path);
        for i in 0..12 {
            if kind == "host" {
                record_visits_in(path, &id, &[(key(2).public(), true, 30)]).unwrap();
            } else {
                update_in(path, |store| {
                    store.get_mut(&id).unwrap().description = format!("edit {i}");
                    Ok(())
                })
                .unwrap();
            }
        }
        return;
    }
    let dir = std::env::temp_dir().join(format!("omsi-company-writers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("companies.json");
    let (store, id, _) = staffed();
    save_to(&path, &store).unwrap();
    let exe = std::env::current_exe().unwrap();
    let spawn = |kind| {
        std::process::Command::new(&exe)
            .args([
                "--exact",
                "join_tests::launcher_edits_and_host_visits_from_two_processes_are_preserved",
            ])
            .env(
                WORKER,
                serde_json::to_string(&(kind, path.to_string_lossy(), &id)).unwrap(),
            )
            .spawn()
            .unwrap()
    };
    let mut host = spawn("host");
    let mut launcher = spawn("launcher");
    assert!(host.wait().unwrap().success());
    assert!(launcher.wait().unwrap().success());
    let back = load_from(&path).unwrap();
    assert_eq!(back.visits_of(&id)[0].sessions, 12);
    assert_eq!(back.visits_of(&id)[0].seconds, 360);
    assert_eq!(back.get(&id).unwrap().description, "edit 11");
    let _ = std::fs::remove_dir_all(&dir);
}
