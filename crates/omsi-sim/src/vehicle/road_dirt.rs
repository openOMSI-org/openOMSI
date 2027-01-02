//! The road dirt a vehicle gathers as it drives (openOMSI, #1386): what its wheels throw up
//! from a wet road, the film the air behind it lays on its back, the dust of dry roads and
//! the slush and salt of a winter road, each by how far and how fast it drove in what weather,
//! and what the rain washes off again. Every picture (Vanilla, Vanilla+, Enhanced) lays it
//! over the vehicle where each lands (`omsi_render::VehicleDirt`, the `procedural_dirt`
//! setting); OMSI's own `Dirt_Norm` is kept as it was.

static PROCEDURAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the picture draws the road dirt (the `procedural_dirt` setting): then it takes the place of the vehicles' own dirt overlays
/// (`[alphascale] Dirt_Norm`, and `Dirt_Wiped` on a windscreen's wiper field), which are
/// hidden - one of the two shows, never both.
pub fn set_procedural_dirt(on: bool) {
    PROCEDURAL.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn procedural_dirt() -> bool {
    PROCEDURAL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a body of `def` shows the road dirt in place of its own dirt overlays: not one
/// whose file says `[procedural_dirt_off]`, and only while the picture lays it on its vehicle
/// (`drawn`, `VehicleInstance::road_dirt_drawn`) - a vehicle past the picture's limit keeps
/// its own dirt instead of standing there washed clean.
pub fn procedural_for(def: &omsi_vehicle::Vehicle, drawn: bool) -> bool {
    procedural_dirt() && !def.procedural_dirt_off && drawn
}

/// How opaque one of the body's own dirt overlays is: `own` is what its variable asks for
/// (`Dirt_Norm`, or `Dirt_Wiped` on a windscreen's wiper field). Where the road dirt is
/// drawn every overlay goes, the wiper field's too: it showed as a sharp hazy patch beside
/// the road dirt round it (#4425).
pub(super) fn own_overlay(procedural: bool, own: f32) -> f32 {
    if procedural { 0.0 } else { own.clamp(0.0, 1.0) }
}

/// How dirty the parts of a body are (0..1 each), and of what.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RoadDirt {
    /// Wheel spray: behind and above each wheel, the wheel arches and the lower sides.
    pub spray: f32,
    /// Road film: the lower body all round and the back, which the wake behind the vehicle
    /// coats.
    pub film: f32,
    /// Dust: thin, all over, from dry roads and dry ground.
    pub dust: f32,
    /// Directional contamination from nearby traffic spray: front (windshield, bumper,
    /// headlights, mirrors) and each side (panels, windows, doors, mirror).
    pub front: f32,
    pub left: f32,
    pub right: f32,
    /// What the dirt is made of, as shares of what was laid on: slush and road salt (grey,
    /// white where it dries) ...
    pub slush: f32,
    /// ... and mud (dark brown; off the road, wet earth) - the rest is ordinary road grime.
    pub mud: f32,
    /// How wet it is now (0 dry and matt, 1 freshly sprayed and glossy).
    pub wet: f32,
    /// The snow that clings to the sides, the ends and the glass.
    pub snow: f32,
}

/// Contamination rates (per second) transferred from nearby traffic during a step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TrafficDirt {
    pub front: f32,
    pub left: f32,
    pub right: f32,
    pub dust: f32,
    pub slush: f32,
    pub mud: f32,
    pub wetting: f32,
}

impl TrafficDirt {
    pub fn any(&self) -> bool {
        self.front + self.left + self.right + self.dust > 1e-7
    }
}

/// What the vehicle drives through this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct DirtWeather {
    /// Speed (km/h, either way).
    pub kmh: f32,
    /// The road: 0 dry, 1 wet, 2 snow (`StreetCond`).
    pub street: f32,
    /// What falls (0..1) and whether it is snow.
    pub precip: f32,
    pub snow: bool,
    /// The wheels' share off the road (`VehicleHost::offroad`).
    pub offroad: f32,
    /// The air (degC).
    pub temperature: f32,
}

/// Seconds of driving at 50 km/h on a wet road for the spray to cover its zone to 63 %: a
/// wet hour leaves the arches and the lower sides plainly dirty.
const SPRAY_SECS: f32 = 2400.0;
const FILM_SECS: f32 = 4800.0;
/// A dry day's dust: half covered after several hours.
const DUST_SECS: f32 = 30_000.0;
/// Heavy rain washes the exposed dust off in a few minutes, the caked spray far slower.
const WASH_DUST_SECS: f32 = 300.0;
const WASH_SPRAY_SECS: f32 = 5400.0;
/// A wet body dries in ten minutes or so.
const DRY_SECS: f32 = 600.0;
/// A heavy snowfall whitens the sides in a minute; the airstream at 50 km/h takes that off in
/// a quarter of an hour, a thaw in two minutes.
const SNOW_SECS: f32 = 60.0;
const SNOW_BLOW_SECS: f32 = 900.0;
const SNOW_THAW_SECS: f32 = 120.0;

/// What the vehicle drives through, and what the wheels and the air lay on in it (per second,
/// on the scale of `SPRAY_SECS`, `FILM_SECS` and `DUST_SECS`).
struct Sources {
    speed: f32,
    wet_road: f32,
    snowy: f32,
    off: f32,
    dry: f32,
    spray: f32,
    film: f32,
    dust: f32,
}

impl Sources {
    /// For a vehicle that gathers dirt `rate` times as fast as any.
    fn of(w: &DirtWeather, rate: f32) -> Sources {
        let rate = if rate.is_finite() { rate.max(0.0) } else { 1.0 };
        let speed = (w.kmh.abs() / 50.0).clamp(0.0, 2.0);
        let wet_road = w.street.clamp(0.0, 1.0).max(w.precip.clamp(0.0, 1.0) * 0.8);
        let snowy = (w.street - 1.0).clamp(0.0, 1.0);
        let off = w.offroad.clamp(0.0, 1.0);
        let dry = (1.0 - wet_road) * (1.0 - snowy);
        // what the wheels throw up: water and grime off a wet road, slush off a snowy one
        // (the most of all), mud off wet ground
        let spray = speed * (wet_road + 1.5 * snowy + 3.0 * off * wet_road.max(0.3));
        let film = speed * (wet_road + snowy);
        let dust = speed * (dry + 4.0 * off * dry);
        Sources {
            speed,
            wet_road,
            snowy,
            off,
            dry,
            spray: spray * rate,
            film: film * rate,
            dust: dust * rate,
        }
    }
}

impl RoadDirt {
    /// How fast the dirt settles on clean glass in `w` (per second; `rate` as in `step_at`):
    /// a wiper's field soils over again at it (`WiperSweep::clear`).
    pub fn settle_rate(w: DirtWeather, rate: f32) -> f32 {
        let s = Sources::of(&w, rate);
        s.spray / SPRAY_SECS + s.film / FILM_SECS + s.dust / DUST_SECS
    }

    pub fn settle_rate_with(w: DirtWeather, rate: f32, traffic_front: f32) -> f32 {
        let extra = if traffic_front.is_finite() {
            traffic_front.max(0.0)
        } else {
            0.0
        };
        Self::settle_rate(w, rate) + extra
    }

    /// The road dirt of a body that comes back with OMSI's `Dirt_Norm` of `dirt` (a saved
    /// situation, a depot bus): spread as driving leaves it, so a bus parked dirty comes back
    /// dirty. A new vehicle starts clean.
    pub fn from_dirt_norm(dirt: f32) -> RoadDirt {
        let d = if dirt.is_finite() {
            dirt.clamp(0.0, 1.0)
        } else {
            0.0
        };
        RoadDirt {
            spray: d,
            film: d * 0.8,
            dust: d * 0.4,
            ..Default::default()
        }
    }

    /// Whether nothing is on the body.
    pub fn clean(&self) -> bool {
        self.spray + self.film + self.dust + self.front + self.left + self.right + self.snow < 1e-3
    }

    pub fn apply_traffic(&mut self, dt: f32, hit: TrafficDirt) {
        if !(dt > 0.0) || !hit.any() {
            return;
        }
        let pos = |x: f32| if x.is_finite() { x.max(0.0) } else { 0.0 };
        let (front, left, right, dust) =
            (pos(hit.front), pos(hit.left), pos(hit.right), pos(hit.dust));
        let laid = (front + left + right + dust) * dt;
        if laid <= 0.0 {
            return;
        }
        let gain = |x: &mut f32, rate: f32| {
            if rate > 0.0 {
                *x = (*x + (1.0 - *x) * (1.0 - (-dt * rate).exp())).clamp(0.0, 1.0);
            }
        };
        gain(&mut self.front, front);
        gain(&mut self.left, left);
        gain(&mut self.right, right);
        gain(&mut self.dust, dust);
        let amount = self.spray + self.film + self.dust + self.front + self.left + self.right;
        let k = (laid / amount.max(0.05)).clamp(0.0, 1.0);
        let slush = if hit.slush.is_finite() {
            hit.slush.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mud = if hit.mud.is_finite() {
            hit.mud.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.slush = (self.slush + (slush - self.slush) * k).clamp(0.0, 1.0);
        self.mud = (self.mud + (mud - self.mud) * k).clamp(0.0, 1.0);
        let wetting = if hit.wetting.is_finite() {
            hit.wetting.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if wetting > self.wet {
            self.wet += (wetting - self.wet) * (1.0 - (-dt / 15.0).exp());
        }
    }

    pub fn step_weather_decay(&mut self, dt: f32, w: DirtWeather) {
        if !(dt > 0.0) {
            return;
        }
        let rain = if w.snow {
            0.0
        } else {
            w.precip.clamp(0.0, 1.0)
        };
        if rain > 0.0 {
            let wash_caked = (-dt * rain / WASH_SPRAY_SECS).exp();
            self.dust *= (-dt * rain / WASH_DUST_SECS).exp();
            self.spray *= wash_caked;
            self.film *= wash_caked;
            self.front *= wash_caked;
            self.left *= wash_caked;
            self.right *= wash_caked;
        }
        let wetting = rain;
        if wetting > self.wet {
            self.wet += (wetting - self.wet) * (1.0 - (-dt / 20.0).exp());
        } else {
            self.wet += (wetting - self.wet) * (1.0 - (-dt / DRY_SECS).exp());
        }
    }

    /// `dt` seconds of driving through `w`.
    pub fn step(&mut self, dt: f32, w: DirtWeather) {
        self.step_at(dt, w, 1.0);
    }

    /// `dt` seconds of `w` for the snow clinging to the body alone (all a bus of the traffic gathers).
    pub fn step_snow(&mut self, dt: f32, w: DirtWeather) {
        if !(dt > 0.0) {
            return;
        }
        let precip = w.precip.clamp(0.0, 1.0);
        if w.temperature > 0.0 {
            let rain = if w.snow { 0.0 } else { precip };
            self.snow *= (-dt * (1.0 + 4.0 * rain) / SNOW_THAW_SECS).exp();
        } else if w.snow && precip > 0.0 {
            self.snow = (self.snow + dt * precip / SNOW_SECS).min(1.0);
        } else {
            let speed = (w.kmh.abs() / 50.0).clamp(0.0, 2.0);
            self.snow *= (-dt * speed / SNOW_BLOW_SECS).exp();
        }
    }

    /// `step` for a vehicle that gathers dirt `rate` times as fast as any (its
    /// `[procedural_dirt_rate]`); the rain washes it off as fast as any.
    pub fn step_at(&mut self, dt: f32, w: DirtWeather, rate: f32) {
        if !(dt > 0.0) {
            return;
        }
        let Sources {
            speed,
            wet_road,
            snowy,
            off,
            dry,
            spray,
            film,
            dust,
        } = Sources::of(&w, rate);
        let gain = |x: &mut f32, rate: f32, secs: f32| {
            *x += (1.0 - *x) * (1.0 - (-dt * rate / secs).exp());
        };
        let laid = spray / SPRAY_SECS + film / FILM_SECS + dust / DUST_SECS;
        gain(&mut self.spray, spray, SPRAY_SECS);
        gain(&mut self.film, film, FILM_SECS);
        gain(&mut self.dust, dust, DUST_SECS);
        // what it is made of: the share of each in what is laid on now, mixed into what was
        if laid > 0.0 {
            let amount = self.spray + self.film + self.dust + self.front + self.left + self.right;
            let k = (laid * dt / amount.max(0.05)).clamp(0.0, 1.0);
            let now_slush = (1.5 * snowy) / (wet_road + 1.5 * snowy + 3.0 * off + dry).max(1e-3);
            let now_mud = (3.0 * off) / (wet_road + 1.5 * snowy + 3.0 * off + dry).max(1e-3);
            self.slush += (now_slush.clamp(0.0, 1.0) - self.slush) * k;
            self.mud += (now_mud.clamp(0.0, 1.0) - self.mud) * k;
        }
        // the rain washes: the dust soon, the caked spray and film slowly (the wheels keep
        // laying it on below)
        let rain = if w.snow {
            0.0
        } else {
            w.precip.clamp(0.0, 1.0)
        };
        if rain > 0.0 {
            let wash_caked = (-dt * rain / WASH_SPRAY_SECS).exp();
            self.dust *= (-dt * rain / WASH_DUST_SECS).exp();
            self.spray *= wash_caked;
            self.film *= wash_caked;
            self.front *= wash_caked;
            self.left *= wash_caked;
            self.right *= wash_caked;
        }
        self.step_snow(dt, w);
        // wet while it rains or the wheels spray, drying otherwise
        let wetting = (rain + speed * (wet_road + snowy) * 0.5).clamp(0.0, 1.0);
        self.wet += (wetting - self.wet)
            * (1.0 - (-dt / if wetting > self.wet { 20.0 } else { DRY_SECS }).exp());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_road_dirt_hides_every_own_overlay() {
        // (Dirt_Norm and a wiper field's Dirt_Wiped alike)
        for own in [0.0, 0.8, 1.0] {
            assert_eq!(own_overlay(true, own), 0.0);
            assert_eq!(own_overlay(false, own), own);
        }
        assert_eq!(own_overlay(false, 1.7), 1.0);
    }

    fn drive(minutes: f32, w: DirtWeather) -> RoadDirt {
        let mut d = RoadDirt::default();
        for _ in 0..(minutes * 60.0) as usize {
            d.step(1.0, w);
        }
        d
    }

    #[test]
    fn a_wet_hour_dirties_the_lower_body_a_dry_one_barely() {
        let wet = drive(
            60.0,
            DirtWeather {
                kmh: 40.0,
                street: 1.0,
                ..Default::default()
            },
        );
        let dry = drive(
            60.0,
            DirtWeather {
                kmh: 40.0,
                ..Default::default()
            },
        );
        assert!(wet.spray > 0.6 && wet.film > 0.3, "{wet:?}");
        assert!(dry.spray < 0.01 && dry.dust < 0.15, "{dry:?}");
        assert!(wet.wet > 0.3 && dry.wet < 0.01);
    }

    #[test]
    fn a_bus_comes_back_as_dirty_as_it_was_parked() {
        assert!(RoadDirt::default().clean());
        assert!(RoadDirt::from_dirt_norm(0.0).clean());
        let d = RoadDirt::from_dirt_norm(0.6);
        assert_eq!(d.spray, 0.6);
        assert!(d.film > 0.0 && d.dust > 0.0 && d.wet == 0.0);
    }

    #[test]
    fn standing_still_gathers_nothing_and_rain_washes_dust() {
        let still = drive(
            60.0,
            DirtWeather {
                street: 1.0,
                precip: 0.0,
                ..Default::default()
            },
        );
        assert!(still.clean(), "{still:?}");
        let mut d = RoadDirt {
            dust: 0.5,
            spray: 0.5,
            ..Default::default()
        };
        for _ in 0..600 {
            d.step(
                1.0,
                DirtWeather {
                    precip: 1.0,
                    ..Default::default()
                },
            );
        }
        assert!(d.dust < 0.1, "{d:?}");
        assert!(d.spray > 0.4, "{d:?}");
    }

    #[test]
    fn snow_clings_in_the_frost_and_thaws() {
        let falling = DirtWeather {
            precip: 1.0,
            snow: true,
            temperature: -3.0,
            ..Default::default()
        };
        let mut d = drive(2.0, falling);
        assert_eq!(d.snow, 1.0);
        assert!(!d.clean());
        let after = |d: &mut RoadDirt, w| (0..600).for_each(|_| d.step(1.0, w));
        after(
            &mut d,
            DirtWeather {
                temperature: -3.0,
                ..Default::default()
            },
        );
        assert_eq!(d.snow, 1.0, "a parked bus keeps it");
        let warm = DirtWeather {
            temperature: 2.0,
            ..falling
        };
        after(&mut d, warm);
        assert!(d.snow < 0.01, "{d:?}");
    }

    #[test]
    fn snow_clings_to_the_other_buses_too() {
        let snow_on = |file: &str| {
            let mut host = crate::VehicleHost::new(Default::default());
            host.precip_type = 2.0;
            host.precip_rate = 1.0;
            host.temperature = -3.0;
            let mut ty = crate::vehicle::tests::coupling_test_type(None);
            std::sync::Arc::get_mut(&mut ty).unwrap().def.path = file.into();
            let mut v = crate::VehicleInstance::new(ty, host);
            (0..120).for_each(|_| v.update_ai(1.0, &Default::default()));
            assert_eq!(v.road_dirt.spray, 0.0, "no dirt of its own");
            v.road_dirt.snow
        };
        assert_eq!(snow_on("a.bus"), 1.0);
        assert_eq!(snow_on("a.ovh"), 0.0);
    }

    #[test]
    fn snow_stays_snow_on_the_glass_when_it_stops_falling() {
        let mut host = crate::VehicleHost::new(Default::default());
        host.precip_type = 2.0;
        host.precip_rate = 1.0;
        host.temperature = -3.0;
        let ty = crate::vehicle::tests::coupling_test_type(None);
        let mut v = crate::VehicleInstance::new(ty, host);
        assert!(v.glass_holds_snow());
        v.host.precip_type = 0.0;
        assert!(!v.glass_holds_snow(), "a clean bus in a dry frost");
        v.road_dirt.snow = 1.0;
        assert!(v.glass_holds_snow());
        v.host.precip_type = 1.0;
        assert!(!v.glass_holds_snow(), "rain");
        v.host.precip_type = 0.0;
        v.host.temperature = 2.0;
        assert!(!v.glass_holds_snow(), "thaw");
    }

    #[test]
    fn winter_roads_lay_slush_fields_mud() {
        let winter = drive(
            30.0,
            DirtWeather {
                kmh: 50.0,
                street: 2.0,
                ..Default::default()
            },
        );
        let field = drive(
            10.0,
            DirtWeather {
                kmh: 20.0,
                street: 1.0,
                offroad: 1.0,
                ..Default::default()
            },
        );
        assert!(winter.slush > 0.5 && winter.mud < 0.1, "{winter:?}");
        assert!(field.mud > 0.4, "{field:?}");
    }

    #[test]
    fn traffic_spray_accumulates_directionally_and_washes() {
        let mut d = RoadDirt::default();
        d.apply_traffic(
            10.0,
            TrafficDirt {
                front: 0.02,
                left: 0.01,
                slush: 0.9,
                wetting: 0.8,
                ..Default::default()
            },
        );
        assert!(!d.clean());
        assert!(d.front > 0.15 && d.left > 0.08 && d.right == 0.0, "{d:?}");
        assert!(d.slush > 0.5 && d.wet > 0.3, "{d:?}");
        let before = (d.front, d.left, d.wet);
        for _ in 0..120 {
            d.step_weather_decay(
                1.0,
                DirtWeather {
                    precip: 1.0,
                    ..Default::default()
                },
            );
        }
        assert!(d.front < before.0 && d.left < before.1, "{d:?}");
        assert!(d.wet > before.2, "{d:?}");
        let dry_w = DirtWeather {
            kmh: 50.0,
            ..Default::default()
        };
        assert!(RoadDirt::settle_rate_with(dry_w, 1.0, 0.01) > RoadDirt::settle_rate(dry_w, 1.0));
    }

    #[test]
    fn dry_traffic_dust_does_not_wet_body() {
        let mut d = RoadDirt::default();
        d.apply_traffic(
            20.0,
            TrafficDirt {
                dust: 0.005,
                wetting: 0.0,
                ..Default::default()
            },
        );
        assert!(d.dust > 0.05 && d.wet == 0.0 && d.front == 0.0, "{d:?}");
    }
}
