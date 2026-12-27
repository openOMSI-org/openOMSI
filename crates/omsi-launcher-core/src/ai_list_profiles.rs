//! Profiles of the AI Lists page (#4257): a map's changed groups and line rules kept under a
//! name, to go from one set of cars and buses to another with one choice. A file for each map
//! in `~/.openomsi/ai_list_profiles/`. A profile does nothing to the map by itself: the page
//! puts it into its editor, and saving there writes the map's files as ever.

use super::ai_lists::{GroupJson, RuleJson};
use super::*;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ListsProfile {
    /// The groups that differ from the map's own.
    #[serde(default)]
    pub groups: Vec<GroupJson>,
    #[serde(default)]
    pub rules: Vec<RuleJson>,
}

type Profiles = BTreeMap<String, ListsProfile>;

#[derive(Serialize, Deserialize)]
struct MapProfiles {
    map: String,
    profiles: Profiles,
}

/// The file of `map`'s profiles: the map's folder as far as a file name can hold it, and a
/// number worked out from the whole path, so that two maps never share a file.
fn file_of(base: &Path, map: &str) -> PathBuf {
    let map = map.trim().replace('\\', "/").to_ascii_lowercase();
    let folder = map.rsplit('/').nth(1).unwrap_or(&map);
    let readable: String = folder
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(40)
        .collect();
    let hash = map.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    base.join("ai_list_profiles")
        .join(format!("{readable}-{:08x}.json", hash as u32))
}

fn read(path: &Path) -> Result<Profiles> {
    let text = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Profiles::new()),
        read => read?,
    };
    let kept: MapProfiles =
        serde_json::from_str(&text).with_context(|| path.display().to_string())?;
    Ok(kept.profiles)
}

/// The profiles of `map`, after a change when there is a `name`: `profile` kept under it (one
/// of that name is replaced), or without a `profile` the one of that name deleted.
pub fn profiles(map: &str, name: Option<&str>, profile: Option<ListsProfile>) -> Result<Value> {
    Ok(json!(profiles_in(&data_dir(), map, name, profile)?))
}

fn profiles_in(
    base: &Path,
    map: &str,
    name: Option<&str>,
    profile: Option<ListsProfile>,
) -> Result<Profiles> {
    let path = file_of(base, map);
    // (a file that cannot be read is an error, not an empty list a save would replace it with)
    let mut all = read(&path)?;
    let Some(name) = name else {
        return Ok(all);
    };
    match profile {
        Some(profile) => {
            let name: String = name.chars().filter(|c| !c.is_control()).collect();
            let name: String = name.trim().chars().take(40).collect();
            if name.is_empty() {
                return Err(anyhow!("Give the profile a name."));
            }
            all.insert(name, profile);
        }
        None => {
            all.remove(name);
        }
    }
    let kept = MapProfiles {
        map: map.to_string(),
        profiles: all,
    };
    std::fs::create_dir_all(path.parent().context("folder")?)?;
    omsi_cfg::write_whole(&path, serde_json::to_string_pretty(&kept)?.as_bytes())?;
    Ok(kept.profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BERLIN: &str = "maps/Berlin/global.cfg";

    fn folder(tag: &str) -> PathBuf {
        let name = format!("openomsi-ai-profiles-{tag}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn only(line: &str) -> ListsProfile {
        let rules = vec![RuleJson {
            line: line.into(),
            mode: "only".into(),
            factor: 1.0,
            types: vec!["Vehicles\\a\\b.bus".into()],
            numbers: Vec::new(),
        }];
        ListsProfile {
            groups: Vec::new(),
            rules,
        }
    }

    /// A line with buses of its own, by their fleet numbers (#5368).
    fn own(line: &str) -> ListsProfile {
        let mut profile = only(line);
        profile.rules[0].mode = "own".into();
        profile.rules[0].numbers = vec!["1801".into(), "1802".into()];
        profile
    }

    #[test]
    fn a_map_keeps_its_profiles() {
        let dir = folder("kept");
        let all = |map: &str| profiles_in(&dir, map, None, None).unwrap();
        assert!(all(BERLIN).is_empty());
        profiles_in(&dir, BERLIN, Some(" Winter "), Some(only("5"))).unwrap();
        profiles_in(&dir, BERLIN, Some("Summer"), Some(own("6"))).unwrap();
        profiles_in(&dir, BERLIN, Some("Winter"), Some(only("7"))).unwrap();
        // the same map however its path is written, and no other
        let kept = all("Maps\\berlin\\Global.cfg");
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["Summer", "Winter"]);
        assert_eq!(kept["Winter"], only("7"));
        assert_eq!(kept["Summer"], own("6"));
        assert!(all("maps/Other/Berlin/global.cfg").is_empty());
        profiles_in(&dir, BERLIN, Some("Winter"), None).unwrap();
        assert_eq!(all(BERLIN).len(), 1);
        assert!(profiles_in(&dir, BERLIN, Some("  "), Some(only("5"))).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_not_written_over() {
        let dir = folder("damaged");
        let file = file_of(&dir, BERLIN);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ not json").unwrap();
        assert!(profiles_in(&dir, BERLIN, Some("Winter"), Some(only("5"))).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
