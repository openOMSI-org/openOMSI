//! A trip's route as the launcher's map picture draws it: the map's own road pieces, from
//! the trip's track (`.ttr`) or else the station links between its stops.

use super::*;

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

/// [`trip_path`] of the map in `map_dir` (tests hand it a map of their own).
fn trip_path_in(map_dir: &Path, date: &str, trip: &str) -> Result<TripPath> {
    let date = if date.trim().is_empty() {
        DEFAULT_DATE
    } else {
        date.trim()
    };
    let code = omsi_map::date_code(date)
        .with_context(|| i18n::trf("'{date}' is not a date (YYYY-MM-DD)", &[("date", &date)]))?;
    let chrono = omsi_map::active_chrono_dirs(map_dir, code);
    let off = omsi_map::chrono_deactivated_lines(&chrono);
    let data = omsi_timetable::TimetableData::load_with_chrono(map_dir, &chrono, &off);
    let mut out = TripPath::default();
    let Some(t) = data.trips.iter().find(|x| x.is_named(trip.trim())) else {
        return Ok(out);
    };
    // a type-1 trip's stations are its own `[station]` records (all of Novi Sad)
    out.stops = if t.stations.is_empty() {
        t.stations_legacy
            .iter()
            .filter_map(|r| r.first()?.trim().parse::<i64>().ok())
            .collect()
    } else {
        t.stations.clone()
    };
    // the tile of a path step is the index of its entry in `[map]`, as the game reads it
    let tiles = omsi_map::GlobalCfg::load(&map_dir.join("global.cfg"))
        .map(|g| g.raw_tiles)
        .unwrap_or_default();
    let at = |tile_index: f64| tiles.get(tile_index as usize).copied();
    let track_name = if t.display_name.trim().is_empty() {
        t.name.trim()
    } else {
        t.display_name.trim()
    };
    if let Some(track) = data.tracks.iter().find(|x| {
        !x.entries.is_empty() &&        // a .ttr file without any entry is ignored.
        x.path
            .file_stem()
            .map(|s| s.to_string_lossy().eq_ignore_ascii_case(track_name))
            .unwrap_or(false)
    }) {
        for e in &track.entries {
            if e.values.len() < 5 {
                continue;
            }
            if let Some(tile) = at(e.values[2]) {
                out.route.push(RoadPiece {
                    tile_x: tile.0,
                    tile_y: tile.1,
                    spline: e.values[0] as i64,
                    path: e.values[1] as u16,
                });
            }
        }
        return Ok(out);
    }
    out.route = link_route(&data, &out.stops, &at);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small map of its own for `trip_path_in`: tiles (0, 0) and (3, 4), trip `T` from stop
    /// 101 to 102, the station link between them over splines 7 and 8 of tile (3, 4), and `ttr`
    /// as the trip's track `T.ttr`.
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
            "[trip]\n\nEnd\nL1\n\n[station_typ2]\n101\n\n[station_typ2]\n102\n",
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

    /// A track with entries is the trip's route, not its station links.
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
}
