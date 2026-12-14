//! The lines panel's lines from the map's own timetable, for a map whose package has no
//! `lines.lin` or that has no package at all (#3005): each line of the timetable with its two
//! busiest directions, their stops where the map has them, the way drawn from stop to stop.

use glam::DVec3;
use omsi_map::package::{LineInfo, MODAL_BUS, Package, RouteInfo};
use omsi_sim::timetable_run::{TripTimes, trip_stations};
use omsi_timetable::TimetableData;
use std::collections::HashMap;
use std::path::Path;

/// The package that carries only these lines (`Package::lines_only`), or `None` when the
/// timetable has none with stops on the map.
pub(crate) fn timetable_package(
    map_dir: &Path,
    places: impl Fn(i64) -> Option<DVec3>,
) -> Option<Package> {
    let lines = timetable_lines(map_dir, &places);
    log::info!(
        "lines panel: {} lines from the map's timetable",
        lines.len()
    );
    (!lines.is_empty()).then(|| Package::lines_only(map_dir, lines))
}

fn timetable_lines(map_dir: &Path, places: &impl Fn(i64) -> Option<DVec3>) -> Vec<LineInfo> {
    let data = TimetableData::load_with_chrono(map_dir, &[], &[]);
    let mut links = HashMap::new();
    for l in &data.stn_links {
        links.entry((l.from_id, l.to_id)).or_insert(l.length);
    }
    let link = |a: i64, b: i64| links.get(&(a, b)).copied();
    let stations: Vec<Vec<i64>> = data.trips.iter().map(trip_stations).collect();
    // a line's number as the timetable writes it, and by terminus: how many trips, and the
    // one with the most stations
    let mut by_line: HashMap<String, (String, HashMap<String, (usize, usize)>)> = HashMap::new();
    for line in &data.lines {
        for tt in line.tours.iter().flat_map(|t| &t.trips) {
            let Some(ti) = data.trips.iter().position(|x| x.is_named(&tt.trip)) else {
                continue;
            };
            let trip = &data.trips[ti];
            let number = Some(trip.line.trim()).filter(|n| !n.is_empty());
            let number = number.unwrap_or(line.name.trim());
            if number.is_empty() {
                continue;
            }
            let entry = by_line
                .entry(number.to_lowercase())
                .or_insert_with(|| (number.to_string(), HashMap::new()));
            let dir = entry
                .1
                .entry(trip.terminus.trim().to_string())
                .or_insert((0, ti));
            dir.0 += 1;
            if stations[ti].len() > stations[dir.1].len() {
                dir.1 = ti;
            }
        }
    }
    let name_of = |id: i64| {
        let stop = data.bus_stops.iter().find(|b| b.object_id == id);
        stop.map(|b| b.name.trim().to_string()).unwrap_or_default()
    };
    let mut out: Vec<LineInfo> = Vec::new();
    for (_, (number, dirs)) in by_line {
        let mut dirs: Vec<(String, (usize, usize))> = dirs.into_iter().collect();
        dirs.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
        let routes: Vec<RouteInfo> = dirs
            .iter()
            .take(2)
            .filter_map(|(to, (_, ti))| {
                let trip = &data.trips[*ti];
                let ids = &stations[*ti];
                let pts: Vec<(f64, f64)> = (ids.iter().filter_map(|&id| places(id)))
                    .map(|p| (p.x, p.y))
                    .collect();
                if pts.len() < 2 {
                    return None;
                }
                let km = pts
                    .windows(2)
                    .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
                    .sum::<f64>();
                let times = TripTimes::new(ids, trip.profiles.first(), &link);
                let from = ids.first().map(|&id| name_of(id)).unwrap_or_default();
                Some(RouteInfo {
                    km: (km / 1000.0) as f32,
                    stops_n: ids.len() as u32,
                    minutes: times
                        .stations
                        .last()
                        .map_or(0, |s| (s.0 / 60.0).round() as u32),
                    circular: ids.len() > 2 && ids.first() == ids.last(),
                    itinerary: format!("{from} – {to}"),
                    stops: pts.clone(),
                    pts,
                    ..Default::default()
                })
            })
            .collect();
        if let Some(first) = routes.first() {
            out.push(LineInfo {
                name: first.itinerary.clone(),
                number,
                group: 0,
                modal: MODAL_BUS,
                from: 0,
                to: 0,
                routes,
            });
        }
    }
    // in the order of their numbers: 2 before 10, then the letters
    out.sort_by(|a, b| {
        let n = |s: &str| {
            s.trim_start_matches(|c: char| !c.is_ascii_digit())
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|d| d.parse::<u32>().ok())
                .unwrap_or(u32::MAX)
        };
        n(&a.number)
            .cmp(&n(&b.number))
            .then_with(|| a.number.cmp(&b.number))
    });
    out
}
