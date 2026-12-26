use crate::{Result, content_path};
use anyhow::{Context, anyhow};
pub use omsi_content::weather_choice::CustomWeather;

pub fn custom_weather(choice: &str) -> Result<CustomWeather> {
    let choice = choice.trim();
    if let Some(c) = CustomWeather::parse(choice) {
        return Ok(c);
    }
    if !choice.to_ascii_lowercase().ends_with(".owt") {
        return Err(anyhow!(crate::i18n::trf(
            "{choice} is no weather file",
            &[("choice", &choice)]
        )));
    }
    let w = omsi_content::weather::Weather::load(&content_path(choice)?)
        .with_context(|| format!("reading {choice}"))?;
    Ok(omsi_content::own_weather::values(&w))
}

/// Keep `custom` as a weather of the player's own called `name`; None when they have one of
/// that name already and `replace` does not say to put this one in its place.
pub fn save_weather(name: &str, custom: &CustomWeather, replace: bool) -> Result<Option<String>> {
    use omsi_content::own_weather::{SaveError, save};
    let dir = crate::content_dir().context("no content folder")?;
    let said = |text: &str| anyhow!(crate::i18n::trf(text, &[("name", &name.trim())]));
    match save(&dir, name, custom, replace) {
        Ok(file) => Ok(Some(file)),
        Err(SaveError::Exists) => Ok(None),
        Err(SaveError::Name) => Err(said("\"{name}\" cannot be the name of a weather")),
        Err(SaveError::Installed) => Err(said(
            "An installed weather is called \"{name}\": choose another name",
        )),
        Err(SaveError::Io(e)) => Err(anyhow!(crate::i18n::trf(
            "The weather could not be saved: {e}",
            &[("e", &e)]
        ))),
    }
}

/// Delete a weather the player saved; false for any other file.
pub fn delete_weather(file: &str) -> Result<bool> {
    let dir = crate::content_dir().context("no content folder")?;
    Ok(omsi_content::own_weather::delete(&dir, file)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duty, duty_args_for_root};
    use std::path::Path;

    #[test]
    fn a_custom_weather_reaches_the_game_as_it_was_set() {
        let set = CustomWeather {
            visibility_m: 800.0,
            wind_speed: 12.5,
            temp_c: -5.0,
            precip: 2,
            precip_intensity: 200.0,
            road_wetness: 0.4,
            snow_cover: true,
            snow_on_road: true,
            ..Default::default()
        };
        let d = Duty {
            map: "maps/x/global.cfg".into(),
            bus: "Vehicles/x.bus".into(),
            time: "09:00".into(),
            weather: Some(set.encode()),
            ..Default::default()
        };
        let a = duty_args_for_root(&d, Path::new("test-omsi")).unwrap();
        let k = a.iter().position(|x| x == "--weather").unwrap();
        assert_eq!(CustomWeather::parse(&a[k + 1]), Some(set.clone()));
        assert_eq!(custom_weather(&a[k + 1]).unwrap(), set);
        assert_eq!(custom_weather("custom:").unwrap(), CustomWeather::default());
        assert!(custom_weather("cycle").is_err());
    }
}
