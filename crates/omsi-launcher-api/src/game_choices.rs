//! What the Controls and Settings pages ask of the game itself: its app shortcuts, and the
//! choices and checks only it knows.

use super::{Answer, Platform, arg, err, weather::metar_airports};
use cpal::traits::{DeviceTrait, HostTrait};
use serde_json::{Value, json};
use std::time::Duration;

pub fn answer(cmd: &str, args: &Value, p: &dyn Platform) -> Answer {
    match cmd {
        "app_shortcuts" => app_shortcuts(p, args),
        "setting_choices" => setting_choices(p, arg(args, "key")?),
        _ => ws_host(p, arg(args, "text")?),
    }
}

fn app_shortcuts(p: &dyn Platform, args: &Value) -> Answer {
    let req = json!({
        "cmd": "app_shortcuts",
        "text": arg::<String>(args, "text")?,
        "shortcut": arg::<Option<String>>(args, "shortcut")?,
        "key": arg::<Option<[i32; 2]>>(args, "key")?,
    });
    let (_, body) = p.renderer(req, Duration::from_secs(30))?;
    let v: Value = serde_json::from_slice(&body).map_err(err)?;
    match v["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// The choices of a setting only this computer knows: `[[value, label], ...]`.
fn setting_choices(p: &dyn Platform, key: String) -> Answer {
    if key == "metar_station" {
        return metar_airports();
    }
    if key == "audio_output" {
        let devices: Vec<(String, String)> = cpal::default_host()
            .output_devices()
            .into_iter()
            .flatten()
            .filter_map(|device| {
                Some((
                    device.id().ok()?.to_string(),
                    device.description().ok()?.name().to_string(),
                ))
            })
            .collect();
        return Ok(json!(devices));
    }
    let req = json!({ "cmd": "setting_choices", "key": key });
    let (_, body) = p.renderer(req, Duration::from_secs(30))?;
    serde_json::from_slice(&body).map_err(err)
}

/// The host of a `wss://` address or a host name a plugin may connect to, as the game keeps it.
fn ws_host(p: &dyn Platform, text: String) -> Answer {
    let (head, _) = p.renderer(
        json!({ "cmd": "ws_host", "text": text }),
        Duration::from_secs(30),
    )?;
    Ok(head["host"].clone())
}
