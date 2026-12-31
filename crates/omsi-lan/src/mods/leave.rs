//! What a joining game takes of a host's list: only what the host checked its authors' leave for
//! (`guard`), and only if the player wants it (`upload::take_from_host`).

use super::{Manifest, identity::VehicleManifest, upload};

impl Manifest {
    /// The list with nothing in it that may not be fetched; `selected`: of a server's own bus
    /// the player chose to drive, which there is no joining without.
    pub(super) fn with_leave(mut self, selected: bool) -> Result<Self, String> {
        if !self.allowed_only && !self.entries.is_empty() {
            // (a host of an earlier version asks no author)
            if selected {
                return Err("this server runs an older version, which does not check whether its buses may be passed on: choose a bus of your own, or it has to be updated first".into());
            }
            log::info!(
                "LAN mods: the host's version does not check what may be passed on: nothing is fetched"
            );
            self.entries.clear();
        }
        if !selected && !upload::taking() {
            self.entries.clear();
        }
        Ok(self)
    }
}

/// A bus's list as a host answers it, with its word that the authors' leave was checked.
#[derive(serde::Serialize)]
pub(super) struct Checked<'a> {
    #[serde(flatten)]
    list: &'a VehicleManifest,
    allowed_only: bool,
}

impl<'a> Checked<'a> {
    pub(super) fn new(list: &'a VehicleManifest) -> Self {
        Checked {
            list,
            allowed_only: true,
        }
    }
}

/// Does the host's answer `body` give that word? One of an earlier version does not.
pub(super) fn checked(body: &[u8]) -> bool {
    #[derive(Default, serde::Deserialize)]
    struct Word {
        #[serde(default)]
        allowed_only: bool,
    }
    serde_json::from_slice::<Word>(body)
        .unwrap_or_default()
        .allowed_only
}

#[cfg(test)]
mod tests {
    use super::super::{Entry, vehicles::TEST_LOCK};
    use super::*;

    #[test]
    fn only_checked_lists_are_taken_and_only_when_wanted() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let list = |allowed_only| Manifest {
            entries: vec![Entry {
                path: "Vehicles/A/a.bus".into(),
                size: 1,
                sha256: String::new(),
            }],
            allowed_only,
            ..Default::default()
        };
        let left = |allowed, selected| list(allowed).with_leave(selected).map(|m| m.entries.len());
        assert_eq!(left(true, false), Ok(0), "nobody agreed to anything");
        assert_eq!(left(true, true), Ok(1), "the bus the player chose");
        assert!(left(false, true).is_err());
        let _travel = upload::let_buses_travel();
        assert_eq!(left(true, false), Ok(1));
        assert_eq!(left(false, false), Ok(0), "a host that asks no author");
        upload::take_from_host(false);
        assert_eq!(left(true, false), Ok(0), "not wanted this time");
    }
}
