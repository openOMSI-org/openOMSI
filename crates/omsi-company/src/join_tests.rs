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
