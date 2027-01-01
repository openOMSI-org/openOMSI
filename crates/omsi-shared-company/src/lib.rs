//! The companies a player runs together with others, kept by `services/companies`. The player is
//! a key made here on first use; every request is signed with it.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as TEXT;
use omsi_launcher_lib as core;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod duties;
pub mod game;
mod notices;
pub mod room;

type Answer = Result<Value, String>;

const SERVICE: &str = "https://companies.openomsi.org";
const ONLINE: bool = false;
const NO_SERVICE: &str = "The company service does not answer. Try again later.";
const TRIES: u32 = 3;
const LONGEST_ANSWER: u64 = 4 << 20;
const FILE_MAX: u64 = 2 << 20;
const SAVED: &str = "omsishared";

#[derive(Serialize, Deserialize)]
struct Key {
    /// PKCS#8, in base64.
    key: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
struct Joined {
    id: String,
    /// As last seen; empty while the application waits.
    name: String,
    waiting: bool,
}

/// One change of the two files at a time.
static FILES: Mutex<()> = Mutex::new(());

/// `token` is the sign-in through Steam, if there is one.
pub fn dispatch(cmd: &str, args: &Value, token: fn() -> Option<String>) -> Option<Answer> {
    let what = cmd.strip_prefix("shared_company_")?;
    Some(run(what, args, token))
}

fn run(what: &str, args: &Value, token: fn() -> Option<String>) -> Answer {
    let dir = core::data_dir();
    if what == "list" {
        // (as last known, without asking the service; a player who never looks gets no key)
        return Ok(json!({
            "open": is_open(),
            "goes_on": room::agreed(&dir),
            "companies": joined(&dir)?,
            "currencies": core::campaign::currencies().collect::<Vec<_>>(),
        }));
    }
    let me = Player::of(&dir)?;
    match what {
        "player" => me.player("", json!({ "name": device_name() })),
        "code" => me.player("/code", json!({ "name": device_name() })),
        "device" => me.player(
            "/device",
            json!({ "code": arg::<String>(args, "code")?, "name": device_name() }),
        ),
        "steam" => me.player(
            "/steam",
            json!({ "token": token().ok_or("Sign in through Steam first.")?, "name": device_name() }),
        ),
        "remove_device" => me.player(
            "/remove",
            json!({ "device": arg::<String>(args, "device")?, "token": token() }),
        ),
        "forget" => me.player("/forget", json!({})),
        "found" => me.found(&json!({
            "name": arg::<String>(args, "name")?,
            "depot": arg::<String>(args, "depot")?,
            "player": arg::<String>(args, "player")?,
            "currency": args["currency"],
        })),
        "notices" => me.notices(),
        "seen" => me.seen(&arg::<String>(args, "id")?),
        "save" => me.save(&arg::<String>(args, "id")?, &arg::<String>(args, "folder")?),
        "restore" => {
            let path = arg::<String>(args, "path")?;
            me.found(&json!({ "file": file_at(Path::new(&path))?, "player": arg::<String>(args, "player")? }))
        }
        "join" => me.join(
            &arg::<String>(args, "invitation")?,
            &arg::<String>(args, "player")?,
        ),
        "look" => me.ask(&arg::<String>(args, "id")?, None),
        "shifts" => duties::shifts(args),
        "quick" => me.quick(
            &arg::<String>(args, "id")?,
            arg(args, "minutes")?,
            arg(args, "now")?,
        ),
        "logo" => me.logo(&arg::<String>(args, "id")?),
        "on_duty" => me.on_duty(),
        "open_week" => me.open_week(&arg::<String>(args, "id")?, &arg::<String>(args, "map")?),
        "start_duty" => me.start_duty(
            &arg::<String>(args, "id")?,
            &arg::<String>(args, "duty")?,
            &arg::<String>(args, "bus").unwrap_or_default(),
        ),
        "end_duty" => me.end_duty(),
        "goes_on" => room::agree(&dir, arg(args, "on")?),
        "enter" => me.enter_room(&arg::<String>(args, "id")?, &arg::<String>(args, "map")?),
        "do" => me.ask(&arg::<String>(args, "id")?, Some(arg(args, "act")?)),
        _ => Err(err(format!("unknown command shared_company_{what}"))),
    }
}

/// The page is shown: not before the service is online.
fn is_open() -> bool {
    ONLINE || omsi_cfg::flags::OMSI_COMPANIES_URL.live_var().is_ok()
}

struct Player<'a> {
    dir: &'a Path,
    base: String,
    key: Ed25519KeyPair,
}

impl Player<'_> {
    fn of(dir: &Path) -> Result<Player<'_>, String> {
        let base = omsi_cfg::flags::OMSI_COMPANIES_URL
            .live_var()
            .unwrap_or_else(|_| SERVICE.to_string());
        Ok(Player {
            dir,
            base: base.trim_end_matches('/').to_string(),
            key: key_in(dir)?,
        })
    }

    fn id(&self) -> String {
        TEXT.encode(self.key.public_key())
    }

    fn found(&self, new: &Value) -> Answer {
        let mut body = new.clone();
        body["nonce"] = json!(number()?);
        let mut told = done(self.post("/v1/companies", &body)?)?;
        let id = told["id"].as_str().unwrap_or_default().to_string();
        self.remember(&id, &told)?;
        duties::add_facts(&mut told);
        if let Some(code) = new["currency"].as_str().filter(|c| *c != "EUR") {
            let chosen = self.ask(&id, Some(json!({ "do": "currency", "code": code })));
            // (the company is there: a director can still choose it in the office)
            return Ok(chosen.unwrap_or(told));
        }
        Ok(told)
    }

    /// The company as a file of its own in `folder`; the file's path.
    fn save(&self, id: &str, folder: &str) -> Answer {
        if !is_number(id) {
            return Err("This is not an invitation to a company".into());
        }
        let told = done(self.post(&format!("/v1/companies/{id}"), &json!({ "save": true }))?)?;
        let known = joined(self.dir)?.into_iter().find(|j| j.id == id);
        let name = known.map(|j| j.name).unwrap_or_default();
        let path = core::company::free_file(Path::new(folder), &name, SAVED);
        save(&path, &told["file"])?;
        Ok(json!(path.display().to_string()))
    }

    /// The company's picture as the base64 of a PNG, or nothing: the company itself only says
    /// its number.
    fn logo(&self, id: &str) -> Answer {
        if !is_number(id) {
            return Err("This is not an invitation to a company".into());
        }
        let told = done(self.post(&format!("/v1/companies/{id}"), &json!({ "logo": true }))?)?;
        Ok(told["logo"].clone())
    }

    /// What concerns the player and their devices, not one company.
    fn player(&self, what: &str, body: Value) -> Answer {
        let told = done(self.post(&format!("/v1/player{what}"), &body)?)?;
        if let Some(list) = told.get("companies") {
            let list: Vec<Joined> = serde_json::from_value(list.clone()).map_err(err)?;
            let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
            save(&self.dir.join(JOINED), &list)?;
        }
        Ok(told)
    }

    /// `invitation` is the company's number, followed by its code when it has one.
    fn join(&self, invitation: &str, player: &str) -> Answer {
        let invitation = invitation.trim();
        let (id, code) = invitation.split_once('-').unwrap_or((invitation, ""));
        if !is_number(id) {
            return Err("This is not an invitation to a company".into());
        }
        let act = json!({ "do": "join", "name": player, "invitation": code });
        self.ask(id, Some(act))
    }

    /// Look at a company, or carry out an order there first.
    fn ask(&self, id: &str, act: Option<Value>) -> Answer {
        if !is_number(id) {
            return Err("This is not an invitation to a company".into());
        }
        let body = match act {
            Some(act) => json!({ "order": { "id": number()?, "act": act } }),
            None => json!({}),
        };
        let mut told = self.post(&format!("/v1/companies/{id}"), &body)?;
        self.remember(id, &told)?;
        self.check_duty(id, &told)?;
        told = done(told)?;
        told["id"] = json!(id);
        duties::add_facts(&mut told);
        Ok(told)
    }

    /// The same request until an answer comes, be it a refusal: an order that arrived twice
    /// counts once.
    fn post(&self, path: &str, body: &Value) -> Answer {
        let body = body.to_string();
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(10))
            .user_agent("openOMSI")
            .build();
        for n in 0..TRIES {
            std::thread::sleep(Duration::from_millis(500 * u64::from(n)));
            let time = now_ms();
            let sent = agent
                .post(&format!("{}{path}", self.base))
                .set("X-Key", &self.id())
                .set("X-Time", &time.to_string())
                .set("X-Sign", &sign(&self.key, path, time, &body))
                .send_string(&body);
            match sent {
                Ok(r) => {
                    if let Some(told) = read(r) {
                        return Ok(told);
                    }
                }
                Err(ureq::Error::Status(400..=499, r)) => {
                    return read(r)
                        .filter(|v| v["error"].is_string())
                        .ok_or_else(|| NO_SERVICE.into());
                }
                Err(_) => {}
            }
        }
        Err(NO_SERVICE.into())
    }

    fn remember(&self, id: &str, told: &Value) -> Result<(), String> {
        let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let was = joined(self.dir)?;
        let mut now = was.clone();
        let inside = told["company"].is_object();
        let waiting = told["waiting"] == true;
        if inside || waiting {
            let j = Joined {
                id: id.into(),
                name: told["company"]["name"].as_str().unwrap_or("").into(),
                waiting,
            };
            match now.iter_mut().find(|j| j.id == id) {
                Some(old) => *old = j,
                None => now.push(j),
            }
        } else if told["gone"] == true || !told["error"].is_string() {
            now.retain(|j| j.id != id);
        }
        if now == was {
            return Ok(());
        }
        save(&self.dir.join(JOINED), &now)
    }
}

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("{name}: {e}"))
}

fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let text = serde_json::to_vec_pretty(value).map_err(err)?;
    omsi_cfg::write_whole(path, &text).map_err(err)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64)
}

fn file_at(path: &Path) -> Answer {
    const NOT_ONE: &str = "This file is not a saved company, or it was changed.";
    let mut text = String::new();
    let file = std::fs::File::open(path).map_err(err)?;
    let read = file.take(FILE_MAX + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > FILE_MAX {
        return Err(NOT_ONE.into());
    }
    serde_json::from_str(&text).map_err(|_| NOT_ONE.into())
}

/// What the player sees in the list of their devices.
fn device_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        "linux" => "Linux",
        "android" => "Android",
        "ios" => "iPhone / iPad",
        other => other,
    }
}

fn done(told: Value) -> Answer {
    match told["error"].as_str() {
        Some(why) => Err(why.into()),
        None => Ok(told),
    }
}

const KEY: &str = "driver-key.json";
const JOINED: &str = "shared-companies.json";

/// A file that is there and cannot be read is an error: written anew, the player would lose
/// their place in every company.
fn stored<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let damaged = |e: String| format!("{}: {e}", path.display());
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| damaged(e.to_string())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(damaged(e.to_string())),
    }
}

fn joined(dir: &Path) -> Result<Vec<Joined>, String> {
    Ok(stored(&dir.join(JOINED))?.unwrap_or_default())
}

fn key_in(dir: &Path) -> Result<Ed25519KeyPair, String> {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join(KEY);
    let bytes = match stored::<Key>(&path)? {
        Some(k) => TEXT.decode(k.key).map_err(err)?,
        None => {
            let new = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .map_err(|e| err(e.to_string()))?;
            let key = TEXT.encode(new.as_ref());
            match create_private(&path, &Key { key }) {
                Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(err(e)),
                _ => {}
            }
            // (another launcher may have been faster: its key counts)
            let kept = stored::<Key>(&path)?.ok_or("The key was not kept")?;
            TEXT.decode(kept.key).map_err(err)?
        }
    };
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Never over a file that is there.
fn create_private(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let text = serde_json::to_vec_pretty(value)?;
    let mut f = o.open(path)?;
    f.write_all(&text).inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

/// The same text as `signedText` in services/companies/logic.js.
fn sign(key: &Ed25519KeyPair, path: &str, time: u64, body: &str) -> String {
    let hash: String = Sha256::digest(body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let text = format!("openomsi-company 1\n{path}\n{time}\n{hash}");
    TEXT.encode(key.sign(text.as_bytes()))
}

fn is_number(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn number() -> Result<String, String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(err)?;
    Ok(TEXT.encode(random))
}

fn read(r: ureq::Response) -> Option<Value> {
    let mut text = String::new();
    r.into_reader()
        .take(LONGEST_ANSWER)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shared-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn player(dir: &Path, base: String) -> Player<'_> {
        Player {
            dir,
            base,
            key: key_in(dir).unwrap(),
        }
    }

    /// Answers each request with the next of `answers`, an empty one by hanging up; the
    /// bodies it got.
    fn service(answers: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", door.local_addr().unwrap());
        let got = std::thread::spawn(move || {
            let mut bodies = vec![];
            for answer in answers {
                let mut s = BufReader::new(door.accept().unwrap().0);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    s.read_line(&mut line).unwrap();
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; length];
                s.read_exact(&mut body).unwrap();
                bodies.push(String::from_utf8(body).unwrap());
                let _ = s.get_mut().write_all(answer.as_bytes());
            }
            bodies
        });
        (base, got)
    }

    macro_rules! http {
        ($status:literal, $body:literal) => {
            concat!("HTTP/1.1 ", $status, "\r\nConnection: close\r\n\r\n", $body)
        };
    }

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_signature_is_the_one_the_service_expects() {
        // (the same example is in services/companies/logic.test.mjs)
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let body = r#"{"order":{"id":"1","act":{"do":"leave"}}}"#;
        assert_eq!(
            TEXT.encode(key.public_key()),
            "6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw"
        );
        assert_eq!(
            sign(
                &key,
                &format!("/v1/companies/{ID}"),
                1_800_000_000_000,
                body
            ),
            "HrXVHIWQqp5jLuqhLORD-WM5OdByyQlZTSHr8yhYH79eoXyGSw19gJIls5zPnWlDZzekNm9m0KtI7xgDNQVAAA"
        );
    }

    #[test]
    fn a_player_keeps_their_key_and_a_damaged_one_is_not_replaced() {
        let dir = folder("key");
        let id = player(&dir, String::new()).id();
        assert_eq!(player(&dir, String::new()).id(), id);
        std::fs::write(dir.join(KEY), "{").unwrap();
        assert!(key_in(&dir).is_err());
        assert_eq!(std::fs::read(dir.join(KEY)).unwrap(), b"{");
    }

    #[test]
    fn an_order_whose_answer_is_lost_is_sent_again_as_it_was() {
        let dir = folder("again");
        let (base, got) = service(vec![
            "",
            http!("500 Oh", "oh"),
            http!("200 OK", r#"{"company":{"name":"Town"}}"#),
        ]);
        let me = player(&dir, base);
        me.ask(ID, Some(json!({ "do": "leave" }))).unwrap();
        let got = got.join().unwrap();
        assert!(got[0].contains("leave") && got.iter().all(|b| *b == got[0]));
        assert_eq!(joined(&dir).unwrap()[0].name, "Town");
    }

    #[test]
    fn a_refusal_is_told_and_not_sent_again() {
        let dir = folder("refused");
        let (base, got) = service(vec![http!("409 No", r#"{"error":"This bus is sold"}"#)]);
        let me = player(&dir, base);
        assert_eq!(me.ask(ID, None).unwrap_err(), "This bus is sold");
        assert_eq!(got.join().unwrap().len(), 1);
    }

    #[test]
    fn companies_are_remembered_until_the_player_leaves() {
        let dir = folder("joined");
        let (base, got) = service(vec![
            http!("200 OK", r#"{"waiting":true}"#),
            http!("200 OK", r#"{"company":{"name":"Town"}}"#),
            http!("200 OK", r#"{"waiting":false}"#),
        ]);
        let me = player(&dir, base);
        assert!(me.join("come-and-drive", "Ann").is_err(), "no number");
        me.join(&format!(" {ID}-come-and-drive "), "Ann").unwrap();
        assert!(joined(&dir).unwrap()[0].waiting);
        me.ask(ID, None).unwrap();
        assert!(!joined(&dir).unwrap()[0].waiting);
        me.ask(ID, Some(json!({ "do": "leave" }))).unwrap();
        assert!(joined(&dir).unwrap().is_empty());
        assert!(got.join().unwrap()[0].contains(r#""invitation":"come-and-drive""#));
    }

    #[test]
    fn a_company_that_is_gone_leaves_the_list_and_another_refusal_does_not() {
        let dir = folder("gone");
        let (base, got) = service(vec![
            http!("200 OK", r#"{"company":{"name":"Town"}}"#),
            http!("409 No", r#"{"error":"Hand the company over first"}"#),
            http!("404 No", "a page of somebody else"),
            http!("403 No", r#"{"error":"You are not a member","gone":true}"#),
            http!("200 OK", r#"{"waiting":true}"#),
            http!("404 No", r#"{"error":"It does not exist","gone":true}"#),
        ]);
        let me = player(&dir, base);
        let left = |answer: Answer| (answer.is_ok(), joined(&dir).unwrap().len());
        assert_eq!(left(me.ask(ID, None)), (true, 1));
        assert_eq!(left(me.ask(ID, None)), (false, 1));
        assert_eq!(left(me.ask(ID, None)), (false, 1));
        assert_eq!(left(me.ask(ID, None)), (false, 0), "excluded");
        assert_eq!(left(me.ask(ID, None)), (true, 1));
        assert_eq!(left(me.ask(ID, None)), (false, 0), "closed");
        got.join().unwrap();
    }

    #[test]
    fn a_key_made_by_another_launcher_meanwhile_is_not_lost() {
        let path = folder("two").join(KEY);
        let key = |k: &str| Key { key: k.into() };
        create_private(&path, &key("first")).unwrap();
        let second = create_private(&path, &key("second")).unwrap_err();
        assert_eq!(second.kind(), ErrorKind::AlreadyExists);
        assert_eq!(stored::<Key>(&path).unwrap().unwrap().key, "first");
    }

    #[test]
    fn a_company_that_fails_hides_no_shift_and_one_that_was_left_ends_its_duty() {
        let dir = folder("shifts");
        let (base, got) = service(vec![
            http!("409 No", r#"{"error":"Not now"}"#),
            http!(
                "200 OK",
                r#"{"me":"bob","company":{"name":"Far","board":[{"id":"duty3","member":"bob"},{"id":"duty4","member":"ann"}]}}"#
            ),
            http!("403 No", r#"{"error":"You are not a member","gone":true}"#),
        ]);
        let me = player(&dir, base);
        let id = |c: &str| c.repeat(32);
        let member = |c: &str| Joined {
            id: id(c),
            ..Default::default()
        };
        save(&dir.join(JOINED), &[member("a"), member("b")]).unwrap();
        let on = json!({ "company": id("c"), "duty": "duty1", "started": u64::MAX });
        save(&dir.join("shared-duty.json"), &on).unwrap();
        let seen = me.shifts().unwrap();
        assert_eq!(seen.wrong.as_deref(), Some("Not now"));
        let ids: Vec<_> = seen
            .duties
            .iter()
            .map(|(_, c, d)| (&c[..], &d.id[..]))
            .collect();
        assert_eq!(ids, [("Far", "duty3")]);
        assert!(seen.on.is_none() && me.on_duty().unwrap().is_null());
        assert_eq!(got.join().unwrap().len(), 3);
    }

    #[test]
    fn a_duty_is_driven_here_until_the_board_says_otherwise() {
        let dir = folder("duty");
        let board = |state: &str| {
            let d =
                json!({ "id": "duty1", "state": state, "shift": { "line": "12", "tour": "1" } });
            json!({ "company": { "board": [d] } })
        };
        let me = player(&dir, String::new());
        let on = json!({ "company": ID, "duty": "duty1", "started": u64::MAX });
        let write = || save(&dir.join("shared-duty.json"), &on).unwrap();
        write();
        assert_eq!(me.on_duty().unwrap()["driven"], 0);
        assert_eq!(me.end_duty().unwrap_err(), "No trip was driven");
        assert_eq!(
            me.start_duty(ID, "duty2", "").unwrap_err(),
            "End the shift you are driving first"
        );
        me.check_duty(ID, &board("driving")).unwrap();
        me.check_duty(ID, &json!({ "error": "Your role does not allow this" }))
            .unwrap();
        me.check_duty("another", &json!({ "gone": true })).unwrap();
        assert!(me.on_duty().unwrap().is_object());
        me.check_duty(ID, &board("reserved")).unwrap();
        assert!(me.on_duty().unwrap().is_object());
        let left = [json!({ "waiting": false }), json!({ "closed": true })];
        let over = [
            board("done"),
            board("missed"),
            json!({ "error": "No", "gone": true }),
        ];
        for over in over.into_iter().chain(left) {
            write();
            me.check_duty(ID, &over).unwrap();
            assert!(me.on_duty().unwrap().is_null());
        }
    }

    #[test]
    fn a_bus_of_the_company_stands_in_the_depot_while_it_is_driven() {
        let dir = folder("lent");
        let told = |bus: &str| {
            let wear = json!([
                ["engine_tank_content", 40.0],
                ["Dirt_Norm", 0.5],
                ["velocity", 9.0]
            ]);
            json!({ "company": {
                "name": "Town", "firm": { "buses": [{ "id": "b1", "model": { "bus": bus, "name": "A" } }] },
                "records": { "b1": { "plate": "AB-1", "wear": wear, "works": ["wash"] } },
                "board": [{ "id": "duty1", "state": "driving", "bus": "b1", "shift": { "trips": 2 } }],
            } })
            .to_string()
        };
        let answer = |told: String| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{told}",
                told.len()
            )
        };
        let answers = ["../a.bus", "Vehicles/A/a.bus", "Vehicles/A/a.bus"];
        let answers: Vec<&'static str> = (answers.into_iter())
            .map(|bus| &*Box::leak(answer(told(bus)).into_boxed_str()))
            .collect();
        let (base, got) = service(answers);
        let me = player(&dir, base);
        assert!(
            me.start_duty(ID, "duty1", "b1").is_err(),
            "out of the folder"
        );
        let lent = me.start_duty(ID, "duty1", "b1").unwrap()["lent"].clone();
        let depot = || core::depot::load_from(&dir.join("depot.json")).unwrap();
        let bus = depot().get(lent.as_str().unwrap()).unwrap().clone();
        assert_eq!(
            (&bus.plate[..], bus.fuel(), bus.dirt()),
            ("AB-1", Some(40.0), Some(0.0))
        );
        assert_eq!(bus.wear.len(), 2, "no other variable");
        core::depot::update_in(&dir.join("depot.json"), |d| {
            d.buses[0].wear[0].1 = 30.0;
            Ok(())
        })
        .unwrap();
        me.start_duty(ID, "duty1", "b1").unwrap();
        assert_eq!(depot().buses.len(), 1);
        assert_eq!(depot().buses[0].fuel(), Some(30.0), "back after a break");
        me.check_duty(ID, &json!({ "gone": true })).unwrap();
        assert!(depot().buses.is_empty());
        assert_eq!(got.join().unwrap().len(), 3);
    }

    /// Bob drives a trip of a line Ann has signed for; it is paid once.
    fn drive(ann: &Player, bob: &Player, id: &str) {
        let today = core::campaign::text((now_ms() / 86_400_000) as i64);
        let line = json!({ "line": "12", "trips_day": 20, "km": 8.0, "minutes": 30.0 });
        let week = json!({ "do": "open_week", "home": "maps/Town/global.cfg", "lines": [line], "models": [{ "bus": "a.bus", "name": "A" }] });
        let seen = ann.ask(id, Some(week)).unwrap();
        let offer = &seen["company"]["firm"]["offers"][0]["id"];
        let lots = seen["company"]["firm"]["market"].as_array().unwrap();
        let lot = lots.iter().min_by_key(|l| l["price"].as_i64()).unwrap();
        ann.ask(id, Some(json!({ "do": "buy_bus", "lot": lot["id"] })))
            .unwrap();
        ann.ask(id, Some(json!({ "do": "sign", "offer": offer })))
            .unwrap();
        let me = seen["company"]["members"][1]["id"].clone();
        let shift = json!({ "map": "maps/Town/global.cfg", "line": "12", "tour": "1", "first": 1, "trips": 1 });
        let take = json!({ "do": "take_duty", "member": me, "date": today, "shift": shift });
        let seen = bob.ask(id, Some(take)).unwrap();
        let duty = seen["company"]["board"][0]["id"].as_str().unwrap();
        bob.start_duty(id, duty, "").unwrap();
        assert_eq!(bob.on_duty().unwrap()["duty"], duty);
        let end = json!({ "do": "end_duty", "duty": duty, "trips": [{ "total": 90.0, "metres": 8000.0 }] });
        let seen = bob.ask(id, Some(end.clone())).unwrap();
        assert_eq!(seen["company"]["board"][0]["state"], "done");
        assert!(seen["company"]["members"][1]["earned"].as_i64() > Some(0));
        assert!(bob.ask(id, Some(end)).is_err());
        assert!(bob.on_duty().unwrap().is_null());
    }

    /// Against the real service: `OMSI_COMPANIES_URL=http://127.0.0.1:8787`, started by
    /// `node services/companies/trial.mjs serve`.
    #[test]
    #[ignore = "needs the service"]
    fn two_players_run_a_company_at_the_real_service() {
        let (a, b) = (folder("ann"), folder("bob"));
        let (ann, bob) = (Player::of(&a).unwrap(), Player::of(&b).unwrap());
        let new = json!({ "name": "Town buses", "depot": "Depot", "player": "Ann" });
        let id = ann.found(&new).unwrap()["id"].as_str().unwrap().to_string();
        ann.ask(
            &id,
            Some(json!({ "do": "invite", "code": "come-and-drive" })),
        )
        .unwrap();
        let seen = bob.join(&format!("{id}-come-and-drive"), "Bob").unwrap();
        assert_eq!(seen["company"]["members"][1]["id"], seen["me"]);
        let borrow = json!({ "do": "borrow", "amount": 100 });
        assert_eq!(
            bob.ask(&id, Some(borrow)).unwrap_err(),
            "Your role does not allow this"
        );
        let c = folder("phone");
        let phone = Player::of(&c).unwrap();
        let code = bob.player("/code", json!({ "name": "PC" })).unwrap();
        let body = json!({ "code": code["code"], "name": "Phone" });
        let linked = phone.player("/device", body).unwrap();
        assert_eq!(linked["me"], seen["me"]);
        assert_eq!(joined(&c).unwrap(), joined(&b).unwrap());
        assert!(phone.ask(&id, None).unwrap()["company"].is_object());
        drive(&ann, &bob, &id);
        bob.ask(&id, Some(json!({ "do": "leave" }))).unwrap();
        assert!(joined(&b).unwrap().is_empty());
        phone.player("", json!({})).unwrap();
        assert!(joined(&c).unwrap().is_empty(), "left on the other device");
    }
}
