//! Per-frame light sources: scenery coronas/map lights by night, vehicle lights from
//! their script variables (`[light_enh_2]`, `[spotlight]` + `Spot_Select`, `[interiorlight]`).

use crate::{LightSwitch, World};
use glam::{DVec3, Vec3};
use omsi_render::{
    Corona, LightMode, LightPictures, LightPicturesComing, Lighting, PointLight, Renderer, Scene,
};

use omsi_sim::{Daylight, VehicleInstance};

#[cfg(test)]
mod broken_lamp_tests;
mod vehicle;

pub(crate) use vehicle::CookieFades;
pub use vehicle::vehicle_lights;
use vehicle::{cars_with_beams, push_classic_spot, push_enhanced_spot};

/// How near the eye must be to a lamp before its glare is kept outside the authored
/// visibility cone (m). A signal faces along the road; driving up beneath it puts the eye
/// well below that cone although the lit lens is plainly in sight (#3795). Past this
/// distance the cone is left exactly as the model declares it.
const NEAR_GLOW_DIST: f32 = 15.0;
/// The share of a nearby lamp's brightness kept at the edge of its authored cone, falling
/// linearly to none at [`NEAR_GLOW_DIST`]. Enough to see the lens glow, not enough to turn a
/// signal into a point light lighting the road behind it.
const NEAR_GLOW_FLOOR: f32 = 0.35;
/// Never keep a lamp's glow from more than this far round the side of its face (degrees).
/// The glare of a lens can be seen from an awkward angle close to; the back of a housing
/// cannot.
const NEAR_GLOW_MAX_ANGLE: f32 = 100.0;

/// Widen a directed lamp's visibility cone just enough that its own glare stays visible
/// when the eye is near but outside the angle its model declares. The shader takes the
/// cone's brightness as `(outer - angle) / (outer - inner)`; solving that for the wanted
/// floor gives the outer angle written back here. Fog cones and halos keep their own
/// angles, as do omnidirectional lamps and every lamp beyond the near range.
pub(crate) fn keep_near_glow_visible(c: &mut Corona, eye: DVec3) {
    if c.beam || c.halo || c.direction.length_squared() < 0.5 || !(c.cone_cos > -1.0) {
        return;
    }
    // equal cones already show at every angle, and widening one would make them differ
    if c.inner_cos == c.cone_cos {
        return;
    }
    let to_eye = eye - c.position;
    let dist = to_eye.length();
    if !(dist > 0.0 && dist < NEAR_GLOW_DIST as f64) {
        return;
    }
    let dir = c.direction.normalize_or_zero();
    let cos = (dir.as_dvec3().dot(to_eye) / dist).clamp(-1.0, 1.0) as f32;
    let angle = cos.acos();
    let max = NEAR_GLOW_MAX_ANGLE.to_radians();
    if !(angle > c.cone_cos.clamp(-1.0, 1.0).acos() && angle < max) {
        return;
    }
    let inner = if c.inner_cos >= -1.0 {
        c.inner_cos.clamp(-1.0, 1.0).acos()
    } else {
        0.0
    };
    let floor = NEAR_GLOW_FLOOR * (1.0 - dist as f32 / NEAR_GLOW_DIST);
    let outer = ((angle - floor * inner) / (1.0 - floor)).min(max);
    c.cone_cos = outer.cos();
}

/// Lighting parameters for the renderer from the daylight model.
pub fn lighting_from(d: &Daylight, fog_range: f32) -> Lighting {
    // fog density from the weather's visibility range (an object at `range` is ~90% fogged)
    let density = (2.3 / fog_range.max(50.0)).max(0.00005);
    Lighting {
        sun_dir: d.sun_dir,
        sun_intensity: 1.0,
        sun_color: d.sun_color,
        secondary: d.secondary,
        ambient: d.ambient,
        fog_color: d.sky,
        fog_density: density,
        sky_color: d.sky,
        night: d.night,
        night_maps: Some(if d.lamps_on || d.night >= 0.5 {
            1.0
        } else {
            0.0
        }),
        sun_azimuth: d.azimuth_rad,
        sky_weights: d.sky_weights,
        envir_tint: d.envir_tint,
        moon_dir: d.moon_dir,
        moon_illum: d.moon_illum,
        day_of_year: d.day_of_year,
        lat_deg: d.lat_deg,
        day_seed: d.day_seed,
        ..Default::default()
    }
}

/// How dark the weather alone makes the day (0..0.45): a closed sky and rain bring the night
/// factor up, so the interior lights and nightmaps start to show.
pub fn gloom_darkness(overcast: f32, rain: f32) -> f32 {
    0.45 * (overcast * 0.5 + rain * 0.5).clamp(0.0, 1.0)
}

/// What the weather does to the light: an overcast sky takes the sun away and turns
/// everything grey and flat, rain darkens it further, fog and snow take their colour
/// from the sky. `cloud_density` 0..1 (1 = closed cover), `precip` 0..1, `snow` 0..1.
pub fn apply_weather(
    l: &mut Lighting,
    cloud_density: f32,
    precip_kind: i32,
    precip: f32,
    snow: f32,
) {
    let o = cloud_density.clamp(0.0, 1.0);
    let overcast = (o - 0.45).max(0.0) / 0.55; // cumulus cover keeps the sun; a closed sky loses it
    let grey = |c: Vec3, k: f32| -> Vec3 {
        let lum = c.dot(Vec3::new(0.3, 0.59, 0.11));
        c.lerp(Vec3::splat(lum), k)
    };
    // the sun: dimmed and whitened under cloud, gone under overcast
    l.sun_intensity *= 1.0 - 0.85 * overcast;
    l.sun_color = grey(l.sun_color, 0.6 * o);
    // the sky light is what is left, greyer and a little darker
    let sky_lum = l.sky_color.dot(Vec3::new(0.3, 0.59, 0.11));
    let cloud_sky = Vec3::splat(sky_lum * 0.82)
        .lerp(Vec3::new(0.62, 0.65, 0.70) * sky_lum.max(0.25) * 1.3, 0.5);
    l.sky_color = l.sky_color.lerp(cloud_sky, overcast * 0.9);
    l.secondary = grey(l.secondary, o * 0.7) * (1.0 - 0.15 * overcast);
    l.ambient = grey(l.ambient, o * 0.7) * (1.0 + 0.25 * overcast);
    l.fog_color = l.fog_color.lerp(l.sky_color, overcast);
    // rain and snow take some light and thicken the air
    // heavy rain by day is dark: the sun is gone, the sky light drops by a third and
    // everything, the bus included, sits in the same grey. The gloom also brings the
    // night factor up a little, so interior lights and nightmaps start to show - by
    // day in a downpour you do want the saloon lights on.
    let rain = if precip_kind != 0 {
        precip.clamp(0.0, 1.0)
    } else {
        0.0
    };
    // (a downpour much more so than a shower: at the heaviest the day is a dusk, a fifth or so
    // of an overcast day's light - taken a third off, a cloudburst at noon looked like any
    // grey day)
    let heavy = rain.powf(1.3);
    l.sun_intensity *= 1.0 - 0.85 * rain;
    l.ambient *= 1.0 - 0.55 * heavy;
    l.secondary *= 1.0 - 0.6 * heavy;
    l.sky_color *= 1.0 - 0.45 * heavy;
    l.fog_color *= 1.0 - 0.4 * heavy;
    if rain > 0.0 {
        l.fog_density = l.fog_density.max(2.3 / (2500.0 - 1800.0 * rain));
    }
    // the enhanced renderer builds its own sky from these
    l.overcast = overcast;
    l.rain = rain;
    l.snowfall = if precip_kind == 2 { rain } else { 0.0 };
    l.night = l.night.max(gloom_darkness(overcast, rain));
    // (by day in a downpour some of the houses' windows light up: the setting `rain_lights`,
    // the shader picks which, `rain_lit_windows`)
    l.rain_lights = ((rain - 0.35) / 0.45).clamp(0.0, 1.0);
    // (night maps on with the street lamps, or where the weather makes it that dark: a
    // clear dusk showed the lit windows and signs at a fraction, a rainy one at nearly
    // full, #276)
    if l.night >= 0.5 {
        l.night_maps = Some(1.0);
    }
    if snow > 0.0 {
        // snow on the ground throws light back up
        l.ambient *= 1.0 + 0.35 * snow;
        l.secondary *= 1.0 + 0.2 * snow;
        // (the snowy grey only as bright as the daylight: a fixed 0.86 made a winter night
        // in fog a pale grey dusk in the classic picture and in every mirror)
        let day = 1.0 - 0.93 * l.night.clamp(0.0, 1.0);
        l.fog_color = l
            .fog_color
            .lerp(Vec3::new(0.86, 0.88, 0.92) * day, 0.4 * snow);
    }
    l.snow = snow;
}

/// The picture id of a `[spotlight_cookie]`'s beam, looked for as the model's own textures
/// are (see `corona_texture_id`); 0 when there is no such file. A picture found the first
/// time is read and handed to the renderer with the next `upload_corona_textures`.
fn cookie_picture_id(model_dir: &std::path::Path, name: &str) -> u16 {
    let id = corona_texture_id(model_dir, name);
    if id != 0 {
        let mut g = COOKIE_PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        let (known, listed) = g.get_or_insert_with(Default::default);
        if known.insert(id) {
            let path = CORONA_TEXTURES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .and_then(|t| {
                    t.ids
                        .iter()
                        .find(|(_, i)| **i == id)
                        .map(|(p, _)| p.clone())
                });
            if let Some(p) = path {
                listed.push((id, p));
            }
        }
    }
    id
}

/// The beam pictures known, and in the order they were first asked for (each renderer is
/// handed them from where it stands, see `upload_corona_textures`). Process-wide like the
/// numbers in `CORONA_TEXTURES`: a picture file has one number for every renderer.
type CookiePictures = (
    std::collections::HashSet<u16>,
    Vec<(u16, std::path::PathBuf)>,
);
static COOKIE_PICTURES: std::sync::Mutex<Option<CookiePictures>> = std::sync::Mutex::new(None);

#[cfg(test)]
mod bitmap_tests {
    /// A lamp's effect bitmap named `.bmp` but shipped only as a `.dds` of the same name is
    /// found, as a material's texture is (the Helferlein signals' `Eff_li.bmp`); with no
    /// picture of that name at all the standard glow stays.
    #[test]
    fn a_light_bitmap_shipped_as_dds_is_found() {
        let dir = std::env::temp_dir().join("openomsi-light-bitmap-dds-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Signals/texture")).unwrap();
        std::fs::write(dir.join("Signals/texture/Glimmer_lamp.dds"), b"DDS ").unwrap();
        let id = super::corona_texture_id(&dir.join("Signals"), "Glimmer_lamp.bmp");
        assert_ne!(id, 0, "the .dds stands in for the .bmp");
        assert_eq!(
            id,
            super::texture_id_of(dir.join("Signals/texture/Glimmer_lamp.dds"))
        );
        assert_eq!(
            super::corona_texture_id(&dir.join("Signals"), "Nowhere_lamp.bmp"),
            0
        );
    }
}

/// Map lights and scenery coronas are only drawn this close to the camera.
const MAP_LIGHT_RANGE: f64 = 600.0;
const CORONA_RANGE: f64 = 1500.0;
/// A vehicle out of the view (`VehicleInstance::ai_visuals`) shines only this close to the camera.
const UNSEEN_LIGHT_RANGE: f64 = 120.0;
/// How far the camera may move before the nearby static lights are gathered again.
const NEAR_MARGIN: f64 = 100.0;

/// How much the map's lamps light the scene in the darkness `night`: nothing by day, in full
/// from dusk on. The weather switches them on by day too (Omsi.exe's daylight sum), where
/// their coronas and night maps show they are lit but their pools are lost in the daylight,
/// while any light at all makes every pixel walk the lamp grid: 0.46 ms of a 3.2 ms GPU
/// frame in a rainy morning at 1440p.
fn lamp_light_level(night: f32) -> f32 {
    ((night - 0.2) / 0.3).clamp(0.0, 1.0)
}

/// The map's lights and coronas near the camera, switched for the lamp state. Going
/// through every corona of a city map (traffic lights, street lamps, signs) each frame
/// cost a millisecond; the near ones only change when the camera has moved on, the lamps
/// switch or tiles have loaded or gone (the streamer rebuilds the world's lists then).
/// Kept by the world they come from (`World::near_lights`).
#[derive(Default)]
pub(crate) struct NearLights {
    generation: u64,
    lamps_on: bool,
    lamps_light: bool,
    centre: DVec3,
    counts: (usize, usize),
    lights: Vec<PointLight>,
    coronas: Vec<Corona>,
}

/// Which vehicles may draw their script-authored smoke particles. Scenery smoke and
/// emissive vehicle effects (sparks, flares) are independent of this option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleSmoke {
    All,
    PlayerOnly,
    Off,
}

impl VehicleSmoke {
    pub fn from_setting(s: &str) -> Self {
        match s {
            "player" => Self::PlayerOnly,
            "off" => Self::Off,
            _ => Self::All,
        }
    }
}

/// Gain for white headlights on *other* vehicles in every graphics mode.
/// This is applied only to the new per-vehicle slice, never the map's street lamps.
/// In Enhanced the beam profile (or an authored cookie) lights the pavement itself,
/// so changing only the corona would leave the bright patch on the road unchanged.
fn scale_traffic_headlights(coronas: &mut [Corona], lights: &mut [PointLight], gain: f32) {
    let gain = if gain.is_finite() {
        gain.clamp(0.0, 2.0)
    } else {
        1.0
    };
    if gain == 1.0 {
        return;
    }
    for corona in coronas {
        if corona.color.iter().all(|c| *c >= 0.65) {
            corona.brightness *= gain;
        }
    }
    for light in lights {
        if !light.color.iter().all(|c| *c >= 0.65) {
            continue;
        }
        let headlamp = match light.mode {
            LightMode::Vanilla => light.d3d_spot.is_some(),
            LightMode::Enhanced => light.beam != 0.0 || light.cookie.is_some(),
            LightMode::Both => false,
        };
        if headlamp {
            light.intensity *= gain;
        }
    }
}

/// Fill the scene's lights for this frame, the lamps' cones in the weather `cone`.
pub fn collect(
    world: &World,
    scene: &mut Scene,
    daylight: &Daylight,
    camera_pos: DVec3,
    vehicles: &[&VehicleInstance],
    cone: ConeWeather,
    smoke_mode: VehicleSmoke,
    player_first: bool,
    traffic_headlights: f32,
) {
    scene.lights.clear();
    scene.coronas.clear();
    scene.smoke.clear();
    omsi_sim::particles::set_eye(camera_pos);
    *world.particle_eye.lock() = Some(camera_pos);
    let night = daylight.night;
    {
        let mut near = world.near_lights.lock();
        let static_lights = world.static_lights.lock();
        let static_coronas = world.static_coronas.lock();
        let generation = world
            .tiles_generation
            .load(std::sync::atomic::Ordering::Relaxed);
        let lamp_level = lamp_light_level(night);
        let lamps_light = daylight.lamps_on && lamp_level > 0.0;
        let stale = near.generation != generation
            || near.lamps_on != daylight.lamps_on
            || near.lamps_light != lamps_light
            || near.counts != (static_lights.len(), static_coronas.len())
            || (near.centre - camera_pos).length_squared() > NEAR_MARGIN * NEAR_MARGIN;
        if stale {
            *near = NearLights {
                generation,
                lamps_on: daylight.lamps_on,
                lamps_light,
                centre: camera_pos,
                counts: (static_lights.len(), static_coronas.len()),
                lights: Vec::new(),
                coronas: Vec::new(),
            };
            let light_near_sq = (MAP_LIGHT_RANGE + NEAR_MARGIN) * (MAP_LIGHT_RANGE + NEAR_MARGIN);
            if lamps_light {
                near.lights.extend(
                    static_lights
                        .iter()
                        .filter(|l| (l.position - camera_pos).length_squared() < light_near_sq),
                );
            }
            let corona_near_sq = (CORONA_RANGE + NEAR_MARGIN) * (CORONA_RANGE + NEAR_MARGIN);
            for c in static_coronas.iter() {
                let on = match &c.switch {
                    LightSwitch::Constant(x) => *x,
                    LightSwitch::Night => daylight.lamps_on as i32 as f32,
                    LightSwitch::Variable(_) => daylight.lamps_on as i32 as f32,
                };
                if on <= 0.0 || (c.corona.position - camera_pos).length_squared() > corona_near_sq {
                    continue;
                }
                let mut corona = c.corona;
                corona.brightness *= on.min(1.0);
                near.coronas.push(corona);
            }
        }
        let map_light_sq = MAP_LIGHT_RANGE * MAP_LIGHT_RANGE;
        scene.lights.extend(
            near.lights
                .iter()
                .filter(|l| (l.position - camera_pos).length_squared() < map_light_sq)
                .map(|l| PointLight {
                    intensity: l.intensity * lamp_level,
                    ..*l
                }),
        );
        let corona_sq = CORONA_RANGE * CORONA_RANGE;
        scene.coronas.extend(
            near.coronas
                .iter()
                .filter(|c| (c.position - camera_pos).length_squared() <= corona_sq),
        );
    }
    // traffic lamps glow with what they show, by day as well
    let lamp_range_sq = 1500.0 * 1500.0;
    for lamp in world.light_objects.lock().iter() {
        if (lamp.pos - camera_pos).length_squared() > lamp_range_sq {
            continue;
        }
        for ((c, _), lit) in lamp.coronas.iter().zip(&lamp.lit) {
            if *lit <= 0.0 {
                continue;
            }
            let mut corona = *c;
            corona.brightness *= lit.min(1.0);
            scene.coronas.push(corona);
        }
    }
    // scenery lamps their own script switches, as bright as it says
    crate::scripted::push_script_lamp_glows(
        &world.scripted.lock().views,
        camera_pos,
        CORONA_RANGE,
        &mut scene.coronas,
    );
    for list in world.particle_objects.lock().values() {
        for po in list {
            if !po.set.quiet() && (po.pos - camera_pos).length_squared() < lamp_range_sq {
                particle_sprites(&po.set, &mut scene.smoke, &mut scene.coronas);
            }
        }
    }
    if omsi_cfg::flags::OMSI_DEBUG_PARTICLES.is_set() {
        if let Some(p) = scene.smoke.first() {
            log::info!(
                "smoke: {} particles from objects, first at ({:.1}, {:.1}, {:.1}) size {:.2} alpha {:.2}",
                scene.smoke.len(),
                p.position.x,
                p.position.y,
                p.position.z,
                p.size,
                p.alpha
            );
        }
    }
    let vehicle_smoke = scene.smoke.len();
    // the headlamps lent to cars without spots of their own: the nearest few alone (see
    // `AI_BEAMS`)
    // (by day they light nothing anyone sees, yet any light at all in the scene makes every
    // pixel look through the lamp grid and the weather's fog work the lamps' air light out -
    // 13 ms of a 25 ms frame in a grey winter noon where the cars have their lights on; so
    // how many cars are lent beams, and how far, goes with how dark the scene is, the weather's
    // gloom included, see `cars_with_beams`)
    let dark = if cone.enhanced {
        night.max(cone.gloom)
    } else {
        1.0
    };
    let beams = cars_with_beams(vehicles, camera_pos, dark);
    let corona_sq = CORONA_RANGE * CORONA_RANGE;
    let unseen_sq = UNSEEN_LIGHT_RANGE * UNSEEN_LIGHT_RANGE;
    for (k, v) in vehicles.iter().enumerate() {
        // (what is not drawn does not shine: a car out of the view and beyond the mirrors'
        // reach, or past the coronas' range, is left out whole - at night with hundreds of
        // cars about their lamps made up most of the lights and coronas of a frame)
        let d_sq = (v.position - camera_pos).length_squared();
        if d_sq > corona_sq || (!v.ai_visuals && d_sq > unseen_sq) {
            continue;
        }
        let corona_start = scene.coronas.len();
        let light_start = scene.lights.len();
        vehicle_lights(
            v,
            &mut scene.coronas,
            &mut scene.lights,
            player_first && k == 0,
            &world.cookie_fades,
            beams.contains(&k),
        );
        // Include Enhanced's physically shaded road beams, not just Vanilla's D3D spots.
        // Never scale the driven bus, stationary lamps or colored brake/indicator lamps.
        if !(player_first && k == 0) {
            scale_traffic_headlights(
                &mut scene.coronas[corona_start..],
                &mut scene.lights[light_start..],
                traffic_headlights,
            );
        }
        // light_vehicles puts the player's bus first (if any). LAN guests and AI
        // traffic must not be mistaken for it when no bus is driven locally.
        let vehicle_smoke_enabled = match smoke_mode {
            VehicleSmoke::All => true,
            VehicleSmoke::PlayerOnly => player_first && k == 0,
            VehicleSmoke::Off => false,
        };
        particle_sprites_filtered(
            &v.particles,
            &mut scene.smoke,
            &mut scene.coronas,
            vehicle_smoke_enabled,
        );
        for t in &v.trailers {
            particle_sprites_filtered(
                &t.particles,
                &mut scene.smoke,
                &mut scene.coronas,
                vehicle_smoke_enabled,
            );
        }
    }
    crate::puddles::keep_out_of_cab(vehicles, camera_pos, &mut scene.smoke, vehicle_smoke);
    // A signal approached from below is outside its authored cone; keep enough of its
    // glare to see the lit lens while it is close (#3795). Fog cones and halos are left
    // to the weather below.
    for c in &mut scene.coronas {
        keep_near_glow_visible(c, camera_pos);
    }
    // the lamps' cones in fog: drawn only while the visibility is
    // under 2 km, the fan's radius 2 m times 3 sqrt(100 / visibility) times the glow's
    // strength ((1 - ambient)^2 + 0.8) 0.6 brightness and the light's size; its colour the
    // light's times 0.3 (the viewing angle and the distance take their share in the shader,
    // which is told the visibility in `beam_width`)
    let (vis, night) = cone.get();
    // The halo round a light in fog is half the cone's radius across either way, at 0.2.
    scene.coronas.retain_mut(|c| {
        if !c.beam && !c.halo {
            return true;
        }
        if vis >= 2000.0 {
            return false;
        }
        let glow = (night * night + 0.8) * 0.6 * c.brightness;
        let reach = 3.0 * (100.0 / vis.max(1.0)).sqrt() * glow * c.size;
        c.size = if c.beam { 2.0 * reach } else { reach };
        c.brightness = if c.beam { 0.3 } else { 0.2 };
        c.beam_width = vis.max(1.0);
        c.size > 0.05
    });
    scene
        .coronas
        .extend(crate::sun_glow::sun_glow(daylight, camera_pos));
    if omsi_cfg::flags::OMSI_DEBUG_CONES.is_set() {
        log::info!(
            "cones: visibility {vis:.0} m, dark {night:.2}, {} cones of {} coronas",
            scene.coronas.iter().filter(|c| c.beam).count(),
            scene.coronas.len()
        );
        for c in scene.coronas.iter().filter(|c| c.beam).take(4) {
            log::info!(
                "  cone at ({:.1}, {:.1}, {:.1}) dir {:?} radius {:.2} half angles {:.0}/{:.0} deg tex {}",
                c.position.x,
                c.position.y,
                c.position.z,
                c.direction,
                c.size,
                c.inner_cos.to_degrees(),
                c.cone_cos.to_degrees(),
                c.texture
            );
        }
    }
    if omsi_cfg::flags::OMSI_DEBUG_LIGHT.is_set() {
        scene.lights.push(PointLight {
            position: camera_pos + DVec3::new(0.0, 15.0, -2.0),
            radius: 40.0,
            color: [1.0, 0.9, 0.7],
            intensity: 2.0,
            ..Default::default()
        });
        scene.coronas.push(Corona {
            position: camera_pos + DVec3::new(0.0, 15.0, 0.0),
            size: 1.0,
            color: [1.0, 0.9, 0.7],
            brightness: 1.0,
            direction: Vec3::ZERO,
            cone_cos: -1.0,
            ..Default::default()
        });
        log::info!(
            "static lights: {:?}",
            world
                .static_lights
                .lock()
                .iter()
                .take(3)
                .collect::<Vec<_>>()
        );
        log::info!(
            "static coronas: {:?}",
            world
                .static_coronas
                .lock()
                .iter()
                .take(3)
                .collect::<Vec<_>>()
        );
    }
    // nearest lights first: the grid cells hold a limited number
    // (total_cmp: a light at a NaN position must not end the game)
    scene.lights.sort_by(|a, b| {
        (a.position - camera_pos)
            .length_squared()
            .total_cmp(&(b.position - camera_pos).length_squared())
    });
}

/// The player's flashlight: a hand lamp held beside the eye and aimed where the view looks,
/// a narrow bright cone with a soft edge that lights the way by night (or the inside of a dark
/// cab by day) and reaches 50 m. It shines in both pictures and puts itself first among the
/// lights, so the light grid's cells (which hold a limited number) never drop it.
pub fn flashlight(lights: &mut Vec<PointLight>, eye: DVec3, forward: Vec3, right: Vec3, up: Vec3) {
    let d = forward.normalize_or_zero();
    if d == Vec3::ZERO {
        return;
    }
    // (held a hand's width to the right and below the eye: from the eye itself the cone
    // would light the very pixels it is looked through, without the shading a torch has)
    let at = eye + (right * 0.18 - up * 0.14).as_dvec3();
    // values as a `[spotlight]` declares them: position, direction, colour, range, inner and
    // outer cone (degrees, full angles); a warm white, 50 m, 14 and 42 degrees
    let vals = [
        0.0, 0.0, 0.0, d.x, d.y, d.z, 255.0, 240.0, 215.0, 50.0, 14.0, 42.0,
    ];
    // (the classic picture's spot is Omsi.exe's Direct3D light, as bright by day as by night)
    push_classic_spot(lights, at, d, &vals, FLASHLIGHT_CLASSIC_SHARE, at, false);
    push_enhanced_spot(lights, at, d, Vec3::ZERO, &vals, FLASHLIGHT_SHARE);
}

/// The flashlight held at the camera's eye, shining along its view (`flashlight`).
pub fn flashlight_toward(scene: &mut Scene, cam: &omsi_render::Camera, dir: Vec3) {
    let right = dir.cross(Vec3::Z).normalize_or(cam.right());
    let mut torch = Vec::with_capacity(2);
    flashlight(&mut torch, cam.position, dir, right, right.cross(dir));
    scene.lights.splice(0..0, torch);
}

pub fn flashlight_ahead(scene: &mut Scene, cam: &omsi_render::Camera) {
    let mut torch = Vec::with_capacity(2);
    flashlight(
        &mut torch,
        cam.position,
        cam.forward(),
        cam.right(),
        cam.up(),
    );
    // (first of the lights: they are sorted by distance and a grid cell holds a few)
    scene.lights.splice(0..0, torch);
}

/// A flashlight's share of a headlamp pair's strength: one small lamp, not two big ones.
const FLASHLIGHT_SHARE: f32 = 0.45;

/// The same lamp's share in the classic picture, whose spot is attenuated by its range (a
/// 50 m range keeps half of the light at 10 m).
const FLASHLIGHT_CLASSIC_SHARE: f32 = 1.0;

/// How far Omsi.exe moves every `[smoke]` and `[particle_emitter]` puff towards the eye in
/// depth (m): 0x5a1d54 gives each particle 0.1, which 0x5a2b5c takes off the view depth it
/// projects the puff's depth at.
const SMOKE_Z_OFFSET: f32 = 0.1;

/// The particles of a particle set as the renderer draws them: smoke blended over the scene,
/// and the glowing ones (`--PS_emissive--`: sparks, rockets, a flame) as coronas.
pub fn particle_sprites(
    set: &omsi_sim::particles::ParticleSet,
    smoke: &mut Vec<omsi_render::SmokeParticle>,
    coronas: &mut Vec<Corona>,
) {
    particle_sprites_filtered(set, smoke, coronas, true);
}

/// Keep glowing effects even when a vehicle's non-emissive smoke is hidden.
fn particle_sprites_filtered(
    set: &omsi_sim::particles::ParticleSet,
    smoke: &mut Vec<omsi_render::SmokeParticle>,
    coronas: &mut Vec<Corona>,
    smoke_enabled: bool,
) {
    for (p, def) in set.particles() {
        if !smoke_enabled && !def.emissive && !def.glass {
            continue;
        }
        let alpha = p.alpha();
        if alpha <= 0.002 {
            continue;
        }
        if def.emissive {
            coronas.push(Corona {
                position: p.pos,
                size: (p.size() * 0.5).max(0.02),
                color: p.color,
                brightness: alpha,
                direction: Vec3::ZERO,
                cone_cos: -1.0,
                z_offset: 0.0,
                ..Default::default()
            });
        } else {
            smoke.push(omsi_render::SmokeParticle {
                position: p.pos,
                size: p.size() * 0.5,
                color: p.color,
                alpha,
                spin: p.spin,
                z_offset: if def.glass { 0.03 } else { SMOKE_Z_OFFSET },
                // (to fade into, where Omsi.exe lets the road cut it off)
                ground: (p.ground.is_finite() && !def.glass).then_some(p.ground),
                glass: match (def.glass, p.lying) {
                    (false, _) => omsi_render::Glass::No,
                    (true, false) => omsi_render::Glass::Falling,
                    (true, true) => omsi_render::Glass::Lying,
                },
            });
        }
    }
}

/// OMSI's picture for every `[smoke]` particle: `Texture\rauch.tga` of the game folder.
pub fn load_smoke_texture(renderer: &mut omsi_render::Renderer, root: &std::path::Path) {
    let path = omsi_cfg::resolve_path(root, "Texture/rauch.tga");
    match omsi_texture::decode_file(&path) {
        Ok(img) => renderer.set_smoke_texture(&img),
        Err(e) => log::warn!("smoke texture {}: {e}", path.display()),
    }
}

#[derive(Clone)]
enum CoronaSource {
    File(std::path::PathBuf),
    Memory {
        path: std::path::PathBuf,
        bytes: std::sync::Arc<[u8]>,
    },
}

// Bounds the retained bytes only: one authenticated pack read can still reach the 64 MiB asset limit.
const MAX_SCOPED_CORONA_BYTES: usize = 8 * 1024 * 1024;
const MAX_SCOPED_CORONA_PATHS: usize = 4096;

/// The pictures of the coronas besides the standard glow: a light's own `bitmap` and the
/// fog cone's `Texture/light_cone.bmp`, numbered as they are first asked for and uploaded
/// before the next frame is drawn (`upload_corona_textures`).
/// Process-wide on purpose: it only numbers picture files (the numbers live on in the
/// world's lights); which of them a renderer holds is the renderer's
/// (`Renderer::pictures_taken`), so a second session's renderer gets them all again.
#[derive(Default)]
struct CoronaTextures {
    ids: std::collections::HashMap<std::path::PathBuf, u16>,
    scoped_ids: std::collections::HashMap<std::path::PathBuf, u16>,
    // Arc<[u8]> hashes and compares by contents, so hash collisions never alias pictures.
    bytes_ids: std::collections::HashMap<std::sync::Arc<[u8]>, u16>,
    /// Every picture numbered, in the order it was numbered.
    listed: Vec<(u16, CoronaSource)>,
    root: Option<std::path::PathBuf>,
    scoped_bytes: usize,
}

static CORONA_TEXTURES: std::sync::Mutex<Option<CoronaTextures>> = std::sync::Mutex::new(None);

/// The game folder the standard pictures (`Texture\…`) are found in.
pub fn set_corona_root(root: &std::path::Path) {
    let mut g = CORONA_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    let t = g.get_or_insert_with(CoronaTextures::default);
    t.root = Some(root.to_path_buf());
    // (the game's own pictures are looked for in the new folder)
    for id in [&CONE_ID, &GLOW_ID, &STAR_ID] {
        id.store(UNKNOWN_ID, std::sync::atomic::Ordering::Relaxed);
    }
}

fn texture_id_of(path: std::path::PathBuf) -> u16 {
    let mut g = CORONA_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    let t = g.get_or_insert_with(CoronaTextures::default);
    if let Some(id) = t.ids.get(&path) {
        return *id;
    }
    let Some(id) = next_corona_id(t.listed.len()) else {
        return 0;
    };
    t.ids.insert(path.clone(), id);
    t.listed.push((id, CoronaSource::File(path)));
    id
}

fn next_corona_id(used: usize) -> Option<u16> {
    u16::try_from(used.checked_add(1)?).ok()
}

fn scoped_texture_id(path: std::path::PathBuf, source: Vec<u8>) -> u16 {
    let mut g = CORONA_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    let t = g.get_or_insert_with(CoronaTextures::default);
    register_scoped_corona_bytes(t, path, source)
}

fn memo_scoped_id(t: &mut CoronaTextures, path: std::path::PathBuf, id: u16) -> u16 {
    if t.scoped_ids.len() >= MAX_SCOPED_CORONA_PATHS && !t.scoped_ids.contains_key(&path) {
        // Byte IDs remain stable; only the bounded path-to-ID memo is cleared.
        t.scoped_ids.clear();
    }
    t.scoped_ids.insert(path, id);
    id
}

fn register_scoped_corona_bytes(
    t: &mut CoronaTextures,
    path: std::path::PathBuf,
    source: Vec<u8>,
) -> u16 {
    if let Some(id) = t.scoped_ids.get(&path) {
        return *id;
    }
    if source.len() > MAX_SCOPED_CORONA_BYTES {
        return memo_scoped_id(t, path, 0);
    }
    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(source);
    if let Some(&id) = t.bytes_ids.get(&bytes) {
        return memo_scoped_id(t, path, id);
    }
    if t.scoped_bytes.saturating_add(bytes.len()) > MAX_SCOPED_CORONA_BYTES {
        return memo_scoped_id(t, path, 0);
    }
    let Some(id) = next_corona_id(t.listed.len()) else {
        return memo_scoped_id(t, path, 0);
    };
    t.scoped_bytes += bytes.len();
    t.bytes_ids.insert(bytes.clone(), id);
    memo_scoped_id(t, path.clone(), id);
    t.listed.push((id, CoronaSource::Memory { path, bytes }));
    id
}

/// The picture id of a light's `bitmap`, looked for as the model's own textures are (its
/// folder's `texture\`, the folder, the vehicle's `texture\`, the game's `Texture\`, a `.dds`
/// of the same name first, then the other picture formats); 0 (the standard glow) when there
/// is no such file.
pub fn corona_texture_id(model_dir: &std::path::Path, name: &str) -> u16 {
    // (every lit lamp of every vehicle asks every frame: looked up once, and found again by
    // the folder and the name as they are - a key made of copies of them was two
    // allocations a lamp a frame)
    type Known =
        std::collections::HashMap<std::path::PathBuf, std::collections::HashMap<String, u16>>;
    static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);
    if let Some(&id) = KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(model_dir))
        .and_then(|m| m.get(name))
    {
        return id;
    }
    let root = CORONA_TEXTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|t| t.root.clone())
        .unwrap_or_default();
    // (found as a material's texture is: the Helferlein signals' `Eff_li.bmp` ships only
    // as `Eff_li.dds`, and looked for under its own name alone the plain glow was drawn)
    let search = crate::texture_dirs(&root, model_dir);
    let search: Vec<&std::path::Path> = search.iter().map(std::path::PathBuf::as_path).collect();
    let id = omsi_texture::find_texture(name, &search).map_or(0, texture_id_of);
    KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(Default::default)
        .entry(model_dir.to_path_buf())
        .or_default()
        .insert(name.to_string(), id);
    id
}

pub(super) fn corona_texture_id_with_texture_dirs(
    model_dir: &std::path::Path,
    name: &str,
    publisher_texture_dirs: &[std::path::PathBuf],
) -> u16 {
    if publisher_texture_dirs.is_empty() {
        return corona_texture_id(model_dir, name);
    }
    let root = CORONA_TEXTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|t| t.root.clone())
        .unwrap_or_default();
    let mut search = crate::texture_dirs(&root, model_dir);
    crate::world::insert_publisher_texture_dirs(&mut search, publisher_texture_dirs, &root);
    let search: Vec<&std::path::Path> = search.iter().map(|dir| dir.as_path()).collect();
    // The lower-level memo includes the full search path vector, so map scopes do not share hits.
    let Some(path) = omsi_texture::find_texture(name, &search) else {
        return 0;
    };
    let in_publisher_mount = publisher_texture_dirs
        .iter()
        .filter_map(|dir| dir.parent())
        .any(|mount| path.starts_with(mount));
    if in_publisher_mount || omsi_cfg::vfs::is_sealed(&path) {
        if let Some(id) = CORONA_TEXTURES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|textures| textures.scoped_ids.get(&path).copied())
        {
            return id;
        }
        return match omsi_cfg::vfs::read(&path) {
            Ok(bytes) => scoped_texture_id(path, bytes),
            Err(_) => {
                let mut g = CORONA_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
                memo_scoped_id(g.get_or_insert_with(CoronaTextures::default), path, 0)
            }
        };
    }
    texture_id_of(path)
}

/// The id of a game picture not looked for yet in the current game folder. (The ids below
/// are numbers of `CORONA_TEXTURES`, the same for every renderer.)
const UNKNOWN_ID: u32 = u32::MAX;
static CONE_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(UNKNOWN_ID);
static GLOW_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(UNKNOWN_ID);
static STAR_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(UNKNOWN_ID);

/// One of the game's own light pictures in `Texture\` (0, the built-in glow, if missing).
fn stock_texture_id(name: &str, known: &std::sync::atomic::AtomicU32) -> u16 {
    // (asked for every light of every vehicle every frame: the file is looked up once per
    // game folder, not each time - the lookups were a fifth of a frame's CPU time - and
    // kept where no lock and no key has to be made to read it again)
    let id = known.load(std::sync::atomic::Ordering::Relaxed);
    if id != UNKNOWN_ID {
        return id as u16;
    }
    let root = CORONA_TEXTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|t| t.root.clone())
        .unwrap_or_default();
    let p = omsi_cfg::resolve_path(&root, &format!("Texture/{name}"));
    let id = if omsi_cfg::vfs::is_file(&p) {
        texture_id_of(p)
    } else {
        0
    };
    known.store(id as u32, std::sync::atomic::Ordering::Relaxed);
    id
}

/// The fog cone's picture (`Texture\light_cone.bmp`).
pub fn cone_texture_id() -> u16 {
    stock_texture_id("light_cone.bmp", &CONE_ID)
}

/// A light's glow when it names no bitmap of its own, and the halo round it in fog
/// (`Texture\licht.bmp`, the original).
pub fn glow_texture_id() -> u16 {
    stock_texture_id("licht.bmp", &GLOW_ID)
}

/// The star of a light with effect bit 1 (`Texture\light_effect1.bmp`).
pub fn star_texture_id() -> u16 {
    stock_texture_id("light_effect1.bmp", &STAR_ID)
}

/// Upload the pictures this renderer has not been handed yet (those asked for since the
/// last frame; all of them for a new renderer).
pub fn upload_corona_textures(renderer: &mut Renderer) {
    let wanted = WantedPictures::of(renderer.pictures_taken());
    if !wanted.is_empty() {
        hand_over(renderer, &wanted.decode(), wanted.taken);
    }
}

/// The same for a window: a worker decodes the pictures, and they are handed over in a
/// later frame.
pub fn upload_corona_textures_when_read(renderer: &mut Renderer) {
    if let Some(coming) = renderer.pictures_coming() {
        let (read, taken) = (coming.read.clone(), coming.taken);
        let Some(pictures) = read.get() else {
            return;
        };
        renderer.set_pictures_coming(None);
        hand_over(renderer, pictures, taken);
    }
    let wanted = WantedPictures::of(renderer.pictures_taken());
    if wanted.is_empty() {
        return;
    }
    let coming = LightPicturesComing {
        taken: wanted.taken,
        read: Default::default(),
    };
    let read = coming.read.clone();
    let worker = std::thread::Builder::new()
        .name("light pictures".into())
        .spawn(move || {
            omsi_cfg::par::lower_thread_priority();
            let pictures =
                std::panic::catch_unwind(|| wanted.decode()).unwrap_or_else(|_| LightPictures {
                    cookies: wanted.cookies.iter().map(|c| (c.0, None)).collect(),
                    ..Default::default()
                });
            let _ = read.set(pictures);
        });
    match worker {
        Ok(_) => renderer.set_pictures_coming(Some(coming)),
        Err(_) => upload_corona_textures(renderer),
    }
}

fn hand_over(renderer: &mut Renderer, pictures: &LightPictures, taken: (usize, usize)) {
    for (id, img) in &pictures.coronas {
        renderer.set_corona_texture(*id, img);
    }
    for (id, img) in &pictures.cookies {
        renderer.set_cookie_picture(*id, img.as_ref());
    }
    renderer.set_pictures_taken(taken);
}

/// The numbered pictures a renderer has not been handed yet.
struct WantedPictures {
    coronas: Vec<(u16, CoronaSource)>,
    cookies: Vec<(u16, std::path::PathBuf)>,
    taken: (usize, usize),
}

impl WantedPictures {
    fn of((coronas_taken, cookies_taken): (usize, usize)) -> WantedPictures {
        let coronas = CORONA_TEXTURES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|t| t.listed.get(coronas_taken..).unwrap_or_default().to_vec())
            .unwrap_or_default();
        let cookies = COOKIE_PICTURES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|c| c.1.get(cookies_taken..).unwrap_or_default().to_vec())
            .unwrap_or_default();
        WantedPictures {
            taken: (coronas_taken + coronas.len(), cookies_taken + cookies.len()),
            coronas,
            cookies,
        }
    }

    fn is_empty(&self) -> bool {
        self.coronas.is_empty() && self.cookies.is_empty()
    }

    /// A picture that cannot be read is left out: its corona keeps the standard glow.
    fn decode(&self) -> LightPictures {
        let mut out = LightPictures::default();
        for (id, source) in &self.coronas {
            let (path, decoded) = match source {
                CoronaSource::File(path) => (path, omsi_texture::decode_file(path)),
                CoronaSource::Memory { path, bytes } => {
                    (path, omsi_texture::decode_bytes(bytes, path))
                }
            };
            match decoded {
                Ok(img) => out.coronas.push((*id, img)),
                Err(e) => log::warn!("corona picture {}: {e}", path.display()),
            }
        }
        for (id, path) in &self.cookies {
            let img = omsi_texture::decode_file(path)
                .inspect_err(|e| log::warn!("spotlight cookie picture {}: {e}", path.display()));
            out.cookies.push((*id, img.ok()));
        }
        out
    }
}

/// The weather the lamps' cones are drawn in (see [`collect`]): the fog's visibility (m,
/// 0 for none known: no cones) and how dark it is (0 day … 1 night). Falling rain or snow
/// counts only as far as it lowers the visibility.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConeWeather {
    pub fog_visibility_m: f32,
    pub night: f32,
    /// How dark the weather alone makes the day (`gloom_darkness`): it does not change the
    /// cones, but counts in whether the scene is dark enough for the AI cars' beams.
    pub gloom: f32,
    pub enhanced: bool,
}

impl ConeWeather {
    pub fn new(fog_visibility_m: f32, night: f32) -> ConeWeather {
        ConeWeather {
            fog_visibility_m,
            night: night.clamp(0.0, 1.0),
            gloom: 0.0,
            enhanced: false,
        }
    }

    /// [`ConeWeather::new`] for the weather `w`, whose clouds and rain darken the day.
    pub fn of(w: &omsi_content::weather::Weather, night: f32) -> ConeWeather {
        let (kind, rate) = omsi_weather::conditions::precip_of(w);
        let overcast =
            (omsi_content::weather_choice::cover_of(w).clamp(0.0, 1.0) - 0.45).max(0.0) / 0.55;
        let rain = if kind != 0 { rate.clamp(0.0, 1.0) } else { 0.0 };
        ConeWeather {
            gloom: gloom_darkness(overcast, rain),
            ..ConeWeather::new(w.fog.0, night)
        }
    }

    /// The visibility (no fog: a million metres) and the dark.
    fn get(self) -> (f32, f32) {
        let vis = self.fog_visibility_m;
        (if vis > 0.0 { vis } else { 1.0e6 }, self.night)
    }
}

pub use omsi_weather::conditions::vehicle_velocity;

#[cfg(test)]
mod traffic_headlight_brightness_tests {
    use super::*;

    #[test]
    fn traffic_brightness_scales_classic_and_enhanced_beams_but_not_other_lamps() {
        let mut coronas = [
            Corona {
                color: [1.0, 0.95, 0.90],
                brightness: 1.0,
                ..Default::default()
            },
            Corona {
                color: [1.0, 0.2, 0.1],
                brightness: 1.0,
                ..Default::default()
            },
        ];
        let mut lights = [
            PointLight {
                color: [1.0; 3],
                mode: LightMode::Vanilla,
                d3d_spot: Some(omsi_render::D3dSpot {
                    range: 100.0,
                    source: DVec3::ZERO,
                    player: false,
                }),
                intensity: 3.0,
                ..Default::default()
            },
            PointLight {
                color: [1.0; 3],
                mode: LightMode::Enhanced,
                beam: 1.0,
                intensity: 10.0,
                ..Default::default()
            },
            PointLight {
                color: [1.0, 0.2, 0.1],
                mode: LightMode::Enhanced,
                beam: 1.0,
                intensity: 7.0,
                ..Default::default()
            },
            PointLight {
                color: [1.0; 3],
                mode: LightMode::Enhanced,
                intensity: 9.0,
                ..Default::default()
            },
        ];
        scale_traffic_headlights(&mut coronas, &mut lights, 0.25);
        assert_eq!([coronas[0].brightness, coronas[1].brightness], [0.25, 1.0]);
        assert_eq!(lights.map(|l| l.intensity), [0.75, 2.5, 7.0, 9.0]);
    }

    #[test]
    fn traffic_brightness_zero_disables_road_beams_and_invalid_gain_is_neutral() {
        let mut beam = [PointLight {
            color: [1.0; 3],
            mode: LightMode::Enhanced,
            beam: -1.0,
            intensity: 10.0,
            ..Default::default()
        }];
        scale_traffic_headlights(&mut [], &mut beam, f32::NAN);
        assert_eq!(beam[0].intensity, 10.0);
        scale_traffic_headlights(&mut [], &mut beam, 0.0);
        assert_eq!(beam[0].intensity, 0.0);
    }
}

#[cfg(test)]
mod scoped_corona_cache_tests {
    use super::*;

    #[test]
    fn a_broken_picture_does_not_keep_the_others_from_being_handed_over() {
        let mut bmp =
            b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
        bmp.resize(54, 0);
        bmp.extend([0x10, 0x20, 0x30, 0]);
        let memory = |bytes: &[u8]| CoronaSource::Memory {
            path: "lamp.bmp".into(),
            bytes: bytes.into(),
        };
        let wanted = WantedPictures {
            coronas: vec![(1, memory(b"no picture")), (2, memory(&bmp))],
            cookies: vec![(2, "/nowhere/beam.bmp".into())],
            taken: (2, 1),
        };
        let read = wanted.decode();
        assert_eq!(read.coronas.iter().map(|c| c.0).collect::<Vec<_>>(), [2]);
        assert!(matches!(read.cookies[..], [(2, None)]));
    }

    #[test]
    fn scoped_images_deduplicate_by_bytes_and_survive_their_virtual_path() {
        let mut cache = CoronaTextures::default();
        let bytes = b"authenticated image bytes".to_vec();
        let first = register_scoped_corona_bytes(
            &mut cache,
            "/map/.publisher-world/1/1/Texture/a.png".into(),
            bytes.clone(),
        );
        let second = register_scoped_corona_bytes(
            &mut cache,
            "/map/.publisher-world/2/2/Texture/b.png".into(),
            bytes.clone(),
        );
        assert_ne!(first, 0);
        assert_eq!(second, first);
        assert_eq!(cache.listed.len(), 1);
        cache.scoped_ids.clear(); // the mount lease may end; renderer replay still has bytes
        assert!(
            matches!(&cache.listed[0].1, CoronaSource::Memory { bytes: saved, .. } if saved.as_ref() == bytes.as_slice())
        );
        assert_eq!(
            register_scoped_corona_bytes(&mut cache, "/map/reopened/Texture/c.png".into(), bytes),
            first
        );
        assert_eq!(cache.listed.len(), 1);
    }

    #[test]
    fn scoped_images_and_picture_ids_fail_closed_at_their_limits() {
        let mut cache = CoronaTextures::default();
        let oversized = vec![0; MAX_SCOPED_CORONA_BYTES + 1];
        let rejected = std::path::PathBuf::from("/map/Texture/large.png");
        assert_eq!(
            register_scoped_corona_bytes(&mut cache, rejected.clone(), oversized),
            0
        );
        assert_eq!(cache.scoped_ids.get(&rejected), Some(&0));
        assert!(cache.listed.is_empty());
        assert_eq!(next_corona_id(u16::MAX as usize - 1), Some(u16::MAX));
        assert_eq!(next_corona_id(u16::MAX as usize), None);
    }

    #[test]
    fn scoped_corona_total_byte_budget_memoizes_rejection() {
        let mut cache = CoronaTextures::default();
        let half = MAX_SCOPED_CORONA_BYTES / 2;
        assert_ne!(
            register_scoped_corona_bytes(&mut cache, "/map/Texture/a.png".into(), vec![1; half]),
            0
        );
        assert_ne!(
            register_scoped_corona_bytes(&mut cache, "/map/Texture/b.png".into(), vec![2; half]),
            0
        );
        let rejected = std::path::PathBuf::from("/map/Texture/c.png");
        assert_eq!(
            register_scoped_corona_bytes(&mut cache, rejected.clone(), vec![3]),
            0
        );
        assert_eq!(cache.scoped_ids.get(&rejected), Some(&0));
        assert_eq!(cache.listed.len(), 2);
    }

    #[test]
    fn scoped_path_memo_evicts_reopened_aliases_without_changing_content_ids() {
        let mut cache = CoronaTextures::default();
        let bytes = b"same authenticated image";
        let first =
            register_scoped_corona_bytes(&mut cache, "/map/Texture/0.png".into(), bytes.to_vec());
        for index in 1..=MAX_SCOPED_CORONA_PATHS {
            assert_eq!(
                register_scoped_corona_bytes(
                    &mut cache,
                    format!("/map-{index}/Texture/reopened.png").into(),
                    bytes.to_vec()
                ),
                first
            );
        }
        assert!(cache.scoped_ids.len() <= MAX_SCOPED_CORONA_PATHS);
        assert_eq!(cache.bytes_ids.len(), 1);
        assert_eq!(cache.listed.len(), 1);
    }
}

#[cfg(test)]
mod near_glow_tests {
    use super::*;

    #[test]
    fn lamps_light_nothing_by_day_and_fade_in_at_dusk() {
        assert_eq!(lamp_light_level(0.0), 0.0);
        assert_eq!(lamp_light_level(0.2), 0.0);
        assert!((lamp_light_level(0.35) - 0.5).abs() < 1e-6);
        assert_eq!(lamp_light_level(0.5), 1.0);
        assert_eq!(lamp_light_level(1.0), 1.0);
    }

    /// A signal's narrow, road-facing cone, as the stock ones declare it.
    fn signal() -> Corona {
        Corona {
            direction: Vec3::Y,
            cone_cos: 25f32.to_radians().cos(),
            inner_cos: 10f32.to_radians().cos(),
            ..Default::default()
        }
    }

    /// The shader fades the glow as `(outer - angle) / (outer - inner)`.
    fn cone_brightness(c: &Corona, angle: f32) -> f32 {
        let outer = c.cone_cos.acos();
        let inner = c.inner_cos.acos();
        ((outer - angle) / (outer - inner)).clamp(0.0, 1.0)
    }

    /// Driving up beneath a signal puts the eye 45 degrees off its face, outside the
    /// declared 25-degree cone. Its lens is still plainly visible, so its glare must be
    /// too (#3795).
    #[test]
    fn a_near_signal_keeps_a_share_of_its_glow_outside_the_authored_cone() {
        let mut c = signal();
        keep_near_glow_visible(&mut c, DVec3::new(0.0, 3.0, -3.0));
        let k = cone_brightness(&c, 45f32.to_radians());
        assert!(k > 0.23 && k < 0.36, "near glare kept: {k}");
        assert!(c.cone_cos < signal().cone_cos, "the cone was widened");
    }

    /// Away from the lamp the model's cone is drawn exactly as authored.
    #[test]
    fn a_far_signal_keeps_its_authored_cone() {
        let mut c = signal();
        let before = c.cone_cos;
        keep_near_glow_visible(&mut c, DVec3::new(0.0, 40.0, -40.0));
        assert_eq!(c.cone_cos, before);
    }

    /// A lamp is not made to shine out of the back of its housing.
    #[test]
    fn a_lamp_is_not_lit_from_behind() {
        let mut c = signal();
        let before = c.cone_cos;
        keep_near_glow_visible(&mut c, DVec3::new(0.0, -3.0, -1.0));
        assert_eq!(c.cone_cos, before);
    }

    /// The New Flyer's side indicators declare `30 30` (#3223).
    #[test]
    fn a_lamp_with_equal_cones_is_not_widened() {
        let mut c = signal();
        c.inner_cos = c.cone_cos;
        keep_near_glow_visible(&mut c, DVec3::new(0.0, 3.0, -3.0));
        assert_eq!(c.cone_cos, signal().cone_cos);
    }

    /// The fog cone and the halo are lit fog, not the lens's glare: their angles are the
    /// weather's, and an omni light has no cone to widen.
    #[test]
    fn fog_and_omnidirectional_lamps_keep_their_angles() {
        for (beam, halo, omni) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            let mut c = signal();
            c.beam = beam;
            c.halo = halo;
            if omni {
                c.direction = Vec3::ZERO;
                c.cone_cos = -1.0;
            }
            let before = c.cone_cos;
            keep_near_glow_visible(&mut c, DVec3::new(0.0, 3.0, -3.0));
            assert_eq!(c.cone_cos, before);
        }
    }
}
