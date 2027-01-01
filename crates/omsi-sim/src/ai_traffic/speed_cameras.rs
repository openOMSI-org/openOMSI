use super::*;

pub const DEFAULT_MOBILE_CHANCE: f32 = 0.05;
pub const DEFAULT_TOLERANCE_KMH: f32 = 5.0;
pub const DEFAULT_RADIUS_M: f32 = 18.0;
pub const DEFAULT_FLASH_COLOR: [f32; 3] = [1.0, 0.12, 0.06];
pub const FLASH_DURATION_S: f32 = 0.22;
const COOLDOWN_S: f32 = 5.0;
const PRUNE_INTERVAL_S: f32 = 5.0;
const MIN_SPEED_KMH: f32 = 5.0;
const MAX_CUSTOM_CAMERAS: usize = 512;
const MAX_FLASHES: usize = 64;
const MAX_EVENTS: usize = 256;
const MAX_LABEL_LEN: usize = 64;
const MAX_HEIGHT_DIFF_M: f64 = 4.0;
// (ids reach plugins as f64 too, which is exact up to 2^53)
const MOBILE_ID_BIT: u64 = 1 << 52;
const DEFAULT_SEED: u64 = 0x5EED_CA4E_4988_2026;
const PLAYER_KEY: u64 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraKind {
    Mobile,
    Fixed,
    RedLight,
    Custom,
}

impl CameraKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CameraKind::Mobile => "mobile",
            CameraKind::Fixed => "fixed",
            CameraKind::RedLight => "red_light",
            CameraKind::Custom => "custom",
        }
    }

    pub fn parse(text: &str) -> Option<CameraKind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "fixed" => Some(CameraKind::Fixed),
            "red_light" | "redlight" => Some(CameraKind::RedLight),
            "custom" => Some(CameraKind::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CameraSpec {
    pub kind: CameraKind,
    pub label: String,
    pub pos: DVec3,
    pub heading_deg: Option<f64>,
    pub radius: f32,
    pub speed_limit_kmh: Option<f32>,
    pub tolerance_kmh: Option<f32>,
    pub bidirectional: bool,
    pub flash_color: [f32; 3],
    pub flash_pos: DVec3,
}

#[derive(Debug, Clone)]
pub struct CameraInfo {
    pub id: u64,
    pub kind: &'static str,
    pub label: String,
    pub pos: DVec3,
    pub flash_pos: DVec3,
    pub radius: f32,
    pub speed_limit_kmh: Option<f32>,
    pub tolerance_kmh: Option<f32>,
    pub bidirectional: bool,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct CameraTrigger {
    pub camera_id: Option<u64>,
    pub kind: String,
    pub label: String,
    pub pos: DVec3,
    pub color: [f32; 3],
    pub speed_kmh: f32,
    pub limit_kmh: f32,
    pub is_player: bool,
    pub vehicle_id: u64,
    pub count_fine: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraFlash {
    pub pos: DVec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub left: f32,
    pub duration: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CameraEvent {
    pub camera_id: u64,
    pub kind: String,
    pub label: String,
    pub is_player: bool,
    pub vehicle_id: u64,
    pub speed_kmh: f32,
    pub limit_kmh: f32,
    pub pos: DVec3,
    pub count_fine: bool,
}

#[derive(Debug, Clone, Copy)]
struct ParkedSite {
    key: u64,
    tile: (i32, i32),
    pos: DVec3,
    flash_pos: DVec3,
    lane: usize,
    s: f32,
    away: bool,
}

#[derive(Debug, Clone)]
struct CustomCamera {
    id: u64,
    owner: Option<u64>,
    kind: CameraKind,
    label: String,
    pos: DVec3,
    heading_deg: Option<f64>,
    radius: f32,
    speed_limit_kmh: Option<f32>,
    tolerance_kmh: Option<f32>,
    lane: Option<usize>,
    stop_line: Option<DVec3>,
    bidirectional: bool,
    flash_color: [f32; 3],
    flash_pos: DVec3,
}

#[derive(Debug)]
pub struct SpeedCameras {
    pub enabled: bool,
    pub mobile_chance: f32,
    pub tolerance_kmh: Option<f32>,
    pub seed: u64,
    next_id: u64,
    parked: Vec<ParkedSite>,
    custom: Vec<CustomCamera>,
    pub flashes: Vec<CameraFlash>,
    events: Vec<CameraEvent>,
    cooldown: HashMap<(u64, u64), f32>,
    /// The lane each vehicle was on, kept while a red-light camera stands.
    last_lane: HashMap<u64, usize>,
    next_prune: f32,
}

impl Default for SpeedCameras {
    fn default() -> Self {
        Self {
            enabled: false,
            mobile_chance: DEFAULT_MOBILE_CHANCE,
            tolerance_kmh: None,
            seed: DEFAULT_SEED,
            next_id: 1,
            parked: Vec::new(),
            custom: Vec::new(),
            flashes: Vec::new(),
            events: Vec::new(),
            cooldown: HashMap::new(),
            last_lane: HashMap::new(),
            next_prune: PRUNE_INTERVAL_S,
        }
    }
}

impl SpeedCameras {
    pub fn take_events(&mut self) -> Vec<CameraEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn add_parked(&mut self, pos: DVec3, heading_deg: f64, lane: usize, s: f32) {
        if !pos.is_finite() || !heading_deg.is_finite() || !s.is_finite() {
            return;
        }
        let key = parked_key(pos);
        if self.parked.iter().any(|c| c.key == key) {
            return;
        }
        self.parked.push(ParkedSite {
            key,
            tile: crate::world_data::tile_key(pos.x, pos.y),
            pos,
            flash_pos: rear_window_pos(pos, heading_deg),
            lane,
            s,
            away: false,
        });
    }

    /// The car parked at `s` of `lane` drove off (`away`) or is back in its space.
    pub fn set_parked_away(&mut self, lane: usize, s: f32, away: bool) {
        let off = |c: &ParkedSite| (c.s - s).abs();
        if let Some(site) = self
            .parked
            .iter_mut()
            .filter(|c| c.lane == lane && c.away != away && off(c) < 3.0)
            .min_by(|a, b| off(a).total_cmp(&off(b)))
        {
            site.away = away;
        }
    }

    pub fn forget_tiles(&mut self, tiles: &[(i32, i32)]) {
        if self.parked.is_empty() || tiles.is_empty() {
            return;
        }
        self.parked.retain(|c| !tiles.contains(&c.tile));
    }

    pub fn remove_camera(&mut self, owner: u64, id: u64) -> bool {
        let Some(pos) = self
            .custom
            .iter()
            .position(|c| c.id == id && (c.owner == Some(owner) || c.owner.is_none()))
        else {
            return false;
        };
        self.custom.swap_remove(pos);
        self.cooldown.retain(|&(cam_id, _), _| cam_id != id);
        true
    }

    pub fn clear_owner(&mut self, owner: u64) -> usize {
        let before = self.custom.len();
        self.custom.retain(|c| c.owner != Some(owner));
        let removed = before - self.custom.len();
        if removed > 0 {
            self.cooldown.retain(|&(cam_id, _), _| {
                (cam_id & MOBILE_ID_BIT) != 0 || self.custom.iter().any(|c| c.id == cam_id)
            });
        }
        removed
    }

    pub fn list(&self) -> Vec<CameraInfo> {
        let mut out = Vec::new();
        if self.enabled && self.mobile_chance > 0.0 {
            for site in &self.parked {
                if !site.away && is_mobile_camera(self.seed, site.key, self.mobile_chance) {
                    out.push(CameraInfo {
                        id: MOBILE_ID_BIT | site.key,
                        kind: CameraKind::Mobile.as_str(),
                        label: String::new(),
                        pos: site.pos,
                        flash_pos: site.flash_pos,
                        radius: DEFAULT_RADIUS_M,
                        speed_limit_kmh: None,
                        tolerance_kmh: self.tolerance_kmh.map(|v| v.max(0.0)),
                        bidirectional: true,
                        active: true,
                    });
                }
            }
        }
        for c in &self.custom {
            out.push(CameraInfo {
                id: c.id,
                kind: c.kind.as_str(),
                label: c.label.clone(),
                pos: c.pos,
                flash_pos: c.flash_pos,
                radius: c.radius,
                speed_limit_kmh: c.speed_limit_kmh,
                tolerance_kmh: c.tolerance_kmh,
                bidirectional: c.bidirectional,
                active: true,
            });
        }
        out
    }

    pub fn trigger(&mut self, req: CameraTrigger) -> Result<bool, String> {
        if !req.pos.is_finite() || !req.speed_kmh.is_finite() || !req.limit_kmh.is_finite() {
            return Err("non-finite camera trigger value".into());
        }
        let color = clean_color(req.color);
        let (camera_id, pos, kind, label) = match req.camera_id {
            Some(id) => match self.custom.iter().find(|c| c.id == id) {
                Some(c) => (
                    id,
                    c.flash_pos,
                    if req.kind.is_empty() {
                        c.kind.as_str().to_string()
                    } else {
                        clean_label(&req.kind)
                    },
                    if req.label.is_empty() {
                        c.label.clone()
                    } else {
                        clean_label(&req.label)
                    },
                ),
                None => return Ok(false),
            },
            None => (
                0,
                req.pos,
                if req.kind.is_empty() {
                    CameraKind::Custom.as_str().to_string()
                } else {
                    clean_label(&req.kind)
                },
                clean_label(&req.label),
            ),
        };
        self.push_flash(pos, color);
        self.push_event(CameraEvent {
            camera_id,
            kind,
            label,
            is_player: req.is_player,
            vehicle_id: req.vehicle_id,
            speed_kmh: req.speed_kmh.max(0.0),
            limit_kmh: req.limit_kmh.max(0.0),
            pos,
            count_fine: req.count_fine,
        });
        Ok(true)
    }

    fn push_flash(&mut self, pos: DVec3, color: [f32; 3]) {
        if self.flashes.len() >= MAX_FLASHES {
            self.flashes.remove(0);
        }
        self.flashes.push(CameraFlash {
            pos,
            color,
            intensity: 1.0,
            left: FLASH_DURATION_S,
            duration: FLASH_DURATION_S,
        });
    }

    fn push_event(&mut self, ev: CameraEvent) {
        if self.events.len() >= MAX_EVENTS {
            self.events.remove(0);
        }
        self.events.push(ev);
    }

    fn can_fire(&self, camera_id: u64, vehicle_key: u64, now: f32) -> bool {
        self.cooldown
            .get(&(camera_id, vehicle_key))
            .is_none_or(|&until| now >= until)
    }

    fn mark_fired(&mut self, camera_id: u64, vehicle_key: u64, now: f32) {
        self.cooldown
            .insert((camera_id, vehicle_key), now + COOLDOWN_S);
    }

    fn decay_flashes(&mut self, dt: f32) {
        if self.flashes.is_empty() {
            return;
        }
        let step = dt.max(0.0);
        self.flashes.retain_mut(|f| {
            f.left -= step;
            f.intensity = (f.left / f.duration.max(0.01)).clamp(0.0, 1.0);
            f.left > 0.0
        });
    }
}

/// Placed slightly behind the car's rear glass along its heading so the flash is visible outside the cabin.
pub fn rear_window_pos(pos: DVec3, heading_deg: f64) -> DVec3 {
    let hr = heading_deg.to_radians();
    let forward = DVec3::new(hr.sin(), hr.cos(), 0.0);
    pos - forward * 1.15 + DVec3::new(0.0, 0.0, 1.15)
}

fn parked_key(pos: DVec3) -> u64 {
    let x = (pos.x * 10.0).round() as i64 as u64;
    let y = (pos.y * 10.0).round() as i64 as u64;
    let z = (pos.z * 10.0).round() as i64 as u64;
    let h = x.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ y.wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ z.wrapping_mul(0x94D0_49BB_1331_11EB);
    (h ^ (h >> 32)) & (MOBILE_ID_BIT - 1)
}

fn is_mobile_camera(seed: u64, key: u64, chance: f32) -> bool {
    let c = chance.clamp(0.0, 1.0) as f64;
    if c <= 0.0 {
        return false;
    }
    if c >= 1.0 {
        return true;
    }
    let h = (seed ^ key)
        .wrapping_mul(0xD6E8_FEB8_6659_FD93)
        .rotate_left(29)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    ((h >> 11) as f64 / (1u64 << 53) as f64) < c
}

fn clean_label(s: &str) -> String {
    s.trim().chars().take(MAX_LABEL_LEN).collect()
}

fn clean_color(color: [f32; 3]) -> [f32; 3] {
    color.map(|c| {
        if c.is_finite() {
            c.clamp(0.0, 1.0)
        } else {
            0.0
        }
    })
}

fn in_range(veh: DVec3, cam: DVec3, radius: f32) -> bool {
    let r = radius as f64;
    let dx = veh.x - cam.x;
    let dy = veh.y - cam.y;
    (veh.z - cam.z).abs() <= MAX_HEIGHT_DIFF_M && dx * dx + dy * dy <= r * r
}

fn heading_matches(veh_heading: f64, cam_heading: Option<f64>, bidirectional: bool) -> bool {
    if bidirectional {
        return true;
    }
    let Some(ch) = cam_heading else {
        return true;
    };
    let diff = (veh_heading - ch + 180.0).rem_euclid(360.0) - 180.0;
    diff.abs() <= 60.0
}

fn light_is_red(sim: &TrafficSim, lane: usize) -> bool {
    let Some((ctrl, idx)) = sim.net.lanes.get(lane).and_then(|l| l.traffic_light) else {
        return false;
    };
    sim.light_state(ctrl, idx).is_some_and(|(state, _)| {
        matches!(
            TrafficLightController::aspect(state),
            Aspect::Red | Aspect::RedYellow
        )
    })
}

/// Lanes of one approach begin beside each other at its stop line.
const SAME_STOP_LINE_M: f64 = 6.0;

fn nearest_stop_line(
    net: &Network,
    pos: DVec3,
    radius: f32,
    heading: Option<f64>,
    bidirectional: bool,
) -> Option<DVec3> {
    net.lanes
        .iter()
        .filter(|l| l.kind == LaneKind::Street && l.traffic_light.is_some())
        .map(|l| l.at(0.0))
        .filter(|&(p, h)| {
            in_range(p, pos, radius) && heading_matches(h as f64, heading, bidirectional)
        })
        .map(|(p, _)| p)
        .min_by(|a, b| a.distance_squared(pos).total_cmp(&b.distance_squared(pos)))
}

fn has_regional_tolerance(laws: &laws::TrafficLaws) -> bool {
    laws.speeding_tolerance_kmh > 0.0 || laws.speeding_tolerance_percentage > 0.0
}

fn threshold_kmh(
    lane: Option<&crate::traffic::Lane>,
    explicit_limit: Option<f32>,
    override_tol: Option<f32>,
    laws: &laws::TrafficLaws,
) -> Option<(f32, f32)> {
    let nominal = explicit_limit.or_else(|| lane.map(|l| l.nominal_speed_limit_kmh(laws)))?;
    if nominal <= 0.0 {
        return None;
    }
    let trigger = match override_tol {
        Some(t) => nominal + t.max(0.0),
        None if has_regional_tolerance(laws) => match (explicit_limit, lane) {
            (None, Some(l)) => l.adjusted_speed_limit_kmh(laws),
            _ => nominal * (1.0 + laws.speeding_tolerance_percentage) + laws.speeding_tolerance_kmh,
        },
        None => nominal + DEFAULT_TOLERANCE_KMH,
    };
    Some((nominal, trigger))
}

struct Hit {
    camera_id: u64,
    kind: &'static str,
    label: String,
    flash_pos: DVec3,
    flash_color: [f32; 3],
    vehicle_key: u64,
    is_player: bool,
    speed_kmh: f32,
    limit_kmh: f32,
}

impl TrafficSim {
    pub fn add_speed_camera(&mut self, owner: u64, spec: CameraSpec) -> Result<u64, String> {
        if self.speed_cameras.custom.len() >= MAX_CUSTOM_CAMERAS {
            return Err("too many speed cameras".into());
        }
        if spec.kind == CameraKind::Mobile {
            return Err("mobile cameras are placed by the simulation".into());
        }
        if !spec.pos.is_finite() || !spec.flash_pos.is_finite() || !spec.radius.is_finite() {
            return Err("non-finite camera value".into());
        }
        if spec
            .speed_limit_kmh
            .is_some_and(|v| !v.is_finite() || v < 0.0 || v > 300.0)
        {
            return Err("speed_limit must be between 0 and 300 km/h".into());
        }
        if spec
            .tolerance_kmh
            .is_some_and(|v| !v.is_finite() || v < 0.0 || v > 50.0)
        {
            return Err("tolerance must be between 0 and 50 km/h".into());
        }
        if spec.heading_deg.is_some_and(|v| !v.is_finite()) {
            return Err("heading must be finite".into());
        }
        let lane = self
            .net
            .nearest_lane_near(spec.pos, LaneKind::Street)
            .filter(|(_, _, d)| *d <= 12.0)
            .map(|(l, _, _)| l);
        let radius = spec.radius.clamp(2.0, 100.0);
        let stop_line = if spec.kind == CameraKind::RedLight {
            let (heading, both) = (spec.heading_deg, spec.bidirectional);
            Some(
                nearest_stop_line(&self.net, spec.pos, radius, heading, both)
                    .ok_or("no lane with a traffic light begins within the radius")?,
            )
        } else {
            None
        };
        let id = self.speed_cameras.next_id;
        self.speed_cameras.next_id = self.speed_cameras.next_id.saturating_add(1);
        self.speed_cameras.custom.push(CustomCamera {
            id,
            owner: (owner != 0).then_some(owner),
            kind: spec.kind,
            label: clean_label(&spec.label),
            pos: spec.pos,
            heading_deg: spec.heading_deg,
            radius,
            speed_limit_kmh: spec.speed_limit_kmh,
            tolerance_kmh: spec.tolerance_kmh,
            lane,
            stop_line,
            bidirectional: spec.bidirectional,
            flash_color: clean_color(spec.flash_color),
            flash_pos: spec.flash_pos,
        });
        Ok(id)
    }

    pub(super) fn step_speed_cameras(&mut self, dt: f32) {
        self.speed_cameras.decay_flashes(dt);
        let mobile_on = self.speed_cameras.enabled && self.speed_cameras.mobile_chance > 0.0;
        let has_mobile = mobile_on && !self.speed_cameras.parked.is_empty();
        if !has_mobile && self.speed_cameras.custom.is_empty() {
            return;
        }
        let now = self.time;
        if now >= self.speed_cameras.next_prune {
            self.speed_cameras
                .cooldown
                .retain(|_, &mut until| until > now);
            self.speed_cameras.next_prune = now + PRUNE_INTERVAL_S;
            if !self.speed_cameras.last_lane.is_empty() {
                let here: HashSet<u64> = self.cars.iter().map(|c| c.id).collect();
                self.speed_cameras
                    .last_lane
                    .retain(|k, _| *k == PLAYER_KEY || here.contains(k));
            }
        }
        self.renew_cooldowns(now);
        let red_lights = self
            .speed_cameras
            .custom
            .iter()
            .any(|c| c.stop_line.is_some());
        let mut lanes = std::mem::take(&mut self.speed_cameras.last_lane);
        if !red_lights {
            lanes.clear();
        }
        let tol = self.speed_cameras.tolerance_kmh.map(|v| v.max(0.0));
        let mut hits: Vec<Hit> = Vec::new();
        if let Some((pos, heading, _, _, speed_ms)) = self.player {
            let speed_kmh = speed_ms.abs() * 3.6;
            if speed_kmh > MIN_SPEED_KMH || red_lights {
                let lane = self
                    .net
                    .lane_along(pos, heading, LaneKind::Street, 4.0, 45.0)
                    .map(|(l, s, _)| (l, s));
                if let Some((l, s)) = lane.filter(|_| red_lights) {
                    self.check_red_light(
                        &mut lanes, PLAYER_KEY, true, heading, speed_kmh, l, s, now, &mut hits,
                    );
                }
                if speed_kmh > MIN_SPEED_KMH {
                    self.check_vehicle_cameras(
                        PLAYER_KEY, true, pos, heading, speed_kmh, lane, has_mobile, tol, now,
                        &mut hits,
                    );
                }
            }
        }
        for car in &self.cars {
            let speed_kmh = car.state.speed.abs() * 3.6;
            if red_lights {
                let (l, s) = (car.state.lane, car.state.s);
                let heading = car.vehicle.heading;
                self.check_red_light(
                    &mut lanes, car.id, false, heading, speed_kmh, l, s, now, &mut hits,
                );
            }
            if speed_kmh <= MIN_SPEED_KMH {
                continue;
            }
            self.check_vehicle_cameras(
                car.id,
                false,
                car.vehicle.position,
                car.vehicle.heading,
                speed_kmh,
                Some((car.state.lane, car.state.s)),
                has_mobile,
                tol,
                now,
                &mut hits,
            );
        }
        self.speed_cameras.last_lane = lanes;
        for hit in hits {
            self.speed_cameras
                .mark_fired(hit.camera_id, hit.vehicle_key, now);
            self.speed_cameras
                .push_flash(hit.flash_pos, hit.flash_color);
            self.speed_cameras.push_event(CameraEvent {
                camera_id: hit.camera_id,
                kind: hit.kind.to_string(),
                label: hit.label,
                is_player: hit.is_player,
                vehicle_id: hit.vehicle_key,
                speed_kmh: hit.speed_kmh,
                limit_kmh: hit.limit_kmh,
                pos: hit.flash_pos,
                count_fine: hit.is_player,
            });
        }
    }

    /// One pass is one picture: a vehicle that stays within range keeps its cooldown.
    fn renew_cooldowns(&mut self, now: f32) {
        let mut cooldown = std::mem::take(&mut self.speed_cameras.cooldown);
        for (&(cam, vehicle), until) in cooldown.iter_mut().filter(|(_, u)| **u > now) {
            let sc = &self.speed_cameras;
            let at = if cam & MOBILE_ID_BIT != 0 {
                let key = cam & !MOBILE_ID_BIT;
                let site = sc.parked.iter().find(|c| c.key == key);
                site.map(|c| (c.pos, DEFAULT_RADIUS_M))
            } else {
                let c = sc.custom.iter().find(|c| c.id == cam);
                c.map(|c| (c.pos, c.radius))
            };
            let pos = if vehicle == PLAYER_KEY {
                self.player.map(|p| p.0)
            } else {
                let car = self.cars.iter().find(|c| c.id == vehicle);
                car.map(|c| c.vehicle.position)
            };
            if let (Some((cam_pos, radius)), Some(pos)) = (at, pos) {
                if in_range(pos, cam_pos, radius) {
                    *until = now + COOLDOWN_S;
                }
            }
        }
        self.speed_cameras.cooldown = cooldown;
    }

    /// Only the vehicle that drives over the stop line on red is caught, not the one the
    /// light changes behind.
    #[allow(clippy::too_many_arguments)]
    fn check_red_light(
        &self,
        lanes: &mut HashMap<u64, usize>,
        vehicle_key: u64,
        is_player: bool,
        heading: f64,
        speed_kmh: f32,
        lane: usize,
        s: f32,
        now: f32,
        hits: &mut Vec<Hit>,
    ) {
        let entered = lanes
            .insert(vehicle_key, lane)
            .is_some_and(|was| was != lane);
        let past_line = s <= (self.net.lanes[lane].length() * 0.5).min(8.0);
        if !entered || !past_line || !light_is_red(self, lane) {
            return;
        }
        let line = self.net.lanes[lane].at(0.0).0;
        let sc = &self.speed_cameras;
        for cam in &sc.custom {
            let at_line = |p: DVec3| p.distance(line) <= SAME_STOP_LINE_M;
            if cam.stop_line.is_some_and(at_line)
                && heading_matches(heading, cam.heading_deg, cam.bidirectional)
                && sc.can_fire(cam.id, vehicle_key, now)
            {
                hits.push(Hit {
                    camera_id: cam.id,
                    kind: cam.kind.as_str(),
                    label: cam.label.clone(),
                    flash_pos: cam.flash_pos,
                    flash_color: cam.flash_color,
                    vehicle_key,
                    is_player,
                    speed_kmh,
                    limit_kmh: 0.0,
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_vehicle_cameras(
        &self,
        vehicle_key: u64,
        is_player: bool,
        pos: DVec3,
        heading: f64,
        speed_kmh: f32,
        lane_s: Option<(usize, f32)>,
        has_mobile: bool,
        tol: Option<f32>,
        now: f32,
        hits: &mut Vec<Hit>,
    ) {
        let sc = &self.speed_cameras;
        if has_mobile {
            if let Some((lane, s)) = lane_s {
                if let Some((limit, trigger)) =
                    threshold_kmh(Some(&self.net.lanes[lane]), None, tol, &self.laws)
                {
                    if speed_kmh > trigger {
                        for site in &sc.parked {
                            if site.away
                                || site.lane != lane
                                || (site.s - s).abs() > DEFAULT_RADIUS_M
                            {
                                continue;
                            }
                            if !is_mobile_camera(sc.seed, site.key, sc.mobile_chance) {
                                continue;
                            }
                            let cam_id = MOBILE_ID_BIT | site.key;
                            if sc.can_fire(cam_id, vehicle_key, now) {
                                hits.push(Hit {
                                    camera_id: cam_id,
                                    kind: CameraKind::Mobile.as_str(),
                                    label: String::new(),
                                    flash_pos: site.flash_pos,
                                    flash_color: DEFAULT_FLASH_COLOR,
                                    vehicle_key,
                                    is_player,
                                    speed_kmh,
                                    limit_kmh: limit,
                                });
                            }
                        }
                    }
                }
            }
        }
        for cam in &sc.custom {
            if cam.kind == CameraKind::RedLight
                || !sc.can_fire(cam.id, vehicle_key, now)
                || !in_range(pos, cam.pos, cam.radius)
                || !heading_matches(heading, cam.heading_deg, cam.bidirectional)
            {
                continue;
            }
            let lane = cam.lane.or(lane_s.map(|(l, _)| l));
            let triggered = match cam.kind {
                CameraKind::Fixed | CameraKind::Custom => {
                    let cam_lane = lane.and_then(|l| self.net.lanes.get(l));
                    let cam_tol = cam.tolerance_kmh.or(tol);
                    threshold_kmh(cam_lane, cam.speed_limit_kmh, cam_tol, &self.laws)
                        .filter(|&(_, trigger)| speed_kmh > trigger)
                        .map(|(limit, _)| limit)
                }
                CameraKind::RedLight | CameraKind::Mobile => None,
            };
            if let Some(limit_kmh) = triggered {
                hits.push(Hit {
                    camera_id: cam.id,
                    kind: cam.kind.as_str(),
                    label: cam.label.clone(),
                    flash_pos: cam.flash_pos,
                    flash_color: cam.flash_color,
                    vehicle_key,
                    is_player,
                    speed_kmh,
                    limit_kmh,
                });
            }
        }
    }
}
