//! Whole-route live timetable prediction (updated every 5 seconds, or immediately on
//! navigation path changes), independent of the map's authored `.ttp`/`.ttl` stop times.

use super::*;

const UPDATE_INTERVAL_S: f32 = 5.0;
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

pub(super) struct LivePredictionState {
    pub(super) enabled: bool,
    max_speed_kmh: f32,
    timer: f32,
    last_trip_key: String,
    last_first_stop: Option<i64>,
    last_path_version: u64,
    light_map: HashMap<usize, (usize, usize)>,
    light_map_gen: (u64, u64),
    cached_stop_anchors: Vec<Option<(usize, f32)>>,
    anchors_key: (u64, Option<i64>, usize),
    observed_ratio: f64,
    observed_cap_mps: Option<f64>,
    stopped_s: f64,
    at_red_light: bool,
    red_light_wait_s: Option<f64>,
    predictions: Vec<(i64, f64)>,
}

impl Default for LivePredictionState {
    fn default() -> Self {
        Self {
            enabled: false,
            max_speed_kmh: DEFAULT_BUS_MAX_SPEED_KMH,
            timer: 0.0,
            last_trip_key: String::new(),
            last_first_stop: None,
            last_path_version: u64::MAX,
            light_map: HashMap::new(),
            light_map_gen: (u64::MAX, u64::MAX),
            cached_stop_anchors: Vec::new(),
            anchors_key: (u64::MAX, None, 0),
            observed_ratio: 0.90,
            observed_cap_mps: None,
            stopped_s: 0.0,
            at_red_light: false,
            red_light_wait_s: None,
            predictions: Vec::new(),
        }
    }
}

impl LivePredictionState {
    pub(super) fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            if on {
                self.timer = 0.0;
            } else {
                self.predictions.clear();
                self.stopped_s = 0.0;
                self.at_red_light = false;
                self.red_light_wait_s = None;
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

    pub(super) fn sync_light_map(
        &mut self,
        net: &Network,
        traffic_net: Option<&Network>,
        traffic_gen: u64,
        global_version: u64,
    ) {
        let Some(t_net) = traffic_net else {
            self.light_map.clear();
            self.light_map_gen = (u64::MAX, u64::MAX);
            return;
        };
        if self.light_map_gen == (traffic_gen, global_version) {
            return;
        }
        self.light_map.clear();
        let same_net = std::ptr::eq(net, t_net);
        for (i, lane) in t_net.lanes.iter().enumerate() {
            let Some(tl) = lane.traffic_light else {
                continue;
            };
            if same_net {
                self.light_map.insert(i, tl);
            } else {
                for g in super::same_paths(net, t_net, i) {
                    self.light_map.insert(g, tl);
                }
            }
        }
        self.light_map_gen = (traffic_gen, global_version);
    }

    /// Observe live driving conditions every frame: stopped time at red lights, cruising
    /// speed ratio against lane speed limits, and driver/vehicle speed caps.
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
            for &l in route_lanes.iter().skip(progress) {
                if let Some(&(ctrl_idx, light_idx)) = self.light_map.get(&l) {
                    let wait = lights
                        .and_then(|ls| ls.get(ctrl_idx))
                        .and_then(|c| c.wait_at(light_idx, 0.0));
                    match wait {
                        Some(w) if w > 0.0 => {
                            self.at_red_light = true;
                            self.red_light_wait_s = Some(w);
                            break;
                        }
                        None if self.stopped_s > 2.0 => {
                            self.at_red_light = true;
                            self.red_light_wait_s = None;
                            break;
                        }
                        _ => {}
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
                .map(|l| l.speed_limit_kmh)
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

    /// Observe every frame when enabled, and recompute the full-route prediction every 5 s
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
    ) {
        if !self.enabled {
            return;
        }
        if stops.is_empty() {
            self.predictions.clear();
            self.cached_stop_anchors.clear();
            self.last_trip_key = trip_key.to_string();
            self.last_first_stop = None;
            self.last_path_version = path_version;
            return;
        }
        self.sync_light_map(net, traffic.map(|(n, _)| n), traffic_gen, global_version);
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
            dt,
        );
        let first_stop = stops.first().map(|s| s.object_id);
        let changed = self.predictions.is_empty()
            || self.last_trip_key != trip_key
            || self.last_first_stop != first_stop
            || self.last_path_version != path_version;
        self.timer -= dt;
        if changed || self.timer <= 0.0 {
            let a_key = (path_version, first_stop, stops.len());
            if self.anchors_key != a_key || self.cached_stop_anchors.len() != stops.len() {
                self.cached_stop_anchors =
                    resolve_stop_anchors(net, route_lanes, progress, s_on_lane, stops);
                self.anchors_key = a_key;
            }
            self.timer = UPDATE_INTERVAL_S;
            self.last_trip_key = trip_key.to_string();
            self.last_first_stop = first_stop;
            self.last_path_version = path_version;
            self.predictions = simulate_stops(
                route_lanes,
                progress,
                s_on_lane,
                net,
                traffic.map(|(_, ls)| ls),
                &self.light_map,
                &self.cached_stop_anchors,
                route_jam,
                stops,
                bus,
                speed_kmh,
                now,
                self,
            );
        }
    }
}

/// Resolve each stop's `(lane_index, s)` along `route_lanes` sequentially.
pub(super) fn resolve_stop_anchors(
    net: &Network,
    route_lanes: &[usize],
    progress: usize,
    s_on_lane: f32,
    stops: &[NavStop],
) -> Vec<Option<(usize, f32)>> {
    let mut anchors = Vec::with_capacity(stops.len());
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
        anchors.push(found);
    }
    anchors
}

/// Simulate arrival times for all upcoming stops sequentially along `route_lanes`.
/// Does not read or use `stop.arrival` from the map's authored timetable files.
#[allow(clippy::too_many_arguments)]
pub(super) fn simulate_stops(
    route_lanes: &[usize],
    progress: usize,
    s_on_lane: f32,
    net: &Network,
    lights: Option<&[omsi_sim::traffic::TrafficLightController]>,
    light_map: &HashMap<usize, (usize, usize)>,
    stop_anchors: &[Option<(usize, f32)>],
    route_jam: &HashMap<usize, f32>,
    stops: &[NavStop],
    bus: DVec3,
    speed_kmh: f32,
    now: f64,
    state: &LivePredictionState,
) -> Vec<(i64, f64)> {
    let mut out = Vec::with_capacity(stops.len());
    if stops.is_empty() {
        return out;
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
    let mut last_ctrl: Option<usize> = None;

    for (idx, st) in stops.iter().enumerate() {
        let mut v_approach = (DEFAULT_SPEED_LIMIT_KMH as f64 / 3.6) * state.observed_ratio;
        let found = stop_anchors.get(idx).copied().flatten();

        if let Some((stop_k, stop_s)) = found {
            if stop_k >= cur_k && stop_k < route_lanes.len() {
                for k in cur_k..=stop_k {
                    let Some(lane) = net.lanes.get(route_lanes[k]) else {
                        continue;
                    };
                    let start_s = if k == cur_k { cur_s as f64 } else { 0.0 };
                    let end_s = if k == stop_k {
                        (stop_s as f64).clamp(0.0, lane.length() as f64)
                    } else {
                        lane.length() as f64
                    };
                    let seg_len = (end_s - start_s).max(0.0);
                    let limit_kmh = if lane.speed_limit_kmh > 1.0 {
                        lane.speed_limit_kmh
                    } else {
                        DEFAULT_SPEED_LIMIT_KMH
                    };
                    let mut v = (limit_kmh as f64 / 3.6) * state.observed_ratio;
                    if let Some(cap) = state.observed_cap_mps {
                        v = v.min(cap);
                    }
                    v = v.min(max_speed_mps);
                    if bus_speed_mps > 1.0 && dist_from_bus < 150.0 {
                        let w = 1.0 - (dist_from_bus / 150.0).clamp(0.0, 1.0);
                        v = v * (1.0 - w) + bus_speed_mps * w;
                    }
                    if let Some(&jam) = route_jam.get(&route_lanes[k]) {
                        if jam > 0.1 {
                            v *= (1.0 - jam as f64 * 0.85).max(0.15);
                        }
                    }
                    v = v.max(MIN_CRUISE_MPS);
                    v_approach = v;
                    sim_t += seg_len / v;
                    dist_from_bus += seg_len;

                    if !(k == cur_k && state.at_red_light) {
                        if let Some(&(ctrl_idx, light_idx)) = light_map.get(&route_lanes[k]) {
                            if last_ctrl != Some(ctrl_idx) {
                                last_ctrl = Some(ctrl_idx);
                                let wait = lights
                                    .and_then(|ls| ls.get(ctrl_idx))
                                    .and_then(|c| c.wait_at(light_idx, sim_t))
                                    .unwrap_or(UNLOADED_LIGHT_FALLBACK_WAIT_S);
                                sim_t += wait;
                            }
                        }
                    }
                }
                cur_k = stop_k;
                cur_s = stop_s;
            }
        } else {
            let prev_pos = if idx == 0 {
                bus
            } else {
                stops[idx - 1].position
            };
            let straight = (st.position - prev_pos).truncate().length() * 1.2;
            let mut v = (DEFAULT_SPEED_LIMIT_KMH as f64 / 3.6) * state.observed_ratio;
            if let Some(cap) = state.observed_cap_mps {
                v = v.min(cap);
            }
            v = v.min(max_speed_mps).max(MIN_CRUISE_MPS);
            v_approach = v;
            sim_t += straight / v;
            dist_from_bus += straight;
        }

        sim_t += v_approach.min(15.0) / BUS_ACCEL_MPS2;
        out.push((st.object_id, now + sim_t));
        if st.closed.is_none() && idx + 1 < stops.len() {
            sim_t += DEFAULT_DWELL_S;
        }
    }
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
        self.live_prediction.predictions()
    }

    pub(super) fn update_live_prediction(&mut self, f: &NavFrame) {
        if !self.live_prediction.enabled {
            return;
        }
        let global = self.global.clone();
        let Some(net) = global.as_deref().or(f.traffic.map(|t| &t.net)) else {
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
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_sim::traffic::{Lane, LaneBuilder, LaneKind, TrafficLightController};

    fn straight_lane(x0: f64, x1: f64, speed_limit_kmh: f32) -> Lane {
        let mut l = LaneBuilder::polyline(
            vec![DVec3::new(x0, 0.0, 0.0), DVec3::new(x1, 0.0, 0.0)],
            LaneKind::Street,
            3.0,
        );
        l.speed_limit_kmh = speed_limit_kmh;
        l
    }

    fn stop(id: i64, x: f64, bogus_authored_arrival: f64) -> NavStop {
        NavStop {
            object_id: id,
            position: DVec3::new(x, -2.0, 0.0),
            name: format!("Stop {id}"),
            arrival: bogus_authored_arrival,
            closed: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_sim(
        route_lanes: &[usize],
        progress: usize,
        s_on_lane: f32,
        net: &Network,
        lights: Option<&[omsi_sim::traffic::TrafficLightController]>,
        route_jam: &HashMap<usize, f32>,
        stops: &[NavStop],
        bus: DVec3,
        speed_kmh: f32,
        now: f64,
        state: &LivePredictionState,
    ) -> Vec<(i64, f64)> {
        let anchors = resolve_stop_anchors(net, route_lanes, progress, s_on_lane, stops);
        simulate_stops(
            route_lanes,
            progress,
            s_on_lane,
            net,
            lights,
            &state.light_map,
            &anchors,
            route_jam,
            stops,
            bus,
            speed_kmh,
            now,
            state,
        )
    }

    #[test]
    fn speed_limit_simulation_ignores_authored_times_and_adds_dwell() {
        let net = Network {
            lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
            ..Default::default()
        };
        let stops = vec![
            stop(10, 450.0, 99_999.0),
            stop(20, 900.0, 12_345.0),
        ];
        let state = LivePredictionState::default();
        let preds = run_sim(
            &[0],
            0,
            0.0,
            &net,
            None,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1000.0,
            &state,
        );
        assert_eq!(preds.len(), 2);
        // 50 km/h * 0.90 = 12.5 m/s; 450m / 12.5 + 12.5/1.0 = 36 + 12.5 = 48.5s
        assert!((preds[0].1 - 1048.5).abs() < 0.5, "got {:?}", preds);
        // + 25s dwell + 450m / 12.5 + 12.5s = +73.5s => 1122.0s
        assert!((preds[1].1 - 1122.0).abs() < 0.5, "got {:?}", preds);
    }

    #[test]
    fn driver_speed_cap_limits_highway_prediction() {
        let net = Network {
            lanes: vec![straight_lane(0.0, 2000.0, 100.0)],
            ..Default::default()
        };
        let stops = vec![stop(1, 1400.0, 0.0)];
        let mut state = LivePredictionState::default();
        state.set_max_speed_kmh(120.0);
        // Simulate driving at 70 km/h on a 100 km/h highway for 30s
        for _ in 0..30 {
            state.observe(
                &net,
                &[0],
                0,
                100.0,
                None,
                &HashMap::new(),
                &stops,
                DVec3::new(100.0, 0.0, 0.0),
                70.0,
                1.0,
            );
        }
        assert!(
            state.observed_cap_mps.is_some_and(|c| c < 22.0),
            "expected cap near 70 km/h (19.4 m/s), got {:?}",
            state.observed_cap_mps
        );
        let preds = run_sim(
            &[0],
            0,
            0.0,
            &net,
            None,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            70.0,
            1000.0,
            &state,
        );
        // Uncapped 100 km/h * 0.9 = 25 m/s (~71s). Capped near ~19.4 m/s should be > 82s.
        assert!(preds[0].1 - 1000.0 > 82.0, "got {:?}", preds);
    }

    #[test]
    fn traffic_light_wait_is_added_for_stopped_and_upcoming_red_lights() {
        let mut l0 = straight_lane(0.0, 25.0, 50.0);
        l0.traffic_light = Some((0, 0));
        let mut l1 = straight_lane(25.0, 525.0, 50.0);
        l1.traffic_light = Some((1, 0));
        let t_net = Network {
            lanes: vec![l0, l1],
            ..Default::default()
        };
        let mut lights = Vec::new();
        // Controller 0: currently at t=5s, red 0..30s => 25s wait right now
        let mut c0 = TrafficLightController::new(vec![vec![(0, 30.0), (6, 30.0)]], 60.0);
        c0.time = 5.0;
        lights.push(c0);
        // Controller 1: currently at t=10s, red 0..100s, green 100..120s
        let mut c1 = TrafficLightController::new(vec![vec![(0, 100.0), (6, 20.0)]], 120.0);
        c1.time = 10.0;
        lights.push(c1);

        let stops = vec![stop(1, 500.0, 0.0)];
        let mut state = LivePredictionState::default();
        state.set_max_speed_kmh(120.0);
        state.sync_light_map(&t_net, Some(&t_net), 1, 1);
        // Stopped at controller 0 (within 35m)
        state.observe(
            &t_net,
            &[0, 1],
            0,
            0.0,
            Some(lights.as_slice()),
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1.0,
        );
        assert!(state.at_red_light);
        assert_eq!(state.red_light_wait_s, Some(25.0));

        let preds = run_sim(
            &[0, 1],
            0,
            0.0,
            &t_net,
            Some(lights.as_slice()),
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1000.0,
            &state,
        );
        // 25s initial red wait + 500m/12.5s (40s) + controller 1 wait (at +65s, clock=75s, green at 100s => 25s wait) + 12.5s decel = 102.5s
        assert!((preds[0].1 - 1102.5).abs() < 1.0, "got {:?}", preds);
    }

    #[test]
    fn congestion_slows_predicted_arrival() {
        let net = Network {
            lanes: vec![straight_lane(0.0, 500.0, 50.0)],
            ..Default::default()
        };
        let stops = vec![stop(1, 450.0, 0.0)];
        let state = LivePredictionState::default();
        let free = run_sim(
            &[0],
            0,
            0.0,
            &net,
            None,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1000.0,
            &state,
        );
        let mut jam = HashMap::new();
        jam.insert(0, 0.8);
        let jammed = run_sim(
            &[0],
            0,
            0.0,
            &net,
            None,
            &jam,
            &stops,
            DVec3::ZERO,
            0.0,
            1000.0,
            &state,
        );
        assert!(jammed[0].1 > free[0].1 + 50.0, "free={free:?} jammed={jammed:?}");
    }

    #[test]
    fn updates_on_5_second_cadence_and_instantly_on_path_change() {
        let net = Network {
            lanes: vec![straight_lane(0.0, 1000.0, 50.0)],
            ..Default::default()
        };
        let stops = vec![stop(1, 500.0, 0.0)];
        let mut state = LivePredictionState::default();
        state.set_max_speed_kmh(120.0);
        state.set_enabled(true);

        // First call computes immediately at t=1000 (path_version = 1)
        state.update(
            &net,
            "trip_a",
            1,
            &[0],
            0,
            0.0,
            None,
            0,
            0,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1000.0,
            1.0,
        );
        let first = state.predictions().unwrap()[0].1;

        // 2s later with same path_version: should NOT recompute yet
        state.update(
            &net,
            "trip_a",
            1,
            &[0],
            0,
            0.0,
            None,
            0,
            0,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1002.0,
            2.0,
        );
        assert_eq!(state.predictions().unwrap()[0].1, first);

        // Another 3s later (5s total): SHOULD recompute
        state.update(
            &net,
            "trip_a",
            1,
            &[0],
            0,
            0.0,
            None,
            0,
            0,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1005.0,
            3.0,
        );
        let at_5s = state.predictions().unwrap()[0].1;
        assert!(at_5s > first + 4.0);

        // 1s later, navigation path changes (path_version = 2): MUST recompute immediately
        state.update(
            &net,
            "trip_a",
            2,
            &[0],
            0,
            0.0,
            None,
            0,
            0,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            0.0,
            1006.0,
            1.0,
        );
        assert!(state.predictions().unwrap()[0].1 > at_5s + 0.5);
    }

    #[test]
    fn bus_max_speed_limit_caps_highway_prediction() {
        let net = Network {
            lanes: vec![straight_lane(0.0, 2000.0, 100.0)],
            ..Default::default()
        };
        let stops = vec![stop(1, 1800.0, 0.0)];
        let mut state = LivePredictionState::default();
        state.set_max_speed_kmh(65.0);
        let preds = run_sim(
            &[0],
            0,
            0.0,
            &net,
            None,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            65.0,
            1000.0,
            &state,
        );
        // 65 km/h = 18.055 m/s -> 1800 / 18.055 + 15.0 ~= 114.7s
        // (without cap: 90 km/h = 25 m/s -> 1800 / 25 + 15 = 87s)
        assert!(preds[0].1 - 1000.0 > 110.0, "got {:?}", preds);
    }

    #[test]
    fn overspeeding_on_highway_speeds_up_prediction() {
        let net = Network {
            lanes: vec![straight_lane(0.0, 2000.0, 100.0)],
            ..Default::default()
        };
        let stops = vec![stop(1, 1800.0, 0.0)];
        let mut state = LivePredictionState::default();
        state.set_max_speed_kmh(140.0);
        for _ in 0..30 {
            state.observe(
                &net,
                &[0],
                0,
                100.0,
                None,
                &HashMap::new(),
                &stops,
                DVec3::new(100.0, 0.0, 0.0),
                130.0,
                1.0,
            );
        }
        assert!(state.observed_ratio > 1.2, "ratio={}", state.observed_ratio);
        let preds = run_sim(
            &[0],
            0,
            0.0,
            &net,
            None,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            130.0,
            1000.0,
            &state,
        );
        // At ~130 km/h (36.1 m/s): 1800/36.1 + 15 ~= 64.8s (< 75s, faster than 100 km/h limit's 79.8s)
        assert!(preds[0].1 - 1000.0 < 70.0, "got {:?}", preds);
    }

    #[test]
    fn overspeeding_on_30_road_scales_local_speed_and_respects_bus_max_speed() {
        let net = Network {
            lanes: vec![
                straight_lane(0.0, 600.0, 30.0),
                straight_lane(600.0, 2600.0, 100.0),
            ],
            ..Default::default()
        };
        let stops = vec![stop(1, 550.0, 0.0), stop(2, 2400.0, 0.0)];
        let mut state = LivePredictionState::default();
        state.set_max_speed_kmh(80.0);
        for _ in 0..30 {
            state.observe(
                &net,
                &[0, 1],
                0,
                50.0,
                None,
                &HashMap::new(),
                &stops,
                DVec3::new(50.0, 0.0, 0.0),
                50.0,
                1.0,
            );
        }
        assert!(state.observed_ratio > 1.5, "ratio={}", state.observed_ratio);
        let preds = run_sim(
            &[0, 1],
            0,
            0.0,
            &net,
            None,
            &HashMap::new(),
            &stops,
            DVec3::ZERO,
            50.0,
            1000.0,
            &state,
        );
        // Stop 1 (550m on 30 km/h road at ~50 km/h = 13.89 m/s): 550/13.89 + 13.9 ~= 53.5s (vs ~74s at 30 km/h)
        let leg1 = preds[0].1 - 1000.0;
        assert!(leg1 < 60.0, "leg1={leg1}");
        // Leg 2 (1850m mostly on 100 km/h highway, scaled to 166 km/h, MUST be capped at bus max 80 km/h = 22.22 m/s):
        // 50m/13.89 + 1800m/22.22 + 15s + 25s dwell ~= 124.6s (> 115s; uncapped 166 km/h would be ~80s)
        let leg2 = preds[1].1 - preds[0].1;
        assert!(leg2 > 115.0, "leg2={leg2}");
    }
}
