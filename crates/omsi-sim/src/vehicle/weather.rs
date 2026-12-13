//! What the weather does to the vehicle: the cabin air's humidity and the road's grip.

/// The relative humidity (a fraction, 1 = saturated) of air at `t` °C holding `abs_hum` g/m³,
/// as OMSI computes `Cabinair_relHum` (the original, Magnus over water with 7.5/237.3,
/// over ice with 7.6/240.7 below 0 °C). It was written as a percentage: 100 times what the
/// scripts and the passengers (a humid saloon at over 0.9) expect.
pub fn relative_humidity(t: f32, abs_hum: f32) -> f32 {
    let (a, b) = if t >= 0.0 { (7.5, 237.3) } else { (7.6, 240.7) };
    let sat = 1323.480_3 * 10f32.powf(a * t / (b + t)) / (273.15 + t);
    if sat > 0.0 && sat.is_finite() {
        (abs_hum / sat).max(0.0)
    } else {
        0.0
    }
}

/// The tyres' friction coefficient on the road under them: `street_cond` as the weather sets
/// it (0 dry … 1 wet; 1 … 2 under snow, the water on it above 1) and the air temperature
/// (°C), below which a wet road freezes (the stock "Ueberfrierende Naesse" weather). Dry
/// asphalt 0.85, wet 0.6, snow 0.3, black ice 0.12 - textbook values for truck tyres, not
/// OMSI's: OMSI hands only `StreetCond` to the scripts and its own friction constants are
/// not documented (see docs/PHYSICS_MODES.md). That OMSI 2 does lose grip on a frozen road
/// is what its community tests ASR on (the NL202 in "Ueberfrierende Naesse").
///
/// A road under snow is told by `StreetCond` above 1 here; [`road_grip_for`] takes the
/// snow cover as the host knows it, which `StreetCond` cannot tell at exactly 1.
pub fn road_grip(street_cond: f32, temperature: f32) -> f32 {
    road_grip_for(street_cond, temperature, street_cond > 1.0)
}

/// [`road_grip`] with the snow cover said outright (`VehicleHost::snow_on_road`). A road
/// under snow with no water on it reads `StreetCond` 1.0 - as a soaked one does - and was
/// taken for a wet film, which below -2.5 °C froze to black ice: every road of a snowy
/// winter map held 0.12, a quarter of what the same snow held with a little water on it
/// (0.51 at 1.3). Snow is snow: its grip runs from where the wet road's ends (0.6 at 1)
/// to the snow's (0.3 at 2), as above 1 it always did.
pub fn road_grip_for(street_cond: f32, temperature: f32, snow_on_road: bool) -> f32 {
    const DRY: f32 = 0.85;
    const WET: f32 = 0.6;
    const SNOW: f32 = 0.3;
    const ICE: f32 = 0.12;
    let c = street_cond.clamp(0.0, 2.0);
    if snow_on_road || c > 1.0 {
        return WET + (SNOW - WET) * (c - 1.0).max(0.0);
    }
    let wet = DRY + (WET - DRY) * c;
    // a wet road at or below freezing turns to ice as the film freezes; a damp one is
    // black ice all over (the stock "Ueberfrierende Naesse": -6 degC, groundwet 0.31)
    if temperature <= 0.0 && c > 0.05 {
        let frozen = ((0.5 - temperature) / 3.0).clamp(0.0, 1.0) * (c / 0.25).min(1.0);
        wet + (ICE - wet) * frozen
    } else {
        wet
    }
}

/// What OMSI's tyre friction reads of the weather (its weather object, `[groundwet]` of the
/// `.owt` in that order): the air temperature (°C), whether rain falls (the precipitation
/// kind is 1, however hard), `Bodenfeuchte` - how damp the ground is, 0 … 255, the road's
/// wetness here - and `Bodennaesse`, the water standing in the puddles, 0 … 255. Plus the
/// snow on the road: OMSI then drives on each texture's winter one (`[surface]` 6 as a rule).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GroundWeather {
    pub temperature: f32,
    pub raining: bool,
    pub ground_moisture: f32,
    pub standing_water: f32,
    pub snow_on_road: bool,
}

impl GroundWeather {
    /// The vehicle's weather as the host has it (`street_cond` holds the road's wetness, 1
    /// higher under snow).
    pub fn of(host: &crate::VehicleHost) -> Self {
        let wet = if host.snow_on_road {
            host.street_cond - 1.0
        } else {
            host.street_cond
        };
        GroundWeather {
            temperature: host.temperature,
            raining: host.precip_type as i32 == 1,
            ground_moisture: wet.clamp(0.0, 1.0) * 255.0,
            standing_water: host.standing_water.clamp(0.0, 255.0),
            snow_on_road: host.snow_on_road,
        }
    }
}

/// The surface byte's flag for a texture with `[moisture]` (or `[puddles]`): it gets wet.
pub const SURFACE_MOISTURE: u8 = 0x20;
/// The surface byte's flag for a texture with `[puddles]`: water stands on it.
pub const SURFACE_PUDDLES: u8 = 0x40;
/// The puddle depth OMSI passes where no puddle is measured under the tyre.
pub const NO_PUDDLE: f32 = -3.0;

/// The friction coefficient of a tyre, replicating OMSI 2's for each wheel every frame (one
/// μ for rolling and sliding). `surface` is the surface byte under the tyre: the texture's `[surface]`
/// (`Axle_SurfaceID_`, the low five bits), plus [`SURFACE_MOISTURE`] and
/// [`SURFACE_PUDDLES`] as the texture's `.cfg` asks; `puddle` the depth of the puddle the
/// tyre stands in (m, or [`NO_PUDDLE`]).
///
/// A road gets wet only where its texture says so (`[moisture]`): then the ground's
/// moisture over 79 is its wetness, and past 0.1 asphalt holds 0.73 and cobbles 0.4.
/// Wet below -5 °C, or wet in rain below 0 °C, and it freezes (0.15 … 0.2 as it gets colder,
/// on asphalt, concrete or cobbles). Standing water (`[puddles]`, `Bodennaesse` over 255 past
/// 0.2) gives 0.65. Dry: asphalt 0.78, concrete 0.85, cobbles 0.7, gravel 0.65, anything
/// else (dirt, grass) 0.5. Snow (6 and 7) 0.3 at -5 °C to 0.2 at 5, 8 the other way round;
/// in rain 0.15.
pub fn omsi_tyre_mu(surface: u8, puddle: f32, w: &GroundWeather) -> f32 {
    let s = if w.snow_on_road { 6 } else { surface };
    let t = s & 0x1f;
    // (a line through (x0, y0) and (x1, y1), as OMSI interpolates)
    let lerp = |x: f32, x0: f32, x1: f32, y0: f32, y1: f32| y1 + (x - x1) * (y1 - y0) / (x1 - x0);
    let wet = if s & SURFACE_MOISTURE != 0 && (puddle < -2.5 || puddle > -1.5) {
        w.ground_moisture / 79.0
    } else {
        0.0
    };
    let cover = if s & SURFACE_PUDDLES != 0 && puddle < -2.5 {
        w.standing_water / 255.0
    } else if s & SURFACE_PUDDLES != 0 && puddle >= 0.0 {
        (puddle * 100.0).min(1.0)
    } else {
        0.0
    };
    let temp = w.temperature;
    let frozen = wet > 0.1 && ((w.raining && temp < 0.0) || temp < -5.0);
    if t == 6 || t == 7 {
        if w.raining {
            0.15
        } else {
            lerp(temp.clamp(-5.0, 5.0), -5.0, 5.0, 0.3, 0.2)
        }
    } else if t == 8 {
        if w.raining {
            0.15
        } else {
            lerp(temp.clamp(-5.0, 5.0), -5.0, 5.0, 0.2, 0.26)
        }
    } else if t == 9 || (frozen && (t <= 2 || t >= 15)) {
        let x = temp.clamp(-10.0, 0.0);
        if puddle >= 0.0 {
            lerp(x, -10.0, 0.0, 0.125, 0.05)
        } else {
            lerp(x, -10.0, 0.0, 0.2, 0.15)
        }
    } else if wet > 0.1 && (t == 2 || t == 15) {
        0.4
    } else if t == 10 || (cover > 0.2 && (t < 2 || t == 16)) {
        0.65
    } else if wet > 0.1 && (t < 2 || t == 16) {
        0.73
    } else if t == 2 || t == 15 {
        0.7
    } else if t == 1 || t == 16 {
        0.85
    } else if t == 0 {
        0.78
    } else if t == 5 {
        0.65
    } else {
        0.5
    }
}

/// The body's own grip in OMSI's model: what OMSI works out for it with the surface byte
/// 0x30 and no puddle - a damp-able concrete, 0.85 dry, 0.73 wet, ice frozen -
/// and what the coupled parts and trailers roll on here. Under snow, the snow's.
pub fn omsi_body_mu(w: &GroundWeather) -> f32 {
    omsi_tyre_mu(0x10 | SURFACE_MOISTURE, NO_PUDDLE, w)
}

/// How fast the rain or snow wets a road vehicle's windscreen (its `precipRate` per second)
/// while something falls, as Omsi.exe works it out every frame (0x7d22d8): the fall's
/// velocity against the vehicle's, onto a pane facing up and a tenth forward, times 0.2 and
/// the strength squared. The fall (`precipVec`, 0x755724) comes down at 2 + 3 x strength m/s
/// in rain (`kind` 1) and 1.11 m/s otherwise, carried by `wind`; the pane is
/// (0, 0.985, 0.174) in the original's model frame (x right, y up, z forward; set in
/// `TRoadVehicle.LoadFromFile`, 0x7cb6c8) turned by the body's `rotation` (model ->
/// world, x east y north z up). `strength` is 0..1 (of 255), `velocity` the body's (m/s,
/// world). Rain from behind a fast bus leaves it dry: never below 0.
pub fn glass_wetting(
    kind: i32,
    strength: f32,
    wind: glam::Vec3,
    velocity: glam::Vec3,
    rotation: glam::Mat4,
) -> f32 {
    let fall = if kind == 1 {
        2.0 + 3.0 * strength
    } else {
        10.0 / 9.0
    };
    let precip = wind - glam::Vec3::Z * fall;
    let pane = rotation
        .transform_vector3(glam::Vec3::new(0.0, 0.174, 0.985))
        .normalize();
    let hitting = (-(precip - velocity).dot(pane)).max(0.0);
    0.2 * hitting * strength * strength
}

#[cfg(test)]
mod glass_tests {
    use super::glass_wetting;
    use glam::{Mat4, Vec3};

    #[test]
    fn rain_wets_the_glass_as_omsi_works_it_out() {
        let n = Vec3::new(0.0, 0.174, 0.985).normalize();
        // a standing bus in full rain, no wind: 5 m/s down onto the pane
        let r = glass_wetting(1, 1.0, Vec3::ZERO, Vec3::ZERO, Mat4::IDENTITY);
        assert!((r - 0.2 * 5.0 * n.z).abs() < 1e-5, "{r}");
        // half the strength: 3.5 m/s, a quarter of the factor
        let r = glass_wetting(1, 0.5, Vec3::ZERO, Vec3::ZERO, Mat4::IDENTITY);
        assert!((r - 0.2 * 0.25 * 3.5 * n.z).abs() < 1e-5, "{r}");
        // snow falls at 1.11 m/s whatever its strength
        let r = glass_wetting(2, 1.0, Vec3::ZERO, Vec3::ZERO, Mat4::IDENTITY);
        assert!((r - 0.2 * (10.0 / 9.0) * n.z).abs() < 1e-5, "{r}");
        // driving forward (+y) meets more of it, backing away less
        let ahead = glass_wetting(1, 1.0, Vec3::ZERO, Vec3::Y * 10.0, Mat4::IDENTITY);
        let back = glass_wetting(1, 1.0, Vec3::ZERO, -Vec3::Y * 10.0, Mat4::IDENTITY);
        assert!(
            (ahead - 0.2 * (10.0 * n.y + 5.0 * n.z)).abs() < 1e-4,
            "{ahead}"
        );
        assert!(back < 1.0 && back < ahead);
        // a tailwind as fast as the bus is the same as standing in still air
        let still = glass_wetting(1, 1.0, Vec3::ZERO, Vec3::ZERO, Mat4::IDENTITY);
        let carried = glass_wetting(1, 1.0, Vec3::Y * 8.0, Vec3::Y * 8.0, Mat4::IDENTITY);
        assert!((still - carried).abs() < 1e-5);
        // the pane turns with the body: heading east, the forward tilt faces east
        let east = Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2);
        let r = glass_wetting(1, 1.0, Vec3::ZERO, Vec3::X * 10.0, east);
        assert!((r - ahead).abs() < 1e-4, "{r} {ahead}");
        // reversing fast out of light snow: nothing reaches it, and no drying either
        assert_eq!(
            glass_wetting(2, 0.2, Vec3::ZERO, -Vec3::Y * 30.0, Mat4::IDENTITY),
            0.0
        );
    }
}

#[cfg(test)]
mod grip_tests {
    use super::road_grip;

    #[test]
    fn wet_snowy_and_frozen_roads_hold_less() {
        assert_eq!(road_grip(0.0, 15.0), 0.85);
        assert!((road_grip(1.0, 15.0) - 0.6).abs() < 1e-6);
        assert!((road_grip(2.0, -5.0) - 0.3).abs() < 1e-6);
        assert!(road_grip(1.0, -3.0) < 0.2, "black ice");
        assert_eq!(road_grip(0.0, -10.0), 0.85, "a dry road does not freeze");
    }

    /// A snowy road with no water on it reads `StreetCond` 1.0, as a soaked one does. It
    /// held 0.12 below -2.5 degC (taken for a frozen film) - less than the same snow with
    /// some water on it - so that a winter map with `[snowOnRoad]` was black ice all over.
    #[test]
    fn snow_without_water_is_snow_not_black_ice() {
        use super::road_grip_for;
        for t in [-15.0, -5.0, -2.5, 0.0, 3.0] {
            let dry_snow = road_grip_for(1.0, t, true);
            assert!((dry_snow - 0.6).abs() < 1e-6, "{t} degC: {dry_snow}");
            // and no snow is less slippery than snow with more water on it
            assert!(dry_snow >= road_grip_for(1.3, t, true), "{t} degC");
            // continuous with the snow above 1, as it always was
            assert!((road_grip_for(1.0001, t, true) - dry_snow).abs() < 1e-3);
        }
        // a soaked road with no snow still freezes to black ice
        assert!(road_grip_for(1.0, -5.0, false) < 0.13);
        assert_eq!(road_grip(1.0, -5.0), road_grip_for(1.0, -5.0, false));
        // above 1 the old reading is unchanged
        for c in [1.2, 1.5, 2.0] {
            assert_eq!(road_grip(c, -5.0), road_grip_for(c, -5.0, true));
        }
    }
}

#[cfg(test)]
mod omsi_grip_tests {
    use super::*;

    fn weather(temperature: f32, raining: bool, moisture: f32, water: f32) -> GroundWeather {
        GroundWeather {
            temperature,
            raining,
            ground_moisture: moisture,
            standing_water: water,
            snow_on_road: false,
        }
    }
    const WET: u8 = SURFACE_MOISTURE;
    const POOLS: u8 = SURFACE_MOISTURE | SURFACE_PUDDLES;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    /// Dry, every surface holds its own grip, whatever the texture says of water.
    #[test]
    fn a_dry_road_holds_each_surface_s_own_grip() {
        let dry = weather(15.0, false, 0.0, 0.0);
        let mu = |s| omsi_tyre_mu(s, NO_PUDDLE, &dry);
        assert_eq!(
            [0, 1, 2, 3, 4, 5].map(mu),
            [0.78, 0.85, 0.7, 0.5, 0.5, 0.65]
        );
        assert_eq!([15, 16, 20].map(mu), [0.7, 0.85, 0.5]);
        assert_eq!(mu(POOLS), 0.78, "no water standing in the puddles");
        assert_eq!(mu(10), 0.65, "surface 10: always so");
    }

    /// The ground's moisture wets only a texture with `[moisture]`, and past 0.1 of 79.
    #[test]
    fn rain_wets_only_the_textures_that_get_wet() {
        let soaked = weather(15.0, true, 255.0, 0.0);
        let mu = |s| omsi_tyre_mu(s, NO_PUDDLE, &soaked);
        assert_eq!(mu(0), 0.78, "no [moisture]: dry in the rain");
        assert_eq!(mu(WET), 0.73);
        assert_eq!(mu(WET | 1), 0.73);
        assert_eq!(mu(WET | 2), 0.4, "wet cobbles");
        assert_eq!(mu(WET | 5), 0.65, "gravel does not get slippery");
        let damp = |m: f32| omsi_tyre_mu(WET, NO_PUDDLE, &weather(15.0, false, m, 0.0));
        assert_eq!((damp(7.8), damp(8.0)), (0.78, 0.73));
    }

    /// Water standing on a `[puddles]` texture: 0.65 past a fifth of 255, or a puddle the
    /// tyre stands in deeper than 2 mm.
    #[test]
    fn standing_water_takes_the_grip_of_puddles() {
        let mu = |water, puddle| omsi_tyre_mu(POOLS, puddle, &weather(15.0, false, 0.0, water));
        assert_eq!((mu(51.0, NO_PUDDLE), mu(52.0, NO_PUDDLE)), (0.78, 0.65));
        assert_eq!((mu(0.0, 0.001), mu(0.0, 0.003)), (0.78, 0.65));
        assert_eq!(
            omsi_tyre_mu(
                SURFACE_PUDDLES | 2,
                NO_PUDDLE,
                &weather(15.0, false, 0.0, 255.0)
            ),
            0.7,
            "cobbles hold their own"
        );
    }

    /// A wet road freezes below -5 °C, or in rain below 0: 0.2 at -10 °C, 0.15 at 0.
    #[test]
    fn a_wet_road_freezes_to_ice() {
        let mu = |t, rain| omsi_tyre_mu(WET, NO_PUDDLE, &weather(t, rain, 255.0, 0.0));
        assert_eq!(mu(-4.0, false), 0.73, "not yet");
        assert!(near(mu(-6.0, false), 0.18));
        assert!(near(mu(-1.0, true), 0.155));
        assert!(near(mu(-20.0, false), 0.2));
        assert_eq!(mu(1.0, true), 0.73);
        assert!(near(
            omsi_tyre_mu(WET | 15, NO_PUDDLE, &weather(-8.0, false, 255.0, 0.0)),
            0.19
        ));
        assert_eq!(
            omsi_tyre_mu(WET | 5, NO_PUDDLE, &weather(-8.0, false, 255.0, 0.0)),
            0.65,
            "gravel does not freeze over"
        );
        // surface 9 is ice in any weather; in a puddle, frozen through, less
        let warm = weather(20.0, false, 0.0, 0.0);
        assert!(near(omsi_tyre_mu(9, NO_PUDDLE, &warm), 0.15));
        assert!(near(
            omsi_tyre_mu(9, 0.01, &weather(-10.0, false, 0.0, 0.0)),
            0.125
        ));
    }

    /// Snow: grippier the colder it is (0.3 at -5 °C, 0.2 at 5), 0.15 in rain; under the
    /// weather's snow every texture is the snow.
    #[test]
    fn snow_grips_by_the_temperature() {
        let mu = |s, t, rain| omsi_tyre_mu(s, NO_PUDDLE, &weather(t, rain, 0.0, 0.0));
        assert!(near(mu(6, -5.0, false), 0.3));
        assert!(near(mu(7, 0.0, false), 0.25));
        assert!(near(mu(6, 20.0, false), 0.2));
        assert!(near(mu(6, 0.0, true), 0.15));
        assert!(near(mu(8, -5.0, false), 0.2));
        assert!(near(mu(8, 5.0, false), 0.26));
        let mut snowy = weather(-3.0, false, 0.0, 0.0);
        snowy.snow_on_road = true;
        assert!(near(omsi_tyre_mu(1, NO_PUDDLE, &snowy), 0.28));
        assert!(near(omsi_body_mu(&snowy), 0.28));
    }

    /// The body's own grip: OMSI's surface byte 0x30, a concrete that gets wet.
    #[test]
    fn the_body_grips_as_wet_able_concrete() {
        assert_eq!(omsi_body_mu(&weather(15.0, false, 0.0, 0.0)), 0.85);
        assert_eq!(omsi_body_mu(&weather(15.0, true, 255.0, 255.0)), 0.73);
        assert!(near(omsi_body_mu(&weather(-10.0, false, 255.0, 0.0)), 0.2));
    }

    /// The host's wetness is the ground's moisture, the snow's water above 1 included.
    #[test]
    fn the_host_s_road_is_omsi_s_ground() {
        let mut host = crate::VehicleHost::default();
        (host.street_cond, host.precip_type, host.temperature) = (0.5, 1.0, 3.0);
        host.standing_water = 115.0;
        let g = GroundWeather::of(&host);
        assert_eq!(g, weather(3.0, true, 127.5, 115.0));
        (host.street_cond, host.snow_on_road, host.precip_type) = (1.2, true, 2.0);
        let g = GroundWeather::of(&host);
        assert!((g.ground_moisture - 51.0).abs() < 1e-3 && g.snow_on_road && !g.raining);
    }
    #[test]
    fn special_surface_flags_keep_their_material_grip() {
        let dry = weather(15.0, false, 0.0, 0.0);
        let ice = omsi_tyre_mu(9, NO_PUDDLE, &dry);
        let pooled = omsi_tyre_mu(10, NO_PUDDLE, &dry);
        for flags in [
            SURFACE_MOISTURE,
            SURFACE_PUDDLES,
            SURFACE_MOISTURE | SURFACE_PUDDLES,
        ] {
            assert_eq!(omsi_tyre_mu(9 | flags, NO_PUDDLE, &dry), ice);
            assert_eq!(omsi_tyre_mu(10 | flags, NO_PUDDLE, &dry), pooled);
        }
    }
}
