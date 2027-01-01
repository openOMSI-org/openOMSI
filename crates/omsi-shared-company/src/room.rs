//! The room where a company drives on a map: who asks opens it or is told its code, and the
//! game that hosts it tells the service so, as long as it does.

use super::*;
use std::path::PathBuf;
use std::sync::MutexGuard;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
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
    goes_on: bool,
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

/// Whether it may host that room when its host leaves: the player has agreed to it.
pub fn goes_on() -> bool {
    kept().as_ref().is_some_and(|k| k.goes_on)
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

/// Until `end` or `leave`: `map` is opened, or the room there joined with the code `join`;
/// `status` is the game's file about its session.
pub fn keep(company: Option<&str>, map: &str, join: Option<&str>, status: Option<PathBuf>) {
    leave();
    let (Some(id), Some(status)) = (company.filter(|id| is_number(id)), status) else {
        return;
    };
    let goes_on = agreed(&core::data_dir()) == Some(true);
    let mut room = Room {
        map: map.into(),
        code: join.map(str::to_string),
        opens: join.is_none(),
        goes_on,
        ..Default::default()
    };
    let (id, (tx, rx), (found, next)) = (id.to_string(), channel(), channel());
    let started = std::thread::Builder::new()
        .name("company-room".into())
        .spawn(move || {
            let dir = core::data_dir();
            loop {
                let over = rx.recv_timeout(LOOK_EVERY) != Err(RecvTimeoutError::Timeout);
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
    said: Option<(Instant, String)>,
    opens: bool,
    /// What this game joins with, until it has to host itself.
    code: Option<String>,
    asked: Option<Instant>,
    goes_on: bool,
}

impl Room {
    /// What to tell the service about the session as it is now.
    fn look(&mut self, status: &Value, now: u64, at: Instant) -> Option<Value> {
        let text = |name: &str| status[name].as_str().unwrap_or_default().to_string();
        let session = text("session");
        if session.is_empty() || status["updated"].as_u64().is_none_or(|u| u + STALE < now) {
            // (a big map: the room stays reserved while it loads)
            return self.enter(self.opens, SAY_EVERY, at);
        }
        if text("role") == "client" {
            if self.hosted.is_empty() && status["connected"] == true {
                self.joined = session;
            }
            return self.enter(self.code.is_some(), ASK_AGAIN, at);
        }
        let code = text("code");
        if text("role") != "host"
            || code.is_empty()
            || !(self.hosted.is_empty() || self.hosted == session)
            || !(self.joined.is_empty() || self.goes_on)
        {
            return None;
        }
        self.players = status["players"].as_array().map_or(0, Vec::len) + 1;
        let fresh = |s: &(Instant, String)| s.1 == code && at < s.0 + SAY_EVERY;
        if self.said.as_ref().is_some_and(fresh) {
            return None;
        }
        (self.hosted, self.map) = (session, text("map"));
        self.said = Some((at, code.clone()));
        Some(json!({
            "do": "tell", "map": self.map, "code": code, "session": self.hosted,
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
        Some(json!({ "do": "enter", "map": self.map }))
    }

    fn heard(&mut self, told: &Value) -> Option<Next> {
        let code = self.code.as_mut()?;
        if told["host"] == true {
            self.code = None;
            return Some(Next::Host);
        }
        let new = told["code"].as_str().filter(|c| c != code)?;
        *code = new.into();
        Some(Next::Join(new.into()))
    }

    /// With others in it the next host goes on with the room.
    fn close(&self) -> Option<Value> {
        (!self.hosted.is_empty() && self.players < 2)
            .then(|| json!({ "do": "close", "map": self.map, "session": self.hosted }))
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
        room.look(&status("host", "A1", 0), NOW, at).unwrap();
        assert!(room.look(&Value::Null, NOW, at + SAY_EVERY * 3).is_none());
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
    fn a_session_hosted_later_or_over_is_not_told() {
        let (mut room, at) = (Room::default(), Instant::now());
        room.look(&status("host", "A1", 0), NOW, at).unwrap();
        let later = at + SAY_EVERY * 2;
        assert!(
            room.look(&status("host", "FRIENDS", 0), NOW, later)
                .is_none()
        );
        assert!(
            room.look(&status("host", "A1", 0), NOW + 60, later)
                .is_none()
        );
        assert!(room.look(&Value::Null, NOW, later).is_none());
    }
}
