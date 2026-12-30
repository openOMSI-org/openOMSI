//! Object ids that a map uses more than once.
//!
//! A map put together from several others can give a bus stop and, on another tile, a tree or
//! a sign the same id (45 of the 201 stops of Berlin 186's timetable). The timetable names a
//! stop by that id alone and means the stop, whichever tile is read or placed last (#5257).

use crate::map_index::MapIndex;
use hashbrown::{HashMap, HashSet};
use rayon::prelude::*;
use std::path::PathBuf;

/// A tile's grid position.
pub type Key = (i32, i32);

/// The files of a tile's objects: (object id, index of its file), and the files once each.
#[derive(Default)]
pub struct ObjectFiles {
    ids: Vec<(i64, u32)>,
    files: Vec<String>,
}

impl ObjectFiles {
    /// The objects of one tile, as (id, file).
    pub fn new<'a>(objects: impl Iterator<Item = (i64, &'a str)>) -> ObjectFiles {
        let mut out = ObjectFiles::default();
        let mut by_name: HashMap<&str, u32> = HashMap::new();
        for (id, file) in objects {
            let k = *by_name.entry(file).or_insert_with(|| {
                out.files.push(file.to_string());
                out.files.len() as u32 - 1
            });
            out.ids.push((id, k));
        }
        out
    }

    /// Every object's id and file.
    pub fn iter(&self) -> impl Iterator<Item = (i64, &str)> {
        self.ids
            .iter()
            .map(|&(id, k)| (id, self.files[k as usize].as_str()))
    }
}

/// The objects (tile, id) whose id a bus stop of another tile has as well. `is_stop` says of
/// a file whether it is a bus stop's; it is asked only about ids found on more than one tile,
/// once per file. A tile may come in several parts.
pub fn beside_a_stop(
    tiles: &[(Key, &ObjectFiles)],
    is_stop: &(dyn Fn(&str) -> bool + Sync),
) -> HashSet<(Key, i64)> {
    let mut first: HashMap<i64, Key> = HashMap::new();
    let mut shared: HashSet<i64> = HashSet::new();
    for (key, objects) in tiles {
        for (id, _) in objects.iter() {
            if *first.entry(id).or_insert(*key) != *key {
                shared.insert(id);
            }
        }
    }
    if shared.is_empty() {
        return HashSet::new();
    }
    let holders: Vec<(Key, i64, &str)> = tiles
        .iter()
        .flat_map(|(key, objects)| {
            objects
                .iter()
                .filter(|(id, _)| shared.contains(id))
                .map(|(id, file)| (*key, id, file))
        })
        .collect();
    let files: HashSet<&str> = holders.iter().map(|h| h.2).collect();
    let files: Vec<&str> = files.into_iter().collect();
    let stop_files: Vec<&str> = files.into_par_iter().filter(|f| is_stop(f)).collect();
    let stop_files: HashSet<&str> = stop_files.into_iter().collect();
    let stops: HashSet<(Key, i64)> = holders
        .iter()
        .filter(|h| stop_files.contains(h.2))
        .map(|h| (h.0, h.1))
        .collect();
    let stop_ids: HashSet<i64> = stops.iter().map(|s| s.1).collect();
    holders
        .iter()
        .map(|h| (h.0, h.1))
        .filter(|h| stop_ids.contains(&h.1) && !stops.contains(h))
        .collect()
}

impl MapIndex {
    /// Find the objects that share a bus stop's id (`beside_stop`) among those of `tiles`.
    pub(crate) fn note_beside_stops<'a>(
        &mut self,
        tiles: impl Iterator<Item = (Key, &'a ObjectFiles)>,
        resolve: &(dyn Fn(&str) -> PathBuf + Sync),
    ) {
        let tiles: Vec<(Key, &ObjectFiles)> = tiles.collect();
        self.beside_stop = beside_a_stop(&tiles, &|file| {
            omsi_scenery::SceneryObject::load(&resolve(file)).is_ok_and(|sco| sco.is_bus_stop)
        });
    }

    /// Take over the objects and stops of tile `key` from its own index `part`. Of an id on
    /// several tiles the last one read counts, but a bus stop before anything else, for its
    /// place and its numbers.
    pub(crate) fn take_objects(&mut self, key: Key, part: &mut MapIndex) {
        let beside = &self.beside_stop;
        if !beside.is_empty() {
            let keep = |id: &i64| !beside.contains(&(key, *id));
            part.stop_weights.retain(|id, _| keep(id));
            part.stop_enter.retain(|id, _| keep(id));
            part.stop_side.retain(|id, _| keep(id));
            part.stop_length.retain(|id, _| keep(id));
        }
        for (id, v) in std::mem::take(&mut part.objects) {
            if let Some(prev) = self.objects.get(&id).filter(|prev| prev.0 != v.0) {
                self.duplicates.insert((prev.0, id), (prev.1, prev.2));
                self.duplicates.insert((v.0, id), (v.1, v.2));
                if self.beside_stop.contains(&(v.0, id)) {
                    continue;
                }
            }
            self.objects.insert(id, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_shares_an_id_with_a_stop_stands_back() {
        let asked = parking_lot::Mutex::new(Vec::new());
        let files = |objects: &[(i64, &'static str)]| ObjectFiles::new(objects.iter().copied());
        let a = files(&[(1, "stop"), (2, "tree"), (3, "stop"), (4, "rock")]);
        let b = files(&[(1, "sign"), (2, "sign"), (3, "stop")]);
        let c = files(&[(1, "tree"), (5, "stop")]);
        // (the first tile in two parts: 4 is there twice, but on one tile)
        let more = files(&[(4, "post")]);
        let tiles = [((0, 0), &a), ((1, 0), &b), ((2, 0), &c), ((0, 0), &more)];
        let beside = beside_a_stop(&tiles, &|f| {
            asked.lock().push(f.to_string());
            f == "stop"
        });
        // (2 is no stop's, of the two stops 3 neither stands back, 5 is there once)
        assert_eq!(beside, HashSet::from([((1, 0), 1), ((2, 0), 1)]));
        let mut asked = asked.into_inner();
        asked.sort();
        assert_eq!(asked, ["sign", "stop", "tree"]);
    }

    /// Two maps in one: the stop of one tile and the tree of another both have id 77. The
    /// index gives the id to the stop, with its numbers, whichever tile is read last.
    #[test]
    fn the_index_gives_a_shared_id_to_the_bus_stop() {
        let dir = std::env::temp_dir().join(format!("omsi-shared-ids-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("stop.sco"), "[busstop]\n").unwrap();
        std::fs::write(dir.join("tree.sco"), "[fixed]\n").unwrap();
        let object = |file: &str, x: i32, strings: &str| {
            format!("[version]\n14\n\n[object]\n0\n{file}\n77\n{x}\n20\n0\n0\n0\n0\n{strings}\n")
        };
        let (stop, tree) = (dir.join("tile_0_0.map"), dir.join("tile_5_0.map"));
        std::fs::write(&stop, object("stop.sco", 10, "2\nTown Hall\n12")).unwrap();
        std::fs::write(&tree, object("tree.sco", 30, "2\na\nb")).unwrap();
        let resolve = |f: &str| dir.join(f);
        let build = |tiles: &[(usize, i32, i32, std::path::PathBuf)]| {
            crate::map_index::MapIndex::build(tiles, &[], &resolve)
        };
        let alone = build(&[(0, 0, 0, stop.clone())]);
        let (s, t) = ((0, 0, 0, stop), (1, 5, 0, tree));
        for tiles in [[s.clone(), t.clone()], [t, s]] {
            let index = build(&tiles);
            assert_eq!(index.objects[&77].0, (0, 0));
            assert_eq!(index.objects[&77], alone.objects[&77]);
            assert_eq!(index.stop_weights[&77], alone.stop_weights[&77]);
            assert_eq!(index.stop_enter[&77], alone.stop_enter[&77]);
            assert_eq!(index.duplicates.len(), 2);
            assert_eq!(index.beside_stop, HashSet::from([((5, 0), 77)]));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
