//! `.owt` weather presets (unit `mc_weather`).

use omsi_cfg::CfgFile;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Weather {
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    /// visibility (m), fog density
    pub fog: (f32, f32),
    pub wind: (f32, f32),
    /// temperature °C, absolute humidity (g/m³: `Weather_AbsHum`). A `.owt` file gives the
    /// dew point in its place, see [`absolute_humidity`].
    pub temp: (f32, f32),
    pub pressure: f32,
    pub clouds: (String, f32),
    /// How much of the sky the clouds cover, 0..1; `None` = the cloud type in `clouds.0`
    /// decides. A weather set by hand (`custom:`) sets it as one value from a clear sky to a
    /// closed one, rather than naming the nearest of the five types.
    pub cloud_cover: Option<f32>,
    pub precip: Vec<f32>,
    pub ground_wet: [f32; 3],
    pub snow: bool,
    pub snow_on_road: bool,
    /// While one weather goes over into another: whether snow lies on the road yet. `None`: a
    /// snowfall says so at once, as in OMSI 2.
    pub snow_lies: Option<bool>,
    /// While the snow builds up or thaws: how much of the ground and of the roads it covers
    /// (0..1). `snow` and `snow_on_road` are the full covers.
    pub snow_lying: Option<(f32, f32)>,
    /// The clouds are only drawn, no part of the weather: openOMSI's few fair-weather
    /// cumulus in a sky that no weather was chosen for. Omsi.exe's daylight (the street
    /// lamps, `Envir_Brightness`) sees the clear sky the weather is.
    pub decorative_clouds: bool,
    /// A thunderstorm the report names, 0..1 (`None`: the weather says nothing about one,
    /// as an `.owt` file never does).
    pub storm: Option<f32>,
    /// A weather the player saved (`own_weather`), which no other computer has.
    pub own: bool,
}

impl Weather {
    pub fn load(path: &Path) -> Result<Weather, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        Ok(Self::parse(&f))
    }
    pub fn parse(f: &CfgFile) -> Weather {
        // What Omsi.exe's loader (0x753554) starts from before it reads the file: 50 km of
        // visibility at a density of 1, no clouds ("-1") at 500 m, nothing falling. (A file
        // without one of these blocks kept openOMSI's zeros: a visibility of nothing.)
        let mut w = Weather {
            path: f.path.clone(),
            pressure: 1013.0,
            fog: (50_000.0, 1.0),
            clouds: ("-1".to_string(), 500.0),
            precip: vec![0.0; 5],
            ..Default::default()
        };
        let mut r = f.reader();
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "name" => w.name = r.str().to_string(),
                "description" => w.description = r.until("[end]").join("\n"),
                "fog" => {
                    let range = r.f32();
                    // (no visibility, or less: Omsi.exe takes 100 km)
                    w.fog = (if range <= 0.0 { 100_000.0 } else { range }, r.f32());
                }
                "wind" => w.wind = (r.f32(), r.f32()),
                "temp" => {
                    let t = r.f32();
                    w.temp = (t, absolute_humidity(t, r.f32()));
                }
                "press" => w.pressure = r.f32(),
                "clouds" => w.clouds = (r.str().to_string(), r.f32()),
                "precip" => w.precip = read_precip(&mut r),
                "groundwet" => w.ground_wet = r.f32s::<3>(),
                "snow" => w.snow = true,
                "snowonroad" => w.snow_on_road = true,
                crate::own_weather::MARK => {
                    w.own = true;
                    w.cloud_cover = Some(r.f32().clamp(0.0, 1.0));
                }
                _ => {}
            }
        }
        w
    }
}

/// A `[precip]` block as Omsi.exe reads it (0x753554): the kind and the strength, then three
/// more values only if the line after the strength is not empty. The stock `#CAVOK.owt` ends
/// its block after the strength with a blank line; read as five values regardless, a block
/// like it took the next keyword (`[groundwet]`, say) for a number and lost that block.
fn read_precip(r: &mut omsi_cfg::CfgReader<'_>) -> Vec<f32> {
    let read = |r: &mut omsi_cfg::CfgReader<'_>| omsi_cfg::parse_f32(r.param_line());
    let mut p = vec![read(r), read(r)];
    let third = r.param_line();
    if third.trim().is_empty() {
        p.extend([0.0; 3]);
    } else {
        p.extend([omsi_cfg::parse_f32(third), read(r), read(r)]);
    }
    p
}

impl Weather {
    pub fn snow_cover(&self) -> f32 {
        if self.snow {
            1.0
        } else {
            self.snow_lying.map_or(0.0, |(cover, _)| cover)
        }
    }

    /// Snow set by hand: all of it or none.
    pub fn set_snow(&mut self, on: bool) {
        self.snow = on;
        self.snow_lying = None;
    }

    pub fn set_snow_on_road(&mut self, on: bool) {
        self.snow_on_road = on;
        if let Some((_, roads)) = &mut self.snow_lying {
            *roads = f32::from(u8::from(on));
        }
    }

    pub fn road_snow_cover(&self) -> f32 {
        self.snow_lying
            .map_or(f32::from(u8::from(self.snow_on_road)), |(_, roads)| roads)
    }
}

/// The absolute humidity (g/m³) of air at `temp` °C with the dew point `dew` °C, as OMSI 2
/// makes `Weather_AbsHum` of a weather's `[temp]`: the second value there is the dew point
/// (Bodennebel 9/9 and Überfrierende Nässe -6/-6 are saturated, Starker Schneefall -6/-7.96),
/// not the humidity itself. Taken as it stood, a winter weather gave the scripts a negative
/// humidity - no breath of exhaust steam in the frost - and every weather a wrong one for the
/// heating's misting of the panes. The saturation pressure is Magnus's in base 10, over ice
/// below 0 °C (chosen by the temperature, not the dew point, as in the original).
pub fn absolute_humidity(temp: f32, dew: f32) -> f32 {
    let (a, b) = if temp < 0.0 {
        (7.6, 240.7)
    } else {
        (7.5, 237.3)
    };
    6.1078 * 216.69 * 10f32.powf(a * dew / (b + dew)) / (273.15 + temp)
}

/// The dew point of air at `temp` °C that holds `humidity` g/m³: [`absolute_humidity`] the
/// other way round.
pub fn dew_point(temp: f32, humidity: f32) -> f32 {
    let (a, b) = if temp < 0.0 {
        (7.6, 240.7)
    } else {
        (7.5, 237.3)
    };
    let e = (humidity.max(1.0e-4) * (273.15 + temp) / (6.1078 * 216.69)).log10();
    b * e / (a - e)
}

/// OMSI 2's current weather (`[currWeather_ICAO]`): a weather made from an airport's METAR
/// report - visibility (m, CAVOK and statute miles too), wind, temperature with the
/// humidity from the dew point, QNH, the cloud cover (the lowest layer that covers most)
/// as one of OMSI's cloud types, and rain, drizzle or snow with their strength.
pub fn from_metar(station: &str, text: &str) -> Weather {
    let mut w = Weather {
        name: format!("METAR {station}"),
        description: text.trim().to_string(),
        fog: (50_000.0, 1.0),
        temp: (15.0, 8.0),
        pressure: 1013.0,
        clouds: ("-1".into(), 0.0),
        precip: vec![0.0, 32.0, 0.0, 0.0, 0.0],
        ..Default::default()
    };
    let mut cover_rank = 0;
    // the lowest broken or overcast layer (the ceiling), its base in metres
    let mut ceiling: Option<f32> = None;
    // a variable wind (VRB): its direction comes from the range that may follow (dddVddd)
    let mut variable_wind = false;
    // the whole miles of a sight given as `1 1/4SM`: a word of its own before the fraction
    let mut whole_miles = 0.0;
    let mut precip: Option<(f32, f32)> = None;
    let mut storm: Option<f32> = None;
    for tok in text.split_whitespace() {
        let t = tok.trim_end_matches('=');
        // (only the word right before its fraction is the whole miles)
        let whole = std::mem::take(&mut whole_miles);
        // what follows is a forecast or remarks, not the weather now
        if matches!(t, "TEMPO" | "BECMG" | "NOSIG" | "RMK" | "PROB30" | "PROB40") {
            break;
        }
        if t == "CAVOK" || t == "NSC" || t == "SKC" || t == "CLR" {
            if t == "CAVOK" {
                w.fog.0 = 50_000.0;
            }
            continue;
        }
        if (1..=2).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit()) {
            whole_miles = t.parse().unwrap_or(0.0);
            continue;
        }
        // wind: dddff(Gff)KT / MPS
        if (t.ends_with("KT") || t.ends_with("MPS")) && t.len() >= 7 && t.is_ascii() {
            // VRB: a light wind from no one direction; a range after it (dddVddd) says
            // where it comes from, else any direction is as right as another
            variable_wind = t.starts_with("VRB");
            let dir = t[..3].parse::<f32>().unwrap_or(0.0);
            let spd: f32 = t[3..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(0.0);
            w.wind = (dir, if t.ends_with("KT") { spd * 0.514 } else { spd });
            continue;
        }
        // the range a wind's direction varies in (320V020): its middle, for a variable wind
        if let Some((a, b)) = wind_range(t) {
            if variable_wind {
                w.wind.0 = (a + (b - a).rem_euclid(360.0) / 2.0).rem_euclid(360.0);
            }
            continue;
        }
        // visibility in metres, or statute miles
        if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
            let v: f32 = t.parse().unwrap_or(9999.0);
            w.fog.0 = if v >= 9999.0 { 50_000.0 } else { v.max(50.0) };
            continue;
        }
        // (American reports: 10SM, 3/4SM, 1 1/4SM in two words, M1/4SM less than a
        // quarter, P6SM more than six; a fraction must not reach the temperature below)
        if let Some(sm) = t.strip_suffix("SM") {
            if sm.starts_with('P') {
                w.fog.0 = 50_000.0;
            } else if let Some(v) = miles(sm.trim_start_matches('M')) {
                let v = whole + v;
                w.fog.0 = if v >= 10.0 {
                    50_000.0
                } else {
                    (v * 1609.0).max(50.0)
                };
            }
            continue;
        }
        // temperature / dew point (M = minus)
        if let Some((a, b)) = t.split_once('/') {
            let num = |s: &str| -> Option<f32> {
                let (neg, s) = s.strip_prefix('M').map(|s| (true, s)).unwrap_or((false, s));
                s.parse::<f32>().ok().map(|v| if neg { -v } else { v })
            };
            if let (Some(tc), Some(td)) = (num(a), num(b)) {
                if a.len() <= 3 && b.len() <= 3 {
                    w.temp = (tc, absolute_humidity(tc, td));
                }
            }
            continue;
        }
        if let Some(q) = t.strip_prefix('Q').and_then(|q| q.parse::<f32>().ok()) {
            w.pressure = q;
            continue;
        }
        if let Some(a) = t
            .strip_prefix('A')
            .filter(|a| a.len() == 4)
            .and_then(|a| a.parse::<f32>().ok())
        {
            w.pressure = a / 100.0 * 33.8639;
            continue;
        }
        // clouds: the densest layer (FEW < SCT < BKN < OVC) names the kind, its base in feet;
        // under a ceiling the lowest broken or overcast layer gives the base (below)
        for (code, rank) in [("FEW", 1), ("SCT", 2), ("BKN", 3), ("OVC", 4), ("VV", 4)] {
            if let Some(h) = t.strip_prefix(code) {
                let base = h
                    .chars()
                    .take(3)
                    .collect::<String>()
                    .parse::<f32>()
                    .map(|x| x * 30.48)
                    .unwrap_or(600.0);
                if rank >= 3 {
                    ceiling = Some(ceiling.map_or(base, |c: f32| c.min(base)));
                }
                if rank > cover_rank {
                    cover_rank = rank;
                    let kind = match rank {
                        1 => "Cumulus 1",
                        2 => "Cumulus 2",
                        3 => "Cumulus 3",
                        _ => "Overcast 1",
                    };
                    w.clouds = (kind.to_string(), base.max(50.0));
                }
            }
        }
        // precipitation: -/+ strength, RA DZ SN SG PL GR, with showers and thunder
        let (strength, rest) = match t.chars().next() {
            Some('-') => (70.0, &t[1..]),
            Some('+') => (230.0, &t[1..]),
            _ => (150.0, t),
        };
        let (near, after_vc) = match rest.strip_prefix("VC") {
            Some(r) => (true, r),  // "VCTS"
            None => (false, rest), // "TSRA"
        };
        if after_vc.starts_with("TS") {
            let s = if near {
                0.25
            } else if strength < 100.0 {
                0.4
            } else if strength > 200.0 {
                0.9
            } else {
                0.65
            };
            if storm.map_or(true, |old| s > old) {
                storm = Some(s);
            }
        }
        let rest = rest
            .trim_start_matches("VC")
            .trim_start_matches("SH")
            .trim_start_matches("TS")
            .trim_start_matches("FZ");
        let kind = if rest.starts_with("SN") || rest.starts_with("SG") || rest.starts_with("PL") {
            Some(2.0)
        } else if rest.starts_with("RA")
            || rest.starts_with("DZ")
            || rest.starts_with("GR")
            || rest.starts_with("GS")
        {
            Some(1.0)
        } else {
            None
        };
        if let Some(k) = kind {
            let s = if rest.starts_with("DZ") {
                strength * 0.5
            } else {
                strength
            };
            if precip.map(|p| s > p.1).unwrap_or(true) {
                precip = Some((k, s));
            }
        }
        if rest == "FG" && w.fog.0 > 1000.0 {
            w.fog.0 = 800.0;
        }
    }
    // a grey sky hangs as low as its lowest broken layer (BKN003 BKN016 OVC025: at 90 m,
    // not at the overcast's 760 m)
    if let Some(c) = ceiling {
        w.clouds.1 = c.max(50.0);
    }
    if let Some((k, s)) = precip {
        w.precip = vec![k, s, 0.0, 0.0, 0.0];
        if k == 2.0 {
            w.snow = w.temp.0 < 2.0;
        }
        w.ground_wet = [if k == 1.0 { 80.0 } else { 20.0 }, 255.0, 115.0];
    }
    // a METAR always names thunder when there is any: without it, there is none
    w.storm = Some(storm.unwrap_or(0.0));
    w
}

/// Statute miles of a METAR sight: `10`, `3/4` (a fraction), none for anything else.
fn miles(s: &str) -> Option<f32> {
    match s.split_once('/') {
        Some((a, b)) => {
            let (a, b) = (a.parse::<f32>().ok()?, b.parse::<f32>().ok()?);
            (b > 0.0).then(|| a / b)
        }
        None => s.parse().ok(),
    }
}

/// The range a METAR wind's direction varies in: `320V020` as (320, 20) degrees.
fn wind_range(t: &str) -> Option<(f32, f32)> {
    let (a, b) = t.split_once('V')?;
    let deg = |s: &str| {
        (s.len() == 3 && s.chars().all(|c| c.is_ascii_digit()))
            .then(|| s.parse::<f32>().ok())
            .flatten()
    };
    Some((deg(a)?, deg(b)?))
}

#[cfg(test)]
mod humidity_tests {
    use super::absolute_humidity;

    #[test]
    fn the_second_temp_value_is_the_dew_point() {
        // saturated air holds about 8.8 g/m³ at 9 °C, about 3.2 at -6 °C
        assert!((absolute_humidity(9.0, 9.0) - 8.8).abs() < 0.1);
        assert!((absolute_humidity(-6.0, -6.0) - 3.2).abs() < 0.1);
        // a dew point below zero is still some humidity, never less than none
        let snow = absolute_humidity(-6.0, -7.96);
        assert!(snow > 2.0 && snow < 3.0, "{snow}");
        let cfg = omsi_cfg::CfgFile::from_str("x.owt", "[temp]\r\n-6\r\n-7.96\r\n");
        let w = super::Weather::parse(&cfg);
        assert_eq!(w.temp, (-6.0, snow));
    }
}

#[cfg(test)]
mod owt_tests {
    use super::Weather;

    fn parse(text: &str) -> Weather {
        Weather::parse(&omsi_cfg::CfgFile::from_str("x.owt", text))
    }

    #[test]
    fn snow_switched_off_by_hand_leaves_bare_ground() {
        let natural = Weather {
            snow: true,
            snow_on_road: true,
            snow_lying: Some((1.0, 1.0)),
            ..Default::default()
        };
        let mut w = natural.clone();
        w.set_snow_on_road(false);
        assert_eq!((w.snow_cover(), w.road_snow_cover()), (1.0, 0.0));
        w.set_snow(false);
        assert_eq!((w.snow_cover(), w.road_snow_cover()), (0.0, 0.0));
        let mut thawing = Weather {
            snow: false,
            snow_lying: Some((0.5, 0.2)),
            ..natural
        };
        thawing.set_snow(false);
        assert_eq!(thawing.snow_cover(), 0.0);
    }

    #[test]
    fn a_short_precip_block_leaves_the_next_block_alone() {
        for separator in ["", "\r\n"] {
            let w = parse(&format!(
                "[precip]\r\n1\r\n120\r\n{separator}[groundwet]\r\n80\r\n255\r\n30\r\n"
            ));
            assert_eq!(w.precip, vec![1.0, 120.0, 0.0, 0.0, 0.0]);
            assert_eq!(w.ground_wet, [80.0, 255.0, 30.0]);
        }
        let w = parse("[precip]\r\n1\r\n120\r\n5\r\n[snow]\r\n");
        assert_eq!(w.precip, vec![1.0, 120.0, 5.0, 0.0, 0.0]);
        assert!(w.snow);
        let w = parse("[precip]\r\n0\r\n32\r\n0\r\n-2\r\n0\r\n\r\n[snow]\r\n");
        assert_eq!(w.precip, vec![0.0, 32.0, 0.0, -2.0, 0.0]);
        assert!(w.snow);
    }

    #[test]
    fn missing_blocks_and_no_visibility_read_as_omsi_reads_them() {
        let w = parse("[name]\r\nx\r\n");
        assert_eq!(w.fog, (50_000.0, 1.0));
        assert_eq!(w.clouds, ("-1".to_string(), 500.0));
        assert_eq!(w.precip, vec![0.0; 5]);
        let w = parse("[fog]\r\n0\r\n0.5\r\n");
        assert_eq!(w.fog, (100_000.0, 0.5));
    }
}

#[cfg(test)]
mod metar_tests {
    #[test]
    fn berlin_rain() {
        let w = super::from_metar(
            "EDDT",
            "EDDT 241250Z 23008KT 4000 -RA BKN012 OVC030 14/12 Q0997",
        );
        assert_eq!(w.wind.0, 230.0);
        assert!((w.wind.1 - 4.1).abs() < 0.1);
        assert_eq!(w.fog.0, 4000.0);
        assert_eq!(w.clouds.0, "Overcast 1");
        assert_eq!(w.precip[0], 1.0);
        assert_eq!(w.pressure, 997.0);
        assert_eq!(w.temp.0, 14.0);
        let c = super::from_metar(
            "EDDT",
            "EDDT 241250Z VRB02KT CAVOK M03/M09 Q1030 TEMPO 4000 -RA BKN009",
        );
        assert_eq!(c.clouds.0, "-1");
        assert_eq!(c.temp.0, -3.0);
        let s = super::from_metar(
            "EDDT",
            "EDDT 241250Z 30012G25KT 1200 +SN VV008 M02/M03 Q1005",
        );
        assert!(s.snow && s.precip[0] == 2.0 && s.fog.0 == 1200.0);
    }

    /// Thunder in a report is a storm, whatever the clouds: real reports of 7 December 2026.
    #[test]
    fn thunderstorms() {
        let near = |storm: Option<f32>, want: f32| storm.is_some_and(|s| (s - want).abs() < 0.01);
        // TS on its own: thunder heard, no rain at the station (the case the old guess
        // could never see); VCSH, showers nearby, is no thunder
        let sbbr = super::from_metar(
            "SBBR",
            "SBBR 071900Z 21006KT 130V250 9999 2500NE TS VCSH BKN030 FEW035CB BKN070 24/19 Q1016",
        );
        assert!(near(sbbr.storm, 0.65), "{:?}", sbbr.storm);
        assert_eq!(sbbr.precip[0], 0.0);
        // +TSRA: a heavy one, with rain
        let ycin = super::from_metar(
            "YCIN",
            "YCIN 071900Z AUTO 01009KT 6000 +TSRA SCT026 BKN047 BKN070 25/23 Q1012",
        );
        assert!(near(ycin.storm, 0.9), "{:?}", ycin.storm);
        assert_eq!(ycin.precip[0], 1.0);
        // -TSRA: a light one
        let light = super::from_metar(
            "EDDT",
            "EDDT 241250Z 23008KT 8000 -TSRA BKN030CB 18/15 Q1009",
        );
        assert!(near(light.storm, 0.4), "{:?}", light.storm);
        // VCTS: a storm in the vicinity, weak; the LTG after RMK is never read
        let kcrg = super::from_metar(
            "KCRG",
            "KCRG 071853Z AUTO 23013G20KT 10SM VCTS SCT030 SCT034 29/22 A2992 RMK AO2 LTG DSNT W AND NW SLP133 T02890222",
        );
        assert!(near(kcrg.storm, 0.25), "{:?}", kcrg.storm);
        assert_eq!(kcrg.precip[0], 0.0);
        // BECMG ... TSRA is a forecast: only the TS before it counts
        let seqm = super::from_metar(
            "SEQM",
            "SEQM 071900Z COR 35010KT 320V020 9999 TS VCSH BKN030CB SCT100 23/12 Q1023 BECMG AT1950 TSRA RMK A3022",
        );
        assert!(near(seqm.storm, 0.65), "{:?}", seqm.storm);
        // two groups: the strongest holds, whichever comes first
        let both = super::from_metar(
            "EDDT",
            "EDDT 241250Z 23008KT 3000 +TSRA VCTS BKN020CB 21/18 Q1004",
        );
        assert!(near(both.storm, 0.9), "{:?}", both.storm);
        // and a report without thunder says there is none (not "unknown")
        let berlin = super::from_metar(
            "EDDT",
            "EDDT 241250Z 23008KT 4000 -RA BKN012 OVC030 14/12 Q0997",
        );
        assert_eq!(berlin.storm, Some(0.0));
    }

    /// A preset weather cannot say whether there is a storm: the game guesses one from its clouds.
    #[test]
    fn an_owt_weather_names_no_storm() {
        let cfg = omsi_cfg::CfgFile::from_str("x.owt", "[precip]\r\n1\r\n200\r\n");
        assert_eq!(super::Weather::parse(&cfg).storm, None);
    }

    /// American reports give the sight in miles and fractions of a mile (real reports of
    /// 12 December 2026; the fraction was not read, and a snowfall in 1.2 km of sight came
    /// out as a clear day).
    #[test]
    fn visibility_in_fractions_of_a_mile() {
        let sight = |text: &str| super::from_metar("K", text).fog.0;
        let near = |m: f32, miles: f32| (m - miles * 1609.0).abs() < 1.0;
        let paga = sight("PAGA 121956Z AUTO 00000KT 3/4SM -SN BR BKN015 OVC022 M09/M11 A2912");
        assert!(near(paga, 0.75), "{paga}");
        // the whole miles a word of their own
        let pasa = sight("PASA 121956Z AUTO 34023G31KT 1 1/4SM -SN BR FEW006 OVC014 M11/M12 A2942");
        assert!(near(pasa, 1.25), "{pasa}");
        // less than a quarter of a mile
        let thick = sight("KXXX 121956Z 00000KT M1/4SM FG VV001 M01/M01 A2990");
        assert!(near(thick, 0.25), "{thick}");
        // more than six miles; and whole miles as before
        assert_eq!(
            sight("KXXX 121956Z 18005KT P6SM FEW250 20/10 A3001"),
            50_000.0
        );
        assert!(near(
            sight("KXXX 121956Z 18005KT 2SM BR OVC008 05/04 A2990"),
            2.0
        ));
        // the fraction is not taken for the temperature
        let k = super::from_metar(
            "KMKT",
            "KMKT 121956Z AUTO 31019G23KT 1/2SM SN FG OVC005 00/M01 A2959",
        );
        assert!(
            near(k.fog.0, 0.5) && k.temp.0 == 0.0,
            "{:?} {:?}",
            k.fog,
            k.temp
        );
    }

    /// Under a ceiling the clouds hang as low as its lowest broken or overcast layer.
    #[test]
    fn the_cloud_base_is_the_ceiling() {
        let ks25 = super::from_metar(
            "KS25",
            "KS25 121955Z AUTO 30024G31KT 1/2SM -SN BKN003 BKN016 OVC025 M07/M07 A2973",
        );
        assert_eq!(ks25.clouds.0, "Overcast 1");
        assert!(
            (ks25.clouds.1 - 3.0 * 30.48).abs() < 0.1,
            "{:?}",
            ks25.clouds
        );
        // a FEW below the ceiling is no ceiling
        let few = super::from_metar(
            "SBBR",
            "SBBR 071914Z 15010KT 9000 TSRA FEW012 BKN020 FEW025CB BKN070 22/19 Q1017",
        );
        assert!(
            (few.clouds.1 - 20.0 * 30.48).abs() < 0.1,
            "{:?}",
            few.clouds
        );
        // without a ceiling the densest layer's base, as before
        let open = super::from_metar(
            "EDDT",
            "EDDT 121950Z 24008KT 9999 FEW030 SCT045 12/06 Q1015",
        );
        assert_eq!(open.clouds.0, "Cumulus 2");
        assert!(
            (open.clouds.1 - 45.0 * 30.48).abs() < 0.1,
            "{:?}",
            open.clouds
        );
    }

    #[test]
    fn a_wind_group_that_is_not_ascii_is_passed_over() {
        let w = super::from_metar("EDDB", "EDDB 121150Z é€€KT 9999 12/08 Q1013");
        assert_eq!(w.fog.0, 50_000.0, "the rest of the report is read");
    }

    /// A variable wind (VRB) blows from the middle of the range the report gives, which
    /// may run over north (320V020: from 350); without a range its speed is all there is.
    #[test]
    fn a_variable_wind_takes_its_ranges_middle() {
        let r = super::from_metar(
            "EDDT",
            "EDDT 121950Z VRB03KT 320V020 9999 FEW030 12/06 Q1015",
        );
        assert!((r.wind.0 - 350.0).abs() < 0.1, "{:?}", r.wind);
        assert!((r.wind.1 - 3.0 * 0.514).abs() < 0.01, "{:?}", r.wind);
        let e = super::from_metar("EDDT", "EDDT 121950Z VRB04KT 060V120 9999 12/06 Q1015");
        assert!((e.wind.0 - 90.0).abs() < 0.1, "{:?}", e.wind);
        let kata = super::from_metar("KATA", "KATA 121955Z AUTO VRB05KT 9SM OVC023 A2983");
        assert!((kata.wind.1 - 5.0 * 0.514).abs() < 0.01, "{:?}", kata.wind);
        // a steady wind keeps its own direction, whatever range follows
        let s = super::from_metar(
            "SEQM",
            "SEQM 071900Z COR 35010KT 320V020 9999 BKN030 23/12 Q1023",
        );
        assert_eq!(s.wind.0, 350.0);
        let t = super::from_metar(
            "SBBR",
            "SBBR 071900Z 21006KT 130V250 9999 BKN030 24/19 Q1016",
        );
        assert_eq!(t.wind.0, 210.0);
    }
}
