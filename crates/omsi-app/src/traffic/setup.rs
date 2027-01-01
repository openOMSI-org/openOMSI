//! Making the traffic: the network from the tiles, the AI vehicle types of the map.

use super::*;
use crate::scene::World;
use omsi_sim::handover::Inbox;
use omsi_sim::world_data::{TrafficArrival, TrafficArrivals};

/// Start a vehicle of type `ty` once and throw it away: its `{init}` and its displays read
/// the files they need (depot data, fonts) into the caches before the first real one of the
/// type comes along in the middle of a drive.
pub fn warm_up(world: &World, ty: &Arc<VehicleType>, hof: Option<Arc<omsi_vehicle::Hof>>) {
    let t = std::time::Instant::now();
    let mut host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
    host.hof = hof;
    host.font_lib = Some(world.fonts.clone());
    let mut vehicle = VehicleInstance::new(ty.clone(), host);
    vehicle.init_text_textures(&mut world.fonts.lock(), &|p| {
        omsi_texture::decode_file(p)
            .ok()
            .map(|i| (i.width, i.height, i.rgba))
    });
    if omsi_cfg::flags::OMSI_PROFILE.is_set() {
        log::info!(
            "  first start of {}: {:.1} ms",
            ty.def.path.display(),
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
}

impl Traffic {
    /// Build the network from the lanes collected by `World::build_scene` and load the AI
    /// car types of the map's `ailists.cfg` (the `[aigroup_2]` groups that are not depots).
    pub fn new(root: &Path, world: &World, target: usize) -> Result<Traffic> {
        let laws =
            omsi_sim::ai_traffic::laws::TrafficLaws::for_map(world.global.traffic_rules.as_deref());
        let (mut lanes, parked_cars, _, lane_tiles, new_lights) =
            take_from_tiles(&world.traffic_inbox);
        world.data().map.closures.mark(&mut lanes);
        let mut net = Network {
            lanes,
            // (`[lht]`: priority to the left, passing on the right, keeping left)
            left_hand: world.global.left_hand_traffic,
            map_tiles: world.data().tile_files.clone(),
            ..Default::default()
        };
        if net.left_hand {
            log::info!("traffic: the map drives on the left");
        }
        net.link(1.5);
        net.tiles_loaded(&lane_tiles);
        // which rail lane is tram track, railway or metro, and how fast its curves allow
        let rail_lanes = omsi_sim::rail::classify(
            &mut net,
            &{
                let mut cfg = omsi_sim::rail::RailMapConfig::load(&world.map_dir);
                cfg.add_transit(&world.transit);
                cfg
            },
            &laws,
        );
        if rail_lanes > 0 {
            let of = |c: omsi_sim::rail::TrackClass| {
                net.lanes
                    .iter()
                    .filter(|l| l.track.is_some_and(|t| t.class == c))
                    .count()
            };
            log::info!(
                "rail: {rail_lanes} rail lanes ({} in the street, {} railway)",
                of(omsi_sim::rail::TrackClass::Street),
                of(omsi_sim::rail::TrackClass::Mainline)
            );
            let mut names: Vec<(&str, usize)> = Vec::new();
            for l in net.lanes.iter().filter(|l| l.track.is_some()) {
                match names.iter_mut().find(|(n, _)| *n == l.name) {
                    Some((_, c)) => *c += 1,
                    None => names.push((&l.name, 1)),
                }
            }
            names.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
            log::info!(
                "rail: lanes by file: {}",
                names
                    .iter()
                    .take(16)
                    .map(|(n, c)| format!("{n} x{c}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let RandomTypes {
            types,
            groups,
            group_curves,
            group_uvg,
            uvg_defaults,
        } = random_types(root, world);
        // No buses in the random road traffic: the depot groups of `ailists.cfg` are the
        // fleet the *timetable* drives, and OMSI puts a bus on a street only because a trip
        // of the map's TTData runs there. Mixing the depot fleet into the random pool put
        // the map's one bus type on every road of the map - on Grundorf that is a single
        // articulated GN92, which is why it seemed to be a type of our own choosing.
        log_debug_lanes(&net);
        if omsi_cfg::flags::OMSI_DEBUG_WHEELS.is_set() {
            for (t, ..) in &types {
                let v = VehicleInstance::new(
                    t.clone(),
                    omsi_sim::VehicleHost::new(omsi_sim::SimClock::default()),
                );
                for line in v.wheel_pivot_report() {
                    log::info!("wheel pivot: {line}");
                }
            }
        }
        let controller_of_object: hashbrown::HashMap<i64, usize> =
            new_lights.iter().map(|(i, o, _)| (*o, *i)).collect();
        let lights: Vec<omsi_sim::traffic::TrafficLightController> =
            new_lights.into_iter().map(|(_, _, c)| c).collect();
        let turning = net.lanes.iter().filter(|l| l.turn != 0).count();
        let with_side = net
            .lanes
            .iter()
            .filter(|l| l.left.is_some() || l.right.is_some())
            .count();
        let turn_lanes = net
            .lanes
            .iter()
            .filter(|l| {
                (l.left.is_some() || l.right.is_some())
                    && l.next.iter().any(|&n| net.lanes[n].turn != 0)
            })
            .count();
        let closed = net
            .lanes
            .iter()
            .filter(|l| l.no_cars || l.density <= 0.0)
            .count();
        let closed_junctions = net
            .lanes
            .iter()
            .filter(|l| (l.no_cars || l.density <= 0.0) && l.source == 2)
            .count();
        let quiet = net
            .lanes
            .iter()
            .filter(|l| l.density < 1.0 && l.density > 0.0)
            .count();
        let prio = net
            .lanes
            .iter()
            .filter(|l| (l.priority - omsi_sim::traffic::DEFAULT_PRIORITY).abs() > 0.5)
            .count();
        log::info!(
            "traffic: {} lanes ({turning} turning, {with_side} with a neighbour, {turn_lanes} where a turn lane applies, {closed} closed to cars of which {closed_junctions} are junctions, {quiet} with less traffic by [rule], {prio} with a [rule] priority), {} AI vehicle types in {} groups, {} light programs, {} lamps",
            net.lanes.len(),
            types.len(),
            groups.len(),
            lights.len(),
            world.light_objects.lock().len()
        );
        // lights on paths a car reaches from a lit path of the same crossing (they hold
        // only a car that comes into the crossing there, see `light_at_entry`)
        let inner_lights = (0..net.lanes.len())
            .filter(|&l| {
                let lane = &net.lanes[l];
                lane.traffic_light.is_some()
                    && lane.source == 2
                    && net.prev.get(l).is_some_and(|ps| {
                        ps.iter().any(|&p| {
                            let q = &net.lanes[p];
                            q.source == 2
                                && q.traffic_light.is_some()
                                && q.key.map(|k| (k.tile, k.id)) == lane.key.map(|k| (k.tile, k.id))
                        })
                    })
            })
            .count();
        log::info!(
            "traffic: {inner_lights} lit paths inside crossings (a car already in the crossing is not held there again)"
        );
        let density_curve = world.global.traffic_density_road.clone();
        let unsched_factor = crate::settings::Settings::load().ai_unsched_factor;
        let max_scheduled = crate::settings::Settings::load().ai_max_scheduled;
        // (#2206: a group's curves by day of the week from `extended_trafficdens.txt`)
        let extended: Vec<_> = groups
            .iter()
            .map(|g| {
                world
                    .extended_density()
                    .and_then(|e| e.road_group(&g.name).cloned())
            })
            .collect();
        let random = RandomTypes {
            types,
            groups,
            group_curves,
            group_uvg,
            uvg_defaults,
        };
        let bicycle = own_bicycle(root, &random);
        let mut sim = TrafficSim::assemble(
            root,
            net,
            random,
            lights,
            controller_of_object,
            (parked_cars, lane_tiles),
            density_curve,
            (unsched_factor, max_scheduled),
            target,
        );
        sim.player_density_curve = crate::settings::Settings::traffic_density_curve();
        apply_settings(&mut sim, &crate::settings::Settings::load());
        sim.laws = laws;
        sim.extended = extended;
        sim.cyclists.bicycle = bicycle;
        let mut traffic = Traffic::with_sim(sim, root);
        traffic.sim.police.available = traffic.has_police();
        Ok(traffic)
    }

    /// Take in what the tiles loaded since the last call handed over (`inbox`): their lanes
    /// (linked into the network, whose existing indices stay valid), their parked cars
    /// (sorted onto the lanes once those are in) and the light programs of their crossings.
    pub fn add_tiles(&mut self, world: &World) -> usize {
        let inbox = &world.traffic_inbox;
        let (mut new, parked_cars, parked_anew, tiles, new_lights) = take_from_tiles(inbox);
        world.data().map.closures.mark(&mut new);
        let n = new.len();
        let mut added = self.sim.net.lanes.len()..self.sim.net.lanes.len();
        if n > 0 {
            added = self.sim.net.extend(new, omsi_sim::traffic::LINK_TOLERANCE);
            self.sim.lanes_added(added.clone());
            log::debug!(
                "traffic: {} lanes added ({} in all)",
                added.len(),
                self.sim.net.lanes.len()
            );
        }
        if !tiles.is_empty() {
            self.sim.net.tiles_loaded(&tiles);
            self.sim.lane_tiles.extend(tiles);
            self.sim.lanes_generation += 1;
        }
        if !parked_anew.is_empty() {
            self.sim.forget_parked(&parked_anew);
        }
        self.sort_parked(parked_cars, added);
        // new crossings bring their light programs; the running ones keep their clocks
        // (a program is never taken away again: the numbers only grow)
        for (index, object, c) in new_lights {
            debug_assert_eq!(
                index,
                self.sim.lights.len(),
                "light programs arrive in the order of their numbers"
            );
            self.sim.light_prev.push(vec![-100; c.lights.len()]);
            self.sim.lights.push(c);
            self.sim.controller_of_object.insert(object, index);
        }
        n
    }
}

/// What the tiles placed since the last call handed to the traffic: their lanes, their
/// parked cars, which tiles they were (see `TrafficArrival::Tile`) and the new light programs.
#[allow(clippy::type_complexity)]
/// The player's `ai_*` settings on the traffic, here for every way it is built (a session in a
/// window, `--offscreen`): the command line can only turn `drive_through_parked` on as well.
pub(crate) fn apply_settings(sim: &mut TrafficSim, settings: &crate::settings::Settings) {
    // (#1773: off, an early timetable bus waits at every stop, as in OMSI)
    // (#4557: nor at those, the layover and the last stop apart)
    // (cars stopping in the road with their hazards on, #2372)
    sim.double_parking = (settings.ai_double_parking / 100.0).clamp(0.0, 1.0);
    // (drivers who speed, run late reds and the like, #4901)
    sim.recklessness = (settings.ai_recklessness / 100.0).clamp(0.0, 1.0);
    sim.set_incidents_frequency(omsi_sim::incidents::Frequency::parse(
        &settings.ai_incidents,
    ));
    sim.early_waits = omsi_sim::ai_traffic::bus_service::EarlyWaits {
        timed_only: settings.ai_wait_timed_stops_only,
        never: settings.ai_never_wait_early,
    };
    sim.queue_styles = settings.ai_queue_styles;
    sim.overtaking.on = settings.ai_overtake_buses;
    sim.drivers_greet = settings.ai_greet;
    sim.greeting_flash.on = settings.ai_greet_flash;
    sim.cyclists.on = settings.ai_cyclists;
    sim.varied_days = settings.ai_varied_days;
    sim.drive_through_parked = settings.ai_drive_through_parked;
    sim.reaction_factor = settings.ai_reaction;
    sim.honk_factor = settings.ai_honk_factor;
    sim.speed_cameras.enabled = settings.speed_cameras;
    sim.speed_cameras.mobile_chance = (settings.speed_camera_chance / 100.0).clamp(0.0, 1.0);
    sim.speed_cameras.tolerance_kmh = (settings.speed_camera_tolerance >= 0.0)
        .then(|| settings.speed_camera_tolerance.clamp(0.0, 50.0));
    sim.passenger_weight = settings.passenger_weight();
}

/// Whether the AI drives through parked cars (`TrafficSim::drive_through_parked`) with the
/// launcher's setting `saved` (on the traffic from `apply_settings`): the command line can
/// only turn it on as well.
pub(crate) fn drive_through_parked(saved: bool, args: &crate::Args) -> bool {
    saved || args.ai_drive_through_parked
}

pub(super) fn take_from_tiles(
    inbox: &Inbox<TrafficArrival>,
) -> (
    Vec<omsi_sim::traffic::Lane>,
    Vec<(DVec3, f64)>,
    Vec<(i32, i32)>,
    Vec<(i32, i32)>,
    Vec<(usize, i64, omsi_sim::traffic::TrafficLightController)>,
) {
    let TrafficArrivals {
        lanes: mut new,
        parked,
        tiles,
        parked_anew,
        lights,
    } = TrafficArrivals::gather(inbox.take());
    // The tiles are read in parallel and hand in their lanes in the order they finish:
    // sorted by their map identity, the lanes a set of tiles brings are numbered alike in
    // every run, and so is the random traffic drawn from them (a run can be repeated to
    // look at what a car did).
    new.sort_by(|a, b| {
        let first = |l: &omsi_sim::traffic::Lane| {
            l.points
                .first()
                .map(|p| (p.x.to_bits(), p.y.to_bits()))
                .unwrap_or((0, 0))
        };
        (
            a.key.map(|k| (k.tile, k.id, k.path)),
            a.reversed,
            a.source,
            first(a),
        )
            .cmp(&(
                b.key.map(|k| (k.tile, k.id, k.path)),
                b.reversed,
                b.source,
                first(b),
            ))
    });
    (new, parked, parked_anew, tiles, lights)
}

/// openOMSI's bicycle, for a map whose traffic has none of its own.
fn own_bicycle(root: &Path, random: &RandomTypes) -> Option<Arc<VehicleType>> {
    use omsi_sim::ai_traffic::{cyclists, model::is_bicycle};
    if random.types.iter().any(|t| is_bicycle(&t.0.def)) {
        return None;
    }
    let path = omsi_cfg::resolve_path(root, cyclists::BICYCLE);
    VehicleType::load_ai(root, &path)
        .map_err(|e| log::warn!("cyclists: {}: {e:#}", path.display()))
        .ok()
        .map(Arc::new)
}

/// Load the AI car types of the map's `ailists.cfg` that make its random traffic.
fn random_types(root: &Path, world: &World) -> RandomTypes {
    let mut types = Vec::new();
    let mut groups: Vec<omsi_map::ailists::UnschedGroup> = Vec::new();
    let mut group_uvg: Vec<Option<usize>> = Vec::new();
    let mut uvg_defaults: Vec<i32> = Vec::new();
    // `unsched_trafficdens.txt`: per random group a factor and its density over the day
    // (by day of the week); the global.cfg curve is the fallback of maps without it
    let dens: Vec<omsi_map::ailists::UnschedGroup> =
        omsi_cfg::CfgFile::read(&world.map_dir.join("unsched_trafficdens.txt"))
            .ok()
            .map(|f| omsi_map::ailists::parse_unsched_trafficdens(&f))
            .unwrap_or_default();
    let group_curves = !dens.is_empty();
    {
        // `unsched_vehgroups.txt` names the groups the random traffic is made of. The
        // other `[aigroup_2]`s exist only for the timetable: on Berlin-Spandau "Pan Am"
        // and "Mi-8 Soviet AF" fly TXL.ttl and Relais.ttl, and taking them into the
        // random pool put airliners on the flight paths at any hour of the day. Its
        // number is the group's default density on the paths without a `[rule]
        // trafficdensity` for it (see `uvg_density`): 0 means only where the paths ask
        // for the group. Taken as "off", Spandau had no trucks and no Trabant at all,
        // though 865 paths ask for the one and 462 around Falkensee for the other.
        // `OMSI_TRAFFIC_ALL_GROUPS=1` lets such groups drive everywhere (and, on a map
        // without the file, every group, not only the default one).
        let all_groups = omsi_cfg::flags::OMSI_TRAFFIC_ALL_GROUPS.is_set();
        let unscheduled: Option<Vec<(String, i32)>> =
            omsi_cfg::CfgFile::read(&world.map_dir.join("unsched_vehgroups.txt"))
                .ok()
                .map(|f| {
                    omsi_map::ailists::parse_unsched_vehgroups(&f)
                        .into_iter()
                        .map(|(n, c)| (n.trim().to_ascii_lowercase(), c))
                        .collect()
                });
        if let Some(names) = &unscheduled {
            log::info!("random traffic groups (unsched_vehgroups.txt): {names:?}");
            uvg_defaults = names
                .iter()
                .map(|n| if all_groups && n.1 <= 0 { 1 } else { n.1 })
                .collect();
        }
        let map = world.map();
        let lists = &map.ailists;
        // Without `unsched_vehgroups.txt` the random traffic is the ailists' default group
        // alone (the first, or the one the `[ailist]` header names): Omsi.exe 0x785f98
        // makes one nameless group then, and a nameless group takes the default group.
        // Taking every group instead, a map whose ailists keep an ambulance (or a bus,
        // or a lorry) in a group of its own had one car in four of that kind (#1025).
        if unscheduled.is_none() && !all_groups {
            if let Some(g) = lists.groups.get(lists.default_group) {
                log::info!(
                    "random traffic: no unsched_vehgroups.txt, only the default AI group {}",
                    g.name
                );
            }
        }
        for (_, g) in lists.groups.iter().enumerate().filter(|(i, g)| {
            !g.is_depot
                && g.hof.is_none()
                && (unscheduled.is_some() || all_groups || *i == lists.default_group)
                && !g
                    .vehicles
                    .iter()
                    .any(|v| v.file.to_ascii_lowercase().ends_with(".zug"))
        }) {
            let lname = g.name.trim().to_ascii_lowercase();
            let uvg = match &unscheduled {
                Some(names) => match names.iter().position(|n| n.0 == lname) {
                    None => continue,
                    Some(u) => {
                        if uvg_defaults.get(u).copied().unwrap_or(0) <= 0 {
                            log::info!(
                                "random traffic group {} drives only where its paths ask for it (unsched_vehgroups.txt)",
                                g.name
                            );
                        }
                        Some(u)
                    }
                },
                None => None,
            };
            let gi = groups.len();
            group_uvg.push(uvg);
            groups.push(
                dens.iter()
                    .find(|d| d.name.trim().eq_ignore_ascii_case(g.name.trim()))
                    .cloned()
                    .unwrap_or(omsi_map::ailists::UnschedGroup {
                        name: g.name.clone(),
                        factor: if group_curves { 0.0 } else { 1.0 },
                        densities: Vec::new(),
                    }),
            );
            for v in &g.vehicles {
                let lower = v.file.to_ascii_lowercase();
                if lower.ends_with(".zug")
                    || lower.contains("trains\\")
                    || lower.contains("trains/")
                {
                    continue;
                }
                let path = omsi_cfg::resolve_path(root, &v.file);
                match VehicleType::load_ai(root, &path) {
                    // a vehicle that declares its modes stays off a map built for others (cars and
                    // lorries declare none: they are scenery on any street)
                    Ok(t)
                        if !t.def.transport.is_empty()
                            && !omsi_cfg::transport::admit(
                                world.global.transport,
                                t.def.transport,
                                true,
                            )
                            .is_allowed() =>
                    {
                        log::debug!(
                            "AI vehicle {} is made for {}, not for this map",
                            v.file,
                            t.def.transport.describe()
                        );
                    }
                    Ok(t) => {
                        // rail (only as scheduled trains), 3 = aircraft on flight paths
                        let rail = t.def.is_rail();
                        let air =
                            matches!(t.def.kind, omsi_vehicle::vehicle::VehicleKind::Other(3));
                        if rail {
                            log::debug!("AI vehicle {} is rail-bound, not street traffic", v.file);
                        } else {
                            types.push((
                                Arc::new(t),
                                v.weight.max(0.0),
                                if air { LaneKind::Air } else { LaneKind::Street },
                                gi,
                            ));
                        }
                    }
                    Err(e) => log::warn!("AI vehicle {}: {e}", v.file),
                }
            }
        }
    }
    RandomTypes {
        types,
        groups,
        group_curves,
        group_uvg,
        uvg_defaults,
    }
}

/// `OMSI_DEBUG_LANES`: the chosen lanes as the network has them.
fn log_debug_lanes(net: &Network) {
    if let Some(list) = omsi_cfg::flags::OMSI_DEBUG_LANES.var() {
        // lane indices, or `at:x,y,r` for the street lanes passing within r m of a point
        // (the indices change from run to run on a map whose tiles load in parallel)
        let chosen: Vec<usize> = match list.strip_prefix("at:") {
            Some(rest) => {
                let v: Vec<f64> = rest
                    .split(',')
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                let (p, r) = (
                    DVec3::new(
                        v.first().copied().unwrap_or(0.0),
                        v.get(1).copied().unwrap_or(0.0),
                        0.0,
                    ),
                    v.get(2).copied().unwrap_or(10.0),
                );
                (0..net.lanes.len())
                    .filter(|&i| {
                        net.lanes[i].kind == LaneKind::Street
                            && net.lanes[i]
                                .points
                                .iter()
                                .any(|q| (q.truncate() - p.truncate()).length() < r)
                    })
                    .collect()
            }
            None => list
                .split(',')
                .filter_map(|v| v.trim().parse::<usize>().ok())
                .filter(|&i| i < net.lanes.len())
                .collect(),
        };
        for i in chosen {
            let l = &net.lanes[i];
            let samples: Vec<String> = (0..l.points.len())
                .step_by((l.points.len() / 8).max(1))
                .map(|k| {
                    format!(
                        "[{:.1} m h {:.1} k {:.3}]",
                        l.dist[k],
                        l.headings[k],
                        l.curvature.get(k).copied().unwrap_or(0.0)
                    )
                })
                .collect();
            log::info!(
                "lane {i}: {} {:?} rev {} turn {} prio {} len {:.1} start ({:.1}, {:.1}) end ({:.1}, {:.1}) next {:?} light {:?} crossings {:?} {}",
                l.name,
                l.key,
                l.reversed,
                l.turn,
                l.priority,
                l.length(),
                l.start().x,
                l.start().y,
                l.end().x,
                l.end().y,
                l.next,
                l.traffic_light,
                net.crossings.get(i),
                samples.join(" ")
            );
        }
    }
}
