//! The weather cycle (`weather = cycle`: the launcher's "Weather cycle", a server's
//! `weather = cycle`): the weather goes on to another of the installed ones every 25 to
//! 60 minutes of the day, one that suits the month and lies near the one before (clear to
//! cloudy to rain, not sun to snowstorm), and every change of weather - the cycle's, an
//! admin's, the host's in LAN play - comes in over a few minutes instead of at a stroke.
//! OMSI 2 itself keeps one weather for the whole session (its `.owt` files are fixed
//! states; only the real weather of METAR changes, when it is downloaded again).

use omsi_content::weather::Weather;

/// Installed preset paths and display names, discovered once per caller-owned cache.
/// Empty catalogs are cached too; a new cache is needed after changing content roots.
pub fn catalog(cache: &std::cell::OnceCell<Vec<(String, String)>>) -> &[(String, String)] {
    cache.get_or_init(|| {
        installed()
            .into_iter()
            .map(|(file, weather)| (file, weather.name))
            .collect()
    })
}

/// What the weather choice says for the cycle.
pub const CYCLE: &str = "cycle";

pub fn is_cycle(choice: Option<&str>) -> bool {
    choice.is_some_and(|w| w.trim().eq_ignore_ascii_case(CYCLE))
}

/// A change of weather under way: from what it was to what it becomes, `k` of the way.
pub struct Blend {
    from: Weather,
    to: Weather,
    k: f32,
    /// Seconds of the day it takes.
    secs: f32,
    /// The cloud type was switched (halfway).
    switched: bool,
}

impl Blend {
    pub fn new(from: Weather, to: Weather, secs: f32) -> Blend {
        Blend {
            from,
            to,
            k: 0.0,
            secs: secs.max(1.0),
            switched: false,
        }
    }

    /// Advance by `dt` seconds of the day: the weather as it is now, whether the cloud type
    /// has just changed (the sky's cloud texture is made again), and whether it is done.
    pub fn step(&mut self, dt: f32) -> (Weather, bool, bool) {
        self.k = (self.k + dt / self.secs).min(1.0);
        let w = lerp(&self.from, &self.to, self.k);
        let switch = !self.switched && self.k >= 0.5;
        if switch {
            self.switched = true;
        }
        let changed_type = switch && self.from.clouds.0.trim() != self.to.clouds.0.trim();
        (w, changed_type, self.k >= 1.0)
    }
}

/// The weather `k` of the way from `a` to `b`: the numbers in between, the kind of clouds
/// and the snow as `b` has them from halfway.
pub fn lerp(a: &Weather, b: &Weather, k: f32) -> Weather {
    let k = k.clamp(0.0, 1.0);
    let m = |x: f32, y: f32| x + (y - x) * k;
    let late = k >= 0.5;
    Weather {
        path: b.path.clone(),
        name: if late { b.name.clone() } else { a.name.clone() },
        description: b.description.clone(),
        // (visibility changes on a log scale: 50 km to 200 m passes through the kilometres)
        fog: (
            (a.fog.0.max(1.0).ln() + (b.fog.0.max(1.0).ln() - a.fog.0.max(1.0).ln()) * k).exp(),
            m(a.fog.1, b.fog.1),
        ),
        wind: (turn(a.wind.0, b.wind.0, k), m(a.wind.1, b.wind.1)),
        temp: (m(a.temp.0, b.temp.0), m(a.temp.1, b.temp.1)),
        pressure: m(a.pressure, b.pressure),
        clouds: (
            if late {
                b.clouds.0.clone()
            } else {
                a.clouds.0.clone()
            },
            m(a.clouds.1, b.clouds.1),
        ),
        // The *kind* of cloud changes at a stroke - its name is the picture the sky is drawn
        // with - but the cover must not: a weather coming in closes the sky over the minutes
        // the blend takes, rather than putting a deck up at its halfway point. `None` only
        // while both ends agree that the type decides.
        cloud_cover: if a.cloud_cover.is_none()
            && b.cloud_cover.is_none()
            && a.clouds.0.trim().eq_ignore_ascii_case(b.clouds.0.trim())
        {
            None
        } else {
            Some(m(
                omsi_content::weather_choice::cover_of(a),
                omsi_content::weather_choice::cover_of(b),
            ))
        },
        precip: blend_precip(&a.precip, &b.precip, k),
        ground_wet: [
            m(a.ground_wet[0], b.ground_wet[0]),
            m(a.ground_wet[1], b.ground_wet[1]),
            m(a.ground_wet[2], b.ground_wet[2]),
        ],
        snow: if late { b.snow } else { a.snow },
        snow_on_road: if late { b.snow_on_road } else { a.snow_on_road },
        snow_lies: if k < 1.0 {
            Some(crate::conditions::snow_on_road(if late { b } else { a }))
        } else {
            b.snow_lies
        },
        snow_lying: if k < 1.0 {
            Some(blend_snow(a, b, k))
        } else {
            b.snow_lying
        },
        decorative_clouds: if late {
            b.decorative_clouds
        } else {
            a.decorative_clouds
        },
        // a storm the reports name dies down or builds up over the blend; where one end
        // says nothing (an `.owt`), the other's word holds from halfway
        own: b.own,
        storm: match (a.storm, b.storm) {
            (Some(x), Some(y)) => Some(m(x, y)),
            _ if late => b.storm,
            _ => a.storm,
        },
    }
}

/// The snow on the ground and on the roads `k` of the way from `a` to `b`. Each is full at
/// halfway where the winter textures for it come or go.
fn blend_snow(a: &Weather, b: &Weather, k: f32) -> (f32, f32) {
    let cover = |from: f32, to: f32, textures: (bool, bool)| match textures {
        (false, true) => from + (1.0 - from) * (2.0 * k).min(1.0),
        (true, false) => 1.0 + (to - 1.0) * (2.0 * k - 1.0).max(0.0),
        _ => from + (to - from) * k,
    };
    (
        cover(a.snow_cover(), b.snow_cover(), (a.snow, b.snow)),
        cover(
            a.road_snow_cover(),
            b.road_snow_cover(),
            (a.snow && a.snow_on_road, b.snow && b.snow_on_road),
        ),
    )
}

/// The wind's direction `k` of the way from `a` to `b`, the short way round. Its circle has 400
/// parts, not 360 (see `conditions::wind_vector`).
fn turn(a: f32, b: f32, k: f32) -> f32 {
    const CIRCLE: f32 = 400.0;
    let way = (b - a + CIRCLE / 2.0).rem_euclid(CIRCLE) - CIRCLE / 2.0;
    if k <= 0.0 {
        a
    } else if k >= 1.0 {
        b
    } else {
        (a + way * k).rem_euclid(CIRCLE)
    }
}

/// `[precip]` `k` of the way from `a` to `b`. Its first number is a kind (0 none, 1 rain,
/// 2 snow), which has nothing in between: only the strength grows or dies down, and is nil where rain
/// turns to snow.
fn blend_precip(a: &[f32], b: &[f32], k: f32) -> Vec<f32> {
    if k <= 0.0 {
        return a.to_vec();
    }
    if k >= 1.0 {
        return b.to_vec();
    }
    let at = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
    let (from, to) = (at(a, 0).trunc(), at(b, 0).trunc());
    let kind = match (from > 0.0, to > 0.0) {
        (true, true) if k >= 0.5 => to,
        (true, _) => from,
        _ => to,
    };
    // (a dry weather's file may hold a strength all the same: nothing of it falls)
    let strength = |v: &[f32], own: f32| {
        if kind > 0.0 && own <= 0.0 {
            0.0
        } else {
            at(v, 1)
        }
    };
    let turns = from > 0.0 && to > 0.0 && from != to;
    (0..a.len().max(b.len()))
        .map(|i| {
            let (x, y) = match i {
                0 => return kind,
                1 if turns && k < 0.5 => return at(a, 1) * (1.0 - 2.0 * k),
                1 if turns => return at(b, 1) * (2.0 * k - 1.0),
                1 => (strength(a, from), strength(b, to)),
                _ => (at(a, i), at(b, i)),
            };
            x + (y - x) * k
        })
        .collect()
}

/// The installed weathers (`Weather/*.owt`), as (file, weather).
pub fn installed() -> Vec<(String, Weather)> {
    let mut files: Vec<String> = omsi_cfg::read_dir_merged("Weather")
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("owt")))
        .filter_map(|p| {
            p.file_name()
                .map(|n| format!("Weather/{}", n.to_string_lossy()))
        })
        .collect();
    files.sort();
    files.dedup();
    files
        .into_iter()
        .filter_map(|f| {
            let path = omsi_cfg::find_in_roots(&f).map(|x| x.1)?;
            Weather::load(&path).ok().map(|w| (f, w))
        })
        .collect()
}

/// How much of the sky its clouds cover (0 none .. 1 overcast), from the cloud type of its
/// `[clouds]` (-1 none, Cumulus 1..3, Overcast): the number beside it is their height.
fn cover(w: &Weather) -> f32 {
    omsi_content::weather_choice::cover_of(w)
}

/// How much rain or snow a weather brings (0 none .. 1 a downpour).
fn wetness(w: &Weather) -> f32 {
    w.precip
        .first()
        .copied()
        .unwrap_or(0.0)
        .clamp(0.0, 1.0)
        .max(w.precip.get(1).copied().unwrap_or(0.0) / 32.0)
        .clamp(0.0, 1.0)
}

/// Does the weather suit month `m` (1..12)? Snow only from November to March, no frost in
/// summer, no heat in winter.
fn suits(w: &Weather, m: i32) -> bool {
    let winter = matches!(m, 11 | 12 | 1 | 2 | 3);
    let summer = matches!(m, 5..=9);
    if w.snow && !winter {
        return false;
    }
    if summer && w.temp.0 < 3.0 {
        return false;
    }
    if winter && w.temp.0 > 16.0 {
        return false;
    }
    true
}

/// The next weather after `now` (a file of `all`): one that suits the month, the nearer
/// the likelier (in cloud cover, rain and visibility). `r` is a random number 0..1.
pub fn pick(
    all: &[(String, Weather)],
    now: &Weather,
    now_file: &str,
    month: i32,
    r: f32,
) -> Option<String> {
    let cand: Vec<&(String, Weather)> = all
        .iter()
        .filter(|(f, w)| !f.eq_ignore_ascii_case(now_file) && suits(w, month))
        .collect();
    let cand = if cand.is_empty() {
        all.iter()
            .filter(|(f, _)| !f.eq_ignore_ascii_case(now_file))
            .collect()
    } else {
        cand
    };
    if cand.is_empty() {
        return None;
    }
    let vis = |w: &Weather| (w.fog.0.max(100.0).ln() - 100f32.ln()) / (60000f32.ln() - 100f32.ln());
    let weights: Vec<f32> = cand
        .iter()
        .map(|(_, w)| {
            let d = (cover(w) - cover(now)).abs() * 1.5
                + (wetness(w) - wetness(now)).abs() * 3.0
                + (vis(w) - vis(now)).abs() * 1.5;
            1.0 / (0.25 + d * d)
        })
        .collect();
    let total: f32 = weights.iter().sum();
    let mut x = r.clamp(0.0, 0.9999) * total;
    for (c, w) in cand.iter().zip(&weights) {
        if x < *w {
            return Some(c.0.clone());
        }
        x -= w;
    }
    cand.last().map(|c| c.0.clone())
}

/// The cycle: when the weather changes next (seconds of the day, counted down) and its dice.
pub struct Cycle {
    pub next_in: f64,
    rng: u64,
}

impl Cycle {
    pub fn new(seed: u64) -> Cycle {
        let mut c = Cycle {
            next_in: 0.0,
            rng: seed | 1,
        };
        c.next_in = c.interval();
        c
    }

    pub fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }

    /// 25 to 60 minutes of the day.
    pub fn interval(&mut self) -> f64 {
        (25.0 + 35.0 * self.rand() as f64) * 60.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(name: &str, cover: f32, rain: f32, fog: f32, temp: f32, snow: bool) -> Weather {
        Weather {
            name: name.into(),
            fog: (fog, 0.0),
            temp: (temp, 0.0),
            clouds: (
                if cover > 0.5 {
                    "Overcast 1".into()
                } else if cover > 0.2 {
                    "Cumulus 2".into()
                } else {
                    "-1".into()
                },
                300.0,
            ),
            precip: vec![rain, 0.0, 0.0, 0.0, 0.0],
            snow,
            ..Default::default()
        }
    }

    #[test]
    fn a_blend_carries_the_cover_across_instead_of_switching_in_the_middle() {
        // a clear sky and an overcast one: the sky between them is the cover in between
        let a = w("clear", 0.0, 0.0, 50000.0, 20.0, false);
        let mut b = w("rain", 1.0, 1.0, 2000.0, 12.0, false);
        b.clouds.0 = "Overcast 1".into();
        let mut bl = Blend::new(a.clone(), b.clone(), 100.0);
        let mut last = 0.0f32;
        for _ in 0..20 {
            let (x, _, _) = bl.step(5.0);
            let c = x.cloud_cover.expect("a blend counts its cover");
            assert!(c >= last - 1e-4, "the cover went backwards: {last} -> {c}");
            last = c;
        }
        assert!(
            (last - 1.0).abs() < 1e-4,
            "the blend ends on the closed sky, not {last}"
        );
        // a steady weather still lets its type decide
        assert!(lerp(&a, &a, 0.5).cloud_cover.is_none());
    }

    #[test]
    fn a_blend_passes_through_the_middle_and_switches_the_clouds_halfway() {
        let (a, b) = (
            w("clear", 0.1, 0.0, 50000.0, 20.0, false),
            w("rain", 0.9, 1.0, 2000.0, 12.0, false),
        );
        let mut bl = Blend::new(a, b, 100.0);
        let (x, changed, done) = bl.step(25.0);
        assert!(!changed && !done && (x.temp.0 - 18.0).abs() < 1e-3 && x.clouds.0 == "-1");
        let (x, changed, _) = bl.step(30.0);
        assert!(changed && x.clouds.0 == "Overcast 1" && x.fog.0 < 50000.0 && x.fog.0 > 2000.0);
        let (x, _, done) = bl.step(60.0);
        assert!(done && x.name == "rain" && (x.precip[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rain_and_snow_grow_and_die_down_as_themselves() {
        let falls = |kind: f32, strength: f32| {
            let mut x = w("x", 1.0, 0.0, 5000.0, 0.0, false);
            x.precip = vec![kind, strength, 0.0, 0.0, 0.0];
            x
        };
        let at = |a: &Weather, b: &Weather, k: f32| {
            let (kind, rate) = crate::conditions::precip_of(&lerp(a, b, k));
            (kind, (rate * 255.0).round())
        };
        let (dry, rain, snow) = (falls(0.0, 32.0), falls(1.0, 200.0), falls(2.0, 100.0));
        for (wet, kind, full) in [(&rain, 1, 200.0), (&snow, 2, 100.0)] {
            for k in [0.1f32, 0.4, 0.5, 0.9] {
                assert_eq!(at(&dry, wet, k), (kind, (full * k).round()));
                assert_eq!(at(wet, &dry, k), (kind, (full * (1.0 - k)).round()));
            }
            assert_eq!(at(&dry, wet, 0.0), (0, 0.0));
            assert_eq!(at(&dry, wet, 1.0), (kind, full));
            assert_eq!(at(wet, &dry, 1.0), (0, 0.0));
        }
        assert_eq!(at(&rain, &snow, 0.4), (1, 40.0));
        assert_eq!(at(&rain, &snow, 0.5), (2, 0.0));
        assert_eq!(at(&rain, &snow, 0.6), (2, 20.0));
        assert_eq!(at(&rain, &falls(1.0, 100.0), 0.5), (1, 150.0));
    }

    #[test]
    fn the_road_is_under_snow_from_halfway() {
        let mut snow = w("snow", 1.0, 2.0, 5000.0, -3.0, false);
        snow.precip[1] = 100.0;
        let dry = w("dry", 0.0, 0.0, 50000.0, 2.0, false);
        let slippery = |a: &Weather, b: &Weather, k: f32| {
            crate::conditions::street_condition(&lerp(a, b, k), 0.0) >= 1.0
        };
        for (k, late) in [(0.01, false), (0.4, false), (0.6, true), (0.99, true)] {
            assert_eq!(slippery(&dry, &snow, k), late);
            assert_eq!(slippery(&snow, &dry, k), !late);
        }
        assert!(slippery(&dry, &snow, 1.0) && !slippery(&snow, &dry, 1.0));
    }

    #[test]
    fn the_snow_cover_grows_and_goes_without_a_jump() {
        let mut snow = w("snow", 1.0, 2.0, 5000.0, -3.0, true);
        snow.snow_on_road = true;
        let dry = w("dry", 0.0, 0.0, 50000.0, 2.0, false);
        let cleared = w("cleared", 0.0, 0.0, 50000.0, -3.0, true);
        for (a, b) in [
            (&dry, &snow),
            (&snow, &dry),
            (&cleared, &snow),
            (&snow, &cleared),
        ] {
            let covers = |w: &Weather| [w.snow_cover(), w.road_snow_cover()];
            let mut was = covers(a);
            for i in 1..=100 {
                let now = covers(&lerp(a, b, i as f32 / 100.0));
                for (x, y) in now.iter().zip(was) {
                    assert!((x - y).abs() < 0.021, "{i}");
                }
                was = now;
            }
            assert_eq!(was, covers(b));
        }
        // a change that is called off goes on from the cover there is
        let half_way = lerp(&dry, &snow, 0.3);
        let back = lerp(&half_way, &dry, 0.01).snow_cover();
        assert!((back - half_way.snow_cover()).abs() < 0.01);
    }

    #[test]
    fn the_wind_turns_the_short_way_round() {
        let blows = |dir: f32| {
            let mut x = w("x", 0.4, 0.0, 50000.0, 20.0, false);
            x.wind = (dir, 5.0);
            x
        };
        for (from, to) in [(390.0, 10.0), (10.0, 390.0), (350.0, 20.0), (45.0, 90.0)] {
            let (a, b) = (blows(from), blows(to));
            let vector = crate::conditions::wind_vector;
            let ends = vector(&a).angle_between(vector(&b));
            for k in [0.25, 0.5, 0.75] {
                let now = vector(&lerp(&a, &b, k));
                assert!((now.angle_between(vector(&a)) - ends * k).abs() < 1e-2);
            }
            assert_eq!(lerp(&a, &b, 1.0).wind.0, to);
        }
    }

    #[test]
    fn the_next_weather_suits_the_month_and_is_near() {
        let all = vec![
            (
                "Weather/a.owt".to_string(),
                w("clear", 0.1, 0.0, 50000.0, 20.0, false),
            ),
            (
                "Weather/b.owt".to_string(),
                w("cloudy", 0.4, 0.0, 30000.0, 18.0, false),
            ),
            (
                "Weather/c.owt".to_string(),
                w("snow", 1.0, 1.0, 800.0, -5.0, true),
            ),
        ];
        // in July there is no snow; from clear, cloudy is the only near one left
        for r in [0.0, 0.3, 0.7, 0.99] {
            assert_eq!(
                pick(&all, &all[0].1, "Weather/a.owt", 7, r).as_deref(),
                Some("Weather/b.owt")
            );
        }
        // in January snow may come
        assert!(
            (0..20)
                .map(|i| pick(&all, &all[1].1, "Weather/b.owt", 1, i as f32 / 20.0))
                .any(|p| p.as_deref() == Some("Weather/c.owt"))
        );
    }
    #[test]
    fn the_cloud_drift_goes_round_where_every_cloud_texture_does() {
        // (2500 m tiles: the shape map 13 km, the cover field 40 km, the billows 420 m at
        // 1.3 times the drift - a wrap must be a whole number of each, or the sky jumps)
        let wrap_m = crate::conditions::CLOUD_DRIFT_WRAP * 2500.0;
        for period in [13000.0, 40000.0, 420.0 / 1.3] {
            let n = wrap_m / period;
            assert!((n - n.round()).abs() < 1e-6, "{period}: {n}");
        }
        // and a 240 fps frame's step in a light wind still moves the drift near the wrap
        let mut x = w("x", 0.4, 0.0, 50000.0, 20.0, false);
        x.wind = (45.0, 2.0);
        let mut d = [crate::conditions::CLOUD_DRIFT_WRAP - 1e-3, 0.0, 0.0, 0.0];
        let before = d[0];
        crate::conditions::cloud_drift_step(&mut d, &x, 1.0 / 240.0);
        assert!(d[0] != before);
    }

    #[test]
    fn the_clouds_drift_smoothly_while_the_wind_blends() {
        let mut a = w("calm", 0.4, 0.0, 50000.0, 20.0, false);
        a.wind = (0.0, 1.0);
        let mut b = w("storm", 0.4, 0.0, 50000.0, 20.0, false);
        b.wind = (90.0, 20.0);
        let mut bl = Blend::new(a, b, 240.0);
        // late in the year, where the old time-based drift jumped by whole tiles a frame
        let mut d = crate::conditions::cloud_drift_at(&bl.from, 3.0e7);
        for _ in 0..600 {
            let (x, _, _) = bl.step(1.0 / 2.0);
            let before = d;
            crate::conditions::cloud_drift_step(&mut d, &x, 1.0 / 2.0);
            for i in 0..2 {
                let step = (d[i] - before[i]).abs();
                let wrap = crate::conditions::CLOUD_DRIFT_WRAP;
                assert!(step.min(wrap - step) < 0.01, "jump {step}");
            }
        }
    }
}
