//! What a joining player takes of a list without the host's map: a few objects, if the map is
//! installed here.

use super::*;

/// Is `path` a file of a map's own folder?
fn is_map_file(path: &str) -> bool {
    path.split(['/', '\\'])
        .next()
        .is_some_and(|top| top.eq_ignore_ascii_case("maps"))
}

/// The most a player who has the host's map fetches of the objects it lacks for it.
const MAP_EXTRAS: u64 = 50 << 20;

/// Of the missing files `todo`, those of the smallest folders (`guard::group_of`) that fit in
/// `budget` together, and the folders left out.
fn few_missing(manifest: &Manifest, todo: &[usize], budget: u64) -> (Vec<usize>, Vec<String>) {
    let entries = &manifest.entries;
    let mut sizes: HashMap<String, u64> = HashMap::new();
    for k in todo {
        *sizes.entry(guard::group_of(&entries[*k].path)).or_default() += entries[*k].size;
    }
    let mut groups: Vec<(u64, String)> = sizes.into_iter().map(|(g, n)| (n, g)).collect();
    groups.sort();
    let mut total = 0u64;
    let fit = groups
        .iter()
        .take_while(|(n, _)| {
            total = total.saturating_add(*n);
            total <= budget
        })
        .count();
    let left_out: Vec<String> = groups.split_off(fit).into_iter().map(|(_, g)| g).collect();
    let taken: HashSet<String> = groups.into_iter().map(|(_, g)| g).collect();
    let todo = todo
        .iter()
        .copied()
        .filter(|k| taken.contains(&guard::group_of(&entries[*k].path)))
        .collect();
    (todo, left_out)
}

/// Is that a host's list without the map's own files?
pub(super) fn only(entries: &[Entry]) -> bool {
    !entries.iter().any(|e| is_map_file(&e.path))
}

/// Is the host's `map` not installed here?
pub(super) fn lacks(map: &str) -> bool {
    let lacks = !map.is_empty()
        && omsi_cfg::find_in_roots(map).is_none_or(|(r, _)| omsi_cfg::is_sandbox(&r));
    if lacks {
        log::info!("LAN mods: {map} is not installed here: nothing of what it uses is fetched");
    }
    lacks
}

/// Of the missing files `todo`, those fetched (`MAP_EXTRAS`), and the folders left out.
pub(super) fn limit(manifest: &Manifest, todo: Vec<usize>) -> (Vec<usize>, Vec<String>) {
    let (todo, left_out) = few_missing(manifest, &todo, MAP_EXTRAS);
    if !left_out.is_empty() {
        log::warn!(
            "LAN mods: too big to fetch, to be installed with the map: {}",
            left_out.join(", ")
        );
    }
    (todo, left_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hosting_game_passes_nothing_on() {
        let _lock = super::super::vehicles::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let content =
            std::env::temp_dir().join(format!("openomsi-map-extras-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&content);
        let write = |rel: &str, text: &str| {
            let p = content.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write("maps/ExtrasTest/global.cfg", "[name]\nExtrasTest\n");
        write(
            "maps/ExtrasTest/tile_0_0.map",
            "[object]\n0\nSceneryobjects\\ExtrasTest\\bench.sco\n",
        );
        write(
            "Sceneryobjects/ExtrasTest/bench.sco",
            "[friendlyname]\nbench\n",
        );
        omsi_cfg::add_content_root(content.clone());
        // PBR maps made on this computer stay here
        let made = content.join("Mods/PBR - ExtrasTest");
        write("Mods/PBR - ExtrasTest/openomsi-pbr.txt", "");
        for f in ["Sceneryobjects/ExtrasTest/bench", "maps/ExtrasTest/grass"] {
            write(&format!("Mods/PBR - ExtrasTest/{f}_orm.dds"), "");
        }
        omsi_cfg::add_content_root(made.clone());
        let listed = |passed_on| -> Vec<String> {
            let source = ModSource {
                root: content.join("no-installation"),
                map: "maps/ExtrasTest/global.cfg".into(),
                passed_on,
                ..Default::default()
            };
            let (m, sources) = collect(&source, false);
            assert_eq!(m.entries.len(), sources.len());
            m.entries.into_iter().map(|e| e.path).collect()
        };
        assert!(listed(true).is_empty(), "nobody agreed to the terms");
        let _travel = upload::let_buses_travel();
        assert!(listed(false).is_empty());
        assert_eq!(listed(true).len(), 3);
        omsi_cfg::remove_content_root(&made);
        omsi_cfg::remove_content_root(&content);
        let _ = std::fs::remove_dir_all(&content);
    }

    #[test]
    fn a_player_fetches_a_few_missing_objects_only() {
        let entry = |path: &str, size| Entry {
            path: path.into(),
            size,
            sha256: String::new(),
        };
        let entries = vec![
            entry("Sceneryobjects/Big/a.sco", 1),
            entry("Sceneryobjects/Big/texture/a.dds", 90),
            entry("Sceneryobjects/Bench/b.sco", 10),
            entry("Splines/Road/r.sli", 20),
            entry("Sceneryobjects/Here/h.sco", 5),
        ];
        let list = Manifest {
            entries,
            ..Default::default()
        };
        let (todo, left_out) = few_missing(&list, &[0, 1, 2, 3], 50);
        assert_eq!(todo, [2, 3]);
        assert_eq!(left_out, ["sceneryobjects/big"]);
        assert_eq!(few_missing(&list, &[2, 3], 30), (vec![2, 3], vec![]));
    }
}
