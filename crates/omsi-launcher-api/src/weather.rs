//! The page's weather editor: a weather's values to set by hand, and the player's own weathers.

use super::*;

pub(super) const COMMANDS: [&str; 5] = [
    "metar_airports",
    "custom_weather",
    "custom_weather_text",
    "save_weather",
    "delete_weather",
];

pub(super) fn answer(cmd: &str, args: &Value) -> Answer {
    match cmd {
        "metar_airports" => metar_airports(),
        "custom_weather" => custom_weather(arg::<String>(args, "weather")?),
        "custom_weather_text" => custom_weather_text(arg::<Value>(args, "custom")?),
        "save_weather" => save_weather(
            arg::<String>(args, "name")?,
            arg::<Value>(args, "custom")?,
            arg::<Option<bool>>(args, "replace")?.unwrap_or(false),
        ),
        _ => delete_weather(arg::<String>(args, "file")?),
    }
}

/// The airports whose METAR the current weather can take (OMSI's `Weather/ICAO.txt`).
pub(crate) fn metar_airports() -> Answer {
    let root = core::root_dir().map_err(err)?;
    Ok(json!(core::metar_airports(&root)))
}

fn custom_weather(weather: String) -> Answer {
    let c = core::custom_weather(&weather).map_err(err)?;
    Ok(json!({
        "visibility_m": c.visibility_m, "brightness": c.brightness, "wind_dir": c.wind_dir, "wind_speed": c.wind_speed, "temp_c": c.temp_c, "humidity": c.humidity, "pressure": c.pressure,
        "cloud_cover": c.cloud_cover, "cloud_base_m": c.cloud_base_m, "precip": c.precip, "precip_intensity": c.precip_intensity, "road_wetness": c.road_wetness, "snow_cover": c.snow_cover, "snow_on_road": c.snow_on_road,
    }))
}

fn custom_weather_text(w: Value) -> Answer {
    Ok(json!(custom_of(&w).encode()))
}

/// The player's own weather `name`: `{file}`, or `{exists}` when there is one of that name
/// already and `replace` is not set.
fn save_weather(name: String, custom: Value, replace: bool) -> Answer {
    let file = core::save_weather(&name, &custom_of(&custom), replace).map_err(err)?;
    Ok(json!({ "file": file, "exists": file.is_none() }))
}

fn delete_weather(file: String) -> Answer {
    Ok(json!(core::delete_weather(&file).map_err(err)?))
}

fn custom_of(w: &Value) -> core::CustomWeather {
    let d = core::CustomWeather::default();
    let n = |k: &str, or: f32| w.get(k).and_then(Value::as_f64).map_or(or, |x| x as f32);
    let on = |k: &str| w.get(k).and_then(Value::as_bool).unwrap_or(false);
    core::CustomWeather {
        visibility_m: n("visibility_m", d.visibility_m),
        brightness: n("brightness", d.brightness),
        wind_dir: n("wind_dir", d.wind_dir),
        wind_speed: n("wind_speed", d.wind_speed),
        temp_c: n("temp_c", d.temp_c),
        humidity: n("humidity", d.humidity),
        pressure: n("pressure", d.pressure),
        cloud_cover: n("cloud_cover", d.cloud_cover),
        cloud_base_m: n("cloud_base_m", d.cloud_base_m),
        precip: n("precip", d.precip as f32).round() as i32,
        precip_intensity: n("precip_intensity", d.precip_intensity),
        road_wetness: n("road_wetness", d.road_wetness),
        snow_cover: on("snow_cover"),
        snow_on_road: on("snow_on_road"),
        snow_lying: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weather_edited_on_the_page_keeps_every_value() {
        let mut w = custom_weather("custom:vis=800;t=-5;pt=2;pi=200;cb=900;p=990".into()).unwrap();
        w["wind_speed"] = json!(12.5);
        w["precip"] = json!(1);
        w["snow_on_road"] = json!(true);
        let text = custom_weather_text(w).unwrap();
        let back = core::CustomWeather::parse(text.as_str().unwrap()).unwrap();
        let want = core::CustomWeather {
            visibility_m: 800.0,
            temp_c: -5.0,
            precip: 1,
            precip_intensity: 200.0,
            cloud_base_m: 900.0,
            pressure: 990.0,
            wind_speed: 12.5,
            snow_on_road: true,
            ..Default::default()
        };
        assert_eq!(back, want);
    }
}
