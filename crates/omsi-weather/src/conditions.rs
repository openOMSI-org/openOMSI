//! The weather's state between the frames: what falls (`precip_of`), how wet the roads
//! are, the clouds' drift with the wind, and how fast a vehicle meets the air.

use omsi_content::weather::Weather;
use std::path::Path;

/// The classic sky's cloud tiling (m): the same as `omsi_render::VANILLA_CLOUD_PERIOD`, which
/// this crate cannot see (a test in omsi-app holds the two together).
pub const CLOUD_PERIOD: f32 = 10000.0;

/// The enhanced clouds' drift is kept modulo this many 2500 m tiles: a whole number of
/// periods of every texture the clouds are read from (the shape map, 13 km: 26 tiles; the
/// cover field, 14 km x 1 / 0.35 = 40 km: 16 tiles; the billows, 420 m at 1.3 times the
/// drift: 42 tiles), so the wrap moves none of them. Kept modulo one tile, as it was, the
/// whole sky jumped by 2500 m whenever the drift went round - every eight minutes or so in a
/// 5 m/s wind - and the sky cube blended the old clouds and the new for seconds after. The
/// wrap is 10 920 km of wind now; the high layer's noise (not periodic) jumps once in that.
pub const CLOUD_DRIFT_WRAP: f64 = 4368.0;

/// The clouds' drift after `time` seconds of a steady wind (see `cloud_drift_step`).
pub fn cloud_drift_at(w: &Weather, time: f64) -> [f64; 4] {
    let mut d = [0.0; 4];
    cloud_drift_step(&mut d, w, time);
    d
}

/// Move the clouds on by `secs` of [wind] direction (deg) speed (m/s), in 2500 m tiles,
/// modulo `CLOUD_DRIFT_WRAP` (in f64: a frame's step at 240 frames a second is a few
/// millionths of a tile, which an f32 drops near the wrap). (Taken
/// from the absolute time, every change of the wind while a weather blends in moved the
/// whole sky by time x change.) `d[2..4]`: the classic sky's clouds, in metres (modulo
/// `VANILLA_CLOUD_PERIOD`) as Omsi.exe moves them (0x753428) - by the wind's speed along
/// its direction taken as degrees x pi/200, its slip from pi/180 kept, so that they drift
/// the way the original's do. The enhanced clouds take the same direction: they go with
/// the air the smoke and the rain below them move in (`wind_vector`; the sky samples at
/// the place plus the drift, so the clouds move against it).
pub fn cloud_drift_step(d: &mut [f64; 4], w: &Weather, secs: f64) {
    let omsi_dir = w.wind.0 as f64 * std::f64::consts::PI / 200.0;
    let speed = w.wind.1 as f64;
    let s = secs * speed / 2500.0;
    // (either side of zero: near the wrap an f32 moves the sky by 1.2 m steps, #5004)
    let round = |v: f64| {
        let half = CLOUD_DRIFT_WRAP / 2.0;
        (v + half).rem_euclid(CLOUD_DRIFT_WRAP) - half
    };
    d[0] = round(d[0] + omsi_dir.sin() * s);
    d[1] = round(d[1] + omsi_dir.cos() * s);
    let period = CLOUD_PERIOD as f64;
    d[2] = (d[2] + omsi_dir.sin() * speed * secs).rem_euclid(period);
    d[3] = (d[3] + omsi_dir.cos() * speed * secs).rem_euclid(period);
}

/// The air's velocity (m/s, world: x east, y north, z up) in this weather, as Omsi.exe
/// works it out every frame (`TWeather.Calculate`, 0x753428, its `ActualWindVec`):
/// `-speed * (sin, cos)` of the direction times pi/200. The wind blows *from* the
/// direction given, as the METAR reader at 0x63ce40 stores it (degrees), but Omsi.exe
/// turns it with pi/200 - as if it were in gradians - so a 90 deg wind comes from 81 deg,
/// and 360 deg from 324. The smoke (0x5a238c), the rain and snow (`precipVec`, the fall
/// plus this, 0x755798) and the classic clouds (see `cloud_drift_step`) all move with it,
/// so everything here that the air carries takes this one vector.
pub fn wind_vector(w: &Weather) -> glam::Vec3 {
    let (dir, speed) = w.wind;
    let a = dir * std::f32::consts::PI / 200.0;
    -speed * glam::Vec3::new(a.sin(), a.cos(), 0.0)
}

/// What dries a wet road: how much more water the air can take up, the sun on the road and
/// the wind over it (see [`DryingAir::drying_rate`]).
#[derive(Debug, Clone, Copy)]
pub struct DryingAir {
    /// The air's temperature (°C) and the water in it (g/m³, `Weather_AbsHum`).
    pub temp: f32,
    pub abs_hum: f32,
    /// The wind's speed (m/s).
    pub wind: f32,
    /// The sunshine on the road: the sun's height (its sine) under the clear part of the sky
    /// (0..1).
    pub sun: f32,
}

/// The drying of a road under the sun at its highest, as water the air could still take up
/// (g/m³): in sunshine a road dries several times faster than in the same air under cloud.
const SUN_DRYING: f32 = 10.0;
/// How much each m/s of wind speeds the drying up.
const WIND_DRYING: f32 = 0.3;
/// The least water the air is taken to take up (g/m³): in a fog a road still dries, slowly
/// (the traffic on it, the warmth of the asphalt).
const MIN_DEFICIT: f32 = 0.5;
/// Scales the drying so that a soaked road dries in twenty minutes in middling weather (15 °C,
/// 60 % humidity, 3 m/s of wind, half sun: `the_middling_day_dries_a_road_in_twenty_minutes`).
const DRYING_SCALE: f32 = 23_100.0;
/// How wet a road gets from a snow cover melting on it (wetness per unit of cover).
const MELT_WATER: f32 = 1.5;

/// The water the air holds when saturated at `temp` °C (g/m³), from the Magnus formula.
fn saturation_density(temp: f32) -> f32 {
    let vapour_hpa = 6.112 * (17.67 * temp / (temp + 243.5)).exp();
    216.7 * vapour_hpa / (temp + 273.15)
}

impl DryingAir {
    /// The air of weather `w` with the sun `sun_altitude_deg` above the horizon.
    pub fn of(w: &Weather, sun_altitude_deg: f32) -> DryingAir {
        let clear = 1.0 - omsi_content::weather_choice::cover_of(w);
        let sun = sun_altitude_deg.to_radians().sin().max(0.0) * clear;
        DryingAir {
            temp: w.temp.0,
            abs_hum: w.temp.1,
            wind: w.wind.1.max(0.0),
            sun,
        }
    }

    /// How much of its wetness a road loses in a second (1 = soaked to dry), as water
    /// evaporates (a Penman-like balance): faster the drier and warmer the air, the more sun
    /// is on the road and the more wind blows over it. At or below 0 °C the water does not
    /// go: it freezes on the road (black ice, see `omsi_sim::vehicle::road_grip`).
    pub fn drying_rate(&self) -> f32 {
        if self.temp <= 0.0 {
            return 0.0;
        }
        let deficit = (saturation_density(self.temp) - self.abs_hum).max(MIN_DEFICIT);
        (deficit + SUN_DRYING * self.sun.clamp(0.0, 1.0)) * (1.0 + WIND_DRYING * self.wind)
            / DRYING_SCALE
    }
}

/// How wet the roads are after `secs` more of this weather (game seconds), from `start`: rain
/// soaks them in a few minutes, the air and the sun dry them (`air`) - in twenty minutes on a
/// middling day, in a few under a summer sun, in hours on a damp night, not at all in a frost.
/// `melt` is the snow cover that melted in these seconds, whose water wets the road.
pub fn road_wetness(rate: f32, secs: f64, start: f32, air: &DryingAir, melt: f32) -> f32 {
    let start = start + melt.max(0.0) * MELT_WATER;
    if rate > 0.0 {
        (start + secs as f32 * rate / 180.0).clamp(0.0, 1.0)
    } else {
        (start - secs as f32 * air.drying_rate()).clamp(0.0, 1.0)
    }
}

/// The wetness the picture is drawn with: the last 2 % of a drying road, which nobody sees and
/// which last for minutes, faded out, so that the renderer draws a dry day without the rain's
/// code (it costs an integrated GPU a quarter of its frames).
pub fn drawn_wetness(wetness: f32) -> f32 {
    const DAMP: f32 = 0.02;
    wetness.min((wetness - DAMP) * 2.0).max(0.0)
}

/// The share of the road's water that shows beside snow that covers the ground in part: none in
/// a frost or while it snows, as under a full cover; it goes over the first tenth of the cover.
/// Snow and water together cost the renderer its cheaper shadings.
pub fn wet_beside_snow(w: &Weather, cover: f32) -> f32 {
    if cover <= 0.0 || cover >= 1.0 {
        return 1.0;
    }
    let snowing = match precip_of(w) {
        (2, rate) => (rate / 0.05).min(1.0),
        _ => 0.0,
    };
    let thawing = (w.temp.0 / 0.5).clamp(0.0, 1.0) * (1.0 - snowing);
    1.0 + (thawing - 1.0) * (cover / 0.1).min(1.0)
}

/// The water standing in the puddles (`[groundwet]`'s third value, `Bodennaesse`, 0 … 255) of
/// a road this wet (0 … 1): the stock rain presets' 115 when soaked, none when dry. A fixed 115
/// made every `[puddles]` road hold like a flooded one in the sun (tyres 0.65 for 0.78).
pub fn standing_water(wetness: f32) -> f32 {
    wetness.clamp(0.0, 1.0) * 115.0
}

/// Push the weather into a vehicle's script host.
pub fn precip_of(w: &Weather) -> (i32, f32) {
    let kind = w.precip.first().copied().unwrap_or(0.0) as i32;
    let rate = if kind == 0 {
        0.0
    } else {
        (w.precip.get(1).copied().unwrap_or(0.0) / 255.0).clamp(0.0, 1.0)
    };
    (kind, rate)
}

/// What of this weather Omsi.exe's daylight takes in (the street lamps, the AI's lights,
/// the `[NightMapMode]` night textures, `Envir_Brightness`): its `[fog]`, what falls, and
/// its clouds - `overcast` is whether the clouds.cfg type it names is an `ovc` deck, `None`
/// when it names none (`-1`) or one clouds.cfg lacks. Clouds that are only drawn
/// (`decorative_clouds`) are no clouds here.
pub fn sky_weather(w: &Weather, overcast: Option<bool>) -> omsi_sim::daylight::SkyWeather {
    let kind = w.precip.first().copied().unwrap_or(0.0) as i32;
    omsi_sim::daylight::SkyWeather {
        visibility: w.fog.0,
        fog_density: w.fog.1,
        precip_kind: kind,
        precip_strength: w.precip.get(1).copied().unwrap_or(0.0).clamp(0.0, 255.0),
        clouds: overcast.filter(|_| !w.decorative_clouds && !w.clouds.0.trim().starts_with("-1")),
    }
}

/// [`sky_weather`] with the cloud type looked up in the game's `Weather\clouds.cfg` (see
/// [`overcast`]): what the weather says, whatever the renderer drew of it.
pub fn daylight_weather(w: &Weather) -> omsi_sim::daylight::SkyWeather {
    let ovc = if w.decorative_clouds {
        None
    } else {
        overcast(&w.clouds.0)
    };
    sky_weather(w, ovc)
}

/// A `[cloudtype]` of `Weather/clouds.cfg`: its texture (under `Texture\`), the metres of
/// ground a tile of it covers, and whether it is an `ovc` deck (else `sct`).
#[derive(Debug, Clone, PartialEq)]
pub struct CloudType {
    pub texture: String,
    pub size: f32,
    pub overcast: bool,
}

/// The `[cloudtype]` entry named `kind` (`-1` or empty: none) of `root`'s clouds.cfg, read
/// as Omsi.exe reads it (0x754664): name, texture, size, then `ovc` or `sct`.
pub fn cloud_type(root: &Path, kind: &str) -> Option<CloudType> {
    if kind.is_empty() || kind.starts_with("-1") {
        return None;
    }
    let cfg = omsi_cfg::vfs::read(&root.join("Weather").join("clouds.cfg")).ok()?;
    cloud_type_in(&omsi_cfg::codepage::decode(&cfg), kind)
}

/// The `[cloudtype]` named `kind` in the text of a clouds.cfg.
pub fn cloud_type_in(text: &str, kind: &str) -> Option<CloudType> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();
    (0..lines.len()).find_map(|i| {
        if !lines[i].eq_ignore_ascii_case("[cloudtype]")
            || !lines
                .get(i + 1)
                .is_some_and(|n| n.eq_ignore_ascii_case(kind))
        {
            return None;
        }
        Some(CloudType {
            texture: lines.get(i + 2)?.to_string(),
            size: lines
                .get(i + 3)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| *v > 0.0)
                .unwrap_or(2000.0),
            overcast: lines
                .get(i + 4)
                .is_some_and(|v| v.eq_ignore_ascii_case("ovc")),
        })
    })
}

/// Whether the cloud type `kind` is an `ovc` deck (`None`: no clouds, or a type clouds.cfg
/// lacks), from the `Weather\clouds.cfg` of the first content root that has one. Each type
/// is read once while the content stays the same: the daylight asks every frame.
pub fn overcast(kind: &str) -> Option<bool> {
    type Seen = (u64, Vec<(String, Option<bool>)>);
    static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let kind = kind.trim();
    if kind.is_empty() || kind.starts_with("-1") {
        return None;
    }
    let generation = omsi_cfg::content_generation();
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.as_ref().is_none_or(|(g, _)| *g != generation) {
        *seen = Some((generation, Vec::new()));
    }
    let (_, known) = seen.as_mut()?;
    if let Some((_, o)) = known.iter().find(|(k, _)| k.eq_ignore_ascii_case(kind)) {
        return *o;
    }
    let o = omsi_cfg::find_in_roots("Weather\\clouds.cfg")
        .and_then(|(_, path)| omsi_cfg::vfs::read(&path).ok())
        .and_then(|cfg| cloud_type_in(&omsi_cfg::codepage::decode(&cfg), kind))
        .map(|t| t.overcast);
    known.push((kind.to_string(), o));
    o
}

/// The weather's precipitation strength (0..1, of its 255) whatever falls, or nothing: the
/// scripts' `PrecipRate` system variable, which Omsi.exe sets every frame to the
/// strength / 255 alone (0x6ff020) - a `#CAVOK` weather's `0` / `32` reads 0.125 there,
/// where `precip_of` says nothing falls.
pub fn precip_strength(w: &Weather) -> f32 {
    (w.precip.get(1).copied().unwrap_or(0.0) / 255.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod drying_tests {
    use super::*;

    /// Seconds a soaked road takes to dry in `air`.
    fn dries_in(air: DryingAir) -> f32 {
        1.0 / air.drying_rate()
    }

    /// The air at `temp` °C and `rh` relative humidity (0..1).
    fn air(temp: f32, rh: f32, wind: f32, sun: f32) -> DryingAir {
        DryingAir {
            temp,
            abs_hum: rh * saturation_density(temp),
            wind,
            sun,
        }
    }

    #[test]
    fn the_middling_day_dries_a_road_in_twenty_minutes() {
        let t = dries_in(air(15.0, 0.6, 3.0, 0.5));
        assert!((t - 1200.0).abs() < 30.0, "{t} s");
    }

    #[test]
    fn sun_wind_and_dry_air_dry_faster_and_a_damp_night_slower() {
        let summer = dries_in(air(25.0, 0.4, 4.0, 1.0));
        assert!(summer < 600.0, "a summer noon: {summer} s");
        let night = dries_in(air(8.0, 0.9, 1.0, 0.0));
        assert!(night > 3.0 * 3600.0, "a damp night: {night} s");
        let middling = air(15.0, 0.6, 3.0, 0.5);
        assert!(
            air(15.0, 0.6, 3.0, 1.0).drying_rate() > middling.drying_rate(),
            "more sun"
        );
        assert!(
            air(15.0, 0.6, 8.0, 0.5).drying_rate() > middling.drying_rate(),
            "more wind"
        );
        assert!(
            air(15.0, 0.3, 3.0, 0.5).drying_rate() > middling.drying_rate(),
            "drier air"
        );
        // even saturated air dries a road in the end
        assert!(air(10.0, 1.0, 0.0, 0.0).drying_rate() > 0.0);
    }

    #[test]
    fn a_frost_keeps_the_water_on_the_road() {
        let frost = air(-2.0, 0.8, 5.0, 1.0);
        assert_eq!(frost.drying_rate(), 0.0);
        assert_eq!(road_wetness(0.0, 3600.0, 0.7, &frost, 0.0), 0.7);
    }

    #[test]
    fn rain_soaks_and_melting_snow_wets_the_road() {
        let a = air(15.0, 0.6, 3.0, 0.5);
        // rain soaks as before: a heavy shower in three minutes
        assert!((road_wetness(1.0, 90.0, 0.0, &a, 0.0) - 0.5).abs() < 1e-6);
        assert_eq!(road_wetness(1.0, 600.0, 0.0, &a, 0.0), 1.0);
        // a dry road under a thawing snow cover gets wet
        let thaw = air(4.0, 0.9, 1.0, 0.0);
        assert!(road_wetness(0.0, 1.0, 0.0, &thaw, 0.2) > 0.25);
        // and dries by the air, by game time
        let half = road_wetness(0.0, 600.0, 1.0, &a, 0.0);
        assert!((half - 0.5).abs() < 0.02, "{half}");
    }

    #[test]
    fn puddle_water_follows_snowmelt_and_drying() {
        let thaw = air(4.0, 0.9, 1.0, 0.0);
        let wet = road_wetness(0.0, 1.0, 0.0, &thaw, 0.4);
        assert!(standing_water(wet) > 0.2 * 255.0);

        let sunny = air(25.0, 0.4, 4.0, 1.0);
        let partly_dry = road_wetness(0.0, 180.0, wet, &sunny, 0.0);
        assert!(standing_water(partly_dry) < 0.2 * 255.0);
        let dry = road_wetness(0.0, 600.0, partly_dry, &sunny, 0.0);
        assert_eq!(standing_water(dry), 0.0);
    }

    #[test]
    fn the_sun_is_its_height_under_the_clear_sky() {
        let mut w = Weather::default();
        w.clouds.0 = "-1".into();
        assert!((DryingAir::of(&w, 90.0).sun - 1.0).abs() < 1e-6);
        assert_eq!(DryingAir::of(&w, -10.0).sun, 0.0);
        w.cloud_cover = Some(1.0);
        assert_eq!(DryingAir::of(&w, 60.0).sun, 0.0);
    }
}

#[cfg(test)]
mod strength_tests {
    use super::*;

    #[test]
    fn the_strength_reads_whatever_falls() {
        let w = |precip: Vec<f32>| Weather {
            precip,
            ..Weather::default()
        };
        // #CAVOK's "0 / 32": nothing falls, yet the scripts read 32 / 255
        let cavok = w(vec![0.0, 32.0]);
        assert_eq!(precip_of(&cavok), (0, 0.0));
        assert_eq!(precip_strength(&cavok), 32.0 / 255.0);
        assert_eq!(precip_strength(&w(vec![1.0, 255.0])), 1.0);
        assert_eq!(precip_strength(&w(vec![2.0])), 0.0);
        assert_eq!(precip_strength(&w(vec![])), 0.0);
    }
}

/// The road under the wheels as the scripts and the sound configurations read it
/// (`StreetCond`): 0 dry, 1 wet, 2 covered in snow. A snowfall (or a weather with
/// `[snowOnRoad]`) puts it into the upper half, everything else follows the water film.
pub fn street_condition(w: &Weather, wetness: f32) -> f32 {
    let wet = wetness.clamp(0.0, 1.0);
    if snow_on_road(w) { 1.0 + wet } else { wet }
}

/// Whether the road is under snow: a snowfall, or a weather with `[snowOnRoad]` - the upper
/// half of [`street_condition`], which `StreetCond` alone cannot tell at exactly 1.
pub fn snow_on_road(w: &Weather) -> bool {
    w.snow_lies
        .unwrap_or_else(|| w.snow_on_road || precip_of(w).0 == 2)
}

/// How wet the roads are when a session starts: what this weather has already left on them
/// (`[groundwet]`, 0 … 255), and at least what the rain falling now would soak them to.
pub fn initial_wetness(w: &Weather) -> f32 {
    let rate = precip_of(w).1;
    let falling = if rate > 0.0 {
        (0.4 + rate).min(1.0)
    } else {
        0.0
    };
    (w.ground_wet[0] / 255.0).clamp(0.0, 1.0).max(falling)
}

/// A vehicle's velocity (m/s, world) from its heading and speed: the airstream its glass
/// meets (`Lighting::glass_wind`).
pub fn vehicle_velocity(v: &omsi_sim::VehicleInstance) -> glam::Vec3 {
    let h = v.heading.to_radians();
    glam::Vec3::new(h.sin() as f32, h.cos() as f32, 0.0) * v.physics.speed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_types_are_read_as_omsi_reads_them() {
        let cfg = "\tHier werden alle Wolkentypen definiert:\n\n\t[cloudtype]\n\tname\n\ttexture\n\n[cloudtype]\nCumulus 2\nCumulus_2.tga\n2000\nsct\n\n[cloudtype]\nOvercast 1\nOVC_1.bmp\n1000\novc\n";
        assert_eq!(
            cloud_type_in(cfg, "cumulus 2"),
            Some(CloudType {
                texture: "Cumulus_2.tga".into(),
                size: 2000.0,
                overcast: false
            })
        );
        assert_eq!(
            cloud_type_in(cfg, "Overcast 1"),
            Some(CloudType {
                texture: "OVC_1.bmp".into(),
                size: 1000.0,
                overcast: true
            })
        );
        assert_eq!(cloud_type_in(cfg, "Cumulus 9"), None);
    }

    #[test]
    fn the_daylight_sees_the_weathers_clouds_not_the_drawn_ones() {
        let mut w = Weather {
            fog: (8000.0, 0.9),
            clouds: ("Overcast 1".into(), 300.0),
            precip: vec![1.0, 120.0, 0.0, 0.0, 0.0],
            ..Default::default()
        };
        let s = sky_weather(&w, Some(true));
        assert_eq!(s.clouds, Some(true));
        assert_eq!((s.visibility, s.fog_density), (8000.0, 0.9));
        assert_eq!((s.precip_kind, s.precip_strength), (1, 120.0));
        // no clouds named, or a clouds.cfg without the type: a clear sky
        assert_eq!(sky_weather(&w, None).clouds, None);
        w.clouds.0 = "-1".into();
        assert_eq!(sky_weather(&w, Some(false)).clouds, None);
        // openOMSI's fair-weather cumulus in a sky without a weather are only drawn
        w.clouds.0 = "Cumulus 1".into();
        w.decorative_clouds = true;
        assert_eq!(sky_weather(&w, Some(false)).clouds, None);
        assert_eq!(daylight_weather(&w).clouds, None);
        // and a sky without clouds needs no clouds.cfg
        assert_eq!(overcast("-1"), None);
        assert_eq!(overcast(""), None);
    }

    fn windy(dir: f32, speed: f32) -> Weather {
        Weather {
            wind: (dir, speed),
            ..Weather::default()
        }
    }

    #[test]
    fn the_wind_blows_from_its_direction_turned_as_omsi_does() {
        // from the north: the air moves south
        let v = wind_vector(&windy(0.0, 4.0));
        assert!(v.abs_diff_eq(glam::Vec3::new(0.0, -4.0, 0.0), 1e-5), "{v}");
        // 100 is a right angle to Omsi.exe (pi/200): from the east, the air moves west
        let v = wind_vector(&windy(100.0, 2.0));
        assert!(v.abs_diff_eq(glam::Vec3::new(-2.0, 0.0, 0.0), 1e-5), "{v}");
        // 90 comes from 81 deg: the air moves a little south of west
        let v = wind_vector(&windy(90.0, 1.0));
        let a = 90.0f32 * std::f32::consts::PI / 200.0;
        assert!(
            v.abs_diff_eq(glam::Vec3::new(-a.sin(), -a.cos(), 0.0), 1e-6),
            "{v}"
        );
        assert!(v.y < 0.0);
        // a calm moves nothing, and the vector is level
        assert_eq!(wind_vector(&windy(123.0, 0.0)), glam::Vec3::ZERO);
        assert_eq!(wind_vector(&windy(57.0, 9.0)).z, 0.0);
    }

    #[test]
    fn both_skies_drift_along_omsis_angle() {
        // 100 taken as pi/2: the drift grows east only, 50 m in 10 s at 5 m/s
        let d = cloud_drift_at(&windy(100.0, 5.0), 10.0);
        assert!(
            (d[0] - 50.0 / 2500.0).abs() < 1e-9 && d[1].abs() < 1e-9,
            "{d:?}"
        );
        assert!((d[2] - 50.0).abs() < 1e-6 && d[3].abs() < 1e-6, "{d:?}");
        // the drift runs against the air: the sky samples at the place plus the drift
        let v = wind_vector(&windy(100.0, 5.0));
        assert!(v.x < 0.0 && d[0] > 0.0);
    }

    #[test]
    fn the_clouds_move_evenly_in_every_wind() {
        // (the renderer takes the drift as f32: each frame's step must survive that)
        for dir in [30.0, 130.0, 230.0, 330.0] {
            let w = windy(dir, 8.0);
            let mut d = cloud_drift_at(&w, 60.0);
            for _ in 0..200 {
                let before = d;
                cloud_drift_step(&mut d, &w, 1.0 / 60.0);
                for i in 0..2 {
                    let exact = (d[i] - before[i]) * 2500.0;
                    let drawn = (d[i] as f32 - before[i] as f32) as f64 * 2500.0;
                    assert!(
                        (drawn - exact).abs() < 0.01,
                        "{dir}: {drawn} m, not {exact}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_drying_roads_last_dampness_fades_out() {
        assert_eq!(drawn_wetness(0.0), 0.0);
        assert_eq!(drawn_wetness(0.02), 0.0);
        assert!((drawn_wetness(0.03) - 0.02).abs() < 1e-6);
        assert!((drawn_wetness(0.04) - 0.04).abs() < 1e-6);
        assert_eq!(drawn_wetness(0.5), 0.5);
    }

    #[test]
    fn thin_snow_shows_water_only_as_it_thaws() {
        let w = |temp: f32, kind: f32, rate: f32| Weather {
            temp: (temp, 4.0),
            precip: vec![kind, rate * 255.0],
            ..Default::default()
        };
        let snowing = w(1.0, 2.0, 0.4);
        assert_eq!(wet_beside_snow(&snowing, 0.5), 0.0);
        assert_eq!(wet_beside_snow(&w(-2.0, 0.0, 0.0), 0.5), 0.0);
        let thaw = w(2.0, 0.0, 0.0);
        assert_eq!(wet_beside_snow(&thaw, 0.5), 1.0);
        assert_eq!(wet_beside_snow(&w(2.0, 1.0, 0.4), 0.5), 1.0);
        assert_eq!(wet_beside_snow(&snowing, 0.0), 1.0);
        assert!((wet_beside_snow(&snowing, 0.05) - 0.5).abs() < 1e-6);
        assert_eq!(wet_beside_snow(&snowing, 0.1), 0.0);
        assert_eq!(wet_beside_snow(&snowing, 1.0), 1.0);
    }
}
