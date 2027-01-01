use glam::{DVec3, Vec3};
use omsi_sim::VehicleInstance;
use omsi_sim::vehicle::TrafficDirt;

use crate::{World, puddles};

pub const RANGE: f64 = 65.0;
pub const RANGE_SQ: f64 = RANGE * RANGE;
pub const PLACED_KEY: u64 = 1 << 41;

const STEP_SECONDS: f32 = 0.25;
const MIN_EMITTER_SPEED: f32 = 1.0;
const MAX_VERTICAL_GAP: f64 = 4.5;
const BASE_PLUME_RATE: f32 = 1.0 / 380.0;
const BASE_SPLASH_RATE: f32 = 1.0 / 120.0;
const BASE_DUST_RATE: f32 = 1.0 / 4500.0;

pub struct TrafficEnv<'a> {
    pub world: &'a World,
    pub wetness: f32,
    pub snow: bool,
    pub wind: Vec3,
    pub dt: f32,
    pub on: bool,
}

/// How much time the step takes in on a frame of `dt`: nothing on most, the dirt gathers over
/// minutes. `wait` is the time no step has taken in yet.
pub fn due(wait: &mut f32, dt: f32) -> f32 {
    *wait += dt.max(0.0);
    if *wait < STEP_SECONDS {
        return 0.0;
    }
    std::mem::take(wait)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BodyKin {
    pub key: u64,
    pub pos: DVec3,
    pub right: Vec3,
    pub forward: Vec3,
    pub vel: Vec3,
    pub speed: f32,
    pub half_w: f32,
    pub half_l: f32,
    /// How far its coupled sections reach behind its own back.
    pub tail: f32,
    pub height: f32,
    pub heavy: f32,
    pub puddle_l: f32,
    pub puddle_r: f32,
    pub wet_road: f32,
    pub wet_ground: f32,
    pub offroad: f32,
    pub dust: f32,
    pub snowy: f32,
    pub rate: f32,
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn surface_offroad(surface: Option<u8>) -> f32 {
    match surface.map(|s| s & 0x1f) {
        Some(3) => 1.0,
        Some(4) => 0.7,
        Some(5) => 0.5,
        _ => 0.0,
    }
}

pub fn body_shape(def: &omsi_vehicle::Vehicle) -> (f32, f32, f32) {
    if let Some(b) = def.bounding_box
        && b[..3].iter().all(|s| s.is_finite() && *s > 0.3)
    {
        return ((b[0] * 0.5).max(0.5), (b[1] * 0.5).max(1.0), b[2].max(0.8));
    }
    let half_w = def
        .axles
        .iter()
        .map(|a| a.max_width * 0.5)
        .fold(0.0f32, f32::max)
        .max(0.9);
    let (front, rear) = def.axles.iter().fold((2.5f32, -2.5f32), |(f, r), a| {
        (f.max(a.long), r.min(a.long))
    });
    let half_l = ((front - rear) * 0.5 + 1.2).max(2.0);
    let is_bus = def
        .path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("bus"));
    (half_w, half_l, if is_bus { 2.9 } else { 1.6 })
}

pub fn emitter_heavy(half_w: f32, height: f32, mass_kg: f32, has_trailers: bool) -> f32 {
    let cross_area = (half_w * 2.0 * height).max(1.5);
    let size = (cross_area / 3.2).sqrt().clamp(0.85, 2.2);
    let mass = (mass_kg.max(1.0) / 1300.0).sqrt().clamp(1.0, 1.8);
    let base = size.max(mass);
    (if has_trailers { base * 1.15 } else { base }).clamp(0.8, 2.4)
}

/// How far the back ends of the `sections` (place, forward, half length) lie behind the back of
/// the body at `pos`.
pub(crate) fn tail_behind(
    pos: DVec3,
    forward: Vec3,
    half_l: f32,
    sections: impl Iterator<Item = (DVec3, Vec3, f32)>,
) -> f32 {
    sections
        .map(|(p, f, l)| -((p - pos).as_vec3() - f * l).dot(forward) - half_l)
        .filter(|t| t.is_finite())
        .fold(0.0, f32::max)
}

fn snapshot(key: u64, v: &VehicleInstance) -> BodyKin {
    let rot = v.body_rotation();
    let f3 = rot.transform_vector3(Vec3::Y);
    let forward = Vec3::new(f3.x, f3.y, 0.0).normalize_or(Vec3::Y);
    let right = Vec3::new(forward.y, -forward.x, 0.0);
    let speed_signed = if v.physics.speed.is_finite() {
        v.physics.speed
    } else {
        0.0
    };
    let (half_w, half_l, height) = body_shape(&v.ty.def);
    let heavy = emitter_heavy(half_w, height, v.physics.mass_kg, !v.trailers.is_empty());
    let tail = tail_behind(
        v.position,
        forward,
        half_l,
        v.trailers.iter().map(|t| {
            let f = t.body_rotation().transform_vector3(Vec3::Y);
            (t.position, f, body_shape(&t.ty.def).1)
        }),
    );
    BodyKin {
        key,
        pos: v.position,
        right,
        forward,
        vel: forward * speed_signed,
        speed: speed_signed.abs(),
        half_w,
        half_l,
        tail,
        height,
        heavy,
        offroad: v.host.offroad.clamp(0.0, 1.0),
        rate: v.road_dirt_rate(),
        ..Default::default()
    }
}

fn fill_emitter_ground(em: &mut BodyKin, v: &VehicleInstance, env: &TrafficEnv<'_>) {
    let p = em.pos;
    let spray_wet = puddles::road_wetness(env.wetness, env.snow);
    let roofed = env.world.roofed_at(p.x, p.y, p.z);
    if roofed {
        em.wet_road = 0.0;
        em.wet_ground = 0.0;
        em.puddle_l = 0.0;
        em.puddle_r = 0.0;
        em.snowy = 0.0;
        let surface = env.world.surface_under(p);
        em.dust = puddles::dry_dust_of(surface, 0.0);
        em.offroad = em.offroad.max(surface_offroad(surface));
        return;
    }
    let wet_road = env.world.wet_road_at(p.x, p.y, spray_wet);
    let snowy = if env.snow {
        1.0
    } else {
        (v.host.street_cond - 1.0).clamp(0.0, 1.0)
    };
    em.wet_road = wet_road;
    em.wet_ground = spray_wet;
    em.snowy = snowy;
    if snowy < 0.99 && wet_road > 0.0 {
        let track = (em.half_w * 0.75) as f64;
        let off = em.right.as_dvec3() * track;
        em.puddle_l = puddles::water_at(p.x - off.x, p.y - off.y, wet_road).puddle;
        em.puddle_r = puddles::water_at(p.x + off.x, p.y + off.y, wet_road).puddle;
    }
    if snowy < 0.5 {
        let surface = env.world.surface_under(p);
        em.offroad = em.offroad.max(surface_offroad(surface));
        if spray_wet < 0.15 {
            em.dust = (puddles::dry_dust_of(surface, spray_wet) + 0.2 * (1.0 - spray_wet / 0.15))
                .clamp(0.0, 1.0);
        }
    }
}

pub fn deposit_from(rx: &BodyKin, em: &BodyKin, wind: Vec3) -> TrafficDirt {
    if em.key == rx.key || em.speed < MIN_EMITTER_SPEED {
        return TrafficDirt::default();
    }
    if (rx.pos.z - em.pos.z).abs() > MAX_VERTICAL_GAP {
        return TrafficDirt::default();
    }
    let d_xy = Vec3::new(
        (rx.pos.x - em.pos.x) as f32,
        (rx.pos.y - em.pos.y) as f32,
        0.0,
    );
    if !d_xy.is_finite() {
        return TrafficDirt::default();
    }
    let dist_xy = d_xy.length();
    if dist_xy > RANGE as f32 {
        return TrafficDirt::default();
    }

    let em_travel = em.vel / em.speed;
    let em_right = Vec3::new(em_travel.y, -em_travel.x, 0.0);
    let forwards = em.forward.dot(em_travel) > 0.0;
    let em_back_dist = -d_xy.dot(em_travel) - em.half_l - if forwards { em.tail } else { 0.0 };
    let rx_ext_along =
        (rx.forward.dot(em_travel)).abs() * rx.half_l + (rx.right.dot(em_travel)).abs() * rx.half_w;
    let gap_behind = em_back_dist - rx_ext_along;
    let rx_lat_ext =
        (rx.right.dot(em_right)).abs() * rx.half_w + (rx.forward.dot(em_right)).abs() * rx.half_l;
    let wind_lat = wind.dot(em_right) * (em_back_dist.max(0.0) / em.speed.max(3.0)).clamp(0.0, 2.5);
    let wake_lat = d_xy.dot(em_right) - wind_lat;

    let to_em = -d_xy;
    let long_r = to_em.dot(rx.forward);
    let lat_r = to_em.dot(rx.right);
    let dir_r = if dist_xy > 1e-3 {
        to_em / dist_xy
    } else {
        Vec3::ZERO
    };

    let em_speed_k = (em.speed / 13.9).clamp(0.0, 2.2);
    let spray_lift = (em_speed_k * em_speed_k).min(2.5) * smoothstep(1.2, 4.5, em.speed);

    let plume_len = ((12.0 + em.speed * 1.4) * (0.7 + 0.3 * em.heavy)).clamp(12.0, 48.0);
    let plume_half_w = em.half_w + 0.6 + gap_behind.max(0.0) * 0.14;
    let mut plume_geom = 0.0f32;
    if gap_behind > -2.0
        && gap_behind < plume_len
        && wake_lat.abs() < plume_half_w * 2.2 + rx_lat_ext
    {
        let long_k = smoothstep(-2.0, 1.0, gap_behind)
            * (-gap_behind.max(0.0) / (plume_len * 0.45)).exp()
            * (1.0 - smoothstep(plume_len * 0.75, plume_len, gap_behind));
        let lat_k = (-0.5 * (wake_lat / plume_half_w).powi(2)).exp();
        let approach = (rx.vel.dot(dir_r) / 13.9).clamp(-0.3, 0.8);
        let sweep_k = (1.0 + 0.45 * approach).max(0.55);
        plume_geom = long_k * lat_k * spray_lift * sweep_k * em.heavy;
    }

    let em_along_ext_r = (em.forward.dot(rx.forward)).abs() * em.half_l
        + (em.right.dot(rx.forward)).abs() * em.half_w;
    let em_lat_ext_r =
        (em.right.dot(rx.right)).abs() * em.half_w + (em.forward.dot(rx.right)).abs() * em.half_l;
    let rx_along_gap = (long_r.abs() - rx.half_l - em_along_ext_r).max(0.0);
    let lat_r_gap = (lat_r.abs() - rx.half_w - em_lat_ext_r).max(0.0);
    let mut splash_geom = 0.0f32;
    let side_puddle = if d_xy.dot(em.right) < 0.0 {
        em.puddle_l.max(em.puddle_r * 0.25)
    } else {
        em.puddle_r.max(em.puddle_l * 0.25)
    };
    if rx_along_gap < 6.0 && lat_r_gap < 6.5 {
        let side_dist_k = (-lat_r_gap / 2.6).exp() * (1.0 - smoothstep(4.5, 6.5, lat_r_gap));
        let along_k = 1.0 - smoothstep(0.5, 6.0, rx_along_gap);
        let rel_speed = (em.vel - rx.vel).length().max(em.speed * 0.7);
        let side_speed = (em.speed / 13.9).clamp(0.0, 2.0);
        let side_lift = (side_speed * side_speed).min(2.2) * smoothstep(1.2, 4.0, em.speed);
        let puddle_boost = 1.0 + 1.6 * side_puddle;
        splash_geom = side_dist_k
            * along_k
            * side_lift
            * (0.7 + 0.3 * (rel_speed / 14.0).clamp(0.0, 1.8))
            * em.heavy
            * puddle_boost;
    }

    if plume_geom <= 1e-6 && splash_geom <= 1e-6 {
        return TrafficDirt::default();
    }

    let wet_road = em.wet_road.clamp(0.0, 1.0);
    let wet_ground = em.wet_ground.clamp(0.0, 1.0).max(wet_road);
    let plume_puddle = em.puddle_l.max(em.puddle_r).clamp(0.0, 1.0);
    let snowy = em.snowy.clamp(0.0, 1.0);
    let off = em.offroad.clamp(0.0, 1.0);
    let dry_dust = em.dust.clamp(0.0, 1.0) * (1.0 - snowy) * (1.0 - wet_ground).max(0.0);

    let wet_src = (wet_road * 0.65 + plume_puddle * 1.45) * (1.0 - 0.5 * snowy);
    let side_wet_src = (wet_road * 0.65 + side_puddle * 1.45) * (1.0 - 0.5 * snowy);
    let slush_src = 1.85 * snowy;
    let mud_src = 2.6 * off * wet_ground * (1.0 - 0.5 * snowy);
    let dust_src = 0.22 * dry_dust * (1.0 + 3.0 * off);

    let total_wet_src = wet_src + slush_src + mud_src;
    let side_road_factor = side_wet_src * 0.85 + slush_src * 0.9 + mud_src;
    let dust_rate = (plume_geom * dust_src + splash_geom * dust_src * 0.35) * BASE_DUST_RATE;
    let ahead_k = smoothstep(-1.0, 2.0, long_r);

    let mut out = TrafficDirt {
        dust: dust_rate,
        ..Default::default()
    };

    if total_wet_src > 1e-4 {
        let plume_rate = plume_geom * total_wet_src * BASE_PLUME_RATE;
        let fwd_hit = dir_r.dot(rx.forward).max(0.0);
        let right_hit = dir_r.dot(rx.right).max(0.0);
        let left_hit = (-dir_r.dot(rx.right)).max(0.0);
        out.front += plume_rate * (0.25 + 0.75 * fwd_hit) * ahead_k;
        out.left += plume_rate * left_hit * 0.55;
        out.right += plume_rate * right_hit * 0.55;

        let splash_rate = splash_geom * side_road_factor * BASE_SPLASH_RATE;
        if lat_r < -0.2 {
            out.left += splash_rate;
        } else if lat_r > 0.2 {
            out.right += splash_rate;
        }
        if long_r > rx.half_l * 0.3 && lat_r.abs() > 0.2 {
            out.front += splash_rate * 0.2;
        }

        let comp_denom = total_wet_src.max(1e-3);
        out.slush = (slush_src / comp_denom).clamp(0.0, 1.0);
        out.mud = (mud_src / comp_denom).clamp(0.0, 1.0);
        out.wetting = (wet_road * 0.7
            + (wet_ground * off) * 0.7
            + plume_puddle.max(side_puddle)
            + snowy * 0.65)
            .clamp(0.0, 1.0);
    } else if dust_rate > 0.0 {
        out.front += dust_rate * 0.4 * ahead_k;
    }

    out
}

pub fn step(
    env: TrafficEnv<'_>,
    vehicles: &mut [(u64, bool, &mut VehicleInstance)],
    extra_emitters: &[(u64, &VehicleInstance)],
) {
    if !env.on || !(env.dt > 0.0) || vehicles.is_empty() {
        return;
    }
    let mut emitters = Vec::new();
    let mut receivers = Vec::with_capacity(vehicles.len());
    for &(key, _, ref v) in vehicles.iter() {
        let kin = snapshot(key, v);
        if kin.speed >= MIN_EMITTER_SPEED {
            let mut em = kin;
            fill_emitter_ground(&mut em, v, &env);
            emitters.push(em);
        }
        receivers.push(kin);
    }
    for &(key, v) in extra_emitters {
        let mut em = snapshot(key, v);
        if em.speed >= MIN_EMITTER_SPEED {
            fill_emitter_ground(&mut em, v, &env);
            emitters.push(em);
        }
    }
    for ((_, ai_decay, v), rx) in vehicles.iter_mut().zip(receivers.iter()) {
        let mut sum = TrafficDirt::default();
        let mut comp_w = 0.0f32;
        let mut slush_w = 0.0f32;
        let mut mud_w = 0.0f32;
        if rx.rate > 0.0 && !emitters.is_empty() {
            for em in &emitters {
                let hit = deposit_from(rx, em, env.wind);
                if !hit.any() {
                    continue;
                }
                let w = hit.front + hit.left + hit.right;
                sum.front += hit.front;
                sum.left += hit.left;
                sum.right += hit.right;
                sum.dust += hit.dust;
                if w > 0.0 {
                    comp_w += w;
                    slush_w += hit.slush * w;
                    mud_w += hit.mud * w;
                }
                if hit.wetting > sum.wetting {
                    sum.wetting = hit.wetting;
                }
            }
        }
        if rx.rate > 0.0 && sum.any() {
            if comp_w > 0.0 {
                sum.slush = (slush_w / comp_w).clamp(0.0, 1.0);
                sum.mud = (mud_w / comp_w).clamp(0.0, 1.0);
            }
            sum.front *= rx.rate;
            sum.left *= rx.rate;
            sum.right *= rx.rate;
            sum.dust *= rx.rate;
            v.traffic_front_dirt_rate = sum.front;
            v.road_dirt.apply_traffic(env.dt, sum);
        } else {
            v.traffic_front_dirt_rate = 0.0;
        }
        if *ai_decay && !v.road_dirt.clean() {
            v.road_dirt.step_weather_decay(env.dt, v.dirt_weather());
        }
    }
}
