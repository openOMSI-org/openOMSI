//! Where the bus starts on a duty. As in OMSI 2 the bus stands at one of the map's entry
//! points (the parking places its author laid out: depots, termini, lay-bys); the launcher's
//! "Automatic" (`--auto-entry`) picks the one with the shortest way by road to the first
//! stop of the trip the duty starts with. (Putting the bus onto the trip's route in front of
//! the stop instead left it in the middle of a junction on line 31 at Maulbeerallee.)
//! A first stop no entry point leads to - Spandau's line 13 enters the map 6 m before
//! Zitadellenweg, at the end of the road - is left out: the duty starts at the next one.

use super::*;

/// The world `place_on_duty` opened, for `open_world` to go on with: map file, date and the
/// world with its map index and navigation map already made (it was opened twice at every
/// duty start, a second or more on a big map). It travels in the session's arguments
/// (`Args::preopened`, shared by their clones: the map is opened on a thread of its own),
/// so a world one session did not use is not found by the next one in the same process.
#[derive(Clone, Default)]
pub(crate) struct Preopened(Arc<parking_lot::Mutex<Option<(PathBuf, i32, World)>>>);

impl std::fmt::Debug for Preopened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.lock().is_some() {
            "Preopened(world)"
        } else {
            "Preopened(none)"
        })
    }
}

impl Preopened {
    /// The world opened for the duty start, if it is the one wanted now.
    pub(crate) fn take(&self, map: &Path, date: i32) -> Option<World> {
        let mut p = self.0.lock();
        match p.take() {
            Some((m, d, w)) if m == map && d == date => Some(w),
            _ => None,
        }
    }
}

/// With a duty (`--schedule --line`): the trip it starts with and the stop of it (`args.
/// duty_trip`, `args.duty_first_stop`), and with `--auto-entry` the entry point nearest to
/// that stop by road (`args.entry`).
pub(crate) fn place_on_duty(args: &mut Args) {
    let Some(line) = args.line.clone() else {
        return;
    };
    if !args.schedule
        || args.bus.is_none()
        || args.spawn.is_some()
        || args.is_resuming() && !args.same_bus
    {
        return;
    }
    let t0 = Instant::now();
    let clock = start_clock(args);
    let map_cfg = omsi_cfg::resolve_path(&args.root, &args.map);
    let world = match World::open(&args.root, &map_cfg, clock.date_code()) {
        Ok(w) => w,
        Err(e) => {
            log::warn!("duty start: {e:#}");
            return;
        }
    };
    world.index();
    // whatever this finds, the world goes on to the game when the function ends
    struct Keep(Preopened, Option<(PathBuf, i32, World)>);
    impl Drop for Keep {
        fn drop(&mut self) {
            *self.0.0.lock() = self.1.take();
        }
    }
    let keep = Keep(
        args.preopened.clone(),
        Some((map_cfg, clock.date_code(), world)),
    );
    let world = &keep.1.as_ref().unwrap().2;
    let mut sch = schedule::Schedule::new(&args.root, world, &clock);
    let now = parse_time(&args.time);
    let Ok(mut duty) = sch.player_duty(
        world,
        &line,
        args.tour.as_deref().unwrap_or(""),
        now,
        args.trip.as_deref(),
        args.whole_tour,
    ) else {
        return;
    };
    let map = world.navigation_map();
    duty.learn_places(&map.places);
    let mut net = omsi_sim::traffic::Network {
        lanes: map.lanes,
        left_hand: world.global.left_hand_traffic,
        ..Default::default()
    };
    net.link(1.5);
    // the entry points and where they stand (heading from the object)
    let entries: Vec<EntryPoint> = {
        let data = world.data.peek();
        let pos = &data.objects;
        world
            .global
            .entry_points
            .iter()
            .enumerate()
            .filter_map(|(k, e)| {
                pos.get(&e.object_id)
                    .map(|(p, r)| (k, e.name.clone(), *p, r[0]))
            })
            .collect()
    };
    // the trip: the one the bus could start in time from the nearest entry (from the one
    // chosen by hand), trying the trips from the one under way on
    let first_k = duty.start_trip(now);
    // A longer preparation may place the bus during the preceding trip.
    // If no entry fits the chosen trip, leave it to the timetable, not a later trip.
    let candidates = if args.keep_time && args.trip.is_some() && args.whole_tour {
        1
    } else {
        3
    };
    for k in first_k..duty.trips.len().min(first_k + candidates) {
        let trip = duty.trips[k].clone();
        let route = sch.trip_route_in(&net, &trip.name);
        if route.is_empty() {
            continue;
        }
        // per stop: the route lanes up to it (the way in must not skip it)
        let mut cursor = (0, 0.0);
        for (j, stop) in trip.stops.iter().enumerate().take(4) {
            let Some(p) = stop.position else { continue };
            let Some((li, stop_s)) = stop_on_route(
                &net,
                &route,
                p,
                world.data.peek().stop_side(stop.object_id) as u8,
                cursor,
            ) else {
                continue;
            };
            cursor = (li, stop_s);
            let manual_entry = (!args.auto_entry).then(|| {
                args.entry
                    .min(world.global.entry_points.len().saturating_sub(1))
            });
            let pick = choose_entry(&net, &route[..=li], p, stop_s, &entries, manual_entry);
            let Some(((ei, name, _, _), way)) = pick else {
                log::info!(
                    "duty start: no entry point leads to stop {} '{}' of trip {}",
                    j,
                    stop.name.trim(),
                    trip.name
                );
                continue;
            };
            log::info!(
                "duty start: trip {} ({} at {}) from stop {} '{}', the bus at entry point {} '{}' ({:.0} m by road){}, {:.1} s",
                k + 1,
                trip.name,
                schedule::hhmm(trip.departure),
                j,
                stop.name.trim(),
                ei,
                name.trim(),
                way,
                if args.auto_entry { " (automatic)" } else { "" },
                t0.elapsed().as_secs_f64()
            );
            args.entry = *ei;
            args.duty_trip = Some(k);
            args.duty_first_stop = j;
            // A start long before the tour's first trip (a duty picked at 00:00 whose first
            // bus leaves at 04:30) left the driver 270 minutes early, with nothing to do but
            // wait: the clock goes on to when the bus has to leave the entry point for the
            // stop - at town speed, with ten minutes to start the bus and set the IBIS.
            // (Not for a joining player: the clock is the host's.)
            let leave = stop.arr.max(trip.departure) - way / 7.0 - 600.0;
            if args.lan_join.is_none()
                && !args.start_synced
                && !args.keep_time
                && leave - now > 15.0 * 60.0
            {
                let from = schedule::hhmm(now);
                args.time = format!(
                    "{:02}:{:02}:00",
                    (leave / 3600.0) as i64 % 24,
                    (leave / 60.0) as i64 % 60
                );
                log::info!(
                    "duty start: the tour's first trip leaves at {}: the clock goes from {from} to {}",
                    schedule::hhmm(trip.departure),
                    args.time
                );
                args.clock_moved = Some(format!(
                    "The tour starts at {}: the clock was moved from {from} to {}",
                    schedule::hhmm(trip.departure),
                    &args.time[..5]
                ));
            }
            return;
        }
    }
    log::info!(
        "duty start: no stop of the next trips can be reached from the entry points; the timetable decides, {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

fn stop_on_route(
    net: &omsi_sim::traffic::Network,
    route: &[usize],
    stop: DVec3,
    side: u8,
    cursor: (usize, f32),
) -> Option<(usize, f32)> {
    net.first_stop_on_route(route, stop, 25.0, cursor, side)
        .map(|(index, s, _)| (index, s))
}

type EntryPoint = (usize, String, DVec3, f64);

fn choose_entry<'a>(
    net: &omsi_sim::traffic::Network,
    route: &[usize],
    stop: DVec3,
    stop_s: f32,
    entries: &'a [EntryPoint],
    manual_entry: Option<usize>,
) -> Option<(&'a EntryPoint, f64)> {
    let targets = &route[route.len().saturating_sub(61)..];
    let cost = |entry: &EntryPoint| entry_distance(net, targets, stop_s, entry.2, entry.3);
    if let Some(index) = manual_entry {
        let entry = entries.iter().find(|entry| entry.0 == index)?;
        return cost(entry).map(|d| (entry, d));
    }

    // Preserve the entry at the beginning of a depot run, before its first stop (#1642).
    let start = net.lanes[*route.first()?].start();
    if (stop - start).truncate().length() > 100.0
        && let Some((entry, _)) = entries
            .iter()
            .map(|entry| (entry, (entry.2 - start).truncate().length()))
            .filter(|&(_, d)| d < 40.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
    {
        let length = route
            .iter()
            .map(|&lane| f64::from(net.lanes[lane].length()))
            .sum();
        return Some((entry, length));
    }

    entries
        .iter()
        .filter_map(|entry| cost(entry).map(|d| (entry, d)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn entry_distance(
    net: &omsi_sim::traffic::Network,
    targets: &[usize],
    stop_s: f32,
    from: DVec3,
    heading: f64,
) -> Option<f64> {
    omsi_sim::traffic::way::duty_entry_distance(net, from, heading, targets, stop_s)
}

/// Adjust the new session's cabin, coolant and air once after script initialization, on any
/// trip (#3452): an on-foot start defers it until its first placed bus loads.
pub(crate) fn set_starting_cabin_temperature(args: &Args, vehicle: &mut omsi_sim::VehicleInstance) {
    if starting_state(args).is_some() {
        if args.on_foot {
            args.pending_cabin_temperature
                .store(true, std::sync::atomic::Ordering::Relaxed);
        } else {
            apply_starting_state(args, vehicle);
        }
    }
}

/// What a new drive starts with: the cabin's and the coolant's temperature (°C) and the air
/// pressure (bar), each where one was chosen; none for a saved situation, which keeps its own.
pub(crate) fn starting_state(args: &Args) -> Option<(Option<f32>, Option<f32>, Option<f32>)> {
    if args.is_resuming() {
        return None;
    }
    let cabin = args
        .start_cabin_temp
        .or(args.comfortable_cabin_on_start.then_some(22.0));
    let state = (cabin, args.start_coolant_temp, args.start_air_bar);
    (state != (None, None, None)).then_some(state)
}

/// Put the chosen starting values into the bus (see [`starting_state`]).
pub(crate) fn apply_starting_state(args: &Args, vehicle: &mut omsi_sim::VehicleInstance) {
    let Some((cabin, coolant, air)) = starting_state(args) else {
        return;
    };
    if let Some(t) = cabin {
        vehicle.set_cabin_temperature(t);
    }
    if let Some(t) = coolant
        && !vehicle.set_coolant_temperature(t)
    {
        log::info!("start: the bus has no coolant temperature to set");
    }
    if let Some(bar) = air
        && !vehicle.set_air_pressure_bar(bar)
    {
        log::info!("start: the bus has no air system to fill");
    }
}

#[cfg(test)]
fn use_comfortable_cabin(args: &Args) -> bool {
    starting_state(args).is_some_and(|s| s.0 == Some(22.0))
}

#[cfg(test)]
mod cabin_temperature_tests {
    use super::*;

    #[test]
    fn cabin_start_follows_switch_on_every_trip_and_preserves_saved_state() {
        let mut args = Args::parse_from(["openomsi", "--comfortable-cabin-on-start"]);
        assert!(use_comfortable_cabin(&args));
        // The same enabled switch applies to the first and later trips of a tour.
        args.line = Some("5".into());
        args.tour = Some("1".into());
        for trip in ["1", "2", "4"] {
            args.trip = Some(trip.into());
            assert!(use_comfortable_cabin(&args));
        }
        args.comfortable_cabin_on_start = false;
        assert!(!use_comfortable_cabin(&args));
        args.comfortable_cabin_on_start = true;
        args.situation = Some("saved.osn".into());
        assert!(!use_comfortable_cabin(&args));
    }

    #[test]
    fn chosen_start_values_go_before_the_comfortable_cabin() {
        let args = Args::parse_from([
            "openomsi",
            "--comfortable-cabin-on-start",
            "--start-cabin-temp",
            "-5",
            "--start-coolant-temp",
            "85",
            "--start-air-bar",
            "8.5",
        ]);
        assert_eq!(
            starting_state(&args),
            Some((Some(-5.0), Some(85.0), Some(8.5)))
        );
        let args = Args::parse_from(["openomsi", "--start-air-bar", "3"]);
        assert_eq!(starting_state(&args), Some((None, None, Some(3.0))));
        assert_eq!(starting_state(&Args::parse_from(["openomsi"])), None);
        let mut args = Args::parse_from(["openomsi", "--start-coolant-temp", "85"]);
        args.situation = Some("saved.osn".into());
        assert_eq!(starting_state(&args), None);
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;
    use omsi_sim::traffic::{Lane, LaneBuilder, LaneKind, Network};

    fn point(x: f64, y: f64) -> DVec3 {
        DVec3::new(x, y, 0.0)
    }

    fn lane(points: &[(f64, f64)]) -> Lane {
        LaneBuilder::polyline(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            LaneKind::Street,
            3.0,
        )
    }

    #[test]
    fn stop_projection_uses_the_serving_pass_of_a_route_that_returns() {
        let mut net = Network {
            lanes: vec![
                lane(&[(0.0, 0.0), (100.0, 0.0)]),
                lane(&[(100.0, 0.0), (110.0, 0.0), (110.0, 8.0), (100.0, 8.0)]),
                lane(&[(100.0, 8.0), (0.0, 8.0)]),
            ],
            ..Default::default()
        };
        net.link(1.5);
        let stop = point(50.0, 10.0);
        let route = [0, 1, 2];
        assert_eq!(
            stop_on_route(&net, &route, stop, 0, (0, 0.0)),
            Some((2, 50.0))
        );
        assert_eq!(
            stop_on_route(&net, &route, stop, 1, (0, 0.0)),
            Some((0, 50.0))
        );
        assert_eq!(
            stop_on_route(&net, &[0], stop, 0, (0, 0.0)),
            Some((0, 50.0))
        );

        let entries = [
            (0, String::new(), point(55.0, 0.0), 90.0),
            (1, String::new(), point(60.0, 8.0), 270.0),
        ];
        let (entry, distance) = choose_entry(&net, &route, stop, 50.0, &entries, None).unwrap();
        assert_eq!((entry.0, distance), (1, 10.0));
        assert_eq!(
            choose_entry(&net, &route, stop, 50.0, &entries, Some(0)).map(|(_, d)| d),
            Some(123.0),
        );
    }

    #[test]
    fn entry_ranking_includes_the_road_after_joining_the_route() {
        let mut net = Network {
            lanes: vec![
                lane(&[(0.0, 0.0), (100.0, 0.0)]),
                lane(&[(-10.0, 0.0), (0.0, 0.0)]),
                lane(&[(0.0, 500.0), (50.0, 500.0)]),
            ],
            ..Default::default()
        };
        net.link(1.5);
        let targets = [0];
        let entries = [
            point(-8.0, 0.0),
            point(50.0, 0.0),
            point(40.0, 0.0),
            point(15.0, 500.0),
        ];
        let costs = entries.map(|from| entry_distance(&net, &targets, 70.0, from, 90.0));
        let entries = entries
            .into_iter()
            .enumerate()
            .map(|(i, point)| (i, String::new(), point, 90.0))
            .collect::<Vec<_>>();
        let choose = |manual| {
            choose_entry(&net, &targets, point(70.0, -2.0), 70.0, &entries, manual)
                .map(|(entry, distance)| (entry.0, distance))
        };
        assert_eq!(choose(None), Some((1, 20.0)), "{costs:?}");
        assert_eq!(choose(Some(0)), Some((0, 78.0)));
        assert_eq!(choose(Some(3)), None);
        assert_eq!(costs, [Some(78.0), Some(20.0), Some(30.0), None]);
    }

    #[test]
    fn loop_stops_follow_route_order_and_progress_on_the_same_lane() {
        let net = Network {
            lanes: vec![
                lane(&[(0.0, 0.0), (100.0, 0.0)]),
                lane(&[
                    (100.0, 0.0),
                    (110.0, 0.0),
                    (110.0, 40.0),
                    (-10.0, 40.0),
                    (-10.0, -3.0),
                    (0.0, -3.0),
                ]),
                lane(&[(0.0, -3.0), (100.0, -3.0)]),
            ],
            ..Default::default()
        };
        let route = [0, 1, 2];
        let stop = point(50.0, -5.0);
        assert_eq!(
            stop_on_route(&net, &route, stop, 0, (0, 0.0)),
            Some((0, 50.0))
        );
        assert_eq!(
            stop_on_route(&net, &route, stop, 0, (0, 70.0)),
            Some((2, 50.0)),
        );
        assert_eq!(
            stop_on_route(&net, &route, point(75.0, -5.0), 0, (0, 70.0)),
            Some((0, 75.0)),
        );
    }

    #[test]
    fn entry_with_inconsistent_heading_still_uses_nearby_route() {
        let mut net = Network {
            lanes: vec![
                lane(&[(0.0, 0.0), (100.0, 0.0)]),
                lane(&[(100.0, 8.0), (0.0, 8.0)]),
            ],
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(
            entry_distance(&net, &[0], 70.0, point(50.0, 0.0), 270.0),
            Some(20.0)
        );
        assert_eq!(
            entry_distance(&net, &[0], 70.0, point(50.0, 0.0), 180.0),
            Some(20.0)
        );
        // A genuine oncoming entry is on the other lane and has no path to the stop.
        assert_eq!(
            entry_distance(&net, &[0], 70.0, point(50.0, 8.0), 270.0),
            None
        );
    }

    #[test]
    fn lateral_approach_counts_distance_on_the_actual_start_lane() {
        let mut net = Network {
            lanes: vec![
                lane(&[(0.0, 0.0), (100.0, 0.0)]),
                lane(&[(30.0, 10.0), (110.0, 10.0)]),
                lane(&[(110.0, 10.0), (160.0, 10.0)]),
            ],
            ..Default::default()
        };
        net.link(1.5);
        net.lanes[0].right = Some(1);
        let distance = entry_distance(&net, &[2], 20.0, point(60.0, 0.0), 90.0).unwrap();
        assert!((distance - 80.0).abs() < 0.001, "distance was {distance}");
    }

    #[test]
    fn entry_past_stop_can_return_via_a_directed_loop() {
        let mut net = Network {
            lanes: vec![
                lane(&[(0.0, 0.0), (100.0, 0.0)]),
                lane(&[
                    (100.0, 0.0),
                    (110.0, 0.0),
                    (110.0, 40.0),
                    (-10.0, 40.0),
                    (-10.0, 0.0),
                    (0.0, 0.0),
                ]),
            ],
            ..Default::default()
        };
        net.link(1.5);
        assert_eq!(
            entry_distance(&net, &[0], 30.0, point(80.0, 9.0), 90.0),
            Some(270.0)
        );
        assert_eq!(
            entry_distance(&net, &[0], 30.0, point(80.0, 5.0), 270.0),
            Some(270.0)
        );
        net.lanes[1].next.clear();
        assert_eq!(
            entry_distance(&net, &[0], 30.0, point(80.0, 9.0), 90.0),
            None
        );
    }

    #[test]
    fn automatic_entry_preserves_a_depot_run() {
        let net = Network {
            lanes: vec![lane(&[(0.0, 0.0), (200.0, 0.0)])],
            ..Default::default()
        };
        let entries = [
            (0, String::new(), point(0.0, 0.0), 90.0),
            (1, String::new(), point(150.0, 0.0), 90.0),
        ];
        let choose = |manual| {
            choose_entry(&net, &[0], point(160.0, -2.0), 160.0, &entries, manual)
                .map(|(entry, _)| entry.0)
        };
        assert_eq!(choose(None), Some(0));
        assert_eq!(choose(Some(1)), Some(1));
    }
}
