//! Precipitation: the rain falling round the camera - what it is (how hard, how big its
//! drops) and how the eye moves through it; the renderer works every drop out on the GPU
//! (rain.wgsl) - and the picture the film on the glass wears in a snow weather.

use glam::{DVec3, Vec3};
use omsi_render::{Rainfall, Scene};

/// The rain rate (mm/h) of OMSI's precipitation strength (0..1 of its 255): a drizzle at
/// the bottom, a cloudburst (60 mm/h) at the top.
pub fn rain_rate_mm_h(rate: f32) -> f32 {
    0.3 + 60.0 * rate.clamp(0.0, 1.0).powi(2)
}

/// The median drop diameter (mm) of rain falling at `r` mm/h: Marshall and Palmer's drop
/// sizes (1948), `N(D) = 8000 e^(-ΛD)` with `Λ = 4.1 R^-0.21` per mm, whose median volume
/// diameter is 3.67 / Λ.
pub fn median_drop_mm(r: f32) -> f32 {
    3.67 / (4.1 * r.max(0.01).powf(-0.21))
}

/// The speed (m/s) a raindrop of `d` mm falls at in still air at sea level (Atlas, Srivastava
/// and Sekhon 1973): a drizzle drifts down at 2-4 m/s, the big drops of a cloudburst at 7-8.
/// (rain.wgsl gives every drop its own.)
pub fn terminal_speed(d: f32) -> f32 {
    (9.65 - 10.3 * (-0.6 * d.max(0.0)).exp()).max(0.5)
}

/// The rain's quality of a `rain_quality` setting (`high`, `medium`, `low`): 2 high, 1
/// medium, 0 low.
pub fn quality_of(q: &str) -> u8 {
    match q {
        "low" => 0,
        "medium" => 1,
        _ => 2,
    }
}

/// The weather's wind (m/s, world): the air the rain, the snow and the glass's water move
/// in - Omsi.exe's own vector, blowing from the direction (see
/// `omsi_weather::conditions::wind_vector`).
pub fn weather_wind(weather: &omsi_content::weather::Weather) -> Vec3 {
    omsi_weather::conditions::wind_vector(weather)
}

/// How much of the ground and of what faces up the snow covers (0..1) after `secs` more of
/// this weather (`kind` and `rate` as `Rain::set` takes them, `temp` °C), from `start`. A
/// heavy snowfall lays a few centimetres an hour - a white cover in a quarter of an hour, a
/// light one in an hour or two; flakes landing above +2 °C melt where they land. Without
/// snow falling it lies on below zero, thaws in the warmth (half an hour at +5 °C) and
/// faster in the rain.
pub fn snow_cover(kind: i32, rate: f32, temp: f32, secs: f32, start: f32) -> f32 {
    let rate = rate.clamp(0.0, 1.0);
    let change = if kind == 2 && rate > 0.0 && temp < 2.0 {
        (0.05 + rate) / 900.0
    } else {
        -(temp.max(0.0) / 9000.0 + if kind == 1 { rate / 600.0 } else { 0.0 })
    };
    (start + change * secs).clamp(0.0, 1.0)
}

pub struct Rain {
    kind: i32,
    rate: f32,
    quality: u8,
    /// How thick the drops are (mm, their median volume diameter), from the rain's rate.
    drop_mm: f32,
    /// The eye's velocity (m/s), smoothed over a few frames.
    eye: Vec3,
    /// The weather's temperature (°C) and the snow lying from the snowfalls so far (see
    /// [`snow_cover`]; `None` before the first weather).
    temp: f32,
    cover: Option<f32>,
    /// The cover thawed in the ticks since [`Rain::take_melted`] last took it.
    melted: f32,
}

/// The boxes a vehicle keeps the weather out of: its own `[boundingbox]` (else its model's,
/// as a tram's `.ovh` mostly has none) and each coupled part's (an articulated bus's rear
/// section is a part of its own, with its own box: without it, it rained in the rear
/// saloon, #777).
pub fn vehicle_boxes(v: &omsi_sim::VehicleInstance) -> Vec<(DVec3, f64, [f32; 6])> {
    let front = v.ty.body_box().map(|bb| (v.position, v.heading, bb));
    let parts = v.trailers.iter().filter_map(|t| {
        // a part coupled the other way round stands turned about its own origin
        let heading = if t.reversed {
            t.heading + 180.0
        } else {
            t.heading
        };
        t.ty.body_box().map(|bb| (t.position, heading, bb))
    });
    front.into_iter().chain(parts).collect()
}

impl Rain {
    pub fn new() -> Rain {
        Rain {
            kind: 0,
            rate: 0.0,
            quality: 2,
            drop_mm: 2.0,
            eye: Vec3::ZERO,
            temp: 10.0,
            cover: None,
            melted: 0.0,
        }
    }

    /// `kind`: 0 none, 1 rain, 2 snow; `rate` 0..1; `quality` the rain's (see [`quality_of`]).
    pub fn set(&mut self, kind: i32, rate: f32, quality: u8) {
        self.kind = kind;
        self.rate = rate.clamp(0.0, 1.0);
        self.quality = quality;
        // the drops of this rain: small and slow in a drizzle, big and fast in a downpour
        // (they all looked the same whatever the rain, #1412)
        self.drop_mm = median_drop_mm(rain_rate_mm_h(self.rate));
    }

    /// The weather's temperature (°C), for the snow lying.
    pub fn set_temperature(&mut self, temp: f32) {
        self.temp = temp;
    }

    /// How much of what faces up the snow covers now (0..1, see [`snow_cover`]).
    pub fn snow_cover(&self) -> f32 {
        self.cover.unwrap_or(0.0)
    }

    /// The snow cover (0..1) that thawed since the last call, as [`Rain::tick`] advanced it:
    /// its water goes on the road (`omsi_weather::conditions::road_wetness`).
    pub fn take_melted(&mut self) -> f32 {
        std::mem::take(&mut self.melted)
    }

    /// Hand the renderer this frame's rain (`Scene::rainfall`; snow is drawn by the renderer
    /// from the weather: render snow.wgsl, `Lighting::snowfall`). `carried`: the velocity of
    /// the vehicle the camera rides with (m/s; zero for a free camera or on foot). The
    /// streaks slant with that alone - not with the camera's own way round the bus or a turn
    /// of the head: taken from the camera's motion, the whole rain swung and stretched with
    /// every move of the mouse, which nothing else in the picture does.
    pub fn tick(&mut self, dt: f32, carried: Vec3, wind: Vec3, scene: &mut Scene) {
        if dt > 0.0 {
            self.eye += (carried - self.eye) * (dt / 0.1).min(1.0);
        }
        let start = self.cover.unwrap_or(0.0);
        let cover = snow_cover(self.kind, self.rate, self.temp, dt, start);
        self.melted += (start - cover).max(0.0);
        self.cover = Some(cover);
        let raining = self.kind == 1 && self.rate > 0.0;
        scene.rainfall = Rainfall {
            rate: if raining { self.rate } else { 0.0 },
            drop_mm: self.drop_mm,
            eye_velocity: self.eye,
            wind,
            quality: self.quality,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The renderer is handed the eye's way through the rain (the streaks are the drops' way
    /// against it), no rain in a dry or a snow weather, and no speed of a jump of the camera.
    #[test]
    fn the_rainfall_follows_the_eye_and_the_weather() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let renderer = pollster::block_on(omsi_render::Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            omsi_render::RenderOptions {
                msaa: 1,
                shadow_size: 1024,
                ..Default::default()
            },
        ))
        .expect("noop renderer");
        let mut scene = renderer.new_scene();
        let mut rain = Rain::new();
        rain.set(1, 1.0, 2);
        for _ in 0..60 {
            rain.tick(0.05, Vec3::X * 10.0, Vec3::X * 3.0, &mut scene);
        }
        let r = scene.rainfall;
        assert_eq!(r.rate, 1.0);
        assert!(
            (r.eye_velocity - Vec3::X * 10.0).length() < 0.1,
            "{:?}",
            r.eye_velocity
        );
        assert_eq!(r.wind, Vec3::X * 3.0);
        rain.set(2, 1.0, 2);
        rain.tick(0.05, Vec3::ZERO, Vec3::ZERO, &mut scene);
        assert_eq!(scene.rainfall.rate, 0.0);
        rain.set(0, 1.0, 2);
        rain.tick(0.05, Vec3::ZERO, Vec3::ZERO, &mut scene);
        assert_eq!(scene.rainfall.rate, 0.0);
        // the thaw the road gets is the cover the ticks took away, once: snow falling adds
        // none, and what is taken is gone
        rain.set(2, 1.0, 2);
        rain.set_temperature(-3.0);
        rain.tick(1200.0, Vec3::ZERO, Vec3::ZERO, &mut scene);
        assert_eq!(rain.take_melted(), 0.0);
        let before = rain.snow_cover();
        rain.set(0, 0.0, 2);
        rain.set_temperature(5.0);
        for _ in 0..10 {
            rain.tick(30.0, Vec3::ZERO, Vec3::ZERO, &mut scene);
        }
        let melted = rain.take_melted();
        assert!(
            melted > 0.0 && (melted - (before - rain.snow_cover())).abs() < 1e-5,
            "{melted}"
        );
        assert_eq!(rain.take_melted(), 0.0);
    }

    /// A drizzle falls slower and in smaller drops than a downpour (#1412), as measured.
    #[test]
    fn a_downpour_falls_faster_in_bigger_drops_than_a_drizzle() {
        let drizzle = median_drop_mm(rain_rate_mm_h(0.05));
        let downpour = median_drop_mm(rain_rate_mm_h(1.0));
        assert!(drizzle > 0.5 && drizzle < 1.0, "{drizzle}");
        assert!(downpour > 2.0 && downpour < 2.5, "{downpour}");
        assert!(terminal_speed(drizzle) > 2.0 && terminal_speed(drizzle) < 4.5);
        assert!(terminal_speed(downpour) > 6.5 && terminal_speed(downpour) < 8.0);
        let mut rain = Rain::new();
        rain.set(1, 0.05, 2);
        let small = rain.drop_mm;
        rain.set(1, 1.0, 2);
        assert!(rain.drop_mm > small + 1.0);
    }

    /// Snow lies on in the cold, builds up in a snowfall (faster in a heavy one), melts as
    /// it lands in the warmth and thaws without a snowfall above zero.
    #[test]
    fn the_snow_cover_builds_up_and_thaws() {
        let heavy = snow_cover(2, 1.0, -3.0, 600.0, 0.0);
        let light = snow_cover(2, 0.1, -3.0, 600.0, 0.0);
        assert!(
            heavy > 0.6 && heavy < 0.8 && light < heavy / 3.0,
            "{heavy} {light}"
        );
        assert_eq!(snow_cover(2, 1.0, -3.0, 2000.0, 0.0), 1.0);
        assert_eq!(snow_cover(2, 1.0, 5.0, 600.0, 0.0), 0.0);
        assert_eq!(snow_cover(0, 0.0, -5.0, 3600.0, 0.8), 0.8);
        let thaw = snow_cover(0, 0.0, 5.0, 900.0, 1.0);
        assert!(thaw > 0.4 && thaw < 0.6, "{thaw}");
        assert!(snow_cover(1, 0.5, 5.0, 900.0, 1.0) < thaw);
    }
}
