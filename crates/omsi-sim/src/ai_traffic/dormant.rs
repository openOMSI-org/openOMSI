//! The random cars out of the player's range (see `DormantCar`).

use super::*;

/// How far from the player cars are kept (m) and how far out of sight one may be before it
/// is taken off (m); in plain view a car stays until it is too small to see.
pub const DESPAWN_FACTOR: f64 = 1.6;

/// How many cars a whole map keeps at most, as a multiple of the number asked for around the
/// player (memory: a dormant car is a few dozen bytes, but each one woken is a full vehicle).
pub const MAP_POPULATION_FACTOR: f32 = 8.0;

/// A stopped/crawling car has to persist this long before it contributes to congestion.
pub const JAMMED_SECONDS: f32 = 30.0;
/// Approximate metres of road used by one car at jam density.
pub const JAM_CAR_SPACING_M: f32 = 7.5;
/// Do not admit cars beyond this fraction of jam density on one lane.
pub const JAM_DENSITY_FRACTION: f32 = 0.75;
/// Jammed dormant cars leave the map after this much simulated time, returning through fresh spawns.
pub const DORMANT_LIFETIME: f32 = 300.0;
/// Local population targets are reduced to this fraction when every nearby car is jammed.
pub const FULL_CONGESTION_TARGET_FRACTION: f32 = 0.25;
/// A dormant car is not woken this near a light that holds it: the room it needs to stop
/// from its speed at this deceleration (m/s²), plus this much for its front (m) - the
/// longest vehicles' front lies well ahead of their origin.
const WAKE_BRAKE: f32 = 2.0;
const WAKE_FRONT: f32 = 12.0;

pub fn street_lane_weight(l: &crate::traffic::Lane) -> Option<f64> {
    (l.kind == LaneKind::Street && !l.no_cars && l.density > 0.0 && l.length() >= 8.0)
        .then(|| l.length() as f64 * l.density.clamp(0.05, 4.0) as f64)
}

impl TrafficSim {
    /// Share of nearby street cars that have been stopped or crawling for the jam period.
    pub fn local_congestion(&self, centers: &[DVec3], radius: f64) -> f32 {
        let mut near = 0usize;
        let mut jammed = 0usize;
        for car in &self.cars {
            if car.is_bus()
                || car.vehicle.ground.is_none()
                || !matches!(
                    self.net.lanes.get(car.state.lane).map(|lane| lane.kind),
                    Some(LaneKind::Street)
                )
            {
                continue;
            }
            if centers.iter().any(|center| {
                (car.vehicle.position.truncate() - center.truncate()).length() <= radius
            }) {
                near += 1;
                let stood = car.stopped.max(car.progress.1).max(car.crawl);
                if stood >= JAMMED_SECONDS {
                    jammed += 1;
                }
            }
        }
        if near == 0 {
            0.0
        } else {
            (jammed as f32 / near as f32).clamp(0.0, 1.0)
        }
    }

    /// Scale a local street target according to measured congestion.
    pub fn congestion_target_scale(congestion: f32) -> f32 {
        (1.0 - congestion.clamp(0.0, 1.0) * (1.0 - FULL_CONGESTION_TARGET_FRACTION))
            .clamp(FULL_CONGESTION_TARGET_FRACTION, 1.0)
    }

    /// The congestion scale for the street target around one player, from the cars near
    /// that player alone: a jam around another LAN player must not thin this one's traffic.
    pub fn congestion_scale_at(&self, center: DVec3, radius: f64) -> f32 {
        Self::congestion_target_scale(self.local_congestion(&[center], radius))
    }

    /// How many random cars (active and dormant) lane `lane` takes: three quarters of its
    /// jam density, rounded down, and at least one on a short lane (8 m or more). `None`
    /// for a lane random cars do not use.
    pub fn lane_capacity(&self, lane: usize) -> Option<usize> {
        let l = self.net.lanes.get(lane)?;
        if l.kind != LaneKind::Street || l.no_cars || l.length() < 8.0 {
            return None;
        }
        let cars = l.length() * JAM_DENSITY_FRACTION / JAM_CAR_SPACING_M;
        Some((cars.floor() as usize).max(1))
    }

    /// The random cars on every lane, active and dormant, in one pass over both lists, for
    /// a whole admission pass to check against (`lane_has_room`).
    pub fn lane_populations(&self) -> Vec<usize> {
        let mut n = vec![0; self.net.lanes.len()];
        let lanes = self
            .cars
            .iter()
            .filter(|car| !car.is_bus())
            .map(|car| car.state.lane)
            .chain(self.dormant.iter().map(|car| car.lane));
        for lane in lanes {
            if let Some(c) = n.get_mut(lane) {
                *c += 1;
            }
        }
        n
    }

    /// Whether one more car may join lane `lane`, which holds `occupied` random cars
    /// (with those already admitted in the same pass).
    pub fn lane_has_room(&self, lane: usize, occupied: usize) -> bool {
        self.lane_capacity(lane).is_some_and(|cap| occupied < cap)
    }

    /// Whether one more random car may be admitted to the lane (one scan of the cars: for
    /// many lanes, `lane_populations` once and `lane_has_room`).
    pub fn lane_capacity_available(&self, lane: usize) -> bool {
        self.lane_capacity_available_with_reserved(lane, 0)
    }

    /// Whether one more car may join the lane besides `reserved` admitted to it in the same
    /// pass: the one asked for counts, so a 20 m lane (two cars) with one car and one
    /// reserved takes no third.
    pub fn lane_capacity_available_with_reserved(&self, lane: usize, reserved: usize) -> bool {
        let active = self
            .cars
            .iter()
            .filter(|car| car.state.lane == lane && !car.is_bus())
            .count();
        let dormant = self.dormant.iter().filter(|car| car.lane == lane).count();
        self.lane_has_room(lane, active + dormant + reserved)
    }

    /// A dormant car becoming active leaves the lane's population unchanged: it is counted
    /// already, so the lane may be full but not over.
    pub fn lane_capacity_available_for_transfer(&self, lane: usize) -> bool {
        let active = self
            .cars
            .iter()
            .filter(|car| car.state.lane == lane && !car.is_bus())
            .count();
        let dormant = self.dormant.iter().filter(|car| car.lane == lane).count();
        self.lane_capacity(lane)
            .is_some_and(|cap| active + dormant <= cap)
    }

    /// The cars out of range drive on: along their lanes at about the lanes' speed, taking
    /// a random way at every fork; one that reaches the end of the network has left the map.
    pub fn advance_dormant(&mut self) {
        let dt = (self.time - self.dormant_time).clamp(0.0, 10.0);
        self.dormant_time = self.time;
        if dt <= 0.0 || self.dormant.is_empty() {
            return;
        }
        for d in &self.dormant {
            if self.dormant_stuck.get(&d.id).copied().unwrap_or(false) {
                let age = self.dormant_age.entry(d.id).or_insert(0.0);
                *age += dt;
            }
        }
        self.dormant.retain(|d| {
            if !self.dormant_stuck.get(&d.id).copied().unwrap_or(false) {
                true
            } else {
                self.dormant_age
                    .get(&d.id)
                    .is_none_or(|age| *age < DORMANT_LIFETIME)
            }
        });
        let surviving: hashbrown::HashSet<u64> = self.dormant.iter().map(|d| d.id).collect();
        self.dormant_age.retain(|id, _| surviving.contains(id));
        self.dormant_stuck.retain(|id, _| surviving.contains(id));
        let mut i = 0;
        while i < self.dormant.len() {
            let mut gone = false;
            {
                let d = &mut self.dormant[i];
                let lane = &self.net.lanes[d.lane];
                // (waits at lights and junctions taken as a quarter off the speed limit)
                d.speed =
                    (lane.adjusted_speed_limit_kmh(&self.laws).min(60.0) / 3.6 * 0.75).max(2.0);
                d.s += d.speed * dt;
                let mut guard = 0;
                while d.s > self.net.lanes[d.lane].length() && guard < 32 {
                    guard += 1;
                    let l = &self.net.lanes[d.lane];
                    // the ways a car on the road would take (`AiState::choose_after`): those
                    // of its group, else those open to cars, else any - only where the
                    // network ends does it leave the map (filtering by its group alone, the
                    // trucks of Spandau were gone at the first junction whose turn has no
                    // `trucks` rule, and hardly one of them ever came into range)
                    let pool = self
                        .types
                        .iter()
                        .find(|t| Arc::ptr_eq(&t.0, &d.ty))
                        .and_then(|t| self.group_uvg[t.3]);
                    let same_kind = |n: &usize| self.net.lanes[*n].kind == d.kind;
                    let open = |pooled: bool| -> Vec<usize> {
                        l.next
                            .iter()
                            .copied()
                            .filter(same_kind)
                            .filter(|&n| {
                                let nl = &self.net.lanes[n];
                                let density = match pool.filter(|_| pooled) {
                                    Some(p) => nl.pool_density(&self.uvg_defaults, p),
                                    None => nl.density,
                                };
                                nl.allows(d.ty.def.ai_veh_type) && density > 0.0
                            })
                            .collect()
                    };
                    let mut options = if pool.is_some() {
                        open(true)
                    } else {
                        Vec::new()
                    };
                    if options.is_empty() {
                        options = open(false);
                    }
                    if options.is_empty() {
                        options = l.next.iter().copied().filter(same_kind).collect();
                    }
                    if options.is_empty() {
                        gone = true;
                        break;
                    }
                    d.s -= l.length();
                    let mut walk = || {
                        d.walk = d
                            .walk
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        d.walk >> 33
                    };
                    // (as many into each street as on the road, or a quiet one is full by the
                    // time the player gets there)
                    if options.len() > 1 {
                        let streets: Option<Vec<f32>> = options
                            .iter()
                            .map(|&n| {
                                let street = &self.net.lanes[self.net.street_after(n)?];
                                Some(match pool {
                                    Some(p) => street.pool_density(&self.uvg_defaults, p),
                                    None => street.map_density(),
                                })
                            })
                            .collect();
                        options = crate::traffic::worth_taking(options, streets, || {
                            (walk() >> 7) as f32 / (1u32 << 24) as f32
                        });
                    }
                    d.lane = options[walk() as usize % options.len()];
                }
            }
            if gone {
                // (the others keep their order: they wake in the order they went to sleep)
                self.dormant.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Fill the map: the streets the map has shown so far carry as many cars per metre as
    /// the ones around the player, the ones out of range as dormant cars (see `DormantCar`).
    pub fn fill_map(&mut self, center: DVec3, street_target: usize) {
        if street_target == 0 {
            return;
        }
        let far = self.spawn_radius * DESPAWN_FACTOR;
        let centers: Vec<DVec3> = std::iter::once(center)
            .chain(self.lan_centers.iter().copied())
            .collect();
        let mut nearby: Vec<usize> = centers
            .iter()
            .flat_map(|&c| self.net.lanes_starting_near(c, self.spawn_radius))
            .collect();
        nearby.sort_unstable();
        nearby.dedup();
        let mut near = 0f64;
        for i in nearby {
            let l = &self.net.lanes[i];
            let Some(w) = street_lane_weight(l) else {
                continue;
            };
            let d = centers
                .iter()
                .map(|c| (l.start() - *c).truncate().length())
                .fold(f64::MAX, f64::min);
            if d < self.spawn_radius {
                near += w;
            }
        }
        if near < 50.0 {
            return;
        }
        let map_target = ((street_target as f64 * self.street_weight / near)
            .min(street_target as f64 * MAP_POPULATION_FACTOR as f64))
            as usize;
        // (a car that gave up counts while it is on the road: see omsi-app's `populate_kind`)
        let present = self.cars.iter().filter(|c| !c.is_bus()).count() + self.dormant.len();
        if present >= map_target {
            return;
        }
        // The lanes by weight, summed once per size of the network (a scan of every lane of
        // a big map each time cars were wanted was a hitch of its own); the ones near the
        // players are drawn again.
        if self.lane_weight_sums.0 != self.net.lanes.len() {
            let mut acc = 0.0f64;
            let sums = self
                .net
                .lanes
                .iter()
                .map(|l| {
                    acc += street_lane_weight(l).unwrap_or(0.0);
                    acc
                })
                .collect();
            self.lane_weight_sums = (self.net.lanes.len(), sums);
        }
        let total = self.lane_weight_sums.1.last().copied().unwrap_or(0.0);
        if total <= 0.0 {
            return;
        }
        let mut populations = self.lane_populations();
        for _ in 0..(map_target - present).min(64) {
            let mut lane = None;
            for _ in 0..32 {
                let x = self.rand_f() * total;
                let k = self
                    .lane_weight_sums
                    .1
                    .partition_point(|&c| c < x)
                    .min(self.net.lanes.len() - 1);
                let start = self.net.lanes[k].start();
                if street_lane_weight(&self.net.lanes[k]).is_some()
                    && self.lane_has_room(k, populations[k])
                    && centers
                        .iter()
                        .all(|c| (start - *c).truncate().length() > far)
                {
                    lane = Some(k);
                    break;
                }
            }
            let Some(lane) = lane else { continue };
            populations[lane] += 1;
            let s = (self.rand_f() * (self.net.lanes[lane].length() as f64 - 4.0)) as f32 + 2.0;
            let Some(ty) = self.pick_type(LaneKind::Street, Some(lane)) else {
                continue;
            };
            let seed = self.rand();
            let scheme = self.ai_scheme(&ty, seed >> 8);
            let id = self.next_id;
            self.next_id += 1;
            self.dormant.push(DormantCar {
                id,
                ty,
                kind: LaneKind::Street,
                lane,
                s,
                speed: 8.0,
                seed,
                scheme,
                walk: seed | 1,
            });
            self.dormant_age.insert(id, 0.0);
            self.dormant_stuck.insert(id, false);
        }
    }

    /// Car `i` has gone out of range: it is taken off the road (`Removal::Dormant`, giving
    /// back what it held) and drives on as a dormant car, the same car - its id, type, paint,
    /// driver and the way it has got along - at the end of the registry, whose order is the
    /// order they wake in. Its id.
    pub fn put_to_sleep(&mut self, i: usize) -> u64 {
        let c = self.take_off(i, Removal::Dormant);
        let jammed = c.stopped.max(c.progress.1).max(c.crawl) >= JAMMED_SECONDS;
        let kind = self
            .net
            .lanes
            .get(c.state.lane)
            .map_or(LaneKind::Street, |l| l.kind);
        self.dormant.push(DormantCar {
            id: c.id,
            ty: c.vehicle.ty.clone(),
            kind,
            lane: c.state.lane,
            s: c.state.s,
            speed: c.state.speed.max(2.0),
            seed: c.seed,
            scheme: c.scheme,
            walk: c.seed ^ c.id.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        });
        self.dormant_age.insert(c.id, 0.0);
        self.dormant_stuck.insert(c.id, jammed);
        c.id
    }

    /// The dormant cars within `radius` of any of `centers`, as requests to wake, in the
    /// order they went to sleep (`admission::decide_batch` decides them).
    pub fn wake_requests(&self, centers: &[DVec3], radius: f64) -> Vec<admission::Request> {
        self.dormant
            .iter()
            .enumerate()
            .filter_map(|(k, d)| {
                let l = self.net.lanes.get(d.lane)?;
                let s = d.s.clamp(0.0, (l.length() - 0.1).max(0.0));
                let (p, heading) = l.at(s);
                if !centers
                    .iter()
                    .any(|c| (p - *c).truncate().length() < radius)
                    || self.held_at_a_light(d, s)
                {
                    return None;
                }
                Some(admission::Request {
                    ticket: k as u64,
                    class: admission::Class::Dormant,
                    lane: d.lane,
                    s,
                    pos: p,
                    heading: heading as f64,
                    at: self.time,
                    dormant: Some(d.id),
                    tries: 0,
                })
            })
            .collect()
    }

    /// Would dormant car `d`, woken at `s` of its lane, come to the line of a light that
    /// holds it with its front too close to stop, or over it? A dormant car drives on past
    /// the lights; woken with its front over the line, the light no longer held it
    /// (`light_stop`) and it drove into the junction on red (Grundorf, #4266). It stays
    /// asleep until it is past the light or the light lets it go.
    fn held_at_a_light(&self, d: &DormantCar, s: f32) -> bool {
        let lane = &self.net.lanes[d.lane];
        let left = lane.length() - s;
        if left > d.speed * d.speed / (2.0 * WAKE_BRAKE) + WAKE_FRONT {
            return false;
        }
        lane.next.iter().any(|&n| {
            entry_light(&self.net, &[(d.lane, 0.0), (n, 0.0)], 1)
                .and_then(|(c, li)| self.lights.get(c).map(|ctl| ctl.state(li)))
                .is_some_and(|state| !TrafficLightController::allows_go(state))
        })
    }

    /// Dormant car `id` leaves the registry (to wake up), the others keeping their order.
    pub fn unregister_dormant(&mut self, id: u64) -> Option<DormantCar> {
        let k = self.dormant.iter().position(|d| d.id == id)?;
        self.dormant_age.remove(&id);
        self.dormant_stuck.remove(&id);
        Some(self.dormant.remove(k))
    }

    /// Put dormant car `d` back on the road as itself (`vehicle` made of its type): its id,
    /// seed and paint, where it has got to, at about its speed. Its id.
    pub fn wake(&mut self, d: DormantCar, vehicle: VehicleInstance) -> u64 {
        self.place_car(
            vehicle,
            d.kind,
            d.lane,
            d.s,
            d.ty,
            d.seed,
            d.scheme,
            Some(d.id),
            Some(d.speed),
            None,
        )
    }
}
