//! The game's variables and commands in the developer tools: every setting (`s.<key>`, as
//! the settings file spells it), the time and the weather (through the plugin API's own
//! functions, so the same rules hold: a LAN client or a weather station keeps them), the
//! window and the device the game pretends to be. The tools ask; the game carries it out
//! here and publishes what it has now.

use omsi_devtools::DevTools;
use omsi_devtools::vars::{APP, Complete, Kind};
use omsi_plugin as op;

use crate::App;
use crate::plugin_io::world as pworld;
use crate::settings::Settings;

/// Settings not offered (not one value: the shortcuts, the file's version).
const SKIP: [&str; 2] = ["version", "shortcuts"];

/// Sliders for the settings that have a sensible range (else a number field).
const RANGES: [(&str, f64, f64, f64); 9] = [
    ("brightness", 0.2, 3.0, 0.05),
    ("night_brightness", -1.0, 1.0, 0.05),
    ("render_scale", 0.0, 2.0, 0.05),
    ("fov", 0.0, 120.0, 1.0),
    ("ui_scale", 0.5, 2.5, 0.05),
    ("ui_opacity", 0.0, 1.0, 0.05),
    ("road_glare", 0.0, 3.0, 0.05),
    ("traffic_headlights", 0.0, 3.0, 0.05),
    ("driving_motion_blur_intensity", 0.0, 1.0, 0.05),
];

/// The `perf_overlay` setting last seen: the options page's performance details are the
/// tools' readout (`perf.hud`), set when the setting changes.
static HUD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The settings the tools changed since they started, for `settings save`.
static CHANGED: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// `key=value` lines of the settings file.
fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
}

fn value_in<'t>(text: &'t str, key: &str) -> Option<&'t str> {
    pairs(text).find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// What a setting takes, found by trying values on a copy of the settings: a switch keeps
/// only 0 and 1, a number keeps 7.
fn kind_of(base: &str, key: &str, value: &str) -> Kind {
    let probe = |v: &str| {
        let s = Settings::from_text(&format!("{base}{key}={v}\n")).to_text();
        value_in(&s, key).map(str::to_string)
    };
    if let Some(r) = RANGES.iter().find(|r| r.0 == key) {
        return Kind::Float {
            min: r.1,
            max: r.2,
            step: r.3,
        };
    }
    let seven = probe("7");
    if matches!(value, "0" | "1")
        && seven.as_deref() != Some("7")
        && probe("1").as_deref() == Some("1")
    {
        return Kind::Bool;
    }
    if value.parse::<f64>().is_ok() && seven.as_deref() == Some("7") {
        return if value.contains('.') || probe("7.5").as_deref() == Some("7.5") {
            Kind::Float {
                min: -1.0e9,
                max: 1.0e9,
                step: 0.0,
            }
        } else {
            Kind::Int {
                min: -1_000_000_000,
                max: 1_000_000_000,
            }
        };
    }
    Kind::Text
}

fn float(min: f64, max: f64, step: f64) -> Kind {
    Kind::Float { min, max, step }
}

fn options(list: &[&str]) -> Kind {
    Kind::Enum(list.iter().map(|s| s.to_string()).collect())
}

/// The game's variables and commands, defined when the tools are made.
pub(super) fn define(app: &App, d: &mut DevTools) {
    let v = &mut d.vars;
    let text = app.settings.to_text();
    for (key, value) in pairs(&text) {
        if SKIP.contains(&key) {
            continue;
        }
        let name = format!("s.{key}");
        let help =
            format!("The setting {key} (at once where the game can; settings save keeps it).");
        v.define(&name, kind_of(&text, key, value), value, APP, &help);
        v.publish(&name, value);
    }
    v.define(
        "time",
        Kind::Text,
        "12:00:00",
        APP,
        "The game's time of day (HH:MM or HH:MM:SS).",
    );
    v.define(
        "date",
        Kind::Text,
        "2000-01-01",
        APP,
        "The game's date (YYYY-MM-DD).",
    );
    v.define(
        "time.speed",
        float(1.0, 30.0, 0.5),
        "1",
        APP,
        "How fast the game's clock runs (1: real time).",
    );
    v.bool_var("pause", false, APP, "The game paused.");
    let mut presets = vec!["none".to_string()];
    presets.extend(pworld::presets().into_iter().map(|(file, _)| file));
    v.define(
        "weather.preset",
        Kind::Enum(presets),
        "none",
        APP,
        "A weather file of the game's (none: the weather as set).",
    );
    v.define(
        "weather.visibility",
        float(10.0, 50000.0, 10.0),
        "20000",
        APP,
        "How far one sees (m).",
    );
    v.define(
        "weather.clouds",
        Kind::Text,
        "",
        APP,
        "The clouds' texture (a file of Texture/Clouds).",
    );
    v.define(
        "weather.cloud_base",
        float(0.0, 5000.0, 10.0),
        "1000",
        APP,
        "The clouds' height (m).",
    );
    v.define(
        "weather.precip",
        options(&["none", "rain", "snow"]),
        "none",
        APP,
        "Rain or snow.",
    );
    v.define(
        "weather.precip_rate",
        float(0.0, 1.0, 0.01),
        "0",
        APP,
        "How much of it (0..1).",
    );
    v.define(
        "weather.temp",
        float(-40.0, 50.0, 0.5),
        "15",
        APP,
        "The temperature (C).",
    );
    v.define(
        "weather.pressure",
        float(900.0, 1100.0, 1.0),
        "1013",
        APP,
        "The air pressure (hPa).",
    );
    v.define(
        "weather.wind",
        float(0.0, 40.0, 0.5),
        "0",
        APP,
        "The wind's speed (m/s).",
    );
    v.define(
        "weather.wind_dir",
        float(0.0, 359.0, 1.0),
        "0",
        APP,
        "Where the wind comes from (degrees).",
    );
    v.define(
        "weather.wetness",
        float(0.0, 1.0, 0.01),
        "0",
        APP,
        "How wet the roads are (0..1).",
    );
    v.bool_var("weather.snow", false, APP, "Snow on the ground.");
    v.bool_var("weather.snow_road", false, APP, "Snow on the roads.");
    v.define(
        "window",
        Kind::Text,
        "1280x720",
        APP,
        "The window's size in points (WxH).",
    );
    v.define(
        "device.touch",
        options(&["auto", "on", "off"]),
        "auto",
        APP,
        "The on-screen touch controls (auto: as the device has them).",
    );
    v.define(
        "device.profile",
        options(&["desktop", "phone", "tablet"]),
        "desktop",
        APP,
        "Pretend to be a phone or a tablet: the touch controls and a window of its shape.",
    );
    let mut c = |name: &str, usage: &str, complete: Complete, help: &str| {
        v.command(name, usage, true, complete, help)
    };
    c(
        "reload",
        "paths|sound|bus|model|const",
        Complete::Options(
            ["paths", "sound", "bus", "model", "const"]
                .map(String::from)
                .to_vec(),
        ),
        "Read a file of the player's bus again; the bus takes it over as it drives.",
    );
    c(
        "settings",
        "save",
        Complete::Options(vec!["save".into()]),
        "Keep the settings the tools changed in the settings file.",
    );
    c(
        "input",
        "<input script line>",
        Complete::Nothing,
        "Run a line of an OMSI_INPUT script (key, click, move, shot ...).",
    );
    c(
        "weather.presets",
        "",
        Complete::Nothing,
        "The weather files there are.",
    );
    // what the game says of itself in the system widget
    let s = &d.sys;
    s.set("Build", "Version", omsi_platform::VERSION);
    s.set("Build", "Commit and date", omsi_platform::BUILD);
    s.set("System", "Name", crate::applog::os_version());
    let adapter = omsi_render::ADAPTER_INFO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(a) = adapter {
        s.set("GPU", "Adapter", a.name.clone());
        s.set("GPU", "Backend", format!("{:?}", a.backend));
        s.set("GPU", "Type", format!("{:?}", a.device_type));
        s.set(
            "GPU",
            "Vendor and device",
            format!("{:04x}:{:04x}", a.vendor, a.device),
        );
        s.set(
            "GPU",
            "Driver",
            format!("{} {}", a.driver, a.driver_info).trim().to_string(),
        );
    }
    if let Some(m) = app.window.as_ref().and_then(|w| w.current_monitor()) {
        let size = m.size();
        s.set("Display", "Monitor", m.name().unwrap_or_default());
        s.set(
            "Display",
            "Size (pixels)",
            format!("{}x{}", size.width, size.height),
        );
        s.set("Display", "Scale", format!("{:.2}", m.scale_factor()));
        if let Some(mhz) = m.refresh_rate_millihertz() {
            s.set(
                "Display",
                "Refresh rate",
                format!("{:.1} Hz", mhz as f64 / 1000.0),
            );
        }
    }
}

fn hms(t: f64) -> String {
    let t = t.rem_euclid(86400.0) as u32;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

/// What the game has now, into the variables (twice a second).
pub(super) fn publish(app: &mut App) {
    let text = app.settings.to_text();
    let c = pworld::clock(app);
    let weather = pworld::weather(app);
    let speed = app.time_speed();
    let paused = app.paused;
    let window = app.window.as_ref().map(|w| {
        let s = w.inner_size().to_logical::<f64>(w.scale_factor());
        format!("{:.0}x{:.0}", s.width, s.height)
    });
    let hud = app.settings.perf_overlay.clone();
    let Some(d) = app.devtools.as_deref_mut() else {
        return;
    };
    let v = &mut d.vars;
    for (key, value) in pairs(&text) {
        v.publish(&format!("s.{key}"), value);
    }
    let mut last = HUD.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_deref() != Some(hud.as_str()) {
        // (at the start only a readout the settings ask for: else the tools' own stays)
        if last.is_some() || hud != "off" {
            let _ = v.set("perf.hud", &hud);
        }
        *last = Some(hud);
    }
    drop(last);
    v.publish("time", &hms(c.time));
    v.publish(
        "date",
        &format!("{:04}-{:02}-{:02}", c.year, c.month, c.day),
    );
    v.publish("time.speed", &omsi_devtools::vars::fmt_float(speed));
    v.publish("pause", if paused { "1" } else { "0" });
    if let Some(w) = weather {
        // (as many decimals as the value needs: the weather's own floats carry noise)
        let f = |x: f32, decimals: i32| {
            let k = 10f64.powi(decimals);
            omsi_devtools::vars::fmt_float((x as f64 * k).round() / k)
        };
        v.publish("weather.visibility", &f(w.visibility_m, 0));
        v.publish("weather.clouds", &w.clouds);
        v.publish("weather.cloud_base", &f(w.cloud_base_m, 0));
        v.publish(
            "weather.precip",
            ["none", "rain", "snow"][w.precip_kind.clamp(0, 2) as usize],
        );
        v.publish("weather.precip_rate", &f(w.precip_rate, 2));
        v.publish("weather.temp", &f(w.temperature, 1));
        v.publish("weather.pressure", &f(w.pressure, 0));
        v.publish("weather.wind", &f(w.wind_ms, 1));
        v.publish("weather.wind_dir", &f(w.wind_dir, 0));
        v.publish("weather.wetness", &f(w.wetness, 2));
        v.publish("weather.snow", if w.snow_cover { "1" } else { "0" });
        v.publish("weather.snow_road", if w.snow_on_road { "1" } else { "0" });
    }
    if let Some(w) = window {
        v.publish("window", &w);
    }
}

fn say(app: &mut App, text: &str) {
    if let Some(d) = app.devtools.as_deref_mut() {
        d.say(text);
    }
}

fn fail(text: &str) {
    omsi_devtools::logbus::push(omsi_devtools::logbus::Level::Error, "devtools", text);
}

/// A variable of the game's set from the tools.
pub(super) fn change(app: &mut App, name: &str, value: &str) {
    let num = || value.parse::<f32>().unwrap_or(0.0);
    let on = value == "1";
    let r: Result<(), String> = match name {
        n if n.starts_with("s.") => set_setting(app, &n[2..], value),
        "time" => {
            let mut it = value.split(':').map(|x| x.trim().parse::<f64>());
            match (it.next(), it.next(), it.next()) {
                (Some(Ok(h)), Some(Ok(m)), s) => {
                    let secs = h * 3600.0 + m * 60.0 + s.and_then(Result::ok).unwrap_or(0.0);
                    if pworld::set_time(app, secs) {
                        Ok(())
                    } else {
                        Err("the time cannot be set now (LAN, real time)".into())
                    }
                }
                _ => Err(format!("time: HH:MM or HH:MM:SS, not {value}")),
            }
        }
        "date" => {
            let mut it = value
                .split('-')
                .map(|x| x.trim().parse::<i32>().unwrap_or(0));
            let (y, m, dd) = (
                it.next().unwrap_or(0),
                it.next().unwrap_or(0),
                it.next().unwrap_or(0),
            );
            if !(1..=12).contains(&m) || !(1..=31).contains(&dd) {
                Err(format!("date: YYYY-MM-DD, not {value}"))
            } else if pworld::set_date(app, y, m as u32, dd as u32) {
                Ok(())
            } else {
                Err("the date cannot be set now (LAN, real time)".into())
            }
        }
        "time.speed" if app.net.lan.is_some() || app.real_time_locked() => {
            Err("the clock's speed is fixed now (LAN, real time)".into())
        }
        "time.speed" => {
            app.settings.time_speed = (num() as f64).clamp(1.0, 30.0);
            Ok(())
        }
        "pause" => {
            if app.paused != on {
                app.toggle_pause();
            }
            Ok(())
        }
        "weather.preset" => pworld::set_preset(app, (value != "none").then_some(value), 0.0),
        "weather.visibility" => pworld::set_weather(
            app,
            &op::WeatherChange {
                visibility_m: Some(num()),
                ..Default::default()
            },
        ),
        "weather.clouds" => pworld::set_weather(
            app,
            &op::WeatherChange {
                clouds: Some(value.to_string()),
                ..Default::default()
            },
        ),
        "weather.cloud_base" => pworld::set_weather(
            app,
            &op::WeatherChange {
                cloud_base_m: Some(num()),
                ..Default::default()
            },
        ),
        "weather.precip" => {
            let k = ["none", "rain", "snow"]
                .iter()
                .position(|x| *x == value)
                .unwrap_or(0) as i32;
            pworld::set_weather(
                app,
                &op::WeatherChange {
                    precip_kind: Some(k),
                    ..Default::default()
                },
            )
        }
        "weather.precip_rate" => pworld::set_weather(
            app,
            &op::WeatherChange {
                precip_rate: Some(num()),
                ..Default::default()
            },
        ),
        "weather.temp" => pworld::set_weather(
            app,
            &op::WeatherChange {
                temperature: Some(num()),
                ..Default::default()
            },
        ),
        "weather.pressure" => pworld::set_weather(
            app,
            &op::WeatherChange {
                pressure: Some(num()),
                ..Default::default()
            },
        ),
        "weather.wind" => pworld::set_weather(
            app,
            &op::WeatherChange {
                wind_ms: Some(num()),
                ..Default::default()
            },
        ),
        "weather.wind_dir" => pworld::set_weather(
            app,
            &op::WeatherChange {
                wind_dir: Some(num()),
                ..Default::default()
            },
        ),
        "weather.wetness" => pworld::set_weather(
            app,
            &op::WeatherChange {
                wetness: Some(num()),
                ..Default::default()
            },
        ),
        "weather.snow" => pworld::set_weather(
            app,
            &op::WeatherChange {
                snow_cover: Some(on),
                ..Default::default()
            },
        ),
        "weather.snow_road" => pworld::set_weather(
            app,
            &op::WeatherChange {
                snow_on_road: Some(on),
                ..Default::default()
            },
        ),
        "window" => set_window(app, value),
        "device.touch" => {
            set_touch(
                app,
                match value {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                },
            );
            Ok(())
        }
        "device.profile" => {
            let (touch, size) = match value {
                "phone" => (Some(true), Some("844x390")),
                "tablet" => (Some(true), Some("1180x820")),
                _ => (None, None),
            };
            set_touch(app, touch);
            if let Some(d) = app.devtools.as_deref_mut() {
                d.vars.publish(
                    "device.touch",
                    match touch {
                        Some(true) => "on",
                        _ => "auto",
                    },
                );
            }
            size.map_or(Ok(()), |s| set_window(app, s))
        }
        _ => Err(format!("{name}: the game does not take it")),
    };
    if let Err(e) = r {
        fail(&format!("{name}: {e}"));
    }
}

/// A setting changed as the settings file would have it, applied at once where the game
/// can (the rest at the next start).
fn set_setting(app: &mut App, key: &str, value: &str) -> Result<(), String> {
    let before = app.settings.to_text();
    let after = Settings::from_text(&format!("{before}{key}={value}\n"));
    let text = after.to_text();
    let now = value_in(&text, key).unwrap_or("").to_string();
    if now != value {
        log::info!("devtools: setting {key}: {value} became {now}");
    }
    app.settings = after;
    crate::game_lists::devtools_settings_changed(app, key);
    let mut c = CHANGED.lock().unwrap_or_else(|e| e.into_inner());
    match c.iter_mut().find(|(k, _)| k == key) {
        Some(e) => e.1 = now.clone(),
        None => c.push((key.to_string(), now.clone())),
    }
    drop(c);
    if let Some(d) = app.devtools.as_deref_mut() {
        d.vars.publish(&format!("s.{key}"), &now);
    }
    Ok(())
}

fn set_window(app: &mut App, value: &str) -> Result<(), String> {
    let (w, h) = value
        .split_once(['x', 'X', '*'])
        .and_then(|(w, h)| Some((w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?)))
        .filter(|(w, h)| *w >= 200.0 && *h >= 150.0)
        .ok_or_else(|| format!("window: WxH (at least 200x150), not {value}"))?;
    let win = app.window.as_ref().ok_or("no window")?;
    if win.fullscreen().is_some() {
        win.set_fullscreen(None);
    }
    let _ = win.request_inner_size(winit::dpi::LogicalSize::new(w, h));
    Ok(())
}

fn set_touch(app: &mut App, on: Option<bool>) {
    crate::platform::set_touch_controls(on);
    let on = crate::platform::touch_controls();
    app.input.touch.enabled = on;
    app.shell.ui.input.touch = on;
}

/// A command of the game's run from the tools.
pub(super) fn call(app: &mut App, line: &str) {
    let (verb, rest) = line
        .split_once(' ')
        .map_or((line, ""), |(a, b)| (a, b.trim()));
    match verb {
        "reload" => match omsi_devtools::ReloadKind::from_name(rest) {
            Some(k) => app.devtools_reload(k),
            None => fail(&format!(
                "reload what? ({rest}): paths, sound, bus, model, const"
            )),
        },
        "settings" => {
            let list = std::mem::take(&mut *CHANGED.lock().unwrap_or_else(|e| e.into_inner()));
            for (k, v) in &list {
                crate::game_lists::remember_setting(k, v);
            }
            crate::game_lists::flush_settings(true);
            say(app, &format!("{} settings saved", list.len()));
        }
        "input" => app.perf.input_script.insert(0, (0.0, rest.to_string())),
        "weather.presets" => {
            let list = pworld::presets();
            for (file, name) in &list {
                say(app, &format!("{file:<40} {name}"));
            }
            say(app, &format!("{} weather files", list.len()));
        }
        _ => fail(&format!("{verb}: the game has no such command")),
    }
}

/// The game's facts for the status widgets: (group, name, value).
pub(super) fn status(app: &App) -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    let c = pworld::clock(app);
    out.push((
        "World",
        "Time",
        format!(
            "{} on {:04}-{:02}-{:02}",
            hms(c.time),
            c.year,
            c.month,
            c.day
        ),
    ));
    out.push(("World", "Clock speed", format!("{:.2}", app.time_speed())));
    if let Some(w) = pworld::weather(app) {
        out.push((
            "World",
            "Weather",
            if w.name.is_empty() {
                "as set".into()
            } else {
                w.name
            },
        ));
        if w.changing {
            out.push(("World", "Weather changing", "yes".into()));
        }
        if w.locked {
            out.push((
                "World",
                "Weather station",
                "the weather follows it (METAR)".into(),
            ));
        }
    }
    if let Some(t) = app.session.traffic.as_ref() {
        out.push((
            "World",
            "AI vehicles",
            format!(
                "{} near, {} out of range",
                t.sim.cars.len(),
                t.sim.dormant.len()
            ),
        ));
    }
    if let Some(h) = app.session.humans.as_ref() {
        out.push(("World", "People", h.sim.people.len().to_string()));
    }
    out.push(("World", "Game fps", format!("{:.0}", app.perf.fps)));
    out.push(("Vehicle", "View", app.view.clone()));
    if let Some(p) = app.player.as_ref() {
        out.push(("Vehicle", "Mirrors", p.mirror_shifts.len().to_string()));
    }
    if let (Some(r), Some(s)) = (app.renderer.as_ref(), app.gfx.surface.as_ref()) {
        let adapter = omsi_render::ADAPTER_INFO
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(a) = adapter {
            out.push((
                "Graphics",
                "Adapter",
                format!("{} ({:?})", a.name, a.backend),
            ));
        }
        out.push((
            "Graphics",
            "Picture",
            format!("{}x{}", s.config.width, s.config.height),
        ));
        out.push((
            "Graphics",
            "Upscaler in use",
            r.upscaler_in_use(s.config.width, s.config.height)
                .unwrap_or("no")
                .to_string(),
        ));
    }
    if let Some(w) = app.window.as_ref() {
        let s = w.inner_size();
        out.push((
            "Device",
            "Window (pixels)",
            format!("{}x{}", s.width, s.height),
        ));
        out.push(("Device", "Scale", format!("{:.2}", w.scale_factor())));
        out.push((
            "Device",
            "Full screen",
            (if w.fullscreen().is_some() {
                "yes"
            } else {
                "no"
            })
            .into(),
        ));
    }
    out.push((
        "Device",
        "Touch controls",
        (if crate::platform::touch_controls() {
            "on"
        } else {
            "off"
        })
        .into(),
    ));
    out.push((
        "Device",
        "Platform",
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    ));
    out
}
