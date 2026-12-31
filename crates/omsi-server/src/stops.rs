//! GPU-free publication of bus stops and passenger waiting places from OMSI
//! map records. The CPU PeopleSim consumes WorldData::lists, not a scene.
//!
//! Each tile's stops are kept, so that a tile that comes in later is added to the lists
//! without reading the others again.

use crate::world::HostWorld;
use glam::{DVec2, DVec3, Vec3};
use omsi_scenery::SceneryObject;
use omsi_sim::world_data::WaitingPlace;
use omsi_vehicle::PassengerCabin;
use omsi_world::map_index::{Pose, row_starts_before_its_spline, tile_row_objects};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type BusStop = (i64, DVec3, f64, String);
/// The stops of a tile and the places to wait on it.
pub(crate) type TileStops = (Vec<BusStop>, Vec<WaitingPlace>);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StopCounts {
    pub loaded_tiles: usize,
    pub bus_stops: usize,
    pub waiting_places: usize,
}

/// Compute world-space stop and waiting-point locations with the same object
/// rotation and passenger cabin convention as the graphical tile placement.
fn placed_stops(
    id: i64,
    strings: &[String],
    definition: &SceneryObject,
    pose: &Pose,
    cabin: Option<&PassengerCabin>,
) -> (Option<BusStop>, Vec<WaitingPlace>) {
    let heading = pose.heading();
    let stop = definition.is_bus_stop.then(|| {
        (
            id,
            pose.pos,
            heading,
            strings.first().cloned().unwrap_or_default(),
        )
    });
    let waiting = cabin
        .into_iter()
        .flat_map(|c| &c.pass_positions)
        .map(|p| WaitingPlace {
            object: id,
            origin: pose.pos,
            pos: pose.pos + pose.rot.transform_vector3(Vec3::from(p.pos)).as_dvec3(),
            face: heading + p.rot as f64,
            height: p.height,
        })
        .collect();
    (stop, waiting)
}

fn unique_keys(keys: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut seen = HashSet::with_capacity(keys.len());
    keys.iter()
        .copied()
        .filter(|key| seen.insert(*key))
        .collect()
}

impl HostWorld {
    /// Whether an object of this file is a bus stop or has places to wait at.
    fn waits_at(&mut self, root: &Path, file: &str) -> bool {
        self.scenery(root, file)
            .is_some_and(|d| d.is_bus_stop || d.passenger_cabin.is_some())
    }

    /// Publish the stops and waiting places of these tiles in the place of those there were,
    /// without touching collision/parking lists or the renderer.
    pub fn install_stop_lists(&mut self, keys: &[(i32, i32)]) -> StopCounts {
        self.stop_tiles.clear();
        self.add_stop_lists(keys)
    }

    /// Publish the stops and waiting places of these tiles beside those there are, whose
    /// tiles are not read again. The counts are the whole world's.
    ///
    /// This is a distinct batch operation so lazy tile reads and an LRU cache
    /// do not continually copy whole-world stop lists into WorldCell.
    pub fn add_stop_lists(&mut self, keys: &[(i32, i32)]) -> StopCounts {
        let root = self.data.snapshot().map.root.clone();
        let mut cabins: HashMap<PathBuf, Option<Arc<PassengerCabin>>> = HashMap::new();

        for key in unique_keys(keys) {
            let Some(tile) = self.load_tile(key) else {
                continue;
            };
            let (mut stops, mut waiting) = TileStops::default();
            // the tile's own objects, the ones hung on others (a stop on its shelter) and
            // the rows along the splines (a platform's waiting places), as the scene has them
            let mut placed: Vec<(i64, &str, &[String], Pose)> = Vec::new();
            let objects: HashMap<_, _> = tile
                .objects
                .iter()
                .chain(&tile.attach_objects)
                .map(|o| (o.id, o))
                .collect();
            let mut poses = HashMap::new();
            for o in tile.objects.iter().chain(&tile.attach_objects) {
                if o.file.trim().is_empty() || !self.waits_at(&root, &o.file) {
                    continue;
                }
                if let Some(pose) = self.scenery_pose(&root, key, &tile, &objects, &mut poses, o, 0)
                {
                    placed.push((o.id, &o.file, &o.extra, pose));
                }
            }
            let origin = DVec2::new(
                key.0 as f64 * omsi_map::tile_size(),
                key.1 as f64 * omsi_map::tile_size(),
            );
            for row in &tile.spline_attachments {
                let bounded = row.interval.is_finite()
                    && row.range.is_finite()
                    && !(row.interval > 0.0 && row.range / row.interval > 4096.0);
                if row.file.trim().is_empty() || !bounded || !self.waits_at(&root, &row.file) {
                    continue;
                }
                if row.repeater.is_none() && row_starts_before_its_spline(row, &tile.splines) {
                    continue;
                }
                placed.extend(
                    tile_row_objects(row, &tile.splines, origin, Some(&self.index))
                        .into_iter()
                        .map(|(_, o)| (row.id, row.file.as_str(), &row.strings[..], o.pose)),
                );
            }
            for (id, file, strings, pose) in placed {
                let Some(definition) = self.scenery(&root, file) else {
                    continue;
                };
                if !pose.pos.is_finite() || !pose.rot.is_finite() {
                    continue;
                }

                let cabin = definition.passenger_cabin.as_ref().and_then(|rel| {
                    let base = definition.path.parent().unwrap_or(Path::new(""));
                    let path = omsi_cfg::resolve_path(base, rel);
                    cabins
                        .entry(path.clone())
                        .or_insert_with(|| match PassengerCabin::load(&path) {
                            Ok(c) => Some(Arc::new(c)),
                            Err(e) => {
                                log::debug!("headless waiting cabin {}: {e}", path.display());
                                None
                            }
                        })
                        .as_deref()
                });
                let (stop, places) = placed_stops(id, strings, &definition, &pose, cabin);
                if let Some(stop) = stop {
                    stops.push(stop);
                }
                waiting.extend(places);
            }
            self.stop_tiles.insert(key, (stops, waiting));
        }
        let mut stops = Vec::new();
        let mut waiting = Vec::new();
        for tile in self.stop_tiles.values() {
            stops.extend(tile.0.iter().cloned());
            waiting.extend(tile.1.iter().cloned());
        }
        let mut counts = StopCounts {
            loaded_tiles: self.stop_tiles.len(),
            ..Default::default()
        };
        counts.bus_stops = stops.len();
        counts.waiting_places = waiting.len();
        self.data.update(|data| {
            let lists = Arc::make_mut(&mut data.lists);
            if lists.bus_stops != stops || lists.waiting_places != waiting {
                lists.bus_stops = stops;
                lists.waiting_places = waiting;
                lists.generation = lists.generation.wrapping_add(1);
            }
        });
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_vehicle::cabin::PassPos;

    #[test]
    fn stop_name_heading_and_rotated_waiting_place_match_scenery_placement() {
        let definition = SceneryObject {
            is_bus_stop: true,
            ..Default::default()
        };
        let cabin = PassengerCabin {
            pass_positions: vec![PassPos {
                pos: [1.0, 3.0, 0.5],
                rot: -15.0,
                height: 0.3,
                ..Default::default()
            }],
            ..Default::default()
        };
        let pose = Pose {
            pos: DVec3::new(100.0, 200.0, 15.0),
            rot: omsi_geometry::object_rotation(omsi_geometry::map_rotation([90.0, 0.0, 0.0])),
        };
        let strings = ["Central Station".to_string()];
        let (stop, waiting) = placed_stops(73, &strings, &definition, &pose, Some(&cabin));
        let (id, at, heading, name) = stop.unwrap();
        assert_eq!((id, at, name.as_str()), (73, pose.pos, "Central Station"));
        assert!((heading - 90.0).abs() < 1e-3);
        assert_eq!(waiting.len(), 1);
        assert_eq!((waiting[0].object, waiting[0].origin), (73, pose.pos));
        assert!((waiting[0].face - 75.0).abs() < 1e-3);
        assert_eq!(waiting[0].height, 0.3);
        // facing east, three metres ahead and one to the right
        let expected = pose.pos + DVec3::new(3.0, -1.0, 0.5);
        assert!((waiting[0].pos - expected).length() < 1e-4);
    }

    #[test]
    fn unmarked_object_does_not_create_a_phantom_stop() {
        let pose = Pose {
            pos: DVec3::ZERO,
            rot: glam::Mat4::IDENTITY,
        };
        let (stop, places) = placed_stops(1, &[], &SceneryObject::default(), &pose, None);
        assert!(stop.is_none());
        assert!(places.is_empty());
    }

    #[test]
    fn overlapping_streaming_rings_do_not_duplicate_stop_tiles() {
        let keys = [(1, 2), (0, 0), (1, 2), (-1, 3), (0, 0)];
        assert_eq!(unique_keys(&keys), vec![(1, 2), (0, 0), (-1, 3)]);
    }
}
