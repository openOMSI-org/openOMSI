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
pub(super) fn type_in(
    map_dir: &std::path::Path,
    root: &std::path::Path,
    pick: u64,
) -> Option<Arc<HumanType>> {
    let listed: Vec<std::path::PathBuf> =
        omsi_map::ailists::load_list(&map_dir.join("drivers.txt"))
            .iter()
            .map(|l| omsi_cfg::resolve_path(root, l))
            .collect();
    let path = if listed.is_empty() {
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
        found.into_iter().next()?
    } else {
        listed[(pick % listed.len() as u64) as usize].clone()
    };
    cached_type(&path)
}

/// The player's own figure, at the wheel and on foot, so that getting out of the bus or having
/// none changes no clothes: the character they chose, else the map's driver.
pub fn player_type(world: &crate::World) -> Option<Arc<HumanType>> {
    character::mine().or_else(|| driver_type(world, 0))
}

/// The figure another player's game names (`Pose::figure`), where this computer has it.
pub fn named_type(root: &std::path::Path, figure: &str) -> Option<Arc<HumanType>> {
    if let Some(id) = character::id_of(figure) {
        return character::get(id);
    }
    let path = omsi_cfg::resolve_path(root, figure);
    omsi_cfg::vfs::exists(&path)
        .then(|| cached_type(&path))
        .flatten()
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
