//! Every trip of a map replayed through the navigator, and its route held against the arrows
//! the map's author put up for the lines.

use super::destination_tests::{LAWS, frame};
use super::*;
use hashbrown::HashSet;
use omsi_sim::timetable_run::{ScheduleSim, TimetableWorld, trip_stations};
use omsi_sim::timetable_run::{bridge_gaps, joins};
use omsi_sim::traffic::LaneKey;
use omsi_sim::traffic::wrap_deg;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

struct Map {
    root: PathBuf,
    dir: PathBuf,
    ai: omsi_map::AiLists,
    tiles: Vec<(i32, i32)>,
    places: omsi_sim::world_data::ObjectPlaces,
}

impl TimetableWorld for Map {
    fn root(&self) -> &Path {
        &self.root
    }
    fn map_dir(&self) -> &Path {
        &self.dir
    }
    fn chrono_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn ailists(&self) -> &omsi_map::AiLists {
        &self.ai
    }
    fn raw_tiles(&self) -> Vec<(i32, i32)> {
        self.tiles.clone()
    }
    fn has_tile(&self, key: (i32, i32)) -> bool {
        self.tiles.contains(&key)
    }
    fn date(&self) -> i32 {
        20220615
    }
    fn object_positions(&self) -> &omsi_sim::world_data::ObjectPlaces {
        &self.places
    }
    fn stop_side(&self, _: i64) -> f32 {
        0.0
    }
}

struct Arrow {
    at: DVec3,
    heading: f64,
    /// -1 left, 0 straight on, 1 right
    turn: i32,
    text: String,
}

fn arrow_turn(file: &str) -> Option<i32> {
    let f = file.to_lowercase().replace('/', "\\");
    let (dir, name) = f.rsplit_once('\\')?;
    let name = name.trim().trim_end_matches(".sco");
    let folder = dir.rsplit('\\').next().unwrap_or("");
    let has = |w: &str| name.contains(w) || (name.contains("toutdroit") && folder.contains(w));
    if !(name.contains("arrow") || name.contains("pfeil")) || name.contains("surfmark") {
        None
    } else if has("gauche") || name.ends_with("_l") || has("links") {
        Some(-1)
    } else if has("droite") || name.ends_with("_r") || has("rechts") {
        Some(1)
    } else if has("droit") || name.ends_with("_dn") || has("geradeaus") {
        Some(0)
    } else {
        None
    }
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Which way the route goes at arrow `a`, lane `k` at `s` being beside it: as the arrow says if
/// it ever does in the 120 m after it, 9 if it does not come along the arrow's road at all.
fn way_past(net: &Network, lanes: &[usize], k: usize, s: f32, a: &Arrow) -> i32 {
    let turned = |ahead: f32| {
        let (mut k, mut s) = (k, s + ahead);
        while s < 0.0 && k > 0 {
            k -= 1;
            s += net.lanes[lanes[k]].length();
        }
        while k + 1 < lanes.len() && s > net.lanes[lanes[k]].length() {
            s -= net.lanes[lanes[k]].length();
            k += 1;
        }
        let l = &net.lanes[lanes[k]];
        wrap_deg(l.at(s.clamp(0.0, l.length())).1 - a.heading as f32)
    };
    if !(-4..=0).any(|m| turned(m as f32 * 10.0).abs() < 50.0) {
        return 9;
    }
    let after: Vec<f32> = (0..=12).map(|m| turned(m as f32 * 10.0)).collect();
    let straight = after[5..].iter().any(|d| d.abs() < 35.0);
    let turns = |way: f32| after.iter().any(|d| (35.0..160.0).contains(&(d * way)));
    let side = if turns(1.0) { 1 } else { -1 };
    match a.turn {
        0 if straight => 0,
        t if t != 0 && turns(t as f32) => t,
        0 => side,
        _ if straight => 0,
        _ => side,
    }
}

/// The bus turns off the line at the first junction from lane `from` on and then does what the
/// navigator says: how much of the line it leaves out (m), and whether it gets back at all.
fn detour(
    net: &std::sync::Arc<Network>,
    lanes: &[usize],
    stops: &[NavStop],
    from: usize,
) -> Option<(f64, bool)> {
    let street = |l: usize| net.lanes[l].kind == LaneKind::Street && !net.lanes[l].closed;
    let (k, wrong) = (from..lanes.len().saturating_sub(30)).find_map(|k| {
        let out = &net.lanes[lanes[k]].next;
        let wrong = out.iter().copied().find(|&n| {
            street(n) && !lanes.contains(&n) && net.lanes[n].next.iter().any(|&m| street(m))
        })?;
        Some((k, wrong))
    })?;
    let next = stops.iter().position(|st| {
        stop_on_route(net, lanes, k, st.position, |_, _| true).is_some()
            && !stop_on_route(net, &lanes[..k], 0, st.position, |_, _| true).is_some()
    })?;
    let mut n = Navigator::new(true, 0.85, "bottom-left", &LAWS);
    n.global = Some(net.clone());
    n.set_route("trip", lanes.to_vec(), true, 1);
    (n.route.joined, n.route.progress, n.route.on_route) = (true, k, true);
    let (mut at, mut driven, mut off) = (wrong, 0.0, 0.0);
    while driven < 8000.0 {
        let lane = &net.lanes[at];
        let steps = (lane.length() / 5.0).ceil().max(1.0) as usize;
        for i in 0..steps {
            let (p, h) = lane.at(lane.length() * i as f32 / steps as f32);
            let mut f = frame(p);
            (f.heading, f.dt) = (h as f64, lane.length() / steps as f32 / 8.0);
            f.stops = stops[next..].to_vec();
            n.follow(&f);
        }
        driven += lane.length() as f64;
        off += lane.length() as f64;
        if off > 30.0 {
            if let Some(j) = (k + 1..lanes.len()).find(|&j| lanes[j] == at) {
                let skipped = lanes[k + 1..j]
                    .iter()
                    .map(|&l| net.lanes[l].length() as f64);
                return Some((skipped.sum(), true));
            }
        }
        let r = &n.route;
        let led = (r.lanes.iter().skip(r.progress).position(|&l| l == at))
            .and_then(|i| r.lanes.get(r.progress + i + 1).copied())
            // (led into the lane beside)
            .or_else(|| {
                let l = &net.lanes[at];
                (r.lanes.get(r.progress).copied())
                    .filter(|x| l.left == Some(*x) || l.right == Some(*x))
                    .and_then(|_| r.lanes.get(r.progress + 1).copied())
            })
            .filter(|_| r.on_route)
            .or_else(|| {
                // (the end of the road: wait there, and turn round where the navigator says so)
                if lane.next.iter().any(|&m| street(m)) {
                    return None;
                }
                let mut f = frame(lane.end());
                (f.heading, f.dt) = (lane.at(lane.length()).1 as f64, 3.0);
                f.stops = stops[next..].to_vec();
                (0..2).for_each(|_| n.follow(&f));
                let first = *n.route.lanes.first()?;
                let (_, d) = net.lanes[first].nearest_point(f.bus)?;
                (d < 14.0 && first != at).then_some(first)
            });
        let r = &n.route;
        at = match led.or_else(|| lane.next.iter().copied().find(|&m| street(m))) {
            Some(l) => l,
            None => {
                let p = lane.end();
                println!(
                    "  dead end at ({:.0}, {:.0}) after {driven:.0} m, on route {}, way {} of {}",
                    p.x, p.y, r.on_route, r.progress, r.way
                );
                return Some((0.0, false));
            }
        };
    }
    println!(
        "  never back: on route {}, way {} of {}",
        n.route.on_route, n.route.progress, n.route.way
    );
    Some((0.0, false))
}

fn arrows(files: &[(i32, i32, PathBuf)]) -> Vec<Arrow> {
    let mut arrows = Vec::new();
    for (x, y, p) in files {
        let Ok(tile) = omsi_map::Tile::load(p) else {
            continue;
        };
        let size = omsi_map::tile_size();
        for o in &tile.objects {
            if let Some(turn) = arrow_turn(&o.file) {
                arrows.push(Arrow {
                    at: DVec3::new(
                        *x as f64 * size + o.pos[0],
                        *y as f64 * size + o.pos[1],
                        0.0,
                    ),
                    heading: o.rot[0],
                    turn,
                    text: o.extra.join("@"),
                });
            }
        }
    }
    arrows
}

fn audit(root: &Path, dir: &Path) {
    let global = omsi_map::global::GlobalCfg::load(&dir.join("global.cfg")).unwrap();
    omsi_map::configure_grid(&global);
    let files: Vec<(i32, i32, PathBuf)> = global
        .tiles
        .iter()
        .map(|t| (t.x, t.y, omsi_cfg::resolve_path(dir, &t.file)))
        .filter(|t| t.2.is_file())
        .collect();
    let arrows = arrows(&files);
    let m = omsi_scene::navigation_map_of(root, &files, &[]);
    let mut net = Network {
        lanes: m.lanes,
        left_hand: global.left_hand_traffic,
        ..Default::default()
    };
    net.link(1.5);
    let map = Map {
        root: root.to_path_buf(),
        dir: dir.to_path_buf(),
        ai: omsi_map::AiLists::default(),
        tiles: global.raw_tiles.clone(),
        places: Default::default(),
    };
    let sim = ScheduleSim::new(root, &map, &omsi_sim::SimClock::default());
    let net = std::sync::Arc::new(net);
    let (mut trips, mut empty, mut stops_all, mut stops_lost, mut broken, mut gap_trips) =
        (0, 0, 0, 0, 0, 0);
    let (mut reroutes, mut reroute_trips, mut lost_driving, mut off_time, mut drive_time) =
        (0u64, 0, 0, 0.0f64, 0.0f64);
    let order = &global.raw_tiles;
    let (mut route_m, mut missing_m, mut added_m) = (0.0f64, 0.0f64, 0.0f64);
    let (mut detours, mut detour_lost, mut detour_skipped) = (0, 0, 0.0f64);
    let (mut slowest, mut all_took, mut routes) = (0.0f64, 0.0f64, 0);
    let mut seen = HashSet::new();
    let mut table: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    let mut wrong_arrows: BTreeMap<String, usize> = BTreeMap::new();
    for trip in &sim.data.trips {
        let stations = trip_stations(trip);
        let places: Vec<(i64, DVec3)> = stations
            .iter()
            .filter_map(|id| m.places.get(id).map(|p| (*id, *p)))
            .collect();
        if stations.len() < 2 {
            continue;
        }
        let clock = std::time::Instant::now();
        let lanes = sim.trip_route_in(&net, &trip.name);
        let took = clock.elapsed().as_secs_f64() * 1000.0;
        (slowest, all_took, routes) = (slowest.max(took), all_took + took, routes + 1);
        if !seen.insert((lanes.clone(), stations.clone())) {
            continue;
        }
        if lanes.is_empty() {
            empty += 1;
            println!("  no route: {}", trip.name);
            continue;
        }
        if net.lanes[lanes[0]].kind != LaneKind::Street {
            continue;
        }
        trips += 1;
        let holes: Vec<(usize, f64)> = lanes
            .windows(2)
            .enumerate()
            .filter(|(_, w)| !joins(&net, w[0], w[1]))
            .map(|(k, w)| {
                let gap = net.lanes[w[1]].start() - net.lanes[w[0]].end();
                (k, gap.truncate().length())
            })
            .collect();
        broken += holes.len();
        gap_trips += (!holes.is_empty()) as usize;
        if !holes.is_empty() {
            for (k, g) in &holes {
                let (a, b) = (&net.lanes[lanes[*k]], &net.lanes[lanes[k + 1]]);
                let way = bridge_gaps(&net, &[lanes[*k], lanes[k + 1]]).0.len() - 2;
                println!(
                    "  broken: {}: {g:.0} m, {way} lanes between, {:?} rev {} ({:.0}, {:.0}) h {:.0} next {} -> {:?} rev {} ({:.0}, {:.0}) h {:.0}, its end {:.0} m off",
                    trip.name,
                    a.key,
                    a.reversed,
                    a.end().x,
                    a.end().y,
                    a.end_heading(),
                    a.next.len(),
                    b.key,
                    b.reversed,
                    b.start().x,
                    b.start().y,
                    b.start_heading(),
                    (b.end() - a.end()).truncate().length(),
                );
            }
        }
        // the pieces of road the map itself lists for the trip, its track or its station links
        let key = |v: &[f64]| {
            Some(LaneKey {
                tile: *order.get(v[2] as usize)?,
                id: v[0] as i64,
                path: v[1] as u16,
            })
        };
        let known: HashSet<LaneKey> = match sim.data.track_of(trip) {
            Some(t) => (t.entries.iter().filter(|e| e.values.len() >= 5))
                .filter_map(|e| key(&e.values))
                .collect(),
            None => (stations.windows(2))
                .filter_map(|w| {
                    let mut links = sim.data.stn_links.iter();
                    links.find(|l| l.from_id == w[0] && l.to_id == w[1])
                })
                .flat_map(|l| l.entries.iter().filter_map(|e| key(&e.values)))
                .collect(),
        };
        let on_route: HashSet<LaneKey> = lanes.iter().filter_map(|&l| net.lanes[l].key).collect();
        let long = |l: usize| net.lanes[l].length() as f64;
        let mut left: Vec<(f64, usize)> = known
            .iter()
            .filter(|k| !on_route.contains(*k))
            .filter_map(|k| net.by_key.get(k)?.first().map(|&l| (long(l), l)))
            .collect();
        left.sort_by(|a, b| b.0.total_cmp(&a.0));
        let added = lanes
            .iter()
            .filter(|&&l| net.lanes[l].key.is_none_or(|k| !known.contains(&k)));
        let added: f64 = added.map(|&l| long(l)).sum();
        let missing: f64 = left.iter().map(|l| l.0).sum();
        route_m += lanes.iter().map(|&l| long(l)).sum::<f64>();
        missing_m += missing;
        added_m += added;
        if missing.max(added) > 25.0 {
            let at = left.first().map(|l| net.lanes[l.1].start());
            println!(
                "  not as listed: {}: {missing:.0} m left out, {added:.0} m added, most at {at:.0?}",
                trip.name
            );
        }
        let (mut from, mut served) = (0, Vec::new());
        for (id, p) in &places {
            stops_all += 1;
            match stop_on_route(&net, &lanes, from, *p, |_, _| true) {
                Some((k, s)) => {
                    from = k;
                    served.push((*id, *p, k, s));
                }
                None => {
                    stops_lost += 1;
                    println!(
                        "  stop lost: {}: {id} at ({:.0}, {:.0})",
                        trip.name, p.x, p.y
                    );
                }
            }
        }
        for a in &arrows {
            let text = words(&a.text);
            let line = words(&trip.line);
            let end = words(&trip.terminus);
            let named = |w: &[String]| !w.is_empty() && text.windows(w.len()).any(|t| t == w);
            if !named(&line) || (!end.is_empty() && !named(&end)) {
                continue;
            }
            let goes: Vec<(f64, i32)> = (lanes.iter().enumerate())
                .filter_map(|(k, &l)| {
                    let (s, _) = net.lanes[l].nearest_point(a.at)?;
                    let d = (net.lanes[l].at(s).0 - a.at).truncate().length();
                    (d < 200.0).then(|| (d, way_past(&net, &lanes, k, s, a)))
                })
                .collect();
            let passed = |g: &&(f64, i32)| g.0 < 15.0 && g.1 != 9;
            let goes = (goes.iter().filter(passed).map(|g| g.1))
                .min_by_key(|g| (g - a.turn).abs())
                .unwrap_or(9);
            *table.entry((a.turn, goes)).or_default() += 1;
            if goes != a.turn {
                *wrong_arrows
                    .entry(format!(
                        "says {} route goes {goes}: line {} to {} ({:.0}, {:.0}) '{}'",
                        a.turn, trip.line, trip.terminus, a.at.x, a.at.y, a.text
                    ))
                    .or_default() += 1;
            }
        }
        // the trip driven as its roads run: across a hole the way the network has
        let way = bridge_gaps(&net, &lanes).0;
        let mut n = Navigator::new(true, 0.85, "bottom-left", &LAWS);
        n.global = Some(net.clone());
        n.set_route(&trip.name, lanes.clone(), true, 1);
        let all: Vec<NavStop> = places
            .iter()
            .map(|(id, p)| NavStop {
                object_id: *id,
                position: *p,
                name: String::new(),
                arrival: 0.0,
                closed: None,
            })
            .collect();
        let (mut next, mut before, mut at) = (0, n.route.path_version, None::<DVec3>);
        let (mut mine, mut at_stop) = (0, false);
        for &l in &way {
            let lane = &net.lanes[l];
            let steps = (lane.length() / 5.0).ceil().max(1.0) as usize;
            for i in 0..steps {
                let (p, h) = lane.at(lane.length() * i as f32 / steps as f32);
                let moved = at.map_or(0.0, |a| (p - a).truncate().length());
                at = Some(p);
                if let Some(st) = all.get(next) {
                    let d = (st.position - p).truncate().length();
                    at_stop |= d < omsi_sim::timetable_run::AT_STOP;
                    if at_stop && d > omsi_sim::timetable_run::LEFT_STOP {
                        next += 1;
                        at_stop = false;
                    }
                }
                let mut f = frame(p);
                f.heading = h as f64;
                f.dt = ((moved / 8.0) as f32).clamp(0.05, 1.0) + if at_stop { 3.0 } else { 0.0 };
                f.stops = all[next.min(all.len())..].to_vec();
                let was = (
                    n.route.progress,
                    n.route.lanes.len(),
                    n.route.off_for,
                    n.route.on_route,
                );
                n.follow(&f);
                drive_time += f.dt as f64;
                if !n.route.on_route {
                    off_time += f.dt as f64;
                }
                let seen_by_player = n.route.note == 4.0;
                if n.route.path_version != before && !seen_by_player {
                    before = n.route.path_version;
                }
                if n.route.path_version != before {
                    before = n.route.path_version;
                    mine += 1;
                    println!(
                        "  recalculated: {:.0} m from the stop after {:.1} s, {} at ({:.0}, {:.0}) h {h:.0} driven lane {l} (route lanes {:?}), was {was:?}, now {} lanes, next stop {next} on route lane {:?}",
                        all.get(next)
                            .map_or(0.0, |st| (st.position - p).truncate().length()),
                        f.dt,
                        trip.name,
                        p.x,
                        p.y,
                        lanes
                            .iter()
                            .enumerate()
                            .filter(|x| *x.1 == l)
                            .map(|x| x.0)
                            .collect::<Vec<_>>(),
                        n.route.lanes.len(),
                        all.get(next)
                            .and_then(|st| stop_on_route(&net, &lanes, 0, st.position, |_, _| true))
                            .map(|x| x.0),
                    );
                    let mut from = n.route.progress;
                    for st in &all[next.min(all.len())..] {
                        match stop_on_route(&net, &n.route.lanes, from, st.position, |_, _| true) {
                            Some((k, _)) => from = k,
                            None => lost_driving += 1,
                        }
                    }
                }
            }
        }
        for third in 1..3 {
            if let Some((skipped, back)) = detour(&net, &lanes, &all, lanes.len() * third / 3) {
                detours += 1;
                detour_skipped += skipped;
                detour_lost += !back as usize;
                if (!back || skipped > 1500.0) {
                    println!(
                        "  detour: {} at {third}/3: {skipped:.0} m of the line left out, back {back}",
                        trip.name
                    );
                }
            }
        }
        reroutes += mine;
        reroute_trips += (mine > 0) as usize;
    }
    println!(
        "{}: {trips} trips, {empty} without a route, {gap_trips} broken ({broken} holes); stops {stops_lost} of {stops_all} off the route; of {:.0} km of route {missing_m:.0} m left out and {added_m:.0} m added; driven: {reroutes} recalculations in {reroute_trips} trips, {lost_driving} stops dropped by them, off route {:.2} % of the time; {detours} wrong turns: {detour_lost} not led back, {:.0} m of the line left out each; {} arrows, (says, goes): {table:?}",
        dir.file_name().unwrap().to_string_lossy(),
        route_m / 1000.0,
        100.0 * off_time / drive_time.max(1.0),
        detour_skipped / (detours as f64).max(1.0),
        arrows.len(),
    );
    println!("  slowest route: {slowest:.1} ms, all {routes}: {all_took:.0} ms");
    for (w, n) in wrong_arrows {
        println!("  arrow {w} x{n}");
    }
}

/// `OMSI_TEST_MAPS=a,b` (folder names) picks maps; every map else.
#[test]
#[ignore = "needs OMSI 2 (OMSI_ROOT)"]
fn the_route_of_every_trip_follows_the_line() {
    let root = PathBuf::from(std::env::var("OMSI_ROOT").unwrap());
    let only = std::env::var("OMSI_TEST_MAPS").ok();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join("maps"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("global.cfg").is_file())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().to_string();
            only.as_ref().is_none_or(|o| o.split(',').any(|x| x == n))
        })
        .collect();
    dirs.sort();
    for d in dirs {
        audit(&root, &d);
    }
}
