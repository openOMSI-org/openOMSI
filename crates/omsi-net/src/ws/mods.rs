//! `GET /mods`: which mods a session uses - its players' buses, the map and what it is built
//! of, the traffic's vehicles - and which of them may be passed on, so the launcher can show a
//! player before they join what is missing here and what becomes of it. No player is named.

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::sync::{Arc, RwLock};
use std::time::Duration;

#[path = "mods_hash.rs"]
pub(super) mod mods_hash;

/// A bus, a map, or a folder of objects, splines or vehicles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMod {
    /// The bus's or map's file, or the folder, from the content root.
    pub path: String,
    /// The session passes it on to a player who lacks it: its author allows it.
    pub share: bool,
    /// How much that is, where it is known.
    pub bytes: u64,
    /// What its author says of it.
    pub author: String,
    pub link: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMods {
    /// Who runs the session agreed to pass mods on at all.
    pub sharing: bool,
    pub map: SessionMod,
    /// `parts` and `traffic` are worked out (they are looked up when first asked for).
    pub ready: bool,
    /// The folders are compared (None: a server from before they were).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hashes_ready: Option<bool>,
    pub parts: Vec<SessionMod>,
    pub traffic: Vec<SessionMod>,
    pub sounds: Vec<SessionMod>,
    pub buses: Vec<SessionMod>,
    pub vehicles: Vec<SessionMod>,
}

/// The most of each list that is told and taken.
pub const MOST: usize = 2000;
const MAX_ANSWER: u64 = 2 << 20;

type Answer = Arc<dyn Fn() -> SessionMods + Send + Sync>;
static ANSWER: RwLock<Option<Answer>> = RwLock::new(None);

/// Who answers `GET /mods` on every gateway of this process.
pub fn answer_mods(answer: impl Fn() -> SessionMods + Send + Sync + 'static) {
    *ANSWER.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(answer));
}

/// The answer to `GET /mods`: None while no session here answers it.
pub(super) fn body() -> Option<Vec<u8>> {
    let answer = ANSWER.read().unwrap_or_else(|e| e.into_inner()).clone()?;
    serde_json::to_vec(&answer()).ok()
}

/// A path that lies in a content folder: what another machine names is shown and looked up here.
pub fn plain_path(p: &str) -> bool {
    let parts: Vec<&str> = p.split('/').collect();
    p.len() <= 300
        && parts.len() >= 2
        && parts
            .iter()
            .all(|c| !c.trim().is_empty() && !matches!(*c, "." | ".."))
        && !p
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
}

impl SessionMods {
    /// What another machine told, without what is no path and what is too much.
    fn checked(mut self) -> SessionMods {
        let clean = |m: &mut SessionMod| {
            if !mods_hash::is_folder_hash(&m.hash) {
                m.hash.clear();
            }
        };
        for list in [
            &mut self.parts,
            &mut self.traffic,
            &mut self.sounds,
            &mut self.buses,
            &mut self.vehicles,
        ] {
            list.retain(|m| plain_path(&m.path));
            list.truncate(MOST);
            for m in list {
                clean(m);
            }
        }
        if !plain_path(&self.map.path) {
            self.map = SessionMod::default();
        } else {
            clean(&mut self.map);
        }
        self
    }
}

/// Ask the gateway at `base` (`ServerInfo::reached_at`) for its session's mods. A game of a
/// version before has no such page: an error.
pub fn query_mods(base: &str) -> Result<SessionMods, String> {
    let base = super::http_base(base).ok_or("no web address")?;
    let answer = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(6))
        .user_agent("openOMSI")
        .build()
        .get(&format!("{base}/mods"))
        .call()
        .map_err(|e| e.to_string())?;
    let mut text = Vec::new();
    answer
        .into_reader()
        .take(MAX_ANSWER)
        .read_to_end(&mut text)
        .map_err(|e| e.to_string())?;
    serde_json::from_slice::<SessionMods>(&text)
        .map(SessionMods::checked)
        .map_err(|e| format!("the answer is not a list of mods: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_host_names_is_checked() {
        let valid_hash = format!("f1-{}", "ab".repeat(32));
        let item = |p: &str| SessionMod {
            path: p.into(),
            share: true,
            ..Default::default()
        };
        let told = SessionMods {
            map: item("../../etc/passwd"),
            parts: vec![
                SessionMod {
                    hash: valid_hash.clone(),
                    ..item("Sceneryobjects/House")
                },
                item("C:/Windows"),
                item("x"),
            ],
            sounds: vec![
                SessionMod {
                    hash: "bad-hash".into(),
                    ..item("Sounds/Pack")
                },
                item("../Sounds/Evil"),
            ],
            buses: vec![item("Vehicles/A/a.bus"), item("Vehicles/../../a.bus")],
            vehicles: vec![SessionMod {
                hash: valid_hash.clone(),
                ..item("Vehicles/B/b.bus")
            }],
            traffic: vec![item("Vehicles/B"); MOST + 5],
            ..Default::default()
        };
        // (as it goes over the wire)
        let text = serde_json::to_vec(&told).unwrap();
        let got = serde_json::from_slice::<SessionMods>(&text)
            .unwrap()
            .checked();
        assert_eq!(got.map, SessionMod::default());
        assert_eq!(
            got.parts,
            [SessionMod {
                hash: valid_hash.clone(),
                ..item("Sceneryobjects/House")
            }]
        );
        assert_eq!(got.sounds, [item("Sounds/Pack")]);
        assert_eq!(got.buses, [item("Vehicles/A/a.bus")]);
        assert_eq!(
            got.vehicles,
            [SessionMod {
                hash: valid_hash,
                ..item("Vehicles/B/b.bus")
            }]
        );
        assert_eq!(got.traffic.len(), MOST);
        // a later version's answer with more in it, or less, is read all the same
        let odd: SessionMods =
            serde_json::from_str(r#"{"new":1,"buses":[{"path":"Vehicles/A/a.bus"}]}"#).unwrap();
        assert!(
            !odd.buses[0].share
                && !odd.ready
                && odd.hashes_ready.is_none()
                && odd.sounds.is_empty()
                && odd.vehicles.is_empty()
        );
    }
}
