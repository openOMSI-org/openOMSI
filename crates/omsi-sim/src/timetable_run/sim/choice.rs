//! The vehicles of the timetable: which bus runs a departure, from the depots, the trains
//! and the plain `[aigroup_2]` pools.

use super::*;
use rayon::prelude::*;

impl ScheduleSim {
    /// A tour can have a number reserved for the day that a second bus is still
    /// displaying. At spawn, prefer a spare entry of that same type and depot.
    pub fn choose_for_spawn(
        &mut self,
        i: usize,
        world: &dyn TimetableWorld,
        traffic: &TrafficSim,
    ) -> Option<Choice> {
        self.choose_available(i, world, |ty, number| {
            traffic.cars.iter().any(|car| {
                !car.gone
                    && car.vehicle.ty.def.path == ty.def.path
                    && car.vehicle.str_var("number").trim() == number
            })
        })
    }

    fn choose_available(
        &mut self,
        i: usize,
        world: &dyn TimetableWorld,
        on_road: impl Fn(&VehicleType, &str) -> bool,
    ) -> Option<Choice> {
        let choice = self.choose(i, world)?;
        let Some((number, _)) = choice.number.as_ref() else {
            return Some(choice);
        };
        if number.trim().is_empty() || !on_road(&choice.ty, number.trim()) {
            return Some(choice);
        }
        let key = self.tour_key(i);
        let group = self.departures[i].ai_group.to_ascii_lowercase();
        let Some(&(k, _)) = self.tour_vehicle.get(&key) else {
            return Some(choice);
        };
        let Some((ty, entries, _)) = self.depots.get(&group).and_then(|v| v.get(k)) else {
            return Some(choice);
        };
        let spare = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                !e.number.trim().is_empty()
                    && !player_entry(self.player_bus.as_ref(), ty, e)
                    && !on_road(ty, e.number.trim())
            })
            .min_by_key(|(_, e)| {
                self.used_numbers
                    .contains(&(group.clone(), e.number.trim().to_string()))
            });
        let Some((j, entry)) = spare else {
            return Some(choice);
        };
        self.used_numbers
            .insert((group, entry.number.trim().to_string()));
        self.tour_vehicle.insert(key, (k, j));
        self.choose(i, world)
    }

    /// The bus the player drives from now on (None: on foot, or no bus of the drive). A depot
    /// bus of that file leaves the player's own line of the ailists alone from then on
    /// (#3477).
    pub fn set_player_bus(&mut self, livery: Option<crate::livery::PlayerLivery>) {
        self.player_bus = livery;
    }

    /// The vehicle departure `i` is driven with (see [`Choice`]).
    pub fn choose(&mut self, i: usize, world: &dyn TimetableWorld) -> Option<Choice> {
        let group = self.departures[i].ai_group.to_ascii_lowercase();
        let key = self.tour_key(i);
        // the draw: the tour mixed with the session (#2250); `key` names the tour's choice
        let h = if self.vehicle_seed == 0 {
            key
        } else {
            mix(key ^ self.vehicle_seed)
        };
        // trains: the group lists .zug files instead of depot vehicles
        let train = self
            .trains
            .get(&group)
            .and_then(|t| t.get((h % t.len().max(1) as u64) as usize).cloned());
        let (ty, numbers, hof): (
            Arc<VehicleType>,
            Vec<omsi_map::DepotEntry>,
            Option<Arc<omsi_vehicle::Hof>>,
        ) = match (&train, self.depots.get(&group).filter(|v| !v.is_empty())) {
            (Some(cars), _) => {
                let ty = cars[0].0.clone();
                let hof = self.pool_hof(ty.def.dir(), &group, world);
                (ty, Vec::new(), hof)
            }
            (None, Some(vehicles)) => {
                // The depot's types come out in proportion to their fleets: a typgroup
                // listing 40 fleet numbers appears eight times as often as one with
                // 5, as in OMSI - a plain round robin gave the single MB O305 of a
                // depot the same share as the whole SD200 fleet.
                // A tour's vehicle for the day: the one `car_use` gives it, else one drawn now
                // and kept (a fleet number no other tour has, while there are any left).
                let (k, j) = match self.tour_vehicle.get(&key).copied() {
                    Some((k, j)) => {
                        let cached_is_mine = vehicles
                            .get(k)
                            .and_then(|v| v.1.get(j).map(|e| (v, e)))
                            .is_some_and(|(v, e)| player_entry(self.player_bus.as_ref(), &v.0, e));
                        if cached_is_mine {
                            if let Some(n) = vehicles[k].1.get(j) {
                                self.used_numbers
                                    .remove(&(group.clone(), n.number.trim().to_string()));
                            }
                            let j = draw_number(
                                &group,
                                vehicles,
                                k,
                                h,
                                self.player_bus.as_ref(),
                                &self.used_numbers,
                            );
                            if let Some(n) = vehicles[k].1.get(j) {
                                self.used_numbers
                                    .insert((group.clone(), n.number.trim().to_string()));
                            }
                            self.tour_vehicle.insert(key, (k, j));
                            (k, j)
                        } else {
                            (k, j)
                        }
                    }
                    None => {
                        let weights: Vec<usize> =
                            vehicles.iter().map(|(_, n, _)| n.len().max(1)).collect();
                        let total: usize = weights.iter().sum();
                        let mut x = (h % total.max(1) as u64) as usize;
                        let mut k = 0usize;
                        for (i, w) in weights.iter().enumerate() {
                            if x < *w {
                                k = i;
                                break;
                            }
                            x -= w;
                        }
                        let j = draw_number(
                            &group,
                            vehicles,
                            k,
                            h,
                            self.player_bus.as_ref(),
                            &self.used_numbers,
                        );
                        if let Some(n) = vehicles[k].1.get(j) {
                            self.used_numbers
                                .insert((group.clone(), n.number.trim().to_string()));
                        }
                        self.tour_vehicle.insert(key, (k, j));
                        (k, j)
                    }
                };
                let (ty, numbers, hof) = &vehicles[k.min(vehicles.len() - 1)];
                let numbers = numbers.get(j).cloned().into_iter().collect::<Vec<_>>();
                (ty.clone(), numbers, hof.clone())
            }
            _ => {
                // a plain [aigroup_2] flies/drives its own vehicles (the Tegel approach)
                let root = world.root().to_path_buf();
                let ty = {
                    let pool = self.pool(&root, world, &group);
                    pool.get((h % pool.len().max(1) as u64) as usize).cloned()?
                };
                // The depot file the group names; where it names none, Omsi.exe leaves the
                // bus's selected-hof index at 0: it runs with the depot of its own folder
                // (see [`pool_depot`]).
                // Without one such a bus got no `SetLineTo`, no `AI_target_index` and no
                // `ai_scheduled_settarget` trigger at all - and a mod bus that switches its
                // destination picture on in that trigger drove with a blank display.
                let hof = self.pool_hof(ty.def.dir(), &group, world);
                (ty, Vec::new(), hof)
            }
        };
        // A depot bus as Omsi.exe makes it (0x70a174): the fleet number of its ailists line;
        // the plate of that line, else - unless the bus's plates are free - the plate the bus
        // gives the number ([registration_list] / [registration_automatic]); and the repaint
        // that line names, else the model's own paint (the first repaint when the default
        // paint is "<nouse>"). Another tour's bus draws any of its repaints at random.
        let entry = numbers.first().cloned();
        let number = entry.as_ref().map(|e| {
            let plate = if !e.registration.trim().is_empty() {
                e.registration.clone()
            } else if ty.def.registration_mode != 1 {
                ty.def.plate_of_number(&e.number)
            } else {
                String::new()
            };
            (e.number.clone(), plate)
        });
        let drawn = ty.traffic_schemes();
        let scheme = if let Some(e) = &entry {
            ty.paint_schemes
                .iter()
                .position(|s| s.name.trim_end() == e.paint.trim_end())
                .or_else(|| {
                    let first = drawn.first().copied();
                    first.filter(|_| ty.def.default_paint.trim() == "<nouse>")
                })
        } else {
            drawn
                .get(((h >> 42) % drawn.len().max(1) as u64) as usize)
                .copied()
        };
        Some(Choice {
            ty,
            number,
            hof,
            scheme,
            train,
        })
    }

    /// The departures of the trips on the road at `day_time` and of those leaving in the
    /// next `ahead` seconds that the AI drives today: whose vehicles the fleet reads and
    /// uploads ahead (omsi-app's `Schedule::upcoming_sets`).
    pub fn upcoming(&self, day_time: f64, ahead: f64) -> Vec<usize> {
        let end = self
            .departures
            .partition_point(|d| d.time <= day_time - self.day_base + ahead);
        let mut out = Vec::new();
        for i in 0..end {
            if self.is_player_tour(i) || !self.runs(i) {
                continue;
            }
            if self.dep_time(i) + self.times_of(i).duration < day_time {
                continue;
            }
            out.push(i);
        }
        out
    }

    /// The map tiles the trip of departure `i` runs over, from its track or the links between
    /// its stations (each tile once); empty where the timetable gives no way for it. A bus is
    /// only ever put on loaded tiles, so the fleet reads ahead the vehicles of the trips that
    /// come near the player (omsi-app's `Schedule::upcoming_sets`).
    pub fn trip_tiles(&self, i: usize) -> Vec<(i32, i32)> {
        let trip = &self.data.trips[self.departures[i].trip];
        let (steps, _) = self.steps_of(&trip.name, &trip_stations(trip));
        let mut tiles: Vec<(i32, i32)> =
            steps.iter().filter_map(|s| s.key.map(|k| k.tile)).collect();
        tiles.sort_unstable();
        tiles.dedup();
        tiles
    }

    /// The depot vehicles of every AI group.
    pub fn depot_vehicles(&self) -> impl Iterator<Item = &DepotVehicle> {
        self.depots.values().flatten()
    }

    /// The cars of the timetable's trains, each with whether it is turned round.
    pub fn train_cars(&self) -> impl Iterator<Item = &(Arc<VehicleType>, bool)> {
        self.trains.values().flatten().flatten()
    }

    /// Whether departure `i` is driven by a train or a tram. A pool not read yet counts as one:
    /// reading its vehicles here would hold up the frame.
    pub(super) fn may_be_on_rails(&self, i: usize) -> bool {
        let group = self.departures[i].ai_group.to_ascii_lowercase();
        if self.trains.contains_key(&group) {
            return true;
        }
        match self.depots.get(&group).filter(|v| !v.is_empty()) {
            Some(depot) => depot.iter().any(|v| v.0.def.is_rail()),
            None => self
                .pools
                .get(&group)
                .is_none_or(|pool| pool.iter().any(|ty| ty.def.is_rail())),
        }
    }

    /// The vehicles of the plain `[aigroup_2]` pools loaded so far, each with its group.
    pub fn pooled_types(&self) -> Vec<(String, Arc<VehicleType>)> {
        self.pools
            .iter()
            .flat_map(|(group, types)| types.iter().map(|ty| (group.clone(), ty.clone())))
            .collect()
    }

    /// Load the pools of today's departures: loaded when the first trip came near, two of
    /// them held a frame for 3.9 s (#5433).
    pub fn load_pools(&mut self, world: &dyn TimetableWorld) {
        let groups: HashSet<String> = (0..self.departures.len())
            .filter(|&i| self.runs(i))
            .map(|i| self.departures[i].ai_group.to_ascii_lowercase())
            .filter(|g| self.trains.get(g).is_none_or(|t| t.is_empty()))
            .filter(|g| self.depots.get(g).is_none_or(|v| v.is_empty()))
            .collect();
        for group in groups {
            self.pool(world.root(), world, &group);
        }
    }

    /// Vehicles of a plain `[aigroup_2]`, loaded on first use and kept.
    fn pool(
        &mut self,
        root: &Path,
        world: &dyn TimetableWorld,
        group: &str,
    ) -> &[Arc<VehicleType>] {
        if !self.pools.contains_key(group) {
            let files: Vec<&str> = world
                .ailists()
                .groups
                .iter()
                .filter(|g| !g.is_depot && g.name.to_ascii_lowercase() == group)
                .flat_map(|g| g.vehicles.iter().map(|v| v.file.as_str()))
                .filter(|file| !file.to_ascii_lowercase().ends_with(".zug"))
                .collect();
            let load = |file: &&str| {
                VehicleType::load_ai(root, &omsi_cfg::resolve_path(root, file))
                    .map(Arc::new)
                    .map_err(|e| log::warn!("AI group '{group}' vehicle {file}: {e}"))
                    .ok()
            };
            let out: Vec<_> = files.par_iter().filter_map(load).collect();
            if !out.is_empty() {
                log::info!(
                    "AI group '{group}': {} vehicles loaded for its timetable trips",
                    out.len()
                );
            }
            self.pools.insert(group.to_string(), out);
        }
        self.pools.get(group).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// The depot file a vehicle or `.zug` train of the plain `[aigroup_2]` `group` runs with:
    /// the one the group names, where the vehicle's folder (or the shared `HOFs`) has it, else
    /// the folder's own (see [`pool_depot`]). Looked up once per vehicle folder and name: the
    /// groups of a map may share a folder and name different depots.
    pub fn pool_hof(
        &mut self,
        dir: &Path,
        group: &str,
        world: &dyn TimetableWorld,
    ) -> Option<Arc<omsi_vehicle::Hof>> {
        let named = world
            .ailists()
            .groups
            .iter()
            .filter(|g| !g.is_depot && g.name.eq_ignore_ascii_case(group))
            .find_map(|g| g.hof.as_deref())
            .unwrap_or_default()
            .trim();
        let key = (dir.to_path_buf(), named.to_ascii_lowercase());
        if let Some(h) = self.pool_hofs.get(&key) {
            return h.clone();
        }
        let names: Vec<&str> = world
            .ailists()
            .groups
            .iter()
            .filter_map(|g| g.hof.as_deref())
            .collect();
        let h = omsi_vehicle::hof::depot_in(dir, named)
            .or_else(|| pool_depot(dir, &names))
            .map(Arc::new);
        self.pool_hofs.insert(key, h.clone());
        h
    }
}

/// The depot file of a bus whose AI group names none it has (a plain `[aigroup_2]` pool): the one
/// of the map's own depots where its vehicle folder has it (the group is the map author's
/// shortcut for a fleet the `[aigroup_depot]` groups name with a depot), else the folder's
/// first `.hof` - what Omsi.exe uses for such a bus, whose selected-hof index stays 0
/// ("the hofs are loaded in the order the folder lists them", [`omsi_vehicle::hof::first_depot`]).
///
/// A timetable bus is spawned with this depot file: with none it got no `SetLineTo`, no
/// `AI_target_index` and no `ai_scheduled_settarget` trigger, and a mod bus that switches
/// its destination picture on in that trigger (the HK roller blinds, the LED matrices)
/// drove with a blank display instead of its destination.
pub fn pool_depot(dir: &Path, map_depots: &[&str]) -> Option<omsi_vehicle::Hof> {
    omsi_vehicle::hof::depot_like(dir, map_depots).or_else(|| omsi_vehicle::hof::first_depot(dir))
}

/// The depot file an `[aigroup_depot]` names for a vehicle: a file of that name next to the
/// vehicle, else the one whose `[name]` it is - the stock groups name the depot
/// ("Spandau 1986"), not the file ("Spandau 86.hof"), and without it no scheduled bus had
/// termini or stops for its displays.
pub fn depot_file(
    cache: &mut HashMap<(PathBuf, String), Option<Arc<omsi_vehicle::Hof>>>,
    dir: &Path,
    name: &str,
) -> Option<Arc<omsi_vehicle::Hof>> {
    let key = (dir.to_path_buf(), name.trim().to_ascii_lowercase());
    if let Some(h) = cache.get(&key) {
        return h.clone();
    }
    // (through the content file system: the bus may be in an archive, and a mod may add
    // depot files to a stock bus folder)
    let mut found = omsi_vehicle::hof::depot_in(dir, name);
    if found.is_none() {
        // a mod bus brings only the depot of the map it was made on: the map's depot as
        // another vehicle folder has it (`omsi_vehicle::hof::depot_anywhere`)
        found = omsi_vehicle::hof::depot_anywhere(name);
        match &found {
            Some(h) => log::info!(
                "{} has no depot file '{name}'; using {}",
                dir.display(),
                h.path.display()
            ),
            None => log::debug!(
                "no depot file '{name}' next to {} or in any vehicle folder",
                dir.display()
            ),
        }
    }
    let h = found.map(Arc::new);
    cache.insert(key, h.clone());
    h
}

/// Is the ailists line `e` of `ty` the one the player's own bus is? The same vehicle file, a
/// fleet number or plate of the line that is the player's, and the paint of the line that
/// the player's bus wears (#3477): a depot bus drawn from that very line was the player's
/// bus a second time on the map, with its repaint and registration both. A line that only
/// shares the paint is the fleet's own livery and stays in the draw.
fn player_entry(
    player: Option<&crate::livery::PlayerLivery>,
    ty: &VehicleType,
    e: &omsi_map::DepotEntry,
) -> bool {
    let Some(mine) = player.filter(|p| p.is_bus_of(ty)) else {
        return false;
    };
    let paint = if e.paint.trim().is_empty() {
        ty.def.default_paint.as_str()
    } else {
        e.paint.trim()
    };
    if !mine.is_paint(paint) {
        return false;
    }
    // the plate the line gives the bus, as `choose` reads it
    let plate = if !e.registration.trim().is_empty() {
        e.registration.clone()
    } else if ty.def.registration_mode != 1 {
        ty.def.plate_of_number(e.number.trim())
    } else {
        String::new()
    };
    mine.is_number_or_plate(&e.number, &plate)
}

fn draw_number(
    group: &str,
    vehicles: &[DepotVehicle],
    k: usize,
    h: u64,
    player: Option<&crate::livery::PlayerLivery>,
    used_numbers: &HashSet<(String, String)>,
) -> usize {
    let nums = &vehicles[k].1;
    let start = ((h >> 21) % nums.len().max(1) as u64) as usize;
    let free = (0..nums.len())
        .map(|o| (start + o) % nums.len())
        .find(|&j| {
            !used_numbers.contains(&(group.to_string(), nums[j].number.trim().to_string()))
                && !player_entry(player, &vehicles[k].0, &nums[j])
        });
    free.unwrap_or_else(|| {
        (0..nums.len())
            .map(|o| (start + o) % nums.len())
            .find(|&j| !player_entry(player, &vehicles[k].0, &nums[j]))
            .unwrap_or(start)
    })
}

#[cfg(test)]
mod tests {
    use super::super::Departure;
    use crate::livery::PlayerLivery;
    use std::sync::Arc;

    /// A vehicle type of its own file with no model and no scripts.
    fn vehicle(file: &str, default_paint: &str) -> crate::VehicleType {
        crate::VehicleType {
            def: omsi_vehicle::Vehicle {
                path: std::path::PathBuf::from(file),
                default_paint: default_paint.into(),
                ..Default::default()
            },
            model: Default::default(),
            model_dir: Default::default(),
            program: Default::default(),
            meshes: Vec::new(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: Vec::new(),
        }
    }

    fn entry(number: &str, registration: &str, paint: &str) -> omsi_map::DepotEntry {
        omsi_map::DepotEntry {
            number: number.into(),
            registration: registration.into(),
            paint: paint.into(),
            from: None,
            to: None,
        }
    }

    fn mine(paint: &str, number: &str, ident: &str) -> PlayerLivery {
        PlayerLivery {
            bus: "Vehicles/bus.bus".into(),
            paint: paint.into(),
            number: number.into(),
            ident: ident.into(),
        }
    }

    #[test]
    fn the_ailists_line_the_player_drives_is_not_drawn_again() {
        let ty = vehicle("Vehicles/bus.bus", "Standard");
        let player = mine("BVG Gelb", "1234", "B-V 1234");
        // (the player's own line: its fleet number, its plate and its paint)
        assert!(super::player_entry(
            Some(&player),
            &ty,
            &entry("1234", "B-V 1234", "BVG Gelb")
        ));
        // (whichever of the two tells it: the plate of the line alone is enough)
        assert!(super::player_entry(
            Some(&player),
            &ty,
            &entry("1234", "", "BVG Gelb")
        ));
        // (its paint on another fleet number is the depot's own livery, and stays)
        assert!(!super::player_entry(
            Some(&player),
            &ty,
            &entry("5678", "B-V 5678", "BVG Gelb")
        ));
        // (the player's plate in another paint is another bus of the depot)
        assert!(!super::player_entry(
            Some(&player),
            &ty,
            &entry("1234", "B-V 1234", "BVG Rot")
        ));
        // (and another vehicle file has its own fleet)
        assert!(!super::player_entry(
            Some(&player),
            &vehicle("Vehicles/other.bus", "Standard"),
            &entry("1234", "B-V 1234", "BVG Gelb")
        ));
        // (nobody driving: every line is free)
        assert!(!super::player_entry(
            None,
            &ty,
            &entry("1234", "B-V 1234", "BVG Gelb")
        ));
    }

    #[test]
    fn a_line_without_a_repaint_is_the_models_own_paint() {
        let ty = vehicle("Vehicles/bus.bus", "Standard");
        let player = mine("Standard", "1234", "B-V 1234");
        assert!(super::player_entry(
            Some(&player),
            &ty,
            &entry("1234", "B-V 1234", "")
        ));
        assert!(!super::player_entry(
            Some(&player),
            &ty,
            &entry("1234", "B-V 1234", "BVG Gelb")
        ));
    }

    #[test]
    fn a_bus_on_the_road_keeps_its_number_even_if_the_day_is_fully_booked() {
        let ty = Arc::new(vehicle("Vehicles/bus.bus", "Standard"));
        let world = crate::world_data::WorldData::default();
        let mut sim = super::ScheduleSim::new(
            std::path::Path::new(""),
            &world,
            &crate::SimClock::default(),
        );
        sim.departures.push(Departure {
            time: 0.0,
            trip: 0,
            profile: 0,
            line: "7".into(),
            ai_group: "depot".into(),
            tour: "1".into(),
            mask: 1023,
            spawned: false,
            one_off: false,
            yesterday: false,
        });
        let entries = vec![entry("1234", "B-V 1234", ""), entry("5678", "B-V 5678", "")];
        for e in &entries {
            sim.used_numbers.insert(("depot".into(), e.number.clone()));
        }
        sim.depots.insert("depot".into(), vec![(ty, entries, None)]);
        sim.tour_vehicle.insert(sim.tour_key(0), (0, 0));
        let scheduled = sim.choose(0, &world).unwrap();
        assert_eq!(scheduled.number.unwrap().0, "1234");
        let active = |_: &crate::VehicleType, n: &str| n == "1234";
        let choice = sim.choose_available(0, &world, active).unwrap();
        assert_eq!(choice.number.unwrap(), ("5678".into(), "B-V 5678".into()));
        assert_eq!(sim.choose(0, &world).unwrap().number.unwrap().0, "5678");
        let full = sim.choose_available(0, &world, |_, _| true).unwrap();
        assert_eq!(full.number.unwrap().0, "5678");
        sim.set_player_bus(Some(mine("Standard", "1234", "B-V 1234")));
        let kept = sim.choose_available(0, &world, |_, n| n == "5678").unwrap();
        assert_eq!(kept.number.unwrap().0, "5678");
    }

    #[test]
    fn a_cached_tour_does_not_keep_the_players_livery_after_boarding() {
        let mut ty = vehicle("Vehicles/bus.bus", "Standard");
        ty.paint_schemes = vec![
            crate::vehicle::PaintScheme {
                name: "BVG Gelb".into(),
                ..Default::default()
            },
            crate::vehicle::PaintScheme {
                name: "BVG Rot".into(),
                ..Default::default()
            },
        ];
        let ty = Arc::new(ty);
        let world = crate::world_data::WorldData::default();
        let mut sim = crate::timetable_run::sim::ScheduleSim::new(
            std::path::Path::new(""),
            &world,
            &crate::SimClock::default(),
        );
        sim.vehicle_seed = 0;
        sim.departures.push(Departure {
            time: 0.0,
            trip: 0,
            profile: 0,
            line: "7".into(),
            ai_group: "depot".into(),
            tour: "1".into(),
            mask: 1023,
            spawned: false,
            one_off: false,
            yesterday: false,
        });
        let start = ((sim.tour_key(0) >> 21) % 2) as usize;
        let mine_line = entry("1234", "B-V 1234", "BVG Gelb");
        let other_line = entry("5678", "B-V 5678", "BVG Rot");
        let lines = if start == 0 {
            vec![mine_line, other_line]
        } else {
            vec![other_line, mine_line]
        };
        sim.depots.insert("depot".into(), vec![(ty, lines, None)]);

        let before = sim.choose(0, &world).unwrap();
        assert_eq!(before.number.as_ref().unwrap().0, "1234");
        assert_eq!(before.scheme, Some(0));

        sim.set_player_bus(Some(mine("BVG Gelb", "1234", "B-V 1234")));
        let after = sim.choose(0, &world).unwrap();
        assert_eq!(after.number.as_ref().unwrap().0, "5678");
        assert_eq!(after.number.as_ref().unwrap().1, "B-V 5678");
        assert_eq!(after.scheme, Some(1));

        sim.set_player_bus(Some(mine("BVG Rot", "5678", "B-V 5678")));
        let switched = sim.choose(0, &world).unwrap();
        assert_eq!(switched.number.as_ref().unwrap().0, "1234");
        assert_eq!(switched.number.as_ref().unwrap().1, "B-V 1234");
        assert_eq!(switched.scheme, Some(0));
    }
}
