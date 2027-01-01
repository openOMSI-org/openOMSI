//! The player's own weathers: a hand-set weather (`CustomWeather`) kept under a name, as OMSI
//! 2's weather dialog does ("<Save current weather>"). Each is an ordinary `.owt` in the
//! content folder's `Weather` folder, so every list that shows weathers shows it; OMSI 2's own
//! folder is never written to. The file carries one block more, [`MARK`], which OMSI 2 passes
//! over: it holds the exact cloud cover (an `.owt` has five kinds of cloud only) and tells the
//! player's own weathers, which may be replaced and deleted, from installed ones.

use crate::weather::Weather;
use crate::weather_choice::{CLOUD_KINDS, CustomWeather, absolute_humidity, cloud_kind_nearest};
use std::path::{Path, PathBuf};

/// The keyword of the block of a weather made here: the cloud cover, 0 to 1.
pub const MARK: &str = "openomsi_own_weather";

/// The longest name, in characters.
pub const NAME_MAX: usize = 60;

#[derive(Debug)]
pub enum SaveError {
    /// Nothing is left of the name that a file can be called.
    Name,
    /// An own weather has the name; `replace` was not asked for.
    Exists,
    /// An installed weather has the name, which is not replaced.
    Installed,
    Io(std::io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Name => f.write_str("no name for a file"),
            SaveError::Exists => f.write_str("there is one of this name"),
            SaveError::Installed => f.write_str("an installed one has this name"),
            SaveError::Io(e) => e.fmt(f),
        }
    }
}

/// `name` as a file can be called on every system, or None: no path, no letters Windows
/// refuses, none of its device names, no `#` in front (OMSI's mark of a stock weather, which
/// the lists leave out).
pub fn clean_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*[]"#.contains(*c))
        .collect();
    let short: String = kept
        .trim_matches(|c: char| c == ' ' || c == '.' || c == '#')
        .chars()
        .take(NAME_MAX)
        .collect();
    let name = short.trim_end_matches([' ', '.']);
    let device = name.split('.').next().unwrap_or("").trim().to_uppercase();
    let numbered = |p: &str| {
        device
            .strip_prefix(p)
            .is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
    };
    if name.is_empty()
        || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT")
    {
        return None;
    }
    Some(name.to_string())
}

/// The `.owt` text of `c`.
fn text(name: &str, c: &CustomWeather) -> String {
    let mut c = c.clone();
    c.normalize();
    // (dry air has no dew point: one percent is as dry as a weather gets here)
    let humidity = absolute_humidity(c.temp_c, c.humidity.max(1.0));
    let dew = crate::weather::dew_point(c.temp_c, humidity);
    let base = c.cloud_base_m;
    let kind = CLOUD_KINDS[cloud_kind_nearest(c.cloud_cover)].id;
    let mut lines: Vec<String> = Vec::new();
    let mut block = |key: &str, values: &[String]| {
        lines.push(format!("[{key}]"));
        lines.extend_from_slice(values);
        lines.push(String::new());
    };
    let n = |v: f32| format!("{v}");
    block("name", &[name.to_string()]);
    block("fog", &[n(c.visibility_m), n(1.0)]);
    block("wind", &[n(c.wind_dir), n(c.wind_speed)]);
    block("temp", &[n(c.temp_c), n(dew)]);
    block("press", &[n(c.pressure)]);
    block("clouds", &[kind.to_string(), n(base)]);
    block(
        "precip",
        &[
            c.precip.to_string(),
            n(c.precip_intensity),
            n(0.0),
            n(0.0),
            n(0.0),
        ],
    );
    block("groundwet", &[n(c.road_wetness * 255.0), n(0.0), n(0.0)]);
    if c.snow_cover {
        block("snow", &[]);
    }
    if c.snow_on_road {
        block("snowOnRoad", &[]);
    }
    block(MARK, &[n(c.cloud_cover)]);
    lines.join("\r\n")
}

/// The weather file called `name` in any content folder.
fn installed(name: &str) -> Option<PathBuf> {
    omsi_cfg::find_in_roots(&format!("Weather/{name}.owt")).map(|x| x.1)
}

/// The weather file called `name` in the folder `dir`, in any spelling (a folder that tells
/// `Rain.owt` from `rain.owt` would show two weathers where Windows has one).
fn in_folder(dir: &Path, name: &str) -> Option<PathBuf> {
    let want = format!("{name}.owt").to_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == want)
        })
}

/// Whether the file is a weather saved here.
fn is_own(path: &Path) -> bool {
    Weather::load(path).is_ok_and(|w| w.own)
}

/// Keep `c` as the weather `name` in the content folder `content`, and answer the file as a
/// weather is chosen (`Weather/<name>.owt`). An own weather of that name is only replaced
/// with `replace`, an installed one never.
pub fn save(
    content: &Path,
    name: &str,
    c: &CustomWeather,
    replace: bool,
) -> Result<String, SaveError> {
    let name = clean_name(name).ok_or(SaveError::Name)?;
    let dir = content.join("Weather");
    let mut to = dir.join(format!("{name}.owt"));
    if let Some(there) = in_folder(&dir, &name) {
        if !is_own(&there) {
            return Err(SaveError::Installed);
        }
        if !replace {
            return Err(SaveError::Exists);
        }
        // (the same file however its name is spelt: "Rain" replaces "rain")
        to = there;
    } else if installed(&name).is_some() {
        return Err(SaveError::Installed);
    }
    std::fs::create_dir_all(&dir).map_err(SaveError::Io)?;
    // (beside it and then in its place: a full disk leaves the old one as it was)
    let part = to.with_extension("owt-part");
    std::fs::write(&part, text(&name, c))
        .and_then(|()| std::fs::rename(&part, &to))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            SaveError::Io(e)
        })?;
    // (what the folders hold is kept: the new file would not be found until the next start)
    omsi_cfg::content_changed();
    let file = to.file_name().unwrap_or_default().to_string_lossy();
    Ok(format!("Weather/{file}"))
}

/// Delete the own weather `file` (`Weather/<name>.owt`); false when it is none of the
/// player's own in `content`.
pub fn delete(content: &Path, file: &str) -> std::io::Result<bool> {
    let file = file.replace('\\', "/");
    let Some(name) = file.strip_prefix("Weather/").filter(|n| !n.contains('/')) else {
        return Ok(false);
    };
    let path = content.join("Weather").join(name);
    let weather = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("owt"));
    if !weather || !is_own(&path) {
        return Ok(false);
    }
    std::fs::remove_file(&path)?;
    omsi_cfg::content_changed();
    Ok(true)
}

/// The first of "`base` 1", "`base` 2", ... that no weather has.
pub fn free_name(content: &Path, base: &str) -> String {
    (1..)
        .map(|n| format!("{base} {n}"))
        .find(|name| {
            installed(name).is_none() && in_folder(&content.join("Weather"), name).is_none()
        })
        .unwrap_or_default()
}

/// The weather `choice` as other players' machines can read it: an own weather exists on this
/// one only and is told by its values (`custom:...`), everything else as it is chosen.
pub fn told(choice: &str) -> String {
    let file = choice.trim();
    if !file.to_ascii_lowercase().ends_with(".owt") {
        return choice.to_string();
    }
    let own = omsi_cfg::find_in_roots(file)
        .and_then(|(_, path)| Weather::load(&path).ok())
        .filter(|w| w.own);
    match own {
        Some(w) => values(&w).encode(),
        None => choice.to_string(),
    }
}

/// The values of a weather file, as a hand-set weather.
pub fn values(w: &Weather) -> CustomWeather {
    CustomWeather::from_weather(w, 1.0, (w.ground_wet[0] / 255.0).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("omsi_own_weather_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn storm() -> CustomWeather {
        CustomWeather {
            visibility_m: 850.0,
            wind_dir: 235.0,
            wind_speed: 14.5,
            temp_c: -3.0,
            humidity: 88.0,
            pressure: 991.0,
            cloud_cover: 0.62,
            cloud_base_m: 420.0,
            precip: 2,
            precip_intensity: 190.0,
            road_wetness: 0.4,
            snow_cover: true,
            snow_on_road: true,
            snow_lying: None,
            brightness: 1.0,
        }
    }

    /// Every value comes back from the file as it was set, in frost and heat, dry and wet.
    #[test]
    fn a_saved_weather_comes_back_as_it_was_set() {
        let dir = folder("round");
        let mut all = vec![storm(), CustomWeather::default()];
        for (temp_c, humidity) in [
            (-40.0, 100.0),
            (-0.5, 30.0),
            (0.0, 60.0),
            (35.0, 12.0),
            (50.0, 1.0),
        ] {
            all.push(CustomWeather {
                temp_c,
                humidity,
                ..storm()
            });
        }
        for (i, set) in all.iter().enumerate() {
            let file = save(&dir, &format!("w{i}"), set, false).unwrap();
            let w = Weather::load(&dir.join(&file)).unwrap();
            assert!(w.own, "{file}");
            assert_eq!(w.name, format!("w{i}"));
            let back = values(&w);
            assert!(
                (back.humidity - set.humidity).abs() < 0.1,
                "{back:?} {set:?}"
            );
            assert_eq!(
                CustomWeather {
                    humidity: set.humidity,
                    ..back
                },
                *set
            );
            // (and the game's own reading of the values is the hand-set weather's)
            let hand = set.to_weather();
            assert!(
                (w.temp.1 - hand.temp.1).abs() < 0.01,
                "{:?} {:?}",
                w.temp,
                hand.temp
            );
            assert_eq!(
                (w.fog, w.wind, &w.clouds),
                (hand.fog, hand.wind, &hand.clouds)
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// OMSI 2's blocks stand in the file as its own weathers have them.
    #[test]
    fn the_file_is_a_weather_omsi_2_reads() {
        let t = text("Sturm", &storm());
        for block in [
            "[name]\r\nSturm\r\n",
            "[fog]\r\n850\r\n1\r\n",
            "[wind]\r\n235\r\n14.5\r\n",
            "[press]\r\n991\r\n",
            "[clouds]\r\nCumulus 2\r\n420\r\n",
            "[precip]\r\n2\r\n190\r\n0\r\n0\r\n0\r\n",
            "[groundwet]\r\n102\r\n0\r\n0\r\n",
            "[snow]\r\n",
            "[snowOnRoad]\r\n",
        ] {
            assert!(t.contains(block), "{block:?} in {t}");
        }
        assert!(text("x", &CustomWeather::default()).contains("[clouds]\r\n-1\r\n"));
    }

    #[test]
    fn names_are_safe_on_every_system() {
        assert_eq!(
            clean_name("  Chuva à noite. ").as_deref(),
            Some("Chuva à noite")
        );
        assert_eq!(clean_name("../../x\\y:z").as_deref(), Some("xyz"));
        assert_eq!(clean_name("#CAVOK").as_deref(), Some("CAVOK"));
        assert_eq!(clean_name("Гроза").as_deref(), Some("Гроза"));
        assert_eq!(
            clean_name(&"a".repeat(200)).map(|n| n.len()),
            Some(NAME_MAX)
        );
        for bad in ["", " . ", "???", "con", "NUL.x", "com1", "Lpt9"] {
            assert_eq!(clean_name(bad), None, "{bad}");
        }
        assert!(clean_name("Contra").is_some() && clean_name("COM10").is_some());
    }

    /// Names in other alphabets stand in the file and come back.
    #[test]
    fn a_name_in_another_alphabet_comes_back() {
        let dir = folder("names");
        for name in ["Gewitter über Köln", "Chuva à noite", "Гроза", "雷雨"] {
            let file = save(&dir, name, &storm(), false).unwrap();
            assert_eq!(file, format!("Weather/{name}.owt"));
            assert_eq!(Weather::load(&dir.join(&file)).unwrap().name, name);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_own_weather_is_replaced_on_demand_and_an_installed_one_never() {
        let dir = folder("replace");
        let file = save(&dir, "Storm", &storm(), false).unwrap();
        let calm = CustomWeather::default();
        assert!(matches!(
            save(&dir, "Storm", &calm, false),
            Err(SaveError::Exists)
        ));
        assert_eq!(save(&dir, "Storm", &calm, true).unwrap(), file);
        assert_eq!(
            values(&Weather::load(&dir.join(&file)).unwrap()).visibility_m,
            50_000.0
        );
        assert_eq!(save(&dir, "STORM", &calm, true).unwrap(), file, "one file");
        // a mod's weather in the same folder
        let mods = dir.join("Weather/Mod.owt");
        std::fs::write(&mods, "[fog]\r\n100\r\n1\r\n").unwrap();
        assert!(matches!(
            save(&dir, "Mod", &calm, true),
            Err(SaveError::Installed)
        ));
        assert!(!delete(&dir, "Weather/Mod.owt").unwrap());
        assert!(mods.exists());
        assert_eq!(free_name(&dir, "Storm"), "Storm 1");
        // nothing outside the folder, and nothing but weathers
        assert!(!delete(&dir, "../Weather/Storm.owt").unwrap());
        assert!(!delete(&dir, "Weather/../Weather/Storm.owt").unwrap());
        assert!(delete(&dir, &file).unwrap());
        assert!(!dir.join(&file).exists() && !delete(&dir, &file).unwrap());
        let left = std::fs::read_dir(dir.join("Weather")).unwrap().count();
        assert_eq!(left, 1, "no part file stays behind");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_an_own_weather_is_told_by_its_values() {
        let dir = folder("told");
        omsi_cfg::add_content_root(dir.clone());
        let file = save(&dir, "Own weather to tell", &storm(), false).unwrap();
        std::fs::write(
            dir.join("Weather/Installed to tell.owt"),
            "[fog]\r\n100\r\n1\r\n",
        )
        .unwrap();
        assert_eq!(CustomWeather::parse(&told(&file)), Some(storm()));
        assert_eq!(told(&file.replace('/', "\\")), told(&file));
        assert_eq!(
            told("Weather/Installed to tell.owt"),
            "Weather/Installed to tell.owt"
        );
        assert!(delete(&dir, &file).unwrap());
        assert_eq!(told(&file), file, "gone");
        omsi_cfg::remove_content_root(&dir);
        std::fs::remove_dir_all(&dir).ok();
        for same in [
            "",
            "natural",
            "metar:EDDB",
            "custom:vis=800",
            "Weather/none.owt",
        ] {
            assert_eq!(told(same), same);
        }
    }
}
