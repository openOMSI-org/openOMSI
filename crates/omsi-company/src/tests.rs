use super::*;
use serde_json::json;

/// A 1x1 PNG.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("omsi-company-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join("companies.json")
}

fn png_header(w: u32, h: u32, extra: usize) -> String {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    b.extend(b"IHDR");
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend(vec![0u8; extra]);
    base64::encode(&b)
}

#[test]
fn base64_round_trips() {
    for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
        let e = base64::encode(data);
        if data.is_empty() {
            assert_eq!(base64::decode(&e), None);
        } else {
            assert_eq!(base64::decode(&e).unwrap(), data);
        }
    }
    assert_eq!(base64::encode(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64::decode("Zm9v\nYmFy"), None);
    assert_eq!(base64::decode("Zm=vYmFy"), None);
    assert_eq!(base64::decode("Zm9vYg=a"), None);
}

#[test]
fn new_company_has_a_clean_name_and_an_id() {
    let c = Company::new("  Grand   Paris\u{200b} Bus  ").unwrap();
    assert_eq!(c.name, "Grand Paris Bus");
    assert_eq!(c.id.len(), 16);
    assert_eq!(c.color, DEFAULT_COLOR);
    assert!(Company::new("   ").is_err());
    assert!(Company::new(&"a".repeat(NAME_MAX + 1)).is_err());
    assert!(Company::new(&"a".repeat(NAME_MAX)).is_ok());
    assert_ne!(Company::new("a").unwrap().id, Company::new("a").unwrap().id);
}

#[test]
fn names_lose_hidden_and_direction_characters() {
    let c = Company::new("Evil\u{202e}gnp.exe\u{feff}\n\tCo").unwrap();
    assert_eq!(c.name, "Evilgnp.exe Co");
}

#[test]
fn logo_is_checked() {
    assert_eq!(check_logo(PIXEL).unwrap(), (1, 1));
    assert!(check_logo("").is_err());
    assert!(check_logo("not base64!").is_err());
    assert!(check_logo(&base64::encode(b"GIF89a-not-a-png-at-all-here")).is_err());
    // A plausible IHDR is not enough: the PNG must contain a valid image stream and IEND.
    assert!(check_logo(&png_header(256, 256, 0)).is_err());
    assert!(check_logo(&png_header(257, 10, 0)).is_err());
    assert!(check_logo(&png_header(0, 10, 0)).is_err());
    assert!(check_logo(&png_header(10, 10, LOGO_MAX_BYTES)).is_err());
}

#[test]
fn set_logo_keeps_the_old_one_when_the_new_is_wrong() {
    let mut c = Company::new("A").unwrap();
    c.set_logo(Some(PIXEL)).unwrap();
    assert!(c.set_logo(Some("AAAA")).is_err());
    assert_eq!(c.logo.as_deref(), Some(PIXEL));
    c.set_logo(None).unwrap();
    assert_eq!(c.logo, None);
}

#[test]
fn colour_is_normalised() {
    let mut c = Company::new("A").unwrap();
    c.apply(&json!({"color": "#AABBCC"})).unwrap();
    assert_eq!(c.color, "#aabbcc");
    c.apply(&json!({"color": "red"})).unwrap();
    assert_eq!(c.color, DEFAULT_COLOR);
}

#[test]
fn fleet_takes_the_fields_and_gives_ids() {
    let mut c = Company::new("A").unwrap();
    c.apply(&json!({"fleet": [
        {"bus": "Vehicles\\MAN_SD200\\MAN_SD77.bus", "paint": "Red", "number": "101", "name": "Alpha"},
        {"bus": "Vehicles/Citaro/citaro.bus", "number": ""}
    ]}))
    .unwrap();
    assert_eq!(c.fleet.len(), 2);
    assert_eq!(c.fleet[0].bus, "Vehicles/MAN_SD200/MAN_SD77.bus");
    assert_eq!(c.fleet[0].number, "101");
    assert!(!c.fleet[0].id.is_empty() && c.fleet[0].id != c.fleet[1].id);
}

#[test]
fn fleet_drops_unusable_buses_and_paths_that_leave_the_folder() {
    let mut c = Company::new("A").unwrap();
    c.apply(&json!({"fleet": [
        {"bus": ""}, {"bus": "../../Windows/x.bus"}, {"bus": "/etc/x.bus"}, {"bus": "C:/x.bus"},
        {"bus": "Vehicles/ok/ok.bus"}
    ]}))
    .unwrap();
    assert_eq!(c.fleet.len(), 1);
    assert_eq!(c.fleet[0].bus, "Vehicles/ok/ok.bus");
}

#[test]
fn two_buses_never_share_a_fleet_number() {
    let mut c = Company::new("A").unwrap();
    c.apply(&json!({"fleet": [{"bus": "a.bus", "number": "7"}]}))
        .unwrap();
    let before = c.clone();
    assert!(
        c.apply(
            &json!({"fleet": [{"bus": "a.bus", "number": "7"}, {"bus": "b.bus", "number": "7"}]})
        )
        .is_err()
    );
    // (a change that is wrong leaves the company as it was)
    assert_eq!(c, before);
    // (two with none is no clash)
    c.apply(&json!({"fleet": [{"bus": "a.bus"}, {"bus": "b.bus"}]}))
        .unwrap();
}

#[test]
fn lines_are_checked() {
    let mut c = Company::new("A").unwrap();
    c.apply(&json!({"lines": [
        {"map": "maps/Grundorf", "line": "42", "tour": "", "days": 31, "start": 300, "end": 1500},
        {"line": "", "days": 1},
        {"line": "7", "days": 0},
        {"line": "8", "days": 255, "start": 2000, "end": 30}
    ]}))
    .unwrap();
    assert_eq!(c.lines.len(), 2);
    assert_eq!(c.lines[0].end, 1439);
    assert_eq!(c.lines[1].days, 127);
    assert_eq!(c.lines[1].start, 1439);
}

#[test]
fn too_many_entries_is_an_error() {
    let mut c = Company::new("A").unwrap();
    let many: Vec<_> = (0..FLEET_MAX + 1)
        .map(|i| json!({"bus": format!("b{i}.bus")}))
        .collect();
    assert!(c.apply(&json!({"fleet": many})).is_err());
    let many: Vec<_> = (0..LINES_MAX + 1)
        .map(|i| json!({"line": i.to_string(), "days": 1}))
        .collect();
    assert!(c.apply(&json!({"lines": many})).is_err());
}

#[test]
fn a_patch_of_the_wrong_kind_changes_nothing() {
    let mut c = Company::new("A").unwrap();
    let before = c.clone();
    assert!(c.apply(&json!("name")).is_err());
    assert!(c.apply(&json!({"name": 3})).is_err());
    assert!(c.apply(&json!({"fleet": "x"})).is_err());
    assert!(c.apply(&json!({"name": ""})).is_err());
    assert_eq!(c, before);
    // (fields the company has no use for are left out)
    c.apply(&json!({"id": "x", "created": 5, "members": []}))
        .unwrap();
    assert_eq!(c.id, before.id);
    assert_eq!(c.created, before.created);
}

#[test]
fn store_creates_and_removes() {
    let mut s = Store::default();
    let a = s.create("A").unwrap();
    let b = s.create("B").unwrap();
    assert_eq!(s.companies.len(), 2);
    assert_eq!(s.get(&b).unwrap().name, "B");
    assert!(s.remove(&a));
    assert!(!s.remove(&a));
    assert_eq!(s.companies.len(), 1);
    for i in 0..COMPANIES_MAX {
        let _ = s.create(&format!("c{i}"));
    }
    assert_eq!(s.companies.len(), COMPANIES_MAX);
    assert!(s.create("one more").is_err());
}

#[test]
fn export_and_import_make_a_new_company() {
    let mut s = Store::default();
    let id = s.create("Grand Paris").unwrap();
    let c = s.get_mut(&id).unwrap();
    c.set_logo(Some(PIXEL)).unwrap();
    c.apply(&json!({"description": "We run buses.", "color": "#112233",
        "fleet": [{"bus": "Vehicles/a/a.bus", "number": "1", "paint": "Blue"}],
        "lines": [{"map": "maps/Grundorf", "line": "5", "days": 127, "start": 360, "end": 1320}]}))
        .unwrap();
    let text = s.get(&id).unwrap().export().unwrap();
    let new = s.import(&text).unwrap();
    assert_ne!(new, id);
    let (a, b) = (s.get(&id).unwrap(), s.get(&new).unwrap());
    assert_eq!(a.name, b.name);
    assert_eq!(a.logo, b.logo);
    assert_eq!(a.description, b.description);
    assert_eq!(a.color, b.color);
    assert_eq!(a.fleet.len(), 1);
    assert_eq!(b.fleet[0].number, "1");
    assert_eq!(b.lines[0].end, 1320);
}

#[test]
fn import_refuses_what_is_not_a_company() {
    let mut s = Store::default();
    assert!(s.import("").is_err());
    assert!(s.import("[1,2]").is_err());
    assert!(s.import(r#"{"format":"other","company":{}}"#).is_err());
    assert!(
        s.import(r#"{"format":"openomsi-company","schema":99,"company":{"name":"A"}}"#)
            .is_err()
    );
    assert!(
        s.import(r#"{"format":"openomsi-company","schema":1,"company":{"name":""}}"#)
            .is_err()
    );
    assert!(
        s.import(
            r#"{"format":"openomsi-company","schema":1,"company":{"name":"A","logo":"AAAA"}}"#
        )
        .is_err()
    );
    assert!(s.import(&" ".repeat(EXPORT_MAX_BYTES + 1)).is_err());
    assert!(s.companies.is_empty());
}

#[test]
fn import_cleans_a_file_made_by_hand() {
    let mut s = Store::default();
    let id = s
        .import(r#"{"format":"openomsi-company","schema":1,"company":{"id":"mine","name":" Bus\u202e Co ","created":1,
            "fleet":[{"bus":"..\\x.bus"},{"id":"same","bus":"a.bus"},{"id":"same","bus":"b.bus"}]}}"#)
        .unwrap();
    let c = s.get(&id).unwrap();
    assert_eq!(c.name, "Bus Co");
    assert_ne!(c.id, "mine");
    assert_ne!(c.created, 1);
    assert_eq!(c.fleet.len(), 2);
    assert_ne!(c.fleet[0].id, c.fleet[1].id);
}

#[test]
fn file_round_trip_and_missing_file() {
    let p = tmp("round");
    let _ = std::fs::remove_file(&p);
    assert!(load_from(&p).unwrap().companies.is_empty());
    let id = update_in(&p, |s| s.create("A")).unwrap();
    update_in(&p, |s| {
        s.get_mut(&id).unwrap().apply(&json!({"description": "d"}))
    })
    .unwrap();
    let s = load_from(&p).unwrap();
    assert_eq!(s.companies.len(), 1);
    assert_eq!(s.companies[0].description, "d");
}

#[test]
fn a_failed_change_writes_nothing() {
    let p = tmp("fail");
    let _ = std::fs::remove_file(&p);
    update_in(&p, |s| s.create("A")).unwrap();
    let before = std::fs::read(&p).unwrap();
    assert!(update_in(&p, |s| s.create("")).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), before);
}

#[test]
fn a_file_of_a_newer_version_is_not_overwritten() {
    let p = tmp("newer");
    std::fs::write(&p, r#"{"schema": 99, "companies": []}"#).unwrap();
    assert!(load_from(&p).is_err());
    assert!(update_in(&p, |s| s.create("A")).is_err());
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        r#"{"schema": 99, "companies": []}"#
    );
}

#[test]
fn a_broken_file_is_an_error_not_an_empty_list() {
    let p = tmp("broken");
    std::fs::write(&p, "{ not json").unwrap();
    assert!(load_from(&p).is_err());
}

#[test]
fn a_hand_edited_company_that_cannot_be_made_right_is_rejected() {
    let p = tmp("hand");
    std::fs::write(
        &p,
        r#"{"schema":1,"companies":[{"id":"x","name":"A","fleet":[{"bus":"a.bus","number":"1"},{"bus":"b.bus","number":"1"}]}]}"#,
    )
    .unwrap();
    let error = load_from(&p).unwrap_err().to_string();
    assert!(error.contains("invalid company at index 0"), "{error}");
    assert!(error.contains(&p.display().to_string()), "{error}");
}

#[test]
fn concurrent_process_updates_do_not_lose_changes() {
    const WORKER: &str = "OMSI_COMPANY_UPDATE_WORKER";
    if let Ok(path) = std::env::var(WORKER) {
        let path = std::path::PathBuf::from(path);
        for i in 0..12 {
            update_in(&path, |s| s.create(&format!("worker-{i}"))).unwrap();
        }
        return;
    }

    let p = tmp("multi-process");
    let _ = std::fs::remove_file(&p);
    let exe = std::env::current_exe().unwrap();
    let spawn = || {
        std::process::Command::new(&exe)
            .args([
                "--exact",
                "tests::concurrent_process_updates_do_not_lose_changes",
            ])
            .env(WORKER, &p)
            .spawn()
            .unwrap()
    };
    let mut a = spawn();
    let mut b = spawn();
    assert!(a.wait().unwrap().success());
    assert!(b.wait().unwrap().success());
    assert_eq!(load_from(&p).unwrap().companies.len(), 24);
}

mod session_start {
    use super::*;
    use crate::gate::{Start, start};

    fn signed() -> (Store, String) {
        let mut s = Store::default();
        let id = s.create("Linhas do Sul").unwrap();
        s.ensure_secret(&id, [7; 32], [1; 10]).unwrap();
        (s, id)
    }

    fn err(r: Result<Start, String>) -> String {
        match r {
            Ok(_) => panic!("the session must not start"),
            Err(e) => e,
        }
    }

    #[test]
    fn the_file_cannot_be_read_so_the_host_does_not_start() {
        assert!(err(start(None, "x", true)).contains("Could not read"));
        assert!(err(start(None, "x", false)).contains("Could not read"));
    }

    #[test]
    fn an_unknown_company_does_not_start_a_session() {
        let (s, _) = signed();
        assert!(err(start(Some(&s), "nope", true)).contains("was not found"));
        assert!(err(start(Some(&s), "nope", false)).contains("was not found"));
    }

    #[test]
    fn a_company_not_signed_by_its_owner_does_not_open_a_door() {
        let mut s = Store::default();
        let id = s.create("Sem selo").unwrap();
        assert!(err(start(Some(&s), &id, true)).contains("not signed"));
    }

    #[test]
    fn a_company_whose_seal_was_edited_by_hand_does_not_open_a_door() {
        let (mut s, id) = signed();
        s.get_mut(&id).unwrap().name = "Outro nome".into();
        assert!(err(start(Some(&s), &id, true)).contains("not signed"));
    }

    #[test]
    fn a_member_without_a_key_does_not_start() {
        let mut s = Store::default();
        let id = s.create("Sem chave").unwrap();
        s.member_seed.clear();
        assert!(err(start(Some(&s), &id, false)).contains("no membership key"));
    }

    #[test]
    fn a_signed_company_starts_as_door_and_as_pass() {
        let (s, id) = signed();
        assert!(matches!(start(Some(&s), &id, true), Ok(Start::Door(_))));
        assert!(matches!(start(Some(&s), &id, false), Ok(Start::Pass(_))));
    }
}

#[test]
fn history_is_forgotten_for_a_company_or_a_member() {
    let mut s = Store::default();
    s.history = ["a", "b"]
        .iter()
        .flat_map(|c| {
            ["k1", "k2"].iter().map(move |k| Visits {
                company: c.to_string(),
                key: k.to_string(),
                sessions: 1,
                seconds: 60,
                last: 1,
            })
        })
        .collect();
    assert_eq!(s.clear_history("a", Some("k1")), 1);
    assert_eq!(s.visits_of("a").len(), 1);
    assert_eq!(s.clear_history("a", None), 1);
    assert!(s.visits_of("a").is_empty());
    assert_eq!(s.visits_of("b").len(), 2, "another company's history stays");
    assert_eq!(s.clear_history("nope", None), 0);
}
