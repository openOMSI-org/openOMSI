//! Whose figure sits at the wheel: the map's drivers, the player's own, another player's.

use super::character;
use omsi_sim::human::HumanType;
use std::sync::Arc;

/// The driver figure: one of the map's `drivers.txt` (the human files OMSI draws at the
/// wheel of its buses - Spandau and Grundorf name `humans\\axyz\\man01.hum`; OMSI
/// reads the list with the map, the original), chosen by `pick`; without the list OMSI's own
/// driver figure `Humans/*/DBC_man04_driver.hum`. Each file is read once.
pub fn driver_type(world: &crate::World, pick: u64) -> Option<Arc<HumanType>> {
    type_in(&world.map_dir, &world.root, pick)
}

/// The same without the world, for the worker that reads a figure ahead.
pub(crate) fn type_in(
    map_dir: &std::path::Path,
    root: &std::path::Path,
    pick: u64,
) -> Option<Arc<HumanType>> {
    let paths = driver_files(map_dir, root);
    let path = paths.get((pick % paths.len().max(1) as u64) as usize)?;
    cached_type(path)
}

/// The figure files the map's drivers are picked from.
fn driver_files(map_dir: &std::path::Path, root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let listed: Vec<std::path::PathBuf> =
        omsi_map::ailists::load_list(&map_dir.join("drivers.txt"))
            .iter()
            .map(|l| omsi_cfg::resolve_path(root, l))
            .collect();
    if listed.is_empty() {
        let mut found: Vec<std::path::PathBuf> = Vec::new();
        for r in omsi_cfg::content_dirs("Humans") {
            for (group, is_dir) in omsi_cfg::vfs::list_dir(&r).unwrap_or_default() {
                if !is_dir {
                    continue;
                }
                let d = r.join(&group);
                for (n, _) in omsi_cfg::vfs::list_dir(&d).unwrap_or_default() {
                    let lower = n.to_string_lossy().to_ascii_lowercase();
                    if lower.ends_with(".hum") && lower.contains("driver") {
                        found.push(d.join(&n));
                    }
                }
            }
        }
        found.sort_by_key(|p| {
            let n = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            (!n.starts_with("dbc_man04"), n)
        });
        found.truncate(1);
        found
    } else {
        listed
    }
}

/// The player's own figure, at the wheel and on foot, so that getting out of the bus or having
/// none changes no clothes: the character they chose, else the map's driver.
pub fn player_type(world: &crate::World) -> Option<Arc<HumanType>> {
    character::mine().or_else(|| driver_type(world, 0))
}

/// The figure another player's game names (`Pose::figure`), where this computer has it. One of the
/// map's own drivers is there at once, any other file is read in the background.
pub fn others_type(world: &crate::World, figure: &str) -> Option<Arc<HumanType>> {
    match own_driver(&world.map_dir, &world.root, figure) {
        Some(path) => cached_type(&path),
        None => character::ready_figure(&world.root, figure),
    }
}

/// The file of `figure`, if the map's drivers are picked from it.
fn own_driver(
    map_dir: &std::path::Path,
    root: &std::path::Path,
    figure: &str,
) -> Option<std::path::PathBuf> {
    use std::collections::HashMap;
    use std::path::PathBuf;
    type Known = (PathBuf, Vec<PathBuf>, HashMap<String, Option<PathBuf>>);
    static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
    const MOST: usize = 256;
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.as_ref().is_none_or(|k| k.0 != map_dir) {
        *known = Some((
            map_dir.to_path_buf(),
            driver_files(map_dir, root),
            HashMap::new(),
        ));
    }
    let (_, files, asked) = known.as_mut()?;
    if let Some(own) = asked.get(figure) {
        return own.clone();
    }
    let own = match character::id_of(figure) {
        Some(_) => None,
        None => character::human_file(figure)
            .map(|rel| omsi_cfg::resolve_path(root, &rel))
            .filter(|path| files.contains(path)),
    };
    if asked.len() >= MOST {
        asked.clear();
    }
    asked.insert(figure.to_string(), own.clone());
    own
}

/// A driver figure's type, read once per file.
pub fn cached_type(path: &std::path::Path) -> Option<Arc<HumanType>> {
    static TYPES: std::sync::Mutex<
        Option<std::collections::HashMap<std::path::PathBuf, Option<Arc<HumanType>>>>,
    > = std::sync::Mutex::new(None);
    let path = path.to_path_buf();
    let mut types = TYPES.lock().unwrap_or_else(|e| e.into_inner());
    types
        .get_or_insert_with(Default::default)
        .entry(path.clone())
        .or_insert_with(|| {
            HumanType::load(&path)
                .map_err(|e| log::warn!("driver {}: {e:#}", path.display()))
                .ok()
                .map(Arc::new)
        })
        .clone()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_driver_of_the_map_is_told_from_a_file_picked_by_hand() {
        let root = std::env::temp_dir().join(format!("openomsi-drivers-{}", std::process::id()));
        let map = root.join("maps/M");
        std::fs::create_dir_all(&map).unwrap();
        std::fs::create_dir_all(root.join("Humans/A")).unwrap();
        for f in ["one", "two", "other"] {
            std::fs::write(root.join(format!("Humans/A/{f}.hum")), "").unwrap();
        }
        std::fs::write(
            map.join("drivers.txt"),
            "Humans\\A\\one.hum\r\nHumans\\A\\two.hum\r\n",
        )
        .unwrap();
        for _ in 0..2 {
            let own = |f: &str| super::own_driver(&map, &root, f).is_some();
            assert!(own("Humans/A/one.hum") && own("Humans/A/two.hum"));
            assert!(!own("Humans/A/other.hum") && !own("../A/one.hum") && !own(""));
        }
        std::fs::remove_dir_all(&root).ok();
    }
}
