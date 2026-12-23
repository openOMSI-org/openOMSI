//! The population around the player: where cars may appear and vanish unseen, putting
//! new ones on the road and taking far ones off.

use super::*;
use crate::scene::World;
use omsi_sim::ai_traffic::BASE_SPAWN_RADIUS;
use omsi_sim::ai_traffic::admission::{Budgets, Class, Denial, Retry, Verdict, decide_batch};
use omsi_sim::ai_traffic::control::Removal;

/// A car that gave up and has stood this long (s) held by nothing anybody can see goes even
/// in view (see `Traffic::populate_seen`).
pub(super) const PHANTOM_WAIT: f32 = 90.0;

const MAX_SPAWN_RADIUS: f64 = 800.0;
const BASE_TRAFFIC_TARGET: usize = 30;
const SPAWN_RADIUS_STEP: f64 = 80.0;
const STREET_SPAWNS_PER_PASS: usize = 8;
const STREET_DESPAWNS_PER_PASS: usize = 8;

fn population_radius(target: usize, current: f64, initial: bool) -> f64 {
    let scale = (target.max(BASE_TRAFFIC_TARGET) as f64 / BASE_TRAFFIC_TARGET as f64)
        .sqrt()
        .clamp(1.0, MAX_SPAWN_RADIUS / BASE_SPAWN_RADIUS);
    let wanted = BASE_SPAWN_RADIUS * scale;
    if initial {
        wanted
    } else {
        current + (wanted - current).clamp(-SPAWN_RADIUS_STEP, SPAWN_RADIUS_STEP)
    }
}

/// How many dormant cars may wake around one centre in this pass: a little over
/// the number asked for around that centre, less the cars already about it - and
/// outside the first population, a few a pass (see `wake_dormant`).
fn wake_budget(target: usize, active_near: usize, initial: bool) -> usize {
    let mut budget = ((target as f32 * 1.25).ceil() as usize).saturating_sub(active_near);
    if !initial {
        budget = budget.min(STREET_SPAWNS_PER_PASS);
    }
    budget
}

/// The centres to wake cars for, each with its own budget: the primary centre
/// first, then every LAN centre whose radius does not already lie around one
/// done - as `populate_lan_centers` keeps each player's share apart.
fn wake_centers(primary: DVec3, lan: &[DVec3], radius: f64) -> Vec<DVec3> {
    let mut done = vec![primary];
    for c in lan {
        if done.iter().any(|d| (*d - *c).truncate().length() < radius) {
            continue;
        }
        done.push(*c);
    }
    done
}

#[cfg(test)]
mod population_radius_tests {
    use super::*;

    #[test]
    fn higher_targets_cover_more_roads_without_a_radius_jump() {
        let standard = population_radius(30, BASE_SPAWN_RADIUS, false);
        let raised = population_radius(60, standard, false);
        assert_eq!(standard, BASE_SPAWN_RADIUS);
        assert_eq!(raised, standard + SPAWN_RADIUS_STEP);
        assert_eq!(
            population_radius(60, BASE_SPAWN_RADIUS, true),
            BASE_SPAWN_RADIUS * 2.0_f64.sqrt()
        );
        assert_eq!(
            population_radius(usize::MAX, BASE_SPAWN_RADIUS, true),
            MAX_SPAWN_RADIUS
        );
    }

    #[test]
    fn lowering_the_target_contracts_the_radius_gradually() {
        let radius = population_radius(30, MAX_SPAWN_RADIUS, false);
        assert_eq!(radius, MAX_SPAWN_RADIUS - SPAWN_RADIUS_STEP);
    }

    /// Each centre's wake budget is its own: the cars about another player must
    /// not eat into it (counted over the whole map, two centres at their target
    /// left no budget at all and the second went without wakes).
    #[test]
    fn every_centre_wakes_against_its_own_count() {
        assert_eq!(wake_budget(20, 20, true), 5);
        assert_eq!(wake_budget(20, 0, true), 25);
        assert_eq!(wake_budget(20, 25, true), 0);
        assert_eq!(wake_budget(20, 0, false), STREET_SPAWNS_PER_PASS);
        assert_eq!(wake_budget(0, 0, true), 0);
    }

    #[test]
    fn wake_centres_skip_a_radius_already_covered() {
        let primary = DVec3::ZERO;
        let lan = [
            DVec3::new(100.0, 0.0, 0.0),
            DVec3::new(1000.0, 0.0, 0.0),
            DVec3::new(1900.0, 0.0, 0.0),
        ];
        assert_eq!(
            wake_centers(primary, &lan, 500.0),
            [primary, lan[1], lan[2]]
        );
        assert_eq!(wake_centers(primary, &[], 500.0), [primary]);
    }
}

/// Ground height for an AI vehicle's wheels: the road surface (blended between raster
/// texels), else any surface, else the terrain.
pub(super) fn ai_ground(world: &World) -> Arc<dyn Fn(f64, f64) -> Option<f64> + Send + Sync> {
    let data = world.data.clone();
    Arc::new(move |x, y| {
        let tx = (x / omsi_map::tile_size()).floor() as i32;
        let ty = (y / omsi_map::tile_size()).floor() as i32;
        let lx = (x - tx as f64 * omsi_map::tile_size()) as f32;
        let ly = (y - ty as f64 * omsi_map::tile_size()) as f32;
        let d = data.peek();
        if let Some(h) = d
            .ground
            .surfaces
            .get(&(tx, ty))
            .and_then(|s| s.sample_road_smooth(lx, ly))
        {
            return Some(h as f64);
        }
        Some(d.ground.terrains.get(&(tx, ty))?.sample(lx, ly) as f64)
    })
}

/// The bare ground at a point (no roads, decks or platforms on it).
pub(super) fn terrain_height(world: &World, x: f64, y: f64) -> Option<f64> {
    let tx = (x / omsi_map::tile_size()).floor() as i32;
    let ty = (y / omsi_map::tile_size()).floor() as i32;
    let d = world.data.peek();
    let terrain = d.ground.terrains.get(&(tx, ty))?;
    Some(terrain.sample(
        (x - tx as f64 * omsi_map::tile_size()) as f32,
        (y - ty as f64 * omsi_map::tile_size()) as f32,
    ) as f64)
}

/// How deep under the ground at its own place a vehicle must be to come and go near the
/// camera (m, see `Traffic::hidden`): a tunnel's roof and the ground over it, not a cutting
/// or an underpass a few metres down.
const BURIED: f64 = 6.0;

/// How many lines of the map's `registrations.txt` a random vehicle tries for its free plate
/// before it takes the player's own plate after all (#3477).
const FREE_PLATE_TRIES: usize = 7;

/// Fleet number and plate of a random-traffic vehicle. The caller must put these into
/// `VehicleHost::initial_number` and `initial_ident` before making the instance: vehicle
/// scripts may copy `ident` into the string variable their plate texture reads in `{init}`,
/// and writing the strings after the instance was made left that texture blank (#3607).
fn ai_identity(
    ty: &omsi_sim::VehicleType,
    seed: u64,
    mut free_registration: impl FnMut(u64) -> Option<String>,
    mine: Option<&omsi_sim::livery::PlayerLivery>,
) -> (Option<String>, Option<String>) {
    let (mut number, mut ident) = (None, None);
    // A vehicle with a `[number]` list takes a number of it at random and the plate beside it,
    // else the plate its mode makes of the number (TRoadVehicleInst.virtual_11 at 0x7e7b51).
    // Step past the player's own number and plate (#3477), as the old draw after `{init}` did.
    let numbers = ty.def.numbers_with_plates();
    if !numbers.is_empty() {
        let at = (seed.rotate_left(29) % numbers.len() as u64) as usize;
        let (n, plate) = (0..numbers.len())
            .map(|k| &numbers[(at + k) % numbers.len()])
            .find(|(n, plate)| !mine.is_some_and(|p| p.is_number_or_plate(n, plate)))
            .unwrap_or(&numbers[at]);
        number = Some(n.clone());
        if ty.def.registration_mode != 1 {
            ident = Some(if plate.is_empty() {
                ty.def.plate_of_number(n)
            } else {
                plate.clone()
            });
        }
    }
    // A free plate is one of the map's registrations.txt, whether or not there is a number;
    // try further lines while the free one is the player's own (#3477).
    if ty.def.registration_mode == 1 {
        let mut seed = seed.rotate_left(17);
        let mut plate = free_registration(seed);
        for _ in 0..FREE_PLATE_TRIES {
            if !plate
                .as_deref()
                .is_some_and(|r| mine.is_some_and(|p| p.is_number_or_plate("", r)))
            {
                break;
            }
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            plate = free_registration(seed);
        }
        ident = plate;
    }
    (number, ident)
}

impl Traffic {
    /// Is a vehicle of radius `r` at `p` hidden from the viewer by buildings (or a hill)?
    /// Every line of sight to it must be: to its middle, to both ends whichever way it
    /// points and over its roof. A single line to the middle let a car come and go half
    /// out from behind a corner, in plain view.
    pub(super) fn occluded(&self, world: &World, v: &Viewer, p: DVec3, r: f64) -> bool {
        let rel = (p - v.pos).truncate();
        let across = if rel.length() > 1e-3 {
            DVec3::new(-rel.y, rel.x, 0.0).normalize()
        } else {
            DVec3::X
        };
        let along = DVec3::new(rel.x, rel.y, 0.0).normalize_or_zero();
        let reach = (r * 0.8).max(1.5);
        let mut targets = vec![
            p + DVec3::new(0.0, 0.0, 1.2),
            p + across * reach + DVec3::new(0.0, 0.0, 1.0),
            p - across * reach + DVec3::new(0.0, 0.0, 1.0),
            p - along * reach + DVec3::new(0.0, 0.0, 1.0),
        ];
        // the roof of a bus or a lorry shows over a wall a car hides behind
        if r > 4.0 {
            targets.push(p + DVec3::new(0.0, 0.0, 3.2));
        }
        targets.into_iter().all(|t| self.sight_blocked(world, v, t))
    }

    /// Is the line of sight from the viewer to the point `target` blocked by a building
    /// (or a hill)?
    pub(super) fn sight_blocked(&self, world: &World, v: &Viewer, target: DVec3) -> bool {
        let p = target;
        let blocker = match &self.sim.occluders {
            Some(c) => c.ray_blocker(v.pos, target, 2.5, 3.0),
            None => world
                .data
                .peek()
                .lists
                .collision
                .ray_blocker(v.pos, target, 2.5, 3.0),
        };
        if let Some(b) = blocker {
            if self.sim.debug_population {
                log::info!(
                    "  line of sight to ({:.0}, {:.0}) blocked by a box at ({:.1}, {:.1}) {:.1} x {:.1} m, z {:.1}..{:.1}",
                    p.x,
                    p.y,
                    b.center.x,
                    b.center.y,
                    b.half.x * 2.0,
                    b.half.y * 2.0,
                    b.z0,
                    b.z1
                );
            }
            return true;
        }
        // the ground between: a crest or an embankment
        for k in 1..8 {
            let t = k as f64 / 8.0;
            let q = v.pos.lerp(target, t);
            if let Some(g) = terrain_height(world, q.x, q.y) {
                if g > q.z + 0.5 {
                    if self.sim.debug_population {
                        log::info!(
                            "  line of sight to ({:.0}, {:.0}) blocked by the ground at ({:.0}, {:.0}): {:.1} over {:.1}",
                            p.x,
                            p.y,
                            q.x,
                            q.y,
                            g,
                            q.z
                        );
                    }
                    return true;
                }
            }
        }
        false
    }

    /// May a vehicle be put on the road at `p` without the player seeing it appear? A
    /// timetable bus asks this before it spawns mid-route.
    pub fn may_appear(&self, world: &World, p: DVec3) -> bool {
        self.sim.initial || self.hidden(world, p, 8.0)
    }

    /// The world is still being built (the first populate, the first seconds): vehicles
    /// may be put anywhere.
    pub fn loading_phase(&self) -> bool {
        self.sim.initial || self.sim.time < 2.0
    }

    /// Could the player not see a vehicle (radius `r`) at `p` appear or vanish? Never close
    /// by: mirrors, a turn of the head and the gaps between houses see what is near,
    /// whatever the collision boxes say (a bus let appear 40 m away behind a box that stood
    /// for a building with a gateway in it was seen popping up in the middle of the street).
    /// Within `NEAR_HIDE` only behind a building or the ground, wherever the camera looks -
    /// the mirrors look back, and the head turns: buses appeared 160 m behind the player
    /// in plain sight of the mirrors, and a bus waiting at the edge of the loaded route
    /// vanished beside the player's bus because the camera was looking ahead. Further off:
    /// beyond what is drawn, out of the picture, or behind something (`Viewer::hides`). A
    /// LAN host asks it of every other player's bus too (`TrafficSim::unseen`).
    ///
    /// Deep underground is the one exception close by: a vehicle at least `BURIED` under the
    /// ground at its own place, with the ground in every line of sight to it, may come and
    /// go however near the camera is - Städtedreieck's AmpelKI buses run on a track some
    /// 10 m under the Bergerplatz crossing to stand on its detectors, and kept back while the
    /// player stood at the crossing, the night program never came. Only for an eye that is
    /// itself above the ground: one in the same tunnel has the ground over every point of
    /// its line of sight as well, and would let cars come and go in front of it.
    pub fn hidden(&self, world: &World, p: DVec3, r: f64) -> bool {
        if self.sim.unseen(p, r, |v| self.occluded(world, v, p, r)) {
            return true;
        }
        let under = |q: DVec3, depth: f64| {
            terrain_height(world, q.x, q.y).is_some_and(|g| q.z + depth <= g)
        };
        under(p, BURIED)
            && self.sim.every_eye(|v| {
                v.hides_buried(p, r, || under(v.pos, 0.0), || self.occluded(world, v, p, r))
            })
    }

    /// Whether nobody can see any car of `car` (`r`: the leading vehicle's radius; a
    /// coupled car's is half its length). The Interzonen train at Spandau Hbf, judged by its
    /// engine alone, vanished as the engine went behind a building, its coaches in view.
    fn out_of_sight(
        &self,
        world: &World,
        car: &omsi_sim::ai_traffic::model::AiCar,
        r: f64,
    ) -> bool {
        if !self.hidden(world, car.vehicle.position, r) {
            return false;
        }
        for part in &car.vehicle.trailers {
            let reach = part
                .ty
                .def
                .bounding_box
                .map_or(r, |bb| 0.5 * f64::from(bb[1]))
                .max(2.0);
            if !self.hidden(world, part.position, reach) {
                return false;
            }
        }
        true
    }

    /// The vehicle at `p` on `lane` stands over a tile the map does not have, while the
    /// lane's own tile is loaded: its ground is missing for good, not unloaded.
    fn over_missing_tile(&self, world: &World, lane: usize, p: DVec3) -> bool {
        let size = omsi_map::tile_size();
        let Some(key) = self.sim.net.lanes.get(lane).and_then(|l| l.key) else {
            return false;
        };
        let under = [p.x, p.y].map(|c| (c / size).floor() as i32);
        let centre = |t: (i32, i32)| ((f64::from(t.0) + 0.5) * size, (f64::from(t.1) + 0.5) * size);
        ground_missing_for_good(
            Some(key.tile),
            (under[0], under[1]),
            |t| world.has_tile(t),
            |t| {
                let (x, y) = centre(t);
                world.has_ground(x, y)
            },
        )
    }

    /// Spawn cars until `target` are within `spawn_radius` of `center`; despawn far ones.
    pub fn populate(&mut self, world: &World, center: DVec3) {
        self.populate_seen(world, center, None);
    }

    /// Keep the population around the player: cars are taken off only where nobody sees
    /// it (far away and out of view, or behind a building), and new ones appear only there.
    /// `facing` (a unit vector) stands in for the viewer when none has been set.
    pub fn populate_seen(&mut self, world: &World, center: DVec3, facing: Option<DVec3>) {
        if self.sim.mirror {
            return;
        }
        self.sim.spawn_radius =
            population_radius(self.sim.target, self.sim.spawn_radius, self.sim.initial);
        if self.sim.viewer.is_none() {
            if let Some(f) = facing {
                self.sim.viewer = Some(Viewer {
                    pos: center,
                    forward: f,
                    tan_x: 1.2,
                    tan_y: 0.6,
                    range: VISIBLE_RANGE,
                    min_size: 0.0,
                    max_dist: 0.0,
                    fov: 1.0,
                });
            }
        }
        let far = self.sim.spawn_radius * DESPAWN_FACTOR;
        self.send_police(world);
        self.advance_dormant();
        // the cars somebody stands behind
        let queued: std::collections::HashSet<u64> = self
            .sim
            .cars
            .iter()
            .filter(|c| c.stopped > 5.0)
            .filter_map(|c| c.lead_car)
            .collect();
        let mut i = 0;
        let mut off_ground = 0usize;
        let mut asleep = 0usize;
        while i < self.sim.cars.len() {
            let c = &self.sim.cars[i];
            let p = c.vehicle.position;
            // (the nearest player: a LAN host keeps the traffic around the others too)
            let dist = self
                .lan_centers
                .iter()
                .fold((p - center).length(), |d, o| d.min((p - *o).length()));
            // every car on the road or the rails whose ground has been unloaded goes: the
            // lanes stay in the network when their tile goes, but nothing may drive over
            // ground that is not there (tiles only go well beyond the view, timetable buses
            // included; their trips come back with the tiles)
            let flying = self
                .net
                .lanes
                .get(c.state.lane)
                .map(|l| l.kind == LaneKind::Air)
                .unwrap_or(false);
            // (not where its lane, of a loaded tile, reaches over a tile the map does not
            // have: Gerolstein's railway north of the station spans three missing tiles, and
            // the S5 vanished just before the station)
            let unloaded = (!flying
                && !world.has_ground(p.x, p.y)
                && !self.over_missing_tile(world, c.state.lane, p))
                || !self.sim.lives_at(p, LIVE_SLACK);
            off_ground += unloaded as usize;
            let random = !c.is_bus() || c.gone;
            let r = (c.state.length as f64 * 0.5).max(2.0);
            // standing at the end of the network (the map's edge): Omsi.exe never lets a
            // random car stand there - once 0x71dc9c finds no next segment (0x612e10) its
            // segment stays -1 and 0x6fe3fc deletes it the same frame (0x703bb0); a bus
            // that gave up goes once out of sight, or too far off for the renderer to draw it
            let at_end = c.gone
                && c.stopped > if c.is_bus() { 20.0 } else { 0.5 }
                && c.state.route.is_empty()
                && self.sim.net.lanes[c.state.lane].next.is_empty();
            // (the other players of a LAN session look too)
            let from_eye = self.sim.nearest_eye(p).unwrap_or(dist);
            // a timetable bus waiting where the loaded part of its route ends
            let at_edge = c.route_open()
                && c.state.speed < 0.1
                && c.state.route.last() == Some(&c.state.lane)
                && c.state.s > self.sim.net.lanes[c.state.lane].length() - 25.0;
            // a random car still on its way that goes out of range sleeps instead (see
            // `DormantCar`); only one whose trip is over leaves the map
            let sleeps_instead = random
                && !c.gone
                && !c.is_bus()
                && self
                    .sim
                    .net
                    .lanes
                    .get(c.state.lane)
                    .map(|l| l.kind == LaneKind::Street)
                    .unwrap_or(false);
            let loose = c.body.is_loose();
            let remove = if unloaded {
                true
            } else if loose || self.sim.police.on_call(c.id) {
                false
            } else if at_edge {
                // (its trip comes back with the tiles; kept until nobody saw it, a bus stood
                // with its passengers at the far end of a straight road for good)
                self.out_of_sight(world, c, r)
                    || (c.stopped > 8.0 && from_eye > 180.0)
                    || c.stopped > 150.0
            } else if !random {
                // a timetable bus standing for minutes away from its stops and lights is in a
                // jam that does not clear: it goes once nobody sees it, as one at the edge
                // (kept for good, the jam behind it never cleared)
                c.is_bus()
                    && stuck_in_jam(
                        c.stopped,
                        c.at_station(),
                        c.light_hold,
                        c.trip_done(),
                        || from_eye > 40.0 || self.out_of_sight(world, c, r),
                    )
            } else if at_end
                && (!c.is_bus()
                    || self.out_of_sight(world, c, r)
                    || (c.stopped > 8.0 && from_eye > 180.0)
                    || c.stopped > 150.0
                    || (c.stopped > 25.0 && queued.contains(&c.id) && from_eye > 25.0))
            {
                // (and in view too once others wait behind it: a fire engine at the end of a
                // dead-end street held a queue of fourteen cars for two and a half minutes)
                // (taken at once it vanished in plain view 300 m ahead; but a car kept
                // until nobody could see it stood for good at the end of a long straight
                // road in view, and the queue behind it - timetable buses with their
                // passengers among them - never moved again)
                true
            } else if c.gone || dist > far {
                // in plain view a car stays until the renderer leaves it out anyway, and
                // close by (the mirrors, a turn of the head) it stays in any case
                // (one that gave up in a gridlock goes after four minutes even in view,
                // unless right beside the viewer: kept until nobody saw it, a jam at a
                // junction the player watched never cleared; and one held for a minute and
                // a half by nothing anybody can see - no car, bus or light in front of it,
                // nobody it gives way to - goes then: whatever held it, it stood against
                // an invisible wall with the traffic queued up behind it for as long as the
                // player looked)
                (dist > VISIBLE_RANGE * 1.3 && from_eye > NEAR_HIDE)
                    || self.out_of_sight(world, c, r)
                    || (c.gone && c.stopped > 240.0 && from_eye > 40.0)
                    || (c.gone
                        && c.progress.1 > PHANTOM_WAIT
                        && matches!(c.why.0, "" | "parked" | "people")
                        && from_eye > 25.0)
            } else {
                false
            };
            if remove && loose {
                let c = self.sim.leave_scene(i);
                self.drop_sounds(c.id);
                self.events.push(TrafficEvent::Released { id: c.id });
            } else if remove && sleeps_instead && !at_end {
                // (a car whose ground has gone sleeps at once; only those far away wait
                // their turn, a few a pass)
                if unloaded || asleep < STREET_DESPAWNS_PER_PASS {
                    let id = self.sim.put_to_sleep(i);
                    asleep += 1;
                    self.drop_sounds(id);
                    self.events.push(TrafficEvent::Released { id });
                } else {
                    i += 1;
                }
            } else if remove {
                let cause = if unloaded || at_edge {
                    Removal::Unloaded
                } else {
                    Removal::Finished
                };
                let c = self.sim.take_off(i, cause);
                if c.is_bus() && (unloaded || at_edge) {
                    self.sim.removed_scheduled.push(c.id);
                }
                if self.sim.debug_population {
                    let v = self.sim.viewer;
                    log::info!(
                        "population t={:.1}: car {} removed at ({:.0}, {:.0}), {:.0} m from the player, in frame {}, behind a building {}, {}",
                        self.sim.time,
                        c.id,
                        p.x,
                        p.y,
                        dist,
                        v.map(|v| v.frames(p, r)).unwrap_or(false),
                        v.map(|v| self.occluded(world, &v, p, r)).unwrap_or(false),
                        if c.gone { "finished" } else { "far away" }
                    );
                }
                self.drop_sounds(c.id);
                self.events.push(TrafficEvent::Released { id: c.id });
            } else {
                i += 1;
            }
        }
        if off_ground > 0 && omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
            log::info!("traffic: {off_ground} vehicles taken away with the tiles under them");
        }
        if (asleep > 0 || !self.sim.dormant.is_empty()) && self.sim.debug_population {
            log::info!(
                "population t={:.1}: {asleep} cars went out of range and drive on unseen; {} on the map out of range, {} in range",
                self.sim.time,
                self.sim.dormant.len(),
                self.sim.cars.len()
            );
        }
        if self.sim.types.is_empty() || self.sim.net.lanes.is_empty() {
            self.sim.initial = false;
            return;
        }
        // made only for the lights: nothing new while the target is 0, but the cars of a
        // target raised and lowered again go as they do anywhere (returning before the loop
        // above, they stood at the map's edge and drove over unloaded tiles for good)
        if self.sim.lights_only && self.sim.target == 0 {
            return;
        }
        // aircraft: a few on the flight paths, independent of the street target
        let has_air = self.sim.types.iter().any(|t| t.2 == LaneKind::Air);
        // the map's traffic density by hour (and group) scales the street traffic ...
        let density = self.street_density();
        // ... and so does how much road there is around: the same number of cars looks
        // empty on a six-lane Berlin junction and crowded on a village lane, so the count
        // asked for is per a neighbourhood of about 250 lanes; and as Omsi spawns on each
        // path at a rate of its [rule] trafficdensity, paths of low density bring fewer cars
        // and those of density 0 (or kept clear of cars) none
        let near_density: Vec<f32> = self
            .sim
            .net
            .lanes_starting_near(center, self.sim.spawn_radius)
            .into_iter()
            .map(|i| &self.sim.net.lanes[i])
            .filter(|l| {
                l.kind == LaneKind::Street
                    && l.points
                        .first()
                        .map(|p| (*p - center).length() < self.sim.spawn_radius)
                        .unwrap_or(false)
            })
            .map(|l| {
                if l.no_cars {
                    0.0
                } else {
                    l.density.clamp(0.0, 4.0)
                }
            })
            .collect();
        // (the jam around this player only: each LAN player's share has its own)
        let street_target = (self.sim.target as f32
            * density
            * road_scale(&near_density, self.sim.spawn_radius)
            * self.sim.congestion_scale_at(center, self.sim.spawn_radius))
        .round()
        .max(0.0) as usize;
        // the cars that come into range again, where they have got to
        self.wake_dormant(world, center);
        // the whole map's population: as dense as around the player, on every street the
        // map has shown so far (sleeping where the player is not)
        self.fill_map(center, street_target);
        for (kind, target) in [
            (LaneKind::Street, street_target),
            (LaneKind::Air, if has_air { 3 } else { 0 }),
        ] {
            // Count only cars in the neighbourhood currently being populated: cars in the
            // despawn halo must not leave the streets near the player short of traffic.
            if kind == LaneKind::Street {
                self.sim.count_near = Some((center, self.sim.spawn_radius));
            }
            self.populate_kind(world, center, kind, target);
        }
        self.populate_lan_centers(world, center);
        if !self.sim.initial {
            self.pull_out_parked(world, center);
            self.park_in(world, center);
        }
        if self.sim.debug_population {
            let a = &self.sim.admission;
            log::info!(
                "population t={:.1}: street target {street_target}, {} cars, {} dormant; admission: {} admitted, refused {:?}, retried {:?}, {} waiting; removals {:?}",
                self.sim.time,
                self.sim.cars.len(),
                self.sim.dormant.len(),
                a.admitted,
                a.denied,
                a.retried,
                a.len(),
                self.sim.removals
            );
        }
        self.sim.initial = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn populate_kind(
        &mut self,
        world: &World,
        center: DVec3,
        kind: LaneKind,
        target: usize,
    ) {
        let radius = if kind == LaneKind::Air {
            self.sim.spawn_radius * 6.0
        } else {
            self.sim.spawn_radius
        };
        // the pieces of lane within the radius, wherever their lanes start (#3518), 3 m off
        // either end of the lane
        let nearby: Vec<(usize, f32, f32)> = self
            .sim
            .net
            .lane_spans_within(center, radius)
            .into_iter()
            .map(|(i, a, b)| (i, a.max(3.0), b.min(self.sim.net.lanes[i].length() - 3.0)))
            .filter(|&(_, a, b)| b > a)
            .collect();
        // candidate lanes of this kind near the centre
        let pick = |through: bool| -> Vec<(usize, f32, f32, f32)> {
            nearby
                .iter()
                .map(|&(i, a, b)| (i, &self.sim.net.lanes[i], a, b))
                .filter(|(_, l, ..)| l.kind == kind && l.length() > 8.0)
                // lanes the map keeps clear of cars, and those whose [rule] trafficdensity is
                // zero, are not spawned on at all; a lower density makes a lane that much less
                // likely to be picked
                .filter(|(_, l, ..)| !l.no_cars && l.density > 0.0)
                // nor, where there are others, lanes that end the network just ahead (the car
                // would only drive into the end and wait there to be taken away)
                .filter(|(i, ..)| {
                    !through
                        || kind != LaneKind::Street
                        || self
                            .net
                            .reach
                            .get(*i)
                            .map(|r| *r >= omsi_sim::traffic::DEAD_END)
                            .unwrap_or(true)
                })
                // as many cars on a lane as metres of it in range (times its density):
                // counted per lane, the many short lanes of a junction drew the cars into the
                // town's tangles and left the long roads between them empty
                .map(|(i, l, a, b)| (i, a, b, (b - a) * l.density.clamp(0.05, 4.0)))
                .collect::<Vec<(usize, f32, f32, f32)>>()
        };
        let mut candidates = pick(true);
        if candidates.is_empty() {
            candidates = pick(false);
        }
        if candidates.is_empty() {
            return;
        }
        let mut acc = 0.0f32;
        let cumulative: Vec<f32> = candidates
            .iter()
            .map(|c| {
                acc += c.3;
                acc
            })
            .collect();
        let total_w = acc.max(1e-3);
        let counted_near = self.sim.count_near.take();
        // (a car that has given up counts while it is still on the road: left out, every
        // car that gave up in a jam was replaced at once while it still stood there, the
        // new ones queued up behind it and gave up in their turn, and on Spandau the 180
        // cars asked for grew to 550 within half an hour, the town locked solid)
        let unscheduled = self
            .cars
            .iter()
            .filter(|c| {
                !c.is_bus()
                    && counted_near
                        .map(|(p, r)| (c.vehicle.position - p).length() < r)
                        .unwrap_or(true)
                    && self
                        .net
                        .lanes
                        .get(c.state.lane)
                        .map(|l| l.kind == kind)
                        .unwrap_or(false)
            })
            .count();
        let want = target.saturating_sub(unscheduled);
        let class = if kind == LaneKind::Air {
            Class::Aircraft
        } else {
            Class::Street
        };
        let now = self.sim.time;
        let generation = self.sim.lanes_generation;
        self.sim.admission.new_network(generation);
        // (the first population, the world as it loads, fills the roads at once: a few
        // rounds of requests, each a pass of its own)
        let rounds = if self.sim.initial { 16 } else { 1 };
        let mut placed = 0;
        for _ in 0..rounds {
            let want_now = want.saturating_sub(placed);
            let before = placed;
            // the requests: places along the lanes near the centre, as many as metres of lane
            // (times its density), as many as one pass looks at whatever the number wanted (in
            // open country most places are in sight: a few asked for a car or two found none,
            // and the count lagged), none at a place being left alone after its refusals
            // (`admission`)
            let (mut asked, mut attempts) = (0, 0);
            if self.sim.initial {
                self.sim.admission.forget_refusals();
            }
            // (one pass's worth waiting at most: what waits is looked at first)
            let ask = omsi_sim::ai_traffic::admission::EXAMINE_PER_PASS
                .saturating_sub(self.sim.admission.waiting(class));
            while want_now > 0
                && asked < ask
                && attempts < omsi_sim::ai_traffic::admission::EXAMINE_PER_PASS * 12
            {
                attempts += 1;
                let x = self.rand_f() as f32 * total_w;
                let (lane, a, b, _) = candidates[cumulative
                    .partition_point(|&c| c < x)
                    .min(candidates.len() - 1)];
                let s = a + self.rand_f() as f32 * (b - a);
                let (p, heading) = self.sim.net.lanes[lane].at(s);
                if (p - center).length() < 40.0 {
                    continue; // not right next to the player
                }
                // not into a car parked in the lane
                if self.parked.get(&lane).is_some_and(|l| {
                    l.iter()
                        .any(|&(ps, lat)| (ps - s).abs() < 8.0 && lat.abs() < 1.5)
                }) {
                    continue;
                }
                match self
                    .sim
                    .admission
                    .submit(now, class, (lane, s), (p, heading as f64), None)
                {
                    Ok(_) => asked += 1,
                    Err(Denial::QueueFull) => break,
                    Err(_) => {}
                }
            }
            let mut budgets = Budgets::default();
            let pass_budget = if kind == LaneKind::Street && !self.sim.initial {
                want_now.min(STREET_SPAWNS_PER_PASS)
            } else {
                want_now
            };
            budgets.set(class, Some(pass_budget));
            let host = !self.sim.mirror;
            let initial = self.sim.initial;
            let mut admission = std::mem::take(&mut self.sim.admission);
            let mut types: HashMap<u64, Arc<VehicleType>> = HashMap::new();
            // (the lanes' cars counted once for the pass, those admitted in it added)
            let mut occupied = if kind == LaneKind::Street {
                self.sim.lane_populations()
            } else {
                Vec::new()
            };
            let admitted = admission.pass_for(Some(class), now, host, &mut budgets, |r| {
                // nobody may see it appear (the first population is the world as it loads)
                if kind == LaneKind::Street
                    && !initial
                    && !self.far_off(r.pos)
                    && !self.may_appear(world, r.pos)
                {
                    return Verdict::Retry(Retry::Visible);
                }
                if kind == LaneKind::Street
                    && !self
                        .sim
                        .lane_has_room(r.lane, occupied.get(r.lane).copied().unwrap_or(0))
                {
                    return Verdict::Deny(Denial::LaneFull);
                }
                // nor where something stands, or drives up so close it would have to brake hard
                if !self.sim.spawn_gap(r.pos) {
                    return Verdict::Retry(Retry::NoGap);
                }
                // only on loaded ground (a lane's tile may have gone again)
                if (kind != LaneKind::Air && !world.has_ground(r.pos.x, r.pos.y))
                    || !self.sim.lives_at(r.pos, 1.0)
                {
                    return Verdict::Deny(Denial::NoGround);
                }
                // (a lane may carry none of the groups that drive now)
                let Some(ty) = self.pick_type(kind, Some(r.lane)) else {
                    return Verdict::Deny(Denial::NoPath);
                };
                // (nor onto the rear section of an articulated bus, nor the player's bus)
                if kind != LaneKind::Air && !self.spawn_clear(&ty, r.pos, r.heading) {
                    return Verdict::Retry(Retry::NoGap);
                }
                types.insert(r.ticket, ty);
                if let Some(n) = occupied.get_mut(r.lane) {
                    *n += 1;
                }
                Verdict::Admit
            });
            self.sim.admission = admission;
            for r in admitted {
                let Some(ty) = types.remove(&r.ticket) else {
                    continue;
                };
                let seed = self.rand();
                self.create_car(
                    world, center, kind, r.lane, r.s, ty, seed, None, None, None, None,
                );
                placed += 1;
            }
            if placed == before {
                break;
            }
        }
    }

    pub(super) fn far_off(&self, p: DVec3) -> bool {
        self.sim
            .nearest_eye(p)
            .is_none_or(|d| d > omsi_sim::ai_traffic::viewer::NEAR_HIDE)
    }

    /// The cars out of range that have come near again take their bodies back - where
    /// nobody sees it happen, in the order they went to sleep, up to a little over the
    /// number asked for around each centre they have come near (the player's, and
    /// every other LAN player's apart from the others); one whose ground is not
    /// loaded stays asleep, and none wakes onto another (`admission::decide_batch`).
    pub(super) fn wake_dormant(&mut self, world: &World, center: DVec3) {
        if self.sim.dormant.is_empty() || self.sim.mirror {
            return;
        }
        let centers = wake_centers(center, &self.sim.lan_centers, self.sim.spawn_radius);
        for c in centers {
            // per-center density-scaled target: each LAN centre gets its own share
            // based on the road density around it, not the primary centre's
            let near_density: Vec<f32> = self
                .sim
                .net
                .lanes_starting_near(c, self.sim.spawn_radius)
                .into_iter()
                .map(|i| &self.sim.net.lanes[i])
                .filter(|l| {
                    l.kind == LaneKind::Street
                        && l.points
                            .first()
                            .map(|p| (*p - c).length() < self.sim.spawn_radius)
                            .unwrap_or(false)
                })
                .map(|l| {
                    if l.no_cars {
                        0.0
                    } else {
                        l.density.clamp(0.0, 4.0)
                    }
                })
                .collect();
            let center_target = (self.sim.target as f32
                * self.street_density()
                * road_scale(&near_density, self.sim.spawn_radius)
                * self.sim.congestion_scale_at(c, self.sim.spawn_radius))
            .round()
            .max(0.0) as usize;
            // (those that gave up and still stand on the road count, see `populate_kind`)
            let active = self
                .sim
                .cars
                .iter()
                .filter(|car| {
                    !car.is_bus()
                        && (car.vehicle.position - c).truncate().length() < self.sim.spawn_radius
                })
                .count();
            let budget = wake_budget(center_target, active, self.sim.initial);
            if budget == 0 {
                continue;
            }
            let requests = self.sim.wake_requests(&[c], self.sim.spawn_radius);
            let mut budgets = Budgets::default();
            budgets.set(Class::Dormant, Some(budget));
            // (a woken car is counted on its lane already: the lane may be full, not over)
            let populations = self.sim.lane_populations();
            let verdicts = decide_batch(&requests, &mut budgets, |r| {
                let p = r.pos;
                if !world.has_ground(p.x, p.y) || !self.sim.lives_at(p, 1.0) {
                    return Verdict::Deny(Denial::NoGround);
                }
                if !self
                    .sim
                    .lane_capacity(r.lane)
                    .is_some_and(|cap| populations.get(r.lane).copied().unwrap_or(0) <= cap)
                {
                    return Verdict::Deny(Denial::LaneFull);
                }
                // (as a new car: never close by, where the mirrors and a turn of the head see
                // it - woken out of the picture 30-60 m from the bus, a car came into being in
                // the mirror or just round the corner)
                if !self.far_off(p) && !self.may_appear(world, p) {
                    return Verdict::Retry(Retry::Visible);
                }
                let Some(d) = self.sim.dormant.iter().find(|d| Some(d.id) == r.dormant) else {
                    return Verdict::Deny(Denial::NoPath);
                };
                if !self.sim.spawn_gap(p) || !self.spawn_clear(&d.ty, p, r.heading) {
                    return Verdict::Retry(Retry::NoGap);
                }
                Verdict::Admit
            });
            for (r, v) in requests.iter().zip(verdicts) {
                if v != Verdict::Admit {
                    continue;
                }
                let Some(d) = r.dormant.and_then(|id| self.sim.unregister_dormant(id)) else {
                    continue;
                };
                self.create_car(
                    world,
                    c,
                    d.kind,
                    d.lane,
                    d.s,
                    d.ty,
                    d.seed,
                    Some(d.scheme),
                    Some(d.id),
                    Some(d.speed),
                    None,
                );
            }
        }
    }

    /// Put a random car of type `ty` on `lane` at `s` metres into it and return its id:
    /// `scheme` Some = that paint scheme (a car coming back from out of range keeps its
    /// looks), `id` Some = that id, `speed` Some = at about that speed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_car(
        &mut self,
        world: &World,
        center: DVec3,
        kind: LaneKind,
        lane: usize,
        s: f32,
        ty: Arc<VehicleType>,
        seed: u64,
        scheme: Option<Option<usize>>,
        id: Option<u64>,
        speed: Option<f32>,
        bus: Option<BusSetup>,
    ) -> u64 {
        let mut host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
        host.font_lib = Some(world.fonts.clone());
        if let Some(environment) = &self.script_environment {
            host.apply_ai_globals(&environment.values);
            environment.apply_road(&mut host);
        }
        if let Some(b) = &bus {
            host.hof = b.hof.clone();
            b.timetable.install(&mut host, b.stops.first());
        }
        // (a bus of the random traffic: a depot file for its displays, #3631)
        let traffic_hof = bus
            .is_none()
            .then(|| self.traffic_bus_hof(world, &ty))
            .flatten();
        if traffic_hof.is_some() {
            host.hof = traffic_hof.clone();
        }
        // random paint scheme / advert (its number there for the scripts' {init})
        let scheme = match scheme {
            Some(s) => s,
            None if ty.paint_schemes.is_empty() => None,
            None => self.sim.ai_scheme(&ty, seed >> 8),
        };
        host.paint_scheme = Some(scheme);
        // The number and plate must be there before the script VM runs `{init}` (#3607): many
        // packs copy `ident` into the string variable their number-plate texture reads there.
        // (not the number and plate the player's own bus of this file shows, #3477)
        let mine = self.sim.player_livery.as_ref().filter(|p| p.is_bus_of(&ty));
        let (number, ident) = match bus.as_ref().and_then(|b| b.number.clone()) {
            Some((num, reg)) => (Some(num), Some(reg)),
            None => ai_identity(&ty, seed, |s| world.free_registration(s), mine),
        };
        host.initial_number = number;
        host.initial_ident = ident;
        let mut vehicle = VehicleInstance::new(ty.clone(), host);
        // aircraft keep the height of their flight path: a ground sampler would pull
        // them down onto the streets
        vehicle.ground = if kind == LaneKind::Air {
            None
        } else {
            Some(ai_ground(world))
        };
        // and what its wheels stand on, asked as the player's are (see `AiBody::settle`); a
        // coupled part (an articulated bus's rear, a lorry's trailer) asks it too, with the
        // height it is at - the plain sampler gave it the deck of a bridge over its road
        // (`OMSI_AI_WAY_ONLY=1`: on the way and the plain sampler, as before - A/B runs)
        vehicle.contact = (kind == LaneKind::Street && !omsi_cfg::flags::OMSI_AI_WAY_ONLY.is_set())
            .then(|| {
                std::sync::Arc::new(crate::scene::LiveGround(world.data.clone()))
                    as std::sync::Arc<dyn omsi_sim::rigid::Ground>
            });
        vehicle.apply_paint_vars(scheme);
        // (its renders, and those of the parts its `[couple_back]` chain couples to it, are
        // made by the view: `TrafficEvent::Spawned`)
        let (body_ty, trailers) = (ty.clone(), self.attach_trailers(&mut vehicle, scheme));
        if !ty.model.text_textures.is_empty() || bus.is_some() || traffic_hof.is_some() {
            vehicle.init_text_textures(&mut world.fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        // a rear section's plates and numbers are `[texttexture]`s of its own reading the
        // leading vehicle's strings (`TrailerPart::update_text_textures`), so they need the
        // same fonts the front's do
        for t in vehicle.trailers.iter_mut() {
            t.init_text_textures(&mut world.fonts.lock(), &|p| {
                omsi_texture::decode_file(p)
                    .ok()
                    .map(|i| (i.width, i.height, i.rgba))
            });
        }
        let id = self.place_car(vehicle, kind, lane, s, ty, seed, scheme, id, speed, bus);
        if let Some(h) = &traffic_hof {
            self.show_service_trip(id, h);
        }
        // (the road's caution from the first step, not only from the next frame's weather)
        if let Some(environment) = &self.script_environment {
            if let Some(car) = self.sim.cars.iter_mut().find(|c| c.id == id) {
                car.state.caution = environment.caution();
            }
        }
        if self.sim.debug_population && kind == LaneKind::Street {
            let v = self.sim.viewer;
            let pos = self.sim.cars[self.sim.cars.len() - 1].vehicle.position;
            if !self.sim.initial && v.map(|v| v.frames(pos, 2.5)).unwrap_or(false) {
                self.sim.framed_spawns.push((id, pos));
            }
            log::info!(
                "population t={:.1}: car {id} appears at ({:.0}, {:.0}), {:.0} m from the centre, {:.0} m from the camera, in frame {}, behind a building {}{}",
                self.sim.time,
                pos.x,
                pos.y,
                (pos - center).length(),
                v.map(|v| (pos - v.pos).length()).unwrap_or(0.0),
                v.map(|v| v.frames(pos, 2.5)).unwrap_or(false),
                v.map(|v| self.occluded(world, &v, pos, 2.5))
                    .unwrap_or(false),
                if self.sim.initial { " (initial)" } else { "" }
            );
        }
        // (new renders: what the view was sent of an earlier car of this id is gone with its old ones)
        self.looks.forget(id);
        self.events.push(TrafficEvent::Spawned {
            id,
            ty: body_ty,
            scheme,
            trailers,
        });
        id
    }

    /// The vehicle/paint sets the random traffic draws from.
    pub fn random_sets(&self) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut sets: Vec<(Arc<VehicleType>, Option<usize>)> = Vec::new();
        for (ty, ..) in &self.sim.types {
            let set = self.sim.ai_schemes(ty);
            let schemes: Vec<Option<usize>> = if set.is_empty() {
                vec![None]
            } else {
                set.into_iter().map(Some).collect()
            };
            for scheme in schemes {
                if !sets
                    .iter()
                    .any(|(t, s)| t.def.path == ty.def.path && *s == scheme)
                {
                    sets.push((ty.clone(), scheme));
                }
            }
        }
        sets
    }

    /// Put a timetable bus on the road: an AI car like any other (`create_car`), on its
    /// trip's route at `s` metres into the first lane, with its service (stops).
    /// Returns the car index. `scheme`: the paint scheme to use (Some), or a random one.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_bus(
        &mut self,
        world: &World,
        ty: Arc<VehicleType>,
        route: Vec<usize>,
        s: f32,
        stops: Vec<(usize, f32, f32, f64, i64, f32)>,
        number: Option<(String, String)>,
        hof: Option<Arc<omsi_vehicle::Hof>>,
        scheme: Option<Option<usize>>,
        timetable: crate::bus_service::AiTimetable,
    ) -> Option<usize> {
        let &lane = route.first()?;
        let kind = self.sim.net.lanes.get(lane)?.kind;
        // a timetable vehicle for another kind of map (a bus on a tram map) stays in the depot
        if let omsi_cfg::transport::Admission::Refused(why) =
            omsi_sim::transport::admission(world.global.transport, &ty.def)
        {
            log::debug!(
                "timetable vehicle {} {} not spawned: {why}",
                ty.def.manufacturer,
                ty.def.type_name
            );
            return None;
        }
        // the options' [AIMaxCountScheduled]: no more timetable vehicles than that at once
        // (and none with `--no-timetable-buses`)
        if self.sim.scheduled_room() == Some(0) {
            return None;
        }
        let seed = self.rand();
        let setup = BusSetup {
            route,
            stops: stops
                .into_iter()
                .map(crate::bus_service::Stop::from_tuple)
                .collect(),
            number,
            hof,
            timetable,
        };
        let center = self.sim.viewer.map(|v| v.pos).unwrap_or_default();
        let id = self.create_car(
            world,
            center,
            kind,
            lane,
            s,
            ty.clone(),
            seed,
            scheme,
            None,
            None,
            Some(setup),
        );
        let ci = self.sim.cars.iter().rposition(|c| c.id == id)?;
        if kind == LaneKind::Air {
            let p = self.sim.cars[ci].vehicle.position;
            let ground = world
                .ground_height(p.x, p.y)
                .map(|g| format!("{:.0} m above the ground", p.z - g))
                .unwrap_or_else(|| "over unloaded ground".into());
            log::info!(
                "aircraft {} on its flight path at ({:.0}, {:.0}), height {:.0} m, {ground}, {:.0} km/h",
                ty.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
                p.x,
                p.y,
                p.z,
                self.sim.cars[ci].state.speed * 3.6
            );
        }
        Some(ci)
    }

    /// Street traffic around the other players of a LAN session too (host): each of them
    /// gets its own density-scaled share of cars where no other player's share lies already.
    pub(super) fn populate_lan_centers(&mut self, world: &World, center: DVec3) {
        let density = self.street_density();
        let centers = self.sim.lan_centers.clone();
        let mut done = vec![center];
        for c in centers {
            if done
                .iter()
                .any(|d| (*d - c).truncate().length() < self.sim.spawn_radius)
            {
                continue;
            }
            // per-center density-scaled target: each LAN centre gets its own share
            // based on the road density around it, not the primary centre's
            let near_density: Vec<f32> = self
                .sim
                .net
                .lanes_starting_near(c, self.sim.spawn_radius)
                .into_iter()
                .map(|i| &self.sim.net.lanes[i])
                .filter(|l| {
                    l.kind == LaneKind::Street
                        && l.points
                            .first()
                            .map(|p| (*p - c).length() < self.sim.spawn_radius)
                            .unwrap_or(false)
                })
                .map(|l| {
                    if l.no_cars {
                        0.0
                    } else {
                        l.density.clamp(0.0, 4.0)
                    }
                })
                .collect();
            let center_target = (self.sim.target as f32
                * density
                * road_scale(&near_density, self.sim.spawn_radius)
                * self.sim.congestion_scale_at(c, self.sim.spawn_radius))
            .round()
            .max(0.0) as usize;
            self.sim.count_near = Some((c, self.sim.spawn_radius));
            self.populate_kind(world, c, LaneKind::Street, center_target);
            self.sim.count_near = None;
            done.push(c);
        }
    }
}

/// A timetable bus standing for minutes (`stopped` seconds) away from its stops and lights is
/// in a jam that does not clear, and goes once `unseen`. One whose trip is done is waiting out
/// its layover for its next trip, not stuck.
fn stuck_in_jam(
    stopped: f32,
    at_station: bool,
    light_hold: bool,
    trip_done: bool,
    unseen: impl FnOnce() -> bool,
) -> bool {
    stopped > 240.0 && !at_station && !light_hold && !trip_done && unseen()
}

#[cfg(test)]
mod stuck_bus_tests {
    use super::stuck_in_jam;

    /// A bus held in `TripDone` for its next trip past 240 s, with the camera far off, stays.
    #[test]
    fn a_bus_on_layover_is_not_taken_as_stuck() {
        assert!(!stuck_in_jam(300.0, false, false, true, || true));
        // the same bus mid-trip in a jam goes
        assert!(stuck_in_jam(300.0, false, false, false, || true));
        // not yet four minutes, boarding, at a light, or still seen: stays
        assert!(!stuck_in_jam(200.0, false, false, false, || true));
        assert!(!stuck_in_jam(300.0, true, false, false, || true));
        assert!(!stuck_in_jam(300.0, false, true, false, || true));
        assert!(!stuck_in_jam(300.0, false, false, false, || false));
    }
}

/// A vehicle over tile `here` on a lane of tile `home` stands where the map has no tile at
/// all (`map_has`) while the lane's own tile is loaded (`loaded`).
fn ground_missing_for_good(
    home: Option<(i32, i32)>,
    here: (i32, i32),
    map_has: impl Fn((i32, i32)) -> bool,
    loaded: impl Fn((i32, i32)) -> bool,
) -> bool {
    home.is_some_and(|home| home != here && !map_has(here) && loaded(home))
}

#[cfg(test)]
mod missing_tile_tests {
    use super::ground_missing_for_good;

    /// A railway of tile (4, 7) reaching north over (4, 8), (4, 9) and (4, 10), which the
    /// map does not have: the train there is not on unloaded ground while (4, 7) is loaded.
    #[test]
    fn a_lane_over_tiles_the_map_lacks_keeps_its_vehicles() {
        let map_has = |t: (i32, i32)| !(t.0 == 4 && (8..=10).contains(&t.1));
        assert!(ground_missing_for_good(
            Some((4, 7)),
            (4, 9),
            map_has,
            |_| true
        ));
        // its own tile unloaded: it goes with it
        assert!(!ground_missing_for_good(
            Some((4, 7)),
            (4, 9),
            map_has,
            |_| false
        ));
        // over a tile the map has, which is unloaded: it goes
        assert!(!ground_missing_for_good(
            Some((4, 7)),
            (5, 7),
            map_has,
            |_| true
        ));
        // no tile of its own known
        assert!(!ground_missing_for_good(None, (4, 9), map_has, |_| true));
    }
}

#[cfg(test)]
mod ai_plate_tests {
    use super::ai_identity;
    use std::sync::Arc;

    /// A car whose `[registration_free]` plate is copied to its plate texture in `{init}`
    /// shows it: the plate has to reach the host before the instance is made (#3607).
    #[test]
    fn a_free_plate_is_there_for_the_init_script() {
        let dir = std::env::temp_dir().join(format!("omsi_ai_plate_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("plate.osc");
        std::fs::write(&script, "{init}\n(L.$.ident) (S.$.plate_shown)\n{end}\n").unwrap();
        let strings = dir.join("strings.txt");
        std::fs::write(&strings, "plate_shown\n").unwrap();
        let program = omsi_script::compile(&omsi_script::CompileInput {
            scripts: vec![script],
            builtin_str_vars: vec!["ident".into()],
            stringvarlists: vec![strings],
            ..Default::default()
        });
        std::fs::remove_dir_all(&dir).ok();
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let mut def = omsi_vehicle::Vehicle::default();
        def.registration_mode = 1;
        def.registration_free = true;
        let ty = Arc::new(omsi_sim::VehicleType {
            def,
            model: Default::default(),
            model_dir: Default::default(),
            program: Arc::new(program),
            meshes: Vec::new(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: Vec::new(),
        });
        let (number, ident) = ai_identity(&ty, 7, |_| Some("GRZ LI 14".into()), None);
        assert_eq!(number, None);
        assert_eq!(ident.as_deref(), Some("GRZ LI 14"));
        let mut host = omsi_sim::VehicleHost::new(Default::default());
        host.initial_number = number;
        host.initial_ident = ident;
        let v = omsi_sim::VehicleInstance::new(ty.clone(), host);
        assert_eq!(v.str_var("plate_shown"), "GRZ LI 14");
        // A blank line of registrations.txt is an empty plate, not the player's one (#1751).
        let (number, ident) = ai_identity(&ty, 7, |_| Some(String::new()), None);
        assert_eq!(number, None);
        assert_eq!(ident.as_deref(), Some(""));
        let mut host = omsi_sim::VehicleHost::new(Default::default());
        host.initial_number = number;
        host.initial_ident = ident;
        let v = omsi_sim::VehicleInstance::new(ty, host);
        assert_eq!(v.str_var("plate_shown"), "");
    }
}

impl Traffic {
    /// A car a plugin asks for (`traffic.spawn`): on the street lane nearest `at`, of a type
    /// the random traffic draws from whose file names `model` (any of them without), at
    /// about `speed` km/h. Its id, or None without a lane or a type.
    pub(crate) fn plugin_spawn(
        &mut self,
        world: &World,
        at: glam::DVec3,
        model: Option<&str>,
        speed: Option<f32>,
    ) -> Option<u64> {
        let (lane, s, _) = self
            .net
            .nearest_lane(at, omsi_sim::traffic::LaneKind::Street)?;
        let sets = self.random_sets();
        let pick = match model {
            Some(m) => {
                let m = m.to_ascii_lowercase().replace('\\', "/");
                sets.into_iter().find(|(t, _)| {
                    t.def
                        .path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .replace('\\', "/")
                        .contains(&m)
                })?
            }
            None => {
                let i = (self.rand() as usize) % sets.len().max(1);
                sets.into_iter().nth(i)?
            }
        };
        let seed = self.rand();
        Some(self.create_car(
            world,
            at,
            omsi_sim::traffic::LaneKind::Street,
            lane,
            s,
            pick.0,
            seed,
            Some(pick.1),
            None,
            speed.map(|k| k / 3.6),
            None,
        ))
    }
}
