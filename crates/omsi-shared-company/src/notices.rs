//! What is new for the player in their companies since they last looked at them.

use super::*;
use omsi_launcher_lib::campaign::{Duty, Member, Message, Role};
use std::collections::{BTreeMap, BTreeSet};

const SEEN: &str = "shared-seen.json";

/// By company; what is not in it was never looked at on this device.
type Seen = BTreeMap<String, BTreeSet<String>>;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub(super) struct Notice {
    pub(super) company: String,
    /// The company's name.
    pub(super) name: String,
    /// "duty", "offer", "asks", "accepted" or "note".
    pub(super) kind: &'static str,
    pub(super) who: String,
    /// The line of a shift, or the note.
    pub(super) about: String,
    pub(super) date: String,
}

impl Notice {
    pub(super) fn told(&self, tr: game::Fill) -> String {
        let text = match self.kind {
            "duty" => "{who} gave you a shift on line {about}",
            "offer" => "{who} cannot drive line {about}. Who takes it?",
            "asks" => "{who} asks to join",
            "accepted" => "You are a member now",
            _ => "{who}: {about}",
        };
        let who = match self.who.as_str() {
            "" => tr("Somebody who has left", &[]),
            who => who.to_string(),
        };
        tr(text, &[("{who}", &who), ("{about}", &self.about)])
    }
}

/// Everything of a company the player could be told, under the name it is remembered by.
fn all(id: &str, told: &Value) -> Vec<(String, Notice)> {
    let c = &told["company"];
    let me = told["me"].as_str().unwrap_or_default();
    fn list<T: DeserializeOwned>(v: &Value) -> Vec<T> {
        serde_json::from_value(v.clone()).unwrap_or_default()
    }
    let members: Vec<Member> = list(&c["members"]);
    let named = |id: &str| {
        let m = members.iter().find(|m| m.id == id);
        m.map(|m| m.name.clone()).unwrap_or_default()
    };
    let notice = |kind, who: String, about: &str, date: &str| Notice {
        company: id.into(),
        name: c["name"].as_str().unwrap_or_default().into(),
        kind,
        who,
        about: about.into(),
        date: date.into(),
    };
    let duties = list::<Duty>(&c["board"]);
    let offered = duties
        .iter()
        .filter(|d| d.open() && d.offered && d.member != me);
    let offered = offered.map(|d| {
        let notice = notice("offer", named(&d.member), &d.shift.line, &d.date);
        (format!("offer {}", d.id), notice)
    });
    let given = duties
        .iter()
        .filter(|d| d.open() && d.member == me && !d.given.is_empty());
    let mut out: Vec<(String, Notice)> = given
        .map(|d| {
            let who = named(&d.given);
            (d.id.clone(), notice("duty", who, &d.shift.line, &d.date))
        })
        .chain(offered)
        .collect();
    let role = members.iter().find(|m| m.id == me).map(|m| m.role);
    if matches!(role, Some(Role::Director | Role::Dispatcher)) {
        let asks = list::<Member>(&c["waiting"]).into_iter();
        out.extend(asks.map(|m| {
            let key = format!("asks {}", m.id);
            (key, notice("asks", m.name, "", &m.since))
        }));
    }
    let notes = list::<Message>(&c["notes"]).into_iter();
    out.extend(notes.filter(|n| n.by != me).map(|n| {
        let who = named(&n.by);
        (
            format!("note{}", n.id),
            notice("note", who, &n.text, &n.date),
        )
    }));
    out
}

const WAITING: &str = "waiting";

/// What is new in an answer about company `id`; `look` is whether the player sees it now.
pub(super) fn of(dir: &Path, id: &str, told: &Value, look: bool) -> Result<Vec<Notice>, String> {
    let _one = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join(SEEN);
    // (a damaged file only forgets what was seen)
    let mut seen: Seen = stored(&path).ok().flatten().unwrap_or_default();
    let before = seen.get(id).cloned();
    let mut new = Vec::new();
    let now = if told["company"].is_object() {
        let all = all(id, told);
        let waited = before.as_ref().is_some_and(|b| b.contains(WAITING));
        if waited && !look {
            new.push(Notice {
                company: id.into(),
                name: told["company"]["name"].as_str().unwrap_or_default().into(),
                kind: "accepted",
                who: String::new(),
                about: String::new(),
                date: String::new(),
            });
        } else if let Some(b) = before.as_ref().filter(|_| !look) {
            new.extend(
                all.iter()
                    .filter(|(k, _)| !b.contains(k))
                    .map(|n| n.1.clone()),
            );
        }
        match &before {
            // (kept until the player looks; what is over is forgotten)
            Some(b) if !look => {
                let there = |k: &String| k == WAITING || all.iter().any(|(a, _)| a == k);
                Some(b.iter().filter(|k| there(k)).cloned().collect())
            }
            _ => Some(all.into_iter().map(|(k, _)| k).collect()),
        }
    } else if told["waiting"] == true {
        Some(BTreeSet::from([WAITING.to_string()]))
    } else if told["gone"] == true {
        None
    } else {
        return Ok(new);
    };
    if now != before {
        match now {
            Some(n) => seen.insert(id.into(), n),
            None => seen.remove(id),
        };
        save(&path, &seen)?;
    }
    Ok(new)
}

impl Player<'_> {
    /// Asks each company the player is in. One that does not answer has nothing new.
    pub(super) fn notices(&self) -> Answer {
        let mut new = Vec::new();
        for j in joined(self.dir)? {
            let Ok(told) = self.post(&format!("/v1/companies/{}", j.id), &json!({})) else {
                continue;
            };
            self.remember(&j.id, &told)?;
            new.extend(of(self.dir, &j.id, &told, false)?);
        }
        Ok(json!(new))
    }

    /// The player looks at a company: nothing in it is new any more.
    pub(super) fn seen(&self, id: &str) -> Answer {
        let told = self.post(&format!("/v1/companies/{id}"), &json!({}))?;
        of(self.dir, id, &told, true)?;
        Ok(json!(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(role: &str) -> Value {
        json!({ "me": "me", "company": {
            "name": "Town buses",
            "members": [{ "id": "me", "name": "Me", "role": role }, { "id": "bob", "name": "Bob", "role": "driver" }],
            "waiting": [{ "id": "cid", "name": "Cid" }],
            "board": [
                { "id": "duty1", "member": "me", "given": "bob", "state": "reserved", "shift": { "line": "76" } },
                { "id": "duty2", "member": "me", "given": "", "state": "reserved" },
                { "id": "duty3", "member": "me", "given": "bob", "state": "done" },
                { "id": "duty5", "member": "me", "offered": true, "state": "reserved" }],
            "notes": [{ "id": 2, "by": "bob", "text": "Hello" }, { "id": 1, "by": "me", "text": "Mine" }],
        }})
    }

    #[test]
    fn each_thing_is_new_until_the_player_looks() {
        let dir = std::env::temp_dir().join(format!("shared-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = "a".repeat(32);
        let new = |told: &Value, look| -> Vec<(&'static str, String)> {
            let new = of(&dir, &id, told, look).unwrap();
            new.into_iter().map(|n| (n.kind, n.about)).collect()
        };
        assert!(new(&json!({ "waiting": true }), false).is_empty());
        let (driver, boss) = (told("driver"), told("director"));
        for _ in 0..2 {
            assert_eq!(new(&driver, false), [("accepted", String::new())]);
        }
        assert!(new(&driver, true).is_empty() && new(&driver, false).is_empty());
        assert_eq!(new(&boss, false), [("asks", String::new())]);
        new(&boss, true);
        let mut more = boss.clone();
        more["company"]["notes"][0]["id"] = json!(3);
        more["company"]["board"][0]["id"] = json!("duty4");
        let offered = json!({ "id": "duty6", "member": "bob", "offered": true, "state": "reserved", "shift": { "line": "5" } });
        let board = more["company"]["board"].as_array_mut().unwrap();
        board.push(offered);
        let both = [("duty", "76"), ("offer", "5"), ("note", "Hello")];
        let both = both.map(|(kind, about)| (kind, about.to_string()));
        for _ in 0..2 {
            assert_eq!(new(&more, false), both);
        }
        assert!(new(&json!({ "error": "busy" }), false).is_empty());
        assert_eq!(new(&more, false), both, "an error forgets nothing");
        std::fs::write(dir.join(SEEN), "{").unwrap();
        assert!(new(&more, false).is_empty());
        new(&json!({ "gone": true }), false);
        assert!(
            new(&more, false).is_empty(),
            "the first look on a device is not news"
        );
    }
}
