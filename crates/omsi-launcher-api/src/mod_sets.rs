//! The player's sets of mods (#5347): each a name, the mods that are on in it and, if the
//! player wants, the map it goes with. Kept in the data folder (`mod-sets.json`); switching
//! the mods themselves is `mod_set_enabled`, one after another, as by hand.

use super::{Answer, core, err};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};

/// A mod as a set remembers it. Its id can change (a folder found in the content folder gets
/// one of its own when it is first switched), so what it holds and its name are kept too.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct ModSet {
    pub name: String,
    pub mods: Vec<Member>,
    /// The map file it is offered with ("": none).
    pub map: String,
}

fn file() -> PathBuf {
    core::data_dir().join("mod-sets.json")
}

pub fn get() -> Answer {
    Ok(json!(read(&file())?))
}

/// Keep `sets` as the whole list; the answer is the list as written.
pub fn save(sets: Vec<ModSet>) -> Answer {
    Ok(json!(write(&file(), sets)?))
}

fn read(file: &Path) -> Result<Vec<ModSet>, String> {
    match std::fs::read(file) {
        Ok(b) => serde_json::from_slice(&b).map_err(err),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(err(e)),
    }
}

fn write(file: &Path, sets: Vec<ModSet>) -> Result<Vec<ModSet>, String> {
    // (a file that cannot be read is not written over: it may only be damaged)
    read(file)?;
    let mut out: Vec<ModSet> = Vec::new();
    for mut s in sets {
        s.name = s.name.trim().to_string();
        let taken = |o: &ModSet| o.name.to_lowercase() == s.name.to_lowercase();
        if !s.name.is_empty() && !out.iter().any(taken) {
            out.push(s);
        }
    }
    let text = serde_json::to_vec_pretty(&out).map_err(err)?;
    omsi_cfg::write_whole(file, &text).map_err(err)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_are_kept_once_by_name_and_a_damaged_file_stays() {
        let dir = std::env::temp_dir().join(format!("omsi-mod-sets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mod-sets.json");
        assert_eq!(read(&file).unwrap(), Vec::new());
        let set = |name: &str, map: &str| ModSet {
            name: name.into(),
            map: map.into(),
            mods: vec![Member {
                id: "a".into(),
                name: "A".into(),
                path: "Vehicles/A".into(),
            }],
        };
        let kept = write(
            &file,
            vec![set(" Berlin ", "m"), set("berlin", ""), set(" ", "")],
        );
        assert_eq!(kept.unwrap(), vec![set("Berlin", "m")]);
        assert_eq!(read(&file).unwrap(), vec![set("Berlin", "m")]);
        std::fs::write(&file, "{ broken").unwrap();
        assert!(write(&file, Vec::new()).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
