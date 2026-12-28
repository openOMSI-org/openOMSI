//! Whole-route live timetable prediction (updated every 5 seconds, or immediately on
//! navigation path changes), independent of the map's authored `.ttp`/`.ttl` stop times.

use super::*;
use omsi_sim::ai_traffic::lights::SECOND_STOP_MIN_GAP;

const UPDATE_INTERVAL_S: f32 = 5.0;
const OBSERVE_INTERVAL_S: f32 = 0.25;
const BLEND_DIST_M: f64 = 150.0;
const DEFAULT_DWELL_S: f64 = 25.0;
const BUS_ACCEL_MPS2: f64 = 1.0;
const DEFAULT_SPEED_LIMIT_KMH: f32 = 50.0;
const MIN_CRUISE_MPS: f64 = 1.5;
const LIGHT_STOP_SPEED_KMH: f32 = 3.0;
const LIGHT_PROXIMITY_M: f32 = 35.0;
const UNLOADED_LIGHT_FALLBACK_WAIT_S: f64 = 20.0;
pub const DEFAULT_BUS_MAX_SPEED_KMH: f32 = 80.0;
pub const MIN_BUS_MAX_SPEED_KMH: f32 = 40.0;
pub const MAX_BUS_MAX_SPEED_KMH: f32 = 160.0;
const MAX_OVERSPEED_RATIO: f64 = 2.0;

#[derive(Clone, Copy, Debug)]
pub(super) enum StopAnchor {
    OnRoute(usize, f32),
    /// Stop outside 25 m search radius; optional nearest route point `(lane_idx, s)`
    /// to resume from if a later stop matches the route.
    Fallback(Option<(usize, f32)>),
}

pub(super) struct LivePredictionState {
    pub(super) enabled: bool,
    max_speed_kmh: f32,
    timer: f32,
    observe_dt: f32,
    last_trip_key: String,
    last_first_stop: Option<i64>,
    last_path_version: u64,
    route_lights: Vec<Option<(usize, usize)>>,
    route_lights_key: (u64, u64, u64),
    cached_stop_anchors: Vec<StopAnchor>,
    cached_stop_ids: Vec<i64>,
    anchors_path_version: u64,
    observed_ratio: f64,
    observed_cap_mps: Option<f64>,
    stopped_s: f64,
    at_red_light: bool,
    red_light_wait_s: Option<f64>,
    red_light: Option<(usize, usize)>,
    predictions: Vec<(i64, f64)>,
    laws: TrafficLaws,
}

impl Default for LivePredictionState {
    fn default() -> Self {
        Self {
            enabled: false,
            max_speed_kmh: DEFAULT_BUS_MAX_SPEED_KMH,
            timer: 0.0,
            observe_dt: 0.0,
            last_trip_key: String::new(),
            last_first_stop: None,
            last_path_version: u64::MAX,
            route_lights: Vec::new(),
            route_lights_key: (u64::MAX, u64::MAX, u64::MAX),
            cached_stop_anchors: Vec::new(),
            cached_stop_ids: Vec::new(),
            anchors_path_version: u64::MAX,
            observed_ratio: 0.90,
            observed_cap_mps: None,
            stopped_s: 0.0,
            at_red_light: false,
            red_light_wait_s: None,
            red_light: None,
            predictions: Vec::new(),
            laws: TrafficLaws::default(),
        }
    }
}

impl LivePredictionState {
    pub(super) fn clear_predictions(&mut self) {
        self.predictions.clear();
        self.cached_stop_anchors.clear();
        self.cached_stop_ids.clear();
        self.anchors_path_version = u64::MAX;
        self.route_lights.clear();
        self.route_lights_key = (u64::MAX, u64::MAX, u64::MAX);
        self.stopped_s = 0.0;
        self.at_red_light = false;
        self.red_light_wait_s = None;
        self.red_light = None;
        self.timer = 0.0;
        self.observe_dt = 0.0;
    }

    pub(super) fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            if on {
                self.timer = 0.0;
                self.observe_dt = 0.0;
            } else {
                self.clear_predictions();
            }
        }
    }

    pub(super) fn set_max_speed_kmh(&mut self, kmh: f32) {
        let clamped = kmh.clamp(MIN_BUS_MAX_SPEED_KMH, MAX_BUS_MAX_SPEED_KMH);
        if (self.max_speed_kmh - clamped).abs() > 0.01 {
            self.max_speed_kmh = clamped;
            if self.enabled {
                self.timer = 0.0;
            }
        }
    }

    pub(super) fn predictions(&self) -> Option<&[(i64, f64)]> {
        (self.enabled && !self.predictions.is_empty()).then_some(&self.predictions)
    }

    pub(super) fn sync_route_lights(
        &mut self,
        net: &Network,
        route_lanes: &[usize],
        path_version: u64,
        traffic_net: Option<&Network>,
        traffic_gen: u64,
        global_version: u64,
    ) {
        let Some(t_net) = traffic_net else {
            self.route_lights.clear();
            self.route_lights_key = (u64::MAX, u64::MAX, u64::MAX);
            return;
        };
        let key = (path_version, traffic_gen, global_version);
        if self.route_lights_key == key && self.route_lights.len() == route_lanes.len() {
            return;
        }
        self.route_lights.clear();
        self.route_lights.reserve(route_lanes.len());
        let same_net = std::ptr::eq(net, t_net);
        if same_net {
            for &l in route_lanes {
                self.route_lights
                    .push(t_net.lanes.get(l).and_then(|la| la.traffic_light));
            }
        } else {
            let mut tl_by_global: HashMap<usize, (usize, usize)> = HashMap::new();
            for (ti, lane) in t_net.lanes.iter().enumerate() {
                let Some(tl) = lane.traffic_light else {
                    continue;
                };
                for g in super::same_paths(net, t_net, ti) {
                    tl_by_global.insert(g, tl);
                }
            }
            for l in route_lanes {
                self.route_lights.push(tl_by_global.get(l).copied());
            }
        }
        self.route_lights = lights_that_hold(net, route_lanes, &self.route_lights);
        self.route_lights_key = key;
    }

    /// Observe live driving conditions: stopped time at red lights, cruising speed ratio
    /// against lane speed limits, and driver/vehicle speed caps.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe(
        &mut self,
        net: &Network,
        route_lanes: &[usize],
        progress: usize,
        s_on_lane: f32,
        lights: Option<&[omsi_sim::traffic::TrafficLightController]>,
        route_jam: &HashMap<usize, f32>,
        stops: &[NavStop],
        bus: DVec3,
        speed_kmh: f32,
        dt: f32,
    ) {
        if dt <= 0.0 {
            return;
        }
        let speed_mps = (speed_kmh.abs() as f64) / 3.6;
        let near_first_stop = stops
            .first()
            .is_some_and(|st| (st.position - bus).truncate().length() < 20.0);

        if speed_kmh.abs() < LIGHT_STOP_SPEED_KMH && !near_first_stop {
            self.stopped_s += dt as f64;
            let mut ahead_m = -s_on_lane;
            self.at_red_light = false;
            self.red_light_wait_s = None;
            self.red_light = None;
            for (step, &l) in route_lanes.iter().skip(progress).enumerate() {
                // Entry light of the current lane is already behind the bus once past s = 0.
                if !(step == 0 && s_on_lane > 0.0) {
                    if let Some((ctrl_idx, light_idx)) =
                        self.route_lights.get(progress + step).copied().flatten()
                    {
                        let wait = lights
                            .and_then(|ls| ls.get(ctrl_idx))
                            .and_then(|c| c.wait_at(light_idx, 0.0));
                        match wait {
                            Some(w) if w > 0.0 => {
                                self.at_red_light = true;
                                self.red_light_wait_s = Some(w);
                                self.red_light = Some((ctrl_idx, light_idx));
                                break;
                            }
                            None if self.stopped_s > 2.0 => {
                                self.at_red_light = true;
                                self.red_light_wait_s = None;
                                self.red_light = Some((ctrl_idx, light_idx));
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                let Some(lane) = net.lanes.get(l) else {
                    break;
                };
                ahead_m += lane.length();
                if ahead_m > LIGHT_PROXIMITY_M {
                    break;
                }
            }
        } else {
            self.stopped_s = 0.0;
            self.at_red_light = false;
            self.red_light_wait_s = None;
            self.red_light = None;
        }

        let cur_lane = route_lanes.get(progress).copied();
        let in_jam = cur_lane
            .and_then(|l| route_jam.get(&l))
            .copied()
            .unwrap_or(0.0)
            > 0.35;

        if speed_kmh.abs() >= 15.0 && !in_jam && !self.at_red_light {
            let limit_kmh = cur_lane
                .and_then(|l| net.lanes.get(l))
                .map(|l| {
                    l.speed_limit_kmh
                        .unwrap_or(self.laws.default_speed_limit_kmh)
                })
                .filter(|&v| v > 1.0)
                .unwrap_or(DEFAULT_SPEED_LIMIT_KMH);
            let limit_mps = (limit_kmh as f64) / 3.6;
            let ratio = (speed_mps / limit_mps).clamp(0.45, MAX_OVERSPEED_RATIO);
            let tau = if ratio > 1.0 { 8.0 } else { 15.0 };
            let k_ratio = 1.0 - (-(dt as f64) / tau).exp();
            self.observed_ratio += (ratio - self.observed_ratio) * k_ratio;

            if limit_mps >= 19.4 && speed_mps >= 11.0 && speed_mps < limit_mps * 0.92 {
                let k_cap = 1.0 - (-(dt as f64) / 12.0).exp();
                self.observed_cap_mps = Some(match self.observed_cap_mps {
                    Some(c) => c + (speed_mps - c) * k_cap,
                    None => speed_mps,
                });
            } else if speed_mps >= limit_mps {
                self.observed_cap_mps = None;
            } else if let Some(cap) = self.observed_cap_mps {
                if speed_mps > cap {
                    let k_up = 1.0 - (-(dt as f64) / 2.0).exp();
                    self.observed_cap_mps = Some(cap + (speed_mps - cap) * k_up);
                }
            }
        }
    }

    /// Observe at 4 Hz when enabled, and recompute the full-route prediction every 5 s
    /// (or immediately on trip, next-stop, or navigation path change).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(
        &mut self,
        net: &Network,
        trip_key: &str,
        path_version: u64,
        route_lanes: &[usize],
        progress: usize,
        s_on_lane: f32,
        traffic: Option<(&Network, &[omsi_sim::traffic::TrafficLightController])>,
        traffic_gen: u64,
        global_version: u64,
        route_jam: &HashMap<usize, f32>,
        stops: &[NavStop],
        bus: DVec3,
        speed_kmh: f32,
        now: f64,
        dt: f32,
        paused: bool,
    ) {
        if !self.enabled {
            return;
        }
        if stops.is_empty() {
            self.predictions.clear();
            self.cached_stop_anchors.clear();
            self.cached_stop_ids.clear();
            self.anchors_path_version = u64::MAX;
            if self.last_trip_key != trip_key {
                self.last_trip_key.clear();
                self.last_trip_key.push_str(trip_key);
            }
            self.last_first_stop = None;
            self.last_path_version = path_version;
            return;
        }
        let first_stop = stops.first().map(|s| s.object_id);
        let changed = self.predictions.is_empty()
            || self.last_trip_key != trip_key
            || self.last_first_stop != first_stop
            || self.last_path_version != path_version;
        if !paused {
            self.timer -= dt;
            self.observe_dt += dt;
        }
        let will_recompute = changed || self.timer <= 0.0;
        let will_observe = !paused && (self.observe_dt >= OBSERVE_INTERVAL_S || will_recompute);

        if will_recompute || (will_observe && speed_kmh.abs() < LIGHT_STOP_SPEED_KMH) {
            self.sync_route_lights(
                net,
                route_lanes,
                path_version,
                traffic.map(|(n, _)| n),
                traffic_gen,
                global_version,
            );
        }
        if will_observe {
            let obs_dt = std::mem::take(&mut self.observe_dt);
            self.observe(
                net,
                route_lanes,
                progress,
                s_on_lane,
                traffic.map(|(_, ls)| ls),
                route_jam,
                stops,
                bus,
                speed_kmh,
                obs_dt,
            );
        }
        if will_recompute {
            let can_slice = self.anchors_path_version == path_version
                && stops.len() <= self.cached_stop_ids.len()
                && self.cached_stop_anchors.len() == self.cached_stop_ids.len()
                && {
                    let drop = self.cached_stop_ids.len() - stops.len();
                    self.cached_stop_ids[drop..]
                        .iter()
                        .zip(stops)
                        .all(|(&id, s)| id == s.object_id)
                };
            if can_slice {
                let drop = self.cached_stop_ids.len() - stops.len();
                if drop > 0 {
                    self.cached_stop_ids.drain(..drop);
                    self.cached_stop_anchors.drain(..drop);
                }
            } else {
                self.cached_stop_anchors =
                    resolve_stop_anchors(net, route_lanes, progress, s_on_lane, stops);
                self.cached_stop_ids = stops.iter().map(|s| s.object_id).collect();
                self.anchors_path_version = path_version;
            }
            self.timer = UPDATE_INTERVAL_S;
            if self.last_trip_key != trip_key {
                self.last_trip_key.clear();
                self.last_trip_key.push_str(trip_key);
            }
            self.last_first_stop = first_stop;
            self.last_path_version = path_version;
            let mut out = std::mem::take(&mut self.predictions);
            out.clear();
            simulate_stops_into(
                route_lanes,
                progress,
                s_on_lane,
                net,
                traffic.map(|(_, ls)| ls),
                &self.route_lights,
                &self.cached_stop_anchors,
                route_jam,
                stops,
                bus,
                speed_kmh,
                now,
                self,
                &mut out,
            );
            self.predictions = out;
        }
    }

    pub(crate) fn with_laws(laws: &TrafficLaws) -> LivePredictionState {
        LivePredictionState {
            laws: laws.clone(),
            ..Default::default()
        }
    }
}

fn fallback_speed_mps(state: &LivePredictionState, max_speed_mps: f64) -> f64 {
    let mut v = (DEFAULT_SPEED_LIMIT_KMH as f64 / 3.6) * state.observed_ratio;
    if let Some(cap) = state.observed_cap_mps {
        v = v.min(cap);
    }
    v.min(max_speed_mps).max(MIN_CRUISE_MPS)
}

/// Integrate travel time across `seg_len` when only the first `BLEND_DIST_M` from the bus
/// blends in `bus_speed_mps`; any remainder cruises at `v_cruise`.
fn segment_travel_time(
    seg_len: f64,
    dist_from_bus: f64,
    v_cruise: f64,
    bus_speed_mps: f64,
) -> (f64, f64) {
    if seg_len <= 0.0 {
        return (0.0, v_cruise);
    }
    if bus_speed_mps <= 1.0 || dist_from_bus >= BLEND_DIST_M {
        return (seg_len / v_cruise, v_cruise);
    }
    let blend_len = (BLEND_DIST_M - dist_from_bus).min(seg_len);
    let cruise_len = seg_len - blend_len;
    let w0 = 1.0 - (dist_from_bus / BLEND_DIST_M).clamp(0.0, 1.0);
    let w1 = 1.0 - ((dist_from_bus + blend_len) / BLEND_DIST_M).clamp(0.0, 1.0);
    let v0 = (v_cruise * (1.0 - w0) + bus_speed_mps * w0).max(MIN_CRUISE_MPS);
    let v1 = (v_cruise * (1.0 - w1) + bus_speed_mps * w1).max(MIN_CRUISE_MPS);
    let blend_t = if (v1 - v0).abs() < 1e-6 {
        blend_len / (0.5 * (v0 + v1))
    } else {
        blend_len * (v1 / v0).ln() / (v1 - v0)
    };
    let end_v = if cruise_len > 0.0 { v_cruise } else { v1 };
    (blend_t + cruise_len / v_cruise, end_v)
}

/// Nearest point along `route_lanes` in `[from_k..=to_k]` (clamped to `[from_s, to_s]`)
/// to `pos`, used to resume route simulation after an unmatched stop.
fn nearest_route_point(
    net: &Network,
    route_lanes: &[usize],
    from_k: usize,
    from_s: f32,
    to_k: usize,
    to_s: f32,
    pos: DVec3,
) -> Option<(usize, f32)> {
    let hi = to_k.min(route_lanes.len().saturating_sub(1));
    if from_k > hi || route_lanes.is_empty() {
        return None;
    }
    let mut best: Option<(usize, f32, f64)> = None;
    for k in from_k..=hi {
        let Some(lane) = net.lanes.get(route_lanes[k]) else {
            continue;
        };
        let min_s = if k == from_k { from_s.max(0.0) } else { 0.0 };
        let max_s = if k == to_k {
            to_s.clamp(0.0, lane.length())
        } else {
            lane.length()
        };
        if min_s > max_s {
            continue;
        }
        let s = lane
            .nearest_point(pos)
            .map_or(min_s, |(s, _)| s.clamp(min_s, max_s));
        let d2 = (lane.at(s).0 - pos).truncate().length_squared();
        if best.is_none_or(|b| d2 < b.2) {
            best = Some((k, s, d2));
        }
    }
    best.map(|(k, s, _)| (k, s))
}

/// Resolve each stop's anchor along `route_lanes` sequentially.
pub(super) fn resolve_stop_anchors(
    net: &Network,
    route_lanes: &[usize],
    progress: usize,
    s_on_lane: f32,
    stops: &[NavStop],
) -> Vec<StopAnchor> {
    let mut raw = Vec::with_capacity(stops.len());
    let mut cur_k = progress.min(route_lanes.len());
    let mut cur_s = s_on_lane.max(0.0);
    for st in stops {
        let found = if cur_k < route_lanes.len() {
            super::stop_on_route(net, route_lanes, cur_k, st.position, |k, s| {
                k > cur_k || s >= cur_s - 5.0
            })
        } else {
            None
        };
        if let Some((stop_k, stop_s)) = found {
            cur_k = stop_k;
            cur_s = stop_s;
        }
        raw.push(found);
    }

    let mut anchors = Vec::with_capacity(stops.len());
    let mut prev_k = progress.min(route_lanes.len());
    let mut prev_s = s_on_lane.max(0.0);
    for (i, &found) in raw.iter().enumerate() {
        match found {
            Some((k, s)) => {
                anchors.push(StopAnchor::OnRoute(k, s));
                prev_k = k;
                prev_s = s;
            }
            None => {
                let resume = raw
                    .get(i + 1)
                    .copied()
                    .flatten()
                    .and_then(|(next_k, next_s)| {
                        nearest_route_point(
                            net,
                            route_lanes,
                            prev_k,
                            prev_s,
                            next_k,
                            next_s,
                            stops[i].position,
                        )
                    });
                anchors.push(StopAnchor::Fallback(resume));
            }
        }
    }
    anchors
}

fn lane_crossing_object(lane: &omsi_sim::traffic::Lane) -> Option<((i32, i32), i64)> {
    lane.key
        .filter(|_| lane.source == 2)
        .map(|key| (key.tile, key.id))
}

/// The route's lights without those inside a crossing that do not hold the bus again: another
/// approach's on a path its turn joins, or a stop line right behind the one just passed (as
/// `omsi_sim::ai_traffic::lights::entry_light` does for the cars).
fn lights_that_hold(
    net: &Network,
    route_lanes: &[usize],
    route_lights: &[Option<(usize, usize)>],
) -> Vec<Option<(usize, usize)>> {
    let object = |l: usize| net.lanes.get(l).and_then(lane_crossing_object);
    let mut held = route_lights.to_vec();
    for (k, &l) in route_lanes.iter().enumerate() {
        let (Some(light), Some(here)) = (route_lights[k], object(l)) else {
            continue;
        };
        let mut gap = 0.0;
        for i in (0..k).rev() {
            if object(route_lanes[i]) != Some(here) {
                break;
            }
            gap += net.lanes[route_lanes[i]].length();
            let Some(passed) = route_lights[i] else {
                continue;
            };
            let joins_an_approach = net
                .prev
                .get(l)
                .is_some_and(|p| p.iter().any(|&x| object(x) != Some(here)));
            if passed != light && (joins_an_approach || gap < SECOND_STOP_MIN_GAP) {
                held[k] = None;
            }
            break;
        }
    }
    held
}

fn initial_active_crossing(
    net: &Network,
    route_lanes: &[usize],
    route_lights: &[Option<(usize, usize)>],
    start_k: usize,
    start_s: f32,
) -> (Option<(usize, usize)>, Option<((i32, i32), i64)>) {
    let cur_crossing = route_lanes
        .get(start_k)
        .and_then(|&li| net.lanes.get(li))
        .and_then(lane_crossing_object);
    if start_s > 0.0 {
        if let Some(light) = route_lights.get(start_k).copied().flatten() {
            return (Some(light), cur_crossing);
        }
    }
    if let Some(here) = cur_crossing {
        for j in (0..start_k.min(route_lanes.len())).rev() {
            if net.lanes.get(route_lanes[j]).and_then(lane_crossing_object) != Some(here) {
                break;
            }
            if let Some(light) = route_lights.get(j).copied().flatten() {
                return (Some(light), Some(here));
            }
        }
    }
    (None, None)
}

/// Simulate arrival times for all upcoming stops sequentially along `route_lanes`,
/// writing into `out`. Does not read or use `stop.arrival` from authored timetables.
#[allow(clippy::too_many_arguments)]
pub(super) fn simulate_stops_into(
    route_lanes: &[usize],
    progress: usize,
    s_on_lane: f32,
    net: &Network,
    lights: Option<&[omsi_sim::traffic::TrafficLightController]>,
    route_lights: &[Option<(usize, usize)>],
    stop_anchors: &[StopAnchor],
    route_jam: &HashMap<usize, f32>,
    stops: &[NavStop],
    bus: DVec3,
    speed_kmh: f32,
    now: f64,
    state: &LivePredictionState,
    out: &mut Vec<(i64, f64)>,
) {
    out.clear();
    if stops.is_empty() {
        return;
    }
    let mut sim_t = if state.at_red_light {
        state
            .red_light_wait_s
            .unwrap_or_else(|| state.stopped_s.min(300.0))
    } else if state.stopped_s > 5.0 {
        state.stopped_s.clamp(5.0, 60.0) * 0.5
    } else {
        0.0
    };

    let max_speed_mps = (state.max_speed_kmh as f64) / 3.6;
    let bus_speed_mps = (speed_kmh.abs() as f64) / 3.6;
    let mut dist_from_bus = 0.0f64;
    let mut cur_k = progress.min(route_lanes.len());
    let mut cur_s = s_on_lane.max(0.0);
    let mut entered_lane: Option<usize> = (cur_s > 0.0).then_some(cur_k);
    let mut pending_red_light: Option<(usize, usize)> = if state.at_red_light {
        state.red_light
    } else {
        None
    };
    let (mut active_light, mut active_crossing) =
        initial_active_crossing(net, route_lanes, route_lights, cur_k, cur_s);
    let mut off_route_pos: Option<DVec3> = None;
    let mut pending_resume: Option<(usize, f32)> = None;

    for (idx, st) in stops.iter().enumerate() {
        let mut v_approach = (DEFAULT_SPEED_LIMIT_KMH as f64 / 3.6) * state.observed_ratio;
        let anchor = stop_anchors
            .get(idx)
            .copied()
            .unwrap_or(StopAnchor::Fallback(None));

        match anchor {
            StopAnchor::OnRoute(stop_k, stop_s) => {
                if let Some(from_pos) = off_route_pos.take() {
                    let (rk, rs) = pending_resume
                        .take()
                        .map(|(k, s)| {
                            if k < cur_k || (k == cur_k && s < cur_s) {
                                (cur_k, cur_s)
                            } else if k > stop_k || (k == stop_k && s > stop_s) {
                                (stop_k, stop_s)
                            } else {
                                (k, s)
                            }
                        })
                        .unwrap_or((stop_k, stop_s));
                    if let Some(lane) = route_lanes.get(rk).and_then(|&li| net.lanes.get(li)) {
                        let rejoin = (lane.at(rs).0 - from_pos).truncate().length() * 1.2;
                        let v = fallback_speed_mps(state, max_speed_mps);
                        sim_t += rejoin / v;
                        dist_from_bus += rejoin;
                        v_approach = v;
                    }
                    cur_k = rk;
                    cur_s = rs;
                    entered_lane = (rs > 0.0).then_some(rk);
                    pending_red_light = None;
                    (active_light, active_crossing) =
                        initial_active_crossing(net, route_lanes, route_lights, rk, rs);
                }

                if stop_k >= cur_k && stop_k < route_lanes.len() {
                    for k in cur_k..=stop_k {
                        let Some(lane) = net.lanes.get(route_lanes[k]) else {
                            continue;
                        };
                        if entered_lane != Some(k) {
                            entered_lane = Some(k);
                            if dist_from_bus > LIGHT_PROXIMITY_M as f64 {
                                pending_red_light = None;
                            }
                            let lane_crossing = lane_crossing_object(lane);
                            if let Some((ctrl_idx, light_idx)) =
                                route_lights.get(k).copied().flatten()
                            {
                                let light = (ctrl_idx, light_idx);
                                if pending_red_light == Some(light) {
                                    pending_red_light = None;
                                    active_light = Some(light);
                                    active_crossing = lane_crossing;
                                } else if active_light != Some(light) {
                                    active_light = Some(light);
                                    active_crossing = lane_crossing;
                                    let wait = lights
                                        .and_then(|ls| ls.get(ctrl_idx))
                                        .and_then(|c| c.wait_at(light_idx, sim_t))
                                        .unwrap_or(UNLOADED_LIGHT_FALLBACK_WAIT_S);
                                    sim_t += wait;
                                } else {
                                    active_crossing = lane_crossing;
                                }
                            } else {
                                let same_crossing =
                                    active_crossing.is_some() && lane_crossing == active_crossing;
                                if !same_crossing {
                                    active_light = None;
                                    active_crossing = None;
                                }
                            }
                        }

                        let start_s = if k == cur_k { cur_s as f64 } else { 0.0 };
                        let end_s = if k == stop_k {
                            (stop_s as f64).clamp(0.0, lane.length() as f64)
                        } else {
                            lane.length() as f64
                        };
                        let seg_len = (end_s - start_s).max(0.0);
                        let limit = lane
                            .speed_limit_kmh
                            .unwrap_or(state.laws.default_speed_limit_kmh);
                        let limit_kmh = if limit > 1.0 {
                            limit
                        } else {
                            DEFAULT_SPEED_LIMIT_KMH
                        };
                        let mut v_cruise = (limit_kmh as f64 / 3.6) * state.observed_ratio;
                        if let Some(cap) = state.observed_cap_mps {
                            v_cruise = v_cruise.min(cap);
                        }
                        v_cruise = v_cruise.min(max_speed_mps);
                        if let Some(&jam) = route_jam.get(&route_lanes[k]) {
                            if jam > 0.1 {
                                v_cruise *= (1.0 - jam as f64 * 0.85).max(0.15);
                            }
                        }
                        v_cruise = v_cruise.max(MIN_CRUISE_MPS);

                        let (seg_t, end_v) =
                            segment_travel_time(seg_len, dist_from_bus, v_cruise, bus_speed_mps);
                        v_approach = end_v;
                        sim_t += seg_t;
                        dist_from_bus += seg_len;
                    }
                    cur_s = if stop_k == cur_k {
                        cur_s.max(stop_s)
                    } else {
                        stop_s
                    };
                    cur_k = stop_k;
                }
            }
            StopAnchor::Fallback(resume) => {
                let prev_pos = off_route_pos.unwrap_or_else(|| {
                    if idx == 0 {
                        bus
                    } else {
                        stops[idx - 1].position
                    }
                });
                let straight = (st.position - prev_pos).truncate().length() * 1.2;
                let v = fallback_speed_mps(state, max_speed_mps);
                v_approach = v;
                sim_t += straight / v;
                dist_from_bus += straight;
                off_route_pos = Some(st.position);
                pending_resume = resume;
            }
        }

        if st.closed.is_none() {
            sim_t += v_approach.min(15.0) / BUS_ACCEL_MPS2;
        }
        out.push((st.object_id, now + sim_t));
        if st.closed.is_none() && idx + 1 < stops.len() {
            sim_t += DEFAULT_DWELL_S;
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(super) fn simulate_stops(
    route_lanes: &[usize],
    progress: usize,
    s_on_lane: f32,
    net: &Network,
    lights: Option<&[omsi_sim::traffic::TrafficLightController]>,
    route_lights: &[Option<(usize, usize)>],
    stop_anchors: &[StopAnchor],
    route_jam: &HashMap<usize, f32>,
    stops: &[NavStop],
    bus: DVec3,
    speed_kmh: f32,
    now: f64,
    state: &LivePredictionState,
) -> Vec<(i64, f64)> {
    let mut out = Vec::with_capacity(stops.len());
    simulate_stops_into(
        route_lanes,
        progress,
        s_on_lane,
        net,
        lights,
        route_lights,
        stop_anchors,
        route_jam,
        stops,
        bus,
        speed_kmh,
        now,
        state,
        &mut out,
    );
    out
}

impl Navigator {
    pub fn set_live_prediction(&mut self, on: bool) {
        self.live_prediction.set_enabled(on);
    }

    pub fn set_live_prediction_max_speed_kmh(&mut self, kmh: f32) {
        self.live_prediction.set_max_speed_kmh(kmh);
    }

    pub fn predicted_stop_times(&self) -> Option<&[(i64, f64)]> {
        if self.destination.is_some() {
            return None;
        }
        self.live_prediction.predictions()
    }

    pub(super) fn update_live_prediction(&mut self, f: &NavFrame) {
        if !self.live_prediction.enabled {
            return;
        }
        if self.destination.is_some() {
            self.live_prediction.clear_predictions();
            return;
        }
        let Some(net) = self.global.as_deref().or(f.traffic.map(|t| &t.net)) else {
            return;
        };
        self.live_prediction.update(
            net,
            &self.route.key,
            self.route.path_version,
            &self.route.lanes,
            self.route.progress,
            self.route.s,
            f.traffic.map(|t| (&t.net, t.lights.as_slice())),
            f.traffic.map_or(0, |t| t.lanes_generation),
            self.global_version,
            &self.route_jam,
            &f.stops,
            f.bus,
            f.speed_kmh,
            f.time,
            f.dt,
            f.paused,
        );
    }

    /// Minimal per-frame path when the navigator HUD, city map, arrows, and screens are all
    /// inactive and only live timetable prediction is enabled.
    pub(super) fn frame_live_prediction_only(&mut self, f: &NavFrame) {
        self.invalidate_next_stop_distance();
        if self.destination.is_some() || f.stops.is_empty() {
            self.live_prediction.clear_predictions();
            return;
        }
        self.time += f.dt;
        self.date = f.date;
        self.day_clock = (f.time, f.weekday);
        self.poll_map_jobs();
        let f2;
        let f = if f.stops.iter().any(|s| s.position == DVec3::ZERO) {
            f2 = NavFrame {
                stops: f
                    .stops
                    .iter()
                    .filter_map(|s| {
                        if s.position == DVec3::ZERO {
                            self.stop_pos.get(&s.object_id).map(|p| NavStop {
                                position: *p,
                                ..s.clone()
                            })
                        } else {
                            Some(s.clone())
                        }
                    })
                    .collect(),
                ..f.clone_ref()
            };
            &f2
        } else {
            f
        };
        self.follow(f);
        self.update_congestion(f);
        self.update_live_prediction(f);
    }
}

#[cfg(test)]
#[path = "live_prediction_tests.rs"]
mod tests;
