//! The room where a company drives on a map: who asks opens it or is told its code, and the
//! game that hosts it tells the service so, as long as it does.

use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, MutexGuard};
use std::thread::JoinHandle;
use std::time::Instant;

const LOOK_EVERY: Duration = Duration::from_secs(3);
const SAY_EVERY: Duration = Duration::from_secs(60);
/// The game writes its status every two seconds: an older one is of a session that is over.
const STALE: u64 = 20;
const GOODBYE: Duration = Duration::from_secs(2);
/// A host that does not answer: its room may be over, or another's by now.
const ASK_AGAIN: Duration = Duration::from_secs(20);
const AGREED: &str = "company-rooms.json";

/// What to do about a room whose host never answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Host,
    Join(String),
}

struct Keeper {
    /// The thread ends when this goes.
    tx: Sender<()>,
    thread: JoinHandle<()>,
    goes_on: Arc<AtomicBool>,
    next: Receiver<Next>,
}

/// (On a phone one process plays many times.)
static KEPT: Mutex<Option<Keeper>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<Keeper>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether this game is in its company's room.
pub fn is_kept() -> bool {
    kept().is_some()
}

/// Whether it may host that room when its host leaves: the player has agreed to it, as of now.
pub fn goes_on() -> bool {
    kept()
        .as_ref()
        .is_some_and(|k| k.goes_on.load(Ordering::Relaxed))
}

pub fn next() -> Option<Next> {
    kept().as_ref()?.next.try_recv().ok()
}

/// What the player answered; none before they were asked.
pub(super) fn agreed(dir: &Path) -> Option<bool> {
    let told: Value = stored(&dir.join(AGREED)).ok()??;
    told["goes_on"].as_bool()
}

pub(super) fn agree(dir: &Path, on: bool) -> Answer {
    save(&dir.join(AGREED), &json!({ "goes_on": on }))?;
    Ok(json!(on))
}

/// (The launcher may change the answer while the game runs; streamer mode tells no address.)
fn may_go_on(dir: &Path) -> bool {
    let settings = std::fs::read_to_string(dir.join("settings.cfg")).ok();
    let settings = core::settings_from_text(settings.as_deref());
    agreed(dir) == Some(true) && settings["streamer_mode"] != true
}

/// Until `end` or `leave`: `map` is opened, or the room there joined with the code `join`;
/// `status` is the game's file about its session.
pub fn keep(company: Option<&str>, map: &str, join: Option<&str>, status: Option<PathBuf>) {
    leave();
    let (Some(id), Some(status)) = (company.filter(|id| is_number(id)), status) else {
        return;
    };
    let goes_on = Arc::new(AtomicBool::new(may_go_on(&core::data_dir())));
    let now = goes_on.clone();
    let mut room = Room {
        map: map.into(),
        code: join.map(str::to_string),
        opens: join.is_none(),
        ..Default::default()
    };
    let (id, (tx, rx), (found, next)) = (id.to_string(), channel(), channel());
    let started = std::thread::Builder::new()
        .name("company-room".into())
        .spawn(move || {
            let dir = core::data_dir();
            loop {
                let over = rx.recv_timeout(LOOK_EVERY) != Err(RecvTimeoutError::Timeout);
                room.goes_on = may_go_on(&dir);
                now.store(room.goes_on, Ordering::Relaxed);
                let say = if over {
                    room.close()
                } else {
                    let status = std::fs::read(&status).ok();
                    let status = status.and_then(|b| serde_json::from_slice(&b).ok());
                    room.look(&status.unwrap_or_default(), now_ms() / 1000, Instant::now())
                };
                if let Some(what) = say {
                    match Player::of(&dir).and_then(|me| me.room(&id, what)) {
                        Ok(told) => {
                            if let Some(next) = room.heard(&told) {
                                let _ = found.send(next);
                            }
                        }
                        Err(_) => room.said = None,
                    }
                }
                if over {
                    return;
                }
            }
        });
    if let Ok(thread) = started {
        *kept() = Some(Keeper {
            tx,
            thread,
            goes_on,
            next,
        });
    }
}

/// The player goes to another room or on alone; the service is told meanwhile.
pub fn leave() {
    drop(kept().take());
}

/// At the end of the game, which does not wait long for the service.
pub fn end() {
    let over = kept().take();
    if let Some(Keeper { tx, thread, .. }) = over {
        drop(tx);
        let until = Instant::now() + GOODBYE;
        while !thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[derive(Default)]
struct Room {
    /// The session joined last: this game may go on with it.
    joined: String,
    /// The one hosted here. A later one of this player is not the company's.
    hosted: String,
    map: String,
    players: usize,
    /// How the others join the one hosted here.
    invite: String,
    said: Option<Instant>,
    opens: bool,
    /// What this game joins with, until it has to host itself.
    code: Option<String>,
    asked: Option<Instant>,
    goes_on: bool,
    /// The company's room went on with another player than this one.
    apart: bool,
    /// The one hosted here was the company's at some time.
    known: bool,
    /// Its code is to be asked for.
    asks: bool,
}

impl Room {
    /// What to tell the service about the session as it is now.
    fn look(&mut self, status: &Value, now: u64, at: Instant) -> Option<Value> {
        let text = |name: &str| status[name].as_str().unwrap_or_default().to_string();
        let session = text("session");
        let old = status["updated"].as_u64().is_none_or(|u| u + STALE < now);
        if !old && self.opens && text("role") == "none" {
            // (it could not host: the next one may)
            let over = self.close();
            self.opens = false;
            return over;
        }
        if session.is_empty() || old {
            // (nobody writes the status while a map loads, and a big one takes minutes)
            return if !self.hosted.is_empty() {
                self.tell(at)
            } else if self.opens {
                self.enter(true, SAY_EVERY, at)
            } else {
                self.enter(self.code.is_some(), ASK_AGAIN, at)
            };
        }
        if text("role") == "client" {
            if self.hosted != session && status["connected"] == true {
                self.joined = session;
                self.hosted.clear();
                self.known = false;
                self.apart = false;
            }
            return self.enter(self.code.is_some(), ASK_AGAIN, at);
        }
        let code = text("code");
        if self.asks && self.hosted == session {
            self.asks = false;
            return Some(json!({ "do": "enter", "map": self.map, "hosts": false }));
        }
        if text("role") != "host"
            || code.is_empty()
            || !(self.hosted.is_empty() || self.hosted == session)
            || !(self.joined.is_empty() || !self.hosted.is_empty() || self.goes_on)
        {
            return None;
        }
        self.players = status["players"].as_array().map_or(0, Vec::len) + 1;
        if code != self.invite {
            self.said = None;
        }
        (self.hosted, self.map, self.invite) = (session, text("map"), code);
        self.tell(at)
    }

    fn tell(&mut self, at: Instant) -> Option<Value> {
        if self.said.is_some_and(|s| at < s + SAY_EVERY) {
            return None;
        }
        self.said = Some(at);
        Some(json!({
            "do": "tell", "map": self.map, "code": self.invite, "session": self.hosted,
            "after": self.joined, "players": self.players,
        }))
    }

    fn enter(&mut self, wanted: bool, every: Duration, at: Instant) -> Option<Value> {
        if !wanted || !self.hosted.is_empty() || !self.joined.is_empty() {
            return None;
        }
        if at < *self.asked.get_or_insert(at) + every {
            return None;
        }
        self.asked = Some(at);
        let hosts = self.opens || self.goes_on;
        Some(json!({ "do": "enter", "map": self.map, "hosts": hosts }))
    }

    fn heard(&mut self, told: &Value) -> Option<Next> {
        if !self.hosted.is_empty() {
            if let Some(known) = told["known"].as_bool() {
                self.known |= known;
                self.apart = !known && (self.known || !self.joined.is_empty());
                self.asks = self.apart;
            }
            let code = told["code"].as_str().filter(|c| *c != self.invite)?;
            return Some(Next::Join(code.into()));
        }
        let code = self.code.as_mut()?;
        if told["host"] == true {
            self.code = None;
            return Some(Next::Host);
        }
        let new = told["code"].as_str().filter(|c| c != code)?;
        *code = new.into();
        Some(Next::Join(new.into()))
    }

    /// With others in it the next host goes on with the room. One that was never opened is no
    /// longer reserved.
    fn close(&self) -> Option<Value> {
        let alone = if self.hosted.is_empty() {
            self.opens
        } else {
            self.players < 2
        };
        alone.then(|| json!({ "do": "close", "map": self.map, "session": self.hosted }))
    }
}

impl Player<'_> {
    /// `{code}` to join with, `{host: true}` to open the room, or `{opening}`: who is at it.
    pub(super) fn enter_room(&self, id: &str, map: &str) -> Answer {
        self.room(id, json!({ "do": "enter", "map": map }))
    }

    fn room(&self, id: &str, what: Value) -> Answer {
        if !is_number(id) {
            return Err("This is not an invitation to a company".into());
        }
        done(self.post(&format!("/v1/companies/{id}"), &json!({ "room": what }))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn status(role: &str, session: &str, others: usize) -> Value {
        let players = vec![json!({}); others];
        json!({
            "role": role, "session": session, "code": format!("CODE-{session}"), "connected": true,
            "map": "maps/Town/global.cfg", "players": players, "updated": NOW,
        })
    }

    #[test]
    fn the_host_tells_its_room_once_a_minute_and_when_the_code_changes() {
        let (mut room, at) = (Room::default(), Instant::now());
        let mut s = status("host", "A1", 0);
        let said = room.look(&s, NOW, at).unwrap();
        assert_eq!(
            (&said["do"], &said["session"]),
            (&json!("tell"), &json!("A1"))
        );
        assert!(room.look(&s, NOW, at).is_none());
        assert!(room.look(&s, NOW, at + SAY_EVERY).is_some());
        s["code"] = json!("SHORT");
        assert_eq!(room.look(&s, NOW, at + SAY_EVERY).unwrap()["code"], "SHORT");
        s["code"] = Value::Null;
        assert!(
            room.look(&s, NOW, at + SAY_EVERY * 3).is_none(),
            "no code yet"
        );
    }

    #[test]
    fn a_game_that_goes_on_with_the_room_says_whose_it_was() {
        let (mut room, at) = (Room::default(), Instant::now());
        assert!(room.look(&status("client", "A1", 2), NOW, at).is_none());
        let next = status("host", "B2", 1);
        assert!(room.look(&next, NOW, at).is_none(), "not agreed to");
        room.goes_on = true;
        assert!(room.close().is_none(), "not its room");
        let said = room.look(&next, NOW, at).unwrap();
        assert_eq!(
            (&said["after"], &said["players"]),
            (&json!("A1"), &json!(2))
        );
        assert!(room.close().is_none(), "somebody is still there");
        room.goes_on = false;
        assert!(
            room.look(&next, NOW, at + SAY_EVERY).is_some(),
            "a later no does not hide the room this game has"
        );
        room.look(&status("host", "B2", 0), NOW, at);
        assert_eq!(room.close().unwrap()["session"], "B2");
    }

    #[test]
    fn a_game_whose_host_never_answers_asks_again_and_hosts_in_the_end() {
        let at = Instant::now();
        let mut room = Room {
            code: Some("OLD".into()),
            ..Default::default()
        };
        let mut silent = status("client", "A1", 0);
        silent["connected"] = json!(false);
        assert!(room.look(&silent, NOW, at).is_none());
        let asks = room.look(&silent, NOW, at + ASK_AGAIN).unwrap();
        assert_eq!(asks["do"], "enter");
        assert_eq!(room.heard(&json!({ "code": "OLD" })), None);
        assert_eq!(room.heard(&json!({ "opening": "ann" })), None);
        let new = room.heard(&json!({ "code": "NEW" }));
        assert_eq!(new, Some(Next::Join("NEW".into())));
        assert_eq!(room.heard(&json!({ "host": true })), Some(Next::Host));
        assert!(room.look(&silent, NOW, at + ASK_AGAIN * 3).is_none());
        let said = room.look(&status("host", "B2", 0), NOW, at).unwrap();
        assert_eq!(said["do"], "tell");
    }

    #[test]
    fn a_room_stays_reserved_while_its_map_loads() {
        let at = Instant::now();
        let mut room = Room {
            opens: true,
            ..Default::default()
        };
        assert!(room.look(&Value::Null, NOW, at).is_none());
        let again = room.look(&Value::Null, NOW, at + SAY_EVERY).unwrap();
        assert_eq!(again["do"], "enter");
        assert_eq!(again["hosts"], true);
        assert_eq!(room.close().unwrap()["session"], "", "given back");
        room.look(&status("host", "A1", 0), NOW, at).unwrap();
        assert!(room.look(&Value::Null, NOW + 60, at).is_none());
        let old = status("host", "A1", 0);
        let said = room.look(&old, NOW + 60, at + SAY_EVERY).unwrap();
        assert_eq!(
            (&said["do"], &said["code"]),
            (&json!("tell"), &json!("CODE-A1"))
        );
        assert!(room.look(&old, NOW + 60, at + SAY_EVERY).is_none());
    }

    #[test]
    fn a_game_beside_the_companys_room_goes_back_to_it() {
        let at = Instant::now();
        let mut room = Room {
            goes_on: true,
            ..Default::default()
        };
        room.look(&status("client", "A1", 2), NOW, at);
        let mine = status("host", "C3", 0);
        assert_eq!(room.look(&mine, NOW, at).unwrap()["after"], "A1");
        assert_eq!(room.heard(&json!({ "known": true })), None);
        assert!(room.look(&mine, NOW, at).is_none());
        let later = at + SAY_EVERY;
        room.look(&mine, NOW, later).unwrap();
        assert_eq!(room.heard(&json!({ "known": false })), None);
        let asks = room.look(&mine, NOW, later).unwrap();
        assert_eq!(
            (&asks["do"], &asks["hosts"]),
            (&json!("enter"), &json!(false))
        );
        let theirs = room.heard(&json!({ "code": "CODE-B2" }));
        assert_eq!(theirs, Some(Next::Join("CODE-B2".into())));
        assert!(room.look(&mine, NOW, later).is_none(), "once a minute");
        room.heard(&json!({ "known": true }));
        assert!(room.look(&status("client", "B2", 1), NOW, later).is_none());
        assert_eq!((room.joined.as_str(), room.hosted.as_str()), ("B2", ""));
        let next = room.look(&status("host", "D4", 0), NOW, later + SAY_EVERY);
        assert_eq!(next.unwrap()["after"], "B2", "the next host in its turn");
    }

    #[test]
    fn a_room_opened_beside_the_companys_stays() {
        let at = Instant::now();
        let mut room = Room {
            opens: true,
            ..Default::default()
        };
        let mine = status("host", "C3", 0);
        room.look(&mine, NOW, at).unwrap();
        assert_eq!(room.heard(&json!({ "known": false })), None);
        assert!(room.look(&mine, NOW, at).is_none());
        room.heard(&json!({ "known": true }));
        room.heard(&json!({ "known": false }));
        let asks = room.look(&mine, NOW, at).unwrap();
        assert_eq!(asks["do"], "enter", "it was the company's");
    }

    #[test]
    fn a_game_that_cannot_host_gives_the_room_back() {
        let at = Instant::now();
        let mut room = Room {
            opens: true,
            ..Default::default()
        };
        let failed = json!({ "role": "none", "error": "cannot host", "updated": NOW });
        assert!(
            room.look(&failed, NOW + 60, at).is_none(),
            "of an earlier game"
        );
        let over = room.look(&failed, NOW, at).unwrap();
        assert_eq!(
            (&over["do"], &over["session"]),
            (&json!("close"), &json!(""))
        );
        assert!(room.look(&failed, NOW, at + SAY_EVERY * 9).is_none());
        assert!(room.close().is_none());
    }

    #[test]
    fn a_game_that_could_not_join_at_all_asks_who_drives_there_now() {
        let at = Instant::now();
        let mut room = Room {
            code: Some("OPENOMSI-ABCDEF".into()),
            ..Default::default()
        };
        let failed = json!({ "role": "none", "error": "cannot join", "updated": NOW });
        assert!(room.look(&failed, NOW, at).is_none());
        let asks = room.look(&failed, NOW, at + ASK_AGAIN).unwrap();
        assert_eq!(
            (&asks["do"], &asks["hosts"]),
            (&json!("enter"), &json!(false)),
            "not agreed to"
        );
        assert_eq!(room.heard(&json!({})), None);
        room.goes_on = true;
        let asks = room.look(&failed, NOW, at + ASK_AGAIN * 2).unwrap();
        assert_eq!(asks["hosts"], true);
        assert_eq!(room.heard(&json!({ "host": true })), Some(Next::Host));
    }

    #[test]
    fn the_answer_counts_as_it_is_now_and_not_in_streamer_mode() {
        let dir = std::env::temp_dir().join(format!("openomsi-may-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!may_go_on(&dir));
        agree(&dir, true).unwrap();
        assert!(may_go_on(&dir));
        std::fs::write(dir.join("settings.cfg"), "streamer_mode=1\n").unwrap();
        assert!(!may_go_on(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_game_is_in_its_room_until_it_leaves_and_can_be_in_one_again() {
        let id = "a".repeat(32);
        let none = || Some(std::env::temp_dir().join("openomsi-no-such-status.json"));
        for _ in 0..2 {
            keep(Some(&id), "maps/Town/global.cfg", None, none());
            assert!(is_kept());
            leave();
            assert!(!is_kept() && !goes_on());
        }
        keep(None, "maps/Town/global.cfg", None, none());
        assert!(!is_kept());
    }

    #[test]
    fn the_answer_about_going_on_is_kept() {
        let dir = std::env::temp_dir().join(format!("openomsi-agreed-{}", std::process::id()));
        assert_eq!(agreed(&dir), None);
        for on in [true, false] {
            agree(&dir, on).unwrap();
            assert_eq!(agreed(&dir), Some(on));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_session_hosted_later_is_not_told() {
        let (mut room, at) = (Room::default(), Instant::now());
        room.look(&status("host", "A1", 0), NOW, at).unwrap();
        let later = at + SAY_EVERY * 2;
        assert!(
            room.look(&status("host", "FRIENDS", 0), NOW, later)
                .is_none()
        );
    }
}
