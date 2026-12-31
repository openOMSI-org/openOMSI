use super::*;
use omsi_map::global::curve_at;

const DAY: f64 = 86_400.0;
const UPDATE_INTERVAL_S: f32 = 1.0;
const MAX_CONTINUOUS_JUMP_S: f64 = 3600.0;
const MAX_CHUNK_S: f64 = 60.0;
const REFERENCE_HEADWAY_MIN: f32 = 10.0;
const MAX_BACKLOG_MULT: f32 = 2.5;
const MIN_MAX_BACKLOG: f32 = 2.0;
pub const MAX_STOP_BACKLOG: f32 = 40.0;
const MAX_TRACKED_STOPS: usize = 8192;
const MAX_SEEN_VISITS: usize = 4096;
const INITIAL_WAIT_MIN_RANGE: (f32, f32) = (3.0, 12.0);
pub const PATIENCE_MIN_S: f32 = 12.0 * 60.0;
pub const PATIENCE_MAX_S: f32 = 30.0 * 60.0;
const MEAN_PATIENCE_S: f64 = 21.0 * 60.0;

const TOD_CURVE: [(f32, f32); 12] = [
    (0.0, 0.60),
    (4.0, 0.55),
    (6.0, 0.85),
    (7.5, 1.25),
    (8.5, 1.20),
    (11.0, 0.90),
    (13.0, 1.05),
    (15.5, 1.25),
    (17.5, 1.30),
    (20.0, 0.85),
    (22.5, 0.65),
    (24.0, 0.60),
];

#[derive(Clone, Copy, Debug, Default)]
struct StopDemand {
    backlog: f32,
    stamp: u64,
}

#[derive(Clone, Copy, Debug)]
struct Waiter {
    waited_s: f32,
    patience_s: f32,
    stamp: u64,
}

#[derive(Clone, Debug, Default)]
pub struct DynamicDemand {
    pub on: bool,
    pub salt: u64,
    stops: HashMap<i64, StopDemand>,
    waiters: HashMap<u32, Waiter>,
    seen_passed: HashSet<(i64, usize, usize)>,
    seeded_visits: bool,
    clock: Option<(i32, f64)>,
    pending_dt: f32,
    stamp: u64,
    waiter_stamp: u64,
}

impl DynamicDemand {
    pub fn set_enabled(&mut self, on: bool) {
        if self.on == on {
            return;
        }
        self.on = on;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.stops.clear();
        self.waiters.clear();
        self.seen_passed.clear();
        self.seeded_visits = false;
        self.clock = None;
        self.pending_dt = 0.0;
        self.stamp = 0;
        self.waiter_stamp = 0;
    }

    pub fn ready(&self, stop: i64) -> usize {
        self.stops
            .get(&stop)
            .map_or(0, |s| s.backlog.floor().max(0.0) as usize)
    }

    pub fn backlog(&self, stop: i64) -> f32 {
        self.stops.get(&stop).map_or(0.0, |s| s.backlog)
    }

    pub fn waiter_count(&self) -> usize {
        self.waiters.len()
    }

    pub(super) fn take_one(&mut self, stop: i64) {
        if let Some(s) = self.stops.get_mut(&stop)
            && s.backlog >= 1.0
        {
            s.backlog -= 1.0;
        }
    }

    pub(super) fn return_waiting(&mut self, stop: i64, count: usize, cap: f32) {
        if count == 0 || (self.stops.len() >= MAX_TRACKED_STOPS && !self.stops.contains_key(&stop))
        {
            return;
        }
        let s = self.stops.entry(stop).or_default();
        s.backlog = (s.backlog + count as f32).min(cap.max(0.0));
    }

    pub(super) fn on_evicted(&mut self, stop: i64, person_id: u32) {
        self.waiters.remove(&person_id);
        self.return_waiting(stop, 1, MAX_STOP_BACKLOG);
    }

    pub(super) fn drop_waiter(&mut self, person_id: u32) {
        self.waiters.remove(&person_id);
    }

    pub(super) fn track_waiter(&mut self, person_id: u32, patience_s: f32) {
        let patience_s = patience_s.clamp(PATIENCE_MIN_S, PATIENCE_MAX_S);
        self.waiters.insert(
            person_id,
            Waiter {
                waited_s: 0.0,
                patience_s,
                stamp: self.waiter_stamp,
            },
        );
    }
}

pub(super) fn stop_mean(enter_max: f32, enter_min: f32) -> f32 {
    if !enter_max.is_finite() || !enter_min.is_finite() {
        return 0.0;
    }
    ((enter_max.max(0.0) + enter_min.max(0.0)) * 0.5).min(MAX_STOP_BACKLOG)
}

pub(super) fn max_backlog(mean: f32) -> f32 {
    if !mean.is_finite() || mean <= 0.0 {
        return 0.0;
    }
    (mean * MAX_BACKLOG_MULT).clamp(MIN_MAX_BACKLOG, MAX_STOP_BACKLOG)
}

fn unit_hash(seed: u64) -> f32 {
    (omsi_script::mix_seed(seed) >> 40) as f32 / (1u64 << 24) as f32
}

pub(super) fn time_of_day_factor(hour: f32, today: crate::day_shape::Today) -> f32 {
    let h = today.like_hour(hour.rem_euclid(24.0)).rem_euclid(24.0);
    curve_at(&TOD_CURVE, h)
}

pub(super) fn stop_bias(id: i64, salt: u64) -> f32 {
    let u = unit_hash(salt ^ (id as u64).rotate_left(13) ^ 0x51a7_3c91);
    0.8 + 0.4 * u
}

pub(super) fn minute_wave(id: i64, minute_key: i64, salt: u64) -> f32 {
    let block = minute_key.div_euclid(15);
    let spell_u = unit_hash(
        salt ^ (id as u64).rotate_left(23) ^ (block as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
    );
    let spell = 0.72 + 0.60 * spell_u;
    let min_u = unit_hash(
        salt ^ (id as u64).rotate_left(7) ^ (minute_key as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9),
    );
    let surge_u = unit_hash(salt ^ (id as u64).rotate_left(31) ^ (minute_key as u64));
    let jitter = 0.65 + 0.70 * min_u;
    let surge = if surge_u > 0.92 { 1.35 } else { 1.0 };
    (spell * jitter * surge).clamp(0.3, 2.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stop_rate_per_min(
    id: i64,
    mean: f32,
    density: f32,
    tod_sec: f64,
    day_index: i64,
    today: crate::day_shape::Today,
    varied_days: bool,
    salt: u64,
) -> f32 {
    if !mean.is_finite() || !density.is_finite() || mean <= 0.0 || density <= 0.0 {
        return 0.0;
    }
    let tod = tod_sec.rem_euclid(DAY);
    let hour = (tod / 3600.0) as f32;
    let tod_mul = time_of_day_factor(hour, today);
    let weekday_mul = if varied_days {
        1.0
    } else {
        today.passengers(hour)
    };
    let minute_key = day_index * 1440 + tod.div_euclid(60.0) as i64;
    let wave = minute_wave(id, minute_key, salt);
    let bias = stop_bias(id, salt);
    let rate = (mean / REFERENCE_HEADWAY_MIN) * density * tod_mul * weekday_mul * bias * wave;
    if rate.is_finite() { rate.max(0.0) } else { 0.0 }
}

fn initial_seed_backlog(id: i64, rate_per_min: f32, cap: f32, day_index: i64, salt: u64) -> f32 {
    if rate_per_min <= 0.0 || cap <= 0.0 {
        return 0.0;
    }
    let u = unit_hash(salt ^ (id as u64).rotate_left(19) ^ (day_index as u64).rotate_left(5));
    let wait_min =
        INITIAL_WAIT_MIN_RANGE.0 + u * (INITIAL_WAIT_MIN_RANGE.1 - INITIAL_WAIT_MIN_RANGE.0);
    (rate_per_min * wait_min).clamp(0.0, cap)
}

fn clock_delta(prev_date: i32, prev_tod: f64, date: i32, tod: f64) -> f64 {
    if prev_date > 0 && date > 0 {
        let days = super::events::day_number(date) - super::events::day_number(prev_date);
        days as f64 * DAY + (tod - prev_tod)
    } else {
        tod - prev_tod
    }
}

fn day_index_for(date: i32, tod_sec: f64) -> i64 {
    let shift = tod_sec.div_euclid(DAY) as i64;
    if date > 0 {
        super::events::day_number(date) as i64 + shift
    } else {
        shift
    }
}

#[allow(clippy::too_many_arguments)]
fn update_stop_entry(
    stops: &mut HashMap<i64, StopDemand>,
    id: i64,
    enter_max: f32,
    enter_min: f32,
    near: bool,
    served: bool,
    chunk_s: f64,
    seed: bool,
    tod_sec: f64,
    day_index: i64,
    today: crate::day_shape::Today,
    density: f32,
    varied_days: bool,
    salt: u64,
    stamp: u64,
) {
    let mean = if served {
        stop_mean(enter_max, enter_min)
    } else {
        0.0
    };
    let cap = max_backlog(mean);
    if !stops.contains_key(&id) && stops.len() >= MAX_TRACKED_STOPS {
        return;
    }
    let entry = stops.entry(id).or_default();
    if entry.stamp == stamp {
        return;
    }
    entry.stamp = stamp;
    let rate = stop_rate_per_min(
        id,
        mean,
        density,
        tod_sec,
        day_index,
        today,
        varied_days,
        salt,
    );
    if seed {
        entry.backlog = initial_seed_backlog(id, rate, cap, day_index, salt);
        return;
    }
    let mut backlog = entry.backlog + rate * (chunk_s as f32 / 60.0);
    if !near {
        backlog *= (-chunk_s / MEAN_PATIENCE_S).exp() as f32;
    }
    entry.backlog = backlog.clamp(0.0, cap);
}

fn route_take_share(
    targets: Option<&HashMap<i64, Vec<(String, HashSet<String>)>>>,
    stop_id: i64,
) -> f32 {
    let Some(lines) = targets.and_then(|m| m.get(&stop_id)) else {
        return 1.0;
    };
    let mut termini: HashSet<&str> = HashSet::new();
    for (_, set) in lines {
        for t in set {
            termini.insert(t.trim());
        }
    }
    if termini.len() <= 1 {
        1.0
    } else {
        (1.0 / termini.len() as f32).clamp(0.25, 1.0)
    }
}

fn away_from_stop(s: &PaxStop, pos: DVec3, id: u32) -> (DVec3, f64) {
    let h = s.heading.to_radians();
    let fwd = DVec3::new(h.sin(), h.cos(), 0.0);
    let right = DVec3::new(h.cos(), -h.sin(), 0.0);
    let left = LEFT_HAND.load(std::sync::atomic::Ordering::Relaxed);
    let out = if (s.side == 1) == left { -right } else { right };
    let away = super::pax_stops::away_point(pos, out, fwd, id);
    let heading = out.x.atan2(out.y).to_degrees().rem_euclid(360.0);
    (away, heading)
}

impl PeopleSim {
    pub fn demand_tick(&mut self, dt: f32, world: &dyn World) {
        if !self.demand.on || self.mirror || self.avatar_only {
            return;
        }
        self.demand.pending_dt += dt.max(0.0);
        let first = self.demand.clock.is_none();
        if !first && self.demand.pending_dt < UPDATE_INTERVAL_S {
            return;
        }
        let step_dt = std::mem::take(&mut self.demand.pending_dt) as f64;
        if self.demand.salt == 0 {
            self.demand.salt = self.rand() | 1;
        }
        let (date, tod) = (self.events.date, self.time_of_day);
        let (today, varied_days, salt) = (self.today, self.varied_days, self.demand.salt);
        let density = if self.players_only {
            self.focused_density()
        } else {
            self.density.max(0.0)
        };
        let free = self.stops_fill_by_numbers();
        let elapsed = match self.demand.clock {
            None => None,
            Some((prev_date, prev_tod)) => {
                let raw = clock_delta(prev_date, prev_tod, date, tod);
                if raw > 0.0 && raw <= MAX_CONTINUOUS_JUMP_S {
                    Some(raw)
                } else if raw == 0.0 && step_dt > 0.0 {
                    Some(step_dt.min(MAX_CONTINUOUS_JUMP_S))
                } else {
                    self.demand.stops.clear();
                    self.demand.seen_passed.clear();
                    self.demand.seeded_visits = false;
                    None
                }
            }
        };
        self.demand.clock = Some((date, tod));
        match elapsed {
            None => {
                self.advance_demand_stops(
                    world,
                    0.0,
                    true,
                    tod,
                    date,
                    today,
                    density,
                    varied_days,
                    free,
                    salt,
                );
            }
            Some(total) => {
                let start_tod = tod - total;
                let mut remaining = total;
                while remaining > 0.0 {
                    let chunk = remaining.min(MAX_CHUNK_S);
                    let cur_tod = start_tod + (total - remaining);
                    self.advance_demand_stops(
                        world,
                        chunk,
                        false,
                        cur_tod,
                        date,
                        today,
                        density,
                        varied_days,
                        free,
                        salt,
                    );
                    remaining -= chunk;
                }
                self.advance_demand_waiters(total, world);
            }
        }
        self.drain_far_passed_stops();
    }

    #[allow(clippy::too_many_arguments)]
    fn advance_demand_stops(
        &mut self,
        world: &dyn World,
        chunk_s: f64,
        seed: bool,
        tod_sec: f64,
        date: i32,
        today: crate::day_shape::Today,
        density: f32,
        varied_days: bool,
        free: bool,
        salt: u64,
    ) {
        let stamp = self.demand.stamp.wrapping_add(1).max(1);
        self.demand.stamp = stamp;
        let day_index = day_index_for(date, tod_sec);
        let targets = self.stop_targets.as_ref();
        let has_targets = targets.is_some();
        for &(id, _, _, _) in world.bus_stops() {
            let (emax, emin) = world.stop_enter(id);
            let (near, has_lines) = match self.stops.get(&id) {
                Some(s) => (s.near, !s.lines.is_empty()),
                None => (
                    false,
                    targets.is_some_and(|m| m.get(&id).is_some_and(|l| !l.is_empty())),
                ),
            };
            let served = !has_targets || free || has_lines;
            update_stop_entry(
                &mut self.demand.stops,
                id,
                emax,
                emin,
                near,
                served,
                chunk_s,
                seed,
                tod_sec,
                day_index,
                today,
                density,
                varied_days,
                salt,
                stamp,
            );
        }
        for (&id, s) in &self.stops {
            if self.demand.stops.get(&id).is_some_and(|e| e.stamp == stamp) {
                continue;
            }
            let served = !has_targets || free || !s.lines.is_empty();
            update_stop_entry(
                &mut self.demand.stops,
                id,
                s.enter_max,
                s.enter_min,
                s.near,
                served,
                chunk_s,
                seed,
                tod_sec,
                day_index,
                today,
                density,
                varied_days,
                salt,
                stamp,
            );
        }
    }

    fn drain_far_passed_stops(&mut self) {
        let Some(due) = self.due_dests.as_ref() else {
            return;
        };
        if !self.demand.seeded_visits {
            for (&id, visits) in &due.visits {
                for v in visits {
                    if due.buses.passed(v) {
                        self.demand.seen_passed.insert((id, v.departure, v.station));
                    }
                }
            }
            self.demand.seeded_visits = true;
            return;
        }
        for (&id, visits) in &due.visits {
            let near = self.stops.get(&id).is_some_and(|s| s.near);
            let mut newly_passed = 0usize;
            for v in visits {
                if due.buses.passed(v)
                    && self.demand.seen_passed.insert((id, v.departure, v.station))
                    && !near
                {
                    newly_passed += 1;
                }
            }
            if newly_passed > 0
                && let Some(entry) = self.demand.stops.get_mut(&id)
            {
                let share = route_take_share(self.stop_targets.as_ref(), id);
                for _ in 0..newly_passed {
                    entry.backlog *= 1.0 - share;
                }
                if entry.backlog < 0.5 {
                    entry.backlog = 0.0;
                }
            }
        }
        if self.demand.seen_passed.len() > MAX_SEEN_VISITS {
            let visits = &due.visits;
            self.demand.seen_passed.retain(|&(id, dep, st)| {
                visits
                    .get(&id)
                    .is_some_and(|list| list.iter().any(|v| v.departure == dep && v.station == st))
            });
        }
    }

    fn advance_demand_waiters(&mut self, elapsed: f64, world: &dyn World) {
        if self.demand.waiters.is_empty() {
            return;
        }
        let wstamp = self.demand.waiter_stamp.wrapping_add(1).max(1);
        self.demand.waiter_stamp = wstamp;
        let mut abandoned: Vec<(usize, i64, Option<usize>, DVec3, f64, DVec3)> = Vec::new();
        for (i, p) in self.people.iter().enumerate() {
            let Some(w) = self.demand.waiters.get_mut(&p.id) else {
                continue;
            };
            let State::Pax(x) = &p.state else {
                continue;
            };
            if x.inside.is_some() {
                continue;
            }
            let Some(stop) = x.stop else {
                continue;
            };
            match x.task {
                Task::WaitingForBus if x.bus.is_none() && x.seat.is_none() => {
                    let bus_here = self.stops.get(&stop).is_some_and(|s| !s.buses.is_empty());
                    if !bus_here {
                        w.waited_s += elapsed as f32;
                    }
                    if w.waited_s >= w.patience_s {
                        let (away, heading) =
                            self.stops.get(&stop).map_or((p.position, p.heading), |s| {
                                away_from_stop(s, p.position, p.id)
                            });
                        abandoned.push((i, stop, x.spot, p.position, heading, away));
                    } else {
                        w.stamp = wstamp;
                    }
                }
                Task::ToBus | Task::WalkingToBus | Task::WalkingToBusstop => {
                    w.stamp = wstamp;
                }
                _ => {}
            }
        }
        self.demand.waiters.retain(|_, w| w.stamp == wstamp);
        let mut remove = Vec::new();
        for (i, stop, spot, pos, heading, away) in abandoned {
            if let Some(k) = spot {
                self.free_spot(stop, k);
            }
            if let Some(x) = self.pax_mut(i) {
                x.spot = None;
                x.stop = None;
            }
            if debug_pax() {
                log::info!(
                    "t={:.1} pax {} gave up waiting at stop {stop}",
                    self.time,
                    self.people[i].label()
                );
            }
            self.walk_street_from_bus(i, pos, heading, Some(stop), away, world, &mut remove);
        }
    }
}

#[cfg(test)]
#[path = "demand_tests.rs"]
mod tests;
