//! A trip's route as the launcher's map picture draws it: the map's own road pieces, from
//! the trip's track (`.ttr`) or else the station links between its stops.

use super::*;
use std::sync::{Arc, Mutex, OnceLock};

/// The route of trip `trip` of the map `map` on `date`: its road pieces and its stops.
/// The trip's own track (`.ttr`) when it names one - trains, ferries, and the type-1 trips
/// of mod maps - else the station links between its stops, as the game walks them.
pub fn trip_path(map: &str, date: &str, trip: &str) -> Result<TripPath> {
    let map_dir = resolve_content(map)?
        .parent()
        .map(|p| p.to_path_buf())
        .context("map folder")?;
    trip_path_in(&map_dir, date, trip)
}

/// A map's timetable on one day and its tiles in the order the timetable counts them.
struct DayTrips {
    data: omsi_timetable::TimetableData,
    tiles: Vec<(i32, i32)>,
}

type Day = Arc<OnceLock<Arc<DayTrips>>>;
type DayKey = (PathBuf, Vec<PathBuf>, u64, u64);

static LAST: Mutex<Option<(DayKey, Day)>> = Mutex::new(None);

fn day_key(map_dir: &Path, chrono: &[PathBuf]) -> DayKey {
    let mut dirs = vec![
        omsi_cfg::resolve_path(map_dir, "TTData"),
        omsi_cfg::resolve_path(map_dir, "transport"),
    ];
    let mut files = vec![map_dir.join("global.cfg")];
    for c in chrono {
        dirs.push(omsi_cfg::resolve_path(c, "TTData"));
        files.push(omsi_cfg::resolve_path(c, "Chrono.cfg"));
    }
    (
        map_dir.to_path_buf(),
        chrono.to_vec(),
        index::folder_stamp(&dirs),
        index::files_stamp(&files),
    )
}

impl DayTrips {
    /// Read once and kept until the map, its day's chrono folders or their files change: the
    /// launcher asks for a route at every click.
    fn load(map_dir: &Path, date: &str) -> Result<Arc<DayTrips>> {
        let date = if date.trim().is_empty() {
            DEFAULT_DATE
        } else {
            date.trim()
        };
        let code = omsi_map::date_code(date).with_context(|| {
            i18n::trf("'{date}' is not a date (YYYY-MM-DD)", &[("date", &date)])
        })?;
        let chrono = omsi_map::active_chrono_dirs(map_dir, code);
        let read = {
            let key = day_key(map_dir, &chrono);
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            match last.as_ref().filter(|(k, _)| *k == key) {
                Some((_, read)) => read.clone(),
                None => last.insert((key, Day::default())).1.clone(),
            }
        };
        // (outside the lock: another map's reading does not wait for this one)
        let day = read.get_or_init(|| {
            let off = omsi_map::chrono_deactivated_lines(&chrono);
            Arc::new(DayTrips {
                data: omsi_timetable::TimetableData::load_with_chrono(map_dir, &chrono, &off),
                // the tile of a path step is the index of its entry in `[map]`, as the game reads it
                tiles: omsi_map::GlobalCfg::load(&map_dir.join("global.cfg"))
                    .map(|g| g.raw_tiles)
                    .unwrap_or_default(),
            })
        });
        Ok(day.clone())
    }

    fn path(&self, t: &omsi_timetable::Trip) -> TripPath {
        // a type-1 trip's stations are its own `[station]` records (all of Novi Sad)
        let stops: Vec<i64> = if t.stations.is_empty() {
            t.stations_legacy
                .iter()
                .filter_map(|r| r.first()?.trim().parse::<i64>().ok())
                .collect()
        } else {
            t.stations.clone()
        };
        let at = |tile_index: f64| self.tiles.get(tile_index as usize).copied();
        let route = match self.data.track_of(t) {
            Some(track) => track
                .entries
                .iter()
                .filter(|e| e.values.len() >= 5)
                .filter_map(|e| {
                    let tile = at(e.values[2])?;
                    Some(RoadPiece {
                        tile_x: tile.0,
                        tile_y: tile.1,
                        spline: e.values[0] as i64,
                        path: e.values[1] as u16,
                    })
                })
                .collect(),
            None => link_route(&self.data, &stops, &at),
        };
        TripPath { route, stops }
    }
}

/// The road pieces the station links of the map in `map_dir` drive between `stops`.
pub(super) fn chain(map_dir: &Path, date: &str, stops: &[i64]) -> Result<TripPath> {
    let day = DayTrips::load(map_dir, date)?;
    let at = |tile_index: f64| day.tiles.get(tile_index as usize).copied();
    Ok(TripPath {
        route: link_route(&day.data, stops, &at),
        stops: stops.to_vec(),
    })
}

/// [`trip_path`] of the map in `map_dir` (tests hand it a map of their own).
fn trip_path_in(map_dir: &Path, date: &str, trip: &str) -> Result<TripPath> {
    let day = DayTrips::load(map_dir, date)?;
    let found = day.data.trips.iter().find(|x| x.is_named(trip.trim()));
    Ok(found.map(|t| day.path(t)).unwrap_or_default())
}

/// Every route of the map in `map_dir` on `date`, with the names of the trips that drive it.
pub fn network_routes(map_dir: &Path, date: &str) -> Result<Vec<(Vec<String>, Vec<RoadPiece>)>> {
    let day = DayTrips::load(map_dir, date)?;
    let mut by_route: HashMap<Vec<RoadPiece>, usize> = HashMap::new();
    let mut out: Vec<(Vec<String>, Vec<RoadPiece>)> = Vec::new();
    for t in &day.data.trips {
        let route = day.path(t).route;
        if route.is_empty() {
            continue;
        }
        let i = *by_route.entry(route.clone()).or_insert_with(|| {
            out.push((Vec::new(), route));
            out.len() - 1
        });
        out[i].0.push(t.name.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small map of its own for `trip_path_in`: tiles (0, 0) and (3, 4), trip `T` from stop
    /// 101 to 102, the station link between them over splines 7 and 8 of tile (3, 4), and `ttr`
    /// as the track `T.ttr`, which the trip names.
    fn write_trip_map(map: &Path, ttr: &str) {
        let tt = map.join("TTData");
        std::fs::create_dir_all(&tt).unwrap();
        std::fs::write(
            map.join("global.cfg"),
            "[map]\n0\n0\ntile_0_0.map\n\n[map]\n3\n4\ntile_3_4.map\n",
        )
        .unwrap();
        std::fs::write(
            tt.join("T.ttp"),
            "[trip]\nT\nEnd\nL1\n\n[station_typ2]\n101\n\n[station_typ2]\n102\n",
        )
        .unwrap();
        std::fs::write(
            tt.join("StnLinks.cfg"),
            "[StnLink]\n80.0\n101\n102\n0\n0\n0\n0\n0\n0\n\n\
             [StnLink_entry]\n7\n0\n1\n40.0\n0\n0\n0\n\n\
             [StnLink_entry]\n8\n0\n1\n40.0\n0\n0\n0\n",
        )
        .unwrap();
        std::fs::write(tt.join("T.ttr"), ttr).unwrap();
    }

    /// A track file without any entry is no route: the trip goes by its station links, as the
    /// game drives it.
    #[test]
    fn an_empty_track_falls_back_to_the_station_links() {
        let map = std::env::temp_dir().join(format!("openomsi-empty-ttr-{}", std::process::id()));
        write_trip_map(&map, "");
        let path = trip_path_in(&map, "", "T").unwrap();
        std::fs::remove_dir_all(&map).unwrap();
        assert_eq!(path.stops, vec![101, 102]);
        let piece = |spline| RoadPiece {
            tile_x: 3,
            tile_y: 4,
            spline,
            path: 0,
        };
        assert_eq!(path.route, vec![piece(7), piece(8)]);
    }

    /// The track a trip names is its route, not the station links.
    #[test]
    fn a_track_with_entries_is_the_route() {
        let map = std::env::temp_dir().join(format!("openomsi-full-ttr-{}", std::process::id()));
        write_trip_map(&map, "[track_entry]\n42\n1\n0\n0\n55.0\n0\n");
        let path = trip_path_in(&map, "", "T").unwrap();
        std::fs::remove_dir_all(&map).unwrap();
        assert_eq!(
            path.route,
            vec![RoadPiece {
                tile_x: 0,
                tile_y: 0,
                spline: 42,
                path: 1,
            }]
        );
    }

    /// A timetable changed on disk is read again.
    #[test]
    fn an_edited_timetable_is_read_again() {
        let map = std::env::temp_dir().join(format!("openomsi-day-{}", std::process::id()));
        write_trip_map(&map, "");
        assert_eq!(trip_path_in(&map, "", "T").unwrap().route.len(), 2);
        assert_eq!(trip_path_in(&map, "", "T").unwrap().route.len(), 2);
        write_trip_map(&map, "[track_entry]\n42\n1\n0\n0\n55.0\n0\n");
        let path = trip_path_in(&map, "", "T").unwrap();
        std::fs::remove_dir_all(&map).unwrap();
        assert_eq!(path.route.len(), 1);
    }

    /// Trips over the same roads are one route of the network, and a trip without one is left out.
    #[test]
    fn the_network_holds_each_route_once() {
        let map = std::env::temp_dir().join(format!("openomsi-network-{}", std::process::id()));
        write_trip_map(&map, "");
        let tt = map.join("TTData");
        let trip = std::fs::read_to_string(tt.join("T.ttp")).unwrap();
        std::fs::write(tt.join("U.ttp"), trip.replace("[trip]\nT", "[trip]\nU")).unwrap();
        std::fs::write(tt.join("V.ttp"), "[trip]\nV\nEnd\nL1\n").unwrap();
        let routes = network_routes(&map, "").unwrap();
        std::fs::remove_dir_all(&map).unwrap();
        assert_eq!(routes.len(), 1);
        let mut names = routes[0].0.clone();
        names.sort();
        assert_eq!(names, ["T", "U"]);
        assert_eq!(routes[0].1.len(), 2);
    }
}
