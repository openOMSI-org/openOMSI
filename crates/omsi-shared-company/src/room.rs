//! The room where a company drives on a map: who asks opens it or is told its code, and the
//! game that hosts it tells the service so, as long as it does.

use super::*;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Instant;

const LOOK_EVERY: Duration = Duration::from_secs(3);
const SAY_EVERY: Duration = Duration::from_secs(60);
/// The game writes its status every two seconds: an older one is of a session that is over.
const STALE: u64 = 20;
const GOODBYE: Duration = Duration::from_secs(2);

type Keeper = (Sender<()>, JoinHandle<()>);

static KEPT: OnceLock<Mutex<Option<Keeper>>> = OnceLock::new();

/// Whether this game was started into its company's room.
pub fn is_kept() -> bool {
    KEPT.get().is_some()
}

/// Until `end`, `status` being the game's file about its session.
pub fn keep(company: Option<&str>, status: Option<PathBuf>) {
    let (Some(id), Some(status)) = (company.filter(|id| is_number(id)), status) else {
        return;
    };
    let (id, (tx, rx)) = (id.to_string(), channel());
    let started = std::thread::Builder::new()
        .name("company-room".into())
        .spawn(move || {
            let dir = core::data_dir();
            let Ok(me) = Player::of(&dir) else { return };
            let mut room = Room::default();
            loop {
                let over = rx.recv_timeout(LOOK_EVERY) != Err(RecvTimeoutError::Timeout);
                let say = if over {
                    room.close()
                } else {
                    let status = std::fs::read(&status).ok();
                    let status = status.and_then(|b| serde_json::from_slice(&b).ok());
                    room.look(&status.unwrap_or_default(), now_ms() / 1000, Instant::now())
                };
                if let Some(what) = say
                    && me.room(&id, what).is_err()
                {
                    room.said = None;
                }
                if over {
                    return;
                }
            }
        });
    if let Ok(thread) = started {
        let _ = KEPT.set(Mutex::new(Some((tx, thread))));
    }
}

/// At the end of the game, which does not wait long for the service.
pub fn end() {
    let kept = KEPT.get().and_then(|k| k.lock().ok()?.take());
    if let Some((tx, thread)) = kept {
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
}

impl Room {
    /// What to tell the service about the session as it is now.
    fn look(&mut self, status: &Value, now: u64, at: Instant) -> Option<Value> {
        let text = |name: &str| status[name].as_str().unwrap_or_default().to_string();
        let session = text("session");
        if session.is_empty() || status["updated"].as_u64().is_none_or(|u| u + STALE < now) {
            return None;
        }
        if text("role") == "client" {
            if self.hosted.is_empty() && status["connected"] == true {
                self.joined = session;
            }
            return None;
        }
        let code = text("code");
        if text("role") != "host"
            || code.is_empty()
            || !(self.hosted.is_empty() || self.hosted == session)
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
        assert!(room.close().is_none(), "not its room");
        let said = room.look(&status("host", "B2", 1), NOW, at).unwrap();
        assert_eq!(
            (&said["after"], &said["players"]),
            (&json!("A1"), &json!(2))
        );
        assert!(room.close().is_none(), "somebody is still there");
        room.look(&status("host", "B2", 0), NOW, at);
        assert_eq!(room.close().unwrap()["session"], "B2");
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
